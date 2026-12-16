//! Text editing and literal search in the working tree.
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use egui::text::{CCursor, CCursorRange};
use egui::{Key, Modifiers, ScrollArea, TextEdit, Ui};

use crate::i18n::tr;

use super::{Msg, RepoTab, spawn};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_HITS: usize = 500;

#[derive(Default)]
pub(super) struct Editor {
    pub(super) open: bool,
    query: String,
    filter: String,
    replacement: String,
    results: Option<Search>,
    document: Option<Document>,
    pending: bool,
    error: Option<String>,
    discard: Option<Destination>,
    confirm_replace: bool,
    focus_find: bool,
    text_id: Option<egui::Id>,
}

struct Document {
    path: String,
    original: String,
    disk_text: String,
    crlf: bool,
    text: String,
    selection: Option<CCursorRange>,
    cursor: Option<CCursorRange>,
    colors: Option<(md5::Digest, bool, u64, Vec<super::highlight::Spans>)>,
    color_request: Option<(md5::Digest, bool, u64)>,
    color_edited: std::time::Instant,
}

#[derive(Clone)]
enum Destination {
    Search,
    File(String, Option<usize>),
    Close,
}

pub(super) struct Search {
    hits: Vec<Hit>,
    files: Vec<(String, md5::Digest)>,
    truncated: bool,
}

struct Hit {
    path: String,
    line: Option<usize>,
    preview: String,
}

pub(super) enum Reply {
    Colors(
        String,
        md5::Digest,
        bool,
        u64,
        Option<Vec<super::highlight::Spans>>,
    ),
    Search(Result<Search, String>),
    Open(String, Option<usize>, Result<String, String>),
    Save(String, Result<(), String>),
    Replace(Vec<String>, usize),
}

fn checked_path(repo: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if relative.is_empty()
        || path.components().any(|part| {
            !matches!(part, Component::Normal(name) if !name.to_string_lossy().eq_ignore_ascii_case(".git"))
        })
    {
        return Err(tr("Invalid working-tree file path").into());
    }
    let mut full = repo.to_owned();
    for part in path.components() {
        full.push(part);
        if fs::symlink_metadata(&full)
            .map_err(|e| e.to_string())?
            .is_symlink()
        {
            return Err(tr("Symbolic links cannot be edited").into());
        }
    }
    if !full
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(repo.canonicalize().map_err(|e| e.to_string())?)
    {
        return Err(tr("Invalid working-tree file path").into());
    }
    Ok(full)
}

