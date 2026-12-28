//! Central pane: the commit graph of every branch, with branch pills on the left, search and
//! older history loaded as you scroll.

use egui::{
    Align2, Color32, CornerRadius, FontId, Key, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2,
};

use super::branch_filter::{BranchFilter, local_ref, remote_ref};
use super::columns::{Bar, Cols, MIN_COL_W, MIN_GRAPH_W, MIN_REFS_W};
use super::widgets;
use super::{
    Action, Dialog, QuickEdit, Refresh, RepoTab, Undo, WIP_HASH, compare_action,
    fast_forward_action, merge_action, ops, rebase_action,
};
use crate::git::{self, Refs};
use crate::icons;
use crate::settings::Settings;
use crate::tab_look::TabColor;
use crate::theme::{self, Tokens};

const ROW_H: f32 = 28.0;
/// Space between rows, which the graph's lines cross.
const ROW_GAP: f32 = 2.0;
/// From one row to the next.
const ROW_PITCH: f32 = ROW_H + ROW_GAP;
const LANE_W: f32 = 16.0;
/// Radius of the corner where a line from a dot turns into another lane.
const CORNER_R: f32 = 7.0;
const MAX_LANES_SHOWN: usize = 24;
/// How much darker the pills that are not checked out are (0 = same colour, 1 = black).
const DIMMED: f32 = 0.4;
/// A translucent black, so the column handles read as dark on every theme's header.
const HANDLE_COLOR: Color32 = Color32::from_black_alpha(130);
const HANDLE_WIDTH: f32 = 2.0;
/// How far a handle sits left of the column it resizes.
const HANDLE_GAP: f32 = 5.0;
const AVATAR_D: f32 = 20.0;
/// Worktrees get a small house badge beside the commit they have checked out.
const WORKTREE_BADGE_R: f32 = 7.0;
/// Names are drawn next to the badges only while there are at most this many worktrees;
/// the tooltip always gives the name and path.
const WORKTREE_LABEL_LIMIT: usize = 4;

fn worktree_badge_center(point: Pos2) -> Pos2 {
    point + egui::vec2(14.0, -14.0)
}

/// A worktree's badge: a filled house for the open worktree, an outlined one for the others.
fn paint_worktree_badge(p: &egui::Painter, center: Pos2, t: Tokens, current: bool) {
    let r = WORKTREE_BADGE_R;
    if current {
        p.circle_filled(center, r, t.accent);
        p.circle_stroke(center, r, Stroke::new(1.0, t.accent_text));
    } else {
        p.circle_filled(center, r, t.dock);
        p.circle_stroke(center, r, Stroke::new(1.5, t.accent));
    }
    let color = if current { t.accent_text } else { t.accent };
    let stroke = Stroke::new(1.2, color);
    p.add(egui::Shape::line(
        vec![
            center + egui::vec2(-3.5, -0.5),
            center + egui::vec2(0.0, -4.0),
            center + egui::vec2(3.5, -0.5),
        ],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![
            center + egui::vec2(-2.5, -0.5),
            center + egui::vec2(-2.5, 3.0),
            center + egui::vec2(2.5, 3.0),
            center + egui::vec2(2.5, -0.5),
        ],
        stroke,
    ));
}

/// A high-contrast marker for the checked-out commit, independent of branch decorations.
fn paint_head(p: &egui::Painter, point: Pos2, t: Tokens) {
    p.circle_filled(point, 10.0, t.accent);
    p.circle_stroke(point, 10.0, Stroke::new(1.5, t.accent_text));
    let color = t.accent_text;
    let stroke = Stroke::new(1.6, color);
    p.add(egui::Shape::line(
        vec![
            point + vec2(-6.0, -1.0),
            point + vec2(0.0, -6.0),
            point + vec2(6.0, -1.0),
        ],
        stroke,
    ));
    p.add(egui::Shape::line(
        vec![
            point + vec2(-4.0, -1.0),
            point + vec2(-4.0, 5.0),
            point + vec2(4.0, 5.0),
            point + vec2(4.0, -1.0),
        ],
        stroke,
    ));
    p.line_segment([point + vec2(0.0, 2.0), point + vec2(0.0, 5.0)], stroke);
}

fn head_button(ui: &Ui, enabled: bool, id: &str) -> bool {
    let bounds = ui.available_rect_before_wrap();
    let mut clicked = false;
    egui::Area::new(ui.id().with(id))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(
            (bounds.right() - 55.0).max(bounds.left()),
            (bounds.bottom() - 55.0).max(bounds.top()),
        ))
        .show(ui.ctx(), |ui| {
            let t = Tokens::get(ui.ctx());
            let response = ui
                .add_enabled(
                    enabled,
                    egui::Button::image(icons::image("house", 19.0, t.accent_text))
                        .fill(t.accent)
                        .min_size(vec2(38.0, 38.0)),
                )
                .on_hover_text(crate::i18n::tr("Go to current commit"));
            clicked = response.clicked();
        });
    clicked
}

/// Controls for the branch timeline. Zoom changes graph spacing without changing the app scale.
fn timeline_controls(ui: &Ui, head_available: bool) -> (f32, bool, bool) {
    let zoom_id = ui.id().with("timeline-zoom");
    let hand_id = ui.id().with("timeline-hand");
    let mut zoom = ui.data(|data| data.get_temp::<f32>(zoom_id)).unwrap_or(1.0);
    let mut hand = ui
        .data(|data| data.get_temp::<bool>(hand_id))
        .unwrap_or(false);
    let mut home = false;
    let bounds = ui.available_rect_before_wrap();
    egui::Area::new(ui.id().with("timeline-controls"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(
            (bounds.right() - 181.0).max(bounds.left()),
            (bounds.bottom() - 55.0).max(bounds.top()),
        ))
        .show(ui.ctx(), |ui| {
            let t = Tokens::get(ui.ctx());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let button = |icon: &str, fill: Color32| {
                    egui::Button::image(icons::image(icon, 19.0, theme::contrasting_text(fill)))
                        .fill(fill)
                        .min_size(vec2(38.0, 38.0))
                };
                if ui
                    .add_enabled(zoom > 0.85, button("minus", t.accent))
                    .on_hover_text(crate::i18n::tr("Zoom out branch graph"))
                    .clicked()
                {
                    zoom = (zoom - 0.15).max(0.85);
                }
                if ui
                    .add_enabled(zoom < 2.2, button("plus", t.accent))
                    .on_hover_text(crate::i18n::tr("Zoom in branch graph"))
                    .clicked()
                {
                    zoom = (zoom + 0.15).min(2.2);
                }
                if ui
                    .add(button("hand", if hand { t.warning } else { t.accent }))
                    .on_hover_text(crate::i18n::tr("Drag to move the branch graph"))
                    .clicked()
                {
                    hand = !hand;
                }
                if ui
                    .add_enabled(head_available, button("house", t.accent))
                    .on_hover_text(crate::i18n::tr("Go to current commit"))
                    .clicked()
                {
                    home = true;
                }
            });
        });
    ui.data_mut(|data| {
        data.insert_temp(zoom_id, zoom);
        data.insert_temp(hand_id, hand);
    });
    (zoom, hand, home)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TimelineLinkKind {
    Parent,
    Merge,
    CherryPick,
    Revert,
}

#[derive(Clone)]
struct TimelineLink {
    row: usize,
    source: usize,
    kind: TimelineLinkKind,
    points: Vec<Pos2>,
}

/// Clip a polyline to the edge of its endpoint commit markers.
fn trim_timeline_start(points: &[Pos2], radius: f32) -> Vec<Pos2> {
    let Some(&center) = points.first() else {
        return Vec::new();
    };
    for (i, pair) in points.windows(2).enumerate() {
        if (pair[1] - center).length() < radius {
            continue;
        }
        let segment = pair[1] - pair[0];
        let offset = pair[0] - center;
        let a = segment.length_sq();
        if a <= f32::EPSILON {
            continue;
        }
        let b = 2.0 * offset.dot(segment);
        let c = offset.length_sq() - radius * radius;
        let fraction = ((-b + (b * b - 4.0 * a * c).max(0.0).sqrt()) / (2.0 * a)).clamp(0.0, 1.0);
        let mut trimmed = vec![pair[0] + segment * fraction];
        trimmed.extend_from_slice(&points[i + 1..]);
        return trimmed;
    }
    Vec::new()
}

/// Relation paths start at the destination commit and end at their source.
fn paint_timeline_relation(p: &egui::Painter, points: &[Pos2], stroke: Stroke, dashed: bool) {
    let mut path = trim_timeline_start(points, 9.5);
    path.reverse();
    path = trim_timeline_start(&path, 9.5);
    path.reverse();
    if path.len() < 2 {
        return;
    }
    if dashed {
        p.add(egui::Shape::dashed_line(&path, stroke, 5.0, 4.0));
    } else {
        p.add(egui::Shape::line(path.clone(), stroke));
    }
    let tip = path[0];
    let Some(next) = path
        .iter()
        .copied()
        .find(|point| (*point - tip).length() >= 3.0)
    else {
        return;
    };
    let direction = (tip - next).normalized();
    let base = tip - direction * 8.0;
    let side = egui::vec2(-direction.y, direction.x) * 4.0;
    p.add(egui::Shape::convex_polygon(
        vec![tip, base + side, base - side],
        stroke.color,
        Stroke::NONE,
    ));
}

/// Lay out commits in Git's existing order, reserving room for each day label.
/// A day can occur in more than one run when author dates disagree with history order.
fn timeline_day_positions(
    commits: &[git::Commit],
    zoom: f32,
) -> (Vec<f32>, Vec<(f32, String)>, f32) {
    let step = 36.0 * zoom;
    let mut positions = vec![0.0; commits.len()];
    let mut days: Vec<(f32, String)> = Vec::new();
    let mut last_position = None::<f32>;
    for (row, commit) in commits
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, c)| c.hash != WIP_HASH)
    {
        let day = commit.date.split_whitespace().next().unwrap_or_default();
        let day = if day.len() == 10
            && day.as_bytes().get(4) == Some(&b'-')
            && day.as_bytes().get(7) == Some(&b'-')
        {
            day
        } else {
            ""
        };
        let position = if days.last().is_none_or(|(_, previous)| previous != day) {
            let start = match (days.last(), last_position) {
                (Some((start, _)), Some(last)) => (last + step * 0.5).max(*start + 90.0),
                _ => 0.0,
            };
            days.push((start, day.to_owned()));
            start + step * 0.5
        } else {
            last_position.unwrap_or(0.0) + step
        };
        positions[row] = position;
        last_position = Some(position);
    }
    let mut end = match (days.last(), last_position) {
        (Some((start, _)), Some(last)) => (last + step * 0.5).max(*start + 90.0),
        _ => 0.0,
    };
    if let Some(row) = commits.iter().position(|c| c.hash == WIP_HASH) {
        positions[row] = end + step * 0.5;
        end = positions[row] + step * 0.5;
    }
    (positions, days, end)
}

/// Pack unrelated, non-overlapping branches together, keeping connected lanes apart.
fn pack_timeline_lanes(bounds: &[(f32, f32)], connected: &[Vec<bool>]) -> (Vec<usize>, usize) {
    let mut occupied: Vec<Vec<usize>> = Vec::new();
    let mut lanes = Vec::with_capacity(bounds.len());
    for (lane, &(lo, hi)) in bounds.iter().enumerate() {
        let row = occupied
            .iter()
            .position(|members| {
                members.iter().all(|&other| {
                    !connected[lane][other]
                        && (hi + 12.0 < bounds[other].0 || lo > bounds[other].1 + 12.0)
                })
            })
            .unwrap_or(occupied.len());
        if row == occupied.len() {
            occupied.push(Vec::new());
        }
        occupied[row].push(lane);
        lanes.push(row);
    }
    (lanes, occupied.len())
}

/// Distance to the actual curve, rather than its bounding box, so crossing links and nodes
/// remain independently usable. The endpoints belong to the commit widgets themselves.
fn timeline_link_distance(points: &[Pos2], pointer: Pos2) -> Option<f32> {
    if points.len() < 2
        || pointer.distance(points[0]) < 13.0
        || pointer.distance(*points.last()?) < 13.0
    {
        return None;
    }
    points
        .windows(2)
        .map(|pair| {
            let delta = pair[1] - pair[0];
            let fraction = if delta.length_sq() > 0.0 {
                ((pointer - pair[0]).dot(delta) / delta.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            pointer.distance(pair[0] + delta * fraction)
        })
        .min_by(f32::total_cmp)
}

/// Apply the same ref visibility as the Git graph, which always keeps HEAD visible.
fn timeline_visible_refs(refs: &Refs, filter: &BranchFilter) -> Refs {
    let mut visible = refs.clone();
    visible.local.retain(|branch| {
        refs.current.as_deref() == Some(branch.name.as_str())
            || filter.shows(&local_ref(&branch.name))
    });
    for (_, branches) in &mut visible.remotes {
        branches.retain(|branch| filter.shows(&remote_ref(&branch.name)));
    }
    visible
}

#[derive(Clone, Copy)]
struct RowLayout {
    cols: Cols,
    lanes: usize,
    now: i64,
    color_rows: bool,
}

/// Distinct hues for successive rows; the sequence repeats for longer histories.
const ROW_TINTS: [Color32; 20] = [
    Color32::from_rgb(240, 90, 90),
    Color32::from_rgb(75, 160, 230),
    Color32::from_rgb(230, 160, 65),
    Color32::from_rgb(100, 190, 130),
    Color32::from_rgb(175, 115, 220),
    Color32::from_rgb(75, 190, 190),
    Color32::from_rgb(235, 120, 165),
    Color32::from_rgb(155, 175, 70),
    Color32::from_rgb(125, 135, 235),
    Color32::from_rgb(215, 125, 85),
    Color32::from_rgb(85, 180, 155),
    Color32::from_rgb(210, 115, 210),
    Color32::from_rgb(180, 165, 90),
    Color32::from_rgb(90, 150, 180),
    Color32::from_rgb(225, 145, 130),
    Color32::from_rgb(120, 180, 90),
    Color32::from_rgb(150, 120, 185),
    Color32::from_rgb(190, 150, 110),
    Color32::from_rgb(95, 175, 215),
    Color32::from_rgb(195, 115, 145),
];

/// Commits known to be reachable from any loaded remote-tracking ref.
fn timeline_remote_rows(
    commits: &[git::Commit],
    index: &std::collections::HashMap<&str, usize>,
    refs: &git::Refs,
) -> Vec<bool> {
    let mut reachable = vec![false; commits.len()];
    let mut pending: Vec<usize> = refs
        .remotes
        .iter()
        .flat_map(|(_, branches)| branches)
        .filter_map(|branch| index.get(branch.target.as_str()).copied())
        .collect();
    while let Some(row) = pending.pop() {
        if std::mem::replace(&mut reachable[row], true) {
            continue;
        }
        pending.extend(
            commits[row]
                .parents
                .iter()
                .filter_map(|parent| index.get(parent.as_str()).copied()),
        );
    }
    reachable
}

/// First-parent commits ahead of an upstream, only when its loaded tip is reached.
fn timeline_ahead_rows(
    commits: &[git::Commit],
    index: &std::collections::HashMap<&str, usize>,
    tip: &str,
    upstream: &str,
) -> Vec<usize> {
    let mut rows = Vec::new();
    let mut cursor = Some(tip);
    while let Some(hash) = cursor {
        if hash == upstream {
            return rows;
        }
        let Some(&row) = index.get(hash) else {
            return Vec::new();
        };
        if rows.len() >= commits.len() {
            return Vec::new();
        }
        rows.push(row);
        cursor = commits[row].parents.first().map(String::as_str);
    }
    Vec::new()
}

/// Choose a visual counterpart without changing the configured upstream.
fn timeline_remote<'a>(
    local: &git::Branch,
    refs: &'a Refs,
    commits: &[git::Commit],
    index: &std::collections::HashMap<&str, usize>,
) -> Option<&'a git::Branch> {
    let remotes = refs.remotes.iter().flat_map(|(_, branches)| branches);
    if !local.upstream.is_empty() {
        return remotes
            .into_iter()
            .find(|remote| remote.name == local.upstream);
    }
    let mut matching = remotes.filter(|remote| {
        remote
            .name
            .split_once('/')
            .is_some_and(|(_, name)| name == local.name)
    });
    let remote = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    if remote.target == local.target
        || !timeline_ahead_rows(commits, index, &local.target, &remote.target).is_empty()
    {
        Some(remote)
    } else {
        None
    }
}

/// A same-named remote at an already grouped tip represents the same visible point.
fn timeline_remote_lane(
    remote: &git::Branch,
    locals: &[git::Branch],
    selected: &[Option<&git::Branch>],
) -> Option<usize> {
    selected
        .iter()
        .position(|candidate| candidate.is_some_and(|candidate| candidate.name == remote.name))
        .or_else(|| {
            locals.iter().enumerate().position(|(index, local)| {
                let same_name = remote
                    .name
                    .split_once('/')
                    .is_some_and(|(_, name)| name == local.name);
                let same_tip = remote.target == local.target
                    || selected[index].is_some_and(|candidate| candidate.target == remote.target);
                same_name && same_tip
            })
        })
}

/// The working-tree marker connects to the active lane's own marker at HEAD.
fn timeline_parent_lane(
    hash: &str,
    parent: &str,
    lane: usize,
    lane_tip: &str,
    parent_owner: Option<usize>,
) -> Option<usize> {
    if hash == WIP_HASH && parent == lane_tip {
        Some(lane)
    } else {
        parent_owner
    }
}

/// Use the actual background, including imported themes, rather than the theme name.
fn dark_graph(t: Tokens) -> bool {
    u32::from(t.dock.r()) * 299 + u32::from(t.dock.g()) * 587 + u32::from(t.dock.b()) * 114
        < 128_000
}

/// A muted blue for the timeline on dark backgrounds.
fn timeline_accent(t: Tokens) -> Color32 {
    if t.kind == crate::theme::ThemeKind::MediumGray {
        Color32::from_rgb(159, 184, 199)
    } else if dark_graph(t) {
        Color32::from_rgb(133, 166, 185)
    } else {
        t.accent
    }
}

fn row_background(t: Tokens, index: usize, hovered: bool, selected: bool) -> Color32 {
    let tint = ROW_TINTS[index % ROW_TINTS.len()];
    let base = if selected { t.row_selected } else { t.dock };
    if dark_graph(t) {
        // Equalise perceived brightness so warm and cool rows have a consistent shade. Hover
        // lifts the whole shade instead of making its hue more saturated.
        let luminance = (299 * i32::from(tint.r())
            + 587 * i32::from(tint.g())
            + 114 * i32::from(tint.b())) as f32
            / 1000.0;
        let channel = |base: u8, tint: u8| {
            let chroma = if selected {
                0.0
            } else {
                (f32::from(tint) - luminance) * 0.22
            };
            let lift = if selected { 0.0 } else { 4.0 };
            (f32::from(base) + chroma + lift + if hovered { 10.0 } else { 0.0 })
                .round()
                .clamp(0.0, 255.0) as u8
        };
        return Color32::from_rgb(
            channel(base.r(), tint.r()),
            channel(base.g(), tint.g()),
            channel(base.b(), tint.b()),
        );
    }
    let amount = if selected {
        if hovered { 0.06 } else { 0.0 }
    } else if hovered {
        0.24
    } else {
        0.12
    };
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round() as u8;
    Color32::from_rgb(
        mix(base.r(), tint.r()),
        mix(base.g(), tint.g()),
        mix(base.b(), tint.b()),
    )
}

