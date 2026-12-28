//! Left pane: local branches, remotes and their branches, worktrees, stashes, pull requests,
//! tags.

use egui::{Align2, Rect, Response, Sense, Ui, pos2, vec2};

use super::branch_filter::{Change, local_ref, remote_ref};
use super::widgets;
use super::{
    Action, Dialog, Refresh, RepoTab, Undo, compare_action, fast_forward_action, merge_action, ops,
    rebase_action,
};
use crate::git::{self, Branch};
use crate::icons;
use crate::theme::{self, Tokens};

/// The pane's rows: a little taller than the file lists', 2 px more above and below.
const ROW_H: f32 = widgets::ROW_H + 4.0;

impl RepoTab {
    fn branch_group_header(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        remote: Option<&str>,
        group: &str,
        idle: bool,
    ) -> bool {
        let (open, response) = branch_group_header(ui, remote.unwrap_or("local"), group);
        egui::Popup::context_menu(&response)
            .style(crate::theme::menu_style)
            .show(|ui| {
                let (label, dialog) = match remote {
                    Some(remote) => (
                        "Delete group from remote…",
                        self.remote_group_delete_dialog(remote, group),
                    ),
                    None => (
                        "Delete local branch group…",
                        self.local_group_delete_dialog(group),
                    ),
                };
                if ui
                    .add_enabled(
                        idle && dialog.is_some(),
                        egui::Button::new(crate::i18n::tr(label)),
                    )
                    .clicked()
                    && let Some(dialog) = dialog
                {
                    acts.push(Action::Dialog(dialog));
                }
            });
        open
    }

    fn local_group_delete_dialog(&self, group: &str) -> Option<Dialog> {
        let mut branches = Vec::new();
        let mut protected = 0;
        for branch in &self.refs.local {
            if branch_group(&branch.name).0 != group {
                continue;
            }
            if branch.is_head
                || self
                    .worktrees
                    .iter()
                    .any(|w| w.branch.as_deref() == Some(&branch.name))
            {
                protected += 1;
            } else {
                branches.push((branch.name.clone(), branch.target.clone()));
            }
        }
        if branches.is_empty() {
            return None;
        }
        Some(
            Dialog::confirm(
                "Delete local branch group",
                crate::i18n::message(
                    "Delete {count} local branches under {group}/? Branches checked out in worktrees are skipped ({protected}).",
                    &[("count", &branches.len().to_string()), ("group", group), ("protected", &protected.to_string())],
                ),
                "Delete",
                ops(&[&["branch", "-d"]]),
                Some((
                    "Force, even if it isn't merged (-D)".to_owned(),
                    ops(&[&["branch", "-D"]]),
                )),
            )
            .undo(Undo::BranchGroup(branches)),
        )
    }

    fn remote_group_delete_dialog(&self, remote: &str, group: &str) -> Option<Dialog> {
        let prefix = format!("{remote}/");
        let branches: Vec<&str> = self
            .refs
            .remotes
            .iter()
            .filter(|(name, _)| name == remote)
            .flat_map(|(_, branches)| branches)
            .filter_map(|b| b.name.strip_prefix(&prefix))
            .filter(|name| branch_group(name).0 == group)
            .collect();
        if branches.is_empty() {
            return None;
        }
        let mut command = vec![
            "push".to_owned(),
            "--delete".to_owned(),
            "--".to_owned(),
            remote.to_owned(),
        ];
        command.extend(branches.iter().map(|name| format!("refs/heads/{name}")));
        Some(Dialog::confirm(
            "Delete remote branch group",
            crate::i18n::message(
                "Delete all {count} branches under {group}/ from {remote}? This changes the remote for everyone.",
                &[
                    ("count", &branches.len().to_string()),
                    ("group", group),
                    ("remote", remote),
                ],
            ),
            "Delete",
            vec![command],
            None,
        ))
    }

    pub(super) fn task_link_menu(&self, ui: &mut Ui, acts: &mut Vec<Action>, branch: &str) {
        let settings = crate::settings::Settings::get(ui.ctx());
        let Some(template) =
            crate::task_links::effective(&settings.task_templates, &self.task_template)
        else {
            return;
        };
        let result = crate::task_links::url(template, branch);
        let key = crate::task_links::task_key(branch).unwrap_or("");
        match result {
            Ok(url) => {
                ui.menu_button(format!("{} {key}", crate::i18n::tr("Open task")), |ui| {
                    let configured = format!(
                        "{} ({})",
                        crate::i18n::tr("Configured browser"),
                        crate::i18n::tr(crate::task_links::browser_label(&template.browser))
                    );
                    if ui.button(configured).clicked() {
                        acts.push(Action::OpenTaskUrl(
                            url.clone(),
                            template.browser.clone(),
                            template.custom_browser.clone(),
                        ));
                        ui.close();
                    }
                    for browser in [
                        crate::task_links::Browser::Default,
                        crate::task_links::Browser::Edge,
                        crate::task_links::Browser::Chrome,
                    ] {
                        if ui
                            .button(crate::i18n::tr(crate::task_links::browser_label(&browser)))
                            .clicked()
                        {
                            acts.push(Action::OpenTaskUrl(url.clone(), browser, String::new()));
                            ui.close();
                        }
                    }
                });
            }
            Err(error) => {
                ui.add_enabled(false, egui::Button::new(crate::i18n::tr("Open task")))
                    .on_disabled_hover_text(error);
            }
        }
    }

