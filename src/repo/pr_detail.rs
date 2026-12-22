//! Pull request details and explicit reviews through the forge CLI.
use super::*;

pub(super) struct View {
    pub(super) id: u64,
    forge: Forge,
    remote: Remote,
    number: u64,
    title: String,
    pub(super) result: Option<Result<forge::PrDetail, String>>,
    pub(super) files: Option<Result<Vec<forge::PrFile>, String>>,
    pub(super) comments: Option<Result<Vec<forge::PrComment>, String>>,
    pub(super) inline: Option<Result<Vec<forge::PrComment>, String>>,
    pub(super) reviews: Option<Result<Vec<forge::PrComment>, String>>,
    tab: usize,
    confirming: Option<forge::PrSubmission>,
    confirm_close: bool,
    merge_method: Option<forge::MergeMethod>,
    pub(super) diff: Option<Result<forge::PrDiff, String>>,
    diff_loading: bool,
    sending: bool,
    body: String,
    notice: Option<(String, bool)>,
}

impl RepoTab {
    pub(super) fn open_pr(&mut self, number: u64, ctx: &egui::Context) {
        if crate::enterprise::managed(ctx) || self.pr_detail.as_ref().is_some_and(|v| v.sending) {
            return;
        }
        let Some(forge @ (Forge::GitHub | Forge::Gitea)) = self.forge else {
            return;
        };
        let Some((listed_forge, remote)) = self.prs_remote.clone() else {
            return;
        };
        if listed_forge != forge
            || self.default_remote().as_deref() != Some(remote.name.as_str())
            || !self.remotes.contains(&remote)
            || !self.prs.iter().any(|p| p.number == number)
        {
            return;
        }
        let title = self
            .prs
            .iter()
            .find(|p| p.number == number)
            .map(|p| p.title.clone())
            .unwrap_or_default();
        self.pr_request = self.pr_request.wrapping_add(1);
        let id = self.pr_request;
        self.pr_detail = Some(View {
            id,
            forge,
            remote: remote.clone(),
            number,
            title,
            result: None,
            files: None,
            comments: None,
            inline: None,
            reviews: None,
            tab: 0,
            confirming: None,
            confirm_close: false,
            merge_method: None,
            diff: None,
            diff_loading: false,
            sending: false,
            body: String::new(),
            notice: None,
        });
        let path = self.path.clone();
        let files_path = path.clone();
        let files_remote = remote.clone();
        spawn(&self.tx, ctx, move || {
            Msg::PrFiles(
                id,
                forge::pr_files(&files_path, forge, &files_remote, number),
            )
        });
        for inline in [false, true] {
            let path = path.clone();
            let remote = remote.clone();
            spawn(&self.tx, ctx, move || {
                Msg::PrComments(
                    id,
                    inline,
                    forge::pr_comments(&path, forge, &remote, number, inline),
                )
            });
        }
        let reviews_path = path.clone();
        let reviews_remote = remote.clone();
        spawn(&self.tx, ctx, move || {
            Msg::PrReviews(
                id,
                forge::pr_reviews(&reviews_path, forge, &reviews_remote, number),
            )
        });
        spawn(&self.tx, ctx, move || {
            Msg::PrDetail(id, forge::detail(&path, forge, &remote, number))
        });
    }

