//! Guided setup for the command-line clients used by the forge integration.
use std::process::{Command, Stdio};

use egui::{Context, Id, Ui};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Checking,
    Installed(String),
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Accounts {
    Checking,
    Listed(Vec<Account>),
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Account {
    host: String,
    user: String,
    active: Option<bool>,
    verified: Option<bool>,
}

/// Read only the identity and status fields, never display raw CLI output.
fn parse_accounts(json: &str) -> Option<Vec<Account>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let hosts = value.get("hosts").unwrap_or(&value);
    let mut accounts = Vec::new();
    let mut add = |entry: &serde_json::Value, host: &str| {
        let text = |keys: &[&str]| {
            keys.iter()
                .find_map(|k| entry.get(*k)?.as_str())
                .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        };
        let Some(user) = text(&["login", "user", "username"]) else {
            return;
        };
        let host = text(&["host", "hostname"]).unwrap_or(host);
        if host.is_empty() || host.len() > 256 || host.chars().any(char::is_control) {
            return;
        }
        let state = entry.get("state").and_then(|v| v.as_str());
        let verified = entry
            .get("verified")
            .and_then(|v| v.as_bool())
            .or_else(|| {
                state.and_then(|s| match s {
                    "success" | "authenticated" => Some(true),
                    "error" | "timeout" | "refresh_expired" => Some(false),
                    _ => None,
                })
            })
            .or_else(|| {
                entry
                    .get("credential_available")
                    .and_then(|v| v.as_bool())
                    .filter(|v| !v)
            });
        accounts.push(Account {
            host: host.to_owned(),
            user: user.to_owned(),
            active: entry.get("active").and_then(|v| v.as_bool()),
            verified,
        });
    };
    if let Some(map) = hosts.as_object() {
        for (host, entries) in map {
            if let Some(entries) = entries.as_array() {
                for entry in entries {
                    add(entry, host);
                }
            } else if entries.is_object() {
                add(entries, host);
            }
        }
    } else if let Some(entries) = hosts.as_array() {
        for entry in entries {
            add(entry, "");
        }
    }
    Some(accounts)
}

/// Older gh versions have no JSON output for auth status.
fn parse_legacy_gh(output: &str) -> Vec<Account> {
    output
        .lines()
        .filter_map(|line| {
            let rest = line.split_once("Logged in to ")?.1;
            let (host, rest) = rest.split_once(' ')?;
            let rest = rest
                .strip_prefix("as ")
                .or_else(|| rest.strip_prefix("account "))?;
            let user = rest.split_whitespace().next()?;
            if host.is_empty() || user.is_empty() || host.len() > 256 || user.len() > 256 {
                return None;
            }
            Some(Account {
                host: host.into(),
                user: user.into(),
                active: Some(true),
                verified: Some(true),
            })
        })
        .collect()
}

fn account_id(program: &str) -> Id {
    Id::new(("forge-cli-accounts", program))
}

