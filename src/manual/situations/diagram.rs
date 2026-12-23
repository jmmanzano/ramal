//! Schematic diagrams. Labels describe roles, never actual repository objects.
use crate::theme::{self, Tokens};
use egui::{Pos2, Rect, Stroke, Ui, Vec2};

type Node = (&'static str, f32, f32);
struct Diagram {
    nodes: &'static [Node],
    edges: &'static [(usize, usize)],
    height: f32,
}

const RESET: Diagram = Diagram {
    nodes: &[
        ("Commit A", 0.12, 0.24),
        ("Commit B", 0.37, 0.24),
        ("Commit C", 0.62, 0.24),
        ("Commit D", 0.87, 0.24),
    ],
    edges: &[(0, 1), (1, 2), (2, 3)],
    height: 150.0,
};
const MERGE: Diagram = Diagram {
    nodes: &[
        ("Target branch", 0.17, 0.23),
        ("Source branch", 0.17, 0.77),
        ("Merge and resolve", 0.55, 0.50),
        ("Push source", 0.86, 0.50),
    ],
    edges: &[(0, 2), (1, 2), (2, 3)],
    height: 150.0,
};
const REBASE: Diagram = Diagram {
    nodes: &[
        ("New base", 0.17, 0.23),
        ("Local commits", 0.17, 0.77),
        ("Replay and resolve", 0.55, 0.50),
        ("New tip", 0.86, 0.50),
    ],
    edges: &[(0, 2), (1, 2), (2, 3)],
    height: 150.0,
};
const STASH: Diagram = Diagram {
    nodes: &[
        ("Working tree", 0.16, 0.5),
        ("Stash", 0.5, 0.5),
        ("Other branch", 0.84, 0.5),
    ],
    edges: &[(0, 1), (1, 2)],
    height: 82.0,
};
const PUSH: Diagram = Diagram {
    nodes: &[
        ("Fetch", 0.13, 0.5),
        ("Integrate", 0.38, 0.5),
        ("Verify", 0.63, 0.5),
        ("Push", 0.87, 0.5),
    ],
    edges: &[(0, 1), (1, 2), (2, 3)],
    height: 82.0,
};
const PICK: Diagram = Diagram {
    nodes: &[
        ("Selected commit", 0.18, 0.23),
        ("Current branch", 0.18, 0.77),
        ("New commit", 0.74, 0.50),
    ],
    edges: &[(0, 2), (1, 2)],
    height: 150.0,
};

fn for_topic(index: usize) -> &'static Diagram {
    match index {
        0 | 3 => &RESET,
        1 => &MERGE,
        2 => &REBASE,
        4 => &STASH,
        5 => &PUSH,
        _ => &PICK,
    }
}

/// Point on a rectangle's boundary in the direction of another node.
fn boundary(rect: Rect, toward: Pos2) -> Pos2 {
    let d = toward - rect.center();
    let half = rect.size() * 0.5;
    let x = if d.x.abs() > 0.001 {
        half.x / d.x.abs()
    } else {
        f32::INFINITY
    };
    let y = if d.y.abs() > 0.001 {
        half.y / d.y.abs()
    } else {
        f32::INFINITY
    };
    rect.center() + d * x.min(y)
}

pub fn ui(ui: &mut Ui, index: usize, progress: &[bool]) {
    let t = Tokens::get(ui.ctx());
    ui.label(
        egui::RichText::new(crate::i18n::tr("Example based on checked steps"))
            .color(t.text_faint)
            .small(),
    );
    let diagram = for_topic(index);
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), diagram.height),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(area);
    painter.rect_filled(area, t.radius_sm, t.field);
    let node_width = (area.width()
        * if index == 5 || index == 0 || index == 3 {
            0.19
        } else {
            0.25
        })
    .min(142.0);
    let nodes: Vec<Rect> = diagram
        .nodes
        .iter()
        .map(|(_, x, y)| {
            Rect::from_center_size(
                area.min + Vec2::new(area.width() * x, area.height() * y),
                Vec2::new(node_width, 44.0),
            )
        })
        .collect();
    for &(from, to) in diagram.edges {
        let start = boundary(nodes[from].expand(2.0), nodes[to].center());
        let end = boundary(nodes[to].expand(3.0), nodes[from].center());
        let delta = end - start;
        if delta.length() > 2.0 {
            let dir = delta.normalized();
            painter.line_segment([start, end], Stroke::new(1.7, t.accent));
            let side = Vec2::new(-dir.y, dir.x);
            painter.line_segment(
                [end, end - dir * 7.0 + side * 4.0],
                Stroke::new(1.7, t.accent),
            );
            painter.line_segment(
                [end, end - dir * 7.0 - side * 4.0],
                Stroke::new(1.7, t.accent),
            );
        }
    }
    let current_step = progress
        .iter()
        .position(|done| !done)
        .unwrap_or(progress.len());
    let highlighted = if index == 0 || index == 3 {
        if progress.first().copied().unwrap_or(false) {
            2
        } else {
            3
        }
    } else {
        current_step.min(nodes.len().saturating_sub(1))
    };
    for (node_index, ((label, _, _), rect)) in diagram.nodes.iter().zip(&nodes).enumerate() {
        let rect = *rect;
        painter.rect_filled(
            rect,
            t.radius_sm,
            if node_index == highlighted {
                t.accent.gamma_multiply(0.35)
            } else {
                t.dock
            },
        );
        painter.rect_stroke(
            rect,
            t.radius_sm,
            Stroke::new(
                if node_index == highlighted { 2.0 } else { 1.0 },
                if node_index == highlighted {
                    t.accent
                } else {
                    t.field_border
                },
            ),
            egui::StrokeKind::Inside,
        );
        let galley = painter.layout(
            crate::i18n::tr(label).to_owned(),
            theme::medium(11.5),
            t.text,
            (rect.width() - 8.0).max(20.0),
        );
        painter.galley(rect.center() - galley.size() * 0.5, galley, t.text);
    }
    if index == 0 || index == 3 {
        let moved = progress
            .get(if index == 0 { 1 } else { 0 })
            .copied()
            .unwrap_or(false);
        let branch = if moved { 2 } else { 3 };
        let label = if moved {
            "Branch after reset"
        } else {
            "Current branch"
        };
        let pos = area.min
            + Vec2::new(
                area.width() * if moved { 0.62 } else { 0.87 },
                area.height() * 0.78,
            );
        painter.text(
            pos,
            egui::Align2::CENTER_CENTER,
            crate::i18n::tr(label),
            theme::medium(11.5),
            t.text,
        );
        painter.arrow(
            pos - Vec2::new(0.0, 12.0),
            nodes[branch].center() + Vec2::new(0.0, 25.0) - (pos - Vec2::new(0.0, 12.0)),
            Stroke::new(1.5, t.accent),
        );
        if !moved {
            painter.text(
                area.min + Vec2::new(area.width() * 0.62, area.height() * 0.78),
                egui::Align2::CENTER_CENTER,
                crate::i18n::tr("Reset target"),
                theme::medium(11.5),
                t.text,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_reference_existing_nodes() {
        for topic in 0..7 {
            let diagram = for_topic(topic);
            for &(from, to) in diagram.edges {
                assert!(from < diagram.nodes.len() && to < diagram.nodes.len() && from != to);
            }
        }
    }
}
