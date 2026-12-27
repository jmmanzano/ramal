//! Pull request details and explicit reviews through the forge CLI.
use super::diff::{DiffLine, Kind, pair_lines, parse};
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
    selected_file: Option<String>,
    /// Whether the file diff is shown side by side, and its shared horizontal offset.
    diff_split: bool,
    diff_offset: f32,
    sending: bool,
    submitted_comment: bool,
    body: String,
    notice: Option<(String, bool)>,
}

impl RepoTab {
    pub(super) fn open_pr(&mut self, number: u64, ctx: &egui::Context) {
        if !crate::enterprise::permissions(ctx).pull_requests
            || self.pr_detail.as_ref().is_some_and(|v| v.sending)
        {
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
            selected_file: None,
            diff_split: false,
            diff_offset: 0.0,
            sending: false,
            submitted_comment: false,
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
        let submitted_comment = std::mem::take(&mut view.submitted_comment);
        match result {
            Ok(_) => {
                view.notice = Some(("Submission completed".to_owned(), false));
                if submitted_comment {
                    view.body.clear();
                    view.tab = 2;
                }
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
                view.selected_file = None;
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
                if submitted_comment {
                    self.load_prs(ctx);
                }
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
        let resp = crate::theme::modal(ctx, egui::Id::new(("pr-detail", &self.path)))
            .show(ctx, |ui| {
                ui.set_width(900.0_f32.min((ctx.content_rect().width() - 48.0).max(280.0)));
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 34.0).max(1.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, 24.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(width);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("#{} {}", view.number, view.title))
                                        .font(crate::theme::semibold(15.0)),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&view.title);
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled_ui(!view.sending, |ui| crate::icons::small_button(ui, "x", "Close (Esc)")).inner.clicked() {
                            close = true;
                        }
                    });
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
                                let text = crate::i18n::tr(if value.is_empty() { "Unknown" } else { value });
                                let t = Tokens::get(ui.ctx());
                                match (label, value.to_ascii_uppercase().as_str()) {
                                    ("State", "OPEN") => ui.colored_label(t.success, text),
                                    ("State", "CLOSED") => ui.colored_label(t.danger, text),
                                    ("State", "MERGED") => ui.colored_label(t.accent, text),
                                    _ => ui.label(text),
                                };
                                ui.end_row();
                            }
                        });
                        if let Some((passed, failed, pending, neutral)) = detail.checks {
                            ui.label(format!("{} · {} / {} / {} / {}", crate::i18n::tr("Checks (passed / failed / pending / neutral)"), passed, failed, pending, neutral));
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            for (index, label) in [(0, "Description"), (1, "Files"), (2, "Comments")] {
                                let on = view.tab == index;
                                let response = ui.selectable_label(on, crate::i18n::tr(label));
                                if response.clicked() {
                                    view.tab = index;
                                }
                                if on {
                                    super::widgets::active_underline(ui, response.rect, Tokens::get(ctx).accent);
                                }
                            }
                        });
                        if view.tab == 1 {
                            if view.forge == Forge::GitHub && view.files.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|files| files.len() >= 3000)) {
                                ui.colored_label(Tokens::get(ui.ctx()).warning, crate::i18n::tr("GitHub limits pull request files to 3000; the list may be incomplete."));
                            }
                            files_and_diff_ui(ui, view);
                        } else {
                        egui::ScrollArea::vertical().id_salt(("pr-content", view.tab)).max_height((ctx.content_rect().height() * 0.32).clamp(120.0, 280.0)).show(ui, |ui| {
                            match view.tab {
                                0 => { ui.label(if detail.body.is_empty() { crate::i18n::tr("No description") } else { &detail.body }); }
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
                        if super::widgets::secondary_button(ui, "Cancel", true, 80.0).clicked() { view.merge_method = None; }
                        if super::widgets::primary_button(ui, "Confirm merge", true, 110.0).clicked() { submit_merge = Some(method); }
                    });
                } else if view.confirm_close {
                    ui.colored_label(Tokens::get(ctx).warning, crate::i18n::tr("Close this pull request without merging? The branches will be kept."));
                    ui.label(format!("{host} · #{}", view.number));
                    ui.horizontal(|ui| {
                        if super::widgets::secondary_button(ui, "Cancel", true, 80.0).clicked() { view.confirm_close = false; }
                        if super::widgets::danger_button(ui, "Confirm close", true, 110.0).clicked() { submit_close = true; }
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
                        if super::widgets::secondary_button(ui, "Cancel", true, 80.0).clicked() { view.confirming = None; }
                        let valid = action == forge::PrSubmission::Approve || !view.body.trim().is_empty();
                        if super::widgets::primary_button(ui, "Confirm submission", valid, 110.0).clicked() { submit = Some(action); }
                    });
                } else {
                    let enabled = !view.sending && view.result.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|d| d.state.eq_ignore_ascii_case("open")));
                    ui.horizontal_wrapped(|ui| {
                        let t = Tokens::get(ctx);
                        for (action, label, fill) in [
                            (forge::PrSubmission::Approve, "Approve pull request", t.success),
                            (forge::PrSubmission::RequestChanges, "Request changes", t.warning),
                            (forge::PrSubmission::Comment, "Publish comment", t.hover),
                        ] {
                            let available = enabled || (action == forge::PrSubmission::Comment && !view.sending && view.result.as_ref().is_some_and(|r| r.is_ok()));
                            if tone_button(ui, label, available, fill).clicked() {
                                view.confirming = Some(action);
                                if !view.notice.as_ref().is_some_and(|(_, error)| *error) {
                                    view.body.clear();
                                }
                                view.notice = None;
                            }
                        }
                        ui.add_space(12.0);
                        let can_merge = enabled && view.result.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|d| {
                            matches!(d.head_oid.len(), 40 | 64) && d.head_oid.bytes().all(|b| b.is_ascii_hexdigit())
                        }));
                        if tone_button(ui, "Merge pull request", can_merge, t.accent).clicked() {
                            view.merge_method = Some(forge::MergeMethod::Merge);
                            view.notice = None;
                        }
                        if tone_button(ui, "Close pull request", enabled, t.danger).clicked() {
                            view.confirm_close = true;
                            view.notice = None;
                        }
                    });
                }
                if view.tab == 1 && view.selected_file.is_some() && view.diff.is_none() && !view.diff_loading {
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
            view.submitted_comment = action == forge::PrSubmission::Comment;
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

fn files_and_diff_ui(ui: &mut Ui, view: &mut View) {
    let files = match &view.files {
        None => {
            ui.spinner();
            return;
        }
        Some(Err(error)) => {
            ui.colored_label(Tokens::get(ui.ctx()).warning, crate::i18n::tr(error));
            return;
        }
        Some(Ok(files)) if files.is_empty() => {
            ui.label(crate::i18n::tr("No changed files"));
            return;
        }
        Some(Ok(files)) => files,
    };
    if !view
        .selected_file
        .as_ref()
        .is_some_and(|path| files.iter().any(|f| &f.path == path))
    {
        view.selected_file = files.first().map(|file| file.path.clone());
    }
    let panel_height = (ui.ctx().content_rect().height() * 0.32).clamp(120.0, 280.0);
    let list = |ui: &mut Ui, selected: &mut Option<String>| {
        framed(ui, panel_height, |ui, height| {
            egui::ScrollArea::vertical()
                .id_salt("pr-file-list")
                .min_scrolled_height(height)
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for file in files {
                        if ui
                            .add(
                                egui::Button::selectable(
                                    selected.as_ref() == Some(&file.path),
                                    file_label(ui, file),
                                )
                                .min_size(egui::vec2(ui.available_width(), 26.0))
                                .truncate(),
                            )
                            .on_hover_text(format!("{} · {}", file.path, file.status))
                            .clicked()
                        {
                            *selected = Some(file.path.clone());
                        }
                    }
                });
        });
    };
    // Reserve a single bounded rectangle. Child content must not enlarge the
    // modal, even for very long lines or scrollable diffs.
    let (panels, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(1.0), panel_height),
        egui::Sense::hover(),
    );
    let list_width = (panels.width() * 0.30).clamp(1.0, 270.0);
    let divider_x = panels.left() + list_width;
    let left = egui::Rect::from_min_max(panels.min, egui::pos2(divider_x - 4.0, panels.bottom()));
    let right = egui::Rect::from_min_max(egui::pos2(divider_x + 8.0, panels.top()), panels.max);
    let layout = egui::Layout::top_down(egui::Align::Min);
    let mut list_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left)
            .layout(layout)
            .id_salt("pr-list-panel"),
    );
    list_ui.set_clip_rect(ui.clip_rect().intersect(left));
    list(&mut list_ui, &mut view.selected_file);
    ui.painter().vline(
        divider_x,
        panels.y_range(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    let mut diff_panel = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right)
            .layout(layout)
            .id_salt("pr-diff-panel"),
    );
    diff_panel.set_clip_rect(ui.clip_rect().intersect(right));
    file_diff_ui(&mut diff_panel, view, panel_height);
}

