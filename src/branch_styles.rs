//! Branch graph styles and repository-local persistence.
use crate::git::{self, Commit, Refs};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Repeating line patterns; each pair gives a drawn length and a gap in screen points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineStyle {
    Solid,
    Dashed,
    LongDash,
    Dotted,
    SparseDots,
    DashDot,
    DashDotDot,
    DoubleDash,
}
impl LineStyle {
    pub const ALL: [Self; 8] = [
        Self::Solid,
        Self::Dashed,
        Self::LongDash,
        Self::Dotted,
        Self::SparseDots,
        Self::DashDot,
        Self::DashDotDot,
        Self::DoubleDash,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Dashed => "Dashed",
            Self::LongDash => "Long dashes",
            Self::Dotted => "Dotted",
            Self::SparseDots => "Spaced dots",
            Self::DashDot => "Dash and dot",
            Self::DashDotDot => "Dash and two dots",
            Self::DoubleDash => "Double dash",
        }
    }
    fn lengths(self) -> &'static [f32] {
        match self {
            Self::Solid => &[],
            Self::Dashed => &[5.0, 3.0],
            Self::LongDash => &[11.0, 4.0],
            Self::Dotted => &[1.0, 3.0],
            Self::SparseDots => &[1.0, 7.0],
            Self::DashDot => &[8.0, 3.0, 1.0, 3.0],
            Self::DashDotDot => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
            Self::DoubleDash => &[7.0, 3.0, 7.0, 7.0],
        }
    }
}

/// Paint the same pattern in the graph and in its preview, preserving phase across row edges.
pub fn paint_line(
    painter: &egui::Painter,
    points: &[egui::Pos2],
    stroke: egui::Stroke,
    style: LineStyle,
) {
    if points.len() < 2 {
        return;
    }
    let lengths = style.lengths();
    if lengths.is_empty() {
        painter.add(egui::Shape::line(points.to_vec(), stroke));
        return;
    }
    let mut path = points.to_vec();
    if path.last().is_some_and(|last| last.y < path[0].y) {
        path.reverse();
    }
    let cycle: f32 = lengths.iter().sum();
    let mut phase = path[0].y.rem_euclid(cycle);
    let mut part = 0;
    while phase >= lengths[part] {
        phase -= lengths[part];
        part = (part + 1) % lengths.len();
    }
    let mut left = lengths[part] - phase;
    let mut segment = Vec::new();
    for ends in path.windows(2) {
        let vector = ends[1] - ends[0];
        let distance = vector.length();
        if distance <= f32::EPSILON {
            continue;
        }
        let mut at = 0.0;
        while at < distance {
            let step = left.min(distance - at);
            let start = ends[0] + vector * (at / distance);
            let end = ends[0] + vector * ((at + step) / distance);
            if part % 2 == 0 {
                if segment.is_empty() {
                    segment.push(start);
                }
                segment.push(end);
            }
            at += step;
            left -= step;
            if left <= 0.0001 {
                if part % 2 == 0 && segment.len() >= 2 {
                    painter.add(egui::Shape::line(std::mem::take(&mut segment), stroke));
                }
                part = (part + 1) % lengths.len();
                left = lengths[part];
            }
        }
    }
    if segment.len() >= 2 {
        painter.add(egui::Shape::line(segment, stroke));
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub pattern: String,
    pub color: Option<[u8; 3]>,
    pub width: f32,
    /// Legacy flag retained when reading settings saved before line patterns existed.
    pub dashed: bool,
    pub line_style: Option<LineStyle>,
}
impl Default for Rule {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            color: None,
            width: 1.0,
            dashed: false,
            line_style: None,
        }
    }
}

impl Rule {
    pub fn line_style(&self) -> LineStyle {
        self.line_style.unwrap_or(if self.dashed {
            LineStyle::Dashed
        } else {
            LineStyle::Solid
        })
    }
}

