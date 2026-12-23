//! Templates for opening issue keys found in branch names.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Browser {
    #[default]
    Default,
    Edge,
    Chrome,
    Custom,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub url: String,
    pub browser: Browser,
    pub custom_browser: String,
    pub is_default: bool,
}

/// Internal representation of an explicit repository-level opt-out.
pub const DISABLED: &str = "\0disabled";

pub fn effective<'a>(
    templates: &'a [Template],
    selection: &Option<String>,
) -> Option<&'a Template> {
    match selection.as_deref() {
        None => templates.iter().find(|t| t.is_default),
        Some(DISABLED) => None,
        Some(id) => templates.iter().find(|t| t.id == id),
    }
}

fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{time}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Extract a Jira-style key without including surrounding branch-name text.
pub fn task_key(branch: &str) -> Option<&str> {
    let bytes = branch.as_bytes();
    for start in 0..bytes.len() {
        if !bytes[start].is_ascii_uppercase()
            || (start > 0 && bytes[start - 1].is_ascii_alphanumeric())
        {
            continue;
        }
        let mut end = start + 1;
        while end < bytes.len() && (bytes[end].is_ascii_uppercase() || bytes[end].is_ascii_digit())
        {
            end += 1;
        }
        if end == bytes.len() || bytes[end] != b'-' {
            continue;
        }
        end += 1;
        let digits = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end > digits && (end == bytes.len() || !bytes[end].is_ascii_alphanumeric()) {
            return branch.get(start..end);
        }
    }
    None
}

pub fn url(template: &Template, branch: &str) -> Result<String, String> {
    let key = task_key(branch)
        .ok_or_else(|| crate::i18n::tr("No task key found in this branch").to_owned())?;
    let url = template.url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) || !url.contains("{task}") {
        return Err(crate::i18n::tr(
            "The URL must start with http:// or https:// and contain {task}.",
        )
        .to_owned());
    }
    Ok(url.replace("{task}", key))
}

pub fn repo_path(styles_path: &Path) -> PathBuf {
    styles_path.with_file_name("task-link.json")
}

