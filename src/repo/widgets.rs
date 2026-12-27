//! Small painted widgets shared by the repository panes.

use egui::{Align2, Color32, CornerRadius, Rect, Response, Sense, Ui, pos2, vec2};

use super::Action;
use crate::icons;
use crate::theme::{self, Tokens};

pub const ROW_H: f32 = 24.0;

/// Shared frame for the header of a repository pane.
pub fn pane_header_frame(t: Tokens) -> egui::Frame {
    egui::Frame::new()
        .fill(t.chrome)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .stroke(egui::Stroke::new(1.0, t.separator))
}

pub fn toolbar_separator(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, t.separator);
    ui.add_space(4.0);
}

/// A rounded label with a tinted background.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let font = theme::medium(11.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let size = vec2(galley.size().x + 12.0, 18.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), color.gamma_multiply(0.18));
    ui.painter().galley(
        pos2(rect.left() + 6.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    resp
}

/// The strip at the top of a side panel, like PhotoCraft's panel tab strips: a tab with the
/// title, and room on the right for buttons.
pub fn panel_header(ui: &mut Ui, title: &str, add_buttons: impl FnOnce(&mut Ui)) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, t.tab_strip);
    let font = theme::semibold(11.5);
    let galley = painter.layout_no_wrap(crate::i18n::tr(title).to_owned(), font, t.text);
    let tab = Rect::from_min_size(
        pos2(rect.left() + 4.0, rect.top() + 4.0),
        vec2(galley.size().x + 24.0, rect.height() - 4.0),
    );
    painter.rect_filled(
        tab,
        CornerRadius {
            nw: t.radius as u8,
            ne: t.radius as u8,
            sw: 0,
            se: 0,
        },
        t.card,
    );
    painter.galley(
        pos2(tab.left() + 12.0, tab.center().y - galley.size().y / 2.0),
        galley,
        t.text,
    );
    let buttons = Rect::from_min_max(
        pos2(tab.right() + 4.0, rect.top()),
        rect.max - vec2(6.0, 0.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(buttons)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    add_buttons(&mut child);
}

/// A collapsible section header (`▸ ICON TITLE  count`). Returns whether it is open.
pub fn section(
    ui: &mut Ui,
    id: &str,
    icon: &str,
    title: &str,
    count: impl std::fmt::Display,
    default_open: bool,
) -> bool {
    section_with_button(ui, id, icon, title, count, default_open, None).0
}

/// [`section`] with an icon button on the header, left of the count: `(icon, tooltip)`.
/// Returns (open, button clicked).
pub fn section_with_button(
    ui: &mut Ui,
    id: &str,
    icon: &str,
    title: &str,
    count: impl std::fmt::Display,
    default_open: bool,
    button: Option<(&str, &str)>,
) -> (bool, bool) {
    let t = Tokens::get(ui.ctx());
    let id = ui.id().with(("section", id));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(default_open);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::CollapsingHeader,
            ui.is_enabled(),
            open,
            crate::i18n::tr(title),
        )
    });
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let painter = ui.painter();
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(rect, 0.0, t.hover);
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    let y = rect.center().y;
    let chevron = if open {
        "chevron-down"
    } else {
        "chevron-right"
    };
    icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.left() + 14.0, y), vec2(14.0, 14.0)),
        chevron,
        12.0,
        t.text_faint,
    );
    icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.left() + 32.0, y), vec2(14.0, 14.0)),
        icon,
        14.0,
        t.icon,
    );
    painter.text(
        pos2(rect.left() + 46.0, y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(title),
        theme::semibold(11.5),
        t.text_dim,
    );
    let count = painter.text(
        pos2(rect.right() - 10.0, y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        theme::medium(11.0),
        t.text_faint,
    );
    let mut clicked = false;
    if let Some((icon, tooltip)) = button {
        // Left of the count, however long it reads (`120/870` while branches are hidden).
        let x = (count.left() - 18.0).min(rect.right() - 36.0);
        let r = Rect::from_center_size(pos2(x, y), vec2(24.0, 24.0));
        let b = ui
            .interact(r, id.with("button"), Sense::click())
            .on_hover_text(crate::i18n::tr(tooltip));
        b.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                crate::i18n::tr(tooltip),
            )
        });
        if b.hovered() || b.has_focus() {
            ui.painter().rect_filled(r, t.radius_sm, t.pressed);
        }
        if b.has_focus() {
            ui.painter().rect_stroke(
                r,
                t.radius_sm,
                egui::Stroke::new(1.0, t.accent),
                egui::StrokeKind::Inside,
            );
        }
        icons::paint(ui, r, icon, 13.0, if b.hovered() { t.text } else { t.icon });
        clicked = b.clicked();
    }
    (open, clicked)
}

