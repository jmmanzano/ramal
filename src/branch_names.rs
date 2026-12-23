//! Configurable names for branches created by Ramal.

pub fn defaults() -> Vec<String> {
    [
        "feature/", "fix/", "hotfix/", "release/", "chore/", "docs/", "main", "develop",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

pub fn valid_rule(rule: &str) -> bool {
    let name = rule.strip_suffix('/').unwrap_or(rule);
    !name.is_empty()
        && rule != "HEAD"
        && !name.starts_with('-')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

pub fn valid_name(rule: &str, suffix: &str) -> bool {
    valid_rule(rule)
        && if rule.ends_with('/') {
            !suffix.is_empty()
                && !suffix.starts_with('-')
                && suffix
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        } else {
            suffix.is_empty()
        }
}

pub fn editor(ui: &mut egui::Ui, rules: &mut Vec<String>) {
    let tr = crate::i18n::tr;
    ui.label(tr("Use exact names such as main or prefixes ending in / such as feature/. Letters, numbers and hyphens are allowed."));
    let mut remove = None;
    for (i, rule) in rules.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.text_edit_singleline(rule);
                if !valid_rule(rule) {
                    ui.colored_label(
                        crate::theme::Tokens::get(ui.ctx()).warning,
                        tr("Invalid branch rule"),
                    );
                }
                if crate::icons::small_button(ui, "trash-2", "Remove rule").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        rules.remove(i);
    }
    if ui.button(tr("Add rule")).clicked() {
        rules.push(String::new());
    }
    if ui.button(tr("Restore default branch names")).clicked() {
        *rules = defaults();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_exact_names_and_prefixed_names() {
        assert!(valid_name("main", ""));
        assert!(valid_name("feature/", "ABC-123"));
        for name in ["", "-abc", "abc_def", "a/b", "a.b", "é"] {
            assert!(!valid_name("feature/", name));
        }
        assert!(!valid_name("-bad/", "a"));
        assert!(!valid_name("main", "other"));
        assert!(!valid_rule("HEAD"));
    }
}
