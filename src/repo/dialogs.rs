//! Modal dialogs: create a branch, confirm a destructive operation.

use std::path::{Path, PathBuf};

use egui::{Key, RichText};

use super::widgets;
use super::{Action, Refresh, RepoTab, Undo};
use crate::commit_messages::{Entry, Origin};
use crate::theme::{self, Tokens};

pub enum Dialog {
    CreateBranch {
        /// Commit the branch starts at.
        at: String,
        /// How to show `at` (branch name or short hash).
        at_label: String,
        name: String,
        prefix: String,
        checkout: bool,
        focus: bool,
    },
    CherryPick {
        hash: String,
        include_source: bool,
    },
    DroppedCommit {
        source: String,
        tip: String,
        branches: Vec<String>,
        selected: usize,
        merge: bool,
        no_commit: bool,
        include_source: bool,
        source_is_merge: bool,
    },
    AddWorktree {
        /// The repository, to suggest a folder next to it.
        repo: PathBuf,
        path: String,
        /// The user typed a path; stop suggesting one.
        path_edited: bool,
        /// Create a new branch instead of checking out an existing one.
        new_branch: bool,
        branch: String,
        new_name: String,
        new_prefix: String,
        /// Where a new branch starts (HEAD's commit).
        base: String,
        focus: bool,
    },
    Confirm {
        title: String,
        body: String,
        button: String,
        ops: Vec<Vec<String>>,
        /// An optional checkbox (label, ops to run instead when ticked), e.g. force delete.
        alternative: Option<(String, Vec<Vec<String>>)>,
        use_alternative: bool,
        refresh: Refresh,
        undo: Undo,
    },
    Stash {
        message: String,
        focus: bool,
        files: Vec<super::patch::PatchFile>,
        snapshot: crate::git::WorkStatus,
    },
    Tag {
        at: String,
        at_label: String,
        name: String,
        message: String,
        /// Remote to push the tag to, if any.
        remote: Option<String>,
        push: bool,
        focus: bool,
    },
    RenameBranch {
        old: String,
        new: String,
        focus: bool,
    },
    /// Add a remote (`original` = None) or edit one's name and URL.
    Remote {
        original: Option<(String, String)>,
        name: String,
        url: String,
        focus: bool,
    },
    /// Username and password / token for an HTTPS remote that asked for them.
    Credentials {
        url: String,
        /// The last ones typed were refused.
        refused: bool,
        username: String,
        password: String,
        focus: bool,
    },
    CreatePr {
        noun: String,
        branch: String,
        base: String,
        base_suggestions_open: bool,
        title: String,
        body: String,
        draft: bool,
        focus: bool,
    },
    /// Merge a branch with a message the user writes, adding earlier messages from the
    /// branch's commits or from Ramal's history.
    MergeMessage {
        branch: String,
        current: String,
        summary: String,
        body: String,
        suggestions: Vec<(Origin, Entry)>,
        no_ff: bool,
        focus: bool,
    },
    CreatePublishedPr {
        source_remote: String,
        target_remote: String,
        branch: String,
        base: String,
        title: String,
        body: String,
        focus: bool,
        ai: PrAi,
    },
}

impl Dialog {
    pub fn create_branch(at: &str, at_label: &str) -> Self {
        Dialog::CreateBranch {
            at: at.to_owned(),
            at_label: at_label.to_owned(),
            name: String::new(),
            prefix: String::new(),
            checkout: true,
            focus: true,
        }
    }

    /// The merge dialog, offering the messages of the commits `current..branch` first and then
    /// the messages written in Ramal in this repository.
    pub fn merge_message(repo: &Path, branch: &str, current: &str, history: &[Entry]) -> Self {
        let mut suggestions: Vec<(Origin, Entry)> =
            crate::commit_messages::branch_messages(repo, current, branch)
                .unwrap_or_default()
                .into_iter()
                .map(|entry| (Origin::Branch, entry))
                .collect();
        suggestions.extend(
            history
                .iter()
                .cloned()
                .map(|entry| (Origin::History, entry)),
        );
        Dialog::MergeMessage {
            branch: branch.to_owned(),
            current: current.to_owned(),
            summary: format!("Merge branch '{branch}' into {current}"),
            body: String::new(),
            suggestions,
            no_ff: true,
            focus: true,
        }
    }

    pub fn cherry_pick(hash: &str) -> Self {
        Dialog::CherryPick {
            hash: hash.to_owned(),
            include_source: true,
        }
    }

    pub fn confirm(
        title: &str,
        body: String,
        button: &str,
        ops: Vec<Vec<String>>,
        alternative: Option<(String, Vec<Vec<String>>)>,
    ) -> Self {
        Dialog::Confirm {
            title: title.to_owned(),
            body,
            button: button.to_owned(),
            ops,
            alternative,
            use_alternative: false,
            refresh: Refresh::All,
            undo: Undo::None,
        }
    }

    /// Makes a confirmed operation undoable.
    pub fn undo(mut self, how: Undo) -> Self {
        if let Dialog::Confirm { undo, .. } = &mut self {
            *undo = how;
        }
        self
    }

    pub fn credentials(url: &str, refused: bool) -> Self {
        Dialog::Credentials {
            url: url.to_owned(),
            refused,
            username: String::new(),
            password: String::new(),
            focus: true,
        }
    }

    pub fn stash(status: &crate::git::WorkStatus) -> Self {
        Dialog::Stash {
            message: String::new(),
            focus: true,
            files: super::patch::files(status),
            snapshot: status.clone(),
        }
    }

    pub fn tag(at: &str, at_label: &str, remote: Option<String>) -> Self {
        Dialog::Tag {
            at: at.to_owned(),
            at_label: at_label.to_owned(),
            name: String::new(),
            message: String::new(),
            remote,
            push: false,
            focus: true,
        }
    }