/// A bordered box of the given outer height, like the text fields.
fn framed(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui, f32)) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::new()
        .fill(t.field)
        .stroke(egui::Stroke::new(1.0, t.field_border))
        .corner_radius(t.radius_sm)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            let inner = (height - 10.0).max(1.0);
            ui.set_height(inner);
            ui.set_width(ui.available_width());
            content(ui, inner);
        });
}

fn file_label(ui: &Ui, file: &forge::PrFile) -> egui::text::LayoutJob {
    let t = Tokens::get(ui.ctx());
    let (letter, color) = match file.status.to_ascii_lowercase().as_str() {
        "added" => ("A", t.success),
        "removed" | "deleted" => ("D", t.danger),
        "renamed" => ("R", t.accent),
        _ => ("M", t.warning),
    };
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: &str, font: egui::FontId, color: egui::Color32, space: f32| {
        job.append(text, space, egui::TextFormat::simple(font, color));
    };
    add(letter, crate::theme::semibold(11.0), color, 0.0);
    add(&file.path, egui::FontId::proportional(12.5), t.text, 8.0);
    if let (Some(added), Some(deleted)) = (file.additions, file.deletions) {
        let font = egui::FontId::proportional(11.0);
        add(&format!("+{added}"), font.clone(), t.success, 8.0);
        add(&format!("−{deleted}"), font, t.danger, 4.0);
    }
    job
}