/// Keeps the widths after a drag of `bar` from the preferred `prefs` in the settings.
/// Only what changed: hidden columns keep their width. The graph keeps its fit to the lanes
/// unless its own bar is dragged: dragging another bar in a narrow view would otherwise save
/// the squeezed graph width, and the graph would stay that narrow once the view widens.
fn save_drag(next: &mut Settings, bar: Bar, prefs: &Cols, widths: &Cols) {
    next.last_resized = Some(bar);
    for (col, setting) in [
        (Bar::Refs, &mut next.refs_width),
        (Bar::Graph, &mut next.graph_width),
        (Bar::Hash, &mut next.hash_width),
        (Bar::Author, &mut next.author_width),
        (Bar::Date, &mut next.date_width),
    ] {
        if col == Bar::Graph && bar != Bar::Graph {
            continue;
        }
        if widths.width(col) != prefs.width(col) {
            *setting = widths.width(col);
        }
    }
    next.column_push = widths.push;
}

fn author_colour_picker(ui: &mut Ui, rgb: &mut [u8; 3], t: &Tokens) -> bool {
    let original = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let label = crate::i18n::tr("Choose author colour");
    let button = ui.add(
        egui::Button::new("")
            .fill(original)
            .min_size(vec2(24.0, ui.spacing().interact_size.y)),
    );
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, ui.is_enabled(), label)
    });
    let button = button.on_hover_text(label);

    let mut color = original;
    egui::Popup::menu(&button)
        .width(245.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let current = TabColor::ALL
                .into_iter()
                .find(|preset| preset.color(t) == color);
            if let Some(preset) = TabColor::swatches(ui, current, t) {
                color = preset.color(t);
                ui.close();
            }
            ui.collapsing(crate::i18n::tr("Custom colour"), |ui| {
                ui.spacing_mut().slider_width = 220.0;
                let mut custom = color;
                if egui::color_picker::color_picker_color32(
                    ui,
                    &mut custom,
                    egui::color_picker::Alpha::Opaque,
                ) {
                    color = custom;
                }
            });
        });

    if color == original {
        return false;
    }
    let [r, g, b, _] = color.to_array();
    *rgb = [r, g, b];
    true
}

