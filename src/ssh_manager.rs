//! Manage SSH settings in an explicitly selected local or WSL environment.
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::Receiver;

use egui::{RichText, Ui};

use crate::terminal::{ShellSpec, Terminal};
use crate::theme::{self, Tokens};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Environment {
    Local {
        home: PathBuf,
    },
    #[cfg(windows)]
    Wsl {
        distribution: String,
        home: String,
        home_path: PathBuf,
    },
}

impl Environment {
    fn label(&self) -> String {
        match self {
            Self::Local { .. } => crate::i18n::tr("Local system").to_owned(),
            #[cfg(windows)]
            Self::Wsl { distribution, .. } => format!("WSL: {distribution}"),
        }
    }

    fn ssh_dir(&self) -> PathBuf {
        match self {
            Self::Local { home } => home.join(".ssh"),
            #[cfg(windows)]
            Self::Wsl { home_path, .. } => home_path.join(".ssh"),
        }
    }

    fn keygen(&self, name: &str, comment: &str) -> ShellSpec {
        let mut args = Vec::new();
        let (program, path) = match self {
            Self::Local { .. } => (
                "ssh-keygen".to_owned(),
                self.ssh_dir().join(name).to_string_lossy().into_owned(),
            ),
            #[cfg(windows)]
            Self::Wsl {
                distribution, home, ..
            } => {
                args.extend([
                    "--distribution".to_owned(),
                    distribution.clone(),
                    "--exec".to_owned(),
                    "ssh-keygen".to_owned(),
                ]);
                (
                    "wsl.exe".to_owned(),
                    format!("{}/.ssh/{name}", home.trim_end_matches('/')),
                )
            }
        };
        args.extend([
            "-t".to_owned(),
            "ed25519".to_owned(),
            "-f".to_owned(),
            path,
            "-C".to_owned(),
            comment.to_owned(),
        ]);
        ShellSpec {
            label: "ssh-keygen".to_owned(),
            program,
            args,
        }
    }

    fn ensure_ssh_dir(&self) -> Result<(), String> {
        if self.ssh_dir().is_dir() {
            return Ok(());
        }
        match self {
            #[cfg(windows)]
            Self::Wsl {
                distribution, home, ..
            } => {
                let dir = format!("{}/.ssh", home.trim_end_matches('/'));
                wsl_output(&[
                    "--distribution",
                    distribution,
                    "--exec",
                    "mkdir",
                    "-m",
                    "700",
                    "--",
                    &dir,
                ])?;
                Ok(())
            }
            Self::Local { .. } => {
                #[allow(unused_mut)]
                let mut builder = std::fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(self.ssh_dir()).map_err(|e| e.to_string())
            }
        }
    }
}

fn local_environment() -> Option<Environment> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.map(|home| Environment::Local { home: home.into() })
}

/// A key name is a single, portable filename, never a path or an ssh-keygen option.
fn valid_key_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        && !name.ends_with(".pub")
}