    pub(super) fn sidebar(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        widgets::panel_header(ui, "Branches", |_| {});
        // Sized like the commit search bar (Ctrl+F).
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            icons::inline(ui, "search", 15.0, t.text_faint);
            ui.add(
                egui::TextEdit::singleline(&mut self.branch_filter)
                    .hint_text(crate::i18n::tr("Filter branches and tags"))
                    .desired_width(ui.available_width() - 10.0)
                    .margin(egui::Margin::symmetric(8, 4)),
            );
        });
        ui.add_space(8.0);

        let filter = self.branch_filter.to_lowercase();
        let matches = |b: &&Branch| filter.is_empty() || b.name.to_lowercase().contains(&filter);
        let idle = self.busy_op.is_none();

        egui::ScrollArea::vertical()
            .id_salt("branches")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                let local: Vec<&Branch> = self.refs.local.iter().filter(matches).collect();
                let count = self.visible_count(local.iter().map(|b| local_ref(&b.name)));
                let (open, add) = widgets::section_with_button(
                    ui,
                    "local",
                    "laptop",
                    "LOCAL",
                    count,
                    true,
                    Some(("plus", "New branch at HEAD…")),
                );
                if add && idle && !self.refs.head.is_empty() {
                    acts.push(Action::Dialog(Dialog::create_branch(
                        &self.refs.head,
                        "HEAD",
                    )));
                }
                if open {
                    let mut local = local;
                    local.sort_by(|a, b| a.name.cmp(&b.name));
                    let mut group = String::new();
                    let mut expanded = true;
                    for b in local {
                        let (prefix, name) = branch_group(&b.name);
                        if prefix != group {
                            group = prefix.to_owned();
                            expanded = group.is_empty()
                                || self.branch_group_header(ui, acts, None, &group, idle);
                        }
                        if expanded {
                            self.local_branch_row(ui, acts, b, name, idle);
                        }
                    }
                }

                self.remotes_section(ui, acts, idle, &filter);
                self.worktree_section(ui, acts, idle);
                self.stash_section(ui, acts, idle);
                self.pr_section(ui, acts, idle);

                let tags: Vec<&Branch> = self.refs.tags.iter().filter(matches).collect();
                if !tags.is_empty()
                    && widgets::section(ui, "tags", "tag", "TAGS", tags.len(), false)
                {
                    for tag in tags {
                        let r = plain_row(ui, "tag", &tag.name, "");
                        if r.clicked() {
                            acts.push(Action::SelectHash(tag.target.clone()));
                        }
                        egui::Popup::context_menu(&r)
                            .style(crate::theme::menu_style)
                            .show(|ui| {
                                if ui.button(crate::i18n::tr("Copy name")).clicked() {
                                    ui.ctx().copy_text(tag.name.clone());
                                }
                                for remote in self.remotes.iter().map(|r| r.name.clone()) {
                                    if ui
                                        .add_enabled(
                                            idle,
                                            egui::Button::new(crate::i18n::message(
                                                "Push to {remote}",
                                                &[("remote", &remote)],
                                            )),
                                        )
                                        .clicked()
                                    {
                                        acts.push(Action::Ops {
                                            label: crate::i18n::message(
                                                "Push tag {tag}",
                                                &[("tag", &tag.name)],
                                            ),
                                            ops: ops(&[&[
                                                "push",
                                                &remote,
                                                &format!("refs/tags/{}", tag.name),
                                            ]]),
                                            refresh: Refresh::All,
                                        });
                                    }
                                    if ui
                                        .add_enabled(
                                            idle,
                                            egui::Button::new(crate::i18n::message(
                                                "Delete from {remote}…",
                                                &[("remote", &remote)],
                                            )),
                                        )
                                        .clicked()
                                    {
                                        acts.push(Action::Dialog(Dialog::confirm(
                                            "Delete remote tag",
                                            crate::i18n::message(
                                                "Delete the tag “{tag}” from {remote}?",
                                                &[("tag", &tag.name), ("remote", &remote)],
                                            ),
                                            "Delete",
                                            ops(&[&[
                                                "push",
                                                &remote,
                                                "--delete",
                                                &format!("refs/tags/{}", tag.name),
                                            ]]),
                                            None,
                                        )));
                                    }
                                }
                                ui.separator();
                                if ui
                                    .add_enabled(
                                        idle,
                                        egui::Button::new(crate::i18n::tr("Delete tag…")),
                                    )
                                    .clicked()
                                {
                                    acts.push(Action::Dialog(
                                        Dialog::confirm(
                                            "Delete tag",
                                            crate::i18n::message(
                                                "Delete the local tag “{tag}”?",
                                                &[("tag", &tag.name)],
                                            ),
                                            "Delete",
                                            ops(&[&["tag", "-d", &tag.name]]),
                                            None,
                                        )
                                        .undo(
                                            Undo::Custom {
                                                undo: ops(&[&["tag", &tag.name, &tag.target]]),
                                                redo: ops(&[&["tag", "-d", &tag.name]]),
                                            },
                                        ),
                                    ));
                                }
                            });
                    }
                }
            });
    }

    fn local_branch_row(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        b: &Branch,
        name: &str,
        idle: bool,
    ) {
        let (ahead, behind) = b.ahead_behind();
        // Checked out in another worktree: git won't check it out here too.
        let elsewhere = self
            .worktrees
            .iter()
            .find(|w| !w.current && w.branch.as_deref() == Some(b.name.as_str()));
        let has_pr = self.prs.iter().any(|p| p.branch == b.name);
        let full = local_ref(&b.name);
        // The checked-out branch is always drawn.
        let eye = (!b.is_head).then(|| self.graph_filter.shows(&full));
        let (r, eye_clicked) = branch_row(
            ui,
            name,
            if b.name.contains('/') {
                GROUP_INDENT
            } else {
                0.0
            },
            b.is_head,
            ahead,
            behind,
            b.upstream_gone(),
            elsewhere.is_some(),
            has_pr,
            eye,
        );
        if eye_clicked {
            acts.push(Action::BranchFilter(Change::Toggle(full)));
        }
        let tip = match (b.upstream.is_empty(), b.upstream_gone()) {
            (true, _) => crate::i18n::tr("Not tracking a remote branch").to_owned(),
            (false, true) => crate::i18n::message(
                "{upstream} was deleted on the remote",
                &[("upstream", &b.upstream)],
            ),
            (false, false) => {
                crate::i18n::message("Tracks {upstream}", &[("upstream", &b.upstream)])
            }
        };
        let r = match elsewhere {
            Some(wt) => r.on_hover_text(format!(
                "{}\n{}\n{}",
                tip,
                crate::i18n::message(
                    "Checked out in worktree {path}",
                    &[("path", &wt.path.display().to_string())]
                ),
                crate::i18n::tr("Double-click to open it")
            )),
            None => r.on_hover_text(format!(
                "{}\n{}",
                tip,
                crate::i18n::tr("Double-click to check out")
            )),
        };
        if r.double_clicked() && elsewhere.is_some() {
            if let Some(wt) = elsewhere {
                acts.push(Action::OpenTab(wt.path.clone()));
            }
        } else if r.double_clicked() && !b.is_head && idle {
            acts.push(Action::Checkout(b.name.clone()));
        } else if r.clicked() {
            acts.push(Action::SelectBranch(b.name.clone(), b.target.clone()));
        }
        egui::Popup::context_menu(&r)
            .style(crate::theme::menu_style)
            .show(|ui| self.branch_menu_items(ui, acts, b, idle));
    }

    /// Hide, show or solo a branch in the graph (`full`: its ref name), at the end of its menus.
    pub(super) fn filter_items(&self, ui: &mut Ui, acts: &mut Vec<Action>, full: &str, head: bool) {
        ui.separator();
        let f = &self.graph_filter;
        if f.shows(full) || head {
            if ui
                .add_enabled(
                    !head,
                    egui::Button::new(crate::i18n::tr("Hide in the graph")),
                )
                .on_disabled_hover_text(crate::i18n::tr("The checked-out branch is always shown"))
                .clicked()
            {
                acts.push(Action::BranchFilter(Change::Toggle(full.to_owned())));
            }
        } else if ui.button(crate::i18n::tr("Show in the graph")).clicked() {
            acts.push(Action::BranchFilter(Change::Toggle(full.to_owned())));
        }
        if f.soloed(full) {
            if ui.button(crate::i18n::tr("Stop soloing")).clicked() {
                acts.push(Action::BranchFilter(Change::Unsolo(full.to_owned())));
            }
        } else if ui
            .button(crate::i18n::tr("Solo"))
            .on_hover_text(crate::i18n::tr(
                "Show only this branch in the graph (and any others soloed)",
            ))
            .clicked()
        {
            acts.push(Action::BranchFilter(Change::Solo(full.to_owned())));
        }
        if f.is_active() && ui.button(crate::i18n::tr("Show all branches")).clicked() {
            acts.push(Action::BranchFilter(Change::Clear));
        }
    }

    /// `shown/total` while the graph hides or solos branches, else the total.
    fn visible_count(&self, refs: impl Iterator<Item = String>) -> String {
        let refs: Vec<String> = refs.collect();
        if !self.graph_filter.is_active() {
            return refs.len().to_string();
        }
        let current = self.refs.current.as_deref().map(local_ref);
        let shown = refs
            .iter()
            .filter(|r| self.graph_filter.shows(r) || current.as_ref() == Some(*r))
            .count();
        format!("{shown}/{}", refs.len())
    }

    /// The menu of a local branch: in the sidebar and in the graph's commit menu.
    pub(super) fn branch_menu_items(
        &self,
        ui: &mut Ui,
        acts: &mut Vec<Action>,
        b: &Branch,
        idle: bool,
    ) {
        self.task_link_menu(ui, acts, &b.name);
        let elsewhere = self
            .worktrees
            .iter()
            .find(|w| !w.current && w.branch.as_deref() == Some(b.name.as_str()));
        if let Some(wt) = elsewhere {
            if ui
                .button(crate::i18n::tr("Open its worktree in a tab"))
                .clicked()
            {
                acts.push(Action::OpenTab(wt.path.clone()));
            }
        } else {
            if widgets::context_menu_item(
                ui,
                crate::i18n::tr("Check out"),
                egui::Key::O,
                !b.is_head && idle,
            ) {
                acts.push(Action::Checkout(b.name.clone()));
            }
            if ui
                .add_enabled(
                    !b.is_head && idle,
                    egui::Button::new(crate::i18n::tr("Check out in a new worktree…")),
                )
                .clicked()
            {
                acts.push(Action::Dialog(Dialog::add_worktree(
                    &self.path,
                    Some(&b.name),
                    &self.refs.head,
                )));
            }
        }
        if !b.is_head {
            let can_update = idle && elsewhere.is_none() && !b.upstream.is_empty();
            if ui
                .add_enabled(
                    can_update,
                    egui::Button::new(crate::i18n::message(
                        "Update {branch} from upstream",
                        &[("branch", &b.name)],
                    )),
                )
                .on_hover_text(crate::i18n::tr(
                    "Fetch the upstream and fast-forward this branch without checking it out",
                ))
                .on_disabled_hover_text(crate::i18n::tr(
                    "Requires an upstream and a branch not checked out in another worktree",
                ))
                .clicked()
            {
                acts.push(Action::PullBranch(b.name.clone()));
            }
        }
        if let Some(current) = self.refs.current.as_deref()
            && !b.is_head
        {
            ui.separator();
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Fast-forward {current} to {branch}",
                        &[("current", current), ("branch", &b.name)],
                    )),
                )
                .clicked()
            {
                acts.push(fast_forward_action(&b.name, current));
            }
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Merge {branch} into {current}",
                        &[("branch", &b.name), ("current", current)],
                    )),
                )
                .clicked()
            {
                acts.push(merge_action(&b.name, current));
            }
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Merge {branch} into {current} with message…",
                        &[("branch", &b.name), ("current", current)],
                    )),
                )
                .clicked()
            {
                acts.push(Action::Dialog(Dialog::merge_message(
                    &self.path,
                    &b.name,
                    current,
                    &self.commit_history,
                )));
            }
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Rebase {current} onto {branch}",
                        &[("current", current), ("branch", &b.name)],
                    )),
                )
                .clicked()
            {
                acts.push(rebase_action(&b.name, current));
            }
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Interactive rebase {current} onto {branch}…",
                        &[("current", current), ("branch", &b.name)],
                    )),
                )
                .clicked()
            {
                acts.push(Action::InteractiveRebase {
                    onto: b.name.clone(),
                    label: b.name.clone(),
                });
            }
            ui.separator();
            super::graph_view::compare_items(ui, acts, &b.name, current);
        }
        // The checked-out branch against the one pull requests usually go to.
        if b.is_head
            && let Some(base) = self.base_ref()
            && base != b.name
        {
            ui.separator();
            if ui
                .button(crate::i18n::message(
                    "Changes {branch} adds to {current}",
                    &[("branch", &b.name), ("current", &base)],
                ))
                .on_hover_text(crate::i18n::tr(
                    "What it changed since the two diverged, as a pull request shows it",
                ))
                .clicked()
            {
                acts.push(compare_action(&base, &b.name, true));
            }
        }
        ui.separator();
        for remote in &self.remotes {
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Push to {remote}",
                        &[("remote", &remote.name)],
                    )),
                )
                .clicked()
            {
                // Explicit destinations must not silently change the branch's upstream.
                let mut push = vec![
                    "push".to_owned(),
                    remote.name.clone(),
                    format!("refs/heads/{0}:refs/heads/{0}", b.name),
                ];
                if b.upstream.is_empty() || b.upstream_gone() {
                    push.insert(1, "-u".to_owned());
                }
                acts.push(Action::Ops {
                    label: crate::i18n::message(
                        "Push {branch} to {remote}",
                        &[("branch", &b.name), ("remote", &remote.name)],
                    ),
                    ops: vec![push],
                    refresh: Refresh::All,
                });
            }
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Force push to {remote}…",
                        &[("remote", &remote.name)],
                    )),
                )
                .clicked()
            {
                acts.push(Action::Dialog(super::force_push_dialog(
                    &b.name,
                    &remote.name,
                )));
                ui.close();
            }
        }
        if crate::enterprise::permissions(ui.ctx()).pull_requests
            && let Some(forge) = self.forge
        {
            let existing = self.prs.iter().find(|p| p.branch == b.name);
            match existing {
                Some(pr) => {
                    if ui
                        .button(crate::i18n::message(
                            "Open {noun} #{number}",
                            &[("noun", forge.noun()), ("number", &pr.number.to_string())],
                        ))
                        .clicked()
                    {
                        acts.push(Action::OpenUrl(pr.url.clone()));
                    }
                }
                None => {
                    if ui
                        .add_enabled(
                            idle,
                            egui::Button::new(crate::i18n::message(
                                "Create {noun}…",
                                &[("noun", forge.noun())],
                            )),
                        )
                        .clicked()
                    {
                        let base = self.default_base();
                        let title = self
                            .history
                            .iter()
                            .find(|c| c.hash == b.target)
                            .map(|c| c.summary.clone())
                            .unwrap_or_default();
                        acts.push(Action::Dialog(Dialog::create_pr(
                            forge.noun(),
                            &b.name,
                            &base,
                            &title,
                        )));
                    }
                }
            }
        }
        ui.separator();
        if widgets::context_menu_item(
            ui,
            crate::i18n::tr("Create branch here…"),
            egui::Key::N,
            true,
        ) {
            acts.push(Action::Dialog(Dialog::create_branch(&b.target, &b.name)));
        }
        if ui.button(crate::i18n::tr("Create tag here…")).clicked() {
            acts.push(Action::Dialog(Dialog::tag(
                &b.target,
                &b.name,
                self.default_remote(),
            )));
        }
        if ui
            .add_enabled(idle, egui::Button::new(crate::i18n::tr("Rename…")))
            .clicked()
        {
            acts.push(Action::Dialog(Dialog::rename_branch(&b.name)));
        }
        if widgets::context_menu_item(ui, crate::i18n::tr("Copy name"), egui::Key::C, true) {
            ui.ctx().copy_text(b.name.clone());
        }
        self.filter_items(ui, acts, &local_ref(&b.name), b.is_head);
        ui.separator();
        if ui
            .add_enabled(
                !b.is_head && idle,
                egui::Button::new(crate::i18n::tr("Delete…")),
            )
            .on_disabled_hover_text(crate::i18n::tr("Can't delete the checked-out branch"))
            .clicked()
        {
            acts.push(Action::Dialog(
                Dialog::confirm(
                    "Delete branch",
                    crate::i18n::message(
                        "Delete the local branch “{branch}”?",
                        &[("branch", &b.name)],
                    ),
                    "Delete",
                    ops(&[&["branch", "-d", &b.name]]),
                    Some((
                        "Force, even if it isn't merged (-D)".to_owned(),
                        ops(&[&["branch", "-D", &b.name]]),
                    )),
                )
                .undo(Undo::Custom {
                    undo: ops(&[&["branch", &b.name, &b.target]]),
                    redo: ops(&[&["branch", "-D", &b.name]]),
                }),
            ));
        }
    }

    /// The branch pull requests go into by default: the remote's HEAD, else main / master.
    /// The branch to compare the current one with: the local default base, or its remote one.
    fn base_ref(&self) -> Option<String> {
        let base = self.default_base();
        if self.refs.local.iter().any(|b| b.name == base) {
            return Some(base);
        }
        let remote = format!("{}/{base}", self.default_remote()?);
        self.refs
            .remotes
            .iter()
            .flat_map(|(_, list)| list)
            .any(|b| b.name == remote)
            .then_some(remote)
    }

    fn default_base(&self) -> String {
        let remote = self.default_remote().unwrap_or_else(|| "origin".to_owned());
        let names: Vec<&str> = self
            .refs
            .remotes
            .iter()
            .filter(|(r, _)| *r == remote)
            .flat_map(|(_, list)| list.iter().map(|b| b.name.as_str()))
            .collect();
        for candidate in ["main", "master", "develop"] {
            if names.contains(&format!("{remote}/{candidate}").as_str()) {
                return candidate.to_owned();
            }
        }
        "main".to_owned()
    }

    fn remotes_section(&self, ui: &mut Ui, acts: &mut Vec<Action>, idle: bool, filter: &str) {
        let t = Tokens::get(ui.ctx());
        let (open, add) = widgets::section_with_button(
            ui,
            "remotes",
            "cloud",
            "REMOTES",
            self.remotes.len(),
            true,
            Some(("plus", "Add a remote…")),
        );
        if add && idle {
            acts.push(Action::Dialog(Dialog::remote(None)));
        }
        if !open {
            return;
        }
        let current = self.refs.current.clone();
        for remote in &self.remotes {
            let branches: Vec<&Branch> = self
                .refs
                .remotes
                .iter()
                .filter(|(r, _)| *r == remote.name)
                .flat_map(|(_, list)| list.iter())
                .filter(|b| filter.is_empty() || b.name.to_lowercase().contains(filter))
                .collect();
            // A collapsible row per remote.
            let id = ui.id().with(("remote-open", &remote.name));
            let mut expanded = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(rect, 0.0, t.hover);
            }
            if r.clicked() {
                expanded = !expanded;
                ui.data_mut(|d| d.insert_temp(id, expanded));
            }
            let y = rect.center().y;
            icons::paint(
                ui,
                Rect::from_center_size(pos2(rect.left() + 24.0, y), vec2(12.0, 12.0)),
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                11.0,
                t.text_faint,
            );
            icons::paint(
                ui,
                Rect::from_center_size(pos2(rect.left() + 40.0, y), vec2(14.0, 14.0)),
                "cloud",
                13.0,
                t.icon,
            );
            let p = ui.painter_at(rect);
            p.text(
                pos2(rect.left() + 54.0, y),
                Align2::LEFT_CENTER,
                &remote.name,
                theme::medium(12.5),
                t.text,
            );
            p.text(
                pos2(rect.right() - 10.0, y),
                Align2::RIGHT_CENTER,
                self.visible_count(branches.iter().map(|b| remote_ref(&b.name))),
                theme::medium(11.0),
                t.text_faint,
            );
            let r = r.on_hover_text(&remote.url);
            egui::Popup::context_menu(&r).style(crate::theme::menu_style).show(|ui| {
                if widgets::context_menu_item(ui, crate::i18n::message("Fetch {remote}", &[("remote", &remote.name)]), egui::Key::F, idle) {
                    acts.push(Action::Ops {
                        label: crate::i18n::message("Fetch {remote}", &[("remote", &remote.name)]),
                        ops: ops(&[&["fetch", "--prune", &remote.name]]),
                        refresh: Refresh::All,
                    });
                }
                if ui.add_enabled(idle, egui::Button::new(crate::i18n::tr("Edit…"))).clicked() {
                    acts.push(Action::Dialog(Dialog::remote(Some((remote.name.clone(), remote.url.clone())))));
                }
                if ui.button(crate::i18n::tr("Copy URL")).clicked() {
                    ui.ctx().copy_text(remote.url.clone());
                }
                ui.separator();
                if ui.add_enabled(idle, egui::Button::new(crate::i18n::tr("Remove…"))).clicked() {
                    acts.push(Action::Dialog(Dialog::confirm(
                        "Remove remote",
                        crate::i18n::message("Remove the remote “{remote}” ({url})? Its branches disappear from this repository; nothing changes on the server.", &[("remote", &remote.name), ("url", &remote.url)]),
                        "Remove",
                        ops(&[&["remote", "remove", &remote.name]]),
                        None,
                    )));
                }
            });
            if !expanded {
                continue;
            }
            let mut branches = branches;
            branches.sort_by(|a, b| a.name.cmp(&b.name));
            let mut group = String::new();
            let mut group_expanded = true;
            for b in branches {
                let short = b
                    .name
                    .strip_prefix(&format!("{}/", remote.name))
                    .unwrap_or(&b.name);
                let (prefix, display_name) = branch_group(short);
                if prefix != group {
                    group = prefix.to_owned();
                    group_expanded = group.is_empty()
                        || self.branch_group_header(ui, acts, Some(&remote.name), &group, idle);
                }
                if !group_expanded {
                    continue;
                }
                let has_pr = self.prs.iter().any(|p| p.branch == short);
                let full = remote_ref(&b.name);
                let (r, eye_clicked) = branch_row_indented(
                    ui,
                    display_name,
                    if prefix.is_empty() { 0.0 } else { GROUP_INDENT },
                    has_pr,
                    self.graph_filter.shows(&full),
                );
                if eye_clicked {
                    acts.push(Action::BranchFilter(Change::Toggle(full.clone())));
                }
                let r = r.on_hover_text(format!(
                    "{}\n{}",
                    b.name,
                    crate::i18n::tr("Double-click to check out")
                ));
                if r.double_clicked() && idle {
                    acts.push(Action::CheckoutRemote(b.name.clone()));
                } else if r.clicked() {
                    acts.push(Action::SelectBranch(b.name.clone(), b.target.clone()));
                }
                egui::Popup::context_menu(&r)
                    .style(crate::theme::menu_style)
                    .show(|ui| {
                        self.task_link_menu(ui, acts, &b.name);
                        if widgets::context_menu_item(ui, crate::i18n::tr("Check out as local branch"), egui::Key::O, idle) {
                            acts.push(Action::CheckoutRemote(b.name.clone()));
                        }
                        if let Some(current) = current.as_deref() {
                            if ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::i18n::message(
                                        "Fast-forward {current} to it",
                                        &[("current", current)],
                                    )),
                                )
                                .clicked()
                            {
                                acts.push(fast_forward_action(&b.name, current));
                            }
                            if ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::i18n::message(
                                        "Merge into {current}",
                                        &[("current", current)],
                                    )),
                                )
                                .clicked()
                            {
                                acts.push(merge_action(&b.name, current));
                            }
                            if ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::i18n::message(
                                        "Rebase {current} onto it",
                                        &[("current", current)],
                                    )),
                                )
                                .clicked()
                            {
                                acts.push(rebase_action(&b.name, current));
                            }
                            ui.separator();
                            super::graph_view::compare_items(ui, acts, &b.name, current);
                            ui.separator();
                        }
                        if ui.button(crate::i18n::tr("Create branch here…")).clicked() {
                            acts.push(Action::Dialog(Dialog::create_branch(&b.target, &b.name)));
                        }
                        ui.separator();
                        if widgets::context_menu_item(ui, crate::i18n::tr("Copy name"), egui::Key::C, true) {
                            ui.ctx().copy_text(b.name.clone());
                        }
                        self.filter_items(ui, acts, &full, false);
                        ui.separator();
                        if ui
                            .add_enabled(
                                idle,
                                egui::Button::new(crate::i18n::tr("Delete from remote…")),
                            )
                            .clicked()
                        {
                            acts.push(Action::Dialog(Dialog::confirm(
                            "Delete remote branch",
                            crate::i18n::message("Delete “{branch}” from {remote}? This changes the remote for everyone.", &[("branch", short), ("remote", &remote.name)]),
                            "Delete",
                            ops(&[&["push", &remote.name, "--delete", short]]),
                            None,
                        )));
                        }
                    });
            }
        }
    }

    fn stash_section(&self, ui: &mut Ui, acts: &mut Vec<Action>, idle: bool) {
        let t = Tokens::get(ui.ctx());
        let (open, add) = widgets::section_with_button(
            ui,
            "stashes",
            "archive",
            "STASHES",
            self.stashes.len(),
            true,
            Some(("plus", "Stash changes…")),
        );
        if add && idle && !self.work.is_clean() {
            acts.push(Action::Dialog(Dialog::stash(&self.work)));
        }
        if !open {
            return;
        }
        let now = git::now();
        for (i, stash) in self.stashes.iter().enumerate() {
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
            if self.stash_view == Some(i) {
                ui.painter().rect_filled(rect, 0.0, t.row_selected);
            } else if r.hovered() {
                ui.painter().rect_filled(rect, 0.0, t.hover);
            }
            let y = rect.center().y;
            icons::paint(
                ui,
                Rect::from_center_size(pos2(rect.left() + 34.0, y), vec2(16.0, 16.0)),
                "archive",
                13.0,
                t.text_faint,
            );
            let p = ui.painter_at(rect);
            p.text(
                pos2(rect.left() + 48.0, y - 7.0),
                Align2::LEFT_CENTER,
                &stash.message,
                egui::FontId::proportional(12.5),
                t.text,
            );
            p.text(
                pos2(rect.left() + 48.0, y + 8.0),
                Align2::LEFT_CENTER,
                format!(
                    "{} · {}",
                    stash.name,
                    crate::i18n::relative_time(stash.time, now)
                ),
                egui::FontId::proportional(11.0),
                t.text_faint,
            );
            if r.clicked() {
                acts.push(Action::SelectStash(i));
            }
            egui::Popup::context_menu(&r)
                .style(crate::theme::menu_style)
                .show(|ui| stash_menu_items(ui, acts, &stash.name, idle));
        }
    }

    fn pr_section(&self, ui: &mut Ui, acts: &mut Vec<Action>, idle: bool) {
        if !crate::enterprise::permissions(ui.ctx()).pull_requests {
            return;
        }
        let Some(forge) = self.forge else { return };
        let t = Tokens::get(ui.ctx());
        let title = match forge {
            crate::forge::Forge::GitHub | crate::forge::Forge::Gitea => "PULL REQUESTS",
            crate::forge::Forge::GitLab => "MERGE REQUESTS",
        };
        let button = (crate::enterprise::permissions(ui.ctx()).pull_requests
            && matches!(
                forge,
                crate::forge::Forge::GitHub | crate::forge::Forge::Gitea
            ))
        .then_some(("plus", "Create pull request"));
        let (open, add) = widgets::section_with_button(
            ui,
            "prs",
            "git-pull-request",
            title,
            self.prs.len(),
            true,
            button,
        );
        if add && idle {
            let remote = self.default_remote().unwrap_or_default();
            let base = self.default_base();
            let branch = self
                .refs
                .current
                .as_deref()
                .filter(|b| {
                    *b != base
                        && self.refs.remotes.iter().any(|(name, branches)| {
                            name == &remote
                                && branches
                                    .iter()
                                    .any(|branch| branch.name == format!("{remote}/{b}"))
                        })
                })
                .unwrap_or_default();
            acts.push(Action::Dialog(Dialog::CreatePublishedPr {
                source_remote: remote.clone(),
                target_remote: remote,
                branch: branch.to_owned(),
                base,
                title: String::new(),
                body: String::new(),
                focus: true,
                ai: Default::default(),
            }));
        }
        if !open {
            return;
        }
        if let Some(err) = &self.pr_error {
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            ui.painter_at(rect).text(
                pos2(rect.left() + 34.0, rect.center().y),
                Align2::LEFT_CENTER,
                err.lines().next().unwrap_or_default(),
                egui::FontId::proportional(11.0),
                t.text_faint,
            );
            r.on_hover_text(err.as_str());
            return;
        }
        for pr in &self.prs {
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(rect, 0.0, t.hover);
            }
            let y = rect.center().y;
            icons::paint(
                ui,
                Rect::from_center_size(pos2(rect.left() + 34.0, y), vec2(16.0, 16.0)),
                "git-pull-request",
                13.0,
                if pr.draft { t.text_faint } else { t.success },
            );
            let p = ui.painter_at(rect);
            p.text(
                pos2(rect.left() + 48.0, y - 7.0),
                Align2::LEFT_CENTER,
                format!("#{} {}", pr.number, pr.title),
                egui::FontId::proportional(12.5),
                t.text,
            );
            let sub = format!(
                "{} · {}{}",
                pr.branch,
                pr.author,
                if pr.draft { " · draft" } else { "" }
            );
            p.text(
                pos2(rect.left() + 48.0, y + 8.0),
                Align2::LEFT_CENTER,
                sub,
                egui::FontId::proportional(11.0),
                t.text_faint,
            );
            let r = r.on_hover_text(format!(
                "{}\n{}",
                pr.url,
                crate::i18n::tr("Double-click to open in the browser")
            ));
            // The branch's tip, local or on a remote.
            let target = self
                .refs
                .local
                .iter()
                .find(|b| b.name == pr.branch)
                .or_else(|| {
                    self.refs
                        .remotes
                        .iter()
                        .flat_map(|(_, l)| l.iter())
                        .find(|b| {
                            b.name.split_once('/').map(|(_, n)| n) == Some(pr.branch.as_str())
                        })
                })
                .map(|b| b.target.clone());
            if r.double_clicked() {
                acts.push(Action::OpenUrl(pr.url.clone()));
            } else if r.clicked()
                && let Some(target) = &target
            {
                acts.push(Action::SelectHash(target.clone()));
            }
            egui::Popup::context_menu(&r)
                .style(crate::theme::menu_style)
                .show(|ui| {
                    if widgets::context_menu_item(
                        ui,
                        crate::i18n::tr("Open in the browser"),
                        egui::Key::O,
                        true,
                    ) {
                        acts.push(Action::OpenUrl(pr.url.clone()));
                    }
                    if matches!(
                        forge,
                        crate::forge::Forge::GitHub | crate::forge::Forge::Gitea
                    ) {
                        if ui.button(crate::i18n::tr("Pull request details")).clicked() {
                            acts.push(Action::OpenPr(pr.number));
                        }
                    }
                    if ui
                        .add_enabled(
                            idle,
                            egui::Button::new(crate::i18n::message(
                                "Check out {branch}",
                                &[("branch", &pr.branch)],
                            )),
                        )
                        .clicked()
                    {
                        if self.refs.local.iter().any(|b| b.name == pr.branch) {
                            acts.push(Action::Checkout(pr.branch.clone()));
                        } else {
                            let remote =
                                self.default_remote().unwrap_or_else(|| "origin".to_owned());
                            acts.push(Action::CheckoutRemote(format!("{remote}/{}", pr.branch)));
                        }
                    }
                    if widgets::context_menu_item(
                        ui,
                        crate::i18n::tr("Copy URL"),
                        egui::Key::C,
                        true,
                    ) {
                        ui.ctx().copy_text(pr.url.clone());
                    }
                });
        }
    }
}