impl RepoTab {
    /// Drag handles on the column borders of the header. A drag changes the preferred width
    /// of the handle's column in the settings (the app saves them from there); `columns`
    /// works out what that squeezes.
    ///
    /// Call this after the header background is painted, or the fill covers the lines.
    fn column_handles(
        &self,
        ui: &mut Ui,
        header: Rect,
        prefs: &Cols,
        cols: &Cols,
        settings: &Settings,
    ) {
        let t = Tokens::get(ui.ctx());
        let mut next = settings.clone();
        // The right-hand columns start their text exactly on the border: keep the line off it.
        let right = header.right() - HANDLE_GAP;
        // (bar, x of the border, shown)
        let borders = [
            (Bar::Refs, header.left() + cols.refs, true),
            (Bar::Graph, header.left() + cols.refs + cols.graph, true),
            (Bar::Hash, right - cols.trailing(), cols.hash > 0.0),
            (
                Bar::Author,
                right - cols.author - cols.date,
                cols.author > 0.0,
            ),
            (Bar::Date, right - cols.date, cols.date > 0.0),
        ];
        for (bar, x, shown) in borders {
            if !shown {
                continue;
            }
            let grab =
                Rect::from_center_size(pos2(x, header.center().y), vec2(10.0, header.height()));
            let resp = ui
                .interact(
                    grab,
                    ui.id().with(("col-handle", bar)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let active = resp.hovered() || resp.dragged();
            ui.painter().line_segment(
                [pos2(x, header.top() + 5.0), pos2(x, header.bottom() - 5.0)],
                Stroke::new(HANDLE_WIDTH, if active { t.accent } else { HANDLE_COLOR }),
            );
            // A dragged graph width can cut lanes off; a double-click fits it to them again.
            if bar == Bar::Graph && resp.double_clicked() {
                next.graph_width = 0.0;
                continue;
            }
            // Measured from the pointer, not its movement: past a column's limit the bar waits
            // there and only moves again once the pointer comes back to it.
            let dx = resp
                .interact_pointer_pos()
                .map_or(0.0, |pointer| pointer.x - x);
            if !resp.dragged() || dx == 0.0 {
                continue;
            }
            let widths = bar.drag(prefs, settings.last_resized, dx, header.width());
            save_drag(&mut next, bar, prefs, &widths);
        }
        if next != *settings {
            next.set(ui.ctx());
            // The new widths apply from the next frame: make sure there is one.
            ui.ctx().request_repaint();
        }
    }

    fn branch_style(
        &self,
        hash: &str,
        lane: usize,
        t: &Tokens,
    ) -> (Color32, f32, crate::branch_styles::LineStyle) {
        let rule = self
            .branch_style_assignments
            .get(hash)
            .and_then(|i| self.branch_style_rules.get(*i));
        match rule {
            Some(rule) => (
                rule.color
                    .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                    .unwrap_or_else(|| t.lane(lane)),
                2.0 * rule.width.clamp(0.5, 4.0),
                rule.line_style(),
            ),
            None => (t.lane(lane), 2.0, crate::branch_styles::LineStyle::Solid),
        }
    }

    /// A branch label belongs to its own ref, even when other refs share its commit.
    fn badge_color(&self, badge: &Badge, fallback: Color32) -> Color32 {
        badge_color(&self.branch_style_rules, badge, fallback)
    }

    pub(super) fn repository_settings_panel(&mut self, ui: &mut Ui) {
        widgets::panel_header(ui, "Repository settings", |ui| {
            if icons::small_button(ui, "x", "Close (Esc)").clicked() {
                self.repo_settings_open = false;
            }
        });
        egui::ScrollArea::both()
            .id_salt("repository_settings")
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.collapsing(
                    crate::i18n::tr("Repository Git and SSH").to_uppercase(),
                    |ui| self.repo_git_settings(ui),
                );
                ui.collapsing(
                    crate::i18n::tr("Repository task links").to_uppercase(),
                    |ui| self.task_link_settings(ui),
                );
                ui.collapsing(
                    crate::i18n::tr("Repository branch styles").to_uppercase(),
                    |ui| self.branch_styles_settings(ui),
                );
                ui.collapsing(
                    crate::i18n::tr("Repository branch names").to_uppercase(),
                    |ui| self.branch_names_settings(ui),
                );
                ui.collapsing(
                    crate::i18n::tr("Repository branch priorities").to_uppercase(),
                    |ui| self.branch_priorities_settings(ui),
                );
                ui.collapsing(
                    crate::i18n::tr("Repository author colours").to_uppercase(),
                    |ui| self.author_colors_settings(ui),
                );
                ui.collapsing(crate::i18n::tr("Reset").to_uppercase(), |ui| {
                    if crate::repo::widgets::secondary_button(
                        ui,
                        "Reset repository settings",
                        true,
                        0.0,
                    )
                    .clicked()
                    {
                        self.confirm_repo_settings_reset = true;
                    }
                    if let Some(error) = &self.repo_settings_reset_error {
                        ui.colored_label(Tokens::get(ui.ctx()).danger, error);
                    }
                });
            });
        if self.confirm_repo_settings_reset {
            theme::modal(ui.ctx(), egui::Id::new("confirm-repo-settings-reset")).show(ui.ctx(), |ui| {
                ui.heading(crate::i18n::tr("Reset repository settings?"));
                ui.label(crate::i18n::tr("This removes repository styles, priorities, author colours, task link selection and Git/SSH overrides. Global settings will apply. Restart Ramal to apply Git and SSH changes."));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Cancel")).clicked() { self.confirm_repo_settings_reset = false; }
                    if ui.button(crate::i18n::tr("Confirm")).clicked() {
                        self.confirm_repo_settings_reset = false;
                        self.reset_repository_settings(ui.ctx());
                    }
                });
            });
        }
    }

    fn reset_repository_settings(&mut self, ctx: &egui::Context) {
        let Some(path) = self.branch_style_path.clone() else {
            self.repo_settings_reset_error =
                Some(crate::i18n::tr("Could not find the Git directory").to_owned());
            return;
        };
        let mut errors = Vec::new();
        for name in [
            "branch-styles.json",
            "branch-priorities.json",
            "branch-names.json",
            "author-colors.json",
            "task-link.json",
        ] {
            let result = std::fs::remove_file(path.with_file_name(name));
            if let Err(error) = result
                && error.kind() != std::io::ErrorKind::NotFound
            {
                errors.push(format!("{name}: {error}"));
                continue;
            }
            match name {
                "branch-styles.json" => {
                    self.branch_style_local.clear();
                    self.branch_style_error = None;
                    self.branch_style_dirty = true;
                }
                "branch-priorities.json" => {
                    self.branch_priorities = None;
                    self.branch_priorities_error = None;
                    self.branch_priorities_load_failed = false;
                }
                "branch-names.json" => {
                    self.branch_names = None;
                    self.branch_names_error = None;
                    self.branch_names_load_failed = false;
                }
                "author-colors.json" => {
                    self.author_colors = Default::default();
                    self.author_colors_error = None;
                    self.author_colors_load_failed = false;
                }
                "task-link.json" => {
                    self.task_template = None;
                    self.task_link_error = None;
                    self.task_link_load_failed = false;
                }
                _ => {}
            }
        }
        let mut settings = Settings::get(ctx);
        settings
            .repository_git
            .retain(|entry| !git::same_repo_path(&entry.path, &self.path));
        settings.set(ctx);
        self.repo_git_draft = crate::settings::RepoGitSettings {
            path: self.path.clone(),
            ..Default::default()
        };
        self.repo_git_error = None;
        self.repo_settings_reset_error = (!errors.is_empty()).then(|| errors.join("\n"));
    }

    fn branch_names_settings(&mut self, ui: &mut Ui) {
        if let Some(rules) = crate::enterprise::branch_names(ui.ctx()) {
            ui.label(crate::i18n::tr(
                "Branch names are defined by the enterprise policy.",
            ));
            for rule in rules {
                ui.monospace(rule);
            }
            return;
        }
        let global = Settings::get(ui.ctx()).branch_names;
        let mut enabled = self.branch_names.is_some();
        if ui
            .add_enabled(
                !self.branch_names_load_failed,
                egui::Checkbox::new(&mut enabled, crate::i18n::tr("Use repository branch names")),
            )
            .changed()
        {
            self.branch_names = enabled.then(|| global.clone());
        }
        if let Some(rules) = &mut self.branch_names {
            crate::branch_names::editor(ui, rules);
        } else {
            ui.label(crate::i18n::tr("Using global branch names."));
        }
        if ui
            .add_enabled(
                !self.branch_names_load_failed,
                egui::Button::new(crate::i18n::tr("Save repository branch names")),
            )
            .clicked()
        {
            self.branch_names_error = self
                .branch_style_path
                .as_ref()
                .ok_or_else(|| crate::i18n::tr("Could not find the Git directory").to_owned())
                .and_then(|path| {
                    crate::branch_styles::save_priorities(
                        &path.with_file_name("branch-names.json"),
                        &self.branch_names,
                    )
                })
                .err();
        }
        if let Some(error) = &self.branch_names_error {
            ui.colored_label(Tokens::get(ui.ctx()).danger, error);
        }
    }

    fn branch_priorities_settings(&mut self, ui: &mut Ui) {
        let global = Settings::get(ui.ctx()).branch_priorities;
        let mut override_global = self.branch_priorities.is_some();
        if ui
            .add_enabled(
                !self.branch_priorities_load_failed,
                egui::Checkbox::new(
                    &mut override_global,
                    crate::i18n::tr("Use repository branch priorities"),
                ),
            )
            .changed()
        {
            self.branch_priorities = override_global.then(|| global.clone());
        }
        if let Some(priorities) = &mut self.branch_priorities {
            crate::branch_styles::priorities_editor(ui, priorities);
        } else {
            ui.label(crate::i18n::tr("Using global branch priorities."));
        }
        ui.label(crate::i18n::tr(
            "Changes apply immediately; save them to keep them after closing the repository.",
        ));
        if ui
            .add_enabled(
                !self.branch_priorities_load_failed,
                egui::Button::new(crate::i18n::tr("Save repository priorities")),
            )
            .clicked()
        {
            self.branch_priorities_error = self
                .branch_style_path
                .as_ref()
                .ok_or_else(|| crate::i18n::tr("Could not find the Git directory").to_owned())
                .and_then(|path| {
                    crate::branch_styles::save_priorities(
                        &path.with_file_name("branch-priorities.json"),
                        &self.branch_priorities,
                    )
                })
                .err();
        }
        if let Some(error) = &self.branch_priorities_error {
            ui.colored_label(Tokens::get(ui.ctx()).danger, error);
        }
    }

    fn branch_styles_settings(&mut self, ui: &mut Ui) {
        let t = Tokens::get(ui.ctx());
        ui.label(crate::i18n::tr(
            "Repository rules take priority over global rules.",
        ));
        let before = self.branch_style_local.clone();
        ui.label(crate::i18n::tr(
            "Changes apply immediately; save them to keep them after closing the repository.",
        ));
        crate::branch_styles::editor(ui, &mut self.branch_style_local);
        if before != self.branch_style_local {
            self.branch_style_dirty = true;
        }
        if ui
            .button(crate::i18n::tr("Save repository styles"))
            .clicked()
        {
            self.branch_style_error = match &self.branch_style_path {
                Some(path) => crate::branch_styles::save(path, &self.branch_style_local).err(),
                None => Some(crate::i18n::tr("Could not find the Git directory").to_owned()),
            };
        }
        if let Some(error) = &self.branch_style_error {
            ui.colored_label(t.danger, error);
        }
    }

    fn task_link_settings(&mut self, ui: &mut Ui) {
        let templates = Settings::get(ui.ctx()).task_templates;
        ui.label(crate::i18n::tr(
            "Choose a global task template for this repository. Create templates in Settings.",
        ));
        let default_label = match templates.iter().find(|t| t.is_default) {
            Some(template) => {
                crate::i18n::message("Use default ({name})", &[("name", &template.name)])
            }
            None => crate::i18n::tr("Use default (none configured)").to_owned(),
        };
        let label = match self.task_template.as_deref() {
            None => default_label.as_str(),
            Some(crate::task_links::DISABLED) => crate::i18n::tr("None"),
            Some(id) => templates
                .iter()
                .find(|t| t.id == id)
                .map_or(crate::i18n::tr("Template no longer exists"), |t| {
                    t.name.as_str()
                }),
        };
        ui.add_enabled_ui(!self.task_link_load_failed, |ui| {
            egui::ComboBox::from_id_salt("repo-task-template")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.task_template, None, &default_label);
                    ui.selectable_value(
                        &mut self.task_template,
                        Some(crate::task_links::DISABLED.to_owned()),
                        crate::i18n::tr("None"),
                    );
                    for template in &templates {
                        ui.selectable_value(
                            &mut self.task_template,
                            Some(template.id.clone()),
                            &template.name,
                        );
                    }
                });
            if ui
                .button(crate::i18n::tr("Save repository task template"))
                .clicked()
            {
                self.task_link_error = match &self.branch_style_path {
                    Some(p) => crate::task_links::save(
                        &crate::task_links::repo_path(p),
                        &self.task_template,
                    )
                    .err(),
                    None => Some(crate::i18n::tr("Could not find the Git directory").to_owned()),
                };
            }
        });
        if let Some(error) = &self.task_link_error {
            ui.colored_label(Tokens::get(ui.ctx()).danger, error);
        }
    }

    fn repo_git_settings(&mut self, ui: &mut Ui) {
        use crate::settings::RepoGitMode;
        let tr = crate::i18n::tr;
        let ctx = ui.ctx().clone();
        ui.label(tr(
            "Automatic: WSL folders use their distribution; other folders use local Git.",
        ));
        egui::ComboBox::from_id_salt("repo-git-mode")
            .selected_text(tr(match self.repo_git_draft.mode {
                RepoGitMode::Automatic => "Automatic",
                RepoGitMode::Local => "Local system",
                RepoGitMode::Wsl => "WSL distribution",
            }))
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut self.repo_git_draft.mode,
                    RepoGitMode::Automatic,
                    tr("Automatic"),
                );
                ui.selectable_value(
                    &mut self.repo_git_draft.mode,
                    RepoGitMode::Local,
                    tr("Local system"),
                );
                #[cfg(windows)]
                ui.selectable_value(
                    &mut self.repo_git_draft.mode,
                    RepoGitMode::Wsl,
                    tr("WSL distribution"),
                );
            });
        #[cfg(windows)]
        if self.repo_git_draft.mode == RepoGitMode::Wsl {
            ui.horizontal(|ui| {
                ui.label(tr("WSL distribution"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.repo_git_draft.distribution)
                        .desired_width(200.0)
                        .hint_text("Ubuntu"),
                );
                let distributions = ctx
                    .data(|d| d.get_temp::<Vec<String>>(egui::Id::new("wsl-distributions")))
                    .unwrap_or_default();
                if !distributions.is_empty() {
                    egui::ComboBox::from_id_salt("repo-wsl-choice")
                        .selected_text(tr("Select"))
                        .show_ui(ui, |ui| {
                            for name in distributions {
                                ui.selectable_value(
                                    &mut self.repo_git_draft.distribution,
                                    name.clone(),
                                    name,
                                );
                            }
                        });
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(tr("Git executable"));
            ui.add(
                egui::TextEdit::singleline(&mut self.repo_git_draft.program)
                    .desired_width(310.0)
                    .hint_text(tr("Use environment default")),
            );
        });
        ui.horizontal(|ui| {
            ui.label(tr("SSH config file"));
            ui.add(
                egui::TextEdit::singleline(&mut self.repo_git_draft.ssh_config)
                    .desired_width(310.0)
                    .hint_text(tr("Use SSH default")),
            );
        });
        ui.label(tr("The SSH config path must exist in the chosen environment. Leave it empty to use its normal SSH configuration."));
        ui.label(tr("Restart Ramal to apply repository Git and SSH changes."));
        if ui.button(tr("Save repository Git and SSH")).clicked() {
            let invalid = self.repo_git_draft.mode == RepoGitMode::Wsl
                && self.repo_git_draft.distribution.trim().is_empty();
            if invalid {
                self.repo_git_error = Some(tr("Enter a WSL distribution name.").to_owned());
            } else if self.repo_git_draft.ssh_config.contains(['\n', '\r', '\0'])
                || self.repo_git_draft.program.contains(['\n', '\r', '\0'])
            {
                self.repo_git_error = Some(tr("Paths cannot contain line breaks.").to_owned());
            } else {
                let mut settings = Settings::get(&ctx);
                settings
                    .repository_git
                    .retain(|entry| !git::same_repo_path(&entry.path, &self.path));
                settings.repository_git.push(self.repo_git_draft.clone());
                settings.set(&ctx);
                self.repo_git_error = None;
            }
        }
        if let Some(error) = &self.repo_git_error {
            ui.colored_label(Tokens::get(&ctx).danger, error);
        }
    }

    pub(super) fn graph_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        let settings = Settings::get(ui.ctx());
        if settings.show_branch_timeline {
            let previous_view = self.branch_history_view;
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                for (view, icon, label) in [
                    (false, "history-graph", "Graph"),
                    (true, "branch-timeline", "Branches"),
                ] {
                    let button = icons::small_button(ui, icon, label);
                    if self.branch_history_view == view {
                        widgets::active_underline(ui, button.rect, t.accent);
                    }
                    if button.clicked() {
                        self.branch_history_view = view;
                    }
                }
            });
            if previous_view != self.branch_history_view && !self.history_view_load_failed {
                let view = if self.branch_history_view {
                    super::history_view::HistoryView::Branches
                } else {
                    super::history_view::HistoryView::Graph
                };
                self.history_view_error = self
                    .branch_style_path
                    .as_ref()
                    .ok_or_else(|| crate::i18n::tr("Could not find the Git directory").to_owned())
                    .and_then(|path| {
                        super::history_view::save(&path.with_file_name("history-view.json"), view)
                    })
                    .err();
            }
        }
        if let Some(error) = &self.history_view_error {
            ui.colored_label(
                t.danger,
                format!(
                    "{}: {error}",
                    crate::i18n::tr("Could not save or load history view")
                ),
            );
        }
        if settings.show_branch_timeline && self.branch_history_view {
            self.branch_history_view(ui, acts);
            return;
        }
        let global_rules = settings.branch_styles;
        let rules: Vec<_> = self
            .branch_style_local
            .iter()
            .chain(&global_rules)
            .cloned()
            .collect();
        if self.branch_style_dirty || rules != self.branch_style_rules {
            self.branch_style_assignments =
                crate::branch_styles::assignments(&self.commits, &self.refs, &rules);
            self.branch_style_rules = rules;
            self.branch_style_dirty = false;
        }
        if self.search.open {
            self.search_bar(ui, acts);
        }
        if let Some(err) = &self.load_error {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.colored_label(t.danger, err);
            });
            return;
        }
        if self.commits.is_empty() {
            ui.centered_and_justified(|ui| {
                if self.loading {
                    ui.spinner();
                } else {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr("This repository has no commits yet."))
                            .color(t.text_dim),
                    );
                }
            });
            return;
        }

        // Keyboard navigation (only when no text field has focus).
        if !(crate::terminal::keyboard_input_active(ui.ctx())
            || self.dialog.is_some()
            || self.keys_blocked
            || self.work_keys && self.has_file_navigation())
        {
            let (up, down) =
                ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
            let current = self.selected.unwrap_or(0);
            let next = if up {
                Some(current.saturating_sub(1))
            } else if down {
                Some((current + 1).min(self.commits.len().saturating_sub(1)))
            } else {
                None
            };
            if let Some(next) = next {
                acts.push(Action::Select(next));
                self.scroll_to = Some(next);
            }
        }

        let settings = Settings::get(ui.ctx());
        let lanes = self.graph.width.clamp(1, MAX_LANES_SHOWN);
        let shown_if = |shown: bool, width: f32| if shown { width.max(MIN_COL_W) } else { 0.0 };
        let prefs = Cols {
            refs: settings.refs_width.max(MIN_REFS_W),
            graph: if settings.graph_width > 0.0 {
                settings.graph_width.max(MIN_GRAPH_W)
            } else {
                (lanes as f32 * LANE_W + 12.0).max(MIN_GRAPH_W)
            },
            hash: shown_if(settings.show_hash, settings.hash_width),
            author: shown_if(settings.show_author, settings.author_width),
            date: shown_if(settings.show_date, settings.date_width),
            push: settings.column_push,
        };
        let cols = prefs.squeezed(ui.available_width(), settings.last_resized);

        // Column headers.
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        {
            let p = ui.painter();
            p.rect_filled(header, 0.0, t.chrome);
            p.line_segment(
                [header.left_bottom(), header.right_bottom()],
                Stroke::new(1.0, t.separator),
            );
            let y = header.center().y;
            let font = theme::semibold(10.5);
            let right = header.right();
            let mut labels = vec![
                (header.left() + 10.0, "BRANCH / TAG"),
                (header.left() + cols.refs + 10.0, "GRAPH"),
                (header.left() + cols.refs + cols.graph + 6.0, "DESCRIPTION"),
            ];
            if cols.hash > 0.0 {
                labels.push((right - cols.trailing(), "COMMIT"));
            }
            if cols.author > 0.0 {
                labels.push((right - cols.author - cols.date, "AUTHOR"));
            }
            if cols.date > 0.0 {
                labels.push((right - cols.date, "DATE"));
            }
            // Each label is clipped where the next column starts, so a narrow window
            // cuts DESCRIPTION short instead of running into AUTHOR.
            for (i, (x, label)) in labels.iter().enumerate() {
                let limit = labels
                    .get(i + 1)
                    .map_or(header.right(), |(next, _)| next - 8.0);
                let clip = Rect::from_min_max(
                    pos2(*x, header.top()),
                    pos2(limit.max(*x), header.bottom()),
                );
                p.with_clip_rect(clip).text(
                    pos2(*x, y),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr(label),
                    font.clone(),
                    t.text_faint,
                );
            }
        }
        self.column_handles(ui, header, &prefs, &cols, &settings);

        let head_row = self
            .commits
            .iter()
            .position(|c| !self.refs.head.is_empty() && c.hash == self.refs.head);
        if head_button(ui, head_row.is_some(), "graph-head-button") {
            if let Some(row) = head_row {
                self.scroll_to = Some(row);
                acts.push(Action::Select(row));
            }
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("graph_scroll")
            .auto_shrink(false);
        let offset_id = ui.id().with("graph_offset");
        if let Some(row) = self.scroll_to.take() {
            let view_h = ui.available_height();
            let top = row as f32 * ROW_PITCH;
            // Only scroll if the row is outside the visible part.
            let offset = ui.data(|d| d.get_temp::<f32>(offset_id)).unwrap_or(0.0);
            if top < offset || top + ROW_PITCH > offset + view_h {
                scroll = scroll.vertical_scroll_offset((top - view_h / 2.0).max(0.0));
            }
        }

        // `show_rows` sizes rows as ROW_PITCH + item spacing, so the spacing must be zero here.
        ui.spacing_mut().item_spacing.y = 0.0;
        let idle = self.busy_op.is_none();
        let now = git::now();
        let total = self.commits.len() + usize::from(self.has_more);
        let out = scroll.show_rows(ui, ROW_PITCH, total, |ui, range| {
            // Near the end: fetch the next page of history.
            if range.end + 40 >= self.commits.len() && self.has_more && !self.loading_more {
                acts.push(Action::LoadMore);
            }
            for i in range {
                if i >= self.commits.len() {
                    let (rect, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), ROW_PITCH), Sense::hover());
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "Loading older commits…",
                        FontId::proportional(12.0),
                        t.text_faint,
                    );
                    continue;
                }
                let layout = RowLayout {
                    cols,
                    lanes,
                    now,
                    color_rows: settings.color_commit_rows,
                };
                let resp = self.commit_row(ui, i, layout, acts);
                if resp.clicked() {
                    // Ctrl+click: compare the selected commit with this one.
                    let compare = ui
                        .input(|inp| inp.modifiers.command)
                        .then(|| self.compare_rows(self.selected?, i))
                        .flatten();
                    acts.push(compare.unwrap_or(Action::Select(i)));
                }
                let Some(commit) = self.commits.get(i) else {
                    continue;
                };
                if commit.hash == WIP_HASH {
                    egui::Popup::context_menu(&resp)
                        .style(crate::theme::menu_style)
                        .show(|ui| {
                            if ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::i18n::tr("Stage all changes")),
                                )
                                .clicked()
                            {
                                acts.push(Action::Ops {
                                    label: "Stage all".into(),
                                    ops: ops(&[&["add", "-A"]]),
                                    refresh: Refresh::Status,
                                });
                            }
                            if ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::i18n::tr("Stash changes…")),
                                )
                                .clicked()
                            {
                                acts.push(Action::Dialog(Dialog::stash(&self.work)));
                            }
                        });
                    continue;
                }
                if let Some(stash) = self.stash_at(i).and_then(|s| self.stashes.get(s)) {
                    egui::Popup::context_menu(&resp)
                        .style(crate::theme::menu_style)
                        .show(|ui| super::sidebar::stash_menu_items(ui, acts, &stash.name, idle));
                    continue;
                }
                self.commit_menu(&resp, i, idle, acts);
            }
        });
        let drag_id = egui::Id::new(("graph-dragged-commit", &self.path));
        if let Some(source) = ui.ctx().data(|d| d.get_temp::<String>(drag_id)) {
            if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
                let painter = ui
                    .ctx()
                    .layer_painter(egui::LayerId::new(egui::Order::Tooltip, drag_id));
                painter.circle_filled(pointer, 10.0, t.accent);
                painter.circle_stroke(pointer, 10.0, Stroke::new(2.0, t.accent_text));
                painter.text(
                    pointer + vec2(15.0, -8.0),
                    Align2::LEFT_CENTER,
                    super::short(&source),
                    theme::mono(12.0),
                    t.text,
                );
            }
            if ui.input(|input| input.pointer.any_released() || input.key_pressed(Key::Escape)) {
                ui.ctx().data_mut(|d| {
                    d.remove_temp::<String>(drag_id);
                });
            }
        }
        ui.data_mut(|d| d.insert_temp(offset_id, out.state.offset.y));
    }

    fn save_author_colors(&mut self) {
        if self.author_colors_load_failed {
            return;
        }
        self.author_colors_error = self
            .branch_style_path
            .as_ref()
            .ok_or_else(|| crate::i18n::tr("Could not find the Git directory").to_owned())
            .and_then(|path| {
                crate::author_colors::save(
                    &path.with_file_name("author-colors.json"),
                    &self.author_colors,
                )
            })
            .err();
    }

    fn author_colors_settings(&mut self, ui: &mut Ui) {
        let mut authors = std::collections::BTreeMap::new();
        for c in &self.history {
            if !c.email.trim().is_empty() || !c.author.trim().is_empty() {
                authors
                    .entry(crate::author_colors::key(&c.email, &c.author))
                    .or_insert_with(|| format!("{} <{}>", c.author, c.email));
            }
        }
        for key in self.author_colors.colors.keys() {
            authors.entry(key.clone()).or_insert_with(|| key.clone());
        }
        let t = Tokens::get(ui.ctx());
        let mut changed = false;
        ui.add_enabled_ui(!self.author_colors_load_failed, |ui| {
            changed |= ui.checkbox(
                &mut self.author_colors.enabled,
                crate::i18n::tr("Colour commits by author"),
            ).changed();
            ui.label(crate::i18n::tr("Choose colours for authors in the loaded history. Unconfigured authors use the graph colour."));
            if authors.is_empty() {
                ui.label(crate::i18n::tr("No commits yet"));
            }
            egui::ScrollArea::vertical().id_salt("author-colors-list").max_height(400.0).show(ui, |ui| {
                for (key, label) in &authors {
                    ui.push_id(key, |ui| ui.horizontal(|ui| {
                        let mut active = self.author_colors.colors.contains_key(key);
                        if ui.checkbox(&mut active, label).changed() {
                            if active {
                                let [r, g, b, _] = TabColor::Orange.color(&t).to_array();
                                self.author_colors.colors.insert(key.clone(), [r, g, b]);
                            } else {
                                self.author_colors.colors.remove(key);
                            }
                            changed = true;
                        }
                        if let Some(rgb) = self.author_colors.colors.get_mut(key) {
                            changed |= author_colour_picker(ui, rgb, &t);
                        }
                    }));
                }
            });
        });
        if changed {
            self.save_author_colors();
        }
        if let Some(error) = &self.author_colors_error {
            ui.colored_label(Tokens::get(ui.ctx()).danger, error);
        }
    }

    /// Plastic-inspired timeline: branches are horizontal lanes and commits are placed by date.
    /// Badges for the worktrees checked out at `hash`: a click opens another worktree in its tab.
    fn paint_worktree_marks(
        &self,
        ui: &mut Ui,
        p: &egui::Painter,
        acts: &mut Vec<Action>,
        point: Pos2,
        hash: &str,
        t: Tokens,
    ) {
        let labelled = self.worktrees.len() <= WORKTREE_LABEL_LIMIT;
        for wt in self
            .worktrees
            .iter()
            .filter(|wt| wt.prunable.is_none() && wt.head == hash)
        {
            let center = worktree_badge_center(point);
            paint_worktree_badge(p, center, t, wt.current);
            let color = if wt.current { t.accent } else { t.text_dim };
            if labelled {
                p.text(
                    center + egui::vec2(WORKTREE_BADGE_R + 4.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    wt.name(),
                    egui::FontId::proportional(10.5),
                    color,
                );
            }
            let hit = egui::Rect::from_center_size(center, egui::vec2(18.0, 18.0));
            let hint = if wt.current {
                crate::i18n::tr("Current worktree")
            } else {
                crate::i18n::tr("Click to open this worktree in a tab")
            };
            let response = ui
                .interact(
                    hit,
                    ui.id().with(("worktree-badge", &wt.path)),
                    egui::Sense::click(),
                )
                .on_hover_text(format!("{}\n{}\n{hint}", wt.name(), wt.path.display()));
            if response.clicked() && !wt.current {
                acts.push(Action::OpenTab(wt.path.clone()));
            }
        }
    }

    fn branch_history_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        let index: std::collections::HashMap<_, _> = self
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| (c.hash.as_str(), i))
            .collect();
        let head_available =
            !self.refs.head.is_empty() && index.contains_key(self.refs.head.as_str());
        let (zoom, hand, go_home) = timeline_controls(ui, head_available);
        let visible_refs = timeline_visible_refs(&self.refs, &self.graph_filter);
        let remote_rows = timeline_remote_rows(&self.commits, &index, &self.refs);
        let visual_remotes: Vec<_> = visible_refs
            .local
            .iter()
            .map(|local| timeline_remote(local, &visible_refs, &self.commits, &index))
            .collect();
        // A tracking ref belongs to its local branch; unrelated remote refs remain separate.
        let mut branches: Vec<(String, String, Vec<String>)> = visible_refs
            .local
            .iter()
            .map(|b| (b.name.clone(), b.target.clone(), Vec::new()))
            .collect();
        for (_, remote_refs) in &visible_refs.remotes {
            for remote in remote_refs {
                let local = timeline_remote_lane(remote, &visible_refs.local, &visual_remotes);
                if let Some(i) = local {
                    if !branches[i].2.contains(&remote.target) {
                        branches[i].2.push(remote.target.clone());
                    }
                } else {
                    branches.push((remote.name.clone(), remote.target.clone(), Vec::new()));
                }
            }
        }
        // Detached HEAD and unborn repositories can still have uncommitted changes.
        if self.index.contains_key(WIP_HASH) && self.refs.current.is_none() {
            let label = if self.refs.head.is_empty() {
                crate::i18n::tr("Uncommitted changes").to_owned()
            } else {
                "HEAD".to_owned()
            };
            branches.push((label, self.refs.head.clone(), Vec::new()));
        }
        branches.sort_by(|a, b| {
            let rank = |name: &str| {
                if name == "main" || name == "master" {
                    0
                } else {
                    1
                }
            };
            rank(&a.0).cmp(&rank(&b.0)).then_with(|| a.0.cmp(&b.0))
        });
        branches.dedup_by(|a, b| a.0 == b.0);
        if branches.is_empty() {
            ui.label(crate::i18n::tr("No branches"));
            return;
        }

        // Give the conventional mainline first choice of shared first-parent history;
        // for other branches, newer tips win, with names breaking ties.
        let global_priorities = Settings::get(ui.ctx()).branch_priorities;
        let priorities = self
            .branch_priorities
            .as_deref()
            .unwrap_or(&global_priorities);
        let priority = |name: &str| {
            let short = if visible_refs.local.iter().any(|branch| branch.name == name) {
                name
            } else {
                visible_refs
                    .remotes
                    .iter()
                    .find_map(|(remote, refs)| {
                        refs.iter()
                            .any(|branch| branch.name == name)
                            .then(|| {
                                name.strip_prefix(remote.as_str())
                                    .and_then(|s| s.strip_prefix('/'))
                            })
                            .flatten()
                    })
                    .unwrap_or(name)
            };
            crate::branch_styles::priority(priorities, short)
        };
        branches.sort_by(|a, b| {
            priority(&a.0)
                .cmp(&priority(&b.0))
                .then_with(|| {
                    index
                        .get(a.1.as_str())
                        .copied()
                        .unwrap_or(usize::MAX)
                        .cmp(&index.get(b.1.as_str()).copied().unwrap_or(usize::MAX))
                })
                .then_with(|| a.0.cmp(&b.0))
        });
        // Stashes are not branch refs. Give each loaded stash its own lane, after real refs,
        // so its first parent remains owned by the branch that already contains it.
        for stash in &self.stashes {
            if index.contains_key(stash.hash.as_str())
                && !branches.iter().any(|branch| branch.1 == stash.hash)
            {
                branches.push((stash.name.clone(), stash.hash.clone(), Vec::new()));
            }
        }
        // A commit has one visual owner, chosen deterministically. Each branch tip keeps
        // its own marker, even when another ref points to the same commit.
        let mut membership = vec![vec![false; self.commits.len()]; branches.len()];
        let mut owner = vec![None; self.commits.len()];
        for (lane, (_, tip, remote_tips)) in branches.iter().enumerate() {
            for tip in std::iter::once(tip).chain(remote_tips.iter()) {
                let mut cursor = index.get(tip.as_str()).copied();
                while let Some(row) = cursor {
                    if owner[row].is_some() {
                        break;
                    }
                    owner[row] = Some(lane);
                    membership[lane][row] = true;
                    cursor = self.commits[row]
                        .parents
                        .first()
                        .and_then(|p| index.get(p.as_str()).copied());
                }
            }
        }
        if let Some(&row) = index.get(WIP_HASH) {
            let lane = self
                .refs
                .current
                .as_ref()
                .and_then(|current| branches.iter().position(|b| &b.0 == current))
                .or_else(|| {
                    if self.refs.current.is_none() {
                        branches.iter().position(|b| {
                            b.0 == "HEAD" || b.0 == crate::i18n::tr("Uncommitted changes")
                        })
                    } else {
                        None
                    }
                });
            if let Some(lane) = lane {
                membership[lane][row] = true;
                owner[row] = Some(lane);
            }
        }
        let (positions, day_starts, timeline_w) = timeline_day_positions(&self.commits, zoom);
        let left = 96.0_f32;
        let canvas_w = (left + timeline_w + 160.0).max(ui.available_width());
        // Pack non-overlapping visual bounds (including labels) into the same row.
        let bounds: Vec<(f32, f32)> = branches
            .iter()
            .enumerate()
            .map(|(lane, (_, tip, remote_tips))| {
                let rows = membership[lane]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, present)| present.then_some(i))
                    .chain(
                        std::iter::once(tip)
                            .chain(remote_tips.iter())
                            .filter_map(|h| index.get(h.as_str()).copied()),
                    );
                let mut lo = f32::INFINITY;
                let mut hi = f32::NEG_INFINITY;
                for row in rows {
                    let x = positions[row];
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
                if !lo.is_finite() {
                    lo = 0.0;
                    hi = 0.0;
                }
                (lo - 20.0, hi + 20.0)
            })
            .collect();
        let mut connected = vec![vec![false; branches.len()]; branches.len()];
        let mut connect = |a: usize, b: usize| {
            if a != b {
                connected[a][b] = true;
                connected[b][a] = true;
            }
        };
        for (row, commit) in self.commits.iter().enumerate() {
            if let Some(lane) = owner[row] {
                for hash in commit
                    .parents
                    .iter()
                    .chain(commit.references.iter().map(|reference| match reference {
                        git::CommitReference::CherryPick(hash)
                        | git::CommitReference::Revert(hash) => hash,
                    }))
                {
                    if let Some(other) = index.get(hash.as_str()).and_then(|&r| owner[r]) {
                        connect(lane, other);
                    }
                }
            }
        }
        for (lane, (_, tip, remote_tips)) in branches.iter().enumerate() {
            for hash in std::iter::once(tip).chain(remote_tips.iter()) {
                if let Some(other) = index.get(hash.as_str()).and_then(|&r| owner[r]) {
                    connect(lane, other);
                }
            }
        }
        let packing_bounds: Vec<_> = bounds
            .iter()
            .enumerate()
            .map(|(lane, &(lo, end))| {
                (
                    lo,
                    end.max(lo + branches[lane].0.chars().count() as f32 * 8.0 + 16.0),
                )
            })
            .collect();
        let (visual_lane, lane_count) = pack_timeline_lanes(&packing_bounds, &connected);
        let local_ahead: Vec<Vec<usize>> = branches
            .iter()
            .map(|(name, tip, _)| {
                let Some(local) = visible_refs
                    .local
                    .iter()
                    .position(|branch| &branch.name == name)
                else {
                    return Vec::new();
                };
                let Some(remote) = visual_remotes[local] else {
                    return Vec::new();
                };
                timeline_ahead_rows(&self.commits, &index, tip, &remote.target)
            })
            .collect();
        let lane_h = 78.0_f32 * zoom;
        let lane_id = ui.id().with("timeline-selected-lane");
        let link_navigation_id = ui.id().with("timeline-link-navigation");
        let mut selected_lane = ui.data(|d| d.get_temp::<String>(lane_id));
        let mut navigation_target: Option<(usize, usize)> = ui
            .data_mut(|d| d.remove_temp::<String>(link_navigation_id))
            .and_then(|hash| index.get(hash.as_str()).copied())
            .and_then(|row| owner[row].map(|lane| (row, lane)))
            .or_else(|| {
                self.timeline_branch_target.take().and_then(|(name, hash)| {
                    let row = index.get(hash.as_str()).copied()?;
                    let lane = branches.iter().position(|b| b.0 == name).or_else(|| {
                        visible_refs
                            .remotes
                            .iter()
                            .flat_map(|(_, refs)| refs)
                            .find(|b| b.name == name)
                            .and_then(|remote| {
                                timeline_remote_lane(remote, &visible_refs.local, &visual_remotes)
                            })
                            .and_then(|local| {
                                branches
                                    .iter()
                                    .position(|b| b.0 == visible_refs.local[local].name)
                            })
                    })?;
                    Some((row, lane))
                })
            });
        if !crate::terminal::keyboard_input_active(ui.ctx())
            && self.dialog.is_none()
            && !self.keys_blocked
        {
            if let Some(row) = self.selected.filter(|&row| row < self.commits.len()) {
                let lane = selected_lane
                    .as_ref()
                    .and_then(|name| branches.iter().position(|b| &b.0 == name))
                    .filter(|&lane| {
                        membership[lane][row] || branches[lane].1 == self.commits[row].hash
                    })
                    .or(owner[row]);
                if let Some(lane) = lane {
                    let (left_key, right_key, up_key, down_key) = ui.input(|i| {
                        (
                            i.key_pressed(Key::ArrowLeft),
                            i.key_pressed(Key::ArrowRight),
                            i.key_pressed(Key::ArrowUp),
                            i.key_pressed(Key::ArrowDown),
                        )
                    });
                    if left_key || right_key {
                        navigation_target = membership[lane]
                            .iter()
                            .enumerate()
                            .filter(|(r, present)| {
                                **present
                                    && if left_key {
                                        positions[*r] < positions[row]
                                    } else {
                                        positions[*r] > positions[row]
                                    }
                            })
                            .min_by(|(a, _), (b, _)| {
                                (positions[*a] - positions[row])
                                    .abs()
                                    .total_cmp(&(positions[*b] - positions[row]).abs())
                            })
                            .map(|(r, _)| (r, lane));
                        if navigation_target.is_none() {
                            if left_key {
                                navigation_target = self.commits[row]
                                    .parents
                                    .first()
                                    .and_then(|p| index.get(p.as_str()).copied())
                                    .and_then(|r| owner[r].map(|other| (r, other)))
                                    .filter(|&(_, other)| other != lane);
                            } else {
                                navigation_target = self
                                    .commits
                                    .iter()
                                    .enumerate()
                                    .filter(|(child, c)| {
                                        c.parents.first() == Some(&self.commits[row].hash)
                                            && owner[*child].is_some_and(|other| other != lane)
                                    })
                                    .min_by_key(|(child, _)| child.abs_diff(row))
                                    .and_then(|(child, _)| {
                                        owner[child].map(|other| (child, other))
                                    });
                            }
                        }
                    } else if up_key || down_key {
                        let mut links = Vec::new();
                        for parent in &self.commits[row].parents {
                            if let Some(&to) = index.get(parent.as_str())
                                && let Some(other) = owner[to]
                            {
                                if other != lane {
                                    links.push((to, other));
                                }
                            }
                        }
                        for (child, c) in self.commits.iter().enumerate() {
                            if c.parents.iter().any(|p| p == &self.commits[row].hash)
                                && let Some(other) = owner[child]
                            {
                                if other != lane {
                                    links.push((child, other));
                                }
                            }
                        }
                        navigation_target = links
                            .into_iter()
                            .filter(|&(_, other)| {
                                if up_key {
                                    visual_lane[other] < visual_lane[lane]
                                } else {
                                    visual_lane[other] > visual_lane[lane]
                                }
                            })
                            .min_by_key(|&(r, other)| {
                                (
                                    visual_lane[other].abs_diff(visual_lane[lane]),
                                    r.abs_diff(row),
                                )
                            });
                    }
                }
            }
        }
        let head_target = index.get(self.refs.head.as_str()).copied().and_then(|row| {
            let lane = self
                .refs
                .current
                .as_ref()
                .and_then(|name| {
                    branches.iter().enumerate().find_map(|(lane, b)| {
                        (&b.0 == name && membership[lane][row]).then_some(lane)
                    })
                })
                .or(owner[row])?;
            Some((row, lane))
        });
        if go_home {
            navigation_target = head_target;
        }
        if let Some((row, lane)) = navigation_target {
            selected_lane = Some(branches[lane].0.clone());
            acts.push(Action::Select(row));
        }
        ui.data_mut(|d| d.insert_temp(lane_id, selected_lane.clone()));
        let canvas_h = 46.0 + lane_count as f32 * lane_h;
        let origins = crate::branch_history::load(&self.path);
        let scroll_id = ui.id().with("branch-timeline-initialized-v2");
        let initialized = ui.data(|data| data.get_temp::<bool>(scroll_id).unwrap_or(false));
        ui.data_mut(|data| data.insert_temp(scroll_id, true));
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
        let available_width = ui.available_width();
        let available_height =
            (ui.available_height() - if self.has_more { 34.0 } else { 0.0 }).max(32.0);
        let mut scroll = egui::ScrollArea::both()
            .id_salt("branch-timeline-v2")
            .scroll_source(if hand {
                egui::scroll_area::ScrollSource::ALL
            } else {
                egui::scroll_area::ScrollSource::default()
            })
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .max_width(available_width)
            .max_height(available_height)
            .stick_to_right(true)
            .auto_shrink([false, false]);
        if !initialized {
            scroll = scroll.horizontal_scroll_offset((canvas_w - available_width + 32.0).max(0.0));
        }
        // A wheel over the graph follows the timeline; the vertical bar remains available.
        let viewport = ui.available_rect_before_wrap();
        if ui.input(|i| i.pointer.hover_pos().is_some_and(|p| viewport.contains(p))) {
            if hand {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            ui.input_mut(|i| {
                i.smooth_scroll_delta.x += i.smooth_scroll_delta.y;
                i.smooth_scroll_delta.y = 0.0;
            });
        }
        scroll.show(ui, |ui| {
            let graph_accent = timeline_accent(t);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(canvas_w, canvas_h), egui::Sense::hover());
            let p = ui.painter_at(rect);
            let drag_id = ui.id().with("timeline-dragged-commit");
            let mut links = Vec::<TimelineLink>::new();
            let x_of = |row: usize| rect.left() + left + positions[row];
            let day_end = index
                .get(WIP_HASH)
                .map_or(timeline_w, |row| positions[*row] - 18.0 * zoom);
            let tint = if dark_graph(t) {
                Color32::from_rgba_unmultiplied(255, 255, 255, 9)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 8)
            };
            for (i, (start, day)) in day_starts.iter().enumerate() {
                let end = day_starts.get(i + 1).map_or(day_end, |(x, _)| *x);
                let x = rect.left() + left + start;
                let right = rect.left() + left + end;
                if right < ui.clip_rect().left() || x > ui.clip_rect().right() {
                    continue;
                }
                if i % 2 == 1 {
                    p.rect_filled(
                        Rect::from_min_max(pos2(x, rect.top()), pos2(right, rect.bottom())),
                        0.0,
                        tint,
                    );
                }
                if !day.is_empty() {
                    p.text(
                        pos2(x + 4.0, rect.top() + 12.0),
                        Align2::LEFT_CENTER,
                        day,
                        FontId::proportional(11.0),
                        t.text_dim,
                    );
                }
                p.line_segment(
                    [pos2(x, rect.top() + 24.0), pos2(x, rect.bottom())],
                    Stroke::new(1.0, t.separator),
                );
            }
            if let Some((row, lane)) = navigation_target {
                let point = egui::pos2(
                    x_of(row),
                    rect.top() + 46.0 + visual_lane[lane] as f32 * lane_h + lane_h * 0.5,
                );
                ui.scroll_to_rect(
                    egui::Rect::from_center_size(point, egui::vec2(24.0, 24.0)),
                    Some(egui::Align::Center),
                );
            }
            for (lane, (name, _, _)) in branches.iter().enumerate() {
                let y = rect.top() + 46.0 + visual_lane[lane] as f32 * lane_h + lane_h * 0.5;
                let left_x = rect.left() + left + bounds[lane].0;
                let right_x = rect.left() + left + bounds[lane].1;
                p.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(left_x, y - 16.0),
                        egui::pos2(right_x, y + 16.0),
                    ),
                    12.0,
                    t.warning.gamma_multiply(0.20),
                );
                // Fill adjacent intervals continuously, including gaps between commits.
                let mut lane_rows: Vec<_> = membership[lane]
                    .iter()
                    .enumerate()
                    .filter_map(|(row, present)| present.then_some(row))
                    .collect();
                lane_rows.sort_by(|&a, &b| positions[a].total_cmp(&positions[b]));
                for (i, &row) in lane_rows.iter().enumerate() {
                    if remote_rows[row] {
                        let start = if i == 0 {
                            left_x
                        } else {
                            (x_of(lane_rows[i - 1]) + x_of(row)) * 0.5
                        };
                        let end = if i + 1 == lane_rows.len() {
                            right_x
                        } else {
                            (x_of(row) + x_of(lane_rows[i + 1])) * 0.5
                        };
                        p.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(start, y - 16.0),
                                egui::pos2(end, y + 16.0),
                            ),
                            CornerRadius {
                                nw: if i == 0 { 8 } else { 0 },
                                sw: if i == 0 { 8 } else { 0 },
                                ne: if i + 1 == lane_rows.len() { 8 } else { 0 },
                                se: if i + 1 == lane_rows.len() { 8 } else { 0 },
                            },
                            graph_accent.gamma_multiply(0.20),
                        );
                    }
                }
                // Keep the label within its own lane and the visible viewport.
                let visible = ui.clip_rect();
                if right_x >= visible.left() && left_x <= visible.right() {
                    let font = egui::FontId::proportional(13.0);
                    let width = p
                        .layout_no_wrap(name.clone(), font.clone(), t.text)
                        .size()
                        .x;
                    let label_x = left_x.max(visible.left() + 4.0).min(right_x.max(left_x));
                    let clip = egui::Rect::from_min_max(
                        egui::pos2(left_x.max(visible.left()), y - 32.0),
                        egui::pos2((right_x + width).min(visible.right()), y - 14.0),
                    );
                    p.with_clip_rect(clip).text(
                        egui::pos2(label_x, y - 23.0),
                        egui::Align2::LEFT_CENTER,
                        name,
                        font,
                        t.text,
                    );
                }
                if let Some(origin) = origins.get(name)
                    && let Some(&row) = index.get(origin.target.as_str())
                    && membership[lane][row]
                {
                    let point = egui::pos2(x_of(row), y);
                    let col = match &origin.kind {
                        crate::branch_history::OriginKind::Created => t.accent,
                        crate::branch_history::OriginKind::Detected => t.text_dim,
                    };
                    p.circle_stroke(point, 9.0, egui::Stroke::new(1.5, col));
                    let label = match &origin.kind {
                        crate::branch_history::OriginKind::Created => "recorded branch base",
                        crate::branch_history::OriginKind::Detected => {
                            "commit date when branch was first detected"
                        }
                    };
                    ui.interact(
                        egui::Rect::from_center_size(point, egui::vec2(20.0, 20.0)),
                        ui.id().with(("branch-origin", name)),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(format!(
                        "{label}: {} · {}",
                        crate::git::relative_time(origin.observed_at, crate::git::now()),
                        origin.target
                    ));
                }
                for (row, c) in self.commits.iter().enumerate() {
                    if !membership[lane][row] {
                        continue;
                    }
                    let point = egui::pos2(x_of(row), y);
                    for (parent_number, parent) in c.parents.iter().enumerate() {
                        let Some(&to) = index.get(parent.as_str()) else {
                            continue;
                        };
                        let Some(target_lane) = timeline_parent_lane(
                            &c.hash,
                            parent,
                            lane,
                            &branches[lane].1,
                            owner[to],
                        ) else {
                            continue;
                        };
                        let target_y = rect.top()
                            + 46.0
                            + visual_lane[target_lane] as f32 * lane_h
                            + lane_h * 0.5;
                        let end = egui::pos2(x_of(to), target_y);
                        if parent_number == 0 {
                            let color = if remote_rows[row] {
                                graph_accent
                            } else {
                                t.warning
                            };
                            p.line_segment([point, end], egui::Stroke::new(2.0, color));
                            if target_lane != lane {
                                links.push(TimelineLink {
                                    row,
                                    source: to,
                                    kind: TimelineLinkKind::Parent,
                                    points: vec![point, end],
                                });
                            }
                        } else {
                            // Sample the merge curve from the destination to its parent.
                            let control1 = egui::pos2(point.x + (end.x - point.x) * 0.55, point.y);
                            let control2 = egui::pos2(point.x + (end.x - point.x) * 0.45, end.y);
                            let sample = |t: f32| {
                                let u = 1.0 - t;
                                egui::pos2(
                                    u * u * u * point.x
                                        + 3.0 * u * u * t * control1.x
                                        + 3.0 * u * t * t * control2.x
                                        + t * t * t * end.x,
                                    u * u * u * point.y
                                        + 3.0 * u * u * t * control1.y
                                        + 3.0 * u * t * t * control2.y
                                        + t * t * t * end.y,
                                )
                            };
                            let n = ((end - point).length() / 4.0).ceil().max(4.0) as usize;
                            let points: Vec<_> =
                                (0..=n).map(|k| sample(k as f32 / n as f32)).collect();
                            paint_timeline_relation(
                                &p,
                                &points,
                                Stroke::new(1.8, t.success),
                                false,
                            );
                            links.push(TimelineLink {
                                row,
                                source: to,
                                kind: TimelineLinkKind::Merge,
                                points,
                            });
                        }
                    }
                }
                // A shared tip is a visual marker for the same Git commit.
                if let Some(&row) = index.get(branches[lane].1.as_str())
                    && !membership[lane][row]
                {
                    let point = egui::pos2(x_of(row), y);
                    if let Some(other) = owner[row] {
                        let end = egui::pos2(
                            x_of(row),
                            rect.top() + 46.0 + visual_lane[other] as f32 * lane_h + lane_h * 0.5,
                        );
                        // Two parallel lines and a diamond identify one commit shown on two
                        // lanes; unlike a merge, this does not represent a parent relationship.
                        let middle = point.lerp(end, 0.5);
                        let shared_selection_id = ui.id().with("timeline-selected-shared-tip");
                        let selected = ui
                            .data(|data| data.get_temp::<(String, String)>(shared_selection_id))
                            .is_some_and(|(branch, hash)| {
                                branch == *name && hash == self.commits[row].hash
                            });
                        let color = if selected { t.warning } else { t.text_dim };
                        let stroke = Stroke::new(if selected { 2.5 } else { 1.5 }, color);
                        for dx in [-2.5, 2.5] {
                            p.line_segment([point + vec2(dx, 0.0), end + vec2(dx, 0.0)], stroke);
                        }
                        p.add(egui::Shape::convex_polygon(
                            vec![
                                middle + vec2(0.0, -6.0),
                                middle + vec2(6.0, 0.0),
                                middle + vec2(0.0, 6.0),
                                middle + vec2(-6.0, 0.0),
                            ],
                            t.dock,
                            stroke,
                        ));
                        let response = ui
                            .interact(
                                Rect::from_center_size(middle, vec2(18.0, 18.0)),
                                ui.id().with(("shared-tip-link", lane, other)),
                                Sense::click(),
                            )
                            .on_hover_text(format!(
                                "{}: {} ↔ {}",
                                crate::i18n::tr("Same commit on both branches"),
                                name,
                                branches[other].0
                            ));
                        if response.clicked() {
                            ui.data_mut(|data| {
                                data.insert_temp(
                                    shared_selection_id,
                                    (name.clone(), self.commits[row].hash.clone()),
                                )
                            });
                            acts.push(Action::Select(row));
                        }
                    }
                    let c = &self.commits[row];
                    let color = if self.author_colors.enabled {
                        self.author_colors
                            .colors
                            .get(&crate::author_colors::key(&c.email, &c.author))
                            .map(|&[r, g, b]| Color32::from_rgb(r, g, b))
                            .unwrap_or(graph_accent)
                    } else {
                        graph_accent
                    };
                    p.circle_stroke(point, 8.0, egui::Stroke::new(1.5, color));
                    p.circle_stroke(point, 4.5, egui::Stroke::new(1.5, color));
                    if self.commits[row].parents.len() > 1 {
                        p.circle_filled(point, 2.0, color);
                    }
                    let response = ui
                        .interact(
                            egui::Rect::from_center_size(point, egui::vec2(18.0, 18.0)),
                            ui.id().with(("shared-tip", lane)),
                            egui::Sense::click(),
                        )
                        .on_hover_text(&self.commits[row].summary);
                    if response.clicked() || response.secondary_clicked() {
                        ui.data_mut(|d| d.insert_temp(lane_id, Some(name.clone())));
                        acts.push(Action::Select(row));
                    }
                    self.commit_menu(&response, row, !self.is_busy(), acts);
                }
                // Show where the tracking ref points, including when it differs from the local tip.
                for (remote_number, tip) in branches[lane].2.iter().enumerate() {
                    if let Some(&row) = index.get(tip.as_str()) {
                        let point = egui::pos2(x_of(row), y);
                        p.circle_stroke(point, 8.0, egui::Stroke::new(1.5, t.text_dim));
                        // A grouped remote can point to a commit outside this lane. Give
                        // that marker the same commit menu as an ordinary timeline node.
                        if !membership[lane][row]
                            && branches[lane].1 != *tip
                            && branches[lane].2[..remote_number]
                                .iter()
                                .all(|other| other != tip)
                        {
                            let response = ui
                                .interact(
                                    egui::Rect::from_center_size(point, egui::vec2(20.0, 20.0)),
                                    ui.id().with(("remote-tip", lane, remote_number)),
                                    egui::Sense::click(),
                                )
                                .on_hover_text(crate::i18n::message(
                                    "Remote: {hash}",
                                    &[("hash", &tip[..tip.len().min(8)])],
                                ));
                            if response.clicked() || response.secondary_clicked() {
                                ui.data_mut(|d| d.insert_temp(lane_id, Some(name.clone())));
                                acts.push(Action::Select(row));
                            }
                            self.commit_menu(&response, row, !self.is_busy(), acts);
                        }
                    }
                }
                for (row, c) in self.commits.iter().enumerate() {
                    if !membership[lane][row] {
                        continue;
                    }
                    let point = egui::pos2(x_of(row), y);
                    if let Some(stash) = self.stash_at(row).and_then(|i| self.stashes.get(i)) {
                        p.circle_filled(point, 8.0, t.dock);
                        p.add(egui::Shape::dashed_line(
                            &circle_points(point, 8.0, 20),
                            egui::Stroke::new(1.7, t.accent),
                            3.0,
                            2.0,
                        ));
                        if self.selected == Some(row) {
                            p.circle_stroke(point, 11.0, egui::Stroke::new(2.0, t.warning));
                        }
                        let response = ui
                            .interact(
                                egui::Rect::from_center_size(point, egui::vec2(24.0, 24.0)),
                                ui.id().with(("timeline-stash", &stash.name)),
                                egui::Sense::click(),
                            )
                            .on_hover_text(format!(
                                "{} · {} · {}",
                                stash.name, stash.message, stash.date
                            ));
                        if response.clicked() || response.secondary_clicked() {
                            ui.data_mut(|d| d.insert_temp(lane_id, Some(name.clone())));
                            acts.push(Action::Select(row));
                        }
                        egui::Popup::context_menu(&response)
                            .style(crate::theme::menu_style)
                            .show(|ui| {
                                super::sidebar::stash_menu_items(
                                    ui,
                                    acts,
                                    &stash.name,
                                    !self.is_busy(),
                                )
                            });
                        continue;
                    }
                    if c.hash == WIP_HASH {
                        p.circle_filled(point, 8.0, t.dock);
                        p.add(egui::Shape::dashed_line(
                            &circle_points(point, 8.0, 20),
                            egui::Stroke::new(1.7, t.text_dim),
                            3.0,
                            2.0,
                        ));
                        if self.selected == Some(row) {
                            p.circle_stroke(point, 11.0, egui::Stroke::new(2.0, t.warning));
                        }
                        let response = ui
                            .interact(
                                egui::Rect::from_center_size(point, egui::vec2(20.0, 20.0)),
                                ui.id().with("timeline-wip"),
                                egui::Sense::click(),
                            )
                            .on_hover_text(crate::i18n::tr("Uncommitted changes"));
                        if response.clicked() || response.secondary_clicked() {
                            ui.data_mut(|d| d.insert_temp(lane_id, Some(name.clone())));
                            acts.push(Action::Select(row));
                        }
                        egui::Popup::context_menu(&response)
                            .style(crate::theme::menu_style)
                            .show(|ui| {
                                if ui
                                    .add_enabled(
                                        !self.is_busy(),
                                        egui::Button::new(crate::i18n::tr("Stage all changes")),
                                    )
                                    .clicked()
                                {
                                    acts.push(Action::Ops {
                                        label: "Stage all".into(),
                                        ops: ops(&[&["add", "-A"]]),
                                        refresh: Refresh::Status,
                                    });
                                }
                                if ui
                                    .add_enabled(
                                        !self.is_busy(),
                                        egui::Button::new(crate::i18n::tr("Stash changes…")),
                                    )
                                    .clicked()
                                {
                                    acts.push(Action::Dialog(Dialog::stash(&self.work)));
                                }
                            });
                        continue;
                    }
                    let selected = self
                        .selected
                        .and_then(|r| self.commits.get(r))
                        .is_some_and(|s| s.hash == c.hash);
                    let color = if self.author_colors.enabled {
                        self.author_colors
                            .colors
                            .get(&crate::author_colors::key(&c.email, &c.author))
                            .map(|&[r, g, b]| Color32::from_rgb(r, g, b))
                            .unwrap_or(graph_accent)
                    } else {
                        graph_accent
                    };
                    p.circle_filled(point, 8.0, t.dock);
                    if selected {
                        p.circle_stroke(point, 11.0, egui::Stroke::new(2.0, t.warning));
                    }
                    p.circle_stroke(
                        point,
                        8.0,
                        egui::Stroke::new(if selected { 2.5 } else { 1.5 }, color),
                    );
                    p.circle_stroke(point, 4.5, egui::Stroke::new(1.5, color));
                    if c.parents.len() > 1 {
                        p.circle_filled(point, 2.0, color);
                    }
                    if c.hash == self.refs.head && !self.refs.head.is_empty() {
                        paint_head(&p, point, t);
                    }
                    let tags: Vec<&str> = c
                        .refs
                        .iter()
                        .filter_map(|decoration| decoration.strip_prefix("tag: "))
                        .collect();
                    if !tags.is_empty() {
                        p.circle_stroke(point, 13.0, egui::Stroke::new(1.5, t.text_dim));
                    }
                    let hit = egui::Rect::from_center_size(point, egui::vec2(30.0, 30.0));
                    let response = ui.interact(
                        hit,
                        ui.id().with(("timeline-commit", lane, &c.hash)),
                        if hand {
                            egui::Sense::click()
                        } else {
                            egui::Sense::click_and_drag()
                        },
                    );
                    self.paint_worktree_marks(ui, &p, acts, point, &c.hash, t);
                    if response.drag_started() && !self.is_busy() {
                        ui.data_mut(|d| d.insert_temp(drag_id, c.hash.clone()));
                    }
                    let mut tooltip = format!(
                        "{} · {} · {}",
                        &c.hash[..c.hash.len().min(8)],
                        c.summary,
                        c.date
                    );
                    if local_ahead[lane].contains(&row) {
                        tooltip.push_str("\n");
                        tooltip.push_str(crate::i18n::tr("Local commit ahead of remote"));
                    }
                    if !tags.is_empty() {
                        tooltip.push_str("\n");
                        tooltip.push_str(crate::i18n::tr("Tags"));
                        tooltip.push_str(": ");
                        tooltip.push_str(&tags.join(", "));
                    }
                    for reference in &c.references {
                        let (label, hash) = match reference {
                            git::CommitReference::CherryPick(hash) => ("Cherry-pick from", hash),
                            git::CommitReference::Revert(hash) => ("Reverts commit", hash),
                        };
                        tooltip.push_str(&format!("\n{}: {}", crate::i18n::tr(label), hash));
                    }
                    response.clone().on_hover_text(tooltip);
                    if response.clicked() || response.secondary_clicked() {
                        ui.data_mut(|d| d.insert_temp(lane_id, Some(name.clone())));
                        acts.push(Action::Select(row));
                    }
                    self.commit_menu(&response, row, !self.is_busy(), acts);
                }
            }
            if let Some(source) = ui.data(|d| d.get_temp::<String>(drag_id)) {
                let pointer = ui.input(|input| input.pointer.interact_pos());
                let released = ui.input(|input| input.pointer.any_released());
                let cancelled = ui.input(|input| input.key_pressed(Key::Escape));
                let mut target: Option<(String, Vec<String>)> = None;
                if let Some(pointer) = pointer {
                    let mut closest = f32::INFINITY;
                    for (lane, (name, tip, _)) in branches.iter().enumerate() {
                        if source == *tip
                            || !self
                                .refs
                                .local
                                .iter()
                                .any(|b| b.name == *name && b.target == *tip)
                        {
                            continue;
                        }
                        let Some(&row) = index.get(tip.as_str()) else {
                            continue;
                        };
                        let point = egui::pos2(
                            x_of(row),
                            rect.top() + 46.0 + visual_lane[lane] as f32 * lane_h + lane_h * 0.5,
                        );
                        let distance = point.distance(pointer);
                        if distance <= 20.0
                            && distance < closest
                            && ui.clip_rect().contains(pointer)
                        {
                            closest = distance;
                            let choices = self
                                .refs
                                .local
                                .iter()
                                .filter(|b| b.target == *tip)
                                .map(|b| b.name.clone())
                                .collect();
                            target = Some((tip.clone(), choices));
                        }
                    }
                    let painter = ui
                        .ctx()
                        .layer_painter(egui::LayerId::new(egui::Order::Tooltip, drag_id));
                    painter.circle_filled(pointer, 10.0, t.accent);
                    painter.circle_stroke(pointer, 10.0, Stroke::new(2.0, t.accent_text));
                    painter.text(
                        pointer + vec2(15.0, -8.0),
                        Align2::LEFT_CENTER,
                        super::short(&source),
                        theme::mono(12.0),
                        t.text,
                    );
                }
                if released || cancelled {
                    ui.data_mut(|d| {
                        d.remove_temp::<String>(drag_id);
                    });
                    if !cancelled && let Some((tip, branches)) = target {
                        let source_is_merge = index
                            .get(source.as_str())
                            .is_some_and(|&row| self.commits[row].parents.len() > 1);
                        acts.push(Action::Dialog(Dialog::DroppedCommit {
                            source,
                            tip,
                            branches,
                            selected: 0,
                            merge: true,
                            no_commit: false,
                            include_source: true,
                            source_is_merge,
                        }));
                    }
                }
            }
            // These are message references, not Git parent edges. Only draw them when both
            // commits and their visual owners are present in the loaded, visible history.
            for (row, commit) in self.commits.iter().enumerate() {
                let Some(lane) = owner[row] else { continue };
                for reference in &commit.references {
                    let (hash, color, kind) = match reference {
                        git::CommitReference::CherryPick(hash) => {
                            (hash, t.accent, TimelineLinkKind::CherryPick)
                        }
                        git::CommitReference::Revert(hash) => {
                            (hash, t.danger, TimelineLinkKind::Revert)
                        }
                    };
                    let Some(&source) = index.get(hash.as_str()) else {
                        continue;
                    };
                    let Some(source_lane) = owner[source] else {
                        continue;
                    };
                    if source == row {
                        continue;
                    }
                    let y = |lane: usize| {
                        rect.top() + 46.0 + visual_lane[lane] as f32 * lane_h + lane_h * 0.5
                    };
                    let start = egui::pos2(x_of(row), y(lane));
                    let end = egui::pos2(x_of(source), y(source_lane));
                    let arch = if visual_lane[lane] == visual_lane[source_lane] {
                        28.0
                    } else {
                        0.0
                    };
                    let points: Vec<_> = (0..=32)
                        .map(|i| {
                            let t = i as f32 / 32.0;
                            egui::pos2(
                                egui::lerp(start.x..=end.x, t),
                                egui::lerp(start.y..=end.y, t) - arch * 4.0 * t * (1.0 - t),
                            )
                        })
                        .collect();
                    paint_timeline_relation(&p, &points, Stroke::new(1.5, color), true);
                    links.push(TimelineLink {
                        row,
                        source,
                        kind,
                        points,
                    });
                }
            }
            let link_widget_id = ui.id().with("timeline-link-interaction");
            let active_link_id = ui.id().with("timeline-active-link");
            let popup_open = egui::Popup::is_id_open(ui.ctx(), link_widget_id.with("popup"));
            let active =
                ui.data(|data| data.get_temp::<(String, String, TimelineLinkKind)>(active_link_id));
            let pointer = ui.input(|input| input.pointer.hover_pos());
            let hovered = pointer
                .filter(|point| ui.clip_rect().contains(*point))
                .and_then(|point| {
                    links
                        .iter()
                        .filter_map(|link| {
                            timeline_link_distance(&link.points, point)
                                .filter(|distance| *distance <= 6.0)
                                .map(|distance| (link, distance))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(link, _)| link)
                });
            let selected_link_id = ui.id().with("timeline-selected-link");
            let selected_link = ui
                .data(|data| data.get_temp::<(String, String, TimelineLinkKind)>(selected_link_id));
            if let Some((commit, source, kind)) = selected_link.as_ref()
                && let Some(link) = links.iter().find(|link| {
                    self.commits[link.row].hash == *commit
                        && self.commits[link.source].hash == *source
                        && link.kind == *kind
                })
            {
                match link.kind {
                    TimelineLinkKind::Parent => {
                        p.add(egui::Shape::line(
                            link.points.clone(),
                            Stroke::new(3.0, t.warning),
                        ));
                    }
                    TimelineLinkKind::Merge => {
                        paint_timeline_relation(
                            &p,
                            &link.points,
                            Stroke::new(3.0, t.success),
                            false,
                        );
                    }
                    TimelineLinkKind::CherryPick | TimelineLinkKind::Revert => {
                        let color = if link.kind == TimelineLinkKind::CherryPick {
                            t.accent
                        } else {
                            t.danger
                        };
                        paint_timeline_relation(&p, &link.points, Stroke::new(3.0, color), true);
                    }
                }
            }
            let active_link = if popup_open {
                active.as_ref().and_then(|(commit, source, kind)| {
                    links.iter().find(|link| {
                        self.commits[link.row].hash == *commit
                            && self.commits[link.source].hash == *source
                            && link.kind == *kind
                    })
                })
            } else {
                hovered
            };
            if let Some(link) = active_link {
                let commit = &self.commits[link.row];
                let source = &self.commits[link.source];
                if !popup_open {
                    ui.data_mut(|data| {
                        data.insert_temp(
                            active_link_id,
                            (commit.hash.clone(), source.hash.clone(), link.kind),
                        )
                    });
                }
                let anchor = if popup_open {
                    link.points[0]
                } else {
                    pointer.unwrap_or(link.points[0])
                };
                let response = ui.interact(
                    egui::Rect::from_center_size(anchor, egui::vec2(12.0, 12.0)),
                    link_widget_id,
                    egui::Sense::click(),
                );
                if response.clicked() {
                    ui.data_mut(|data| {
                        data.insert_temp(
                            selected_link_id,
                            (commit.hash.clone(), source.hash.clone(), link.kind),
                        )
                    });
                    acts.push(Action::Select(link.row));
                    ui.ctx().request_repaint();
                }
                let label = match link.kind {
                    TimelineLinkKind::Parent => "First parent",
                    TimelineLinkKind::Merge => "Merge",
                    TimelineLinkKind::CherryPick => "Cherry-pick",
                    TimelineLinkKind::Revert => "Revert",
                };
                let describe = |hash: &str| {
                    index
                        .get(hash)
                        .and_then(|&row| self.commits.get(row))
                        .map(|commit| format!("{} · {}", commit.hash, commit.summary))
                        .unwrap_or_else(|| hash.to_owned())
                };
                let mut tooltip = format!(
                    "{}\n{}: {}",
                    crate::i18n::tr(label),
                    crate::i18n::tr("Destination commit"),
                    describe(&commit.hash)
                );
                if matches!(
                    link.kind,
                    TimelineLinkKind::Merge | TimelineLinkKind::Parent
                ) {
                    for (number, parent) in commit.parents.iter().enumerate() {
                        tooltip.push_str(&format!(
                            "\n{} {}: {}",
                            crate::i18n::tr("Parent"),
                            number + 1,
                            describe(parent)
                        ));
                    }
                } else {
                    tooltip.push_str(&format!(
                        "\n{}: {}",
                        crate::i18n::tr("Source commit"),
                        describe(&source.hash)
                    ));
                }
                response.clone().on_hover_text(tooltip);
                egui::Popup::context_menu(&response)
                    .style(crate::theme::menu_style)
                    .show(|ui| {
                        let mut destination = |hash: &str, label: String| {
                            let available =
                                index.get(hash).is_some_and(|&row| owner[row].is_some());
                            if ui
                                .add_enabled(available, egui::Button::new(label))
                                .on_disabled_hover_text(crate::i18n::tr(
                                    "Commit is not loaded or visible",
                                ))
                                .clicked()
                            {
                                ui.data_mut(|data| {
                                    data.insert_temp(link_navigation_id, hash.to_owned())
                                });
                                ui.ctx().request_repaint();
                                ui.close();
                            }
                        };
                        destination(
                            &commit.hash,
                            format!(
                                "{} · {}",
                                crate::i18n::tr("Go to destination commit"),
                                &commit.hash[..commit.hash.len().min(8)]
                            ),
                        );
                        if matches!(
                            link.kind,
                            TimelineLinkKind::Merge | TimelineLinkKind::Parent
                        ) {
                            for (number, parent) in commit.parents.iter().enumerate() {
                                destination(
                                    parent,
                                    format!(
                                        "{} {} · {}",
                                        crate::i18n::tr("Go to parent"),
                                        number + 1,
                                        &parent[..parent.len().min(8)]
                                    ),
                                );
                            }
                        } else {
                            destination(
                                &source.hash,
                                format!(
                                    "{} · {}",
                                    crate::i18n::tr("Go to source commit"),
                                    &source.hash[..source.hash.len().min(8)]
                                ),
                            );
                        }
                    });
            }
        });
        if self.has_more && ui.button(crate::i18n::tr("Load older commits…")).clicked() {
            acts.push(Action::LoadMore);
        }
    }

    /// Compares two rows of the graph, the older one first; the changes row stands for the
    /// working tree. `None` for the same row twice.
    fn compare_rows(&self, a: usize, b: usize) -> Option<Action> {
        if a == b {
            return None;
        }
        // Rows go newest first.
        let (old, new) = (a.max(b), a.min(b));
        let end = |row: usize| {
            let c = self.commits.get(row)?;
            let label = badges(&c.refs, &self.refs)
                .into_iter()
                .find(|b| b.kind != BadgeKind::DetachedHead)
                .map(|b| b.label)
                .unwrap_or_else(|| super::short(&c.hash).to_owned());
            Some((c.hash.clone(), label))
        };
        let (base, base_label) = end(old)?;
        let (target, target_label) = if self.is_wip(new) {
            (None, "working tree".to_owned())
        } else {
            let (hash, label) = end(new)?;
            (Some(hash), label)
        };
        Some(Action::Compare {
            base,
            base_label,
            target,
            target_label,
            since_fork: false,
        })
    }

    /// Right-click menu of a commit row.
    fn commit_menu(&self, resp: &Response, i: usize, idle: bool, acts: &mut Vec<Action>) {
        let Some(commit) = self.commits.get(i) else {
            return;
        };
        // The branch whose pill was right-clicked, if any.
        let pill: Option<String> = resp
            .ctx
            .data(|d| d.get_temp::<Option<String>>(pill_menu_id(&commit.hash)))
            .flatten();
        egui::Popup::context_menu(resp)
            .style(crate::theme::menu_style)
            .show(|ui| self.commit_menu_items(ui, i, pill, idle, acts));
    }

    /// The entries of a commit's menu; `pill` is the branch whose pill was right-clicked, whose
    /// actions go on top.
    fn commit_menu_items(
        &self,
        ui: &mut Ui,
        i: usize,
        pill: Option<String>,
        idle: bool,
        acts: &mut Vec<Action>,
    ) {
        let Some(commit) = self.commits.get(i) else {
            return;
        };
        let hash = commit.hash.clone();
        let tags: Vec<&str> = commit
            .refs
            .iter()
            .filter_map(|decoration| decoration.strip_prefix("tag: "))
            .collect();
        if !tags.is_empty() {
            ui.menu_button(crate::i18n::tr("Tags"), |ui| {
                for tag in tags {
                    if ui.add_enabled(idle, egui::Button::new(tag)).clicked() {
                        acts.push(Action::Checkout(format!("refs/tags/{tag}")));
                        ui.close();
                    }
                }
            });
        }
        let short = hash.get(..8).unwrap_or(&hash).to_owned();
        let summary = commit.summary.clone();
        let is_head = hash == self.refs.head;
        // Local branches pointing here get their own submenu.
        let here: Vec<&git::Branch> = self
            .refs
            .local
            .iter()
            .filter(|b| b.target == hash)
            .collect();
        // The right-clicked branch, else the commit's first branch, for copying.
        let branch_name = pill.clone().or_else(|| {
            badges(&commit.refs, &self.refs)
                .into_iter()
                .find(|b| b.kind == BadgeKind::Branch)
                .map(|b| b.git_ref())
        });
        let target = self
            .refs
            .current
            .clone()
            .unwrap_or_else(|| "HEAD".to_owned());
        if let Some(branch) = &pill {
            self.task_link_menu(ui, acts, branch);
        }
        if let Some(branch) = &pill
            && self.refs.current.as_deref() != Some(branch.as_str())
        {
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Check out {branch}",
                        &[("branch", branch)],
                    )),
                )
                .clicked()
            {
                let local = self.refs.local.iter().any(|b| &b.name == branch);
                acts.push(if local {
                    Action::Checkout(branch.clone())
                } else {
                    Action::CheckoutRemote(branch.clone())
                });
            }
            if let Some(current) = self.refs.current.as_deref() {
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(crate::i18n::message(
                            "Fast-forward {current} to {branch}",
                            &[("current", current), ("branch", branch)],
                        )),
                    )
                    .clicked()
                {
                    acts.push(fast_forward_action(branch, current));
                }
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(crate::i18n::message(
                            "Merge {branch} into {current}",
                            &[("branch", branch), ("current", current)],
                        )),
                    )
                    .clicked()
                {
                    acts.push(merge_action(branch, current));
                }
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(crate::i18n::message(
                            "Merge {branch} into {current} with message…",
                            &[("branch", branch), ("current", current)],
                        )),
                    )
                    .clicked()
                {
                    acts.push(Action::Dialog(Dialog::merge_message(
                        &self.path,
                        branch,
                        current,
                        &self.commit_history,
                    )));
                }
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(crate::i18n::message(
                            "Rebase {current} onto {branch}",
                            &[("current", current), ("branch", branch)],
                        )),
                    )
                    .clicked()
                {
                    acts.push(rebase_action(branch, current));
                }
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(crate::i18n::message(
                            "Interactive rebase {current} onto {branch}…",
                            &[("current", current), ("branch", branch)],
                        )),
                    )
                    .clicked()
                {
                    acts.push(Action::InteractiveRebase {
                        onto: branch.clone(),
                        label: branch.clone(),
                    });
                }
                ui.separator();
                compare_items(ui, acts, branch, current);
            }
            ui.separator();
        }
        for b in &here {
            ui.menu_button(
                crate::i18n::message("Branch {branch}", &[("branch", &b.name)]),
                |ui| {
                    self.branch_menu_items(ui, acts, b, idle);
                },
            );
        }
        // Preserve the full remote name: several remotes can point to the same commit.
        let remotes: Vec<&git::Branch> = self
            .refs
            .remotes
            .iter()
            .flat_map(|(_, branches)| branches)
            .filter(|branch| {
                branch.target == hash && self.graph_filter.shows(&remote_ref(&branch.name))
            })
            .collect();
        if !remotes.is_empty() {
            ui.menu_button(crate::i18n::tr("Remote branches"), |ui| {
                for branch in &remotes {
                    if ui
                        .add_enabled(
                            idle,
                            egui::Button::new(crate::i18n::message(
                                "Check out {branch} as local branch",
                                &[("branch", &branch.name)],
                            )),
                        )
                        .clicked()
                    {
                        acts.push(Action::CheckoutRemote(branch.name.clone()));
                        ui.close();
                    }
                }
            });
        }
        if !here.is_empty() || !remotes.is_empty() {
            ui.separator();
        }
        if widgets::context_menu_item(ui, crate::i18n::tr("Create branch here…"), Key::N, true) {
            acts.push(Action::Dialog(Dialog::create_branch(&hash, &short)));
        }
        if ui.button(crate::i18n::tr("Create tag here…")).clicked() {
            acts.push(Action::Dialog(Dialog::tag(
                &hash,
                &short,
                self.default_remote(),
            )));
        }
        if ui
            .add_enabled(
                idle && !is_head,
                egui::Button::new(crate::i18n::tr("Check out this commit (detached)")),
            )
            .clicked()
        {
            acts.push(Action::Checkout(hash.clone()));
        }
        ui.separator();
        if let Some(compare) = self
            .selected
            .filter(|&s| s != i)
            .and_then(|s| self.compare_rows(s, i))
        {
            let other = self
                .selected
                .and_then(|s| self.commits.get(s))
                .map(|c| {
                    if c.hash == WIP_HASH {
                        crate::i18n::tr("the working tree").to_owned()
                    } else {
                        super::short(&c.hash).to_owned()
                    }
                })
                .unwrap_or_default();
            if ui
                .button(crate::i18n::message(
                    "Compare with {other}",
                    &[("other", &other)],
                ))
                .on_hover_text(crate::i18n::tr("Also Ctrl+click on a commit"))
                .clicked()
            {
                acts.push(compare);
            }
        }
        if ui
            .button(crate::i18n::tr("Compare with the working tree"))
            .clicked()
        {
            acts.push(Action::Compare {
                base: hash.clone(),
                base_label: short.clone(),
                target: None,
                target_label: "working tree".to_owned(),
                since_fork: false,
            });
        }
        ui.separator();
        // Quick edits of a commit of the checked-out branch; the rebase they run says when one
        // can't be done (a commit elsewhere, merges after it).
        let in_branch = self.refs.current.is_some();
        let has_parent = !commit.parents.is_empty();
        if ui
            .add_enabled(
                idle && in_branch,
                egui::Button::new(crate::i18n::tr("Edit message…")),
            )
            .clicked()
        {
            acts.push(Action::EditMessage(hash.clone()));
        }
        if ui
            .add_enabled(
                idle && in_branch && !is_head,
                egui::Button::new(crate::i18n::tr("Move up")),
            )
            .on_hover_text(crate::i18n::tr("Swap it with the commit after it"))
            .clicked()
        {
            acts.push(Action::QuickEdit(hash.clone(), QuickEdit::MoveUp));
        }
        let grandparent = commit
            .parents
            .first()
            .and_then(|p| self.index.get(p))
            .and_then(|&row| self.commits.get(row))
            .is_some_and(|p| !p.parents.is_empty());
        if ui
            .add_enabled(
                idle && in_branch && grandparent,
                egui::Button::new(crate::i18n::tr("Move down")),
            )
            .on_hover_text(crate::i18n::tr("Swap it with the commit before it"))
            .clicked()
        {
            acts.push(Action::QuickEdit(hash.clone(), QuickEdit::MoveDown));
        }
        if ui
            .add_enabled(
                idle && in_branch && has_parent,
                egui::Button::new(crate::i18n::tr("Drop commit")),
            )
            .on_hover_text(crate::i18n::tr(
                "Remove the commit and its changes from the branch (Undo brings it back)",
            ))
            .clicked()
        {
            acts.push(Action::QuickEdit(hash.clone(), QuickEdit::Drop));
        }
        ui.separator();
        if ui
            .add_enabled(
                idle && !is_head,
                egui::Button::new(crate::i18n::message(
                    "Interactive rebase {target} onto this commit…",
                    &[("target", &target)],
                )),
            )
            .on_hover_text(crate::i18n::tr(
                "Reorder, reword, squash or drop the commits after this one",
            ))
            .clicked()
        {
            acts.push(Action::InteractiveRebase {
                onto: hash.clone(),
                label: short.clone(),
            });
        }
        if ui
            .add_enabled(
                idle && !is_head,
                egui::Button::new(crate::i18n::tr("Cherry-pick onto current branch")),
            )
            .clicked()
        {
            acts.push(Action::Dialog(Dialog::cherry_pick(&hash)));
        }
        if ui
            .add_enabled(idle, egui::Button::new(crate::i18n::tr("Revert commit")))
            .clicked()
        {
            acts.push(Action::UndoableOps {
                label: crate::i18n::message("Revert {hash}", &[("hash", &short)]),
                ops: ops(&[&["revert", "--no-edit", &hash]]),
                refresh: Refresh::All,
                undo: Undo::HeadMove { mode: "--keep" },
            });
        }
        ui.add_enabled_ui(idle && !is_head, |ui| {
                ui.menu_button(crate::i18n::message("Reset {target} to here", &[("target", &target)]), |ui| {
                    for (mode, undo_mode, label, explain) in [
                        ("--soft", "--soft", "Soft", "Keeps every change, staged."),
                        ("--mixed", "--mixed", "Mixed", "Keeps every change, unstaged."),
                        ("--hard", "--keep", "Hard", "Throws away uncommitted changes and the commits after this one. Uncommitted work can't be recovered."),
                    ] {
                        let localized_explain = crate::i18n::tr(explain);
                        if ui.button(format!("{label} — {}", localized_explain.split('.').next().unwrap_or(localized_explain))).clicked() {
                            acts.push(Action::Dialog(
                                Dialog::confirm(
                                    &format!("{label} reset"),
                                    crate::i18n::message("Move {target} to {commit} ({summary})? {explain}", &[("target", &target), ("commit", &short), ("summary", &summary), ("explain", localized_explain)]),
                                    &format!("Reset {}", label.to_lowercase()),
                                    ops(&[&["reset", mode, &hash]]),
                                    None,
                                )
                                .undo(Undo::HeadMove { mode: undo_mode }),
                            ));
                        }
                    }
                });
            });
        ui.separator();
        if widgets::context_menu_item(ui, crate::i18n::tr("Copy commit hash"), Key::C, true) {
            ui.ctx().copy_text(hash.clone());
        }
        if ui.button(crate::i18n::tr("Copy message")).clicked() {
            ui.ctx().copy_text(summary.clone());
        }
        if let Some(name) = &branch_name
            && ui
                .button(crate::i18n::message(
                    "Copy branch name ({name})",
                    &[("name", name)],
                ))
                .clicked()
        {
            ui.ctx().copy_text(name.clone());
        }
    }

    /// What double-clicking a pill does: check out that branch (a tracking branch for one only on
    /// a remote, and pulling a local one behind its upstream) or tag; pull when it is the
    /// checked-out branch's remote, further on. Nothing for the checked-out one or while an
    /// operation runs.
    /// The pills of branches the graph shows: hidden branches (and those left out of a solo)
    /// lose theirs, even on commits other branches still bring into the graph.
    fn shown_badges(&self, badges: Vec<Badge>) -> Vec<Badge> {
        let f = &self.graph_filter;
        if !f.is_active() {
            return badges;
        }
        badges
            .into_iter()
            .filter_map(|mut b| {
                if b.kind != BadgeKind::Branch {
                    return Some(b);
                }
                let label = b.label.clone();
                b.remotes
                    .retain(|r| f.shows(&remote_ref(&format!("{r}/{label}"))));
                b.local = b.local && (b.head || f.shows(&local_ref(&label)));
                (b.head || b.local || !b.remotes.is_empty()).then_some(b)
            })
            .collect()
    }

    fn pill_checkout(&self, badge: &Badge) -> Option<Action> {
        if badge.head || self.busy_op.is_some() {
            return None;
        }
        let local = self.refs.local.iter().find(|b| b.name == badge.label);
        let behind = local.is_some_and(|b| b.ahead_behind().1 > 0);
        match badge.kind {
            // A local branch its remote is further on than: there, with the changes kept.
            BadgeKind::Branch if badge.local => Some(match local {
                Some(b) if behind && !b.upstream.is_empty() => Action::MoveBranch {
                    branch: b.name.clone(),
                    target: b.upstream.clone(),
                },
                _ => Action::Checkout(badge.label.clone()),
            }),
            // A remote pill further on than its local branch: the local branch moves here.
            BadgeKind::Branch => {
                let remote = format!("{}/{}", badge.remotes.first()?, badge.label);
                Some(match local {
                    Some(b) if behind && b.upstream == remote => Action::MoveBranch {
                        branch: b.name.clone(),
                        target: remote,
                    },
                    _ => Action::CheckoutRemote(remote),
                })
            }
            BadgeKind::Tag => Some(Action::Checkout(format!("refs/tags/{}", badge.label))),
            BadgeKind::DetachedHead => None,
        }
    }

    /// While the pointer is on a row's `+N` (or on the list itself), every pill of the commit
    /// stacked over the row, to pick one to check out. Returns whether it is open.
    #[allow(clippy::too_many_arguments)]
    fn ref_stack(
        &self,
        ui: &Ui,
        badges: &[Badge],
        i: usize,
        more: Rect,
        at: Pos2,
        cols: Cols,
        lane: Color32,
        acts: &mut Vec<Action>,
    ) -> bool {
        let t = Tokens::get(ui.ctx());
        let id = ui.id().with(("ref_stack", i));
        let last: Option<Rect> = ui.data(|d| d.get_temp(id));
        let slot_id = |n: usize| id.with(("slot", n));
        // A pill's menu keeps the list up while the pointer is on the menu.
        let menu_open =
            (0..badges.len()).any(|n| egui::Popup::is_id_open(ui.ctx(), slot_id(n).with("popup")));
        let open = menu_open
            || ui.ctx().pointer_hover_pos().is_some_and(|p| {
                more.contains(p) || last.is_some_and(|r| r.expand(2.0).contains(p))
            });
        if !open {
            ui.data_mut(|d| d.remove::<Rect>(id));
            return false;
        }
        let slot_w = (cols.refs - 16.0).max(160.0);
        let shown = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for (n, b) in badges.iter().enumerate() {
                            let (slot, _) =
                                ui.allocate_exact_size(vec2(slot_w, 20.0), Sense::hover());
                            let resp = ui.interact(slot, slot_id(n), Sense::click());
                            if resp.hovered()
                                || menu_open
                                    && egui::Popup::is_id_open(ui.ctx(), slot_id(n).with("popup"))
                            {
                                ui.painter().rect_filled(
                                    slot.expand(2.0),
                                    CornerRadius::same(t.radius as u8),
                                    t.hover,
                                );
                            }
                            let pr = b.kind == BadgeKind::Branch
                                && self.prs.iter().any(|p| p.branch == b.label);
                            let color = self.badge_color(b, lane);
                            ref_pill(ui, ui.painter(), slot.left_center(), b, color, slot_w, pr);
                            let hint = match self.pill_checkout(b) {
                                _ if b.head => "checked out",
                                Some(Action::MoveBranch { .. }) => {
                                    "double-click to move the branch here"
                                }
                                _ => "double-click to check out",
                            };
                            let resp = resp.on_hover_text(format!("{} ({hint})", b.describe()));
                            if resp.double_clicked() {
                                if let Some(act) = self.pill_checkout(b) {
                                    acts.push(act);
                                }
                            } else if resp.clicked() {
                                acts.push(Action::Select(i));
                            }
                            // The same menu as right-clicking the row's own pill.
                            let branch = (b.kind == BadgeKind::Branch).then(|| b.git_ref());
                            egui::Popup::context_menu(&resp)
                                .style(crate::theme::menu_style)
                                .show(|ui| {
                                    self.commit_menu_items(
                                        ui,
                                        i,
                                        branch,
                                        self.busy_op.is_none(),
                                        acts,
                                    )
                                });
                        }
                    });
            });
        ui.data_mut(|d| d.insert_temp(id, shown.response.rect));
        true
    }

    fn search_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        widgets::pane_header_frame(t).show(ui, |ui| {
            ui.horizontal(|ui| {
                icons::inline(ui, "search", 15.0, t.text_faint);
                let code = self.search.code;
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.search.query)
                        .hint_text(if code {
                            "Search code added or removed by a commit, in all history"
                        } else {
                            "Search messages, authors and hashes in all history"
                        })
                        .desired_width(ui.available_width() - 290.0)
                        .margin(egui::Margin::symmetric(8, 4)),
                );
                // Where to look: commit messages or the code they changed.
                for (label, on, tip) in [
                    (
                        "Messages",
                        false,
                        "Search commit messages, authors and hashes",
                    ),
                    (
                        "Code",
                        true,
                        "Search the commits that added or removed this text in a file \
                             (git log -S)",
                    ),
                ] {
                    if ui
                        .selectable_label(code == on, label)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        acts.push(Action::SearchCode(on));
                    }
                }
                if std::mem::take(&mut self.search.focus) {
                    edit.request_focus();
                }
                if edit.changed() {
                    self.search.edited = Some(std::time::Instant::now());
                }
                let (enter, shift, esc) = ui.input(|i| {
                    (
                        i.key_pressed(Key::Enter),
                        i.modifiers.shift,
                        i.key_pressed(Key::Escape),
                    )
                });
                if edit.lost_focus() && enter {
                    acts.push(Action::SearchStep(if shift { -1 } else { 1 }));
                    edit.request_focus();
                }
                if edit.has_focus() && esc {
                    acts.push(Action::ToggleSearch);
                }
                let n = self.search.results.len();
                let summary = if self.search.running {
                    "searching…".to_owned()
                } else if self.search.searched.is_empty() {
                    String::new()
                } else if n == 0 {
                    "no results".to_owned()
                } else {
                    format!("{} of {n}", self.search.current + 1)
                };
                ui.label(egui::RichText::new(summary).color(t.text_dim).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::small_button(ui, "x", "Close (Esc)").clicked() {
                        acts.push(Action::ToggleSearch);
                    }
                    if icons::small_button(ui, "chevron-down", "Next (Enter)").clicked() {
                        acts.push(Action::SearchStep(1));
                    }
                    if icons::small_button(ui, "chevron-up", "Previous (Shift+Enter)").clicked() {
                        acts.push(Action::SearchStep(-1));
                    }
                });
            });
        });
    }

    fn commit_row(
        &self,
        ui: &mut Ui,
        i: usize,
        layout: RowLayout,
        acts: &mut Vec<Action>,
    ) -> Response {
        let RowLayout {
            cols,
            lanes,
            now,
            color_rows,
        } = layout;
        let t = Tokens::get(ui.ctx());
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_PITCH), Sense::click());
        let Some(commit) = self.commits.get(i) else {
            return resp;
        };
        let painter = ui.painter_at(rect);
        let is_wip = commit.hash == WIP_HASH;
        let stash = self.stash_at(i).and_then(|s| self.stashes.get(s));
        let is_match = self.search.matches.contains(&commit.hash);
        // In dark themes, contiguous fills avoid black stripes between the tinted rows.
        let band = if color_rows && dark_graph(t) {
            rect
        } else {
            rect.shrink2(vec2(0.0, ROW_GAP / 2.0))
        };

        let background = if color_rows {
            row_background(t, i, resp.hovered(), self.selected == Some(i))
        } else if self.selected == Some(i) {
            t.row_selected
        } else if resp.hovered() {
            t.hover
        } else {
            t.dock
        };
        painter.rect_filled(band, 0.0, background);
        if !color_rows && is_match && self.selected != Some(i) && !resp.hovered() {
            painter.rect_filled(band, 0.0, t.warning.gamma_multiply(0.10));
        }
        if is_match {
            painter.rect_filled(
                Rect::from_min_size(band.min, vec2(3.0, ROW_H)),
                0.0,
                t.warning,
            );
        }
        // An end of the comparison shown on the right (the changes row for the working tree).
        let compared = self
            .compare
            .as_ref()
            .and_then(|c| c.data.as_ref()?.as_ref().ok())
            .is_some_and(|d| {
                d.from == commit.hash
                    || d.to.as_deref() == Some(commit.hash.as_str())
                    || (is_wip && d.to.is_none())
            });
        if compared {
            painter.rect_stroke(
                band.shrink(1.0),
                0.0,
                Stroke::new(1.0, t.accent),
                egui::StrokeKind::Inside,
            );
        }

        let (top, mid, bottom) = (rect.top(), rect.center().y, rect.bottom());
        let gx = rect.left() + cols.refs;
        let x = |lane: usize| gx + 6.0 + lane as f32 * LANE_W + LANE_W / 2.0;
        let row_color = self
            .graph
            .rows
            .get(i)
            .map(|r| self.branch_style(&commit.hash, r.col, &t).0)
            .unwrap_or(t.text_faint);
        let lane_color = self
            .graph
            .rows
            .get(i)
            .map(|r| t.lane(r.col))
            .unwrap_or(t.text_faint);
        let node_x = self.graph.rows.get(i).map(|r| x(r.col));

        // Branch and tag pills, left of the graph, joined to the commit's dot, with the tip's
        // author and how long ago it was made.
        let badges = self.shown_badges(badges(&commit.refs, &self.refs));
        let mut resp = resp;
        if let (Some(first), Some(node_x)) = (badges.first(), node_x) {
            let refs_clip = Rect::from_min_max(rect.min, pos2(gx - 4.0, bottom));
            let rp = painter.with_clip_rect(refs_clip);
            let when = crate::i18n::relative_time(commit.time, now);
            let when_galley = rp.layout_no_wrap(when, theme::medium(10.5), t.text_dim);
            let when_w = when_galley.size().x + 12.0;
            let more = badges.len() - 1;
            let more_w = if more > 0 { 28.0 } else { 0.0 };
            let max_w = cols.refs - 10.0 - AVATAR_D - 8.0 - more_w - when_w - 14.0;
            let has_pr =
                first.kind == BadgeKind::Branch && self.prs.iter().any(|p| p.branch == first.label);
            let pill_color = self.badge_color(first, lane_color);
            let pill = ref_pill(
                ui,
                &rp,
                pos2(rect.left() + 8.0, mid),
                first,
                pill_color,
                max_w.max(40.0),
                has_pr,
            );
            // A name cut short shows whole, over everything else, while the pointer is on it.
            let pointer_on = ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| pill.contains(p) && ui.clip_rect().contains(p));
            if pointer_on && pill_width(&rp, first, has_pr) > pill.width() + 0.5 {
                let layer = egui::LayerId::new(
                    egui::Order::Foreground,
                    ui.id().with(("pill-whole", &commit.hash)),
                );
                let screen = ui.ctx().content_rect();
                let mut top = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(screen));
                top.set_clip_rect(screen);
                let painter = top.painter().clone();
                ref_pill(
                    &top,
                    &painter,
                    pos2(rect.left() + 8.0, mid),
                    first,
                    pill_color,
                    f32::INFINITY,
                    has_pr,
                );
            }
            // Right-clicking a branch pill puts that branch's actions on top of the menu.
            if resp.secondary_clicked() {
                let on_pill = ui
                    .ctx()
                    .pointer_interact_pos()
                    .is_some_and(|p| pill.contains(p));
                let branch = (on_pill && first.kind == BadgeKind::Branch).then(|| first.git_ref());
                ui.data_mut(|d| d.insert_temp(pill_menu_id(&commit.hash), branch));
            }
            if resp.double_clicked()
                && ui
                    .ctx()
                    .pointer_interact_pos()
                    .is_some_and(|p| pill.contains(p))
                && let Some(act) = self.pill_checkout(first)
            {
                acts.push(act);
            }
            let mut end = pill.right();
            let mut more_rect = None;
            if more > 0 {
                let r = Rect::from_min_size(pos2(end + 3.0, mid - 10.0), vec2(more_w - 3.0, 20.0));
                rp.rect_filled(
                    r,
                    CornerRadius::same(t.radius as u8),
                    row_color
                        .lerp_to_gamma(Color32::BLACK, 0.35)
                        .lerp_to_gamma(Color32::BLACK, DIMMED),
                );
                rp.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    format!("+{more}"),
                    theme::medium(10.5),
                    Color32::WHITE,
                );
                end = r.right();
                more_rect = Some(r);
            }
            let avatar = pos2(end + 5.0 + AVATAR_D / 2.0, mid);
            let when_rect = Rect::from_min_size(
                pos2(avatar.x + AVATAR_D / 2.0 + 5.0, mid - 9.0),
                vec2(when_w, 18.0),
            );
            // Connector to the dot, drawn first so the lanes cross over it.
            painter.line_segment(
                [
                    pos2(when_rect.right(), mid),
                    pos2(node_x.min(gx + cols.graph), mid),
                ],
                Stroke::new(1.5, row_color.gamma_multiply(0.8)),
            );
            widgets::avatar(ui, avatar, AVATAR_D / 2.0, &commit.author, &commit.email);
            rp.rect_filled(when_rect, CornerRadius::same(9), t.field);
            rp.rect_stroke(
                when_rect,
                CornerRadius::same(9),
                Stroke::new(1.0, row_color.gamma_multiply(0.6)),
                egui::StrokeKind::Inside,
            );
            rp.galley(
                pos2(when_rect.left() + 6.0, mid - when_galley.size().y / 2.0),
                when_galley,
                t.text_dim,
            );
            let stack_open = more_rect.is_some_and(|more| {
                let at = pos2(rect.left() + 2.0, mid - 16.0);
                self.ref_stack(ui, &badges, i, more, at, cols, lane_color, acts)
            });
            let refs_cell = Rect::from_min_max(rect.min, pos2(gx, bottom));
            if !stack_open && ui.rect_contains_pointer(refs_cell) {
                let lines: Vec<String> = badges.iter().map(Badge::describe).collect();
                resp = resp.on_hover_text(format!(
                    "{}\n{}\n{}",
                    lines.join("\n"),
                    crate::i18n::message(
                        "Tip commit by {author} · {date}",
                        &[("author", &commit.author), ("date", &commit.date)]
                    ),
                    crate::i18n::tr("Double-click a pill to check it out")
                ));
            }
        }

        // Graph.
        if let Some(row) = self.graph.rows.get(i) {
            let gp = painter.with_clip_rect(rect.intersect(Rect::from_min_size(
                pos2(gx, top),
                vec2(cols.graph, rect.height()),
            )));
            let node = pos2(x(row.col), mid);
            for (&lane, source) in row.through.iter().zip(&row.through_sources) {
                if lane < lanes {
                    let (color, width, dashed) = self.branch_style(source, lane, &t);
                    crate::branch_styles::paint_line(
                        &gp,
                        &[pos2(x(lane), top), pos2(x(lane), bottom)],
                        Stroke::new(width, color),
                        dashed,
                    );
                }
            }
            for (&lane, source) in row.incoming.iter().zip(&row.incoming_sources) {
                let (color, width, dashed) = self.branch_style(source, lane, &t);
                edge(&gp, node, pos2(x(lane), top), color, width, dashed);
            }
            for (&lane, source) in row.outgoing.iter().zip(&row.outgoing_sources) {
                let (mut color, width, dashed) = self.branch_style(source, lane, &t);
                if is_wip || stash.is_some() {
                    color = t.text_faint;
                }
                edge(&gp, node, pos2(x(lane), bottom), color, width, dashed);
            }

            if stash.is_some() {
                // A dashed box with the stash icon, as the toolbar's Stash button shows it.
                let r = Rect::from_center_size(node, vec2(15.0, 15.0));
                gp.rect_filled(r, CornerRadius::same(3), background);
                let (l, tp, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
                gp.add(egui::Shape::dashed_line(
                    &[
                        pos2(l, tp),
                        pos2(rt, tp),
                        pos2(rt, b),
                        pos2(l, b),
                        pos2(l, tp),
                    ],
                    Stroke::new(1.5, t.text_dim),
                    2.5,
                    2.0,
                ));
                // Images ignore the clip; a squeezed graph column leaves the icon out.
                if r.right() <= gx + cols.graph {
                    icons::paint(ui, r, "archive", 10.0, t.text_dim);
                }
            } else if is_wip {
                gp.circle_filled(node, 6.0, background);
                gp.add(egui::Shape::dashed_line(
                    &circle_points(node, 6.0, 16),
                    Stroke::new(1.5, t.text_dim),
                    2.5,
                    2.0,
                ));
            } else if commit.hash == self.refs.head && !self.refs.head.is_empty() {
                paint_head(&painter, node, t);
            } else if commit.parents.len() > 1 {
                gp.circle_filled(node, 3.5, row_color);
            } else {
                gp.circle_filled(node, 6.0, row_color);
                if commit.hash == self.refs.head {
                    gp.circle_filled(node, 2.5, background);
                }
            }
            if !is_wip && stash.is_none() {
                let drag_id = egui::Id::new(("graph-dragged-commit", &self.path));
                let hit = Rect::from_center_size(node, vec2(18.0, 18.0));
                let response = ui.interact(
                    hit,
                    ui.id().with(("graph-node", &commit.hash)),
                    Sense::click_and_drag(),
                );
                if response.clicked() {
                    acts.push(Action::Select(i));
                }
                if response.drag_started() && !self.is_busy() {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(drag_id, commit.hash.clone()));
                }
                if ui.input(|input| input.pointer.any_released() && !input.key_pressed(Key::Escape))
                    && ui.clip_rect().contains(node)
                    && ui.input(|input| {
                        input
                            .pointer
                            .interact_pos()
                            .is_some_and(|p| hit.contains(p))
                    })
                    && let Some(source) = ui.ctx().data(|d| d.get_temp::<String>(drag_id))
                    && source != commit.hash
                {
                    let branches: Vec<String> = self
                        .refs
                        .local
                        .iter()
                        .filter(|b| b.target == commit.hash)
                        .map(|b| b.name.clone())
                        .collect();
                    if !branches.is_empty() {
                        let source_is_merge = self
                            .index
                            .get(&source)
                            .and_then(|&row| self.commits.get(row))
                            .is_some_and(|c| c.parents.len() > 1);
                        acts.push(Action::Dialog(Dialog::DroppedCommit {
                            source,
                            tip: commit.hash.clone(),
                            branches,
                            selected: 0,
                            merge: true,
                            no_commit: false,
                            include_source: true,
                            source_is_merge,
                        }));
                    }
                }
            }
        }

        let mut x = gx + cols.graph + 6.0;
        let text_right = rect.right() - cols.trailing() - 10.0;

        if is_wip {
            let font = theme::medium(12.5);
            let r = painter.text(
                pos2(x, mid),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Uncommitted changes"),
                font,
                t.text,
            );
            x = r.right() + 10.0;
            let conflicts = if self.work.conflicted.len() == 1 {
                "conflict"
            } else {
                "conflicts"
            };
            let conflicts = crate::i18n::tr(conflicts);
            for (n, label, color) in [
                (self.work.conflicted.len(), conflicts, t.danger),
                (self.work.staged.len(), crate::i18n::tr("staged"), t.success),
                (
                    self.work.unstaged.len(),
                    crate::i18n::tr("unstaged"),
                    t.warning,
                ),
            ] {
                if n > 0 {
                    x += pill(&painter, pos2(x, mid), &format!("{n} {label}"), color) + 6.0;
                }
            }
            return resp;
        }

        let font = if is_match {
            theme::medium(12.5)
        } else {
            FontId::proportional(12.5)
        };
        // A stash is marked before its message, to tell it from the commits around it.
        if stash.is_some() {
            icons::paint(
                ui,
                Rect::from_center_size(pos2(x + 9.0, mid), vec2(14.0, 14.0)),
                "archive",
                13.0,
                t.text_dim,
            );
            x += 20.0;
        }
        // The summary, then the rest of the message faded, cut with an ellipsis.
        let text_clip = painter.with_clip_rect(Rect::from_min_max(
            pos2(x, rect.top()),
            pos2(text_right, rect.bottom()),
        ));
        let summary = text_clip.text(
            pos2(x + 2.0, mid),
            Align2::LEFT_CENTER,
            &commit.summary,
            font.clone(),
            t.text,
        );
        let room = text_right - summary.right() - 12.0;
        if !commit.body.is_empty() && room > 24.0 {
            let mut job = egui::text::LayoutJob::single_section(
                commit.body.clone(),
                egui::TextFormat::simple(FontId::proportional(12.5), t.text.gamma_multiply(0.5)),
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            text_clip.galley(
                pos2(summary.right() + 10.0, mid - galley.size().y / 2.0),
                galley,
                t.text,
            );
        }

        let small = FontId::proportional(11.5);
        if cols.hash > 0.0 {
            painter.text(
                pos2(rect.right() - cols.trailing(), mid),
                Align2::LEFT_CENTER,
                commit.hash.get(..7).unwrap_or(&commit.hash),
                theme::mono(11.0),
                t.text_faint,
            );
        }
        if cols.author > 0.0 {
            let author_clip = Rect::from_min_max(
                pos2(rect.right() - cols.author - cols.date, rect.top()),
                pos2(rect.right() - cols.date - 8.0, rect.bottom()),
            );
            painter.with_clip_rect(author_clip).text(
                pos2(author_clip.left(), mid),
                Align2::LEFT_CENTER,
                &commit.author,
                small.clone(),
                t.text_dim,
            );
        }
        if cols.date > 0.0 {
            painter.text(
                pos2(rect.right() - cols.date, mid),
                Align2::LEFT_CENTER,
                &commit.date,
                theme::mono(11.0),
                t.text_faint,
            );
        }
        resp
    }
}

