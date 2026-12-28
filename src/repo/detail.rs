//! Right pane: the selected commit, or the working-tree changes with staging and the commit box.

use egui::{Align2, Key, Rect, RichText, Sense, Ui, pos2, vec2};

use super::diff::unstage_args;
use super::widgets::{self, RowExtra};
use super::{Action, Dialog, DiffKey, DiffView, Refresh, RepoTab, Reword, abort_action, ops};
use crate::git::{Area, ChangedFile, StatusFile};
use crate::icons;
use crate::settings::Settings;
use crate::theme::{self, Tokens};

/// Recognize Git's exact cherry-pick trailer and preserve the surrounding message.
pub(super) fn cherry_pick_reference(body: &str) -> Option<(&str, &str, &str)> {
    const PREFIX: &str = "(cherry picked from commit ";
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        let content = line.trim_end_matches('\n').trim_end_matches('\r');
        if let Some(hash) = content
            .strip_prefix(PREFIX)
            .and_then(|s| s.strip_suffix(')'))
            && matches!(hash.len(), 40 | 64)
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some((
                body[..offset].trim_end(),
                hash,
                body[offset + line.len()..].trim_start(),
            ));
        }
        offset += line.len();
    }
    None
}

pub(super) fn has_cherry_pick_reference(mut body: &str, target: &str) -> bool {
    while let Some((_, hash, rest)) = cherry_pick_reference(body) {
        if hash.eq_ignore_ascii_case(target) {
            return true;
        }
        body = rest;
    }
    false
}

impl RepoTab {
    pub(super) fn detail_panel(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let wip = self.selected.is_some_and(|r| self.is_wip(r));
        if self.compare.is_some() {
            self.compare_panel(ui, acts);
        } else if wip {
            self.changes_panel(ui, acts);
        } else {
            self.commit_panel(ui, acts);
        }
    }

    fn open_key(&self) -> Option<&DiffKey> {
        self.diff.as_ref().map(|d: &DiffView| &d.key)
    }