    pub(super) fn pr_approved(
        &mut self,
        id: u64,
        result: Result<String, String>,
        ctx: &egui::Context,
    ) {
        let Some(view) = &mut self.pr_detail else {
            return;
        };
        if view.id != id {
            return;
        }
        view.sending = false;
        view.confirming = None;
        match result {
            Ok(_) => {
                view.notice = Some(("Submission completed".to_owned(), false));
                self.pr_request = self.pr_request.wrapping_add(1);
                view.id = self.pr_request;
                let id = view.id;
                view.result = None;
                view.files = None;
                view.comments = None;
                view.inline = None;
                view.reviews = None;
                view.diff = None;
                view.diff_loading = false;
                let path = self.path.clone();
                let remote = view.remote.clone();
                let forge = view.forge;
                let number = view.number;
                let files_path = path.clone();
                let files_remote = remote.clone();
                spawn(&self.tx, ctx, move || {
                    Msg::PrFiles(
                        id,
                        forge::pr_files(&files_path, forge, &files_remote, number),
                    )
                });
                for inline in [false, true] {
                    let path = path.clone();
                    let remote = remote.clone();
                    spawn(&self.tx, ctx, move || {
                        Msg::PrComments(
                            id,
                            inline,
                            forge::pr_comments(&path, forge, &remote, number, inline),
                        )
                    });
                }
                let reviews_path = path.clone();
                let reviews_remote = remote.clone();
                spawn(&self.tx, ctx, move || {
                    Msg::PrReviews(
                        id,
                        forge::pr_reviews(&reviews_path, forge, &reviews_remote, number),
                    )
                });
                spawn(&self.tx, ctx, move || {
                    Msg::PrDetail(id, forge::detail(&path, forge, &remote, number))
                });
            }
            Err(error) => view.notice = Some((error, true)),
        }
    }

    pub(super) fn pr_closed(
        &mut self,
        id: u64,
        result: Result<String, String>,
        ctx: &egui::Context,
    ) {
        let Some(view) = &mut self.pr_detail else {
            return;
        };
        if view.id != id {
            return;
        }
        match result {
            Ok(_) => {
                self.pr_approved(id, Ok(String::new()), ctx);
                if let Some(view) = &mut self.pr_detail {
                    view.notice = Some(("Pull request closed without merging".to_owned(), false));
                }
                self.load_prs(ctx);
            }
            Err(error) => {
                view.sending = false;
                view.confirm_close = false;
                view.notice = Some((error, true));
            }
        }
    }

    pub(super) fn pr_merged(
        &mut self,
        id: u64,
        result: Result<String, String>,
        ctx: &egui::Context,
    ) {
        if !self.pr_detail.as_ref().is_some_and(|view| view.id == id) {
            return;
        }
        let success = result.is_ok();
        self.pr_approved(id, result, ctx);
        if success {
            if let Some(view) = &mut self.pr_detail {
                view.notice = Some((
                    "Merge submitted. Check the pull request state for the result.".to_owned(),
                    false,
                ));
            }
            self.load_prs(ctx);
        }
    }