pub fn status_color(t: &Tokens, code: char) -> Color32 {
    match code {
        'A' | '?' => t.success,
        'D' => t.danger,
        'R' | 'C' => t.accent,
        'U' => t.danger,
        _ => t.warning,
    }
}

/// What a file row shows on its right edge.
pub enum RowExtra<'a> {
    /// `+added −removed` (`None` for binary files).
    Stats(Option<u32>, Option<u32>),
    /// Icon buttons shown while the row is hovered: `(icon, tooltip)`.
    Buttons(&'a [(&'a str, &'a str)]),
}

pub struct FileRowResponse {
    pub row: Response,
    /// Index of the clicked hover button.
    pub button: Option<usize>,
}

/// One changed file: status letter, file name, its folder dimmed, and `extra` on the right.
pub fn file_row(
    ui: &mut Ui,
    code: char,
    path: &str,
    old_path: Option<&str>,
    selected: bool,
    extra: RowExtra<'_>,
) -> FileRowResponse {
    file_row_in(ui, code, path, old_path, None, selected, extra)
}

/// [`file_row`] in a tree of folders, `indent` in: just the file's name, its folder being the
/// rows above.
pub fn file_row_in(
    ui: &mut Ui,
    code: char,
    path: &str,
    old_path: Option<&str>,
    indent: Option<f32>,
    selected: bool,
    extra: RowExtra<'_>,
) -> FileRowResponse {
    file_row_impl(ui, code, path, old_path, indent, selected, extra, 0.0)
}