/// Menu entries comparing `branch` with `current`: what it would bring in (since they
/// diverged, as a pull request shows it), and every difference.
pub(super) fn compare_items(ui: &mut Ui, acts: &mut Vec<Action>, branch: &str, current: &str) {
    if ui
        .button(crate::i18n::message(
            "Changes {branch} adds to {current}",
            &[("branch", branch), ("current", current)],
        ))
        .on_hover_text(crate::i18n::tr(
            "What it changed since the two diverged, as a pull request shows it",
        ))
        .clicked()
    {
        acts.push(compare_action(current, branch, true));
    }
    if ui
        .button(crate::i18n::message(
            "Compare {current} with {branch}",
            &[("current", current), ("branch", branch)],
        ))
        .on_hover_text(crate::i18n::tr("Every difference between the two"))
        .clicked()
    {
        acts.push(compare_action(current, branch, false));
    }
}

/// One pill in the refs column: a branch (local, remote or both), a tag or a detached HEAD.
#[derive(Debug)]
struct Badge {
    label: String,
    kind: BadgeKind,
    /// The branch exists locally.
    local: bool,
    /// Remotes that have the branch at this commit.
    remotes: Vec<String>,
    /// The checked-out branch (or a detached HEAD).
    head: bool,
}

#[derive(Debug, PartialEq)]
enum BadgeKind {
    Branch,
    Tag,
    DetachedHead,
}