    pub(super) fn pr_detail_ui(&mut self, ctx: &egui::Context) {
        let Some(view) = &mut self.pr_detail else {
            return;
        };
        let mut close = false;
        let mut submit = None;
        let mut submit_close = false;
        let mut submit_merge = None;
        let mut load_diff = false;
        let resp = egui::Modal::new(egui::Id::new(("pr-detail", &self.path)))
            .show(ctx, |ui| {
                ui.set_width(560.0);
                ui.horizontal(|ui| {
                    ui.heading(format!("#{} {}", view.number, view.title));
                    if ui.add_enabled(!view.sending, egui::Button::new("×")).clicked() { close = true; }
                });
                let host = forge::location(&view.remote.url).map(|(host, path)| format!("{host}/{path}")).unwrap_or_else(|| view.remote.name.clone());
                ui.label(format!("{} · {}", view.forge.tool(), host));
                ui.separator();
                match &view.result {
                    None => { ui.spinner(); ui.label(crate::i18n::tr("Loading pull request…")); }
                    Some(Err(e)) => { ui.colored_label(Tokens::get(ctx).warning, e); }
                    Some(Ok(detail)) => {
                        egui::Grid::new("pr-fields").num_columns(2).show(ui, |ui| {
                            for (label, value) in [
                                ("State", detail.state.as_str()),
                                ("Source branch", detail.head.as_str()),
                                ("Target branch", detail.base.as_str()),
                                ("Source repository", detail.head_repo.as_str()),
                                ("Merge status", detail.mergeable.as_str()),
                                ("Review status", detail.review.as_str()),
                            ] {
                                ui.label(crate::i18n::tr(label));
                                ui.label(if value.is_empty() { crate::i18n::tr("Unknown") } else { crate::i18n::tr(value) });
                                ui.end_row();
                            }
                        });
                        if let Some((passed, failed, pending, neutral)) = detail.checks {
                            ui.label(format!("{} · {} / {} / {} / {}", crate::i18n::tr("Checks (passed / failed / pending / neutral)"), passed, failed, pending, neutral));
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut view.tab, 0, crate::i18n::tr("Description"));
                            ui.selectable_value(&mut view.tab, 1, crate::i18n::tr("Files"));
                            ui.selectable_value(&mut view.tab, 2, crate::i18n::tr("Comments"));
                            ui.selectable_value(&mut view.tab, 3, crate::i18n::tr("Diff"));
                        });
                        let scroll = if view.tab == 3 { egui::ScrollArea::both() } else { egui::ScrollArea::vertical() };
                        scroll.id_salt(("pr-content", view.tab)).max_height(360.0).show(ui, |ui| {
                            match view.tab {
                                0 => { ui.label(if detail.body.is_empty() { crate::i18n::tr("No description") } else { &detail.body }); }
                                1 => {
                                    if view.forge == Forge::GitHub && view.files.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|files| files.len() >= 3000)) {
                                        ui.colored_label(Tokens::get(ui.ctx()).warning, crate::i18n::tr("GitHub limits pull request files to 3000; the list may be incomplete."));
                                    }
                                    files_ui(ui, &view.files);
                                }
                                3 => diff_ui(ui, &view.diff, view.diff_loading),
                                _ => {
                                    ui.strong(crate::i18n::tr("Conversation"));
                                    comments_ui(ui, &view.comments);
                                    ui.separator();
                                    ui.strong(crate::i18n::tr("Inline review comments"));
                                    comments_ui(ui, &view.inline);
                                    ui.separator();
                                    ui.strong(crate::i18n::tr("Review summaries"));
                                    comments_ui(ui, &view.reviews);
                                }
                            }
                        });
                    }
                }
                if let Some((notice, error)) = &view.notice {
                    ui.colored_label(if *error { Tokens::get(ctx).warning } else { Tokens::get(ctx).success }, crate::i18n::tr(notice));
                }
                ui.separator();
                if let Some(method) = view.merge_method {
                    ui.colored_label(Tokens::get(ctx).warning, crate::i18n::tr("Merge this pull request? The forge may queue or automatically merge it later."));
                    if let Some(Ok(detail)) = &view.result {
                        ui.label(format!("{host} · #{} · {} → {}", view.number, detail.head, detail.base));
                        ui.monospace(&detail.head_oid);
                    }
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Merge method"));
                        for (value, label) in [
                            (forge::MergeMethod::Merge, "Merge commit"),
                            (forge::MergeMethod::Squash, "Squash"),
                            (forge::MergeMethod::Rebase, "Rebase"),
                        ] {
                            if ui.selectable_label(method == value, crate::i18n::tr(label)).clicked() {
                                view.merge_method = Some(value);
                            }
                        }
                    });
                    ui.label(crate::i18n::tr("Ramal will not request branch deletion."));
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Cancel")).clicked() { view.merge_method = None; }
                        if ui.button(crate::i18n::tr("Confirm merge")).clicked() { submit_merge = Some(method); }
                    });
                } else if view.confirm_close {
                    ui.colored_label(Tokens::get(ctx).warning, crate::i18n::tr("Close this pull request without merging? The branches will be kept."));
                    ui.label(format!("{host} · #{}", view.number));
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Cancel")).clicked() { view.confirm_close = false; }
                        if ui.button(crate::i18n::tr("Confirm close")).clicked() { submit_close = true; }
                    });
                } else if let Some(action) = view.confirming {
                    let prompt = match action {
                        forge::PrSubmission::Approve => "Submit an approval to this pull request using your CLI account?",
                        forge::PrSubmission::RequestChanges => "Request changes on this pull request using your CLI account?",
                        forge::PrSubmission::Comment => "Publish a comment on this pull request using your CLI account?",
                    };
                    ui.label(crate::i18n::tr(prompt));
                    if view.forge == Forge::Gitea && action != forge::PrSubmission::Comment {
                        ui.colored_label(Tokens::get(ctx).warning, crate::i18n::tr("Gitea may publish your entire pending review, including its comments. A new comment may replace its body. Confirm to publish it too."));
                    }
                    ui.label(crate::i18n::tr(if action == forge::PrSubmission::Approve { "Review comment (optional)" } else { "Comment" }));
                    ui.text_edit_multiline(&mut view.body);
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Cancel")).clicked() { view.confirming = None; }
                        let valid = action == forge::PrSubmission::Approve || !view.body.trim().is_empty();
                        if ui.add_enabled(valid, egui::Button::new(crate::i18n::tr("Confirm submission"))).clicked() { submit = Some(action); }
                    });
                } else {
                    let enabled = !view.sending && view.result.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|d| d.state.eq_ignore_ascii_case("open")));
                    ui.horizontal_wrapped(|ui| {
                        for (action, label) in [
                            (forge::PrSubmission::Approve, "Approve pull request"),
                            (forge::PrSubmission::RequestChanges, "Request changes"),
                            (forge::PrSubmission::Comment, "Publish comment"),
                        ] {
                            let available = enabled || (action == forge::PrSubmission::Comment && !view.sending && view.result.as_ref().is_some_and(|r| r.is_ok()));
                            if ui.add_enabled(available, egui::Button::new(crate::i18n::tr(label))).clicked() {
                                view.confirming = Some(action);
                                if !view.notice.as_ref().is_some_and(|(_, error)| *error) {
                                    view.body.clear();
                                }
                                view.notice = None;
                            }
                        }
                        if ui.add_enabled(enabled, egui::Button::new(crate::i18n::tr("Close pull request"))).clicked() {
                            view.confirm_close = true;
                            view.notice = None;
                        }
                        let can_merge = enabled && view.result.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|d| {
                            matches!(d.head_oid.len(), 40 | 64) && d.head_oid.bytes().all(|b| b.is_ascii_hexdigit())
                        }));
                        if ui.add_enabled(can_merge, egui::Button::new(crate::i18n::tr("Merge pull request"))).clicked() {
                            view.merge_method = Some(forge::MergeMethod::Merge);
                            view.notice = None;
                        }
                    });
                }
                if view.tab == 3 && view.diff.is_none() && !view.diff_loading {
                    load_diff = true;
                }
                if view.sending { ui.spinner(); }
            });
        if load_diff {
            view.diff_loading = true;
            let (id, forge, remote, number, path) = (
                view.id,
                view.forge,
                view.remote.clone(),
                view.number,
                self.path.clone(),
            );
            spawn(&self.tx, ctx, move || {
                Msg::PrDiff(id, forge::pr_diff(&path, forge, &remote, number))
            });
        }
        if let Some(action) = submit {
            view.sending = true;
            view.confirming = None;
            let (id, forge, remote, number, body, path) = (
                view.id,
                view.forge,
                view.remote.clone(),
                view.number,
                view.body.clone(),
                self.path.clone(),
            );
            spawn(&self.tx, ctx, move || {
                Msg::PrApproved(
                    id,
                    forge::submit_pr(&path, forge, &remote, number, &body, action),
                )
            });
        }
        if submit_close {
            view.sending = true;
            view.confirm_close = false;
            let (id, forge, remote, number, path) = (
                view.id,
                view.forge,
                view.remote.clone(),
                view.number,
                self.path.clone(),
            );
            spawn(&self.tx, ctx, move || {
                Msg::PrClosed(id, forge::close_pr(&path, forge, &remote, number))
            });
        }
        if let Some(method) = submit_merge {
            view.sending = true;
            view.merge_method = None;
            if let Some(Ok(detail)) = &view.result {
                let (id, forge, remote, number, path, head) = (
                    view.id,
                    view.forge,
                    view.remote.clone(),
                    view.number,
                    self.path.clone(),
                    detail.head_oid.clone(),
                );
                spawn(&self.tx, ctx, move || {
                    Msg::PrMerged(
                        id,
                        forge::merge_pr(&path, forge, &remote, number, &head, method),
                    )
                });
            } else {
                view.sending = false;
            }
        }
        if !view.sending && (close || resp.should_close()) {
            self.pr_detail = None;
        }
    }
}