/// A working-tree row with less space before its status and file name.
#[allow(clippy::too_many_arguments)]
pub fn compact_file_row(
    ui: &mut Ui,
    code: char,
    path: &str,
    old_path: Option<&str>,
    tree: bool,
    selected: bool,
    extra: RowExtra<'_>,
) -> FileRowResponse {
    file_row_impl(
        ui,
        code,
        path,
        old_path,
        tree.then_some(0.0),
        selected,
        extra,
        -10.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn file_row_impl(
    ui: &mut Ui,
    code: char,
    path: &str,
    old_path: Option<&str>,
    indent: Option<f32>,
    selected: bool,
    extra: RowExtra<'_>,
    leading: f32,
) -> FileRowResponse {
    let shift = indent.unwrap_or(0.0) + leading;
    let t = Tokens::get(ui.ctx());
    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter_at(rect);
    if selected {
        painter.rect_filled(rect, 0.0, t.row_selected);
    } else if hovered {
        painter.rect_filled(rect, 0.0, t.hover);
    }
    let y = rect.center().y;

    if code == ' ' {
        icons::paint(
            ui,
            Rect::from_center_size(pos2(rect.left() + 18.0 + shift, y), vec2(15.0, 15.0)),
            "code",
            13.0,
            t.text_faint,
        );
    } else {
        // Status letter in a small rounded square.
        let color = status_color(&t, code);
        let badge = Rect::from_center_size(pos2(rect.left() + 18.0 + shift, y), vec2(16.0, 16.0));
        painter.rect_filled(badge, CornerRadius::same(3), color.gamma_multiply(0.22));
        let letter = if code == '?' { 'A' } else { code };
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            letter.to_string(),
            theme::semibold(10.5),
            color,
        );
    }

    // Right edge first, so the name is clipped before it.
    let mut right = rect.right() - 8.0;
    let mut button = None;
    match extra {
        RowExtra::Stats(added, removed) => {
            let small = theme::mono(11.0);
            match (added, removed) {
                (Some(a), Some(d)) => {
                    let r = painter.text(
                        pos2(right, y),
                        Align2::RIGHT_CENTER,
                        format!("−{d}"),
                        small.clone(),
                        t.danger,
                    );
                    right = r.left() - 6.0;
                    let r = painter.text(
                        pos2(right, y),
                        Align2::RIGHT_CENTER,
                        format!("+{a}"),
                        small,
                        t.success,
                    );
                    right = r.left() - 8.0;
                }
                _ => {
                    let r = painter.text(
                        pos2(right, y),
                        Align2::RIGHT_CENTER,
                        "bin",
                        small,
                        t.text_faint,
                    );
                    right = r.left() - 8.0;
                }
            }
        }
        RowExtra::Buttons(buttons) => {
            if hovered || selected {
                for (i, (icon, tooltip)) in buttons.iter().enumerate().rev() {
                    let r = Rect::from_center_size(pos2(right - 10.0, y), vec2(20.0, 20.0));
                    let resp = ui
                        .interact(r, row.id.with(("btn", i)), Sense::click())
                        .on_hover_text(*tooltip);
                    if resp.hovered() {
                        painter.rect_filled(r, t.radius_sm, t.pressed);
                    }
                    icons::paint(
                        ui,
                        r,
                        icon,
                        14.0,
                        if resp.hovered() { t.text } else { t.icon },
                    );
                    if resp.clicked() {
                        button = Some(i);
                    }
                    right = r.left() - 2.0;
                }
            }
        }
    }

    let (dir, name) = match path.rsplit_once('/') {
        Some((dir, name)) => (dir, name),
        None => ("", path),
    };
    let text_clip = Rect::from_min_max(
        pos2(rect.left() + 32.0 + shift, rect.top()),
        pos2(right, rect.bottom()),
    );
    let tp = painter.with_clip_rect(text_clip);
    let name_rect = tp.text(
        pos2(text_clip.left(), y),
        Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(12.5),
        t.text,
    );
    let mut faint = String::new();
    if let Some(old) = old_path {
        faint.push_str("← ");
        faint.push_str(old);
        faint.push_str("  ");
    }
    if indent.is_none() {
        faint.push_str(dir);
    }
    if !faint.is_empty() {
        tp.text(
            pos2(name_rect.right() + 8.0, y),
            Align2::LEFT_CENTER,
            faint,
            egui::FontId::proportional(11.5),
            t.text_faint,
        );
    }
    // The full path only adds something when the row shows it cut short.
    let row = match old_path {
        Some(old) => row.on_hover_text(format!("{old} → {path}")),
        None if !dir.is_empty() => row.on_hover_text(path),
        None => row,
    };
    FileRowResponse { row, button }
}

/// A primary (accent-filled) button.
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool, width: f32) -> Response {
    let text = crate::i18n::tr(text);
    let t = Tokens::get(ui.ctx());
    let fill = if enabled { t.accent } else { t.hover };
    let text_color = if enabled { t.accent_text } else { t.text_faint };
    ui.add_enabled(
        enabled,
        egui::Button::new(
            egui::RichText::new(text)
                .color(text_color)
                .font(theme::medium(12.5)),
        )
        .fill(fill)
        .min_size(vec2(width, 30.0)),
    )
}

/// Secondary actions share the height and type of primary and destructive buttons.
pub fn secondary_button(ui: &mut Ui, text: &str, enabled: bool, width: f32) -> Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(crate::i18n::tr(text)).min_size(vec2(width, 30.0)),
    )
}

/// An action that requires explicit destructive confirmation.
pub fn danger_button(ui: &mut Ui, text: &str, enabled: bool, width: f32) -> Response {
    let tokens = Tokens::get(ui.ctx());
    let fill = if enabled { tokens.danger } else { tokens.hover };
    let color = if enabled {
        theme::contrasting_text(fill)
    } else {
        tokens.text_faint
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(
            egui::RichText::new(crate::i18n::tr(text))
                .color(color)
                .font(theme::medium(12.5)),
        )
        .fill(fill)
        .min_size(vec2(width, 30.0)),
    )
}

/// Keep the same icons, order and selection indicator in every diff.
pub fn diff_layout_buttons(ui: &mut Ui, split: bool) -> Option<bool> {
    let tokens = Tokens::get(ui.ctx());
    let mut selected = None;
    for (mode, icon, label) in [
        (false, "rows-2", "Unified"),
        (true, "columns-2", "Side by side"),
    ] {
        let button = icons::small_button(ui, icon, label);
        if split == mode {
            active_underline(ui, button.rect, tokens.accent);
        }
        if button.clicked() {
            selected = Some(mode);
        }
    }
    selected
}