pub fn load(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(data) => serde_json::from_slice::<Option<String>>(&data)
            .map(|id| Some(id.unwrap_or_else(|| DISABLED.to_owned())))
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save(path: &Path, id: &Option<String>) -> Result<(), String> {
    if id.is_none() {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    let parent = path.parent().ok_or("Invalid settings path")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let stored = id.as_ref().filter(|id| id.as_str() != DISABLED);
    let data = serde_json::to_vec_pretty(&stored).map_err(|e| e.to_string())?;
    std::fs::write(path, data).map_err(|e| e.to_string())
}

pub fn browser_label(browser: &Browser) -> &'static str {
    match browser {
        Browser::Default => "Default browser",
        Browser::Edge => "Microsoft Edge",
        Browser::Chrome => "Google Chrome",
        Browser::Custom => "Custom browser",
    }
}

pub fn editor(ui: &mut egui::Ui, templates: &mut Vec<Template>) {
    let tr = crate::i18n::tr;
    ui.label(tr(
        "Use {task} in an HTTP(S) URL, for example https://company.atlassian.net/browse/{task}.",
    ));
    let mut remove = None;
    let mut make_default = None;
    for (i, template) in templates.iter_mut().enumerate() {
        ui.push_id(&template.id, |ui| {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("Name"));
                    ui.add(egui::TextEdit::singleline(&mut template.name).desired_width(160.0));
                    if ui.button(tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
                if ui
                    .checkbox(&mut template.is_default, tr("Default for repositories"))
                    .changed()
                    && template.is_default
                {
                    make_default = Some(i);
                }
                ui.horizontal(|ui| {
                    ui.label(tr("URL template"));
                    ui.add(
                        egui::TextEdit::singleline(&mut template.url)
                            .desired_width(380.0)
                            .hint_text("https://company.atlassian.net/browse/{task}"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Browser"));
                    egui::ComboBox::from_id_salt("browser")
                        .selected_text(tr(browser_label(&template.browser)))
                        .show_ui(ui, |ui| {
                            for browser in [
                                Browser::Default,
                                Browser::Edge,
                                Browser::Chrome,
                                Browser::Custom,
                            ] {
                                let label = tr(browser_label(&browser));
                                ui.selectable_value(&mut template.browser, browser, label);
                            }
                        });
                    if template.browser == Browser::Custom {
                        ui.add(
                            egui::TextEdit::singleline(&mut template.custom_browser)
                                .desired_width(230.0)
                                .hint_text(tr("Browser executable path")),
                        );
                    }
                });
            });
        });
    }
    if let Some(selected) = make_default {
        for (i, template) in templates.iter_mut().enumerate() {
            template.is_default = i == selected;
        }
    }
    if let Some(i) = remove {
        templates.remove(i);
    }
    if ui.button(tr("Add task template")).clicked() {
        templates.push(Template {
            id: new_id(),
            ..Default::default()
        });
    }
}

pub fn open(url: &str, browser: &Browser, custom: &str, wsl: bool) -> Result<(), String> {
    if *browser == Browser::Default {
        return crate::desktop_integration::open_url(url, wsl).map_err(|e| e.to_string());
    }
    if *browser == Browser::Custom {
        if custom.trim().is_empty() {
            return Err(crate::i18n::tr("Choose a browser executable.").to_owned());
        }
        return open::with_detached(url, custom.trim()).map_err(|e| e.to_string());
    }
    #[cfg(target_os = "windows")]
    {
        let relative = if *browser == Browser::Edge {
            "Microsoft/Edge/Application/msedge.exe"
        } else {
            "Google/Chrome/Application/chrome.exe"
        };
        for root in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(root) {
                let path = PathBuf::from(root).join(relative);
                if path.is_file() {
                    return open::with_detached(url, path.to_string_lossy().into_owned())
                        .map_err(|e| e.to_string());
                }
            }
        }
        let executable = if *browser == Browser::Edge {
            "msedge.exe"
        } else {
            "chrome.exe"
        };
        open::with_detached(url, executable).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let app = if *browser == Browser::Edge {
            "Microsoft Edge"
        } else {
            "Google Chrome"
        };
        std::process::Command::new("open")
            .args(["-a", app, url])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let executable = if *browser == Browser::Edge {
            "microsoft-edge"
        } else {
            "google-chrome"
        };
        open::with_detached(url, executable).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_complete_issue_keys_in_branch_names() {
        assert_eq!(task_key("feature/NPH-12536-description"), Some("NPH-12536"));
        assert_eq!(task_key("origin/bugfix/A1-42"), Some("A1-42"));
        assert_eq!(task_key("feature/no-ticket"), None);
        assert_eq!(task_key("feature/NPH-12abc"), None);
        assert_eq!(task_key("feature/xNPH-123"), None);
        assert_eq!(task_key("feature/á/NPH-7"), Some("NPH-7"));
    }

    #[test]
    fn expands_only_valid_http_templates() {
        let mut t = Template {
            url: "https://example.com/browse/{task}?id={task}".into(),
            ..Default::default()
        };
        assert_eq!(
            url(&t, "feature/NPH-12536").as_deref(),
            Ok("https://example.com/browse/NPH-12536?id=NPH-12536")
        );
        t.url = "file:///{task}".into();
        assert!(url(&t, "NPH-1").is_err());
        t.url = "https://example.com/".into();
        assert!(url(&t, "NPH-1").is_err());
    }

    #[test]
    fn repository_template_selection_round_trips() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("ramal-task-link-{}", new_id()));
        let path = dir.join("task-link.json");
        assert_eq!(load(&path)?, None);
        let id = Some("template-1".to_owned());
        save(&path, &id)?;
        assert_eq!(load(&path)?, id);
        let disabled = Some(DISABLED.to_owned());
        save(&path, &disabled)?;
        assert_eq!(load(&path)?, disabled);
        save(&path, &None)?;
        assert_eq!(load(&path)?, None);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn repository_selection_inherits_live_default_or_overrides_it() {
        let templates = vec![
            Template {
                id: "one".into(),
                is_default: true,
                ..Default::default()
            },
            Template {
                id: "two".into(),
                ..Default::default()
            },
        ];
        assert_eq!(
            effective(&templates, &None).map(|t| t.id.as_str()),
            Some("one")
        );
        assert_eq!(
            effective(&templates, &Some("two".into())).map(|t| t.id.as_str()),
            Some("two")
        );
        assert!(effective(&templates, &Some(DISABLED.into())).is_none());
        assert!(effective(&templates, &Some("deleted".into())).is_none());
        let old: Template = serde_json::from_str("{\"id\":\"old\"}").unwrap_or_default();
        assert!(!old.is_default);
    }
}