/// Apply / pop / drop for a stash (sidebar and detail pane).
pub(super) fn stash_menu_items(ui: &mut Ui, acts: &mut Vec<Action>, name: &str, idle: bool) {
    if ui
        .add_enabled(idle, egui::Button::new(crate::i18n::tr("Apply")))
        .on_hover_text(crate::i18n::tr("Bring the changes back and keep the stash"))
        .clicked()
    {
        acts.push(Action::Ops {
            label: crate::i18n::message("Apply {name}", &[("name", name)]),
            ops: ops(&[&["stash", "apply", "--index", name]]),
            refresh: Refresh::All,
        });
    }
    if ui
        .add_enabled(idle, egui::Button::new(crate::i18n::tr("Pop")))
        .on_hover_text(crate::i18n::tr("Bring the changes back and drop the stash"))
        .clicked()
    {
        acts.push(Action::Ops {
            label: crate::i18n::message("Pop {name}", &[("name", name)]),
            ops: ops(&[&["stash", "pop", "--index", name]]),
            refresh: Refresh::All,
        });
    }
    ui.separator();
    if ui
        .add_enabled(idle, egui::Button::new(crate::i18n::tr("Drop…")))
        .clicked()
    {
        acts.push(Action::Dialog(Dialog::confirm(
            "Drop stash",
            crate::i18n::message(
                "Delete {name}? Its changes are gone for good.",
                &[("name", name)],
            ),
            "Drop",
            ops(&[&["stash", "drop", name]]),
            None,
        )));
    }
}