    pub fn rename_branch(old: &str) -> Self {
        Dialog::RenameBranch {
            old: old.to_owned(),
            new: old.to_owned(),
            focus: true,
        }
    }

    pub fn remote(original: Option<(String, String)>) -> Self {
        let (name, url) = original.clone().unwrap_or_default();
        Dialog::Remote {
            original,
            name,
            url,
            focus: true,
        }
    }

    pub fn create_pr(noun: &str, branch: &str, base: &str, title: &str) -> Self {
        Dialog::CreatePr {
            noun: noun.to_owned(),
            branch: branch.to_owned(),
            base: base.to_owned(),
            base_suggestions_open: false,
            title: title.to_owned(),
            body: String::new(),
            draft: false,
            focus: true,
        }
    }

    /// Add a worktree, checking out `branch` (or a new branch from `base` when `None`).
    pub fn add_worktree(repo: &Path, branch: Option<&str>, base: &str) -> Self {
        let mut dialog = Dialog::AddWorktree {
            repo: repo.to_path_buf(),
            path: String::new(),
            path_edited: false,
            new_branch: branch.is_none(),
            branch: branch.unwrap_or_default().to_owned(),
            new_name: String::new(),
            new_prefix: String::new(),
            base: base.to_owned(),
            focus: true,
        };
        dialog.suggest_path();
        dialog
    }

    /// A folder beside the repository named after the branch: `app` + `feature/x` → `app-feature-x`.
    fn suggest_path(&mut self) {
        if let Dialog::AddWorktree {
            repo,
            path,
            path_edited: false,
            new_branch,
            branch,
            new_name,
            new_prefix,
            ..
        } = self
        {
            let name = if *new_branch {
                format!("{new_prefix}{new_name}")
            } else {
                branch.clone()
            };
            let repo_name = repo
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "worktree".to_owned());
            let folder = if name.trim().is_empty() {
                format!("{repo_name}-worktree")
            } else {
                format!("{repo_name}-{}", name.trim().replace(['/', '\\', ' '], "-"))
            };
            let parent = repo.parent().unwrap_or(repo.as_path());
            *path = parent.join(folder).display().to_string();
        }
    }

    pub fn refresh(mut self, what: Refresh) -> Self {
        if let Dialog::Confirm { refresh, .. } = &mut self {
            *refresh = what;
        }
        self
    }
}

enum Outcome {
    Open,
    /// Still open; the branch changed, so suggest a folder again.
    Suggest,
    Cancel,
    Done(Action),
}

impl RepoTab {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let pr_remote = self.default_remote();
        let branch_rules = if let Some(rules) = crate::enterprise::branch_names(ctx) {
            rules
        } else if self.branch_names_load_failed {
            Vec::new()
        } else {
            self.branch_names
                .clone()
                .unwrap_or_else(|| crate::settings::Settings::get(ctx).branch_names)
        };
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let t = Tokens::get(ctx);
        let modal = theme::modal(ctx, egui::Id::new("ramal-dialog"));