fn is_public_key(content: &str) -> bool {
    let mut fields = content.split_whitespace();
    let Some(kind) = fields.next() else {
        return false;
    };
    let Some(data) = fields.next() else {
        return false;
    };
    (kind.starts_with("ssh-") || kind.starts_with("ecdsa-sha2-") || kind.starts_with("sk-"))
        && !data.is_empty()
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

fn public_key_line(content: &str) -> Option<&str> {
    let line = content.lines().next()?.trim();
    is_public_key(line).then_some(line)
}

fn config_contents(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Refuse to overwrite edits made after the config was opened.
fn save_config(path: &Path, original: &Option<Vec<u8>>, content: &str) -> Result<Vec<u8>, String> {
    if config_contents(path)? != *original {
        return Err(
            crate::i18n::tr("SSH config changed on disk. Reload it before saving.").to_owned(),
        );
    }
    if !path.parent().is_some_and(Path::is_dir) {
        return Err(crate::i18n::tr(
            "The .ssh folder does not exist. Create a key first or create the folder yourself.",
        )
        .to_owned());
    }
    std::fs::write(path, content.as_bytes()).map_err(|e| e.to_string())?;
    Ok(content.as_bytes().to_vec())
}

struct ConfigEditor {
    original: Option<Vec<u8>>,
    text: String,
}

pub struct SshManager {
    environments: Vec<Environment>,
    selected: usize,
    discovery: Option<Receiver<Result<Vec<Environment>, String>>>,
    error: Option<String>,
    notice: Option<String>,
    config: Option<ConfigEditor>,
    key_name: String,
    comment: String,
    terminal: Option<Terminal>,
    public_keys: Vec<PathBuf>,
}

impl Default for SshManager {
    fn default() -> Self {
        Self {
            environments: local_environment().into_iter().collect(),
            selected: 0,
            discovery: None,
            error: None,
            notice: None,
            config: None,
            key_name: "id_ed25519".to_owned(),
            comment: String::new(),
            terminal: None,
            public_keys: Vec::new(),
        }
    }
}

#[cfg(windows)]
fn wsl_output(args: &[&str]) -> Result<Vec<u8>, String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("wsl.exe")
        .args(args)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr)
            .trim_matches('\0')
            .trim()
            .to_owned())
    }
}