    fn commit_panel(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        let idle = self.busy_op.is_none();
        let stash = self.stash_view.and_then(|i| self.stashes.get(i)).cloned();
        let title = if stash.is_some() { "Stash" } else { "Commit" };
        widgets::panel_header(ui, title, |ui| {
            if self.work_keys
                && !self.keys_blocked
                && !crate::terminal::keyboard_input_active(ui.ctx())
            {
                ui.label(
                    RichText::new(crate::i18n::tr("Files · ↑/↓ · Tab: diff"))
                        .small()
                        .color(t.accent),
                );
            }
            if let Some(stash) = &stash {
                let more = icons::small_button(ui, "chevron-down", "Apply, pop or drop");
                egui::Popup::menu(&more)
                    .style(crate::theme::menu_style)
                    .show(|ui| {
                        super::sidebar::stash_menu_items(ui, acts, &stash.name, idle);
                    });
            }
        });
        if let Some(stash) = &stash {
            egui::Frame::new()
                .fill(t.accent.gamma_multiply(0.10))
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        icons::inline(ui, "archive", 15.0, t.accent);
                        ui.label(RichText::new(&stash.name).font(theme::medium(12.5)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            for (label, args) in [
                                ("Pop", ["stash", "pop", "--index", stash.name.as_str()]),
                                ("Apply", ["stash", "apply", "--index", stash.name.as_str()]),
                            ] {
                                if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
                                    acts.push(Action::Ops {
                                        label: format!("{label} {}", stash.name),
                                        ops: super::ops(&[&args]),
                                        refresh: super::Refresh::All,
                                    });
                                }
                            }
                        });
                    });
                });
        }
        if let Some(err) = &self.detail_error {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.colored_label(t.danger, err);
            });
            return;
        }
        let Some(detail) = &self.detail else {
            ui.centered_and_justified(|ui| {
                if self.selected.is_some() {
                    ui.spinner();
                } else {
                    ui.label(RichText::new(crate::i18n::tr("Select a commit")).color(t.text_dim));
                }
            });
            return;
        };

        // Taken out while the pane borrows `self`; put back after it.
        let mut reword = self.reword.take();
        let mut snapshot_tab = self.snapshot_tab;
        let mut snapshot_filter = std::mem::take(&mut self.snapshot_filter);
        // "Edit message…" from the commit's menu, now that its details are here.
        let wants_edit = self.edit_message.as_deref() == Some(detail.hash.as_str());
        if wants_edit {
            self.edit_message = None;
        }
        let head = self.refs.head.clone();
        egui::ScrollArea::vertical()
            .id_salt("detail_scroll")
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        let (subject, body) = detail
                            .message
                            .split_once('\n')
                            .map(|(s, b)| (s, b.trim()))
                            .unwrap_or((detail.message.as_str(), ""));
                        let mut close = false;
                        match reword.as_mut().filter(|r| r.hash == detail.hash) {
                            Some(r) => {
                                if let Some(save) = reword_editor(ui, r) {
                                    let message = r.message();
                                    if save && message != detail.message.trim() {
                                        acts.push(Action::Reword {
                                            hash: detail.hash.clone(),
                                            message,
                                        });
                                    }
                                    close = true;
                                }
                            }
                            None => {
                                // A commit of the checked-out branch: double-click its message to
                                // edit it (the root commit has no parent to rebase from).
                                let editable = idle
                                    && detail.in_head
                                    && (detail.hash == head || !detail.merges_after)
                                    && (detail.hash == head || !detail.parents.is_empty());
                                let sense = if editable {
                                    Sense::click()
                                } else {
                                    Sense::hover()
                                };
                                let summary = ui.add(
                                    egui::Label::new(
                                        RichText::new(subject).font(theme::semibold(15.0)),
                                    )
                                    .wrap()
                                    .sense(sense),
                                );
                                let mut clicked = if editable {
                                    summary.on_hover_text(crate::i18n::tr("Double-click to edit the message"))
                                } else if detail.in_head && detail.merges_after {
                                    summary.on_hover_text(
                                        crate::i18n::tr("Merges came after this commit: editing its message would flatten them"),
                                    )
                                } else {
                                    summary
                                }
                                .double_clicked();
                                if !body.is_empty() {
                                    ui.add_space(2.0);
                                    let mut remaining = body;
                                    while let Some((before, hash, after)) = cherry_pick_reference(remaining) {
                                        if !before.is_empty() {
                                            clicked |= ui.add(egui::Label::new(RichText::new(before).color(t.text_dim)).wrap().sense(sense)).double_clicked();
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            ui.label(RichText::new("(cherry picked from commit ").color(t.text_dim));
                                            if ui.link(RichText::new(hash).font(theme::mono(12.0))).clicked() {
                                                acts.push(Action::SelectHash(hash.to_owned()));
                                            }
                                            ui.label(RichText::new(")").color(t.text_dim));
                                        });
                                        remaining = after;
                                    }
                                    if !remaining.is_empty() {
                                        clicked |= ui.add(egui::Label::new(RichText::new(remaining).color(t.text_dim)).wrap().sense(sense)).double_clicked();
                                    }
                                }
                                if (clicked || wants_edit) && editable {
                                    reword = Some(Reword {
                                        hash: detail.hash.clone(),
                                        subject: subject.to_owned(),
                                        body: body.to_owned(),
                                        focus: true,
                                    });
                                }
                            }
                        }
                        if close {
                            reword = None;
                        }
                        ui.add_space(12.0);

                        // Author line with an initials avatar.
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                            widgets::avatar(ui, rect.center(), 16.0, &detail.author, &detail.email);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(&detail.author).font(theme::medium(12.5)))
                                    .on_hover_text(&detail.email);
                                ui.label(
                                    RichText::new(&detail.author_date)
                                        .color(t.text_faint)
                                        .font(theme::mono(11.0)),
                                );
                            });
                        });
                        if detail.committer != detail.author {
                            ui.label(
                                RichText::new(crate::i18n::message("Committed by {author} · {date}", &[("author", &detail.committer), ("date", &detail.commit_date)]))
                                .color(t.text_faint)
                                .small(),
                            );
                        }
                        ui.add_space(10.0);

                        egui::Grid::new("commit_meta")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Commit").color(t.text_faint));
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(
                                            detail.hash.get(..12).unwrap_or(&detail.hash),
                                        )
                                        .font(theme::mono(12.0)),
                                    )
                                    .on_hover_text(&detail.hash);
                                    if icons::small_button(ui, "copy", "Copy full hash").clicked() {
                                        ui.ctx().copy_text(detail.hash.clone());
                                    }
                                });
                                ui.end_row();
                                if !detail.parents.is_empty() {
                                    ui.label(
                                        RichText::new(crate::i18n::tr(if detail.parents.len() > 1 {
                                            "Parents"
                                        } else {
                                            "Parent"
                                        }))
                                        .color(t.text_faint),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        for p in &detail.parents {
                                            if ui
                                                .link(
                                                    RichText::new(p.get(..8).unwrap_or(p))
                                                        .font(theme::mono(12.0)),
                                                )
                                                .clicked()
                                            {
                                                acts.push(Action::SelectHash(p.clone()));
                                            }
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });

                ui.horizontal(|ui| {
                    for (snapshot, label) in [(false, "Changed files"), (true, "All files")] {
                        let on = snapshot_tab == snapshot;
                        let response = ui.selectable_label(on, crate::i18n::tr(label));
                        if on { widgets::active_underline(ui, response.rect, t.accent); }
                        if response.clicked() { snapshot_tab = snapshot; }
                    }
                });
                ui.spacing_mut().item_spacing.y = 0.0;
                if snapshot_tab {
                    match &detail.snapshot_files {
                        Ok(files) => {
                            ui.add(egui::TextEdit::singleline(&mut snapshot_filter)
                                .hint_text(crate::i18n::tr("Search file names"))
                                .desired_width(ui.available_width()));
                            ui.label(RichText::new(crate::i18n::tr("Click a file to view its changes in this commit.")).small().color(t.text_dim));
                            let filter = snapshot_filter.to_lowercase();
                            let matching: Vec<_> = files.iter().filter(|file| filename_matches(&file.path, &filter)).collect();
                            ui.label(RichText::new(if crate::i18n::is_spanish() { format!("{} archivos", matching.len()) } else { format!("{} files", matching.len()) }).color(t.text_dim));
                            if matching.is_empty() && !filter.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr("No matching files")).color(t.text_dim));
                            }
                            let tree = FileTree::from_files(matching);
                            self.file_tree(ui, acts, &tree, "", 0, Some(&detail.hash), !filter.is_empty(), &|path| DiffKey::Commit { hash: detail.file_revision(path).to_owned(), path: path.to_owned() });
                        }
                        Err(error) => { ui.colored_label(t.danger, error); }
                    }
                } else {
                    let note = (detail.parents.len() > 1).then_some(crate::i18n::tr("vs. first parent"));
                    files_header(ui, &detail.files, note);
                    self.file_list(ui, acts, &detail.files, Some(&detail.hash), |path| {
                        DiffKey::Commit { hash: detail.file_revision(path).to_owned(), path: path.to_owned() }
                    });
                }
            });
        self.reword = reword;
        self.snapshot_tab = snapshot_tab;
        self.snapshot_filter = snapshot_filter;
    }

    /// Changed files, each opening its diff (`key`) when clicked; `rev`: where the files are,
    /// for their menu (`None`: the working tree).
    fn file_list(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        files: &[ChangedFile],
        rev: Option<&str>,
        key: impl Fn(&str) -> DiffKey,
    ) {
        if Settings::get(ui.ctx()).files_as_tree {
            let tree = FileTree::build(files);
            return self.file_tree(ui, acts, &tree, "", 0, rev, false, &key);
        }
        for f in files {
            let key = key(&f.path);
            let selected = self.open_key() == Some(&key);
            let r = widgets::file_row(
                ui,
                f.status,
                &f.path,
                f.old_path.as_deref(),
                selected,
                RowExtra::Stats(f.added, f.removed),
            );
            self.track_detail_file(&key, &r.row);
            widgets::file_menu(&r.row, &f.path, rev, false, acts);
            if r.row.clicked() {
                acts.push(Action::FocusDetailFile(key.clone()));
                acts.push(Action::OpenDiff(key));
            }
        }
    }

    /// Record the rows actually drawn, preserving tree order and collapsed folders.
    fn track_detail_file(&self, key: &DiffKey, row: &egui::Response) {
        self.visible_detail_files.borrow_mut().push(key.clone());
        if self.detail_scroll_to.as_ref() == Some(key) {
            row.scroll_to_me(Some(egui::Align::Center));
        }
    }

    /// One folder of [`FileTree`]: its subfolders (collapsible), then its files, `depth` in.
    #[allow(clippy::too_many_arguments)]
    fn file_tree(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        folder: &FileTree<'_>,
        parent: &str,
        depth: usize,
        rev: Option<&str>,
        expand: bool,
        key: &dyn Fn(&str) -> DiffKey,
    ) {
        let t = Tokens::get(ui.ctx());
        let indent = depth as f32 * TREE_INDENT;
        for (name, sub) in &folder.folders {
            // A folder holding only one folder reads as one row: `src/repo`.
            let (mut name, mut sub) = (name.clone(), sub);
            while sub.files.is_empty() && sub.folders.len() == 1 {
                let Some((next, inner)) = sub.folders.iter().next() else {
                    break;
                };
                name = format!("{name}/{next}");
                sub = inner;
            }
            let path = if parent.is_empty() {
                name.clone()
            } else {
                format!("{parent}/{name}")
            };
            let id = ui.id().with(("files-folder", &path));
            let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), widgets::ROW_H), Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(rect, 0.0, t.hover);
            }
            if r.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }
            let y = rect.center().y;
            let x = rect.left() + indent;
            icons::paint(
                ui,
                Rect::from_center_size(pos2(x + 12.0, y), vec2(12.0, 12.0)),
                if open || expand {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                11.0,
                t.text_faint,
            );
            icons::paint(
                ui,
                Rect::from_center_size(pos2(x + 28.0, y), vec2(14.0, 14.0)),
                "folder-open",
                13.0,
                t.text_dim,
            );
            ui.painter_at(rect).text(
                pos2(x + 42.0, y),
                Align2::LEFT_CENTER,
                &name,
                egui::FontId::proportional(12.5),
                t.text_dim,
            );
            if open || expand {
                self.file_tree(ui, acts, sub, &path, depth + 1, rev, expand, key);
            }
        }
        for f in &folder.files {
            let k = key(&f.path);
            let selected = self.open_key() == Some(&k);
            let r = widgets::file_row_in(
                ui,
                f.status,
                &f.path,
                f.old_path.as_deref(),
                Some(indent + 16.0),
                selected,
                if f.status == ' ' {
                    RowExtra::Buttons(&[])
                } else {
                    RowExtra::Stats(f.added, f.removed)
                },
            );
            self.track_detail_file(&k, &r.row);
            if f.status == ' ' {
                egui::Popup::context_menu(&r.row)
                    .style(crate::theme::menu_style)
                    .show(|ui| {
                        if ui
                            .button(crate::i18n::tr("Edit working file in Ramal"))
                            .clicked()
                        {
                            acts.push(Action::EditFile(f.path.clone(), None));
                            ui.close();
                        }
                        if widgets::file_view_menu_item(ui, "File history", Key::H) {
                            acts.push(Action::FileView {
                                path: f.path.clone(),
                                rev: rev.map(str::to_owned),
                                tab: super::file_view::FileTab::History,
                            });
                        }
                        if widgets::file_view_menu_item(ui, "Blame", Key::B) {
                            acts.push(Action::FileView {
                                path: f.path.clone(),
                                rev: rev.map(str::to_owned),
                                tab: super::file_view::FileTab::Blame,
                            });
                        }
                        if widgets::context_menu_item(
                            ui,
                            crate::i18n::tr("Copy path"),
                            Key::C,
                            true,
                        ) {
                            ui.ctx().copy_text(f.path.clone());
                        }
                    });
            } else {
                widgets::file_menu(&r.row, &f.path, rev, false, acts);
            }
            if r.row.clicked() {
                acts.push(Action::FocusDetailFile(k.clone()));
                acts.push(Action::OpenDiff(k));
            }
        }
    }

    /// Right pane while comparing: the two ends, how far apart they are, and the files that
    /// differ.
    fn compare_panel(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        let Some(c) = &self.compare else { return };
        widgets::panel_header(ui, "Compare", |ui| {
            if icons::small_button(ui, "x", "Close (Esc)").clicked() {
                acts.push(Action::CloseCompare);
            }
        });
        let data = c.data.as_ref().and_then(|d| d.as_ref().ok());
        let target_name = if c.target.is_some() {
            c.target_label.as_str()
        } else {
            "the working tree"
        };
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                egui::Grid::new("compare_ends")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        // A name, and the commit it stands for (`note` before the hash).
                        let end = |ui: &mut Ui, label: &str, hash: Option<&str>, note: &str| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(label).font(theme::medium(12.5)));
                                // The hash, unless the label already is it.
                                if let Some(hash) = hash.filter(|h| super::short(h) != label) {
                                    ui.label(
                                        RichText::new(format!("{note}{}", super::short(hash)))
                                            .font(theme::mono(11.5))
                                            .color(t.text_faint),
                                    )
                                    .on_hover_text(hash);
                                }
                            });
                        };
                        let note = if c.since_fork { "merge base " } else { "" };
                        ui.label(RichText::new(crate::i18n::tr("From")).color(t.text_faint));
                        end(ui, &c.base_label, data.map(|d| d.from.as_str()), note);
                        ui.end_row();
                        ui.label(RichText::new(crate::i18n::tr("To")).color(t.text_faint));
                        end(ui, target_name, data.and_then(|d| d.to.as_deref()), "");
                        ui.end_row();
                    });
                if let Some(d) = data {
                    let (behind, ahead) = d.apart;
                    let commits = |n: u32| format!("{n} commit{}", if n == 1 { "" } else { "s" });
                    let other = if c.target.is_some() {
                        target_name
                    } else {
                        "HEAD"
                    };
                    let text = match (ahead, behind) {
                        (0, 0) => crate::i18n::tr("Same history").to_owned(),
                        (a, 0) => format!("{other} is {} ahead", commits(a)),
                        (0, b) => format!("{other} is {} behind", commits(b)),
                        (a, b) => format!("{other} is {} ahead, {b} behind", commits(a)),
                    };
                    ui.label(RichText::new(text).color(t.text_dim).small());
                }
                ui.horizontal(|ui| {
                    let mut since = c.since_fork;
                    let label = crate::i18n::message(
                        "Only what {target} changed since they diverged",
                        &[("target", target_name)],
                    );
                    if ui
                        .checkbox(&mut since, label)
                        .on_hover_text(
                            "Diff from the merge base, as a pull request shows it, instead of \
                             every difference between the two",
                        )
                        .changed()
                    {
                        acts.push(Action::CompareSinceFork(since));
                    }
                });
                if c.target.is_some() && ui.button(crate::i18n::tr("Swap")).clicked() {
                    acts.push(Action::SwapCompare);
                }
            });

        match &c.data {
            None => {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| ui.spinner());
            }
            Some(Err(e)) => {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.colored_label(t.danger, e);
                });
            }
            Some(Ok(d)) => {
                files_header(ui, &d.files, None);
                if d.files.is_empty() {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::tr("No differences")).color(t.text_dim),
                        );
                    });
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("compare_scroll")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        self.file_list(ui, acts, &d.files, d.to.as_deref(), |path| {
                            DiffKey::Range {
                                from: d.from.clone(),
                                to: d.to.clone(),
                                path: path.to_owned(),
                            }
                        });
                    });
            }
        }
    }

    fn changes_panel(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        let idle = self.busy_op.is_none();
        widgets::panel_header(ui, "Changes", |ui| {
            let mut settings = Settings::get(ui.ctx());
            for (tree, icon, tip) in [
                (false, "list", "Files as a list of paths"),
                (true, "folder-tree", "Files in a tree of their folders"),
            ] {
                let response = icons::small_button(ui, icon, tip);
                if settings.files_as_tree == tree {
                    widgets::active_underline(ui, response.rect, t.accent);
                }
                if response.clicked() && settings.files_as_tree != tree {
                    settings.files_as_tree = tree;
                    settings.set(ui.ctx());
                }
            }
            if self.work_keys
                && !self.keys_blocked
                && !crate::terminal::keyboard_input_active(ui.ctx())
            {
                ui.label(
                    RichText::new(crate::i18n::tr("Files · ↑/↓ · Tab: diff"))
                        .small()
                        .color(t.accent),
                );
            }
        });

        // The commit box stays at the bottom.
        egui::Panel::bottom("commit_box")
            .frame(
                egui::Frame::new()
                    .fill(t.card)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .stroke(egui::Stroke::new(1.0, t.separator)),
            )
            .show(ui, |ui| self.commit_box(ui, acts));

        egui::ScrollArea::vertical()
            .id_salt("changes_scroll")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if let Some(state) = self.work.in_progress {
                    egui::Frame::new()
                        .fill(t.warning.gamma_multiply(0.14))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                icons::inline(ui, "circle-alert", 16.0, t.warning);
                                ui.label(
                                    RichText::new(crate::i18n::message(
                                        "{operation} in progress",
                                        &[("operation", state.label())],
                                    ))
                                    .color(t.warning)
                                    .font(theme::medium(12.5)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add_enabled(
                                                idle,
                                                egui::Button::new(crate::i18n::tr("Abort")),
                                            )
                                            .clicked()
                                        {
                                            acts.push(abort_action(state));
                                        }
                                    },
                                );
                            });
                            let hint = if self.work.conflicted.is_empty() {
                                crate::i18n::tr("All conflicts resolved: commit to finish.")
                            } else {
                                crate::i18n::tr(
                                    "Fix the conflicted files, mark them resolved, then commit.",
                                )
                            };
                            ui.label(RichText::new(hint).color(t.text_dim).small());
                        });
                }

                let head = self.refs.head.clone();
                if !self.work.conflicted.is_empty() {
                    list_header(ui, "CONFLICTED", self.work.conflicted.len(), None, &[]);
                    for f in &self.work.conflicted {
                        // No double-click here: marking a file resolved should be meant.
                        match self.work_row(
                            ui,
                            acts,
                            f,
                            &[("check", "Mark resolved (stage)")],
                            false,
                            false,
                        ) {
                            RowClick::Open => acts.push(Action::OpenDiff(DiffKey::Work(f.clone()))),
                            RowClick::Button(_) => acts.push(stage_action(
                                "Mark resolved",
                                vec![vec!["add", "--", &f.path]],
                            )),
                            RowClick::None => {}
                        }
                    }
                }

                let unstaged = &self.work.unstaged;
                let staged = &self.work.staged;
                let selection_id = ui.id().with(("work-selection", &self.path));
                let mut selection = ui
                    .data(|d| d.get_temp::<WorkSelection>(selection_id))
                    .unwrap_or_default();
                selection
                    .unstaged
                    .retain(|path| unstaged.iter().any(|f| &f.path == path));
                selection
                    .staged
                    .retain(|path| staged.iter().any(|f| &f.path == path));
                let tree = Settings::get(ui.ctx()).files_as_tree;
                let (stage_all, unstaged_action) = list_header(
                    ui,
                    "UNSTAGED",
                    unstaged.len(),
                    (!unstaged.is_empty() && idle).then_some("Stage all"),
                    &[
                        (
                            "plus",
                            "Stage selected",
                            idle && !selection.unstaged.is_empty(),
                        ),
                        ("trash-2", "Discard all…", idle && !unstaged.is_empty()),
                    ],
                );
                if stage_all {
                    acts.push(stage_action("Stage all", vec![vec!["add", "-A"]]));
                }
                match unstaged_action {
                    Some(0) => {
                        let steps = unstaged
                            .iter()
                            .filter(|f| selection.unstaged.contains(&f.path))
                            .map(|f| vec!["add", "--", f.path.as_str()])
                            .collect();
                        acts.push(literal_stage_action("Stage selected", steps));
                    }
                    Some(1) => acts.push(Action::Dialog(discard_all_dialog(unstaged))),
                    _ => {}
                }
                self.work_files(
                    ui,
                    acts,
                    unstaged,
                    &mut selection.unstaged,
                    false,
                    tree,
                    &head,
                );
                if unstaged.is_empty() {
                    empty_hint(ui, "Nothing to stage");
                }
                let (unstage_all, staged_action) = list_header(
                    ui,
                    "STAGED",
                    staged.len(),
                    (!staged.is_empty() && idle).then_some("Unstage all"),
                    &[(
                        "minus",
                        "Unstage selected",
                        idle && !selection.staged.is_empty(),
                    )],
                );
                if unstage_all {
                    let all: Vec<&str> = if head.is_empty() {
                        vec!["rm", "--cached", "-r", "-q", "--", "."]
                    } else {
                        vec!["reset", "-q"]
                    };
                    acts.push(stage_action("Unstage all", vec![all]));
                }
                if staged_action == Some(0) {
                    let steps = staged
                        .iter()
                        .filter(|f| selection.staged.contains(&f.path))
                        .map(|f| unstage_args(&head, &f.path))
                        .collect();
                    acts.push(literal_stage_action("Unstage selected", steps));
                }
                self.work_files(ui, acts, staged, &mut selection.staged, true, tree, &head);
                ui.data_mut(|d| d.insert_temp(selection_id, selection));
                if staged.is_empty() {
                    empty_hint(ui, "Stage files to choose what goes in the commit");
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn work_files(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        files: &[StatusFile],
        selected: &mut std::collections::BTreeSet<String>,
        staged: bool,
        tree: bool,
        head: &str,
    ) {
        if tree {
            let root = WorkTree::build(files);
            self.work_tree(ui, acts, &root, selected, staged, head, "");
        } else {
            for f in files {
                self.selectable_work_row(ui, acts, f, selected, staged, head, false, false);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn work_tree(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        tree: &WorkTree<'_>,
        selected: &mut std::collections::BTreeSet<String>,
        staged: bool,
        head: &str,
        parent: &str,
    ) {
        for (name, folder) in &tree.folders {
            let path = format!("{parent}/{name}");
            let paths = folder.paths();
            let count = paths
                .iter()
                .filter(|path| selected.contains(**path))
                .count();
            let mut checked = count == paths.len();
            let mut toggle = false;
            let id = ui.make_persistent_id(("work-folder", staged, &path));
            let mut header = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                true,
            )
            .show_header(ui, |ui| {
                if ui
                    .add(
                        egui::Checkbox::without_text(&mut checked)
                            .indeterminate(count > 0 && count < paths.len()),
                    )
                    .on_hover_text(crate::i18n::tr("Select all files in folder"))
                    .changed()
                {
                    set_folder_selection(&paths, selected, checked);
                }
                toggle = ui
                    .add(egui::Label::new(name).sense(Sense::click()))
                    .clicked();
            });
            if toggle {
                header.toggle();
            }
            header.body(|ui| {
                self.work_tree(ui, acts, folder, selected, staged, head, &path);
            });
        }
        if !tree.files.is_empty() && (!parent.is_empty() || !tree.folders.is_empty()) {
            ui.add_space(3.0);
        }
        for f in &tree.files {
            self.selectable_work_row(
                ui,
                acts,
                f,
                selected,
                staged,
                head,
                true,
                !parent.is_empty(),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn selectable_work_row(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        f: &StatusFile,
        selected: &mut std::collections::BTreeSet<String>,
        staged: bool,
        head: &str,
        tree: bool,
        nested: bool,
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if nested {
                ui.add_space(TREE_INDENT);
            }
            let mut checked = selected.contains(&f.path);
            if ui
                .checkbox(&mut checked, "")
                .on_hover_text(crate::i18n::tr("Select file"))
                .changed()
            {
                if checked {
                    selected.insert(f.path.clone());
                } else {
                    selected.remove(&f.path);
                }
            }
            let buttons: &[(&str, &str)] = if staged {
                &[("minus", "Unstage")]
            } else {
                &[("undo-2", "Discard changes…"), ("plus", "Stage")]
            };
            match self.work_row(ui, acts, f, buttons, true, tree) {
                RowClick::Open => acts.push(Action::OpenDiff(DiffKey::Work(f.clone()))),
                RowClick::Button(0) if !staged => acts.push(Action::Dialog(discard_dialog(f))),
                RowClick::Button(_) if staged => {
                    acts.push(stage_action("Unstage", vec![unstage_args(head, &f.path)]))
                }
                RowClick::Button(_) => {
                    acts.push(stage_action("Stage", vec![vec!["add", "--", &f.path]]))
                }
                RowClick::None => {}
            }
        });
    }

    /// One working-tree file with hover buttons (hidden while an operation runs). With
    /// `double_stages`, a double-click does what the last button does (stage / unstage).
    fn work_row(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        f: &StatusFile,
        buttons: &[(&str, &str)],
        double_stages: bool,
        tree: bool,
    ) -> RowClick {
        let key = DiffKey::Work(f.clone());
        let selected = self.open_key() == Some(&key);
        let buttons = if self.busy_op.is_none() { buttons } else { &[] };
        let r = if double_stages {
            widgets::compact_file_row(
                ui,
                f.code,
                &f.path,
                f.old_path.as_deref(),
                tree,
                selected,
                RowExtra::Buttons(buttons),
            )
        } else {
            widgets::file_row_in(
                ui,
                f.code,
                &f.path,
                f.old_path.as_deref(),
                tree.then_some(0.0),
                selected,
                RowExtra::Buttons(buttons),
            )
        };
        if self.work_scroll_to.as_ref() == Some(f) {
            r.row.scroll_to_me(Some(egui::Align::Center));
        }
        if f.code != 'D' {
            widgets::file_menu(&r.row, &f.path, None, true, acts);
        }
        match r.button {
            Some(i) => RowClick::Button(i),
            None if double_stages && r.row.double_clicked() && !buttons.is_empty() => {
                RowClick::Button(buttons.len() - 1)
            }
            None if r.row.clicked() => {
                acts.push(Action::FocusWorkFile(f.clone()));
                RowClick::Open
            }
            None => RowClick::None,
        }
    }

    fn ai_split_preview(ui: &mut egui::Ui, diff: &str) {
        use super::diff::{Kind, pair_lines, parse};
        let tokens = crate::theme::Tokens::get(ui.ctx());
        let mut rows = Vec::new();
        let mut file = String::new();
        let mut append_file = |file: &str| {
            let heading = file.lines().next().unwrap_or_default().to_owned();
            rows.push((
                (heading.clone(), tokens.accent, egui::Color32::TRANSPARENT),
                (heading, tokens.accent, egui::Color32::TRANSPARENT),
            ));
            let lines = parse(file);
            let (_, pairs) = pair_lines(&lines);
            for (left, right) in pairs {
                let cell = |index: Option<usize>, left_side: bool| match index
                    .and_then(|i| lines.get(i))
                {
                    Some(line) => {
                        let (color, background) = match line.kind {
                            Kind::Hunk => (tokens.accent, egui::Color32::TRANSPARENT),
                            Kind::Del if left_side => (tokens.danger, tokens.diff_del_bg),
                            Kind::Add if !left_side => (tokens.success, tokens.diff_add_bg),
                            Kind::Context | Kind::Meta => (tokens.text, egui::Color32::TRANSPARENT),
                            _ => return (String::new(), tokens.text, egui::Color32::TRANSPARENT),
                        };
                        (line.text.clone(), color, background)
                    }
                    None => (String::new(), tokens.text, egui::Color32::TRANSPARENT),
                };
                rows.push((cell(left, true), cell(right, false)));
            }
        };
        for line in diff.split_inclusive('\n') {
            if line.starts_with("diff --git ") && !file.is_empty() {
                append_file(&file);
                file.clear();
            }
            file.push_str(line);
        }
        if !file.is_empty() {
            append_file(&file);
        }
        let painter = ui.painter().clone();
        let divider = ui.available_rect_before_wrap().center().x;
        let top = ui.cursor().top();
        ui.columns(2, |columns| {
            for (side, column) in columns.iter_mut().enumerate() {
                column.strong(crate::i18n::tr(if side == 0 { "Before" } else { "After" }));
                let viewport_width = column.available_width();
                egui::ScrollArea::horizontal()
                    .id_salt(("ai-split-column", side))
                    .auto_shrink([false, true])
                    .show(column, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for row in &rows {
                            let (text, color, background) = if side == 0 { &row.0 } else { &row.1 };
                            let galley = ui.painter().layout_no_wrap(
                                text.clone(),
                                egui::FontId::monospace(13.0),
                                *color,
                            );
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2((galley.size().x + 12.0).max(viewport_width), 19.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(rect, 0.0, *background);
                            ui.painter().galley(
                                rect.left_center() + egui::vec2(6.0, -galley.size().y * 0.5),
                                galley,
                                *color,
                            );
                        }
                    });
            }
            let bottom = columns[0]
                .min_rect()
                .bottom()
                .max(columns[1].min_rect().bottom());
            painter.line_segment(
                [egui::pos2(divider, top), egui::pos2(divider, bottom)],
                egui::Stroke::new(1.0, tokens.field_border),
            );
        });
    }

    pub(super) fn ai_diff_preview(ui: &mut egui::Ui, mut diff: &str, max_height: f32) {
        let view_id = ui.id().with("ai-diff-layout");
        let mut split = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(view_id))
            .unwrap_or(false);
        ui.horizontal(|ui| {
            if let Some(mode) = widgets::diff_layout_buttons(ui, split) {
                split = mode;
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(view_id, split));
        if split {
            egui::ScrollArea::vertical()
                .id_salt("ai-review-split-scroll")
                .auto_shrink([false, false])
                .max_height(max_height)
                .show(ui, |ui| Self::ai_split_preview(ui, diff));
        } else {
            let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _width: f32| {
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = f32::INFINITY;
                let font_id = egui::FontId::monospace(13.0);
                let tokens = crate::theme::Tokens::get(ui.ctx());
                for line in buffer.as_str().split_inclusive('\n') {
                    let color = if line.starts_with("diff ") || line.starts_with("@@") {
                        tokens.accent
                    } else if line.starts_with('+') {
                        tokens.success
                    } else if line.starts_with('-') {
                        tokens.danger
                    } else {
                        tokens.text
                    };
                    job.append(
                        line,
                        0.0,
                        egui::TextFormat {
                            font_id: font_id.clone(),
                            color,
                            ..Default::default()
                        },
                    );
                }
                ui.fonts_mut(|fonts| fonts.layout_job(job))
            };
            let editor_width = ui.available_width();
            egui::ScrollArea::both()
                .id_salt("ai-review-unified-scroll")
                .auto_shrink([false, false])
                .max_height(max_height)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut diff)
                            .code_editor()
                            .desired_width(editor_width)
                            .desired_rows(16)
                            .layouter(&mut layouter),
                    );
                });
        }
    }

    fn enterprise_review_ui(&mut self, ctx: &egui::Context) {
        let Some(review) = self.ai_review.as_ref() else {
            return;
        };
        let mut send = false;
        let mut cancel = false;
        let dialog = theme::modal(ctx, egui::Id::new("enterprise-ai-review")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.0).max(200.0));
            ui.heading(crate::i18n::tr("Review staged changes before sending"));
            if let Some(target) = &review.target {
                ui.label(&target.company);
                ui.label(crate::i18n::tr(target.destination.label()));
                if let Some(url) = target.destination.endpoint() {
                    ui.monospace(url.as_str());
                } else {
                    ui.label(crate::i18n::tr("Uses the account signed in to this CLI."));
                }
                if let Some(model) = &target.model {
                    ui.label(crate::i18n::message(
                        "AI model: {model}",
                        &[("model", model)],
                    ));
                }
            } else {
                ui.label(format!("{:?}", review.config.provider));
            }
            ui.label(crate::i18n::tr(
                "Review the diff that will be sent to the AI provider.",
            ));
            ui.label(review.prepared.size.label());
            if !review.prepared.excluded.is_empty() {
                ui.label(crate::i18n::tr("Binary files excluded from the request:"));
                for path in &review.prepared.excluded {
                    ui.monospace(path);
                }
            }
            Self::ai_diff_preview(
                ui,
                &review.prepared.diff,
                (ctx.content_rect().height() * 0.6).clamp(100.0, 700.0),
            );
            ui.horizontal(|ui| {
                send = widgets::primary_button(ui, "Send to AI", true, 110.0).clicked();
                cancel = widgets::secondary_button(ui, "Cancel", true, 80.0).clicked();
            });
        });
        if send && let Some(review) = self.ai_review.take() {
            self.ai_generation = self.ai_generation.wrapping_add(1);
            let generation = self.ai_generation;
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            self.ai_cancel = Some(cancel.clone());
            let repo = self.path.clone();
            let spanish = crate::i18n::is_spanish();
            super::spawn(&self.tx, ctx, move || {
                let result = (|| {
                    if crate::commit_ai::prepare_diff(&repo)? != review.prepared {
                        return Err(
                            "Staged changes changed before sending; review them again.".into()
                        );
                    }
                    let message = if let Some(expected) = &review.target {
                        let target = crate::enterprise::authorize(&repo)?;
                        if &target != expected {
                            return Err(
                                "The enterprise destination changed; review the request again."
                                    .into(),
                            );
                        }
                        crate::commit_ai::generate_for_company(
                            &target,
                            &review.prepared.diff,
                            spanish,
                            &cancel,
                        )?
                    } else {
                        crate::commit_ai::generate(
                            &review.config,
                            &review.prepared.diff,
                            spanish,
                            &cancel,
                        )?
                    };
                    if crate::commit_ai::prepare_diff(&repo)? != review.prepared {
                        return Err("Staged changes changed during generation; try again.".into());
                    }
                    Ok(message)
                })();
                super::Msg::CommitAi(generation, result)
            });
        } else if cancel || dialog.should_close() {
            self.ai_review = None;
        }
    }

    fn commit_box(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        let idle = self.busy_op.is_none();
        let rebasing = self.work.in_progress == Some(crate::git::InProgress::Rebase);
        let permissions = crate::enterprise::permissions(ui.ctx());
        let enterprise = permissions.enterprise_ai && !permissions.personal_ai;
        let ai_config = Settings::get(ui.ctx()).commit_ai;
        let ai_enabled = enterprise
            || (permissions.personal_ai && ai_config.enabled && ai_config.provider.available());
        let ai_can_generate = ai_enabled
            && self.ai_cancel.is_none()
            && self.ai_review.is_none()
            && idle
            && !rebasing
            && !self.work.staged.is_empty();
        let mut start_ai_generation = false;
        // A message picked from the history fills the fields once the row is drawn.
        let mut picked: Option<crate::commit_messages::Entry> = None;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(crate::i18n::tr(if rebasing {
                    "CONTINUE REBASE"
                } else {
                    "COMMIT"
                }))
                .font(theme::semibold(10.5))
                .color(t.text_faint),
            );
            if ai_enabled || self.ai_cancel.is_some() {
                let response = ui
                    .add_enabled_ui(ai_can_generate, |ui| {
                        crate::icons::small_button(
                            ui,
                            "sparkles",
                            "Generate commit message with AI",
                        )
                    })
                    .inner;
                if response.clicked() {
                    start_ai_generation = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let amend = ui
                    .add_enabled(
                        !rebasing && !self.refs.head.is_empty(),
                        egui::Checkbox::new(&mut self.amend, crate::i18n::tr("Amend last commit")),
                    )
                    .on_hover_text(crate::i18n::tr(
                        "Rewrite the last commit with the staged changes and this message",
                    ));
                if amend.changed() && self.amend && self.commit_summary.trim().is_empty() {
                    // Start from the message being amended.
                    if let Ok(msg) = crate::git::head_message(&self.path) {
                        let (summary, body) = msg.split_once('\n').unwrap_or((msg.as_str(), ""));
                        self.commit_summary = summary.trim().to_owned();
                        self.commit_body = body.trim().to_owned();
                    }
                }
                ui.menu_button(crate::i18n::tr("History"), |ui| {
                    ui.set_max_width(360.0);
                    if self.commit_history.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::tr(
                                "No messages written in Ramal in this repository yet.",
                            ))
                            .color(t.text_dim),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for entry in &self.commit_history {
                                if ui
                                    .button(entry.summary.as_str())
                                    .on_hover_text(entry.text())
                                    .clicked()
                                {
                                    picked = Some(entry.clone());
                                    ui.close();
                                }
                            }
                        });
                });
            });
        });
        if let Some(entry) = picked {
            self.commit_summary = entry.summary;
            self.commit_body = entry.body;
        }
        if start_ai_generation {
            self.ai_generation = self.ai_generation.wrapping_add(1);
            let generation = self.ai_generation;
            let config = ai_config;
            // No provider is contacted until the preview is confirmed.
            self.ai_cancel = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                false,
            )));
            self.ai_result = None;
            self.ai_confirm_apply = false;
            let repo = self.path.clone();
            super::spawn(&self.tx, ui.ctx(), move || {
                let result = (|| {
                    let target = if enterprise {
                        Some(crate::enterprise::authorize(&repo)?)
                    } else {
                        None
                    };
                    let prepared = crate::commit_ai::prepare_diff(&repo)?;
                    Ok(super::AiReview {
                        target,
                        config,
                        prepared,
                    })
                })();
                super::Msg::CommitAiReview(generation, result)
            });
        }
        self.enterprise_review_ui(ui.ctx());
        if self.amend {
            let pushed = self
                .refs
                .current
                .as_ref()
                .and_then(|c| self.refs.local.iter().find(|b| &b.name == c))
                .is_some_and(|b| !b.upstream.is_empty() && b.ahead_behind().0 == 0);
            if pushed {
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "This commit is already pushed: amending rewrites shared history.",
                    ))
                    .color(t.warning)
                    .small(),
                );
            }
        }
        if ai_enabled || self.ai_cancel.is_some() {
            let generating = self.ai_cancel.is_some();
            ui.horizontal_wrapped(|ui| {
                if generating {
                    ui.spinner();
                    ui.label(crate::i18n::tr(if enterprise {
                        "Preparing or generating the enterprise commit message…"
                    } else {
                        "Generating commit message…"
                    }));
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        if let Some(cancel) = self.ai_cancel.take() {
                            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        self.ai_generation = self.ai_generation.wrapping_add(1);
                        self.ai_result = None;
                    }
                }
            });
            ui.label(
                RichText::new(crate::i18n::tr(if enterprise {
                    "Enterprise AI checks the company policy and asks before sending the diff."
                } else {
                    "The staged diff is sent to the configured provider."
                }))
                .small()
                .color(t.text_dim),
            );
            let mut apply_ai_message = None;
            let mut cancel_ai_message = false;
            if let Some(result) = &self.ai_result {
                match result {
                    Err(error) => {
                        ui.colored_label(t.danger, crate::i18n::tr(error));
                    }
                    Ok(message) => {
                        if self.ai_confirm_apply {
                            ui.label(crate::i18n::tr("Replace the current commit message?"));
                            ui.horizontal(|ui| {
                                if ui.button(crate::i18n::tr("Replace message")).clicked() {
                                    apply_ai_message = Some(message.clone());
                                }
                                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                    cancel_ai_message = true;
                                }
                            });
                        }
                    }
                }
            }
            if let Some(message) = apply_ai_message {
                self.commit_summary = message.summary;
                self.commit_body = message.description;
                self.ai_result = None;
                self.ai_confirm_apply = false;
            } else if cancel_ai_message {
                self.ai_result = None;
                self.ai_confirm_apply = false;
            }
        }
        ui.add_space(2.0);
        let summary = ui.add(
            egui::TextEdit::singleline(&mut self.commit_summary)
                .hint_text(crate::i18n::tr("Summary"))
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(8, 6)),
        );
        let body = ui.add(
            egui::TextEdit::multiline(&mut self.commit_body)
                .hint_text(crate::i18n::tr("Description (optional)"))
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .margin(egui::Margin::symmetric(8, 6)),
        );
        let len = self.commit_summary.chars().count();
        if len > 72 {
            ui.label(
                RichText::new(crate::i18n::message(
                    "Summary is {length} characters; 50–72 reads best",
                    &[("length", &len.to_string())],
                ))
                .color(t.warning)
                .small(),
            );
        }
        ui.add_space(4.0);
        let staged = self.work.staged.len();
        let label = if rebasing {
            "Continue rebase".to_owned()
        } else if self.amend {
            "Amend last commit".to_owned()
        } else if staged > 0 {
            if crate::i18n::is_spanish() {
                format!(
                    "Hacer commit de {staged} archivo{}",
                    if staged == 1 { "" } else { "s" }
                )
            } else {
                format!("Commit {staged} file{}", if staged == 1 { "" } else { "s" })
            }
        } else {
            "Stage all and commit".to_owned()
        };
        let can = idle
            && self.ai_review.is_none()
            && !self.commit_summary.trim().is_empty()
            && self.work.conflicted.is_empty();
        // Only from the message fields, so Ctrl+Enter in the terminal stays the shell's.
        let shortcut = (summary.has_focus() || body.has_focus())
            && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
        let resp = widgets::primary_button(ui, &label, can, ui.available_width());
        if (resp.clicked() || shortcut) && can {
            acts.push(Action::Commit);
        }
        resp.on_hover_text("Ctrl+Enter");

        // Who the commit will be by, and the saved identities to switch to.
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let id = &self.identity;
            let who = match &self.commit_plan {
                Some(crate::commit_identity::Plan::Use { identity, .. }) => crate::i18n::message(
                    "as {name} <{email}> · company policy",
                    &[
                        ("name", identity.name.as_str()),
                        ("email", identity.email.as_str()),
                    ],
                ),
                Some(crate::commit_identity::Plan::Ask { .. }) => {
                    crate::i18n::tr("Commit identity needs a decision").to_owned()
                }
                _ if id.name.is_empty() => {
                    crate::i18n::tr("No identity set (git config user.name)").to_owned()
                }
                _ => {
                    crate::i18n::message(
                        "as {name} <{email}>",
                        &[("name", &id.name), ("email", &id.email)],
                    ) + if id.local { "" } else { " · global" }
                }
            };
            ui.add(egui::Label::new(RichText::new(who).color(t.text_faint).small()).truncate());
            let profiles = crate::settings::Settings::get(ui.ctx()).profiles;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = icons::small_button(ui, "user-round", "Commit as…");
                egui::Popup::menu(&b)
                    .style(crate::theme::menu_style)
                    .show(|ui| {
                        if profiles.is_empty() {
                            ui.label(
                                RichText::new(crate::i18n::tr("Add identities in Settings"))
                                    .color(t.text_faint),
                            );
                        }
                        for p in &profiles {
                            let label = format!("{} — {} <{}>", p.label, p.name, p.email);
                            if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
                                acts.push(Action::SetIdentity(p.name.clone(), p.email.clone()));
                            }
                        }
                    });
            });
        });
    }
}

