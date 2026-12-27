//! Installation and sign-in guidance for the AI providers supported by Ramal.
use egui::Ui;

struct Guide {
    name: &'static str,
    url: &'static str,
    install: Option<&'static str>,
    next: &'static str,
    command: Option<&'static str>,
}

const GUIDES: &[Guide] = &[
    Guide {
        name: "Codex CLI",
        url: "https://learn.chatgpt.com/docs/codex/cli",
        install: Some("npm install -g @openai/codex"),
        next: "Install Node.js for the npm command, then sign in with Codex in a terminal.",
        command: Some("codex login"),
    },
    Guide {
        name: "GitHub Copilot CLI",
        url: "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli",
        install: Some("npm install -g @github/copilot"),
        next: "The npm command requires Node.js 22 or later. Sign in with an account that has Copilot access.",
        command: Some("copilot login"),
    },
    Guide {
        name: "Claude Code CLI",
        url: "https://code.claude.com/docs/en/quickstart",
        install: None,
        next: "Install Claude Code with the official installer, then start claude in a terminal and sign in with /login.",
        command: Some("claude"),
    },
    Guide {
        name: "Ollama",
        url: "https://ollama.com/download",
        install: None,
        next: "Install Ollama for your system, start its server and download the model approved for use.",
        command: Some("ollama serve"),
    },
    Guide {
        name: "Company gateway",
        url: "",
        install: None,
        next: "Ask your administrator for the HTTPS gateway URL, model and session authentication instructions. Configure them in the enterprise policy.",
        command: None,
    },
];

fn command(ui: &mut Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.monospace(text);
        if crate::repo::widgets::secondary_button(ui, "Copy command", true, 0.0).clicked() {
            ui.ctx().copy_text(text.to_owned());
        }
    });
}

pub(crate) fn ui(ui: &mut Ui, wsl: bool) {
    egui::CollapsingHeader::new(crate::i18n::tr("AI setup guide"))
        .id_salt("ai-setup-guide")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(crate::i18n::tr(
                "Run commands in a terminal in the same environment as Ramal. Installation does not change enterprise permissions.",
            ));
            for guide in GUIDES {
                egui::CollapsingHeader::new(crate::i18n::tr(guide.name))
                    .id_salt(guide.name)
                    .default_open(false)
                    .show(ui, |ui| {
                        if let Some(install) = guide.install {
                            ui.label(crate::i18n::tr("Install using npm"));
                            command(ui, install);
                        }
                        ui.label(crate::i18n::tr(guide.next));
                        if let Some(cmd) = guide.command {
                            command(ui, cmd);
                        }
                        if guide.name == "Ollama" {
                            ui.label(crate::i18n::tr(
                                "Download a model with ollama pull followed by its name, then enter that name and the server URL in Ramal.",
                            ));
                        }
                        if !guide.url.is_empty()
                            && ui.button(crate::i18n::tr("Open installation instructions")).clicked()
                            && let Err(error) = crate::desktop_integration::open_url(guide.url, wsl)
                        {
                            ui.colored_label(crate::theme::Tokens::get(ui.ctx()).danger, error.to_string());
                        }
                    });
            }
        });
}