/// Where a row remembers which branch pill was right-clicked, for its menu.
fn pill_menu_id(hash: &str) -> egui::Id {
    egui::Id::new(("pill_menu", hash))
}

impl Badge {
    /// The name git knows a branch pill by: the local branch, else `remote/branch`.
    fn git_ref(&self) -> String {
        match self.remotes.first() {
            Some(remote) if !self.local => format!("{remote}/{}", self.label),
            _ => self.label.clone(),
        }
    }

    fn describe(&self) -> String {
        match self.kind {
            BadgeKind::Tag => format!("tag {}", self.label),
            BadgeKind::DetachedHead => "HEAD (detached)".to_owned(),
            BadgeKind::Branch => {
                let mut places = Vec::new();
                if self.local {
                    places.push(if self.head {
                        "local, checked out".to_owned()
                    } else {
                        "local".to_owned()
                    });
                }
                places.extend(self.remotes.iter().cloned());
                format!("{} — {}", self.label, places.join(", "))
            }
        }
    }
}

/// Turns `git log --format=%D` decorations into pills: `x` and `origin/x` at the same commit
/// become one pill marked local and remote.
fn badges(decorations: &[String], refs: &Refs) -> Vec<Badge> {
    let remote_of = |d: &str| {
        refs.remotes.iter().find_map(|(remote, _)| {
            d.strip_prefix(remote.as_str())
                .and_then(|r| r.strip_prefix('/'))
                .map(|branch| (remote.clone(), branch.to_owned()))
        })
    };
    fn branch(out: &mut Vec<Badge>, name: &str) -> usize {
        match out
            .iter()
            .position(|b| b.kind == BadgeKind::Branch && b.label == name)
        {
            Some(i) => i,
            None => {
                out.push(Badge {
                    label: name.to_owned(),
                    kind: BadgeKind::Branch,
                    local: false,
                    remotes: Vec::new(),
                    head: false,
                });
                out.len() - 1
            }
        }
    }
    let mut out: Vec<Badge> = Vec::new();
    for d in decorations {
        if let Some(name) = d.strip_prefix("HEAD -> ") {
            let i = branch(&mut out, name);
            if let Some(b) = out.get_mut(i) {
                b.local = true;
                b.head = true;
            }
        } else if d == "HEAD" {
            out.push(Badge {
                label: "HEAD".to_owned(),
                kind: BadgeKind::DetachedHead,
                local: false,
                remotes: Vec::new(),
                head: true,
            });
        } else if let Some(tag) = d.strip_prefix("tag: ") {
            out.push(Badge {
                label: tag.to_owned(),
                kind: BadgeKind::Tag,
                local: false,
                remotes: Vec::new(),
                head: false,
            });
        } else if let Some((remote, name)) = remote_of(d) {
            // `origin/HEAD` only says which branch the remote defaults to.
            if name == "HEAD" {
                continue;
            }
            let i = branch(&mut out, &name);
            if let Some(b) = out.get_mut(i) {
                b.remotes.push(remote);
            }
        } else {
            let i = branch(&mut out, d);
            if let Some(b) = out.get_mut(i) {
                b.local = true;
            }
        }
    }
    // Checked out first, then local branches, remote-only ones, tags.
    out.sort_by_key(|b| match b.kind {
        _ if b.head => 0,
        BadgeKind::Branch if b.local => 1,
        BadgeKind::Branch => 2,
        BadgeKind::Tag => 3,
        BadgeKind::DetachedHead => 4,
    });
    out
}