fn file_diff_ui(ui: &mut Ui, view: &mut View, height: f32) {
    let Some(path) = view.selected_file.clone() else {
        return;
    };
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 24.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            // Right to left, so the buttons keep their place whatever the path's length.
            // Their own left-to-right box keeps the order the other diffs use.
            let split = ui
                .allocate_ui_with_layout(
                    egui::vec2(56.0, 24.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| super::widgets::diff_layout_buttons(ui, view.diff_split),
                )
                .inner;
            if let Some(split) = split {
                view.diff_split = split;
                view.diff_offset = 0.0;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&path).strong()).truncate())
                    .on_hover_text(&path);
            });
        },
    );
    let body = (height - 24.0 - ui.spacing().item_spacing.y).max(80.0);
    framed(ui, body, |ui, height| {
        diff_ui(
            ui,
            &view.diff,
            view.diff_loading,
            &path,
            view.diff_split,
            &mut view.diff_offset,
            height,
        );
    });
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

// Git quotes unusual paths using C escapes and octal UTF-8 bytes.
fn decode_git_path(path: &str) -> Option<String> {
    if !path.starts_with('"') {
        return Some(path.to_owned());
    }
    let bytes = path.strip_prefix('"')?.strip_suffix('"')?.as_bytes();
    let mut decoded = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        i += 1;
        if byte != b'\\' {
            decoded.push(byte);
            continue;
        }
        let escaped = *bytes.get(i)?;
        i += 1;
        let value = match escaped {
            b'0'..=b'7' => {
                let mut value = u16::from(escaped - b'0');
                for _ in 0..2 {
                    if let Some(next @ b'0'..=b'7') = bytes.get(i).copied() {
                        value = value * 8 + u16::from(next - b'0');
                        i += 1;
                    } else {
                        break;
                    }
                }
                u8::try_from(value).ok()?
            }
            b't' => b'\t',
            b'n' => b'\n',
            b'r' => b'\r',
            b'a' => 7,
            b'b' => 8,
            b'v' => 11,
            b'f' => 12,
            b'\\' | b'"' => escaped,
            _ => return None,
        };
        decoded.push(value);
    }
    String::from_utf8(decoded).ok()
}

fn file_diff<'a>(diff: &'a str, path: &str) -> Option<&'a str> {
    let mut headers = diff
        .match_indices("diff --git ")
        .filter(|(index, _)| *index == 0 || diff.as_bytes()[index - 1] == b'\n')
        .map(|(index, _)| index)
        .peekable();
    while let Some(start) = headers.next() {
        let end = headers.peek().copied().unwrap_or(diff.len());
        let block = &diff[start..end];
        let header = block.lines().next()?.strip_prefix("diff --git ")?;
        if header.match_indices(' ').any(|(index, _)| {
            decode_git_path(&header[index + 1..])
                .and_then(|decoded| decoded.strip_prefix("b/").map(str::to_owned))
                .is_some_and(|candidate| candidate == path)
        }) {
            return Some(block);
        }
    }
    None
}

const DIFF_ROW: f32 = 19.0;