impl RepoTab {
    fn worktree_section(&self, ui: &mut Ui, acts: &mut Vec<Action>, idle: bool) {
        let t = Tokens::get(ui.ctx());
        let (open, add) = widgets::section_with_button(
            ui,
            "worktrees",
            "folder-tree",
            "WORKTREES",
            self.worktrees.len(),
            true,
            Some(("plus", "Add a worktree…")),
        );
        if add && idle {
            acts.push(Action::Dialog(Dialog::add_worktree(
                &self.path,
                None,
                &self.refs.head,
            )));
        }
        if !open {
            return;
        }
        let any_prunable = self.worktrees.iter().any(|w| w.prunable.is_some());
        for wt in &self.worktrees {
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
            let painter = ui.painter_at(rect);
            if wt.current {
                painter.rect_filled(rect, 0.0, t.accent.gamma_multiply(0.14));
            }
            if r.hovered() {
                painter.rect_filled(rect, 0.0, t.hover);
            }
            let y = rect.center().y;
            let icon = if wt.current { "check" } else { "folder-git-2" };
            icons::paint(
                ui,
                Rect::from_center_size(pos2(rect.left() + 34.0, y), vec2(16.0, 16.0)),
                icon,
                14.0,
                if wt.current { t.accent } else { t.text_faint },
            );
            let font = if wt.current {
                theme::semibold(12.5)
            } else {
                egui::FontId::proportional(12.5)
            };
            let mut right = rect.right() - 8.0;
            for (on, label, color) in [
                (wt.prunable.is_some(), "missing", t.danger),
                (wt.locked.is_some(), "locked", t.warning),
                (wt.main, "main", t.text_faint),
            ] {
                if on {
                    let r = painter.text(
                        pos2(right, y),
                        Align2::RIGHT_CENTER,
                        label,
                        theme::medium(10.5),
                        color,
                    );
                    right = r.left() - 6.0;
                }
            }
            let clip =
                painter.with_clip_rect(Rect::from_min_max(rect.min, pos2(right, rect.bottom())));
            clip.text(
                pos2(rect.left() + 48.0, y - 7.0),
                Align2::LEFT_CENTER,
                wt.name(),
                font,
                t.text,
            );
            let sub = match (&wt.branch, wt.bare) {
                (_, true) => "bare".to_owned(),
                (Some(branch), _) => branch.clone(),
                (None, _) => format!("detached at {}", wt.head.get(..8).unwrap_or(&wt.head)),
            };
            clip.text(
                pos2(rect.left() + 48.0, y + 8.0),
                Align2::LEFT_CENTER,
                sub,
                egui::FontId::proportional(11.0),
                t.text_faint,
            );

            let mut tip = wt.path.display().to_string();
            if let Some(reason) = wt.locked.as_deref().filter(|r| !r.is_empty()) {
                tip.push_str(&format!("\nLocked: {reason}"));
            }
            if let Some(reason) = &wt.prunable {
                tip.push_str(&format!("\nMissing: {reason}"));
            }
            if !wt.current {
                tip.push_str("\nDouble-click to open in a tab");
            }
            let r = r.on_hover_text(tip);
            if r.double_clicked() && !wt.current && wt.prunable.is_none() {
                acts.push(Action::OpenTab(wt.path.clone()));
            } else if r.clicked() && !wt.head.is_empty() {
                acts.push(Action::SelectHash(wt.head.clone()));
            }
            let path = wt.path.display().to_string();
            egui::Popup::context_menu(&r).style(crate::theme::menu_style).show(|ui| {
                if ui
                    .add_enabled(!wt.current && wt.prunable.is_none(), egui::Button::new(crate::i18n::tr("Open in a tab")))
                    .clicked()
                {
                    acts.push(Action::OpenTab(wt.path.clone()));
                }
                if ui.button(crate::i18n::tr("Open terminal here")).clicked() {
                    acts.push(Action::NewTerminal { shell: None, cwd: Some(wt.path.clone()) });
                }
                if ui.button(super::reveal_label()).clicked() {
                    let _ = open::that_detached(crate::desktop_integration::desktop_path(&wt.path));
                }
                if ui.button(crate::i18n::tr("Open in editor")).clicked() {
                    acts.push(Action::OpenInEditor(wt.path.clone()));
                }
                widgets::open_with_menu(ui, &wt.path, None, acts);
                if ui.button(crate::i18n::tr("Copy path")).clicked() {
                    ui.ctx().copy_text(crate::desktop_integration::desktop_path(&wt.path).display().to_string());
                }
                if !wt.main {
                    ui.separator();
                    let (label, args) = if wt.locked.is_some() {
                        ("Unlock", vec!["worktree", "unlock", path.as_str()])
                    } else {
                        ("Lock", vec!["worktree", "lock", path.as_str()])
                    };
                    if ui.add_enabled(idle, egui::Button::new(crate::i18n::tr(label))).clicked() {
                        acts.push(Action::Ops {
                            label: format!("{label} worktree {}", wt.name()),
                            ops: ops(&[&args]),
                            refresh: Refresh::All,
                        });
                    }
                    if ui
                        .add_enabled(idle && !wt.current, egui::Button::new(crate::i18n::tr("Remove…")))
                        .on_disabled_hover_text(crate::i18n::tr("Open another worktree to remove this one"))
                        .clicked()
                    {
                        acts.push(Action::Dialog(Dialog::confirm(
                            "Remove worktree",
                            crate::i18n::message("Remove the worktree at {path}? Its folder is deleted; the branch stays.", &[("path", &path)]),
                            "Remove",
                            ops(&[&["worktree", "remove", &path]]),
                            Some((
                                "Force, even with uncommitted changes or locked".to_owned(),
                                ops(&[&["worktree", "remove", "--force", "--force", &path]]),
                            )),
                        )));
                    }
                }
                if any_prunable {
                    ui.separator();
                    if ui.add_enabled(idle, egui::Button::new(crate::i18n::tr("Prune missing worktrees"))).clicked() {
                        acts.push(Action::Ops {
                            label: crate::i18n::tr("Prune worktrees").into(),
                            ops: ops(&[&["worktree", "prune"]]),
                            refresh: Refresh::All,
                        });
                    }
                }
            });
        }
    }
}