        let local = &self.refs.local;
        let worktrees = &self.worktrees;
        // What a new branch's undo checks out again.
        let previous = self
            .refs
            .current
            .clone()
            .unwrap_or_else(|| self.refs.head.clone());
        let response = modal.show(ctx, |ui| {
            ui.set_width(if matches!(dialog, Dialog::CreatePublishedPr { .. }) { 500.0 } else { 380.0 });
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            match dialog {
                Dialog::CreateBranch {
                    at,
                    at_label,
                    name,
                    prefix,
                    checkout,
                    focus,
                } => {
                    ui.label(RichText::new(crate::i18n::tr("Create branch")).font(theme::semibold(15.0)));
                    ui.label(RichText::new(crate::i18n::message("Starting at {ref}", &[("ref", at_label)])).color(t.text_dim));
                    ui.add_space(10.0);
                    let options: Vec<&str> = branch_rules.iter().map(String::as_str).filter(|rule| crate::branch_names::valid_rule(rule)).collect();
                    if !options.contains(&prefix.as_str()) { *prefix = options.first().copied().unwrap_or_default().to_owned(); }
                    egui::ComboBox::from_id_salt("branch-name-prefix")
                        .selected_text(if prefix.is_empty() { crate::i18n::tr("No valid branch names configured") } else { prefix.as_str() })
                        .show_ui(ui, |ui| {
                            for option in &options { ui.selectable_value(prefix, (*option).to_owned(), *option); }
                        });
                    if prefix.ends_with('/') {
                        let edit = ui.add(egui::TextEdit::singleline(name)
                            .hint_text(crate::i18n::tr("Branch name"))
                            .desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
                        if *focus { edit.request_focus(); *focus = false; }
                    }
                    let valid = crate::branch_names::valid_name(prefix, if prefix.ends_with('/') { name } else { "" });
                    if !valid && !name.is_empty() {
                        ui.colored_label(t.warning, crate::i18n::tr("Use letters, numbers and hyphens; the name cannot start with a hyphen."));
                    }
                    ui.add_space(6.0);
                    ui.checkbox(checkout, crate::i18n::tr("Check it out"));
                    ui.add_space(12.0);
                    let mut outcome = Outcome::Open;
                    ui.horizontal(|ui| {
                        if widgets::primary_button(ui, "Create", valid, 90.0).clicked()
                            || (enter && valid)
                        {
                            let name = if prefix.ends_with('/') { format!("{prefix}{name}") } else { prefix.clone() };
                            let source = local.iter().find(|b| b.name == previous).map(|b| b.name.clone());
                            crate::branch_history::record_created(&self.path, &name, at, source);
                            let args: Vec<String> = if *checkout {
                                vec!["switch".into(), "-c".into(), name.clone(), at.clone()]
                            } else {
                                vec!["branch".into(), name.clone(), at.clone()]
                            };
                            let mut undo = Vec::new();
                            if *checkout && !previous.is_empty() {
                                undo.push(vec!["checkout".to_owned(), previous.clone()]);
                            }
                            undo.push(vec!["branch".to_owned(), "-D".to_owned(), name.clone()]);
                            outcome = Outcome::Done(Action::UndoableOps {
                                label: crate::i18n::message("Create branch {name}", &[("name", &name)]),
                                ops: vec![args.clone()],
                                refresh: Refresh::All,
                                undo: Undo::Custom { undo, redo: vec![args] },
                            });
                        }
                        if widgets::secondary_button(ui, "Cancel", true, 80.0)
                            .clicked()
                        {
                            outcome = Outcome::Cancel;
                        }
                    });
                    outcome
                }
                Dialog::CherryPick { hash, include_source } => {
                    ui.label(RichText::new(crate::i18n::tr("Cherry-pick commit")).font(theme::semibold(15.0)));
                    ui.label(RichText::new(hash.as_str()).font(theme::mono(12.0)).color(t.text_dim));
                    ui.add_space(10.0);
                    ui.checkbox(include_source, crate::i18n::tr("Include source commit reference"));
                    ui.add_space(14.0);
                    buttons(ui, "Cherry-pick", true, enter, || {
                        let args = cherry_pick_args(hash, *include_source);
                        Action::UndoableOps {
                            label: crate::i18n::message("Cherry-pick {hash}", &[("hash", super::short(hash))]),
                            ops: vec![args],
                            refresh: Refresh::All,
                            undo: Undo::HeadMove { mode: "--keep" },
                        }
                    })
                }
                Dialog::DroppedCommit { source, tip, branches, selected, merge, no_commit, include_source, source_is_merge } => {
                    ui.label(RichText::new(crate::i18n::tr("Apply commit to branch")).font(theme::semibold(15.0)));
                    ui.label(RichText::new(source.as_str()).font(theme::mono(12.0)).color(t.text_dim));
                    ui.add_space(8.0);
                    ui.label(crate::i18n::tr("Destination branch"));
                    for (index, branch) in branches.iter().enumerate() {
                        ui.radio_value(selected, index, branch);
                    }
                    ui.add_space(8.0);
                    ui.radio_value(merge, true, crate::i18n::tr("Merge"));
                    ui.add_enabled_ui(!*source_is_merge, |ui| {
                        ui.radio_value(merge, false, crate::i18n::tr("Cherry-pick"));
                    });
                    if *source_is_merge {
                        ui.label(crate::i18n::tr("Cherry-picking a merge commit requires choosing a mainline parent."));
                    }
                    if *merge {
                        ui.checkbox(no_commit, crate::i18n::tr("Prepare merge without committing"));
                        if *no_commit {
                            ui.label(crate::i18n::tr("The merge changes the working tree and index; resolve conflicts and commit or abort it."));
                        }
                    } else {
                        ui.checkbox(include_source, crate::i18n::tr("Include source commit reference"));
                    }
                    if branches.get(*selected).is_some_and(|b| self.refs.current.as_ref() != Some(b)) {
                        ui.label(crate::i18n::tr("Ramal will switch to the destination branch before applying the operation, and stay there if it fails."));
                    }
                    ui.label(crate::i18n::tr("The working tree must be clean and no operation can be in progress."));
                    ui.add_space(12.0);
                    let valid = branches.get(*selected).is_some();
                    buttons(ui, "Apply", valid, enter, || Action::ApplyDraggedCommit {
                        source: source.clone(), branch: branches[*selected].clone(), expected_tip: tip.clone(),
                        merge: *merge, no_commit: *no_commit, include_source: *include_source,
                    })
                }
                Dialog::AddWorktree {
                    path,
                    path_edited,
                    new_branch,
                    branch,
                    new_name,
                    new_prefix,
                    base,
                    focus,
                    ..
                } => {
                    ui.label(RichText::new(crate::i18n::tr("Add worktree")).font(theme::semibold(15.0)));
                    ui.label(
                        RichText::new(
                            crate::i18n::tr("A second working folder of this repository, on its own branch."),
                        )
                        .color(t.text_dim),
                    );
                    ui.add_space(10.0);
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        changed |= ui
                            .radio_value(new_branch, false, crate::i18n::tr("Existing branch"))
                            .changed();
                        changed |= ui.radio_value(new_branch, true, crate::i18n::tr("New branch")).changed();
                    });
                    ui.add_space(4.0);
                    if *new_branch {
                        let options: Vec<&str> = branch_rules.iter().map(String::as_str).filter(|rule| crate::branch_names::valid_rule(rule)).collect();
                        if !options.contains(&new_prefix.as_str()) { *new_prefix = options.first().copied().unwrap_or_default().to_owned(); }
                        egui::ComboBox::from_id_salt("worktree-branch-prefix")
                            .selected_text(if new_prefix.is_empty() { crate::i18n::tr("No valid branch names configured") } else { new_prefix.as_str() })
                            .show_ui(ui, |ui| { for option in &options { changed |= ui.selectable_value(new_prefix, (*option).to_owned(), *option).changed(); } });
                        if new_prefix.ends_with('/') {
                            let edit = ui.add(egui::TextEdit::singleline(new_name).hint_text(crate::i18n::tr("Branch name")).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
                            if *focus { edit.request_focus(); *focus = false; }
                            changed |= edit.changed();
                            if !new_name.is_empty() && !crate::branch_names::valid_name(new_prefix, new_name) {
                                ui.colored_label(t.warning, crate::i18n::tr("Use letters, numbers and hyphens; the name cannot start with a hyphen."));
                            }
                        }

                        ui.label(
                            RichText::new(format!(
                                "Starting at HEAD ({})",
                                base.get(..8).unwrap_or(base)
                            ))
                            .color(t.text_faint)
                            .small(),
                        );
                    } else {
                        // Branches that aren't checked out in any worktree yet.
                        let busy: Vec<&str> = worktrees
                            .iter()
                            .filter_map(|w| w.branch.as_deref())
                            .collect();
                        let free: Vec<&str> = local
                            .iter()
                            .map(|b| b.name.as_str())
                            .filter(|n| !busy.contains(n))
                            .collect();
                        egui::ComboBox::from_id_salt("worktree-branch")
                            .width(ui.available_width())
                            .selected_text(if branch.is_empty() {
                                crate::i18n::tr("Choose a branch")
                            } else {
                                branch.as_str()
                            })
                            .show_ui(ui, |ui| {
                                for name in &free {
                                    if ui.selectable_label(branch == name, *name).clicked() {
                                        *branch = (*name).to_owned();
                                        changed = true;
                                    }
                                }
                                if free.is_empty() {
                                    ui.label(
                                        RichText::new(crate::i18n::tr("Every branch is checked out somewhere"))
                                            .color(t.text_faint),
                                    );
                                }
                            });
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new(crate::i18n::tr("Folder")).color(t.text_dim).small());
                    ui.horizontal(|ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(path)
                                .desired_width(ui.available_width() - 90.0)
                                .margin(egui::Margin::symmetric(8, 6)),
                        );
                        if edit.changed() {
                            *path_edited = true;
                        }
                        if ui
                            .add(egui::Button::new(crate::i18n::tr("Browse…")).min_size(egui::vec2(80.0, 28.0)))
                            .clicked()
                        {
                            match crate::desktop_integration::pick_folder("Worktree folder", crate::settings::Settings::get(ctx).wsl_integration, None) {
                                Ok(Some(dir)) => {
                                    *path = dir.display().to_string();
                                    *path_edited = true;
                                }
                                Ok(None) => {},
                                Err(e) => self.status = Some((e, true)),
                            }
                        }
                    });
                    ui.add_space(12.0);
                    let name_ok = if *new_branch {
                        crate::branch_names::valid_name(new_prefix, if new_prefix.ends_with('/') { new_name } else { "" })
                    } else {
                        !branch.is_empty()
                    };
                    let valid = name_ok && !path.trim().is_empty();
                    let mut outcome = Outcome::Open;
                    ui.horizontal(|ui| {
                        if widgets::primary_button(ui, "Add", valid, 90.0).clicked()
                            || (enter && valid)
                        {
                            let path = path.trim().to_owned();
                            let args: Vec<String> = if *new_branch {
                                vec![
                                    "worktree".into(),
                                    "add".into(),
                                    "-b".into(),
                                    if new_prefix.ends_with('/') { format!("{new_prefix}{new_name}") } else { new_prefix.clone() },
                                    path.clone(),
                                    base.clone(),
                                ]
                            } else {
                                vec![
                                    "worktree".into(),
                                    "add".into(),
                                    path.clone(),
                                    branch.clone(),
                                ]
                            };
                            outcome = Outcome::Done(Action::Ops {
                                label: "Add worktree".to_owned(),
                                ops: vec![args],
                                refresh: Refresh::All,
                            });
                        }
                        if widgets::secondary_button(ui, "Cancel", true, 80.0)
                            .clicked()
                        {
                            outcome = Outcome::Cancel;
                        }
                    });
                    if changed {
                        outcome = match outcome {
                            Outcome::Open => Outcome::Suggest,
                            other => other,
                        };
                    }
                    outcome
                }
                Dialog::Stash { message, focus, files, snapshot } => {
                    title(ui, "Stash changes", "Choose which files to stash, including untracked files.", &t);
                    field(ui, message, "Message (optional)", focus);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Select all")).clicked() { for f in files.iter_mut() { f.selected = true; } }
                        if ui.button(crate::i18n::tr("Select none")).clicked() { for f in files.iter_mut() { f.selected = false; } }
                    });
                    egui::ScrollArea::vertical().id_salt("stash-files").max_height(220.0).show(ui, |ui| {
                        for file in files.iter_mut() {
                            ui.checkbox(&mut file.selected, &file.path)
                                .on_hover_text(file.old_paths.first().map_or_else(|| file.path.clone(), |old| format!("{old} → {}", file.path)));
                        }
                    });
                    let selection = super::stash_selection(snapshot, files);
                    if let Err(error) = &selection {
                        ui.colored_label(t.warning, crate::i18n::tr(error));
                    }
                    ui.add_space(8.0);
                    let valid = selection.is_ok();
                    buttons(ui, "Stash", valid, enter, || Action::StashPush {
                        message: message.trim().to_owned(),
                        paths: selection.unwrap_or_default(),
                        snapshot: snapshot.clone(),
                    })
                }
                Dialog::MergeMessage {
                    branch,
                    current,
                    summary,
                    body,
                    suggestions,
                    no_ff,
                    focus,
                } => {
                    let sub = crate::i18n::message(
                        "Merge {branch} into {current}",
                        &[("branch", branch.as_str()), ("current", current.as_str())],
                    );
                    title(ui, "Merge with message", &sub, &t);
                    let summary_edit = field(ui, summary, "Summary", focus);
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::multiline(body)
                            .hint_text(crate::i18n::tr("Description (optional)"))
                            .desired_width(f32::INFINITY)
                            .desired_rows(4)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(crate::i18n::tr("Messages to add to the description"))
                            .font(theme::semibold(12.0))
                            .color(t.text_dim),
                    );
                    if suggestions.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::tr(
                                "No earlier messages in this repository yet.",
                            ))
                            .small()
                            .color(t.text_dim),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("merge-suggestions")
                            .max_height(180.0)
                            .show(ui, |ui| {
                                for (origin, entry) in suggestions.iter() {
                                    let text = entry.text();
                                    let added = body.contains(&text);
                                    ui.horizontal(|ui| {
                                        let origin_label = match origin {
                                            Origin::Branch => "From the branch",
                                            Origin::History => "Ramal history",
                                        };
                                        ui.label(
                                            RichText::new(crate::i18n::tr(origin_label))
                                                .small()
                                                .color(t.text_dim),
                                        );
                                        ui.add(
                                            egui::Label::new(entry.summary.as_str()).truncate(),
                                        )
                                        .on_hover_text(text.as_str());
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if added {
                                                    ui.add_enabled(
                                                        false,
                                                        egui::Button::new(crate::i18n::tr("Added")),
                                                    );
                                                } else if ui
                                                    .small_button(crate::i18n::tr("Add"))
                                                    .clicked()
                                                {
                                                    append_message(body, &text);
                                                }
                                            },
                                        );
                                    });
                                }
                            });
                    }
                    ui.add_space(6.0);
                    ui.checkbox(
                        no_ff,
                        crate::i18n::tr("Create a merge commit even if the branch can move forward"),
                    );
                    ui.label(
                        RichText::new(crate::i18n::tr(
                            "Without it Git moves the branch forward and creates no commit, so the message is not used.",
                        ))
                        .small()
                        .color(t.text_dim),
                    );
                    ui.add_space(12.0);
                    let valid = !summary.trim().is_empty();
                    let submit = summary_edit.lost_focus()
                        && ui.input(|i| i.key_pressed(Key::Enter));
                    buttons(ui, "Merge", valid, submit, || Action::MergeWithMessage {
                        branch: branch.clone(),
                        current: current.clone(),
                        summary: summary.trim().to_owned(),
                        body: body.trim().to_owned(),
                        no_ff: *no_ff,
                    })
                }
                Dialog::Tag { at, at_label, name, message, remote, push, focus } => {
                    title(ui, "Create tag", &crate::i18n::message("At {ref}", &[("ref", at_label)]), &t);
                    field(ui, name, "v1.2.0", focus);
                    if name.contains(' ') {
                        *name = name.replace(' ', "-");
                    }
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::multiline(message)
                            .hint_text(crate::i18n::tr("Message (optional: makes an annotated tag)"))
                            .desired_width(f32::INFINITY)
                            .desired_rows(2)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    if let Some(remote) = remote {
                        ui.add_space(4.0);
                        ui.checkbox(push, crate::i18n::tr("Push tag to remote"));
                        egui::ComboBox::from_id_salt("tag-remote").selected_text(remote.as_str()).show_ui(ui, |ui| {
                            for candidate in &self.remotes { ui.selectable_value(remote, candidate.name.clone(), &candidate.name); }
                        });
                    }
                    ui.add_space(8.0);
                    let valid = !name.trim().is_empty();
                    buttons(ui, "Create", valid, enter && !message.contains('\n'), || {
                        let name = name.trim().to_owned();
                        let mut create = vec!["tag".to_owned()];
                        if !message.trim().is_empty() {
                            create.extend(["-a".to_owned(), "-m".to_owned(), message.trim().to_owned()]);
                        }
                        create.extend([name.clone(), at.clone()]);
                        let mut steps = vec![create.clone()];
                        if *push && let Some(remote) = remote {
                            steps.push(vec!["push".to_owned(), remote.clone(), format!("refs/tags/{name}")]);
                        }
                        Action::UndoableOps {
                            label: crate::i18n::message("Create tag {name}", &[("name", &name)]),
                            ops: steps,
                            refresh: Refresh::All,
                            undo: Undo::Custom {
                                undo: vec![vec!["tag".to_owned(), "-d".to_owned(), name.clone()]],
                                redo: vec![create],
                            },
                        }
                    })
                }
                Dialog::RenameBranch { old, new, focus } => {
                    title(ui, "Rename branch", &crate::i18n::message("Renames {branch} on this computer; its remote copy keeps its name.", &[("branch", old)]), &t);
                    field(ui, new, "new-name", focus);
                    if new.contains(' ') {
                        *new = new.replace(' ', "-");
                    }
                    ui.add_space(8.0);
                    let valid = !new.trim().is_empty() && new.trim() != old.as_str();
                    buttons(ui, "Rename", valid, enter, || {
                        let new = new.trim().to_owned();
                        Action::UndoableOps {
                            label: crate::i18n::message("Rename {old} to {new}", &[("old", old), ("new", &new)]),
                            ops: vec![vec!["branch".into(), "-m".into(), old.clone(), new.clone()]],
                            refresh: Refresh::All,
                            undo: Undo::Custom {
                                undo: vec![vec!["branch".into(), "-m".into(), new.clone(), old.clone()]],
                                redo: vec![vec!["branch".into(), "-m".into(), old.clone(), new]],
                            },
                        }
                    })
                }
                Dialog::Remote { original, name, url, focus } => {
                    let heading = if original.is_some() { "Edit remote" } else { "Add remote" };
                    title(ui, heading, "A name (like origin or upstream) and the repository's URL.", &t);
                    field(ui, name, "origin", focus);
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(url)
                            .hint_text("https://github.com/user/repo.git")
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    ui.add_space(8.0);
                    let valid = !name.trim().is_empty() && !url.trim().is_empty();
                    buttons(ui, if original.is_some() { "Save" } else { "Add" }, valid, enter, || {
                        let (name, url) = (name.trim().to_owned(), url.trim().to_owned());
                        let steps = match original {
                            None => vec![
                                vec!["remote".into(), "add".into(), name.clone(), url],
                                vec!["fetch".into(), name.clone()],
                            ],
                            Some((old_name, old_url)) => {
                                let mut steps = Vec::new();
                                if *old_name != name {
                                    steps.push(vec!["remote".into(), "rename".into(), old_name.clone(), name.clone()]);
                                }
                                if *old_url != url {
                                    steps.push(vec!["remote".into(), "set-url".into(), name.clone(), url]);
                                }
                                steps
                            }
                        };
                        Action::Ops {
                            label: crate::i18n::message("Remote {name}", &[("name", &name)]),
                            ops: steps,
                            refresh: Refresh::All,
                        }
                    })
                }
                Dialog::Credentials { url, refused, username, password, focus } => {
                    let host = host_of(url);
                    title(
                        ui,
                        &crate::i18n::message("Sign in to {host}", &[("host", host)]),
                        "git needs a username and password for this remote. Most hosts want a personal access token as the password.",
                        &t,
                    );
                    if *refused {
                        ui.colored_label(t.danger, "Those credentials were refused. Check them and try again.");
                        ui.add_space(6.0);
                    }
                    field(ui, username, "Username", focus);
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(password)
                            .password(true)
                            .hint_text(crate::i18n::tr("Password or token"))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(crate::i18n::tr("Used for this tab until you close it. If git has a credential helper (such as Git Credential Manager), it saves them once they work."))
                            .color(t.text_faint)
                            .small(),
                    );
                    ui.add_space(8.0);
                    let valid = !username.trim().is_empty() && !password.is_empty();
                    buttons(ui, "Sign in", valid, enter, || {
                        Action::SignIn(crate::git::Credentials {
                            username: username.trim().to_owned(),
                            password: password.clone(),
                        })
                    })
                }
                Dialog::CreatePublishedPr { source_remote, target_remote, branch, base, title: pr_title, body, focus, ai } => {
                    ui.label(RichText::new(crate::i18n::tr("Create pull request")).font(theme::semibold(18.0)).color(t.text));
                    ui.add_space(4.0);
                    ui.label(RichText::new(crate::i18n::tr("Choose branches already published to the selected remotes.")).color(t.text_dim));
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(8.0);
                    for (label, selected_remote, selected_branch) in [
                        ("Source", &mut *source_remote, &mut *branch),
                        ("Target", &mut *target_remote, &mut *base),
                    ] {
                        egui::Frame::new().fill(t.chrome).stroke(egui::Stroke::new(1.0, t.separator)).corner_radius(t.radius_sm)
                            .inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(crate::i18n::tr(label)).color(t.text_dim).font(theme::semibold(12.0)));
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt(("pr-remote", label))
                                .selected_text(if selected_remote.is_empty() { crate::i18n::tr("Select remote") } else { selected_remote.as_str() })
                                .show_ui(ui, |ui| {
                                    let host = pr_remote.as_ref()
                                        .and_then(|name| self.remotes.iter().find(|r| &r.name == name))
                                        .and_then(|r| crate::forge::location(&r.url))
                                        .map(|(host, _)| host);
                                    for remote in self.remotes.iter().filter(|r| {
                                        crate::forge::location(&r.url).is_some_and(|(h, _)| Some(&h) == host.as_ref())
                                    }) {
                                        if ui.selectable_value(selected_remote, remote.name.clone(), &remote.name).changed() {
                                            selected_branch.clear();
                                        }
                                    }
                                });
                            let prefix = format!("{selected_remote}/");
                            let names: Vec<&str> = self.refs.remotes.iter()
                                .filter(|(name, _)| name == selected_remote)
                                .flat_map(|(_, branches)| branches)
                                .filter_map(|b| b.name.strip_prefix(&prefix))
                                .filter(|name| *name != "HEAD")
                                .collect();
                            if names.is_empty() {
                                ui.label(crate::i18n::tr("No published branches"));
                            } else {
                                egui::ComboBox::from_id_salt(("pr-branch", label))
                                .selected_text(if selected_branch.is_empty() { crate::i18n::tr("Select branch") } else { selected_branch.as_str() })
                                    .show_ui(ui, |ui| {
                                        for name in names {
                                            ui.selectable_value(selected_branch, name.to_owned(), name);
                                        }
                                    });
                            }
                        });
                        });
                        ui.add_space(4.0);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::tr("Pull request message")).font(theme::semibold(13.0)));
                        let config = crate::settings::Settings::get(ui.ctx()).commit_ai;
                        if config.enabled && config.provider.available() && crate::enterprise::permissions(ui.ctx()).personal_ai && crate::enterprise::permissions(ui.ctx()).pull_requests
                            && ui.add_enabled(ai.receiver.is_none(), egui::Button::new(crate::i18n::tr("Generate with AI"))).clicked() {
                            if !source_remote.is_empty() && !target_remote.is_empty() && !branch.is_empty() && !base.is_empty() {
                                ai.preview = None;
                                ai.error = None;
                                let key = (format!("refs/remotes/{target_remote}/{base}"), format!("refs/remotes/{source_remote}/{branch}"));
                                ai.start_preview(self.path.clone(), key, config, ui.ctx());
                            }
                        }
                    });
                    ai.poll(pr_title, body, &format!("refs/remotes/{target_remote}/{base}"), &format!("refs/remotes/{source_remote}/{branch}"));
                    if let Some(error) = &ai.error { ui.colored_label(t.warning, error); }
                    if ai.receiver.is_some() { ui.spinner(); }
                    if let Some((key, diff, config, size)) = ai.preview.clone() {
                        ui.label(crate::i18n::tr("Review the diff before sending it to AI."));
                        ui.label(crate::i18n::tr("Generated text will replace the title and description."));
                        ui.label(size.label());
                        ui.push_id("pr-ai-preview", |ui| Self::ai_diff_preview(ui, &diff, 160.0));
                        ui.horizontal(|ui| {
                            if widgets::primary_button(ui, "Send to AI", true, 110.0).clicked() {
                                ai.preview = None;
                                ai.start_generate(key, diff, config, ui.ctx());
                            }
                            if widgets::secondary_button(ui, "Cancel", true, 80.0).clicked() { ai.preview = None; }
                        });
                    }
                    field(ui, pr_title, "Title", focus);
                    ui.add(egui::TextEdit::multiline(body).hint_text(crate::i18n::tr("Description"))
                        .desired_width(f32::INFINITY).desired_rows(5));
                    ui.add_space(8.0);
                    let source = self.remotes.iter().find(|r| r.name == *source_remote).cloned();
                    let target = self.remotes.iter().find(|r| r.name == *target_remote).cloned();
                    let published = |remote: &str, branch: &str| {
                        self.refs.remotes.iter().any(|(name, branches)| name == remote &&
                            branches.iter().any(|b| b.name == format!("{remote}/{branch}")))
                    };
                    let valid = !pr_title.trim().is_empty() && source.is_some() && target.is_some()
                        && published(source_remote, branch) && published(target_remote, base)
                        && (source_remote != target_remote || branch != base);
                    buttons(ui, "Create", valid, false, || Action::CreatePublishedPr {
                        source: source.clone(), target: target.clone(), branch: branch.clone(),
                        base: base.clone(), title: pr_title.trim().to_owned(), body: body.trim().to_owned(),
                    })
                }
                Dialog::CreatePr { noun, branch, base, base_suggestions_open, title: pr_title, body, draft, focus } => {
                    title(ui, &crate::i18n::message("Create {noun}", &[("noun", noun)]), &crate::i18n::message("{branch} → {base} (the branch is pushed first)", &[("branch", branch), ("base", base)]), &t);
                    field(ui, pr_title, "Title", focus);
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::multiline(body)
                            .hint_text(crate::i18n::tr("Description"))
                            .desired_width(f32::INFINITY)
                            .desired_rows(5)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    let mut base_clicked_elsewhere = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::tr("Into")).color(t.text_dim));
                        let edit = ui.add(egui::TextEdit::singleline(base).desired_width(160.0));
                        if edit.gained_focus() || edit.clicked() || edit.changed() {
                            *base_suggestions_open = true;
                        }
                        base_clicked_elsewhere = edit.clicked_elsewhere();
                        ui.checkbox(draft, crate::i18n::tr("Draft"));
                    });
                    if *base_suggestions_open {
                        let mut names: Vec<&str> = local.iter().map(|b| b.name.as_str()).collect();
                        names.extend(self.refs.remotes.iter()
                            .filter(|(remote, _)| Some(remote) == pr_remote.as_ref())
                            .flat_map(|(remote, branches)| branches.iter().filter_map(move |b| b.name.strip_prefix(remote.as_str()).and_then(|s| s.strip_prefix('/'))))
                            .filter(|name| *name != "HEAD"));
                        names.sort_unstable();
                        names.dedup();
                        let query = base.to_lowercase();
                        egui::ScrollArea::vertical().id_salt("pr-base-suggestions")
                            .max_height(120.0).show(ui, |ui| {
                                for name in names.into_iter().filter(|name| *name != branch && name.to_lowercase().contains(&query)) {
                                    if ui.selectable_label(false, name).clicked() {
                                        *base = name.to_owned();
                                        *base_suggestions_open = false;
                                    }
                                }
                            });
                        if base_clicked_elsewhere {
                            *base_suggestions_open = false;
                        }
                    }
                    ui.add_space(8.0);
                    let valid = !pr_title.trim().is_empty() && !base.trim().is_empty();
                    buttons(ui, "Create", valid, false, || Action::CreatePr {
                        branch: branch.clone(),
                        base: base.trim().to_owned(),
                        title: pr_title.trim().to_owned(),
                        body: body.trim().to_owned(),
                        draft: *draft,
                    })
                }
                Dialog::Confirm {
                    title,
                    body,
                    button,
                    ops,
                    alternative,
                    use_alternative,
                    refresh,
                    undo,
                } => {
                    ui.label(RichText::new(crate::i18n::tr(title.as_str())).font(theme::semibold(15.0)));
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(crate::i18n::tr(body.as_str())).wrap());
                    if let Some((label, _)) = alternative {
                        ui.add_space(6.0);
                        ui.checkbox(use_alternative, crate::i18n::tr(label.as_str()));
                    }
                    ui.add_space(14.0);
                    let mut outcome = Outcome::Open;
                    ui.horizontal(|ui| {
                        if widgets::danger_button(ui, button, true, 90.0).clicked() {
                            let steps = match (alternative, *use_alternative) {
                                (Some((_, alt)), true) => alt.clone(),
                                _ => ops.clone(),
                            };
                            outcome = Outcome::Done(match undo {
                                Undo::None => Action::Ops {
                                    label: title.clone(),
                                    ops: steps,
                                    refresh: *refresh,
                                },
                                undo => Action::UndoableOps {
                                    label: title.clone(),
                                    ops: steps,
                                    refresh: *refresh,
                                    undo: undo.clone(),
                                },
                            });
                        }
                        if widgets::secondary_button(ui, "Cancel", true, 80.0)
                            .clicked()
                        {
                            outcome = Outcome::Cancel;
                        }
                    });
                    outcome
                }
            }
        });

        match response.inner {
            Outcome::Done(action) => {
                acts.push(action);
                self.dialog = None;
            }
            Outcome::Cancel => self.dialog = None,
            Outcome::Open if response.should_close() => self.dialog = None,
            Outcome::Open => {}
            Outcome::Suggest => dialog.suggest_path(),
        }
    }
}