fn refresh_accounts(ctx: &Context, program: &'static str) {
    if !crate::enterprise::forge_allowed(program) {
        return;
    }
    let id = account_id(program);
    ctx.data_mut(|d| d.insert_temp(id, Accounts::Checking));
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut cmd = Command::new(program);
        match program {
            "gh" => {
                cmd.args(["auth", "status", "--json", "hosts", "--no-refresh"]);
            }
            "glab" => {
                cmd.args(["auth", "status", "--all", "--output", "json"]);
            }
            "gt" => {
                cmd.args([
                    "auth",
                    "status",
                    "--json",
                    "host,user,active,verified,credential_available",
                    "--verify",
                    "--no-input",
                ]);
            }
            _ => return,
        }
        cmd.stdin(Stdio::null())
            .stderr(Stdio::null())
            .env("GH_PROMPT_DISABLED", "1")
            .env("NO_PROMPT", "1");
        crate::shell_path::apply(&mut cmd);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let state = cmd
            .output()
            .ok()
            .and_then(|out| parse_accounts(&String::from_utf8_lossy(&out.stdout)))
            .or_else(|| {
                if program != "gh" {
                    return None;
                }
                let mut legacy = Command::new("gh");
                legacy
                    .args(["auth", "status"])
                    .stdin(Stdio::null())
                    .env("GH_PROMPT_DISABLED", "1")
                    .env("NO_COLOR", "1");
                crate::shell_path::apply(&mut legacy);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    legacy.creation_flags(0x0800_0000);
                }
                let out = legacy.output().ok()?;
                let mut accounts = parse_legacy_gh(&String::from_utf8_lossy(&out.stdout));
                accounts.extend(parse_legacy_gh(&String::from_utf8_lossy(&out.stderr)));
                (!accounts.is_empty()).then_some(accounts)
            })
            .map(Accounts::Listed)
            .unwrap_or(Accounts::Unavailable);
        ctx.data_mut(|d| d.insert_temp(id, state));
        ctx.request_repaint();
    });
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
    if !crate::enterprise::forge_allowed(program) {
        return;
    }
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
    let tab_id = ui.make_persistent_id("forge-cli-tab");
    let mut selected = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(tab_id))
        .unwrap_or(0)
        .min(CLIS.len() - 1);
    ui.horizontal_wrapped(|ui| {
        for (index, cli) in CLIS.iter().enumerate() {
            if ui.selectable_label(selected == index, cli.name).clicked() {
                selected = index;
            }
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, selected));
    ui.separator();
    if let Some(cli) = CLIS.get(selected) {
        let allowed = crate::enterprise::forge_clis(ui.ctx())
            .is_none_or(|tools| tools.iter().any(|tool| tool == cli.program));
        if !allowed {
            ui.label(crate::i18n::tr(
                "This forge CLI is disabled by the enterprise policy.",
            ));
            return;
        }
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
        let accounts = ui
            .ctx()
            .data(|d| d.get_temp::<Accounts>(account_id(cli.program)));
        if ui
            .add_enabled(
                !matches!(accounts, Some(Accounts::Checking)),
                egui::Button::new(crate::i18n::tr("Check authenticated accounts")),
            )
            .clicked()
        {
            refresh_accounts(ui.ctx(), cli.program);
        }
        match accounts {
            Some(Accounts::Checking) => {
                ui.spinner();
            }
            Some(Accounts::Listed(accounts)) if accounts.is_empty() => {
                ui.label(crate::i18n::tr("No authenticated accounts found."));
            }
            Some(Accounts::Listed(accounts)) => {
                for account in accounts {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(&account.host);
                        ui.label(&account.user);
                        if let Some(active) = account.active {
                            ui.label(crate::i18n::tr(if active {
                                "Active account"
                            } else {
                                "Other account"
                            }));
                        }
                        if let Some(verified) = account.verified {
                            ui.colored_label(
                                if verified {
                                    ui.visuals().text_color()
                                } else {
                                    ui.visuals().error_fg_color
                                },
                                crate::i18n::tr(if verified {
                                    "Authenticated"
                                } else {
                                    "Authentication failed or unverified"
                                }),
                            );
                        }
                    });
                }
            }
            Some(Accounts::Unavailable) => {
                ui.label(crate::i18n::tr(
                    "Could not read authentication status. Check the CLI in a terminal.",
                ));
            }
            None => {}
        }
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
    use super::{debian_family, parse_accounts, parse_legacy_gh};

    #[test]
    fn reads_account_status_without_exposing_credentials() {
        let github = r#"{"hosts":{"github.com":[{"login":"alice","active":true,"state":"success","token":"secret"},{"login":"bob","active":false,"state":"error"}]}}"#;
        let accounts = parse_accounts(github).unwrap_or_default();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].host, "github.com");
        assert_eq!(accounts[0].user, "alice");
        assert_eq!(accounts[0].verified, Some(true));
        assert_eq!(accounts[1].verified, Some(false));
        assert!(!format!("{accounts:?}").contains("secret"));
        let gitea =
            r#"[{"host":"https://git.example","user":"carol","active":true,"verified":false}]"#;
        let accounts = parse_accounts(gitea).unwrap_or_default();
        assert_eq!(accounts[0].user, "carol");
        assert_eq!(accounts[0].verified, Some(false));
        assert!(parse_accounts("not json").is_none());
    }

    #[test]
    fn reads_legacy_github_status_without_token_lines() {
        let accounts =
            parse_legacy_gh("  ✓ Logged in to github.com as alice (keyring)\n  - Token: secret\n");
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].user, "alice");
        assert!(!format!("{accounts:?}").contains("secret"));
    }

    #[test]
    fn recognizes_debian_and_derivatives_without_matching_unrelated_values() {
        assert!(debian_family("ID=ubuntu\nID_LIKE=debian\n"));
        assert!(debian_family("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"));
        assert!(!debian_family("ID=fedora\nNAME=debian\n"));
        assert!(!debian_family("ID=notubuntu\n"));
    }
}