const GROUP_INDENT: f32 = 18.0;

/// Group by the first path component while retaining the rest of the branch name.
fn branch_group(name: &str) -> (&str, &str) {
    name.split_once('/').unwrap_or(("", name))
}

fn branch_group_header(ui: &mut Ui, scope: &str, group: &str) -> (bool, Response) {
    let t = Tokens::get(ui.ctx());
    let id = ui.id().with(("branch-group", scope, group));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    }
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let y = rect.center().y;
    icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.left() + 24.0, y), vec2(12.0, 12.0)),
        if open {
            "chevron-down"
        } else {
            "chevron-right"
        },
        11.0,
        t.text_faint,
    );
    ui.painter().text(
        pos2(rect.left() + 38.0, y),
        Align2::LEFT_CENTER,
        format!("{group}/"),
        theme::medium(12.5),
        t.text_dim,
    );
    (open, response)
}

/// A branch: icon (a check for the checked-out one), name, ahead/behind counts.
#[allow(clippy::too_many_arguments)]
fn branch_row(
    ui: &mut Ui,
    name: &str,
    indent: f32,
    is_head: bool,
    ahead: u32,
    behind: u32,
    gone: bool,
    in_worktree: bool,
    has_pr: bool,
    eye: Option<bool>,
) -> (Response, bool) {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let painter = ui.painter_at(rect);
    if is_head {
        painter.rect_filled(rect, 0.0, t.accent.gamma_multiply(0.14));
    }
    if resp.hovered() {
        painter.rect_filled(rect, 0.0, t.hover);
    }
    let y = rect.center().y;
    let (mut right, eye_clicked) = match eye {
        Some(shown) => eye_button(ui, &resp, rect, shown),
        None => (rect.right() - 8.0, false),
    };
    let shown = eye.unwrap_or(true);
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 34.0 + indent, y), vec2(16.0, 16.0));
    if is_head {
        icons::paint(ui, icon_rect, "check", 14.0, t.accent);
    } else {
        icons::paint(ui, icon_rect, "git-branch", 13.0, t.text_faint);
    }

    let small = theme::mono(11.0);
    if has_pr {
        let ir = Rect::from_center_size(pos2(right - 6.0, y), vec2(12.0, 12.0));
        icons::paint(ui, ir, "git-pull-request", 12.0, t.success);
        right = ir.left() - 6.0;
    }
    if in_worktree {
        let ir = Rect::from_center_size(pos2(right - 6.0, y), vec2(12.0, 12.0));
        icons::paint(ui, ir, "folder-tree", 12.0, t.text_dim);
        right = ir.left() - 6.0;
    }
    if gone {
        let r = painter.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            "gone",
            theme::medium(10.5),
            t.text_faint,
        );
        right = r.left() - 6.0;
    }
    for (n, icon) in [(behind, "arrow-down"), (ahead, "arrow-up")] {
        if n > 0 {
            let r = painter.text(
                pos2(right, y),
                Align2::RIGHT_CENTER,
                n.to_string(),
                small.clone(),
                t.text_dim,
            );
            let ir = Rect::from_center_size(pos2(r.left() - 7.0, y), vec2(12.0, 12.0));
            icons::paint(ui, ir, icon, 11.0, t.text_dim);
            right = ir.left() - 6.0;
        }
    }
    let font = if is_head {
        theme::semibold(12.5)
    } else {
        egui::FontId::proportional(12.5)
    };
    painter
        .with_clip_rect(Rect::from_min_max(
            pos2(rect.left(), rect.top()),
            pos2(right, rect.bottom()),
        ))
        .text(
            pos2(rect.left() + 48.0 + indent, y),
            Align2::LEFT_CENTER,
            name,
            font,
            if shown { t.text } else { t.text_faint },
        );
    (resp, eye_clicked)
}