/// A dialog's heading and one line under it.
/// `github.com` from `https://user@github.com/owner/repo.git`.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
    rest.split(['/', ':'])
        .next()
        .filter(|h| !h.is_empty())
        .unwrap_or("the remote")
}

fn title(ui: &mut egui::Ui, heading: &str, sub: &str, t: &Tokens) {
    ui.label(RichText::new(crate::i18n::tr(heading)).font(theme::semibold(15.0)));
    ui.label(RichText::new(crate::i18n::tr(sub)).color(t.text_dim));
    ui.add_space(10.0);
}

/// A single-line field that takes the keyboard when the dialog opens.
fn field(ui: &mut egui::Ui, text: &mut String, hint: &str, focus: &mut bool) -> egui::Response {
    let edit = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(crate::i18n::tr(hint))
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(8, 6)),
    );
    if *focus {
        edit.request_focus();
        *focus = false;
    }
    edit
}

/// The primary button (also Enter, when `enter`) and Cancel.
fn buttons(
    ui: &mut egui::Ui,
    label: &str,
    valid: bool,
    enter: bool,
    done: impl FnOnce() -> Action,
) -> Outcome {
    let mut outcome = Outcome::Open;
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, label, valid, 90.0).clicked() || (enter && valid) {
            outcome = Outcome::Done(done());
        }
        if widgets::secondary_button(ui, "Cancel", true, 80.0).clicked() {
            outcome = Outcome::Cancel;
        }
    });
    outcome
}