fn badge_color(rules: &[crate::branch_styles::Rule], badge: &Badge, fallback: Color32) -> Color32 {
    if badge.kind != BadgeKind::Branch {
        return fallback;
    }
    crate::branch_styles::matching_rule(rules, &badge.label)
        .and_then(|rule| rule.color)
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(fallback)
}

/// Paints a pill with white text and icons, at most `max_w` wide; returns its rect.
/// How wide `badge`'s pill is with its whole name.
fn pill_width(painter: &egui::Painter, badge: &Badge, pr: bool) -> f32 {
    let (lead, trail, font) = pill_parts(badge, pr);
    let text = painter.layout_no_wrap(badge.label.clone(), font, Color32::WHITE);
    text.size().x + 16.0 + (lead.len() + trail.len()) as f32 * PILL_ICON
}

/// A pill's icons before and after its name, and the name's font.
fn pill_parts(badge: &Badge, pr: bool) -> (Vec<&'static str>, Vec<&'static str>, FontId) {
    let mut lead = Vec::new();
    let mut trail = Vec::new();
    match badge.kind {
        BadgeKind::Tag => lead.push("tag"),
        BadgeKind::DetachedHead => lead.push("check"),
        BadgeKind::Branch => {
            if badge.head {
                lead.push("check");
            }
            // Where the branch lives: this computer, a remote, or both.
            if badge.local {
                trail.push("laptop");
            }
            if !badge.remotes.is_empty() {
                trail.push("cloud");
            }
            if pr {
                trail.push("git-pull-request");
            }
        }
    }
    let font = if badge.head {
        theme::semibold(11.0)
    } else {
        theme::medium(11.0)
    };
    (lead, trail, font)
}