fn diff_ui(
    ui: &mut Ui,
    diff: &Option<Result<forge::PrDiff, String>>,
    loading: bool,
    path: &str,
    split: bool,
    offset: &mut f32,
    height: f32,
) {
    let t = Tokens::get(ui.ctx());
    let diff = match diff {
        None => {
            if loading {
                ui.spinner();
            }
            return;
        }
        Some(Err(error)) => {
            ui.colored_label(t.warning, crate::i18n::tr(error));
            return;
        }
        Some(Ok(diff)) => diff,
    };
    let top = ui.cursor().top();
    if diff.truncated {
        ui.colored_label(t.warning, crate::i18n::tr("Diff truncated at 2 MiB."));
    }
    let Some(text) = file_diff(&diff.text, path) else {
        ui.label(crate::i18n::tr("No diff available"));
        return;
    };
    if text
        .lines()
        .any(|line| line.starts_with("Binary files ") || line.starts_with("GIT binary patch"))
    {
        ui.label(crate::i18n::tr(
            "Binary changes are shown without file contents.",
        ));
        return;
    }
    let lines = parse(text);
    if lines.is_empty() {
        ui.label(crate::i18n::tr("No diff available"));
        return;
    }
    let font = crate::theme::mono(12.0);
    let char_width = ui
        .painter()
        .layout_no_wrap("m".to_owned(), font.clone(), t.text)
        .size()
        .x;
    let longest = lines.iter().map(|l| l.text.chars().count()).max();
    let text_width = longest.unwrap_or(0) as f32 * char_width + 12.0;
    ui.spacing_mut().item_spacing.y = 0.0;
    if split {
        let pairs = pair_lines(&lines).1;
        let half = (ui.available_width() / 2.0).floor();
        let gutter = char_width * 5.0 + 8.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for label in ["Before", "After"] {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(half, DIFF_ROW), egui::Sense::hover());
                ui.painter().text(
                    rect.left_center() + egui::vec2(8.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    crate::i18n::tr(label),
                    crate::theme::semibold(11.0),
                    t.text_faint,
                );
            }
        });
        let max_offset = (text_width - (half - gutter)).max(0.0);
        let bar = if max_offset > 0.0 { 14.0 } else { 0.0 };
        let rows = (height - (ui.cursor().top() - top) - bar).max(DIFF_ROW);
        let shift = offset.min(max_offset);
        egui::ScrollArea::vertical()
            .id_salt(("pr-file-diff-split", path))
            .max_height(rows)
            .auto_shrink([false, false])
            .show_rows(ui, DIFF_ROW, pairs.len(), |ui, range| {
                for (old, new) in pairs[range].iter().copied() {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(half * 2.0, DIFF_ROW),
                        egui::Sense::hover(),
                    );
                    let mid = rect.left() + half;
                    for (side, index) in [(0, old), (1, new)] {
                        let cell = egui::Rect::from_min_size(
                            egui::pos2(rect.left() + half * side as f32, rect.top()),
                            egui::vec2(half, DIFF_ROW),
                        );
                        let Some(line) = index.and_then(|i| lines.get(i)) else {
                            ui.painter()
                                .rect_filled(cell, 0.0, t.hover.gamma_multiply(0.35));
                            continue;
                        };
                        let number = if side == 0 { line.old } else { line.new };
                        paint_diff_row(ui, cell, line, &[number], shift, &font, char_width);
                    }
                    ui.painter()
                        .vline(mid, rect.y_range(), egui::Stroke::new(1.0, t.separator));
                }
            });
        if max_offset > 0.0 {
            // One scrollbar moves both sides together.
            let scrolled = egui::ScrollArea::horizontal()
                .id_salt(("pr-file-diff-shift", path))
                .show(ui, |ui| {
                    ui.allocate_exact_size(
                        egui::vec2(ui.available_width() + max_offset, 1.0),
                        egui::Sense::hover(),
                    );
                });
            *offset = scrolled.state.offset.x;
        }
    } else {
        let gutter = char_width * 10.0 + 8.0;
        let rows = (height - (ui.cursor().top() - top)).max(DIFF_ROW);
        egui::ScrollArea::both()
            .id_salt(("pr-file-diff", path))
            .max_height(rows)
            .auto_shrink([false, false])
            .show_rows(ui, DIFF_ROW, lines.len(), |ui, range| {
                let width = ui.available_width().max(gutter + text_width);
                for line in &lines[range] {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(width, DIFF_ROW), egui::Sense::hover());
                    let numbers = [line.old, line.new];
                    paint_diff_row(ui, rect, line, &numbers, 0.0, &font, char_width);
                }
            });
    }
}