/// Adds a message to the description, after what is already there.
fn append_message(body: &mut String, text: &str) {
    let rest = body.trim_end();
    *body = if rest.is_empty() {
        text.to_owned()
    } else {
        format!("{rest}\n\n{text}")
    };
}

fn cherry_pick_args(hash: &str, include_source: bool) -> Vec<String> {
    let mut args = vec!["cherry-pick".to_owned()];
    if include_source {
        args.push("-x".to_owned());
    }
    args.push(hash.to_owned());
    args
}

#[cfg(test)]
mod cherry_pick_tests {
    use super::{Dialog, cherry_pick_args};
    #[test]
    fn defaults_to_including_source() {
        assert!(matches!(
            Dialog::cherry_pick("abc"),
            Dialog::CherryPick {
                include_source: true,
                ..
            }
        ));
        assert_eq!(cherry_pick_args("abc", true), ["cherry-pick", "-x", "abc"]);
        assert_eq!(cherry_pick_args("abc", false), ["cherry-pick", "abc"]);
    }
}

#[derive(Default)]
pub struct PrAi {
    receiver: Option<std::sync::mpsc::Receiver<PrAiResult>>,
    preview: Option<(
        (String, String),
        String,
        crate::commit_ai::Config,
        crate::commit_ai::DiffSize,
    )>,
    error: Option<String>,
}