fn files_ui(ui: &mut Ui, files: &Option<Result<Vec<forge::PrFile>, String>>) {
    match files {
        None => {
            ui.spinner();
        }
        Some(Err(error)) => {
            ui.colored_label(Tokens::get(ui.ctx()).warning, crate::i18n::tr(error));
        }
        Some(Ok(files)) if files.is_empty() => {
            ui.label(crate::i18n::tr("No changed files"));
        }
        Some(Ok(files)) => {
            for file in files {
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(&file.path);
                    if !file.status.is_empty() {
                        ui.label(crate::i18n::tr(&file.status));
                    }
                    if let (Some(add), Some(del)) = (file.additions, file.deletions) {
                        ui.label(format!("+{add} −{del}"));
                    }
                });
            }
        }
    }
}

fn comments_ui(ui: &mut Ui, comments: &Option<Result<Vec<forge::PrComment>, String>>) {
    match comments {
        None => {
            ui.spinner();
        }
        Some(Err(error)) => {
            ui.colored_label(Tokens::get(ui.ctx()).warning, crate::i18n::tr(error));
        }
        Some(Ok(comments)) if comments.is_empty() => {
            ui.label(crate::i18n::tr("No comments"));
        }
        Some(Ok(comments)) => {
            for comment in comments {
                ui.strong(if comment.author.is_empty() {
                    crate::i18n::tr("Unknown")
                } else {
                    &comment.author
                });
                if !comment.path.is_empty() {
                    let line = comment
                        .line
                        .map(|line| format!(":{line}"))
                        .unwrap_or_default();
                    ui.monospace(format!("{}{line}", comment.path));
                }
                ui.label(&comment.body);
                ui.separator();
            }
        }
    }
}