/// The room each icon of a pill takes.
const PILL_ICON: f32 = 15.0;

fn ref_pill(
    ui: &Ui,
    painter: &egui::Painter,
    left_center: Pos2,
    badge: &Badge,
    lane: Color32,
    max_w: f32,
    pr: bool,
) -> Rect {
    const ICON: f32 = PILL_ICON;
    let t = Tokens::get(ui.ctx());
    let fill = match badge.kind {
        BadgeKind::Branch if badge.local => lane,
        // Only on a remote: a darker shade of the lane.
        BadgeKind::Branch => lane.lerp_to_gamma(Color32::BLACK, 0.35),
        BadgeKind::Tag => Color32::from_rgb(104, 104, 112),
        BadgeKind::DetachedHead => t.warning,
    };
    // Every pill but the checked-out one is a darker shade of its colour.
    let fill = if badge.head {
        fill
    } else {
        fill.lerp_to_gamma(Color32::BLACK, DIMMED)
    };
    let white = theme::contrasting_text(fill);
    let (lead, trail, font) = pill_parts(badge, pr);
    let icons_w = (lead.len() + trail.len()) as f32 * ICON;
    let text_room = (max_w - 16.0 - icons_w).max(16.0);
    let label = truncate(painter, &badge.label, &font, text_room);
    let galley = painter.layout_no_wrap(label, font, white);
    let w = (galley.size().x + 16.0 + icons_w).min(max_w);
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - 10.0), vec2(w, 20.0));
    painter.rect_filled(r, CornerRadius::same(t.radius as u8), fill);
    let mut x = r.left() + 7.0;
    for icon in lead {
        icons::paint(
            ui,
            Rect::from_center_size(pos2(x + 6.0, r.center().y), vec2(12.0, 12.0)),
            icon,
            11.0,
            white,
        );
        x += ICON;
    }
    let gw = galley.size().x;
    painter.galley(pos2(x, r.center().y - galley.size().y / 2.0), galley, white);
    x += gw + 1.0;
    for icon in trail {
        icons::paint(
            ui,
            Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(12.0, 12.0)),
            icon,
            11.0,
            white,
        );
        x += ICON;
    }
    r
}