/// `*` matches any number of characters, including slashes.
pub fn matches(pattern: &str, name: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let (p, s) = (pattern.as_bytes(), name.as_bytes());
    let (mut i, mut j, mut star, mut back) = (0, 0, None, 0);
    while j < s.len() {
        if i < p.len() && p[i] == s[j] {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == b'*' {
            star = Some(i);
            i += 1;
            back = j;
        } else if let Some(k) = star {
            back += 1;
            j = back;
            i = k + 1;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == b'*' {
        i += 1;
    }
    i == p.len()
}

/// Resolve a branch name independently of the commit it points to.
pub fn matching_rule<'a>(rules: &'a [Rule], name: &str) -> Option<&'a Rule> {
    rules.iter().find(|rule| matches(&rule.pattern, name))
}

/// Assign the first applicable rule to each first-parent history. Rules are visited in priority
/// order, so a shared commit keeps the style of the highest priority branch.
pub fn assignments(commits: &[Commit], refs: &Refs, rules: &[Rule]) -> HashMap<String, usize> {
    let parents: HashMap<&str, Option<&str>> = commits
        .iter()
        .map(|c| (c.hash.as_str(), c.parents.first().map(String::as_str)))
        .collect();
    let mut result = HashMap::new();
    for (index, rule) in rules.iter().enumerate() {
        let branches = refs
            .local
            .iter()
            .map(|b| (b.name.as_str(), b.target.as_str()))
            .chain(refs.remotes.iter().flat_map(|(remote, bs)| {
                bs.iter().map(move |b| {
                    (
                        b.name
                            .strip_prefix(&format!("{remote}/"))
                            .unwrap_or(&b.name),
                        b.target.as_str(),
                    )
                })
            }));
        for (name, target) in branches.filter(|(name, _)| matches(&rule.pattern, name)) {
            let _ = name;
            let mut current = Some(target);
            while let Some(hash) = current {
                if result.contains_key(hash) {
                    break;
                }
                let Some(parent) = parents.get(hash) else {
                    break;
                };
                result.insert(hash.to_owned(), index);
                current = *parent;
            }
        }
    }
    result
}

pub fn path(repo: &Path) -> Result<PathBuf, String> {
    let raw = git::run(Some(repo), &["rev-parse", "--git-common-dir"])?;
    Ok(git::path_from_output(repo, raw.trim())?
        .join("ramal")
        .join("branch-styles.json"))
}

pub fn load(path: &Path) -> Result<Vec<Rule>, String> {
    match std::fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}
pub fn save(path: &Path, rules: &[Rule]) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid settings path")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec_pretty(rules).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Ordered patterns determine ownership of shared first-parent history in the branch timeline.
pub fn default_priorities() -> Vec<String> {
    [
        "main",
        "master",
        "develop",
        "development",
        "release",
        "release/*",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

pub fn priority(patterns: &[String], name: &str) -> usize {
    patterns
        .iter()
        .position(|pattern| matches(pattern.trim(), name))
        .unwrap_or(patterns.len())
}

pub fn load_priorities(path: &Path) -> Result<Option<Vec<String>>, String> {
    match std::fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save_priorities(path: &Path, priorities: &Option<Vec<String>>) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid settings path")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec_pretty(priorities).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

pub fn priorities_editor(ui: &mut egui::Ui, patterns: &mut Vec<String>) {
    let tr = crate::i18n::tr;
    ui.label(tr("First matching pattern has priority. * matches any text, including /. Unmatched branches come last."));
    let mut remove = None;
    let mut swap = None;
    let count = patterns.len();
    for (i, pattern) in patterns.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{}.", i + 1));
                ui.add(
                    egui::TextEdit::singleline(pattern)
                        .hint_text("main, feature/*")
                        .desired_width(180.0),
                );
                ui.add_enabled_ui(i > 0, |ui| {
                    if crate::icons::small_button(ui, "chevron-up", "Move rule up").clicked() {
                        swap = Some((i, i - 1));
                    }
                });
                ui.add_enabled_ui(i + 1 < count, |ui| {
                    if crate::icons::small_button(ui, "chevron-down", "Move rule down").clicked() {
                        swap = Some((i, i + 1));
                    }
                });
                if crate::icons::small_button(ui, "trash-2", "Remove rule").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        patterns.remove(i);
    }
    if let Some((a, b)) = swap {
        patterns.swap(a, b);
    }
    if ui.button(tr("Add rule")).clicked() {
        patterns.push(String::new());
    }
    if ui.button(tr("Restore default priorities")).clicked() {
        *patterns = default_priorities();
    }
}

pub fn editor(ui: &mut egui::Ui, rules: &mut Vec<Rule>) {
    let tr = crate::i18n::tr;
    ui.label(tr(
        "First matching rule wins. * matches any text, including /.",
    ))
    .on_hover_text(tr("Repository rules take priority over global rules."));
    let mut remove = None;
    let mut swap = None;
    let count = rules.len();
    for (i, rule) in rules.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut rule.pattern)
                        .hint_text("main, feature/*")
                        .desired_width(140.0),
                );
                let mut use_color = rule.color.is_some();
                if ui.checkbox(&mut use_color, tr("Color")).changed() {
                    rule.color = use_color.then_some([230, 57, 53]);
                }
                if let Some(rgb) = &mut rule.color {
                    ui.color_edit_button_srgb(rgb);
                }
                ui.label(tr("Width"));
                ui.add(
                    egui::DragValue::new(&mut rule.width)
                        .range(0.5..=4.0)
                        .speed(0.05)
                        .suffix("×"),
                );
                let mut line_style = rule.line_style();
                egui::ComboBox::from_id_salt("line-style")
                    .width(135.0)
                    .height(300.0)
                    .selected_text(tr(line_style.label()))
                    .show_ui(ui, |ui| {
                        for style in LineStyle::ALL {
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut line_style, style, tr(style.label()));
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(48.0, 16.0),
                                    egui::Sense::hover(),
                                );
                                paint_line(
                                    ui.painter(),
                                    &[rect.left_center(), rect.right_center()],
                                    egui::Stroke::new(1.7, ui.visuals().text_color()),
                                    style,
                                );
                            });
                        }
                    });
                if line_style != rule.line_style() {
                    rule.line_style = Some(line_style);
                    rule.dashed = line_style != LineStyle::Solid;
                }
                ui.add_enabled_ui(i > 0, |ui| {
                    if crate::icons::small_button(ui, "chevron-up", "Move rule up").clicked() {
                        swap = Some((i, i - 1));
                    }
                });
                ui.add_enabled_ui(i + 1 < count, |ui| {
                    if crate::icons::small_button(ui, "chevron-down", "Move rule down").clicked() {
                        swap = Some((i, i + 1));
                    }
                });
                if crate::icons::small_button(ui, "trash-2", "Remove rule").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        rules.remove(i);
    }
    if let Some((a, b)) = swap {
        rules.swap(a, b);
    }
    if ui.button(tr("Add rule")).clicked() {
        rules.push(Rule::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn branch_priorities_order_patterns_and_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let global = default_priorities();
        let local = Some(vec!["feature/*".to_owned(), "main".to_owned()]);
        assert!(priority(&global, "main") < priority(&global, "feature/login"));
        let rules = local.as_deref().unwrap_or(&global);
        assert!(priority(rules, "feature/login") < priority(rules, "main"));
        assert_eq!(priority(rules, "other"), rules.len());
        assert_eq!(priority(&[String::new()], "main"), 1);
        let dir = std::env::temp_dir().join(format!(
            "ramal-priorities-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let path = dir.join("ramal").join("branch-priorities.json");
        assert_eq!(load_priorities(&path)?, None);
        save_priorities(&path, &local)?;
        assert_eq!(load_priorities(&path)?, local);
        save_priorities(&path, &None)?;
        assert_eq!(load_priorities(&path)?, None);
        std::fs::write(&path, b"invalid")?;
        assert!(load_priorities(&path).is_err());
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn line_styles_round_trip_and_old_dashed_rules_keep_their_appearance()
    -> Result<(), Box<dyn std::error::Error>> {
        let old: Rule = serde_json::from_str(r#"{"pattern":"main","dashed":true}"#)?;
        assert_eq!(old.line_style(), LineStyle::Dashed);
        let solid: Rule = serde_json::from_str(r#"{"pattern":"main","dashed":false}"#)?;
        assert_eq!(solid.line_style(), LineStyle::Solid);
        for style in LineStyle::ALL {
            let rule = Rule {
                line_style: Some(style),
                ..Rule::default()
            };
            let loaded: Rule = serde_json::from_str(&serde_json::to_string(&rule)?)?;
            assert_eq!(loaded.line_style(), style);
        }
        let patterns: std::collections::HashSet<Vec<u32>> = LineStyle::ALL
            .iter()
            .skip(1)
            .map(|style| style.lengths().iter().map(|n| n.to_bits()).collect())
            .collect();
        assert_eq!(patterns.len(), 7);
        Ok(())
    }

    #[test]
    fn shared_history_uses_rule_priority_and_remote_names() {
        fn commit(hash: &str, parents: &[&str]) -> Commit {
            Commit {
                hash: hash.into(),
                parents: parents.iter().map(|p| (*p).into()).collect(),
                ..Commit::default()
            }
        }
        fn branch(name: &str, target: &str) -> crate::git::Branch {
            crate::git::Branch {
                name: name.into(),
                target: target.into(),
                is_head: false,
                upstream: String::new(),
                track: String::new(),
            }
        }
        let commits = vec![
            commit("m", &["b", "f"]),
            commit("f", &["a"]),
            commit("b", &["a"]),
            commit("a", &["root"]),
            commit("root", &[]),
        ];
        let refs = Refs {
            local: vec![branch("main", "m")],
            remotes: vec![("origin".into(), vec![branch("origin/feature/login", "f")])],
            ..Refs::default()
        };
        let rules = vec![
            Rule {
                pattern: "main".into(),
                ..Rule::default()
            },
            Rule {
                pattern: "feature/*".into(),
                dashed: true,
                ..Rule::default()
            },
        ];
        // A main-only rule must not colour the feature's separate history.
        let main_only = assignments(&commits, &refs, &rules[..1]);
        assert_eq!(main_only.get("f"), None);
        assert_eq!(main_only.get("a"), Some(&0));
        let styles = assignments(&commits, &refs, &rules);
        assert_eq!(styles.get("m"), Some(&0));
        assert_eq!(styles.get("a"), Some(&0));
        assert_eq!(styles.get("root"), Some(&0));
        assert_eq!(styles.get("f"), Some(&1));
        let styles = assignments(&commits, &refs, &[rules[1].clone(), rules[0].clone()]);
        assert_eq!(styles.get("a"), Some(&0));
        assert_eq!(styles.get("m"), Some(&1));
    }

    #[test]
    fn wildcard() {
        assert!(matches("feature/*", "feature/a/b"));
        assert!(!matches("main", "maint"));
        assert!(!matches("", ""));
    }
    #[test]
    fn persistence() -> Result<(), serde_json::Error> {
        let rules = vec![Rule {
            pattern: "main".into(),
            color: Some([1, 2, 3]),
            width: 2.0,
            dashed: true,
            line_style: None,
        }];
        let encoded = serde_json::to_string(&rules)?;
        assert_eq!(serde_json::from_str::<Vec<Rule>>(&encoded)?, rules);
        Ok(())
    }
}