fn diff_ui(ui: &mut Ui, diff: &Option<Result<forge::PrDiff, String>>, loading: bool) {
    match diff {
        None if loading => {
            ui.spinner();
        }
        None => {}
        Some(Err(error)) => {
            ui.colored_label(Tokens::get(ui.ctx()).warning, crate::i18n::tr(error));
        }
        Some(Ok(diff)) => {
            if diff.truncated {
                ui.colored_label(
                    Tokens::get(ui.ctx()).warning,
                    crate::i18n::tr("Diff truncated at 2 MiB."),
                );
            }
            if diff.text.trim().is_empty() {
                ui.label(crate::i18n::tr("No diff available"));
                return;
            }
            if diff.text.lines().any(|line| {
                line.starts_with("Binary files ") || line.starts_with("GIT binary patch")
            }) {
                ui.label(crate::i18n::tr(
                    "Binary changes are shown without file contents.",
                ));
            }
            let t = Tokens::get(ui.ctx());
            let mut job = egui::text::LayoutJob::default();
            let font = crate::theme::mono(11.5);
            for line in diff.text.split_inclusive('\n') {
                let color = if line.starts_with("+++")
                    || line.starts_with("---")
                    || line.starts_with("diff ")
                {
                    t.text
                } else if line.starts_with('+') {
                    t.success
                } else if line.starts_with('-') {
                    t.warning
                } else if line.starts_with("@@") {
                    t.accent
                } else {
                    t.text_dim
                };
                job.append(
                    line,
                    0.0,
                    egui::TextFormat {
                        font_id: font.clone(),
                        color,
                        ..Default::default()
                    },
                );
            }
            job.wrap.max_width = f32::INFINITY;
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
        }
    }
}