/// The eye at a branch row's right end: on hover, or always while the branch is hidden.
/// Returns where the row's other things end, and whether it was clicked.
fn eye_button(ui: &mut Ui, row: &Response, rect: Rect, shown: bool) -> (f32, bool) {
    let t = Tokens::get(ui.ctx());
    let r = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
    let b = ui
        .interact(r, row.id.with("eye"), Sense::click())
        .on_hover_text(if shown {
            "Hide in the graph"
        } else {
            "Show in the graph"
        });
    if row.hovered() || b.hovered() || !shown {
        if b.hovered() {
            ui.painter().rect_filled(r, t.radius_sm, t.pressed);
        }
        let color = if b.hovered() { t.text } else { t.text_faint };
        icons::paint(ui, r, if shown { "eye" } else { "eye-off" }, 13.0, color);
    }
    (r.left() - 4.0, b.clicked())
}

/// A remote's branch, one level in under its remote, with its eye (see [`eye_button`]).
fn branch_row_indented(
    ui: &mut Ui,
    name: &str,
    indent: f32,
    has_pr: bool,
    shown: bool,
) -> (Response, bool) {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    }
    let y = rect.center().y;
    let (mut right, eye_clicked) = eye_button(ui, &resp, rect, shown);
    icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.left() + 52.0 + indent, y), vec2(16.0, 16.0)),
        "git-branch",
        13.0,
        t.text_faint,
    );
    if has_pr {
        let ir = Rect::from_center_size(pos2(right - 6.0, y), vec2(12.0, 12.0));
        icons::paint(ui, ir, "git-pull-request", 12.0, t.success);
        right = ir.left() - 6.0;
    }
    ui.painter_at(rect.with_max_x(right)).text(
        pos2(rect.left() + 66.0 + indent, y),
        Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(12.5),
        if shown { t.text } else { t.text_faint },
    );
    (resp, eye_clicked)
}

/// An icon, a name and optional faint text after it.
fn plain_row(ui: &mut Ui, icon: &str, name: &str, sub: &str) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    }
    let y = rect.center().y;
    icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.left() + 34.0, y), vec2(16.0, 16.0)),
        icon,
        13.0,
        t.text_faint,
    );
    let p = ui.painter_at(rect);
    let r = p.text(
        pos2(rect.left() + 48.0, y),
        Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(12.5),
        t.text,
    );
    if !sub.is_empty() {
        p.text(
            pos2(r.right() + 8.0, y),
            Align2::LEFT_CENTER,
            sub,
            egui::FontId::proportional(11.0),
            t.text_faint,
        );
    }
    resp
}