#[derive(Clone, Default)]
struct WorkSelection {
    unstaged: std::collections::BTreeSet<String>,
    staged: std::collections::BTreeSet<String>,
}

#[derive(Default)]
struct WorkTree<'a> {
    folders: std::collections::BTreeMap<String, WorkTree<'a>>,
    files: Vec<&'a StatusFile>,
}

impl<'a> WorkTree<'a> {
    fn build(files: &'a [StatusFile]) -> Self {
        let mut root = Self::default();
        for file in files {
            let mut node = &mut root;
            let mut parts = file.path.split('/').peekable();
            while let Some(part) = parts.next() {
                if parts.peek().is_none() {
                    break;
                }
                node = node.folders.entry(part.to_owned()).or_default();
            }
            node.files.push(file);
        }
        root
    }

    fn paths(&self) -> Vec<&'a str> {
        let mut paths: Vec<_> = self.files.iter().map(|file| file.path.as_str()).collect();
        for folder in self.folders.values() {
            paths.extend(folder.paths());
        }
        paths
    }
}

fn set_folder_selection(
    paths: &[&str],
    selected: &mut std::collections::BTreeSet<String>,
    checked: bool,
) {
    for path in paths {
        if checked {
            selected.insert((*path).to_owned());
        } else {
            selected.remove(*path);
        }
    }
}