/// A round avatar: the author's picture when one is loaded (see `avatars`), their initials in
/// a colour of their own until then.
pub fn avatar(ui: &Ui, center: egui::Pos2, radius: f32, name: &str, email: &str) {
    let rect = Rect::from_center_size(center, vec2(radius * 2.0, radius * 2.0));
    if crate::avatars::paint(ui, rect, email) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let painter = ui.painter();
    let fill = t.lane(name_hash(name));
    painter.circle_filled(center, radius, fill);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        initials(name),
        theme::semibold(radius * 0.8),
        theme::contrasting_text(fill),
    );
}

fn initials(name: &str) -> String {
    let mut parts = name.split_whitespace().filter_map(|w| w.chars().next());
    let first = parts.next().unwrap_or('?');
    let last = parts.next_back();
    let mut s: String = first.to_uppercase().collect();
    if let Some(l) = last {
        s.extend(l.to_uppercase());
    }
    s
}

fn name_hash(name: &str) -> usize {
    name.bytes()
        .fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize))
}

/// The accent line under an active toolbar toggle.
pub fn active_underline(ui: &Ui, button: Rect, color: Color32) {
    ui.painter().line_segment(
        [
            button.left_bottom() + vec2(6.0, -1.0),
            button.right_bottom() + vec2(-6.0, -1.0),
        ],
        egui::Stroke::new(2.0, color),
    );
}

/// The terminal panel's strip: one tab per shell, `+` with a shell menu, and close.
pub fn terminal_tabs(
    ui: &mut Ui,
    terminals: &[crate::terminal::Terminal],
    active: usize,
    acts: &mut Vec<super::Action>,
) {
    let t = Tokens::get(ui.ctx());
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().rect_filled(strip, 0.0, t.tab_strip);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(strip.shrink2(vec2(4.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Max)),
    );
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 2.0;
    for (i, term) in terminals.iter().enumerate() {
        let selected = i == active;
        let label = format!("{} {}", i + 1, term.shell);
        let font = if selected {
            theme::semibold(11.5)
        } else {
            theme::medium(11.5)
        };
        let galley =
            ui.painter()
                .layout_no_wrap(label, font, if selected { t.text } else { t.text_dim });
        let (rect, resp) =
            ui.allocate_exact_size(vec2(galley.size().x + 44.0, 26.0), Sense::click());
        let shape = CornerRadius {
            nw: t.radius as u8,
            ne: t.radius as u8,
            sw: 0,
            se: 0,
        };
        if selected {
            ui.painter().rect_filled(rect, shape, t.card);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, shape, t.hover);
        }
        icons::paint(
            ui,
            Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), vec2(14.0, 14.0)),
            "square-terminal",
            12.0,
            t.text_faint,
        );
        ui.painter().galley(
            pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
            galley,
            t.text,
        );
        let x_rect =
            Rect::from_center_size(pos2(rect.right() - 11.0, rect.center().y), vec2(16.0, 16.0));
        let x = ui
            .interact(x_rect, resp.id.with("close"), Sense::click())
            .on_hover_text(crate::i18n::tr("Close (ends the shell)"));
        if x.hovered() {
            ui.painter().rect_filled(x_rect, t.radius_sm, t.pressed);
        }
        icons::paint(ui, x_rect, "x", 11.0, t.text_faint);
        if x.clicked() {
            acts.push(super::Action::CloseTerminal(i));
        } else if resp.clicked() {
            acts.push(super::Action::SelectTerminal(i));
        }
    }
    ui.add_space(4.0);
    let plus = icons::small_button(ui, "plus", "New terminal");
    if plus.clicked() {
        acts.push(super::Action::NewTerminal {
            shell: None,
            cwd: None,
        });
    }
    egui::Popup::context_menu(&plus)
        .style(crate::theme::menu_style)
        .show(|ui| {
            for shell in crate::terminal::available_shells() {
                if ui.button(&shell.label).clicked() {
                    acts.push(super::Action::NewTerminal {
                        shell: Some(shell),
                        cwd: None,
                    });
                }
            }
        });
    let more = icons::small_button(ui, "chevron-down", "New terminal with…");
    egui::Popup::menu(&more)
        .style(crate::theme::menu_style)
        .show(|ui| {
            for shell in crate::terminal::available_shells() {
                if ui.button(&shell.label).clicked() {
                    acts.push(super::Action::NewTerminal {
                        shell: Some(shell),
                        cwd: None,
                    });
                }
            }
        });
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(4.0);
        if icons::small_button(ui, "x", "Hide the panel (shells keep running)").clicked() {
            acts.push(super::Action::ToggleTerminal);
        }
    });
}