fn read_text(path: &Path) -> Result<String, String> {
    let metadata = fs::metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err(tr("Only text files up to 2 MiB are supported").into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES || bytes.contains(&0) {
        return Err(tr("Only text files up to 2 MiB are supported").into());
    }
    String::from_utf8(bytes).map_err(|_| tr("The file is not UTF-8").into())
}

fn save(repo: &Path, relative: &str, original: &str, text: &str) -> Result<(), String> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    if text.len() as u64 > MAX_BYTES || text.contains('\0') {
        return Err(tr("Only text files up to 2 MiB are supported").into());
    }
    let path = checked_path(repo, relative)?;
    let permissions = fs::metadata(&path)
        .map_err(|e| e.to_string())?
        .permissions();
    if permissions.readonly() {
        return Err(tr("The file is read-only").into());
    }
    let parent = path
        .parent()
        .ok_or_else(|| tr("Invalid working-tree file path").to_owned())?;
    let (temp, mut file) = loop {
        let temp = parent.join(format!(
            ".ramal-edit-{}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        match options.open(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    };
    let written = (|| {
        let result = file
            .set_permissions(permissions)
            .and_then(|()| file.write_all(text.as_bytes()))
            .and_then(|()| file.sync_all());
        drop(file);
        result.map_err(|e| e.to_string())?;
        let current = checked_path(repo, relative)?;
        if read_text(&current)? != original {
            return Err(tr("The file changed on disk. Reopen it before saving.").into());
        }
        fs::rename(&temp, current).map_err(|e| e.to_string())
    })();
    if written.is_err() {
        let _ = fs::remove_file(temp);
    }
    written
}

fn search(repo: &Path, query: &str, filter: &str) -> Result<Search, String> {
    let paths = crate::git::worktree_files(repo)?;
    let mut results = Search {
        hits: Vec::new(),
        files: Vec::new(),
        truncated: false,
    };
    let filter = filter.to_lowercase();
    for raw in paths
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
    {
        let Ok(path) = std::str::from_utf8(raw) else {
            continue;
        };
        if !path.to_lowercase().contains(&filter) {
            continue;
        }
        let Ok(text) = checked_path(repo, path).and_then(|full| read_text(&full)) else {
            continue;
        };
        if query.is_empty() {
            if results.hits.len() == MAX_HITS {
                results.truncated = true;
                break;
            }
            results.hits.push(Hit {
                path: path.to_owned(),
                line: None,
                preview: String::new(),
            });
            continue;
        }
        let mut matched = false;
        for (index, line) in text.lines().enumerate() {
            if line.contains(query) {
                if results.hits.len() == MAX_HITS {
                    results.truncated = true;
                    return Ok(results);
                }
                matched = true;
                results.hits.push(Hit {
                    path: path.to_owned(),
                    line: Some(index + 1),
                    preview: line.trim().chars().take(160).collect(),
                });
            }
        }
        if matched {
            results.files.push((path.to_owned(), md5::compute(text)));
        }
    }
    Ok(results)
}

fn replace_files(
    repo: &Path,
    files: Vec<(String, md5::Digest)>,
    query: &str,
    replacement: &str,
) -> Reply {
    let mut errors = Vec::new();
    let mut saved = 0;
    for (path, digest) in files {
        let result = checked_path(repo, &path).and_then(|full| {
            let text = read_text(&full)?;
            if md5::compute(&text) != digest {
                return Err(tr("The file changed on disk. Search again before replacing.").into());
            }
            let updated = replace_text(&text, query, replacement)?;
            if updated != text {
                save(repo, &path, &text, &updated)?;
                saved += 1;
            }
            Ok(())
        });
        if let Err(e) = result {
            errors.push(format!("{path}: {e}"));
        }
    }
    Reply::Replace(errors, saved)
}

fn replace_text(text: &str, query: &str, replacement: &str) -> Result<String, String> {
    let matches = text.matches(query).count();
    let remaining = text.len() - matches * query.len();
    if remaining.saturating_add(matches.saturating_mul(replacement.len())) > MAX_BYTES as usize {
        return Err(tr("Only text files up to 2 MiB are supported").into());
    }
    Ok(text.replace(query, replacement))
}

fn find_range(text: &str, query: &str, start: usize) -> Option<CCursorRange> {
    if query.is_empty() {
        return None;
    }
    let offset = text
        .char_indices()
        .nth(start)
        .map_or(text.len(), |(byte, _)| byte);
    let byte = text[offset..]
        .find(query)
        .map(|pos| offset + pos)
        .or_else(|| text.find(query))?;
    let first = text[..byte].chars().count();
    Some(CCursorRange::two(
        CCursor::new(first),
        CCursor::new(first + query.chars().count()),
    ))
}

fn find_previous(text: &str, query: &str, start: usize) -> Option<CCursorRange> {
    if query.is_empty() {
        return None;
    }
    let offset = text
        .char_indices()
        .nth(start)
        .map_or(text.len(), |(byte, _)| byte);
    let byte = text[..offset].rfind(query).or_else(|| text.rfind(query))?;
    let first = text[..byte].chars().count();
    Some(CCursorRange::two(
        CCursor::new(first),
        CCursor::new(first + query.chars().count()),
    ))
}

fn submitted(ui: &Ui, input: &egui::Response) -> bool {
    input.lost_focus() && ui.input(|events| events.key_pressed(Key::Enter))
}

impl RepoTab {
    pub(super) fn open_text_editor(
        &mut self,
        path: String,
        line: Option<usize>,
        ctx: &egui::Context,
    ) {
        self.editor.open = true;
        self.repo_settings_open = false;
        self.editor_destination(Destination::File(path, line), ctx);
    }

    pub(super) fn open_file_search(&mut self, ctx: &egui::Context) {
        self.repo_settings_open = false;
        self.editor.open = true;
        self.editor.focus_find = true;
        if self.editor.document.is_some() {
            self.editor_destination(Destination::Search, ctx);
        }
    }

    fn editor_destination(&mut self, destination: Destination, ctx: &egui::Context) {
        if self.editor.pending {
            return;
        }
        if self
            .editor
            .document
            .as_ref()
            .is_some_and(|doc| doc.text != doc.original)
        {
            self.editor.discard = Some(destination);
        } else {
            self.load_editor_destination(destination, ctx);
        }
    }

    fn load_editor_destination(&mut self, destination: Destination, ctx: &egui::Context) {
        self.editor.error = None;
        self.editor.document = None;
        self.editor.text_id = None;
        match destination {
            Destination::File(path, line) => {
                self.editor.pending = true;
                let repo = self.path.clone();
                spawn(&self.tx, ctx, move || {
                    let text = checked_path(&repo, &path).and_then(|full| read_text(&full));
                    Msg::Editor(Reply::Open(path, line, text))
                });
            }
            Destination::Close => self.editor.open = false,
            Destination::Search => self.editor.focus_find = true,
        }
    }

    pub(super) fn editor_reply(&mut self, reply: Reply, ctx: &egui::Context) {
        if let Reply::Colors(path, digest, dark, generation, colors) = reply {
            if let Some(doc) = &mut self.editor.document
                && doc.path == path
                && doc.color_request == Some((digest, dark, generation))
            {
                doc.colors = colors.map(|colors| (digest, dark, generation, colors));
                if doc.colors.is_none() {
                    doc.colors = Some((digest, dark, generation, Vec::new()));
                }
            }
            return;
        }
        self.editor.pending = false;
        match reply {
            Reply::Colors(..) => {}
            Reply::Search(Ok(results)) => self.editor.results = Some(results),
            Reply::Search(Err(e)) => self.editor.error = Some(e),
            Reply::Open(path, _, Err(e)) => self.editor.error = Some(format!("{path}: {e}")),
            Reply::Open(path, line, Ok(disk_text)) => {
                let crlf = disk_text.contains("\r\n")
                    && disk_text
                        .match_indices('\n')
                        .all(|(byte, _)| byte > 0 && disk_text.as_bytes()[byte - 1] == b'\r');
                let text = if crlf {
                    disk_text.replace("\r\n", "\n")
                } else {
                    disk_text.clone()
                };
                let selection = line.map(|line| {
                    let start = text
                        .split_inclusive('\n')
                        .take(line.saturating_sub(1))
                        .map(|part| part.chars().count())
                        .sum::<usize>();
                    CCursorRange::one(CCursor::new(start))
                });
                self.editor.document = Some(Document {
                    path,
                    original: text.clone(),
                    disk_text,
                    crlf,
                    text,
                    selection,
                    cursor: None,
                    colors: None,
                    color_request: None,
                    color_edited: std::time::Instant::now(),
                });
            }
            Reply::Save(text, Ok(())) => {
                if let Some(doc) = &mut self.editor.document {
                    doc.original.clone_from(&doc.text);
                    doc.disk_text = text;
                }
                self.editor.results = None;
                self.reload_status(ctx);
            }
            Reply::Save(_, Err(e)) => self.editor.error = Some(e),
            Reply::Replace(errors, saved) => {
                self.editor.results = None;
                let mut status = crate::i18n::message(
                    "Files updated: {count}",
                    &[("count", &saved.to_string())],
                );
                for e in errors {
                    status.push('\n');
                    status.push_str(&e);
                }
                self.editor.error = Some(status);
                self.reload_status(ctx);
            }
        }
    }

    pub(crate) fn guard_editor_close(&mut self) -> bool {
        if self.editor.pending
            || self
                .editor
                .document
                .as_ref()
                .is_some_and(|doc| doc.text != doc.original)
        {
            self.editor.open = true;
            if !self.editor.pending {
                self.editor.error = Some(tr("Save or discard file changes before closing.").into());
            }
            return true;
        }
        false
    }

    pub(super) fn editor_ui(&mut self, ui: &mut Ui) {
        let tokens = crate::theme::Tokens::get(ui.ctx());
        egui::Frame::new()
            .fill(tokens.dock)
            .inner_margin(12)
            .show(ui, |ui| self.editor_panel(ui));
    }

    fn editor_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let tokens = crate::theme::Tokens::get(&ctx);
        let mut destination = None;
        let can_write = self.busy_op.is_none();
        let find_id = ui.make_persistent_id("editor_find");
        let replace_id = ui.make_persistent_id("editor_replace");
        let filter_id = ui.make_persistent_id("editor_filter");
        let editor = &mut self.editor;
        let keyboard_scope = !self.keys_blocked
            && self.dialog.is_none()
            && (!crate::terminal::keyboard_input_active(&ctx)
                || ctx.memory(|memory| {
                    [
                        Some(find_id),
                        Some(replace_id),
                        Some(filter_id),
                        editor.text_id,
                    ]
                    .into_iter()
                    .flatten()
                    .any(|id| memory.has_focus(id))
                }));
        ui.horizontal(|ui| {
            ui.heading(tr(if editor.document.is_some() {
                "Edit in Ramal"
            } else {
                "Find in files"
            }));
            if ui
                .add_enabled_ui(!editor.pending, |ui| {
                    crate::icons::small_button(ui, "x", "Close (Esc)")
                })
                .inner
                .clicked()
            {
                destination = Some(Destination::Close);
            }
            if editor.document.is_some()
                && crate::icons::tool_button(ui, "search", "Back to search", !editor.pending)
                    .clicked()
            {
                destination = Some(Destination::Search);
            }
        });
        if keyboard_scope
            && !editor.pending
            && !egui::Popup::is_any_open(&ctx)
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            if editor.discard.is_some() {
                editor.discard = None;
            } else if editor.confirm_replace {
                editor.confirm_replace = false;
            } else {
                destination = Some(Destination::Close);
            }
        }
        if let Some(destination) = destination.take() {
            self.editor_destination(destination, &ctx);
            return;
        }
        if editor.pending {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Working…"));
            });
            return;
        }
        if let Some(next) = editor.discard.clone() {
            ui.label(tr("Discard unsaved file changes?"));
            let discard = ui
                .horizontal(|ui| {
                    let discard = ui.button(tr("Discard")).clicked();
                    if discard || ui.button(tr("Cancel")).clicked() {
                        editor.discard = None;
                    }
                    discard
                })
                .inner;
            if discard {
                self.load_editor_destination(next, &ctx);
            }
            return;
        }
        if let Some(error) = &editor.error {
            ScrollArea::vertical()
                .id_salt("editor_error")
                .max_height(90.0)
                .show(ui, |ui| {
                    ui.label(error);
                });
        }
        if editor.confirm_replace {
            let count = editor
                .results
                .as_ref()
                .map_or(0, |results| results.files.len());
            ui.label(crate::i18n::message(
                "Apply replacements to {count} files?",
                &[("count", &count.to_string())],
            ));
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_write, egui::Button::new(tr("Replace in files")))
                    .clicked()
                    && let Some(results) = &editor.results
                {
                    editor.confirm_replace = false;
                    editor.pending = true;
                    editor.error = None;
                    let repo = self.path.clone();
                    let files = results.files.clone();
                    let query = editor.query.clone();
                    let replacement = editor.replacement.clone();
                    spawn(&self.tx, &ctx, move || {
                        Msg::Editor(replace_files(&repo, files, &query, &replacement))
                    });
                }
                if ui.button(tr("Cancel")).clicked() {
                    editor.confirm_replace = false;
                }
            });
            return;
        }
        let mut find = false;
        let focus_find = editor.focus_find
            || (keyboard_scope
                && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)));
        editor.focus_find = false;
        let focus_replace =
            keyboard_scope && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::H));
        let focus_filter = keyboard_scope
            && editor.document.is_none()
            && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::L));
        let input_width = (ui.available_width() - 150.0).clamp(40.0, 500.0);
        ui.separator();
        egui::Grid::new("editor_search_fields").show(ui, |ui| {
            ui.horizontal(|ui| {
                crate::icons::inline(ui, "search", 14.0, tokens.icon);
                ui.label(tr("Find text"));
            });
            let input = ui
                .add(
                    TextEdit::singleline(&mut editor.query)
                        .id(find_id)
                        .min_size(egui::vec2(input_width, 0.0)),
                )
                .on_hover_text(tr("Focus search (Ctrl+F / Cmd+F)"));
            if focus_find {
                input.request_focus();
            }
            if input.changed() {
                editor.results = None;
            }
            find = submitted(ui, &input);
            ui.end_row();

            ui.horizontal(|ui| {
                crate::icons::inline(ui, "refresh-cw", 14.0, tokens.icon);
                ui.label(tr("Replace with"));
            });
            let replace = ui
                .add(
                    TextEdit::singleline(&mut editor.replacement)
                        .id(replace_id)
                        .min_size(egui::vec2(input_width, 0.0)),
                )
                .on_hover_text(tr("Focus replacement (Ctrl+H / Cmd+H)"));
            if focus_replace {
                replace.request_focus();
            }
            ui.end_row();

            if editor.document.is_none() {
                ui.horizontal(|ui| {
                    crate::icons::inline(ui, "folder-open", 14.0, tokens.icon);
                    ui.label(tr("File path filter"));
                });
                let filter = ui
                    .add(
                        TextEdit::singleline(&mut editor.filter)
                            .id(filter_id)
                            .min_size(egui::vec2(input_width, 0.0)),
                    )
                    .on_hover_text(tr("Focus file filter (Ctrl+L / Cmd+L)"));
                if focus_filter {
                    filter.request_focus();
                }
                if filter.changed() {
                    editor.results = None;
                }
                find |= submitted(ui, &filter);
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        if let Some(doc) = &mut editor.document {
            ui.label(&doc.path);
            if doc.text != doc.original {
                ui.label(tr("Unsaved file changes"));
            }
            let mut save_requested = false;
            ui.horizontal_wrapped(|ui| {
                save_requested = ui
                    .add_enabled(
                        can_write && doc.text != doc.original,
                        egui::Button::new(tr("Save")),
                    )
                    .clicked()
                    || (can_write
                        && doc.text != doc.original
                        && keyboard_scope
                        && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::S)));
                let search_enabled = !editor.query.is_empty();
                let next_key = keyboard_scope
                    && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F3));
                let previous_key = keyboard_scope
                    && ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::F3));
                if (ui
                    .add_enabled(
                        search_enabled,
                        egui::Button::new(tr("Find next")).shortcut_text("F3"),
                    )
                    .clicked()
                    || find
                    || next_key
                    || previous_key)
                    && search_enabled
                {
                    let start = doc
                        .cursor
                        .map_or(0, |range| range.sorted_cursors()[1].index.into());
                    doc.selection = if previous_key {
                        find_previous(
                            &doc.text,
                            &editor.query,
                            doc.cursor
                                .map_or(0, |range| range.sorted_cursors()[0].index.into()),
                        )
                    } else {
                        find_range(&doc.text, &editor.query, start)
                    };
                    editor.error = doc.selection.is_none().then(|| tr("No matches").into());
                }
                if ui
                    .add_enabled(search_enabled, egui::Button::new(tr("Replace next")))
                    .clicked()
                {
                    let selected = doc.cursor.map(|range| range.as_sorted_char_range());
                    let matching = selected.filter(|range| {
                        doc.text
                            .chars()
                            .skip(range.start.into())
                            .take(usize::from(range.end) - usize::from(range.start))
                            .eq(editor.query.chars())
                    });
                    let range = matching.or_else(|| {
                        let start = doc
                            .cursor
                            .map_or(0, |range| range.sorted_cursors()[1].index.into());
                        find_range(&doc.text, &editor.query, start)
                            .map(|range| range.as_sorted_char_range())
                    });
                    if let Some(range) = range {
                        let buffer = &mut doc.text;
                        egui::TextBuffer::delete_char_range(buffer, range.clone());
                        egui::TextBuffer::insert_text(buffer, &editor.replacement, range.start);
                        doc.selection = Some(CCursorRange::one(CCursor::new(
                            range.start + editor.replacement.chars().count(),
                        )));
                        editor.error = None;
                    } else {
                        editor.error = Some(tr("No matches").into());
                    }
                }
                if ui
                    .add_enabled(search_enabled, egui::Button::new(tr("Replace all in file")))
                    .clicked()
                {
                    match replace_text(&doc.text, &editor.query, &editor.replacement) {
                        Ok(text) if text != doc.text => {
                            doc.text = text;
                            editor.error = None;
                        }
                        Ok(_) => editor.error = Some(tr("No changes to replace").into()),
                        Err(e) => editor.error = Some(e),
                    }
                }
            });
            let dark = ui.visuals().dark_mode;
            let generation = crate::code_theme::generation();
            let digest = md5::compute(&doc.text);
            let key = (digest, dark, generation);
            if doc.color_request != Some(key) {
                doc.color_request = Some(key);
                doc.color_edited = std::time::Instant::now();
            }
            if doc
                .colors
                .as_ref()
                .is_none_or(|(hash, theme, version, _)| (*hash, *theme, *version) != key)
                && doc.color_edited.elapsed() >= std::time::Duration::from_millis(300)
            {
                doc.color_edited = std::time::Instant::now() + std::time::Duration::from_secs(3600);
                let text = doc.text.clone();
                let path = doc.path.clone();
                spawn(&self.tx, &ctx, move || {
                    let colors = if text.len() <= 256 * 1024 {
                        let lines: Vec<&str> = text.split('\n').collect();
                        super::highlight::highlight(&path, lines.into_iter(), dark)
                    } else {
                        None
                    };
                    Msg::Editor(Reply::Colors(path, digest, dark, generation, colors))
                });
            } else if doc
                .colors
                .as_ref()
                .is_none_or(|(hash, theme, version, _)| (*hash, *theme, *version) != key)
                && doc.color_edited <= std::time::Instant::now()
            {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
            let colors = doc
                .colors
                .as_ref()
                .filter(|(hash, theme, version, colors)| {
                    (*hash, *theme, *version) == key && !colors.is_empty()
                });
            ScrollArea::both().id_salt("text_editor").show(ui, |ui| {
                let id = ui.make_persistent_id(("working_file", &doc.path));
                editor.text_id = Some(id);
                let reveal = doc.selection.take();
                if let Some(selection) = reveal {
                    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    state.cursor.set_char_range(Some(selection));
                    state.store(ui.ctx(), id);
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
                let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, width: f32| {
                    let mut job = egui::text::LayoutJob::default();
                    let font = egui::TextStyle::Monospace.resolve(ui.style());
                    let plain = ui.visuals().text_color();
                    let format = |color| egui::TextFormat {
                        font_id: font.clone(),
                        color,
                        ..Default::default()
                    };
                    if let Some((_, _, _, lines)) =
                        colors.filter(|_| md5::compute(buffer.as_str()) == digest)
                    {
                        for (index, line) in lines.iter().enumerate() {
                            if index > 0 {
                                job.append("\n", 0.0, format(plain));
                            }
                            for (color, text) in line {
                                job.append(text, 0.0, format(*color));
                            }
                        }
                    } else {
                        job.append(buffer.as_str(), 0.0, format(plain));
                    }
                    job.wrap.max_width = width;
                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                };
                let output = TextEdit::multiline(&mut doc.text)
                    .layouter(&mut layouter)
                    .id(id)
                    .code_editor()
                    .desired_width(ui.available_width())
                    .desired_rows(
                        (ui.available_height() / ui.text_style_height(&egui::TextStyle::Monospace))
                            as usize,
                    )
                    .show(ui);
                if let Some(selection) = reveal {
                    ui.scroll_to_rect(
                        output
                            .galley
                            .pos_from_cursor(selection.primary)
                            .translate(output.galley_pos.to_vec2()),
                        Some(egui::Align::Center),
                    );
                }
                if output.cursor_range.is_some() {
                    doc.cursor = output.cursor_range;
                }
            });
            if save_requested {
                editor.pending = true;
                editor.error = None;
                let repo = self.path.clone();
                let path = doc.path.clone();
                let original = doc.disk_text.clone();
                let text = if doc.crlf {
                    doc.text.replace("\r\n", "\n").replace('\n', "\r\n")
                } else {
                    doc.text.clone()
                };
                spawn(&self.tx, &ctx, move || {
                    Msg::Editor(Reply::Save(
                        text.clone(),
                        save(&repo, &path, &original, &text),
                    ))
                });
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                let searchable = !editor.query.is_empty() || !editor.filter.is_empty();
                let clicked = crate::icons::tool_button(ui, "search", "Search files", searchable)
                    .on_hover_text(tr("Search files (Ctrl+Enter / Cmd+Enter)"))
                    .clicked();
                let search_key = keyboard_scope
                    && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Enter));
                if searchable && (clicked || find || search_key) {
                    editor.pending = true;
                    editor.error = None;
                    editor.results = None;
                    let repo = self.path.clone();
                    let query = editor.query.clone();
                    let filter = editor.filter.clone();
                    spawn(&self.tx, &ctx, move || {
                        Msg::Editor(Reply::Search(search(&repo, &query, &filter)))
                    });
                }
                if crate::icons::tool_button(
                    ui,
                    "refresh-cw",
                    "Replace in files",
                    can_write
                        && editor
                            .results
                            .as_ref()
                            .is_some_and(|results| !results.truncated && !results.files.is_empty()),
                )
                .clicked()
                {
                    editor.confirm_replace = true;
                }
            });
            if let Some(results) = &editor.results {
                if results.truncated {
                    ui.label(tr(
                        "Showing the first 500 results. Narrow the search to replace across files.",
                    ));
                } else if results.hits.is_empty() {
                    ui.label(tr("No matches"));
                }
                ui.separator();
                ScrollArea::both()
                    .id_salt("file_search_hits")
                    .show(ui, |ui| {
                        for hit in &results.hits {
                            let label = hit.line.map_or_else(
                                || hit.path.clone(),
                                |line| format!("{}:{line}  {}", hit.path, hit.preview),
                            );
                            if ui.button(label).clicked() {
                                destination = Some(Destination::File(hit.path.clone(), hit.line));
                            }
                        }
                    });
            }
        }
        if let Some(destination) = destination {
            self.editor_destination(destination, &ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "ramal-editor-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn closing_or_returning_to_search_preserves_unsaved_text_until_confirmed()
    -> Result<(), Box<dyn std::error::Error>> {
        let Fixture(ref repo) = Fixture::new()?;
        crate::git::init(repo)?;
        let ctx = egui::Context::default();
        let mut tab = RepoTab::with_filter(repo.clone(), Default::default(), &ctx);
        tab.editor.open = true;
        tab.editor_reply(
            Reply::Open("file.txt".into(), None, Ok("original".into())),
            &ctx,
        );
        if let Some(doc) = &mut tab.editor.document {
            doc.text = "edited".into();
        }
        tab.editor_destination(Destination::Close, &ctx);
        assert!(tab.editor.open);
        assert!(matches!(tab.editor.discard, Some(Destination::Close)));
        assert_eq!(
            tab.editor.document.as_ref().map(|doc| doc.text.as_str()),
            Some("edited")
        );
        tab.editor.discard = None;
        tab.open_file_search(&ctx);
        assert!(matches!(tab.editor.discard, Some(Destination::Search)));
        assert_eq!(
            tab.editor.document.as_ref().map(|doc| doc.text.as_str()),
            Some("edited")
        );
        tab.load_editor_destination(Destination::Close, &ctx);
        assert!(!tab.editor.open && tab.editor.document.is_none());
        Ok(())
    }

    #[test]
    fn saving_a_tracked_file_leaves_the_edit_unstaged() -> Result<(), Box<dyn std::error::Error>> {
        let Fixture(ref repo) = Fixture::new()?;
        crate::git::init(repo)?;
        fs::write(repo.join("file.txt"), "original\n")?;
        crate::git::run(Some(repo), &["add", "--", "file.txt"])?;
        save(repo, "file.txt", "original\n", "edited\n")?;
        let status = crate::git::status(repo)?;
        assert!(status.unstaged.iter().any(|file| file.path == "file.txt"));
        assert_eq!(
            crate::git::file_at(repo, Some(""), "file.txt")?,
            b"original\n"
        );
        Ok(())
    }

    #[test]
    fn search_filters_paths_and_replacement_checks_disk_again()
    -> Result<(), Box<dyn std::error::Error>> {
        let Fixture(ref repo) = Fixture::new()?;
        crate::git::init(repo)?;
        crate::git::run(Some(repo), &["config", "core.autocrlf", "false"])?;
        fs::write(repo.join(".gitignore"), "ignored.txt\n")?;
        fs::write(repo.join("Tracked.txt"), "niño\r\nNIÑO\r\n")?;
        crate::git::run(Some(repo), &["add", "--", "Tracked.txt"])?;
        fs::write(repo.join("new.txt"), "niño y niño\n")?;
        fs::write(repo.join("changed.txt"), "niño\n")?;
        fs::write(repo.join("ignored.txt"), "niño\n")?;
        fs::write(repo.join("other.md"), "niño\n")?;
        fs::write(repo.join("binary.txt"), b"ni\0o")?;

        let results = search(repo, "niño", ".TXT")?;
        assert_eq!(results.hits.len(), 3);
        assert!(results.hits.iter().all(|hit| hit.line == Some(1)));
        assert_eq!(search(repo, "", "TRACKED")?.hits.len(), 1);
        fs::write(repo.join("changed.txt"), "niño nuevo\n")?;
        let Reply::Replace(errors, saved) = replace_files(repo, results.files, "niño", "$1")
        else {
            return Err("unexpected replacement reply".into());
        };
        assert_eq!(saved, 2);
        assert_eq!(errors.len(), 1);
        assert_eq!(
            fs::read_to_string(repo.join("Tracked.txt"))?,
            "$1\r\nNIÑO\r\n"
        );
        assert_eq!(fs::read_to_string(repo.join("new.txt"))?, "$1 y $1\n");
        assert_eq!(
            fs::read_to_string(repo.join("changed.txt"))?,
            "niño nuevo\n"
        );
        assert_eq!(
            crate::git::file_at(repo, Some(""), "Tracked.txt")?,
            "niño\r\nNIÑO\r\n".as_bytes()
        );
        Ok(())
    }

    #[test]
    fn save_preserves_external_edit_and_rejects_paths_outside_repo()
    -> Result<(), Box<dyn std::error::Error>> {
        let Fixture(ref repo) = Fixture::new()?;
        fs::write(repo.join("file"), "external edit")?;
        assert!(save(repo, "file", "old", "new").is_err());
        assert_eq!(fs::read_to_string(repo.join("file"))?, "external edit");
        assert_eq!(fs::read_dir(repo)?.count(), 1);
        assert!(checked_path(repo, "../file").is_err());
        assert!(checked_path(repo, ".git/config").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(repo.join("file"), repo.join("link"))?;
            assert!(checked_path(repo, "link").is_err());
        }
        Ok(())
    }

    #[test]
    fn find_next_uses_character_offsets_and_wraps() {
        let text = "é gato 🐈 gato";
        let first = find_range(text, "gato", 0).map(|range| range.as_sorted_char_range());
        let next = find_range(text, "gato", 6).map(|range| range.as_sorted_char_range());
        assert_eq!(first, Some(2.into()..6.into()));
        assert_eq!(next, Some(9.into()..13.into()));
        assert_eq!(
            find_range(text, "gato", 13).map(|range| range.as_sorted_char_range()),
            first
        );
    }
}