fn literal_stage_action(label: &str, steps: Vec<Vec<&str>>) -> Action {
    let steps = steps
        .into_iter()
        .map(|mut step| {
            step.insert(0, "--literal-pathspecs");
            step
        })
        .collect();
    stage_action(label, steps)
}

fn discard_all_dialog(files: &[StatusFile]) -> Dialog {
    let steps = files
        .iter()
        .map(|f| {
            if f.area == Area::Untracked {
                vec![
                    "--literal-pathspecs",
                    "clean",
                    "-f",
                    "-q",
                    "--",
                    f.path.as_str(),
                ]
            } else {
                vec!["--literal-pathspecs", "restore", "--", f.path.as_str()]
            }
        })
        .map(|step| step.into_iter().map(str::to_owned).collect())
        .collect();
    Dialog::confirm(
        "Discard all changes",
        crate::i18n::tr(
            "Discard all unstaged changes and delete untracked files? This cannot be undone.",
        )
        .to_owned(),
        "Discard all",
        steps,
        None,
    )
    .refresh(Refresh::Status)
}

enum RowClick {
    None,
    Open,
    Button(usize),
}

fn stage_action(label: &str, steps: Vec<Vec<&str>>) -> Action {
    Action::Ops {
        label: label.to_owned(),
        ops: steps
            .into_iter()
            .map(|s| s.into_iter().map(str::to_owned).collect())
            .collect(),
        refresh: Refresh::Status,
    }
}