/// A shortcut applies only to the item whose context menu is open.
pub fn context_menu_item(
    ui: &mut Ui,
    label: impl Into<egui::WidgetText>,
    key: egui::Key,
    enabled: bool,
) -> bool {
    let command = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    let shortcut = format!("{command}+Shift+{}", key.name());
    let clicked = ui
        .add_enabled(enabled, egui::Button::new(label).shortcut_text(shortcut))
        .clicked();
    let pressed = enabled && ui.input_mut(|i| consume_context_shortcut(i, key));
    if pressed {
        ui.close();
    }
    clicked || pressed
}

/// Native egui integrations turn Cmd/Ctrl+C, including Shift+C, into `Copy`.
pub(super) fn consume_context_shortcut(input: &mut egui::InputState, key: egui::Key) -> bool {
    if key == egui::Key::C
        && input.modifiers.command
        && input.modifiers.shift
        && !input.modifiers.alt
        && let Some(index) = input
            .events
            .iter()
            .position(|event| matches!(event, egui::Event::Copy))
    {
        input.events.remove(index);
        return true;
    }
    input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, key)
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;

    #[test]
    fn shifted_copy_handles_native_copy_events_without_stealing_plain_copy() {
        for (shift, expected) in [(true, true), (false, false)] {
            let ctx = egui::Context::default();
            let modifiers = egui::Modifiers {
                command: true,
                shift,
                ..Default::default()
            };
            let raw = egui::RawInput {
                events: vec![egui::Event::ModifiersChanged(modifiers), egui::Event::Copy],
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                ui.ctx().input_mut(|input| {
                    assert_eq!(consume_context_shortcut(input, egui::Key::C), expected);
                    assert_eq!(
                        input.events.iter().any(|e| matches!(e, egui::Event::Copy)),
                        !expected
                    );
                });
            });
            output.textures_delta.clear();
        }
    }
}

/// The "Open with…" submenu: every editor of the settings, for `path` in the repository.
pub(super) fn open_with_menu(
    ui: &mut Ui,
    path: &std::path::Path,
    line: Option<u32>,
    acts: &mut Vec<Action>,
) {
    let editors = crate::settings::Settings::get(ui.ctx()).editors;
    let mut editors = editors
        .iter()
        .filter(|editor| !editor.command.trim().is_empty())
        .peekable();
    if editors.peek().is_none() {
        return;
    }
    ui.menu_button(crate::i18n::tr("Open with…"), |ui| {
        for editor in editors {
            let name = if editor.name.trim().is_empty() {
                &editor.command
            } else {
                &editor.name
            };
            if ui.button(name).clicked() {
                acts.push(Action::OpenWith(
                    path.to_path_buf(),
                    editor.command.clone(),
                    line,
                ));
                ui.close();
            }
        }
    });
}

pub fn file_view_menu_item(ui: &mut Ui, label: &str, key: egui::Key) -> bool {
    context_menu_item(ui, crate::i18n::tr(label), key, true)
}