/// One line of a diff: its numbers, its sign and its text over a full-width tint.
fn paint_diff_row(
    ui: &Ui,
    rect: egui::Rect,
    line: &DiffLine,
    numbers: &[Option<u32>],
    shift: f32,
    font: &egui::FontId,
    char_width: f32,
) {
    let t = Tokens::get(ui.ctx());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let (sign, fill, color) = match line.kind {
        Kind::Add => ("+", Some(t.diff_add_bg), t.text),
        Kind::Del => ("−", Some(t.diff_del_bg), t.text),
        Kind::Context => (" ", None, t.text),
        _ => ("", None, t.text_faint),
    };
    if let Some(fill) = fill {
        painter.rect_filled(rect, 0.0, fill);
    }
    let y = rect.center().y;
    let write = |painter: &egui::Painter, x: f32, text: &str, color| {
        painter.text(
            egui::pos2(x, y),
            egui::Align2::LEFT_CENTER,
            text,
            font.clone(),
            color,
        );
    };
    let mut x = rect.left() + 4.0;
    for number in numbers {
        let text = number.map_or_else(String::new, |n| n.to_string());
        write(&painter, x, &format!("{text:>4}"), t.text_faint);
        x += char_width * 4.0 + 4.0;
    }
    write(&painter, x + 2.0, sign, color);
    x += char_width + 8.0;
    let clip = egui::Rect::from_min_max(egui::pos2(x, rect.top()), rect.max);
    let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
    write(&painter, x - shift, &line.text, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_panels_do_not_expand_the_modal() {
        let ctx = egui::Context::default();
        // The diff uses the app's named font families.
        crate::theme::install_fonts(&ctx);
        let mut view = View {
            id: 1,
            forge: Forge::GitHub,
            remote: Remote {
                name: "origin".into(),
                url: "https://github.com/example/repo".into(),
            },
            number: 1,
            title: "Test".into(),
            result: None,
            files: Some(Ok((0..100)
                .map(|i| forge::PrFile {
                    path: format!("file{i}"),
                    status: "modified".into(),
                    additions: None,
                    deletions: None,
                })
                .collect())),
            comments: None,
            inline: None,
            reviews: None,
            tab: 1,
            confirming: None,
            confirm_close: false,
            merge_method: None,
            diff: Some(Ok(forge::PrDiff {
                text: format!(
                    "diff --git a/file0 b/file0\n{}",
                    "+a long line of changes\n".repeat(10_000)
                ),
                truncated: false,
            })),
            diff_loading: false,
            selected_file: None,
            diff_split: false,
            diff_offset: 0.0,
            sending: false,
            submitted_comment: false,
            body: String::new(),
            notice: None,
        };
        for _ in 0..5 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1800.0, 940.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx();
                let modal = egui::Modal::new(egui::Id::new("test-pr-files")).show(ctx, |ui| {
                    ui.set_width(900.0);
                    files_and_diff_ui(ui, &mut view);
                });
                assert!(
                    modal.response.rect.height() < 400.0,
                    "{:?}",
                    modal.response.rect
                );
                assert!(
                    modal.response.rect.width() < 1000.0,
                    "{:?}",
                    modal.response.rect
                );
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn selects_only_the_requested_file_diff() {
        let diff = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/a b/space name\nsimilarity index 100%\nrename from a\nrename to space name\n";
        assert!(file_diff(diff, "a").is_some_and(|block| !block.contains("rename to")));
        assert!(file_diff(diff, "space name").is_some_and(|block| block.contains("rename to")));
        assert!(file_diff(diff, "missing").is_none());
    }

    #[test]
    fn selects_git_quoted_utf8_paths() {
        let diff = "diff --git \"a/caf\\303\\251\" \"b/caf\\303\\251\"\nBinary files differ\n";
        assert!(file_diff(diff, "café").is_some());
        assert!(decode_git_path("\"bad\\x\"").is_none());
    }
}

/// An action button whose fill says what kind of operation it performs. Disabled buttons
/// keep the neutral fill so that only available actions carry colour.
fn tone_button(ui: &mut Ui, label: &str, enabled: bool, fill: egui::Color32) -> egui::Response {
    let fill = if enabled {
        fill
    } else {
        Tokens::get(ui.ctx()).hover
    };
    let text = crate::theme::contrasting_text(fill);
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(crate::i18n::tr(label)).color(text))
            .fill(fill)
            .min_size(egui::vec2(0.0, 30.0)),
    )
}