fn discard_dialog(f: &StatusFile) -> Dialog {
    if f.area == Area::Untracked {
        Dialog::confirm(
            "Delete new file",
            crate::i18n::message(
                "Delete “{path}”? It isn't tracked by git, so this can't be undone.",
                &[("path", &f.path)],
            ),
            "Delete file",
            ops(&[&["clean", "-f", "-q", "--", &f.path]]),
            None,
        )
        .refresh(Refresh::Status)
    } else {
        Dialog::confirm(
            "Discard changes",
            crate::i18n::message(
                "Discard the unstaged changes to “{path}”? This can't be undone.",
                &[("path", &f.path)],
            ),
            "Discard",
            ops(&[&["restore", "--", &f.path]]),
            None,
        )
        .refresh(Refresh::Status)
    }
}

/// How much further in each level of a file tree is.
const TREE_INDENT: f32 = 14.0;

/// Match only the final path component, regardless of letter case.
fn filename_matches(path: &str, lowercase_filter: &str) -> bool {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .to_lowercase()
        .contains(lowercase_filter)
}

/// Changed files grouped by folder, for the tree view.
#[derive(Default)]
struct FileTree<'a> {
    folders: std::collections::BTreeMap<String, FileTree<'a>>,
    files: Vec<&'a ChangedFile>,
}