#[cfg(windows)]
fn wsl_list(data: &[u8]) -> Result<Vec<String>, String> {
    if !data.len().is_multiple_of(2) {
        return Err("Invalid WSL output".into());
    }
    let words: Vec<u16> = data
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect();
    let decoded = String::from_utf16(&words).map_err(|e| e.to_string())?;
    Ok(decoded
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|s| s.trim().trim_matches('\0'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}

#[cfg(windows)]
fn discover_wsl() -> Result<Vec<Environment>, String> {
    let distros = wsl_list(&wsl_output(&["--list", "--quiet"])?)?;
    let mut result = Vec::new();
    for distribution in distros {
        let out = wsl_output(&[
            "--distribution",
            &distribution,
            "--exec",
            "printenv",
            "HOME",
        ])?;
        let home = String::from_utf8(out)
            .map_err(|e| e.to_string())?
            .trim_end_matches(['\r', '\n'])
            .to_owned();
        if !home.starts_with('/')
            || home.contains(['\n', '\r', '\0', '\\'])
            || home.split('/').any(|p| p == "..")
        {
            return Err(format!("Invalid home directory for WSL: {distribution}"));
        }
        let mut home_path = PathBuf::from(format!("\\\\wsl.localhost\\{distribution}"));
        for component in home.split('/').filter(|s| !s.is_empty()) {
            home_path.push(component);
        }
        result.push(Environment::Wsl {
            distribution,
            home,
            home_path,
        });
    }
    Ok(result)
}

impl SshManager {
    pub fn distribution_names(&self) -> Vec<String> {
        self.environments
            .iter()
            .filter_map(|env| match env {
                #[cfg(windows)]
                Environment::Wsl { distribution, .. } => Some(distribution.clone()),
                Environment::Local { .. } => None,
            })
            .collect()
    }
    fn refresh_keys(&mut self) {
        self.public_keys.clear();
        let Some(env) = self.environments.get(self.selected) else {
            return;
        };
        match std::fs::read_dir(env.ssh_dir()) {
            Ok(entries) => {
                self.public_keys = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|ext| ext == "pub") && p.is_file())
                    .collect();
                self.public_keys.sort();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn open_config(&mut self) -> Result<(), String> {
        let env = self
            .environments
            .get(self.selected)
            .ok_or("No SSH environment")?;
        let original = config_contents(&env.ssh_dir().join("config"))?;
        let text =
            String::from_utf8(original.clone().unwrap_or_default()).map_err(|e| e.to_string())?;
        self.config = Some(ConfigEditor { original, text });
        Ok(())
    }

    fn start_keygen(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if !valid_key_name(&self.key_name) {
            return Err(crate::i18n::tr(
                "Use a simple key filename (letters, numbers, dot, underscore or hyphen).",
            )
            .to_owned());
        }
        let env = self
            .environments
            .get(self.selected)
            .ok_or("No SSH environment")?;
        let dir = env.ssh_dir();
        env.ensure_ssh_dir()?;
        if std::fs::symlink_metadata(dir.join(&self.key_name)).is_ok()
            || std::fs::symlink_metadata(dir.join(format!("{}.pub", self.key_name))).is_ok()
        {
            return Err(crate::i18n::tr("A key with this name already exists.").to_owned());
        }
        let spec = env.keygen(&self.key_name, &self.comment);
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        self.terminal = Some(Terminal::spawn(&cwd, &spec, ctx)?);
        Ok(())
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let tr = crate::i18n::tr;
        let t = Tokens::get(ui.ctx());
        ui.add_space(12.0);
        ui.label(
            RichText::new(tr("SSH MANAGEMENT"))
                .font(theme::semibold(10.5))
                .color(t.text_faint),
        );
        ui.label(tr(
            "Manage SSH keys and config for the selected environment.",
        ));
        if let Some(rx) = &self.discovery
            && let Ok(result) = rx.try_recv()
        {
            self.discovery = None;
            match result {
                Ok(mut envs) => {
                    self.environments.truncate(1);
                    self.environments.append(&mut envs);
                    self.selected = 0;
                    self.config = None;
                    self.refresh_keys();
                    self.notice = Some(tr("SSH environments refreshed.").to_owned());
                }
                Err(e) => self.error = Some(e),
            }
        }
        ui.horizontal(|ui| {
            let label = self
                .environments
                .get(self.selected)
                .map(Environment::label)
                .unwrap_or_default();
            let before = self.selected;
            ui.add_enabled_ui(self.terminal.is_none() && self.config.is_none(), |ui| {
                egui::ComboBox::from_id_salt("ssh-environment")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (i, env) in self.environments.iter().enumerate() {
                            ui.selectable_value(&mut self.selected, i, env.label());
                        }
                    });
            });
            if before != self.selected {
                self.config = None;
                self.error = None;
                self.notice = None;
                self.refresh_keys();
            }
            #[cfg(windows)]
            if ui
                .add_enabled(
                    self.discovery.is_none() && self.terminal.is_none() && self.config.is_none(),
                    egui::Button::new(tr("Find WSL distributions")),
                )
                .clicked()
            {
                let (tx, rx) = mpsc::channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(discover_wsl());
                    ctx.request_repaint();
                });
                self.discovery = Some(rx);
            }
        });
        if self.discovery.is_some() {
            ui.spinner();
        }
        if let Some(env) = self.environments.get(self.selected) {
            ui.small(env.ssh_dir().display().to_string());
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Refresh public keys")).clicked() {
                self.error = None;
                self.refresh_keys();
            }
            if ui
                .add_enabled(
                    self.config.is_none(),
                    egui::Button::new(tr("Edit SSH config")),
                )
                .clicked()
            {
                self.error = self.open_config().err();
            }
        });
        for path in &self.public_keys {
            ui.horizontal(|ui| {
                ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                if ui.button(tr("Copy public key")).clicked() {
                    match std::fs::read_to_string(path) {
                        Ok(key) => match public_key_line(&key) {
                            Some(line) => {
                                ui.ctx().copy_text(line.to_owned());
                                self.error = None;
                                self.notice = Some(tr("Public key copied.").to_owned());
                            }
                            None => {
                                self.error =
                                    Some(tr("This file is not an OpenSSH public key.").to_owned())
                            }
                        },
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(tr("Key filename"));
            ui.add(egui::TextEdit::singleline(&mut self.key_name).desired_width(140.0));
            ui.label(tr("Comment"));
            ui.add(egui::TextEdit::singleline(&mut self.comment).desired_width(160.0));
        });
        if ui
            .add_enabled(
                self.terminal.is_none(),
                egui::Button::new(tr("Create Ed25519 key")),
            )
            .clicked()
        {
            self.error = self.start_keygen(ui.ctx()).err();
        }
        if let Some(terminal) = &mut self.terminal {
            ui.label(tr("Click the terminal and enter a passphrase when asked. ssh-keygen creates the key in this environment."));
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 220.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| terminal.ui(ui),
            );
            if terminal.has_exited() {
                ui.label(tr(
                    "Key generation process ended. Refresh public keys to inspect the result.",
                ));
            }
            if ui.button(tr("Close key terminal")).clicked() {
                self.terminal = None;
                self.refresh_keys();
            }
        }
        let mut close_config = false;
        if let Some(editor) = &mut self.config {
            ui.label(tr("SSH config"));
            ui.add(
                egui::TextEdit::multiline(&mut editor.text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY)
                    .desired_rows(12),
            );
            ui.horizontal(|ui| {
                if ui.button(tr("Save SSH config")).clicked() {
                    let env = &self.environments[self.selected];
                    let path = env.ssh_dir().join("config");
                    match env
                        .ensure_ssh_dir()
                        .and_then(|_| save_config(&path, &editor.original, &editor.text))
                    {
                        Ok(bytes) => {
                            editor.original = Some(bytes);
                            self.error = None;
                            self.notice = Some(tr("SSH config saved.").to_owned());
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                let dirty =
                    editor.original.as_deref().unwrap_or_default() != editor.text.as_bytes();
                let close_label = if dirty {
                    "Discard SSH config changes"
                } else {
                    "Close SSH config"
                };
                if ui.button(tr(close_label)).clicked() {
                    close_config = true;
                }
            });
        }
        if close_config {
            self.config = None;
        }
        if let Some(error) = &self.error {
            ui.colored_label(t.danger, error);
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
    fn key_names_cannot_escape_the_ssh_directory() {
        for name in ["id_ed25519", "work-key.2026", "key1"] {
            assert!(valid_key_name(name));
        }
        for name in ["", ".", "../id", "a/b", "a\\b", "-x", ".hidden", "id.pub"] {
            assert!(!valid_key_name(name));
        }
    }

    #[test]
    fn copying_public_keys_rejects_private_key_contents() {
        assert!(is_public_key(
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA comment"
        ));
        assert!(is_public_key(
            "sk-ssh-ed25519@openssh.com AAAAC3NzaC1lZDI1NTE5AAAA"
        ));
        assert!(!is_public_key(
            "-----BEGIN OPENSSH PRIVATE KEY-----\nsecret\n-----END OPENSSH PRIVATE KEY-----"
        ));
        assert!(!is_public_key("ssh-ed25519"));
        assert_eq!(
            public_key_line(
                "ssh-ed25519 AAAA comment\n-----BEGIN OPENSSH PRIVATE KEY-----\nsecret"
            ),
            Some("ssh-ed25519 AAAA comment")
        );
    }

    #[test]
    fn keygen_uses_interactive_passphrase_input() {
        let env = Environment::Local {
            home: PathBuf::from("example-home"),
        };
        let spec = env.keygen("id_work", "work@example.com");
        assert_eq!(spec.program, "ssh-keygen");
        assert!(spec.args.contains(&"ed25519".to_owned()));
        assert!(!spec.args.iter().any(|arg| arg == "-N" || arg == "-P"));
    }

    #[test]
    fn config_save_detects_external_changes() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("ramal-ssh-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("config");
        let saved = save_config(&path, &None, "Host example\n")?;
        assert_eq!(config_contents(&path)?, Some(saved.clone()));
        std::fs::write(&path, "external edit\n")?;
        assert!(save_config(&path, &Some(saved), "replacement\n").is_err());
        assert_eq!(std::fs::read_to_string(&path)?, "external edit\n");
        std::fs::remove_file(path)?;
        std::fs::remove_dir(dir)?;
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn parses_wsl_utf16_distribution_names() -> Result<(), String> {
        let bytes: Vec<u8> = "Ubuntu\r\nDebian\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(wsl_list(&bytes)?, ["Ubuntu", "Debian"]);
        assert!(wsl_list(&[1]).is_err());
        Ok(())
    }
}
