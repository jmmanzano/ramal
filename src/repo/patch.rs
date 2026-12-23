//! Choose files for a portable working-tree patch.
use super::{Action, RepoTab};
use crate::git::WorkStatus;
use egui::{Context, RichText};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub(crate) struct PatchFile {
    pub(super) path: String,
    pub(super) old_paths: Vec<String>,
    pub(super) selected: bool,
}

pub(super) fn files(status: &WorkStatus) -> Vec<PatchFile> {
    let mut files: BTreeMap<String, PatchFile> = BTreeMap::new();
    for file in status.staged.iter().chain(&status.unstaged) {
        let entry = files.entry(file.path.clone()).or_insert_with(|| PatchFile {
            path: file.path.clone(),
            old_paths: Vec::new(),
            selected: true,
        });
        if let Some(old) = &file.old_path
            && !entry.old_paths.contains(old)
        {
            entry.old_paths.push(old.clone());
        }
    }
    files.into_values().collect()
}

impl RepoTab {
    pub(super) fn open_patch_export(&mut self) {
        self.patch_files = files(&self.work);
        self.patch_open = true;
    }

    pub(super) fn patch_window(&mut self, ctx: &Context, acts: &mut Vec<Action>) {
        if !self.patch_open {
            return;
        }
        let mut open = true;
        let mut close = false;
        egui::Window::new(crate::i18n::tr("Create patch"))
            .id(egui::Id::new(("patch-export", &self.path)))
            .default_width(550.0)
            .default_pos(ctx.content_rect().center() - egui::vec2(275.0, 190.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(crate::i18n::tr("Select files to include in the patch."));
                ui.label(RichText::new(crate::i18n::tr("Includes current staged, unstaged and new file contents relative to HEAD; the Git index is unchanged.")).small());
                if !self.work.conflicted.is_empty() {
                    ui.colored_label(crate::theme::Tokens::get(ctx).warning, crate::i18n::tr("Conflicted files are excluded."));
                }
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Select all")).clicked() { for f in &mut self.patch_files { f.selected = true; } }
                    if ui.button(crate::i18n::tr("Select none")).clicked() { for f in &mut self.patch_files { f.selected = false; } }
                });
                egui::ScrollArea::vertical().id_salt("patch-files").max_height(350.0).show(ui, |ui| {
                    if self.patch_files.is_empty() { ui.label(crate::i18n::tr("No changed files to export.")); }
                    for file in &mut self.patch_files {
                        ui.checkbox(&mut file.selected, &file.path).on_hover_text(file.old_paths.first().map_or_else(|| file.path.clone(), |old| format!("{old} → {}", file.path)));
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if super::widgets::primary_button(ui, "Save patch…", self.busy_op.is_none() && self.patch_files.iter().any(|f| f.selected), 110.0).clicked() {
                        match crate::desktop_integration::pick_patch(true, crate::settings::Settings::get(ctx).wsl_integration) {
                            Ok(Some(destination)) => {
                                let mut paths = Vec::new();
                                for file in self.patch_files.iter().filter(|f| f.selected) {
                                    paths.push(file.path.clone()); paths.extend(file.old_paths.iter().cloned());
                                }
                                paths.sort(); paths.dedup();
                                acts.push(Action::CreatePatch { paths, destination });
                                close = true;
                            }
                            Ok(None) => {}
                            Err(e) => self.status = Some((e, true)),
                        }
                    }
                    if super::widgets::secondary_button(ui, "Cancel", true, 80.0).clicked() { close = true; }
                });
            });
        self.patch_open = open && !close;
    }
}