/// `text`, cut with an ellipsis to fit `width`.
fn truncate(painter: &egui::Painter, text: &str, font: &FontId, width: f32) -> String {
    let fits = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
            <= width
    };
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        n -= 1;
        let s: String = chars.iter().take(n).collect::<String>() + "…";
        if fits(&s) {
            return s;
        }
    }
    "…".to_owned()
}

/// A small rounded count label; returns its width.
fn pill(painter: &egui::Painter, left_center: Pos2, text: &str, color: Color32) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::medium(11.0), color);
    let w = galley.size().x + 12.0;
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - 9.0), vec2(w, 18.0));
    painter.rect_filled(r, CornerRadius::same(9), color.gamma_multiply(0.18));
    painter.galley(
        pos2(r.left() + 6.0, r.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    w
}

fn circle_points(center: Pos2, radius: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            center + vec2(a.cos(), a.sin()) * radius
        })
        .collect()
}

/// Joins a commit's dot to another lane at `end` (the row's top or bottom): straight across
/// the row from the dot, a small rounded corner, then straight along the lane.
fn edge(
    p: &egui::Painter,
    node: Pos2,
    end: Pos2,
    color: Color32,
    width: f32,
    style: crate::branch_styles::LineStyle,
) {
    let stroke = Stroke::new(width, color);
    let dx = end.x - node.x;
    if dx.abs() < 0.5 {
        crate::branch_styles::paint_line(p, &[node, end], stroke, style);
        return;
    }
    let dy = end.y - node.y;
    let r = CORNER_R.min(dx.abs()).min(dy.abs());
    let (sx, sy) = (dx.signum(), dy.signum());
    // The corner's centre: inside the turn, `r` before the lane and `r` past the dot's row.
    let c = pos2(end.x - sx * r, node.y + sy * r);
    let mut points = vec![node];
    const STEPS: usize = 8;
    for k in 0..=STEPS {
        let a = k as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
        points.push(c + vec2(sx * r * a.sin(), -sy * r * a.cos()));
    }
    points.push(end);
    crate::branch_styles::paint_line(p, &points, stroke, style);
}

#[cfg(test)]
mod tests {
    #[test]
    fn relation_ends_at_commit_rims() {
        let points = [
            super::pos2(0.0, 0.0),
            super::pos2(20.0, 0.0),
            super::pos2(40.0, 0.0),
        ];
        let trimmed = super::trim_timeline_start(&points, 9.5);
        assert!(trimmed.first().is_some_and(|p| (p.x - 9.5).abs() < 0.01));
        assert!(trimmed.last().is_some_and(|p| p.x == 40.0));
        assert!(super::trim_timeline_start(&points[..1], 9.5).is_empty());
    }

    #[test]
    fn timeline_groups_dates_without_showing_time_or_reordering_commits() {
        let commit = |hash: &str, date: &str| crate::git::Commit {
            hash: hash.into(),
            date: date.into(),
            ..Default::default()
        };
        let commits = vec![
            commit(super::WIP_HASH, ""),
            commit("c", "2026-12-23 17:20"),
            commit("b", "2026-12-23 09:00"),
            commit("a", "2026-12-22 11:00"),
        ];
        let (positions, days, end) = super::timeline_day_positions(&commits, 1.0);
        assert_eq!(
            days.iter().map(|(_, day)| day.as_str()).collect::<Vec<_>>(),
            ["2026-12-22", "2026-12-23"]
        );
        assert!(positions[3] < positions[2] && positions[2] < positions[1]);
        assert!(positions[1] < positions[0] && positions[0] < end);
        assert!(days[1].0 - days[0].0 >= 90.0);
    }

    #[test]
    fn connected_short_branches_do_not_share_a_visual_lane() {
        let bounds = [(0.0, 40.0), (100.0, 140.0), (200.0, 240.0)];
        let connected = vec![
            vec![false, true, false],
            vec![true, false, false],
            vec![false, false, false],
        ];
        let (lanes, count) = super::pack_timeline_lanes(&bounds, &connected);
        assert_ne!(lanes[0], lanes[1]);
        assert_eq!(lanes[0], lanes[2]);
        assert_eq!(count, 2);
    }

    #[test]
    fn overlapping_unrelated_branches_do_not_share_a_visual_lane() {
        let bounds = [(0.0, 40.0), (30.0, 70.0)];
        let connected = vec![vec![false; 2]; 2];
        let (lanes, _) = super::pack_timeline_lanes(&bounds, &connected);
        assert_ne!(lanes[0], lanes[1]);
    }

    #[test]
    fn link_hit_testing_follows_the_curve_and_leaves_nodes_clickable() {
        use super::{pos2, timeline_link_distance};
        let points = [pos2(0.0, 0.0), pos2(50.0, 30.0), pos2(100.0, 0.0)];
        assert!(timeline_link_distance(&points, pos2(50.0, 32.0)).is_some_and(|d| d < 3.0));
        assert!(timeline_link_distance(&points, pos2(50.0, 0.0)).is_some_and(|d| d > 6.0));
        assert_eq!(timeline_link_distance(&points, pos2(3.0, 1.0)), None);
        assert_eq!(timeline_link_distance(&points, pos2(99.0, 1.0)), None);
    }
    #[test]
    fn main_develop_and_release_take_priority_over_features() {
        let patterns = crate::branch_styles::default_priorities();
        let rank = |name| crate::branch_styles::priority(&patterns, name);
        assert!(rank("main") < rank("develop"));
        assert!(rank("develop") < rank("release/1.3"));
        assert!(rank("release/1.3") < rank("feature/main"));
        assert_eq!(rank("feature/main"), rank("fix/release"));
    }

    use super::*;

    #[test]
    fn timeline_filters_local_and_remote_refs_but_keeps_current_branch() {
        let branch = |name: &str| git::Branch {
            name: name.into(),
            target: "shared".into(),
            is_head: name == "main",
            upstream: String::new(),
            track: String::new(),
        };
        let refs = Refs {
            local: vec![branch("main"), branch("feature")],
            remotes: vec![(
                "origin".into(),
                vec![branch("origin/main"), branch("origin/feature")],
            )],
            current: Some("main".into()),
            ..Default::default()
        };
        let mut filter = BranchFilter::default();
        filter.hidden.extend([
            local_ref("main"),
            local_ref("feature"),
            remote_ref("origin/feature"),
        ]);
        let visible = timeline_visible_refs(&refs, &filter);
        assert_eq!(
            visible
                .local
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>(),
            ["main"]
        );
        assert_eq!(
            visible.remotes[0]
                .1
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>(),
            ["origin/main"]
        );

        filter.solo.insert(remote_ref("origin/feature"));
        let visible = timeline_visible_refs(&refs, &filter);
        assert_eq!(
            visible
                .local
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>(),
            ["main"]
        );
        assert_eq!(
            visible.remotes[0]
                .1
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>(),
            ["origin/feature"]
        );
    }

    #[test]
    fn remote_reachability_follows_all_parents_and_all_remotes() {
        let commits = vec![
            git::Commit {
                hash: "local".into(),
                parents: vec!["merge".into()],
                ..Default::default()
            },
            git::Commit {
                hash: "merge".into(),
                parents: vec!["base".into(), "side".into()],
                ..Default::default()
            },
            git::Commit {
                hash: "base".into(),
                ..Default::default()
            },
            git::Commit {
                hash: "side".into(),
                ..Default::default()
            },
            git::Commit {
                hash: "other".into(),
                ..Default::default()
            },
        ];
        let index = commits
            .iter()
            .enumerate()
            .map(|(i, c)| (c.hash.as_str(), i))
            .collect();
        let branch = |name: &str, target: &str| git::Branch {
            name: name.into(),
            target: target.into(),
            is_head: false,
            upstream: String::new(),
            track: String::new(),
        };
        let refs = git::Refs {
            remotes: vec![
                (
                    "origin".into(),
                    vec![
                        branch("origin/main", "merge"),
                        branch("origin/missing", "missing"),
                    ],
                ),
                ("other".into(), vec![branch("other/main", "other")]),
            ],
            ..Default::default()
        };
        assert_eq!(
            timeline_remote_rows(&commits, &index, &refs),
            vec![false, true, true, true, true]
        );
    }

    #[test]
    fn ahead_highlighting_requires_a_loaded_first_parent_path_to_upstream() {
        let commits = vec![
            git::Commit {
                hash: "local".into(),
                parents: vec!["middle".into(), "side".into()],
                ..Default::default()
            },
            git::Commit {
                hash: "middle".into(),
                parents: vec!["remote".into()],
                ..Default::default()
            },
            git::Commit {
                hash: "remote".into(),
                parents: vec![],
                ..Default::default()
            },
            git::Commit {
                hash: "side".into(),
                parents: vec![],
                ..Default::default()
            },
        ];
        let index = commits
            .iter()
            .enumerate()
            .map(|(row, commit)| (commit.hash.as_str(), row))
            .collect();
        assert_eq!(
            timeline_ahead_rows(&commits, &index, "local", "remote"),
            vec![0, 1]
        );
        assert!(timeline_ahead_rows(&commits, &index, "remote", "remote").is_empty());
        assert!(timeline_ahead_rows(&commits, &index, "remote", "local").is_empty());
        assert!(timeline_ahead_rows(&commits, &index, "local", "side").is_empty());
        assert!(timeline_ahead_rows(&commits, &index, "local", "missing").is_empty());
    }

    #[test]
    fn visual_remote_uses_upstream_or_a_unique_matching_ancestor() {
        let commits = vec![
            git::Commit {
                hash: "local".into(),
                parents: vec!["remote".into()],
                ..Default::default()
            },
            git::Commit {
                hash: "remote".into(),
                ..Default::default()
            },
        ];
        let index = commits
            .iter()
            .enumerate()
            .map(|(row, commit)| (commit.hash.as_str(), row))
            .collect();
        let make_branch = |name: &str, target: &str, upstream: &str| git::Branch {
            name: name.into(),
            target: target.into(),
            upstream: upstream.into(),
            is_head: false,
            track: String::new(),
        };
        let mut local = make_branch("main", "local", "");
        let mut refs = Refs::default();
        refs.remotes.push((
            "origin".into(),
            vec![make_branch("origin/main", "remote", "")],
        ));
        assert_eq!(
            timeline_remote(&local, &refs, &commits, &index).map(|b| b.name.as_str()),
            Some("origin/main")
        );
        refs.remotes.push((
            "other".into(),
            vec![make_branch("other/main", "remote", "")],
        ));
        assert!(timeline_remote(&local, &refs, &commits, &index).is_none());
        local.upstream = "other/main".into();
        assert_eq!(
            timeline_remote(&local, &refs, &commits, &index).map(|b| b.name.as_str()),
            Some("other/main")
        );
        local.upstream.clear();
        refs.remotes.pop();
        refs.remotes[0].1[0].target = "missing".into();
        assert!(timeline_remote(&local, &refs, &commits, &index).is_none());
    }

    #[test]
    fn remotes_at_the_same_commit_share_the_local_lane() {
        let branch = |name: &str, target: &str, upstream: &str| git::Branch {
            name: name.into(),
            target: target.into(),
            upstream: upstream.into(),
            is_head: false,
            track: String::new(),
        };
        let local = branch("main", "local", "gitea/main");
        let gitea = branch("gitea/main", "remote", "");
        let origin = branch("origin/main", "remote", "");
        let other = branch("origin/main", "other", "");
        let different_branch = branch("origin/other", "remote", "");
        let locals = vec![local];
        let selected = vec![Some(&gitea)];
        assert_eq!(timeline_remote_lane(&gitea, &locals, &selected), Some(0));
        assert_eq!(timeline_remote_lane(&origin, &locals, &selected), Some(0));
        assert_eq!(timeline_remote_lane(&other, &locals, &selected), None);
        assert_eq!(
            timeline_remote_lane(&different_branch, &locals, &selected),
            None
        );
    }

    #[test]
    fn working_tree_connects_to_the_active_branch_at_a_shared_tip() {
        assert_eq!(
            timeline_parent_lane(WIP_HASH, "head", 1, "head", Some(0)),
            Some(1)
        );
        assert_eq!(
            timeline_parent_lane("commit", "head", 1, "head", Some(0)),
            Some(0)
        );
        assert_eq!(
            timeline_parent_lane(WIP_HASH, "other", 1, "head", Some(0)),
            Some(0)
        );
        assert_eq!(
            timeline_parent_lane(WIP_HASH, "head", 1, "head", None),
            Some(1)
        );
        assert_eq!(
            timeline_parent_lane("commit", "missing", 1, "head", None),
            None
        );
    }

    #[test]
    fn row_tints_are_distinct_and_respond_to_hover_in_each_theme() {
        for kind in crate::theme::ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            let colors: std::collections::HashSet<_> = (0..ROW_TINTS.len())
                .map(|i| row_background(t, i, false, false))
                .collect();
            assert_eq!(colors.len(), ROW_TINTS.len());
            for i in 0..ROW_TINTS.len() {
                assert_ne!(
                    row_background(t, i, false, false),
                    row_background(t, i, true, false)
                );
                assert_eq!(row_background(t, i, false, true), t.row_selected);
            }
        }
    }

    fn refs_with_origin() -> Refs {
        Refs {
            remotes: vec![("origin".to_owned(), Vec::new())],
            ..Refs::default()
        }
    }

    #[test]
    fn branch_labels_at_a_shared_commit_use_their_own_rules() {
        let rules = vec![crate::branch_styles::Rule {
            pattern: "main".into(),
            color: Some([230, 0, 0]),
            ..Default::default()
        }];
        let labels = badges(
            &[
                "HEAD -> main".into(),
                "feature/login".into(),
                "origin/dev".into(),
                "tag: v1".into(),
            ],
            &refs_with_origin(),
        );
        let default = Color32::from_rgb(64, 156, 255);
        assert_eq!(
            badge_color(&rules, &labels[0], default),
            Color32::from_rgb(230, 0, 0)
        );
        for badge in &labels[1..] {
            assert_eq!(badge_color(&rules, badge, default), default);
        }
    }

    #[test]
    fn remote_twin_folds_into_local_badge() {
        let decos = [
            "origin/main",
            "HEAD -> main",
            "origin/HEAD",
            "origin/dev",
            "tag: v1",
        ]
        .map(String::from);
        let b = badges(&decos, &refs_with_origin());
        let labels: Vec<&str> = b.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, vec!["main", "dev", "v1"]);
        assert!(b[0].head && b[0].local && b[0].remotes == ["origin"]);
        assert!(!b[1].local && b[1].remotes == ["origin"]);
        assert_eq!(b[2].kind, BadgeKind::Tag);
    }

    #[test]
    fn dragging_another_bar_keeps_the_graph_fitted_to_its_lanes() {
        let prefs = Cols {
            refs: 200.0,
            graph: 100.0,
            hash: 0.0,
            author: 150.0,
            date: 0.0,
            push: 0.0,
        };
        // A narrow view: the graph is squeezed on screen.
        let widths = Bar::Author.drag(&prefs, None, -10.0, 550.0);
        assert_ne!(widths.graph, prefs.graph);
        let mut next = Settings::default();
        save_drag(&mut next, Bar::Author, &prefs, &widths);
        assert_eq!(next.graph_width, 0.0);
        assert_eq!(next.author_width, widths.author);
        assert_eq!(next.last_resized, Some(Bar::Author));
        // Its own bar still sets it.
        let widths = Bar::Graph.drag(&prefs, None, 10.0, 700.0);
        save_drag(&mut next, Bar::Graph, &prefs, &widths);
        assert_eq!(next.graph_width, 110.0);
    }

    #[test]
    fn local_branch_with_slash_is_not_remote() {
        let decos = ["feature/x".to_owned()];
        let b = badges(&decos, &refs_with_origin());
        assert!(b[0].kind == BadgeKind::Branch && b[0].local && b[0].remotes.is_empty());
    }
}