enum PrAiResult {
    Preview(
        (String, String),
        Result<(String, crate::commit_ai::Config, crate::commit_ai::DiffSize), String>,
    ),
    Generated(
        (String, String),
        Result<crate::commit_ai::GeneratedMessage, String>,
    ),
}

impl PrAi {
    fn start_preview(
        &mut self,
        repo: PathBuf,
        key: (String, String),
        mut config: crate::commit_ai::Config,
        ctx: &egui::Context,
    ) {
        config.pr_message = true;
        config.format = crate::commit_ai::Format::Traditional;
        let (tx, rx) = std::sync::mpsc::channel();
        self.receiver = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let base = crate::git::merge_base(&repo, &key.0, &key.1)?;
                let paths = crate::git::run(
                    Some(&repo),
                    &[
                        "diff",
                        "--no-ext-diff",
                        "--name-only",
                        "-z",
                        &base,
                        &key.1,
                        "--",
                    ],
                )?;
                if paths.split('\0').any(crate::commit_ai::sensitive) {
                    return Err(
                        "A changed file may contain secrets; generation was stopped.".to_owned(),
                    );
                }
                let diff = crate::git::run(
                    Some(&repo),
                    &[
                        "diff",
                        "--no-ext-diff",
                        "--no-textconv",
                        "--no-color",
                        &base,
                        &key.1,
                        "--",
                    ],
                )?;
                if diff.trim().is_empty() {
                    return Err("No changes between the selected branches.".to_owned());
                }
                let original = diff.len();
                let diff = crate::commit_ai::compact_diff(&diff);
                let size = crate::commit_ai::DiffSize {
                    original,
                    compact: diff.len(),
                };

                Ok((diff, config, size))
            })();
            let _ = tx.send(PrAiResult::Preview(key, result));
            ctx.request_repaint();
        });
    }

    fn start_generate(
        &mut self,
        key: (String, String),
        diff: String,
        config: crate::commit_ai::Config,
        ctx: &egui::Context,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.receiver = Some(rx);
        let ctx = ctx.clone();
        let spanish = crate::i18n::is_spanish();
        std::thread::spawn(move || {
            let result = crate::commit_ai::generate(
                &config,
                &diff,
                spanish,
                &std::sync::atomic::AtomicBool::new(false),
            );
            let _ = tx.send(PrAiResult::Generated(key, result));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, title: &mut String, body: &mut String, base: &str, head: &str) {
        if self
            .preview
            .as_ref()
            .is_some_and(|(key, _, _, _)| key.0 != base || key.1 != head)
        {
            self.preview = None;
        }
        let Some(rx) = &self.receiver else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.error = Some("AI generation failed.".to_owned());
                return;
            }
        };
        self.receiver = None;
        match result {
            PrAiResult::Preview(key, result) if key.0 == base && key.1 == head => match result {
                Ok((diff, config, size)) => self.preview = Some((key, diff, config, size)),
                Err(error) => self.error = Some(error),
            },
            PrAiResult::Generated(key, result) if key.0 == base && key.1 == head => match result {
                Ok(message) => {
                    *title = message.summary;
                    *body = message.description;
                }
                Err(error) => self.error = Some(error),
            },
            _ => {}
        }
    }
}