impl<'a> FileTree<'a> {
    fn build(files: &'a [ChangedFile]) -> Self {
        Self::from_files(files.iter())
    }

    fn from_files(files: impl IntoIterator<Item = &'a ChangedFile>) -> Self {
        let mut root = FileTree::default();
        for f in files {
            let mut node = &mut root;
            let mut parts: Vec<&str> = f.path.split('/').collect();
            parts.pop();
            for part in parts {
                node = node.folders.entry(part.to_owned()).or_default();
            }
            node.files.push(f);
        }
        root
    }
}

/// "N files changed +a −d", an optional note, and the Path / Tree switch on the right.
fn files_header(ui: &mut Ui, files: &[ChangedFile], note: Option<&str>) {
    let t = Tokens::get(ui.ctx());
    let (adds, dels) = files.iter().fold((0, 0), |(a, d), f| {
        (a + f.added.unwrap_or(0), d + f.removed.unwrap_or(0))
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 0.0, t.tab_strip);
    let y = rect.center().y;
    let r = p.text(
        pos2(rect.left() + 14.0, y),
        Align2::LEFT_CENTER,
        if crate::i18n::is_spanish() {
            format!(
                "{} archivo{} modificado{}",
                files.len(),
                if files.len() == 1 { "" } else { "s" },
                if files.len() == 1 { "" } else { "s" }
            )
        } else {
            format!(
                "{} file{} changed",
                files.len(),
                if files.len() == 1 { "" } else { "s" }
            )
        },
        theme::semibold(11.5),
        t.text_dim,
    );
    let r = p.text(
        pos2(r.right() + 10.0, y),
        Align2::LEFT_CENTER,
        format!("+{adds}"),
        theme::mono(11.0),
        t.success,
    );
    p.text(
        pos2(r.right() + 6.0, y),
        Align2::LEFT_CENTER,
        format!("−{dels}"),
        theme::mono(11.0),
        t.danger,
    );
    // Path / Tree, the one in use underlined.
    let mut settings = Settings::get(ui.ctx());
    let mut right = rect.right() - 6.0;
    for (tree, icon, tip) in [
        (true, "folder-tree", "Files in a tree of their folders"),
        (false, "list", "Files as a list of paths"),
    ] {
        let r = Rect::from_center_size(pos2(right - 10.0, y), vec2(20.0, 20.0));
        let b = ui
            .interact(r, ui.id().with(("files-view", tree)), Sense::click())
            .on_hover_text(crate::i18n::tr(tip));
        let on = settings.files_as_tree == tree;
        if b.hovered() {
            ui.painter().rect_filled(r, t.radius_sm, t.pressed);
        }
        icons::paint(
            ui,
            r,
            icon,
            13.0,
            if on || b.hovered() {
                t.text
            } else {
                t.text_faint
            },
        );
        if on {
            widgets::active_underline(ui, r, t.accent);
        }
        if b.clicked() && !on {
            settings.files_as_tree = tree;
            settings.set(ui.ctx());
        }
        right = r.left() - 2.0;
    }
    if let Some(note) = note {
        ui.painter().text(
            pos2(right - 6.0, y),
            Align2::RIGHT_CENTER,
            note,
            egui::FontId::proportional(11.0),
            t.text_faint,
        );
    }
}

/// A list title with a count, an optional all-files action and compact icon actions.
fn list_header(
    ui: &mut Ui,
    title: &str,
    count: usize,
    button: Option<&str>,
    actions: &[(&str, &str, bool)],
) -> (bool, Option<usize>) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 0.0, t.tab_strip);
    let y = rect.center().y;
    let mut right = rect.right() - 12.0;
    let mut all_clicked = false;
    if let Some(label) = button {
        let galley = p.layout_no_wrap(
            crate::i18n::tr(label).to_owned(),
            theme::medium(11.5),
            t.accent,
        );
        let b = Rect::from_min_size(
            pos2(right - galley.size().x - 12.0, y - 11.0),
            vec2(galley.size().x + 12.0, 22.0),
        );
        let resp = ui.interact(b, ui.id().with(("list_btn", title)), Sense::click());
        if resp.hovered() {
            p.rect_filled(b, t.radius_sm, t.hover);
        }
        p.galley(
            pos2(b.left() + 6.0, y - galley.size().y / 2.0),
            galley,
            t.accent,
        );
        all_clicked = resp.clicked();
        right = b.left() - 2.0;
    }
    let mut clicked = None;
    for (i, (icon, tooltip, enabled)) in actions.iter().enumerate().rev() {
        let b = Rect::from_min_size(pos2(right - 22.0, y - 11.0), vec2(22.0, 22.0));
        let resp = ui
            .interact(
                b,
                ui.id().with(("list_action", title, i)),
                if *enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_text(crate::i18n::tr(tooltip));
        if *enabled && resp.hovered() {
            p.rect_filled(b, t.radius_sm, t.hover);
        }
        icons::paint(
            ui,
            b,
            icon,
            14.0,
            if *enabled { t.accent } else { t.text_faint },
        );
        if *enabled && resp.clicked() {
            clicked = Some(i);
        }
        right = b.left() - 2.0;
    }
    let text_painter = p.with_clip_rect(Rect::from_min_max(
        rect.min,
        pos2(right.max(rect.left()), rect.bottom()),
    ));
    let label = text_painter.text(
        pos2(rect.left() + 12.0, y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(title),
        theme::semibold(11.0),
        t.text_dim,
    );
    text_painter.text(
        pos2(label.right() + 8.0, y),
        Align2::LEFT_CENTER,
        count.to_string(),
        theme::medium(11.0),
        t.text_faint,
    );
    (all_clicked, clicked)
}

fn empty_hint(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(text),
        egui::FontId::proportional(11.5),
        t.text_faint,
    );
}