/// Right-click menu for a file of the working tree or a commit: open it, its folder, copy path.
/// Right-click menu of a file. `rev`: the commit it is shown in (history and blame start there);
/// `ignorable`: a working-tree file that can be added to `.gitignore`.
pub fn file_menu(
    resp: &Response,
    path: &str,
    rev: Option<&str>,
    ignorable: bool,
    acts: &mut Vec<super::Action>,
) {
    use super::Action;
    use super::file_view::FileTab;
    egui::Popup::context_menu(resp)
        .style(crate::theme::menu_style)
        .show(|ui| {
            let rel = std::path::PathBuf::from(path);
            if context_menu_item(ui, crate::i18n::tr("Open file"), egui::Key::O, true) {
                acts.push(Action::OpenPath(rel.clone()));
            }
            if rev.is_none() && ui.button(crate::i18n::tr("Edit in Ramal")).clicked() {
                acts.push(Action::EditFile(path.to_owned(), None));
                ui.close();
            }
            if context_menu_item(ui, crate::i18n::tr("Open in editor"), egui::Key::E, true) {
                acts.push(Action::OpenInEditor(rel.clone()));
            }
            open_with_menu(ui, &rel, None, acts);
            if ui.button(super::reveal_label()).clicked() {
                acts.push(Action::OpenPath(
                    rel.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
                ));
            }
            ui.separator();
            if file_view_menu_item(ui, "File history", egui::Key::H) {
                acts.push(Action::FileView {
                    path: path.to_owned(),
                    rev: rev.map(str::to_owned),
                    tab: FileTab::History,
                });
            }
            if file_view_menu_item(ui, "Blame", egui::Key::B) {
                acts.push(Action::FileView {
                    path: path.to_owned(),
                    rev: rev.map(str::to_owned),
                    tab: FileTab::Blame,
                });
            }
            if ignorable {
                ui.menu_button(crate::i18n::tr("Ignore"), |ui| {
                    for (label, pattern, untrack) in ignore_patterns(path) {
                        if ui.button(label).clicked() {
                            acts.push(Action::Ignore {
                                pattern,
                                path: untrack,
                            });
                        }
                    }
                });
            }
            ui.separator();
            if context_menu_item(ui, crate::i18n::tr("Copy path"), egui::Key::C, true) {
                ui.ctx().copy_text(path.to_owned());
            }
        });
}

/// The ways to ignore `path`: (menu label, `.gitignore` line, what to stop tracking).
fn ignore_patterns(path: &str) -> Vec<(String, String, String)> {
    let p = std::path::Path::new(path);
    let mut out = vec![(
        crate::i18n::tr("This file").to_owned(),
        format!("/{path}"),
        path.to_owned(),
    )];
    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
        out.push((
            crate::i18n::message("All .{ext} files", &[("ext", ext)]),
            format!("*.{ext}"),
            path.to_owned(),
        ));
    }
    if let Some(dir) = path.rsplit_once('/').map(|(d, _)| d) {
        out.push((
            crate::i18n::message("Folder {dir}/", &[("dir", dir)]),
            format!("/{dir}/"),
            dir.to_owned(),
        ));
    }
    out
}

/// How a slider's value reads in the box beside it.
#[derive(Clone, Copy)]
pub enum SliderUnit {
    /// `1.25` reads `125 %`.
    Percent,
    /// The number and a unit after it, like ` px`.
    Suffix(&'static str),
}

/// A slider: a rail filled up to a round knob in the theme's accent, and the value beside it
/// to drag or type. Returns the slider's and the box's response together.
pub fn slider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    unit: SliderUnit,
) -> Response {
    const KNOB: f32 = 7.0;
    let t = Tokens::get(ui.ctx());
    let (min, max) = (*range.start(), *range.end());
    ui.horizontal(|ui| {
        let size = vec2(ui.spacing().slider_width, ui.spacing().interact_size.y);
        let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let resp_hover = resp.clone();
        let track = rect.x_range().shrink(KNOB);
        if let Some(p) = resp.interact_pointer_pos() {
            let f = ((p.x - track.min) / track.span()).clamp(0.0, 1.0);
            let mut v = min + f * (max - min);
            if step > 0.0 {
                v = min + ((v - min) / step).round() * step;
            }
            let v = v.clamp(min, max);
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                resp.mark_changed();
            }
        }
        let f = if max > min {
            ((*value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let y = rect.center().y;
        let x = track.min + f * track.span();
        let p = ui.painter();
        let rail = Rect::from_min_max(pos2(rect.left(), y - 2.0), pos2(rect.right(), y + 2.0));
        p.rect_filled(rail, 2.0, t.field_border);
        p.rect_filled(rail.with_max_x(x), 2.0, t.accent.gamma_multiply(0.6));
        let lifted = resp_hover.hovered() || resp_hover.dragged();
        p.circle_filled(pos2(x, y), if lifted { KNOB + 1.0 } else { KNOB }, t.accent);
        let resp = resp.on_hover_cursor(egui::CursorIcon::Grab);

        let mut drag = egui::DragValue::new(value)
            .range(min..=max)
            .speed(step.max(0.01));
        drag = match unit {
            SliderUnit::Percent => drag
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                .custom_parser(|s| {
                    let n: f64 = s.trim().trim_end_matches('%').trim().parse().ok()?;
                    Some(n / 100.0)
                }),
            SliderUnit::Suffix(suffix) => drag.suffix(suffix),
        };
        resp | ui.add(drag)
    })
    .inner
}
