//! Guided setup for the command-line clients used by the forge integration.
use std::process::{Command, Stdio};

use egui::{Context, Id, Ui};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Checking,
    Installed(String),
    Unavailable,
}

struct Cli {
    name: &'static str,
    program: &'static str,
    docs: &'static str,
    login: &'static str,
    brew: &'static str,
    windows: Option<&'static str>,
}

const CLIS: [Cli; 3] = [
    Cli {
        name: "GitHub CLI (gh)",
        program: "gh",
        docs: "https://github.com/cli/cli#installation",
        login: "gh auth login",
        brew: "brew install gh",
        windows: Some("winget install --id GitHub.cli --exact"),
    },
    Cli {
        name: "GitLab CLI (glab)",
        program: "glab",
        docs: "https://docs.gitlab.com/cli/",
        login: "glab auth login",
        brew: "brew install glab",
        windows: Some("winget install --id glab.glab --exact"),
    },
    Cli {
        name: "Gitea CLI (gt)",
        program: "gt",
        docs: "https://docs.gitea.com/cli/installation/",
        login: "gt auth login",
        brew: "brew install gitea-cli",
        windows: None,
    },
];

fn status_id(program: &str) -> Id {
    Id::new(("forge-cli-status", program))
}

fn refresh(ctx: &Context, program: &'static str) {
    let id = status_id(program);
    ctx.data_mut(|d| d.insert_temp(id, Status::Checking));
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut cmd = Command::new(program);
        cmd.arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        crate::shell_path::apply(&mut cmd);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let status = match cmd.output() {
            Ok(out) if out.status.success() => {
                let output = String::from_utf8_lossy(&out.stdout);
                Status::Installed(
                    output
                        .lines()
                        .next()
                        .unwrap_or(program)
                        .chars()
                        .take(120)
                        .collect(),
                )
            }
            _ => Status::Unavailable,
        };
        ctx.data_mut(|d| d.insert_temp(id, status));
        ctx.request_repaint();
    });
}

fn debian_family(os_release: &str) -> bool {
    os_release
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| matches!(*key, "ID" | "ID_LIKE"))
        .flat_map(|(_, value)| value.trim().trim_matches('"').split_whitespace())
        .any(|id| matches!(id, "debian" | "ubuntu"))
}

fn command(ui: &mut Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.monospace(text);
        if ui.button(crate::i18n::tr("Copy command")).clicked() {
            ui.ctx().copy_text(text.to_owned());
        }
    });
}

pub(crate) fn ui(ui: &mut Ui, wsl: bool) {
    ui.label(crate::i18n::tr("Install and sign in to the CLI for your hosting service. Run these commands in a terminal in the same environment as Ramal."));
    ui.label(crate::i18n::tr("On Windows using WSL repositories, these CLIs run on Windows; when Ramal runs inside WSL, install them in that Linux distribution."));
    for cli in &CLIS {
        ui.separator();
        ui.strong(cli.name);
        let id = status_id(cli.program);
        let state = ui.ctx().data(|d| d.get_temp::<Status>(id));
        if state.is_none() {
            refresh(ui.ctx(), cli.program);
        }
        ui.horizontal_wrapped(|ui| {
            match state {
                None | Some(Status::Checking) => {
                    ui.spinner();
                    ui.label(crate::i18n::tr("Checking availability…"));
                }
                Some(Status::Installed(version)) => {
                    ui.label(format!("{}: {version}", crate::i18n::tr("Available")));
                }
                Some(Status::Unavailable) => {
                    ui.label(crate::i18n::tr("Not found or could not run"));
                }
            }
            if ui.button(crate::i18n::tr("Check again")).clicked() {
                refresh(ui.ctx(), cli.program);
            }
        });
        ui.label(crate::i18n::tr(
            "1. Install the CLI using the instructions for your system:",
        ));
        if cfg!(windows) {
            if let Some(cmd) = cli.windows {
                command(ui, cmd);
            } else {
                ui.label(crate::i18n::tr(
                    "Use the official installation instructions for Windows.",
                ));
            }
        } else if cfg!(target_os = "macos") {
            command(ui, cli.brew);
            ui.label(crate::i18n::tr("Homebrew is required for this command; the official instructions list other installation methods."));
        } else {
            let debian = std::fs::read_to_string("/etc/os-release")
                .is_ok_and(|release| debian_family(&release));
            if debian && matches!(cli.program, "gh" | "glab") {
                ui.label(crate::i18n::tr(
                    "On Debian or Ubuntu, if the package is available in your repositories:",
                ));
                command(
                    ui,
                    if cli.program == "gh" {
                        "sudo apt install gh"
                    } else {
                        "sudo apt install glab"
                    },
                );
                ui.label(crate::i18n::tr("Distribution packages may be older; check the official instructions for other options."));
            } else if cli.program == "gt" {
                ui.label(crate::i18n::tr("Download the appropriate Linux package from the official Gitea instructions and install it with your package manager."));
            } else {
                ui.label(crate::i18n::tr(
                    "Use the official instructions for your Linux distribution.",
                ));
            }
        }
        if ui
            .button(crate::i18n::tr("Open installation instructions"))
            .clicked()
            && let Err(error) = crate::desktop_integration::open_url(cli.docs, wsl)
        {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    Id::new(("forge-cli-open-error", cli.program)),
                    error.to_string(),
                )
            });
        }
        if let Some(error) = ui
            .ctx()
            .data(|d| d.get_temp::<String>(Id::new(("forge-cli-open-error", cli.program))))
        {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.label(crate::i18n::tr("2. Sign in interactively in the terminal:"));
        command(ui, cli.login);
        if cli.program == "gt" {
            ui.label(crate::i18n::tr("Gitea CLI requires Gitea 28 or later."));
        }
    }
    ui.separator();
    ui.label(crate::i18n::tr("3. Check again after installation. If Ramal cannot find the CLI after PATH changes, restart Ramal."));
}

#[cfg(test)]
mod tests {
    use super::debian_family;

    #[test]
    fn recognizes_debian_and_derivatives_without_matching_unrelated_values() {
        assert!(debian_family("ID=ubuntu\nID_LIKE=debian\n"));
        assert!(debian_family("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"));
        assert!(!debian_family("ID=fedora\nNAME=debian\n"));
        assert!(!debian_family("ID=notubuntu\n"));
    }
}