impl Reword {
    /// The summary, then the description after a blank line.
    fn message(&self) -> String {
        let (subject, body) = (self.subject.trim(), self.body.trim());
        if body.is_empty() {
            subject.to_owned()
        } else {
            format!("{subject}\n\n{body}")
        }
    }
}

/// The summary and description being edited, with Save and Cancel: `Some(true)` to save,
/// `Some(false)` to cancel.
fn reword_editor(ui: &mut Ui, reword: &mut Reword) -> Option<bool> {
    let t = Tokens::get(ui.ctx());
    let summary = ui.add(
        egui::TextEdit::singleline(&mut reword.subject)
            .font(theme::semibold(14.0))
            .hint_text(crate::i18n::tr("Summary"))
            .desired_width(f32::INFINITY),
    );
    if reword.focus {
        summary.request_focus();
        reword.focus = false;
    }
    ui.add_space(4.0);
    ui.add(
        egui::TextEdit::multiline(&mut reword.body)
            .hint_text(crate::i18n::tr("Description (optional)"))
            .desired_rows(4)
            .desired_width(f32::INFINITY),
    );
    ui.add_space(6.0);
    let can_save = !reword.subject.trim().is_empty();
    let (save_keys, cancel_keys) = ui.input(|i| {
        (
            i.modifiers.command && i.key_pressed(Key::Enter),
            i.key_pressed(Key::Escape),
        )
    });
    let mut out = None;
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Save message", can_save, 110.0).clicked() {
            out = Some(true);
        }
        if ui.button(crate::i18n::tr("Cancel")).clicked() {
            out = Some(false);
        }
        ui.label(
            RichText::new(crate::i18n::tr("Ctrl+Enter saves · Esc cancels"))
                .small()
                .color(t.text_faint),
        );
    });
    if save_keys && can_save {
        out = Some(true);
    } else if cancel_keys {
        out = Some(false);
    }
    out
}

