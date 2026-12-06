//! Interface language and translations. Untranslated keys fall back to English.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    SpanishSpain,
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    LANGUAGE.store(
        u8::from(language == Language::SpanishSpain),
        Ordering::Relaxed,
    );
}

pub fn is_spanish() -> bool {
    LANGUAGE.load(Ordering::Relaxed) == 1
}

pub fn tr(text: &str) -> &str {
    if is_spanish() { spanish(text) } else { text }
}

/// Translate a message template and substitute named values without interpreting their contents.
pub fn message(template: &str, values: &[(&str, &str)]) -> String {
    render_template(tr(template), values)
}

fn render_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut result = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        result.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            result.push_str(&rest[open..]);
            return result;
        };
        let name = &after[..close];
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            result.push_str(value);
        } else {
            result.push('{');
            result.push_str(name);
            result.push('}');
        }
        rest = &after[close + 1..];
    }
    result.push_str(rest);
    result
}

/// Format a relative time for display, keeping Git data independent of the UI language.
pub fn relative_time(time: i64, now: i64) -> String {
    if !is_spanish() {
        return crate::git::relative_time(time, now);
    }
    let secs = (now - time).max(0);
    let (n, singular, plural) = match secs {
        0..60 => return "ahora mismo".to_owned(),
        60..3_600 => (secs / 60, "minuto", "minutos"),
        3_600..86_400 => (secs / 3_600, "hora", "horas"),
        86_400..604_800 => (secs / 86_400, "día", "días"),
        604_800..2_629_800 => (secs / 604_800, "semana", "semanas"),
        2_629_800..31_557_600 => (secs / 2_629_800, "mes", "meses"),
        _ => (secs / 31_557_600, "año", "años"),
    };
    format!("hace {n} {}", if n == 1 { singular } else { plural })
}

fn spanish(text: &str) -> &str {
    static CATALOG: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let catalog = CATALOG.get_or_init(|| {
        include_str!("i18n/es-ES.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect()
    });
    catalog.get(text).copied().unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_no_missing_or_duplicate_entries() -> Result<(), &'static str> {
        let mut keys = std::collections::HashSet::new();
        for line in include_str!("i18n/es-ES.tsv").lines() {
            let (key, value) = line.split_once('\t').ok_or("missing tab")?;
            assert!(!key.is_empty() && !value.is_empty());
            assert!(keys.insert(key), "duplicate translation: {key}");
        }
        Ok(())
    }

    #[test]
    fn translated_templates_preserve_all_placeholders() -> Result<(), &'static str> {
        fn placeholders(text: &str) -> std::collections::BTreeSet<&str> {
            text.split('{')
                .skip(1)
                .filter_map(|part| part.split_once('}').map(|(key, _)| key))
                .collect()
        }
        for line in include_str!("i18n/es-ES.tsv").lines() {
            let (source, translated) = line.split_once('\t').ok_or("missing tab")?;
            assert_eq!(placeholders(source), placeholders(translated), "{source}");
        }
        Ok(())
    }

    #[test]
    fn message_templates_keep_user_values_and_fallbacks() {
        let template = spanish("Push to {remote}");
        assert_eq!(
            render_template(template, &[("remote", "origin")]),
            "Push a origin"
        );
        assert_eq!(
            render_template(spanish("Create {noun}…"), &[("noun", "Pull Request")]),
            "Crear Pull Request…"
        );
        assert_eq!(
            render_template(
                "{branch} to {target}",
                &[("branch", "{target}"), ("target", "main")]
            ),
            "{target} to main"
        );
        assert_eq!(render_template("{unknown}", &[]), "{unknown}");
    }

    #[test]
    fn translations_preserve_git_terms_and_fall_back() {
        assert_eq!(spanish("Changed files"), "Archivos modificados");
        assert_eq!(spanish("Revert commit"), "Revertir commit");
        assert_eq!(spanish("unknown text"), "unknown text");
    }

    #[test]
    fn language_setting_round_trips_and_old_settings_default_to_english()
    -> Result<(), serde_json::Error> {
        let old: crate::settings::Settings = serde_json::from_str("{}")?;
        assert_eq!(old.language, Language::English);
        let settings = crate::settings::Settings {
            language: Language::SpanishSpain,
            ..old
        };
        let encoded = serde_json::to_string(&settings)?;
        let decoded: crate::settings::Settings = serde_json::from_str(&encoded)?;
        assert_eq!(decoded.language, Language::SpanishSpain);
        Ok(())
    }
}
