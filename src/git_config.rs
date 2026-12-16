//! Editing the local Git installation's global configuration without invoking an external editor.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

fn choose_path(
    global: Option<PathBuf>,
    home: Option<PathBuf>,
    xdg: Option<PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(path) = global {
        return Ok(path);
    }
    let home =
        home.ok_or_else(|| crate::i18n::tr("Could not find the home directory").to_owned())?;
    let traditional = home.join(".gitconfig");
    let xdg = xdg
        .unwrap_or_else(|| home.join(".config"))
        .join("git")
        .join("config");
    Ok(if traditional.exists() || !xdg.exists() {
        traditional
    } else {
        xdg
    })
}

fn global_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").or_else(|| {
        if cfg!(windows) {
            std::env::var_os("USERPROFILE")
        } else {
            None
        }
    });
    choose_path(
        std::env::var_os("GIT_CONFIG_GLOBAL").map(PathBuf::from),
        home.map(PathBuf::from),
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
    )
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn save(path: &Path, original: &Option<Vec<u8>>, text: &str) -> Result<Vec<u8>, String> {
    crate::git::validate_config(text)?;
    if read(path)? != *original {
        return Err(crate::i18n::tr(
            "Git config changed on disk. Close and reopen it before saving.",
        )
        .to_owned());
    }
    std::fs::write(path, text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(text.as_bytes().to_vec())
}

struct Document {
    path: PathBuf,
    original: Option<Vec<u8>>,
    text: String,
}
enum ResultMessage {
    Loaded(Result<Document, String>),
    Saved(Result<(Vec<u8>, String), String>),
}

#[derive(Default)]
pub struct Editor {
    document: Option<Document>,
    pending: Option<Receiver<ResultMessage>>,
    error: Option<String>,
    notice: Option<String>,
}

impl Editor {
    fn launch(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> ResultMessage + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        if let Some(result) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.pending = None;
            match result {
                ResultMessage::Loaded(Ok(document)) => {
                    self.document = Some(document);
                    self.error = None;
                }
                ResultMessage::Loaded(Err(error)) | ResultMessage::Saved(Err(error)) => {
                    self.error = Some(error)
                }
                ResultMessage::Saved(Ok((bytes, saved_text))) => {
                    if let Some(document) = &mut self.document {
                        document.original = Some(bytes);
                    }
                    self.error = None;
                    self.notice = Some(
                        if self
                            .document
                            .as_ref()
                            .is_some_and(|doc| doc.text != saved_text)
                        {
                            tr("Git config saved; newer edits are not saved.")
                        } else {
                            tr("Git config saved.")
                        }
                        .to_owned(),
                    );
                }
            }
        }
        ui.label(tr("Edit the global Git configuration for the local system. Included files and WSL configurations are not edited."));
        if self.document.is_none() {
            if ui
                .add_enabled(
                    self.pending.is_none(),
                    egui::Button::new(tr("Edit global Git config")),
                )
                .clicked()
            {
                self.error = None;
                self.notice = None;
                self.launch(ui.ctx(), || {
                    ResultMessage::Loaded((|| {
                        let path = global_path()?;
                        let original = read(&path)?;
                        let text = String::from_utf8(original.clone().unwrap_or_default())
                            .map_err(|e| e.to_string())?;
                        Ok(Document {
                            path,
                            original,
                            text,
                        })
                    })())
                });
            }
        } else if let Some(document) = &mut self.document {
            ui.label(crate::i18n::message(
                "Global Git config: {path}",
                &[("path", &document.path.display().to_string())],
            ));
            ui.add(
                egui::TextEdit::multiline(&mut document.text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY)
                    .desired_rows(12),
            );
            let dirty =
                document.original.as_deref().unwrap_or_default() != document.text.as_bytes();
            let mut action = 0;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.pending.is_none() && dirty,
                        egui::Button::new(tr("Save global Git config")),
                    )
                    .clicked()
                {
                    action = 1;
                }
                if ui
                    .add_enabled(
                        self.pending.is_none(),
                        egui::Button::new(tr(if dirty {
                            "Discard Git config changes"
                        } else {
                            "Close Git config"
                        })),
                    )
                    .clicked()
                {
                    action = 2;
                }
            });
            if action == 1 {
                let path = document.path.clone();
                let original = document.original.clone();
                let text = document.text.clone();
                self.notice = None;
                self.error = None;
                self.launch(ui.ctx(), move || {
                    ResultMessage::Saved(save(&path, &original, &text).map(|bytes| (bytes, text)))
                });
            } else if action == 2 {
                self.document = None;
                self.error = None;
                self.notice = None;
            }
        }
        if self.pending.is_some() {
            ui.label(tr("Working…"));
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::Tokens::get(ui.ctx()).danger, error);
        }
        if let Some(notice) = &self.notice {
            ui.label(notice);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_git_global_file_and_protect_external_edits() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = std::env::temp_dir().join(format!(
            "ramal-git-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("xdg/git"))?;
        let xdg = root.join("xdg");
        let home = root.join("home");
        std::fs::create_dir_all(&home)?;
        let xdg_file = xdg.join("git/config");
        std::fs::write(&xdg_file, "[user]\n name = A\n")?;
        assert_eq!(
            choose_path(None, Some(home.clone()), Some(xdg.clone()))?,
            xdg_file
        );
        let path = home.join(".gitconfig");
        assert_eq!(choose_path(Some(path.clone()), None, None)?, path);
        let original = None;
        assert!(save(&path, &original, "[broken\n").is_err());
        assert!(!path.exists());
        let saved = save(&path, &original, "# test\n[user]\n name = A\n")?;
        assert_eq!(read(&path)?, Some(saved.clone()));
        std::fs::write(&path, "[user]\n name = B\n")?;
        assert!(save(&path, &Some(saved), "[user]\n name = C\n").is_err());
        assert!(std::fs::read_to_string(&path)?.contains("name = B"));
        assert_eq!(choose_path(None, Some(home), Some(xdg))?, path);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