#[cfg(test)]
mod filename_search_tests {
    use super::filename_matches;

    #[test]
    fn matches_file_name_but_not_its_directory() {
        assert!(filename_matches("src/Folder/Report.RS", "report"));
        assert!(filename_matches("src/Folder/Report.RS", ".rs"));
        assert!(!filename_matches("src/Folder/Report.RS", "folder"));
        assert!(!filename_matches("src/Folder/Report.RS", "src/"));
        assert!(filename_matches("src/Folder/Report.RS", ""));
    }
}

#[cfg(test)]
mod work_selection_tests {
    use super::*;

    #[test]
    fn folder_selection_includes_descendants_and_preserves_other_files() -> Result<(), &'static str>
    {
        let files: Vec<_> = ["src/a.rs", "src/sub/b.rs", "other/c.rs"]
            .into_iter()
            .map(|path| StatusFile {
                path: path.to_owned(),
                old_path: None,
                code: 'M',
                area: Area::Unstaged,
            })
            .collect();
        let tree = WorkTree::build(&files);
        let folder = tree.folders.get("src").ok_or("missing folder")?;
        let mut selected = std::collections::BTreeSet::from(["other/c.rs".to_owned()]);
        let paths = folder.paths();
        set_folder_selection(&paths, &mut selected, true);
        assert_eq!(selected.len(), 3);
        set_folder_selection(&paths, &mut selected, false);
        assert_eq!(
            selected,
            std::collections::BTreeSet::from(["other/c.rs".to_owned()])
        );
        Ok(())
    }

    #[test]
    fn selected_and_discard_operations_use_literal_paths() -> Result<(), Box<dyn std::error::Error>>
    {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let repo =
            std::env::temp_dir().join(format!("ramal-selection-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&repo)?;
        let run = |args: &[&str]| crate::git::run(Some(&repo), args);
        run(&["init", "-q"])?;
        run(&["config", "user.name", "Test"])?;
        run(&["config", "user.email", "test@example.org"])?;
        std::fs::write(repo.join("a[1].txt"), "initial")?;
        std::fs::write(repo.join("a1.txt"), "initial")?;
        run(&["add", "--all"])?;
        run(&["commit", "-qm", "initial"])?;
        std::fs::write(repo.join("a[1].txt"), "changed")?;
        std::fs::write(repo.join("a1.txt"), "changed")?;
        let Action::Ops { ops, .. } =
            literal_stage_action("Stage selected", vec![vec!["add", "--", "a[1].txt"]])
        else {
            return Err("unexpected action".into());
        };
        for step in ops {
            run(&step.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        assert_eq!(
            run(&["diff", "--cached", "--name-only"])?.trim(),
            "a[1].txt"
        );
        let Action::Ops { ops, .. } =
            literal_stage_action("Unstage selected", vec![unstage_args("HEAD", "a[1].txt")])
        else {
            return Err("unexpected action".into());
        };
        for step in ops {
            run(&step.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        assert!(run(&["diff", "--cached", "--name-only"])?.trim().is_empty());
        std::fs::write(repo.join("new[1].txt"), "new")?;
        std::fs::write(repo.join("new1.txt"), "untouched")?;
        let files = vec![
            StatusFile {
                path: "a[1].txt".into(),
                old_path: None,
                code: 'M',
                area: Area::Unstaged,
            },
            StatusFile {
                path: "new[1].txt".into(),
                old_path: None,
                code: '?',
                area: Area::Untracked,
            },
        ];
        let Dialog::Confirm { ops, .. } = discard_all_dialog(&files) else {
            return Err("unexpected dialog".into());
        };
        for step in ops {
            run(&step.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        assert_eq!(std::fs::read_to_string(repo.join("a[1].txt"))?, "initial");
        assert_eq!(std::fs::read_to_string(repo.join("a1.txt"))?, "changed");
        assert!(!repo.join("new[1].txt").exists());
        assert!(repo.join("new1.txt").exists());
        std::fs::remove_dir_all(repo)?;
        Ok(())
    }
}

#[cfg(test)]
mod cherry_pick_reference_tests {
    use super::{cherry_pick_reference, has_cherry_pick_reference};

    #[test]
    fn recognizes_full_git_trailers_and_multiple_sources() {
        let first = "0123456789abcdef0123456789abcdef01234567";
        let second = "a".repeat(64);
        let body = format!(
            "Description\n\n(cherry picked from commit {first})\n\n(cherry picked from commit {second})"
        );
        assert_eq!(
            cherry_pick_reference(&body).map(|(_, hash, _)| hash),
            Some(first)
        );
        assert!(has_cherry_pick_reference(&body, &second));
        assert!(!has_cherry_pick_reference(&body, &"b".repeat(64)));
        assert!(cherry_pick_reference("(cherry picked from commit deadbeef)").is_none());
        assert!(
            cherry_pick_reference(&format!("text (cherry picked from commit {first})")).is_none()
        );
    }
}
