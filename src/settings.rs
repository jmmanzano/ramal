//! User settings: stored with the app state, readable from anywhere through the egui context.

use egui::{RichText, Ui};
use serde::{Deserialize, Serialize};

use crate::code_theme::SyntaxStyle;
use crate::repo::widgets::{SliderUnit, slider};
use crate::theme::{self, Tokens};
use crate::vscode;

fn permission_status(ui: &mut Ui, allowed: bool, t: &Tokens) {
    let color = if allowed { t.success } else { t.danger };
    ui.horizontal(|ui| {
        crate::icons::inline(ui, if allowed { "check" } else { "x" }, 16.0, color);
        ui.colored_label(
            color,
            crate::i18n::tr(if allowed { "Allowed" } else { "Disabled" }),
        );
    });
}

fn company_tabs(ui: &mut Ui, companies: &[crate::enterprise::CompanySummary]) {
    if companies.is_empty() {
        return;
    }
    let id = ui.make_persistent_id("enterprise-company-tab");
    let mut selected = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(companies.len() - 1);
    ui.label(crate::i18n::tr("Companies"));
    ui.horizontal_wrapped(|ui| {
        for (index, company) in companies.iter().enumerate() {
            if ui
                .selectable_label(selected == index, &company.name)
                .clicked()
            {
                selected = index;
            }
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, selected));
    let company = &companies[selected];
    ui.group(|ui| {
        ui.label(format!(
            "{} · {}",
            crate::i18n::tr("Provider"),
            company.provider
        ));
        if let Some(model) = &company.model {
            ui.label(format!("{} · {model}", crate::i18n::tr("Model")));
        }
        for (label, values) in [
            ("Authorised repositories", Some(&company.repositories)),
            ("Authorised Git emails", Some(&company.git_emails)),
            ("Authorised AI emails", company.ai_emails.as_ref()),
        ] {
            if let Some(values) = values {
                ui.strong(crate::i18n::tr(label));
                for value in values {
                    ui.label(RichText::new(value).monospace());
                }
            }
        }
        for (ai, patterns, label) in [
            (false, &company.git_email_patterns, "Git email"),
            (true, &company.ai_email_patterns, "AI email"),
        ] {
            if patterns.is_empty() {
                continue;
            }
            ui.strong(crate::i18n::tr(label));
            ui.label(crate::i18n::tr("Permitted email patterns"));
            for pattern in patterns {
                ui.monospace(pattern);
            }
            if ai {
                ui.label(crate::i18n::tr(
                    "The signed-in Codex email is checked against these patterns.",
                ));
                continue;
            }
            let id = ui.make_persistent_id(("enterprise-email", &company.id, ai));
            let mut email = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| {
                crate::enterprise::selected_email(&company.id, ai).unwrap_or_default()
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut email).hint_text("name@example.com"));
                if ui.button(crate::i18n::tr("Save email")).clicked() {
                    let result = crate::enterprise::save_email(&company.id, &email, ai);
                    ui.data_mut(|d| d.insert_temp(id.with("result"), result));
                }
            });
            ui.data_mut(|d| d.insert_temp(id, email));
            if let Some(result) = ui.data(|d| d.get_temp::<Result<(), String>>(id.with("result"))) {
                match result {
                    Ok(()) => {
                        ui.colored_label(
                            Tokens::get(ui.ctx()).success,
                            crate::i18n::tr("Email saved."),
                        );
                    }
                    Err(error) => {
                        ui.colored_label(Tokens::get(ui.ctx()).danger, crate::i18n::tr(&error));
                    }
                }
            }
            if !ai {
                ui.label(crate::i18n::tr(
                    "Configure Git to use this email for the author and committer.",
                ));
            }
        }
    });
}

const POLICY_NOTICE: &str = "enterprise-policy-import-notice";

fn policy_result(ui: &Ui, result: Result<(), String>) {
    if result.is_ok() {
        crate::enterprise::initialize(ui.ctx());
    }
    ui.data_mut(|d| d.insert_temp(egui::Id::new(POLICY_NOTICE), result));
}

fn read_policy_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(65537).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() > 65536 {
        return Err("The enterprise policy is invalid or unreadable.".into());
    }
    Ok(bytes)
}

fn enterprise_import_ui(ui: &mut Ui, t: &Tokens) {
    use crate::{enterprise as policy, enterprise_signature as signature, i18n::tr};
    ui.label(tr("Enterprise policy file"));
    ui.monospace(policy::path().display().to_string());
    if policy::machine_policy_present() {
        ui.label(tr("A machine enterprise policy is installed."));
        return;
    }
    if let Ok(Some(fingerprint)) = signature::trusted_fingerprint() {
        ui.label(tr("Trusted public key fingerprint"));
        ui.monospace(fingerprint);
    }
    let bundle_id = egui::Id::new("enterprise-bundle-preview");
    if ui.button(tr("Open RPOL file…")).clicked()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("RPOL", &["rpol"])
            .pick_file()
    {
        match read_policy_file(&path)
            .and_then(|bytes| policy::inspect_bundle(&bytes).map(|_| bytes))
        {
            Ok(bytes) => {
                ui.data_mut(|d| d.insert_temp(bundle_id, bytes));
            }
            Err(error) => {
                ui.data_mut(|d| {
                    d.remove::<Vec<u8>>(bundle_id);
                });
                policy_result(ui, Err(error));
            }
        }
    }
    if let Some(bytes) = ui.data(|d| d.get_temp::<Vec<u8>>(bundle_id)) {
        match policy::inspect_bundle(&bytes) {
            Ok((key, _)) => {
                let fingerprint = signature::fingerprint(&key);
                ui.label(tr("Bundle public key fingerprint"));
                ui.monospace(&fingerprint);
                let confirm_id = egui::Id::new(("enterprise-bundle-confirm", &fingerprint));
                let mut confirmed = ui.data(|d| d.get_temp::<bool>(confirm_id)).unwrap_or(false);
                ui.checkbox(
                    &mut confirmed,
                    tr("I have verified this key with my administrator."),
                );
                ui.data_mut(|d| d.insert_temp(confirm_id, confirmed));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(confirmed, egui::Button::new(tr("Import RPOL")))
                        .clicked()
                    {
                        let result = policy::import_bundle(&bytes);
                        if result.is_ok() {
                            ui.data_mut(|d| {
                                d.remove::<Vec<u8>>(bundle_id);
                                d.insert_temp(confirm_id, false);
                            });
                        }
                        policy_result(ui, result);
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        ui.data_mut(|d| {
                            d.remove::<Vec<u8>>(bundle_id);
                        });
                    }
                });
            }
            Err(error) => {
                ui.colored_label(t.danger, tr(&error));
                if ui.button(tr("Cancel")).clicked() {
                    ui.data_mut(|d| {
                        d.remove::<Vec<u8>>(bundle_id);
                    });
                }
            }
        }
    }
    if let Some(result) =
        ui.data(|d| d.get_temp::<Result<(), String>>(egui::Id::new(POLICY_NOTICE)))
    {
        match result {
            Ok(()) => {
                ui.colored_label(t.success, tr("Enterprise settings updated."));
            }
            Err(error) => {
                ui.colored_label(t.danger, tr(&error));
            }
        }
    }
    if !signature::machine_key_present() {
        ui.small(tr("A locally trusted key can be changed by the user. For enforced policy, IT must install the key at machine level."));
    }
}

fn required_mail_ui(ui: &mut Ui, t: &Tokens) {
    use crate::i18n::tr;
    let Some((patterns, email)) = crate::enterprise::mail_info(ui.ctx()) else {
        return;
    };
    ui.strong(tr("Required email"));
    if !patterns.is_empty() {
        ui.label(tr("Permitted email patterns"));
        for pattern in patterns {
            ui.monospace(pattern);
        }
    }
    let id = egui::Id::new("enterprise-required-mail-input");
    let mut value = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| email.unwrap_or_default());
    ui.add(
        egui::TextEdit::singleline(&mut value)
            .desired_width(320.0)
            .hint_text("name@example.com"),
    );
    if ui.button(tr("Save email")).clicked() {
        let result = crate::enterprise::save_required_mail(ui.ctx(), &value);
        ui.data_mut(|d| d.insert_temp(id.with("result"), result));
    }
    ui.data_mut(|d| d.insert_temp(id, value));
    if let Some(result) = ui.data(|d| d.get_temp::<Result<(), String>>(id.with("result"))) {
        match result {
            Ok(()) => {
                ui.colored_label(t.success, tr("Email saved."));
            }
            Err(error) => {
                ui.colored_label(t.danger, tr(&error));
            }
        }
    }
}

pub(crate) fn policy_gate_ui(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.heading(crate::i18n::tr("Enterprise security"));
    if crate::enterprise::mail_required(ui.ctx()) {
        ui.label(crate::i18n::tr("Enter your required email to use Ramal."));
        required_mail_ui(ui, &t);
    } else {
        ui.colored_label(
            t.danger,
            crate::i18n::tr("The enterprise policy is invalid or unreadable."),
        );
        enterprise_import_ui(ui, &t);
    }
}

/// The code each theme is shown with.
const SAMPLE: &str = "/// Opens the server on `port`.
pub fn listen(port: u16) -> Result<Server> {
    let addr = format!(\"0.0.0.0:{port}\");
    let socket = TcpListener::bind(&addr)?;
    log!(\"listening on {}\", addr); // ok
    Ok(Server { socket, open: true })
}";

/// A name and email to commit with, applied per repository.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub label: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoGitMode {
    #[default]
    Automatic,
    Local,
    Wsl,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoGitSettings {
    pub path: std::path::PathBuf,
    pub mode: RepoGitMode,
    pub program: String,
    pub distribution: String,
    pub ssh_config: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct MonitorResolution {
    width: u32,
    height: u32,
}

impl MonitorResolution {
    pub(crate) fn from_viewport(viewport: &egui::ViewportInfo, zoom: f32) -> Option<Self> {
        // egui-winit reports the monitor size in egui points, including the app zoom.
        let pixels = viewport.monitor_size? * (viewport.native_pixels_per_point? * zoom);
        let width = pixels.x.round();
        let height = pixels.y.round();
        if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
            return None;
        }
        Some(Self {
            width: width as u32,
            height: height as u32,
        })
    }

    fn label(self) -> String {
        format!("{} × {}", self.width, self.height)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct MonitorScale {
    resolution: MonitorResolution,
    zoom: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Language used throughout the interface.
    pub language: crate::i18n::Language,
    /// Default interface zoom (1.0 = 100 %).
    pub ui_scale: f32,
    pub(crate) monitor_scales: Vec<MonitorScale>,
    pub terminal_font: f32,
    /// Program of the default shell; empty = the platform's default.
    pub shell: String,
    /// Width of the branch/tag column of the graph.
    pub refs_width: f32,
    /// Width of the graph column; 0 = fit the lanes of the repository.
    pub graph_width: f32,
    /// Widths of the author, date and hash columns (dragged in the graph header).
    pub author_width: f32,
    pub date_width: f32,
    pub hash_width: f32,
    /// The column bar dragged last: that column keeps its width while the others make room.
    pub last_resized: Option<crate::repo::columns::Bar>,
    /// How far that bar was pulled past its column's minimum, shrinking the columns right of it.
    pub column_push: f32,
    pub show_author: bool,
    /// An absolute date column (tips show a relative date either way).
    pub show_date: bool,
    pub show_hash: bool,
    /// Tint successive commit rows with different colours.
    pub color_commit_rows: bool,
    /// Show the alternative branch timeline selector.
    pub show_branch_timeline: bool,
    /// Diffs side by side rather than unified.
    pub diff_split: bool,
    /// Diffs show the whole file, not just the lines around the changes.
    pub diff_whole_file: bool,
    /// A commit's files in a tree of their folders rather than a list of paths.
    pub files_as_tree: bool,
    /// The Git commands panel is open in every repository tab until it is closed.
    pub git_log_open: bool,
    /// Which Git commands the panel lists.
    pub git_log_level: crate::git::CommandLevel,
    /// Background fetch interval in minutes; 0 turns it off.
    pub auto_fetch_minutes: u32,
    /// Load avatars: GitHub / GitLab accounts on repositories hosted there, Gravatar otherwise.
    pub avatars: bool,
    /// Command that opens a folder or file in the user's editor.
    pub editor: String,
    /// Start editors, merge tools and files with Windows programs when Ramal runs in WSL.
    pub windows_apps: bool,
    /// Tool for `git mergetool` (empty: Git's `merge.tool`).
    pub merge_tool: String,
    /// Editors offered in "Open with…".
    pub editors: Vec<crate::desktop_integration::ExternalEditor>,
    /// Programs that open files by extension or MIME type.
    pub file_apps: Vec<crate::desktop_integration::FileApp>,
    /// Desktop notifications when a long operation ends while the window is in the background.
    pub notifications: bool,
    /// Ask GitHub every 12 hours whether a newer release exists.
    pub check_updates: bool,
    /// Stable releases only, or all published versions including candidates.
    pub update_channel: crate::update::UpdateChannel,
    /// Use Linux desktop helpers directly when running under WSL.
    pub wsl_integration: bool,
    /// Git executable on the local system; empty uses PATH.
    pub git_program: String,
    pub repository_git: Vec<RepoGitSettings>,
    pub commit_ai: crate::commit_ai::Config,
    /// The theme code is coloured with in diffs and blame.
    pub theme: CodeTheme,
    /// VS Code colour themes imported into the settings.
    pub imported_themes: Vec<vscode::ThemeInfo>,
    pub profiles: Vec<Profile>,
    pub branch_styles: Vec<crate::branch_styles::Rule>,
    pub branch_priorities: Vec<String>,
    pub branch_names: Vec<String>,
    pub task_templates: Vec<crate::task_links::Template>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: crate::i18n::Language::default(),
            ui_scale: 1.0,
            monitor_scales: Vec::new(),
            terminal_font: 12.5,
            shell: String::new(),
            refs_width: 270.0,
            graph_width: 0.0,
            author_width: 150.0,
            date_width: 118.0,
            hash_width: 70.0,
            last_resized: None,
            column_push: 0.0,
            show_author: true,
            show_date: false,
            show_hash: false,
            color_commit_rows: false,
            show_branch_timeline: true,
            diff_split: false,
            diff_whole_file: false,
            files_as_tree: false,
            git_log_open: false,
            git_log_level: crate::git::CommandLevel::default(),
            auto_fetch_minutes: 10,
            avatars: true,
            editor: "code".to_owned(),
            windows_apps: false,
            merge_tool: String::new(),
            file_apps: Vec::new(),
            editors: crate::desktop_integration::default_editors(),
            notifications: true,
            check_updates: true,
            update_channel: crate::update::UpdateChannel::Stable,
            wsl_integration: false,
            git_program: String::new(),
            repository_git: Vec::new(),
            commit_ai: crate::commit_ai::Config::default(),
            theme: CodeTheme::default(),
            imported_themes: Vec::new(),
            profiles: Vec::new(),
            branch_styles: Vec::new(),
            branch_priorities: crate::branch_styles::default_priorities(),
            branch_names: crate::branch_names::defaults(),
            task_templates: Vec::new(),
        }
    }
}

/// The groups of the settings page, one per tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    #[default]
    General,
    Appearance,
    Branches,
    Git,
    Tools,
    Ai,
    Security,
}

impl SettingsTab {
    pub(crate) const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Branches,
        Self::Git,
        Self::Tools,
        Self::Ai,
        Self::Security,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Branches => "Branches",
            Self::Git => "Git",
            Self::Tools => "Tools",
            Self::Ai => "AI",
            Self::Security => "Security",
        }
    }
}

/// A titled group inside a settings tab.
pub(crate) fn section(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(14.0);
    ui.label(
        RichText::new(crate::i18n::tr(title))
            .font(crate::theme::semibold(12.0))
            .color(t.text_dim),
    );
    ui.separator();
    ui.add_space(4.0);
    ui.push_id(title, body);
}

/// A text field with a fixed width, also inside a grid.
fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    ui.add_sized(
        [width, ui.spacing().interact_size.y],
        egui::TextEdit::singleline(text).hint_text(crate::i18n::tr(hint)),
    )
}

/// Portable global preferences. Machine-specific paths and identities stay on this machine.
const NON_PORTABLE: &[&str] = &[
    "repository_git",
    "git_program",
    "profiles",
    "shell",
    "editor",
    "windows_apps",
    "file_apps",
    "editors",
    "wsl_integration",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsArchive {
    version: u32,
    appearance: crate::theme::ThemeKind,
    settings: serde_json::Map<String, serde_json::Value>,
}

impl SettingsArchive {
    pub fn from_settings(
        settings: &Settings,
        appearance: crate::theme::ThemeKind,
    ) -> Result<Self, String> {
        let mut values = serde_json::to_value(settings)
            .map_err(|e| e.to_string())?
            .as_object()
            .cloned()
            .ok_or("Invalid settings")?;
        for key in NON_PORTABLE {
            values.remove(*key);
        }
        Ok(Self {
            version: 1,
            appearance,
            settings: values,
        })
    }

    pub fn apply(self, current: &Settings) -> Result<(Settings, crate::theme::ThemeKind), String> {
        if self.version != 1 {
            return Err("Unsupported settings file version".to_owned());
        }
        let mut values = serde_json::to_value(current)
            .map_err(|e| e.to_string())?
            .as_object()
            .cloned()
            .ok_or("Invalid settings")?;
        // Archives saved before monitor profiles were added did not have this field.
        if values.keys().any(|key| {
            key != "monitor_scales"
                && key != "update_channel"
                && !NON_PORTABLE.contains(&key.as_str())
                && !self.settings.contains_key(key)
        }) || self
            .settings
            .keys()
            .any(|key| NON_PORTABLE.contains(&key.as_str()) || !values.contains_key(key))
        {
            return Err("Invalid or incomplete settings file".to_owned());
        }
        values.extend(self.settings);
        let settings =
            serde_json::from_value(serde_json::Value::Object(values)).map_err(|e| e.to_string())?;
        Ok((settings, self.appearance))
    }
}

/// The code's theme: one of ramal's own, or a VS Code colour theme imported, which also
/// colours the rest of the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CodeTheme {
    Builtin(SyntaxStyle),
    VsCode(String),
}

impl Default for CodeTheme {
    fn default() -> Self {
        CodeTheme::Builtin(SyntaxStyle::default())
    }
}

fn id() -> egui::Id {
    egui::Id::new("ramal-settings")
}

impl Settings {
    pub fn get(ctx: &egui::Context) -> Settings {
        ctx.data(|d| d.get_temp::<Settings>(id()))
            .unwrap_or_default()
    }

    pub fn set(&self, ctx: &egui::Context) {
        crate::i18n::set_language(self.language);
        ctx.data_mut(|d| d.insert_temp(id(), self.clone()));
    }

    pub(crate) fn zoom_for_monitor(&self, monitor: Option<MonitorResolution>) -> f32 {
        let zoom = self
            .monitor_scales
            .iter()
            .find(|scale| Some(scale.resolution) == monitor)
            .map_or(self.ui_scale, |scale| scale.zoom);
        if zoom.is_finite() {
            zoom.clamp(0.7, 2.0)
        } else {
            1.0
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn has_monitor_scales(&self) -> bool {
        !self.monitor_scales.is_empty()
    }

    /// The imported VS Code theme chosen, if one is.
    pub fn vscode_theme(&self) -> Option<&vscode::ThemeInfo> {
        match &self.theme {
            CodeTheme::VsCode(name) => self.imported_themes.iter().find(|t| t.name == *name),
            CodeTheme::Builtin(_) => None,
        }
    }

    /// The settings form. Returns true when something changed.
    pub(crate) fn ui(
        &mut self,
        ui: &mut Ui,
        tab: SettingsTab,
        git_config: &mut crate::git_config::Editor,
        monitor: Option<MonitorResolution>,
    ) -> bool {
        let t = Tokens::get(ui.ctx());
        let before = self.clone();
        if tab == SettingsTab::General {
            section(ui, "INTERFACE", |ui| {
                egui::Grid::new("settings-ui").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(crate::i18n::tr("Language"));
            egui::ComboBox::from_id_salt("settings-language")
                .selected_text(match self.language {
                    crate::i18n::Language::English => "English",
                    crate::i18n::Language::SpanishSpain => "Español (España)",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.language, crate::i18n::Language::English, crate::i18n::tr("English"));
                    ui.selectable_value(&mut self.language, crate::i18n::Language::SpanishSpain, "Español (España)");
                });
            ui.end_row();
            ui.label(crate::i18n::tr("Default zoom"));
            ui.push_id("default-zoom", |ui| Self::zoom(ui, &mut self.ui_scale));
            ui.end_row();
            ui.label(crate::i18n::tr("Zoom by resolution"));
            self.monitor_scale_ui(ui, monitor);
            ui.end_row();
            ui.label(crate::i18n::tr("Notifications"));
            ui.checkbox(&mut self.notifications, crate::i18n::tr("When a long operation ends in the background"));
            ui.end_row();
            if let Some(appimage) = crate::desktop_entry::appimage() {
                ui.label(crate::i18n::tr("Applications menu"));
                ui.horizontal(|ui| {
                    if crate::desktop_entry::installed() {
                        if ui.button(crate::i18n::tr("Remove ramal")).clicked() {
                            let _ = crate::desktop_entry::uninstall();
                        }
                    } else if ui.button(crate::i18n::tr("Add ramal")).clicked() {
                        let _ = crate::desktop_entry::install(&appimage);
                    }
                    ui.label(
                        RichText::new(crate::i18n::tr("Starts this AppImage; follows it when you replace it"))
                            .color(t.text_faint)
                            .small(),
                    );
                });
                ui.end_row();
            }
            ui.label(crate::i18n::tr("Updates"));
            ui.add_enabled(crate::enterprise::permissions(ui.ctx()).updates, egui::Checkbox::new(&mut self.check_updates, crate::i18n::tr("Check GitHub for a new version every 12 hours")))
                .on_disabled_hover_text(crate::i18n::tr("Disabled by the enterprise policy."));
            ui.end_row();
            ui.label(crate::i18n::tr("Update channel"));
            ui.add_enabled_ui(crate::enterprise::permissions(ui.ctx()).updates && self.check_updates, |ui| {
                egui::ComboBox::from_id_salt("update-channel")
                    .selected_text(crate::i18n::tr(match self.update_channel {
                        crate::update::UpdateChannel::Stable => "Stable",
                        crate::update::UpdateChannel::Latest => "Latest, including release candidates",
                    }))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.update_channel, crate::update::UpdateChannel::Stable, crate::i18n::tr("Stable"));
                        ui.selectable_value(&mut self.update_channel, crate::update::UpdateChannel::Latest, crate::i18n::tr("Latest, including release candidates"));
                    });
            });
            ui.end_row();
            #[cfg(target_os = "linux")]
            {
                ui.label("WSL");
                ui.checkbox(&mut self.wsl_integration, crate::i18n::tr("Use Linux desktop integration in WSL"))
                    .on_hover_text(crate::i18n::tr("Open links with xdg-open and choose folders with zenity. Both must be installed in Linux."));
                ui.end_row();
            }
        });
            });
        }

        if tab == SettingsTab::Branches {
            section(ui, "GLOBAL BRANCH STYLES", |ui| {
                crate::branch_styles::editor(ui, &mut self.branch_styles);
            });
        }

        if tab == SettingsTab::Branches {
            section(ui, "GLOBAL BRANCH PRIORITIES", |ui| {
                crate::branch_styles::priorities_editor(ui, &mut self.branch_priorities)
            });
        }

        if tab == SettingsTab::Branches {
            section(ui, "GLOBAL BRANCH NAMES", |ui| {
                if let Some(rules) = crate::enterprise::branch_names(ui.ctx()) {
                    ui.label(crate::i18n::tr(
                        "Branch names are defined by the enterprise policy.",
                    ));
                    for rule in rules {
                        ui.monospace(rule);
                    }
                } else {
                    crate::branch_names::editor(ui, &mut self.branch_names)
                }
            });
        }

        if tab == SettingsTab::Branches {
            section(ui, "TASK LINKS", |ui| {
                crate::task_links::editor(ui, &mut self.task_templates);
            });
        }

        if tab == SettingsTab::Appearance {
            section(ui, "DISPLAY", |ui| {
                egui::Grid::new("settings-display").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(crate::i18n::tr("Branch column width"));
            slider(ui, &mut self.refs_width, 150.0..=2000.0, 10.0, SliderUnit::Suffix(" px"));
            ui.end_row();
            ui.label(crate::i18n::tr("Graph columns"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.show_author, crate::i18n::tr("Author"));
                ui.checkbox(&mut self.show_date, crate::i18n::tr("Date"));
                ui.checkbox(&mut self.show_hash, "Hash");
            });
            ui.end_row();
            ui.label(crate::i18n::tr("Commit rows"));
            ui.checkbox(&mut self.color_commit_rows, crate::i18n::tr("Colour row backgrounds"));
            ui.end_row();
            ui.label(crate::i18n::tr("Branch timeline"));
            ui.checkbox(&mut self.show_branch_timeline, crate::i18n::tr("Enable branch timeline"));
            ui.end_row();
            ui.label(crate::i18n::tr("Avatars"));
            ui.add_enabled(crate::enterprise::permissions(ui.ctx()).avatars, egui::Checkbox::new(&mut self.avatars, crate::i18n::tr("Load from GitHub, GitLab or Gravatar")))
                .on_disabled_hover_text(crate::i18n::tr("Disabled by the enterprise policy."))
                .on_hover_text(crate::i18n::tr("On a GitHub repository, its commit list says which account each author is; on GitLab, the host is asked by email. Other authors: an MD5 hash of the email goes to gravatar.com. Cached on disk."));
            ui.end_row();
                });
            });
        }
        if tab == SettingsTab::Appearance {
            section(ui, "THEMES", |ui| {
                self.themes(ui);
            });
        }

        if tab == SettingsTab::Git {
            section(ui, "GIT", |ui| {
                egui::Grid::new("settings-git")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                ui.label(crate::i18n::tr("Git executable"));
                ui.add(egui::TextEdit::singleline(&mut self.git_program).desired_width(300.0).hint_text(crate::i18n::tr("git from PATH")));
                ui.end_row();
                ui.label("");
                ui.label(crate::i18n::tr("Used for local repositories by default; WSL folders use their distribution's Git."));
                ui.end_row();
                ui.label("");
                ui.label(crate::i18n::tr("Restart Ramal to apply Git changes."));
                ui.end_row();
                ui.label(crate::i18n::tr("Fetch in the background"));
                ui.horizontal(|ui| {
                    ui.add_enabled(crate::enterprise::permissions(ui.ctx()).background_fetch,
                        egui::DragValue::new(&mut self.auto_fetch_minutes)
                            .range(0..=240)
                            .suffix(" min"),
                    ).on_disabled_hover_text(crate::i18n::tr("Disabled by the enterprise policy."));
                    ui.label(
                        RichText::new(crate::i18n::tr("0 = off"))
                            .color(t.text_faint)
                            .small(),
                    );
                });
                ui.end_row();
            });
                ui.add_space(8.0);
                git_config.ui(ui);
            });
        }

        if tab == SettingsTab::Tools {
            section(ui, "EDITORS AND MERGE TOOL", |ui| {
                egui::Grid::new("settings-editors").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Default editor"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.editor)
                        .hint_text("code")
                        .desired_width(200.0),
                )
                .on_hover_text(crate::i18n::tr(
                    "Run with a folder or file path, e.g. code, subl, idea",
                ));
                ui.end_row();
                #[cfg(target_os = "linux")]
                {
                    if crate::desktop_integration::in_wsl() {
                        ui.label("WSL");
                        ui.checkbox(
                            &mut self.windows_apps,
                            crate::i18n::tr("Open editors and files with Windows programs"),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Starts them through cmd.exe, so code, zed or notepad++ must be on the Windows PATH. Paths are converted with wslpath.",
                        ));
                        ui.end_row();
                    }
                }
                ui.label(crate::i18n::tr("Merge tool"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.merge_tool)
                        .hint_text(crate::i18n::tr("merge.tool from Git"))
                        .desired_width(200.0),
                )
                .on_hover_text(crate::i18n::tr(
                    "Tool for git mergetool, e.g. meld, kdiff3, p4merge. Empty uses Git's merge.tool.",
                ));
                ui.end_row();
                });
                self.editor_list(ui);
            });
        }
        if tab == SettingsTab::Tools {
            section(ui, "FILE APPLICATIONS", |ui| {
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "Opens files by extension or MIME type with the program you choose. Other files use the system's default app.",
                    ))
                    .small()
                    .color(t.text_faint),
                );
                let mut remove = None;
                egui::Grid::new("settings-file-apps-grid")
                    .num_columns(3)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        for (i, rule) in self.file_apps.iter_mut().enumerate() {
                            field(ui, &mut rule.pattern, "docx or application/pdf", 230.0);
                            field(ui, &mut rule.command, "libreoffice --calc", 260.0);
                            if ui.button(crate::i18n::tr("Remove")).clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                if let Some(i) = remove {
                    self.file_apps.remove(i);
                }
                if ui.button(crate::i18n::tr("Add rule")).clicked() {
                    self.file_apps
                        .push(crate::desktop_integration::FileApp::default());
                }
            });
        }

        if tab == SettingsTab::Git {
            section(ui, "FORGE CLI SETUP", |ui| {
                crate::forge_cli_setup::ui(ui, self.wsl_integration)
            });
        }

        if tab == SettingsTab::Ai {
            section(ui, "AI COMMIT MESSAGES", |ui| {
                ui.push_id("personal-ai-help", |ui| {
                    crate::ai_setup::ui(ui, self.wsl_integration);
                });
                if !crate::enterprise::permissions(ui.ctx()).personal_ai {
                    ui.label(crate::i18n::tr(
                        if crate::enterprise::permissions(ui.ctx()).enterprise_ai {
                            "AI providers and models are defined by the enterprise policy."
                        } else {
                            "AI generation is disabled by the enterprise policy."
                        },
                    ));
                    return;
                }
                ui.checkbox(
                    &mut self.commit_ai.enabled,
                    crate::i18n::tr("Enable AI commit messages"),
                );
                ui.label(crate::i18n::tr(
                    "The staged diff is sent to the configured provider.",
                ));
                if self.commit_ai.enabled {
                    use crate::commit_ai::{Format, Language, Provider};
                    egui::Grid::new("settings-commit-ai")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(crate::i18n::tr("Provider"));
                            let previous_provider = self.commit_ai.provider;
                            egui::ComboBox::from_id_salt("ai-provider")
                                .selected_text(match self.commit_ai.provider {
                                    Provider::Ollama => "Ollama",
                                    Provider::Codex => "Codex CLI",
                                    Provider::Copilot => "GitHub Copilot CLI",
                                    Provider::Claude => "Claude Code CLI",
                                })
                                .show_ui(ui, |ui| {
                                    for (value, label) in [
                                        (Provider::Ollama, "Ollama"),
                                        (Provider::Codex, "Codex CLI"),
                                        (Provider::Copilot, "GitHub Copilot CLI"),
                                        (Provider::Claude, "Claude Code CLI"),
                                    ] {
                                        ui.selectable_value(
                                            &mut self.commit_ai.provider,
                                            value,
                                            label,
                                        );
                                    }
                                });
                            if previous_provider != self.commit_ai.provider
                                && self.commit_ai.provider == Provider::Copilot
                                && self.commit_ai.copilot_model.is_none()
                            {
                                self.commit_ai.copilot_model = Some(String::new());
                            }
                            ui.end_row();
                            if self.commit_ai.provider != Provider::Ollama {
                                let executable = match self.commit_ai.provider {
                                    Provider::Codex => "codex",
                                    Provider::Copilot => "copilot",
                                    Provider::Claude => "claude",
                                    Provider::Ollama => "ollama",
                                };
                                ui.label(crate::i18n::tr("Installation"));
                                ui.label(crate::i18n::tr(
                                    if crate::commit_ai::installed(executable) {
                                        "Installed"
                                    } else {
                                        "Not installed"
                                    },
                                ));
                                ui.end_row();
                                ui.label(crate::i18n::tr("Authentication"));
                                if self.commit_ai.provider == Provider::Claude {
                                    self.claude_account(ui);
                                } else {
                                    ui.label(crate::i18n::tr("Unknown"));
                                }
                                ui.end_row();
                                ui.label(crate::i18n::tr("Model"));
                                if matches!(
                                    self.commit_ai.provider,
                                    Provider::Codex | Provider::Copilot
                                ) {
                                    self.cli_models(ui);
                                } else if self.commit_ai.provider == Provider::Claude {
                                    self.claude_model(ui);
                                } else {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.commit_ai.cli_model)
                                            .desired_width(200.0),
                                    );
                                }
                                ui.end_row();
                            }
                            ui.label(crate::i18n::tr("Message language"));
                            egui::ComboBox::from_id_salt("ai-language")
                                .selected_text(crate::i18n::tr(match self.commit_ai.language {
                                    Language::Automatic => "Automatic",
                                    Language::Spanish => "Spanish",
                                    Language::English => "English",
                                }))
                                .show_ui(ui, |ui| {
                                    for (value, label) in [
                                        (Language::Automatic, "Automatic"),
                                        (Language::Spanish, "Spanish"),
                                        (Language::English, "English"),
                                    ] {
                                        ui.selectable_value(
                                            &mut self.commit_ai.language,
                                            value,
                                            crate::i18n::tr(label),
                                        );
                                    }
                                });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Message format"));
                            egui::ComboBox::from_id_salt("ai-format")
                                .selected_text(crate::i18n::tr(match self.commit_ai.format {
                                    Format::Conventional => "Conventional",
                                    Format::Traditional => "Traditional",
                                }))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.commit_ai.format,
                                        Format::Conventional,
                                        crate::i18n::tr("Conventional"),
                                    );
                                    ui.selectable_value(
                                        &mut self.commit_ai.format,
                                        Format::Traditional,
                                        crate::i18n::tr("Traditional"),
                                    );
                                });
                            ui.end_row();
                            if self.commit_ai.provider == Provider::Ollama {
                                ui.label(crate::i18n::tr("Ollama server URL"));
                                let url_changed = ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.commit_ai.ollama_url)
                                            .desired_width(300.0),
                                    )
                                    .lost_focus();
                                ui.end_row();
                                ui.label(crate::i18n::tr("Ollama model"));
                                ui.horizontal_wrapped(|ui| self.ollama_models(ui, url_changed));
                                ui.end_row();
                            }
                            ui.label(crate::i18n::tr("Timeout (seconds)"));
                            ui.add(
                                egui::DragValue::new(&mut self.commit_ai.timeout_seconds)
                                    .range(1..=600),
                            );
                            ui.end_row();
                            ui.label(crate::i18n::tr("Custom instructions"));
                            ui.add(
                                egui::TextEdit::multiline(&mut self.commit_ai.instructions)
                                    .desired_width(300.0)
                                    .desired_rows(3),
                            );
                            ui.end_row();
                        });
                }
            });
        }

        if tab == SettingsTab::Security {
            section(ui, "ENTERPRISE SECURITY", |ui| {
                enterprise_import_ui(ui, &t);
                required_mail_ui(ui, &t);
                ui.separator();
                ui.strong(crate::i18n::tr("Local enterprise audit"));
                ui.small(crate::i18n::tr("Records startup, shutdown and policy changes. Local records can be deleted or replaced by the user."));
                if ui.button(crate::i18n::tr("Export audit file…")).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Ramal audit", &["raudit"])
                        .set_file_name("ramal-audit.raudit")
                        .save_file()
                {
                    crate::enterprise_audit::export(ui.ctx(), path);
                }
                if ui
                    .button(crate::i18n::tr("Copy audit public key"))
                    .clicked()
                {
                    match crate::enterprise_audit::public_key() {
                        Ok(key) => {
                            ui.ctx().copy_text(key);
                            ui.data_mut(|d| {
                                d.remove::<String>(egui::Id::new("audit-key-error"));
                            });
                        }
                        Err(error) => {
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("audit-key-error"), error));
                        }
                    }
                }
                if ui.button(crate::i18n::tr("Save HTML verifier…")).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("HTML", &["html"])
                        .set_file_name("verificador-auditoria.html")
                        .save_file()
                {
                    let result =
                        std::fs::write(path, include_str!("../docs/verificador-auditoria.html"))
                            .map(|_| ())
                            .map_err(|e| e.to_string());
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("audit-html-save"), result));
                }
                if let Some(result) =
                    ui.data(|d| d.get_temp::<Result<(), String>>(egui::Id::new("audit-html-save")))
                {
                    match result {
                        Ok(()) => {
                            ui.small(crate::i18n::tr("HTML verifier saved."));
                        }
                        Err(error) => {
                            ui.colored_label(t.danger, error);
                        }
                    }
                }
                if let Some(error) =
                    ui.data(|d| d.get_temp::<String>(egui::Id::new("audit-key-error")))
                {
                    ui.colored_label(t.danger, crate::i18n::tr(&error));
                }
                if let Some(result) = crate::enterprise_audit::status() {
                    match result {
                        Ok(message) => {
                            ui.small(crate::i18n::tr(&message));
                        }
                        Err(error) => {
                            ui.colored_label(
                                t.danger,
                                format!(
                                    "{} {}",
                                    crate::i18n::tr("Local audit error."),
                                    crate::i18n::tr(&error)
                                ),
                            );
                        }
                    }
                }
                if let Some(result) =
                    ui.data(|d| d.get_temp::<Result<(), String>>(egui::Id::new(POLICY_NOTICE)))
                {
                    match result {
                        Ok(()) => {
                            ui.colored_label(
                                t.success,
                                crate::i18n::tr("Enterprise settings updated."),
                            );
                        }
                        Err(error) => {
                            ui.colored_label(t.danger, crate::i18n::tr(&error));
                        }
                    }
                }
                match crate::enterprise::mode(ui.ctx()) {
                    crate::enterprise::Mode::Personal => {
                        ui.label(crate::i18n::tr(
                            "Personal mode. No enterprise policy is installed.",
                        ));
                    }
                    crate::enterprise::Mode::Blocked => {
                        ui.colored_label(
                            t.danger,
                            crate::i18n::tr("The enterprise policy is invalid or unreadable."),
                        );
                    }
                    crate::enterprise::Mode::Managed(companies) => {
                        ui.label(crate::i18n::tr(
                            "Enterprise mode. Permissions are defined by the policy.",
                        ));
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Repository access"));
                            ui.label(crate::i18n::tr(crate::enterprise::repository_access_label()));
                        });
                        if companies.is_empty() {
                            ui.label(crate::i18n::tr("No companies are authorised for AI."));
                        }
                        company_tabs(ui, &companies);
                        let permissions = crate::enterprise::permissions(ui.ctx());
                        ui.strong(crate::i18n::tr("General permissions"));
                        egui::Grid::new("enterprise-permissions").show(ui, |ui| {
                            for (label, allowed) in [
                                ("Avatars", permissions.avatars),
                                ("Updates", permissions.updates),
                                ("Fetch in the background", permissions.background_fetch),
                                ("Pull requests", permissions.pull_requests),
                                ("Clone credentials", permissions.clone_credentials),
                                ("Personal AI", permissions.personal_ai),
                                ("Enterprise AI", permissions.enterprise_ai),
                            ] {
                                ui.label(crate::i18n::tr(label));
                                permission_status(ui, allowed, &t);
                                ui.end_row();
                            }
                        });
                        let tools = crate::enterprise::forge_clis(ui.ctx());
                        ui.label(crate::i18n::tr("Forge CLIs"));
                        for tool in ["gh", "glab", "gt"] {
                            ui.horizontal(|ui| {
                                ui.monospace(tool);
                                let allowed = tools
                                    .as_ref()
                                    .is_none_or(|list| list.iter().any(|t| t == tool));
                                permission_status(ui, allowed, &t);
                            });
                        }
                    }
                }
                ui.push_id("enterprise-ai-help", |ui| {
                    crate::ai_setup::ui(ui, self.wsl_integration);
                });
            });
        }

        if tab == SettingsTab::Tools {
            section(ui, "TERMINAL", |ui| {
                egui::Grid::new("settings-term")
                    .num_columns(2)
                    .spacing([16.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(crate::i18n::tr("Default shell"));
                        let shells = crate::terminal::available_shells();
                        let current = shells
                            .iter()
                            .find(|s| s.program == self.shell)
                            .map(|s| s.label.clone())
                            .unwrap_or_else(|| crate::i18n::tr("System default").to_owned());
                        egui::ComboBox::from_id_salt("settings-shell")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.shell,
                                    String::new(),
                                    crate::i18n::tr("System default"),
                                );
                                for s in &shells {
                                    ui.selectable_value(
                                        &mut self.shell,
                                        s.program.clone(),
                                        &s.label,
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label(crate::i18n::tr("Font size"));
                        slider(
                            ui,
                            &mut self.terminal_font,
                            9.0..=20.0,
                            0.5,
                            SliderUnit::Suffix(" pt"),
                        );
                        ui.end_row();
                    });
            });
        }

        if tab == SettingsTab::Git {
            section(ui, "IDENTITIES", |ui| {
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "Name and email pairs you can apply to a repository from its commit box.",
                    ))
                    .color(t.text_dim)
                    .small(),
                );
                let mut remove = None;
                for (i, p) in self.profiles.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut p.label)
                                .hint_text(crate::i18n::tr("Work"))
                                .desired_width(80.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut p.name)
                                .hint_text(crate::i18n::tr("Name"))
                                .desired_width(140.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut p.email)
                                .hint_text("email@example.com")
                                .desired_width(190.0),
                        );
                        if crate::icons::small_button(ui, "x", "Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    self.profiles.remove(i);
                }
                if ui.button(crate::i18n::tr("Add identity")).clicked() {
                    self.profiles.push(Profile::default());
                }
            });
        }
        *self != before
    }
}

impl Settings {
    /// The editors offered in "Open with…". The marked one is the default editor.
    fn editor_list(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.label(crate::i18n::tr("Editors offered in “Open with…”"));
        let mut remove = None;
        egui::Grid::new("settings-editor-list")
            .num_columns(4)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(crate::i18n::tr("Default"));
                ui.label(crate::i18n::tr("Name"));
                ui.label(crate::i18n::tr("Command"));
                ui.end_row();
                for (i, entry) in self.editors.iter_mut().enumerate() {
                    let default = !entry.command.is_empty() && self.editor == entry.command;
                    if ui
                        .radio(default, "")
                        .on_hover_text(crate::i18n::tr("Use as the default editor"))
                        .clicked()
                        && !entry.command.trim().is_empty()
                    {
                        self.editor = entry.command.clone();
                    }
                    field(ui, &mut entry.name, "Name", 180.0);
                    // Editing the default editor's command keeps it the default.
                    if field(ui, &mut entry.command, "Command", 240.0).changed() && default {
                        self.editor = entry.command.clone();
                    }
                    if ui.button(crate::i18n::tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            self.editors.remove(i);
        }
        if ui.button(crate::i18n::tr("Add editor")).clicked() {
            self.editors
                .push(crate::desktop_integration::ExternalEditor::default());
        }
    }

    fn cli_models(&mut self, ui: &mut Ui) {
        let copilot = self.commit_ai.provider == crate::commit_ai::Provider::Copilot;
        let model = if copilot {
            self.commit_ai
                .copilot_model
                .get_or_insert_with(|| self.commit_ai.cli_model.clone())
        } else {
            &mut self.commit_ai.cli_model
        };
        type Lookup = std::sync::Arc<
            std::sync::Mutex<Option<Result<Vec<crate::commit_ai::ModelOption>, String>>>,
        >;
        let id = egui::Id::new(if copilot {
            "copilot-model-lookup"
        } else {
            "codex-model-lookup"
        });
        let previous = ui.ctx().data(|data| data.get_temp::<Lookup>(id));
        let refresh = ui.button(crate::i18n::tr("Refresh models")).clicked();
        // Do not start a CLI just because the settings page or a restored section is open.
        let state = if refresh {
            let result = std::sync::Arc::new(std::sync::Mutex::new(None));
            let shared = result.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let response = if copilot {
                    crate::commit_ai::copilot_models()
                } else {
                    crate::commit_ai::codex_models()
                };
                if let Ok(mut slot) = shared.lock() {
                    *slot = Some(response);
                }
                ctx.request_repaint();
            });
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, result.clone()));
            result
        } else if let Some(state) = previous {
            state
        } else {
            ui.add(egui::TextEdit::singleline(model).desired_width(200.0));
            return;
        };
        match state.lock().ok().and_then(|slot| slot.clone()) {
            None => {
                ui.spinner();
            }
            Some(Ok(models)) => {
                if model.is_empty()
                    && let Some(default) = models.iter().find(|model| model.is_default)
                {
                    model.clone_from(&default.id);
                }
                let selected_id = &*model;
                let selected = models
                    .iter()
                    .find(|model| model.id == *selected_id)
                    .map(|model| model.name.clone())
                    .unwrap_or_else(|| {
                        if model.is_empty() {
                            crate::i18n::tr("Choose model").to_owned()
                        } else {
                            model.clone()
                        }
                    });
                egui::ComboBox::from_id_salt(if copilot {
                    "copilot-models"
                } else {
                    "codex-models"
                })
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for option in models {
                        ui.selectable_value(model, option.id, option.name);
                    }
                });
            }
            Some(Err(error)) => {
                ui.colored_label(Tokens::get(ui.ctx()).danger, crate::i18n::tr(&error));
                ui.add(egui::TextEdit::singleline(model).desired_width(200.0));
            }
        }
    }

    fn claude_model(&mut self, ui: &mut Ui) {
        let models = crate::commit_ai::claude_models();
        let selected = models
            .iter()
            .find(|model| model.id == self.commit_ai.cli_model)
            .map(|model| model.name.clone())
            .unwrap_or_else(|| {
                if self.commit_ai.cli_model.trim().is_empty() {
                    crate::i18n::tr("Claude Code default").to_owned()
                } else {
                    self.commit_ai.cli_model.clone()
                }
            });
        ui.vertical(|ui| {
            egui::ComboBox::from_id_salt("claude-models")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for option in models {
                        ui.selectable_value(&mut self.commit_ai.cli_model, option.id, option.name);
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.commit_ai.cli_model)
                    .hint_text(crate::i18n::tr("Other model or alias"))
                    .desired_width(200.0),
            );
        });
    }

    fn claude_account(&mut self, ui: &mut Ui) {
        type Lookup = std::sync::Arc<
            std::sync::Mutex<Option<Result<Option<crate::commit_ai::ClaudeAccount>, String>>>,
        >;
        let id = egui::Id::new("claude-account-lookup");
        ui.horizontal_wrapped(|ui| {
            // Do not start Claude Code just because the settings page is open.
            if ui.button(crate::i18n::tr("Check sign-in")).clicked() {
                let result = std::sync::Arc::new(std::sync::Mutex::new(None));
                let shared = result.clone();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let response = crate::commit_ai::claude_account();
                    if let Ok(mut slot) = shared.lock() {
                        *slot = Some(response);
                    }
                    ctx.request_repaint();
                });
                ui.ctx().data_mut(|data| data.insert_temp(id, result));
            }
            let state = ui.ctx().data(|data| data.get_temp::<Lookup>(id));
            let Some(state) = state else {
                ui.label(crate::i18n::tr("Not checked"));
                return;
            };
            match state.lock().ok().and_then(|slot| slot.clone()) {
                None => {
                    ui.spinner();
                }
                Some(Ok(Some(account))) => match account.email {
                    Some(email) => {
                        ui.label(crate::i18n::message(
                            "Signed in as {account} ({method})",
                            &[("account", &email), ("method", &account.auth_method)],
                        ));
                    }
                    None => {
                        ui.label(crate::i18n::message(
                            "Signed in ({method})",
                            &[("method", &account.auth_method)],
                        ));
                    }
                },
                Some(Ok(None)) => {
                    ui.label(crate::i18n::tr("Not signed in"));
                }
                Some(Err(error)) => {
                    ui.colored_label(Tokens::get(ui.ctx()).danger, crate::i18n::tr(&error));
                }
            }
        });
    }

    fn ollama_models(&mut self, ui: &mut Ui, url_changed: bool) {
        type Lookup = (
            String,
            std::sync::Arc<std::sync::Mutex<Option<Result<Vec<String>, String>>>>,
        );
        let id = egui::Id::new("ollama-model-lookup");
        let previous = ui.ctx().data(|data| data.get_temp::<Lookup>(id));
        let refresh = ui.button(crate::i18n::tr("Refresh models")).clicked();
        let current_url = self.commit_ai.ollama_url.trim().to_owned();
        let state = if refresh
            || previous.is_none()
            || (url_changed
                && previous
                    .as_ref()
                    .is_some_and(|(url, _)| url != &current_url))
        {
            let result = std::sync::Arc::new(std::sync::Mutex::new(None));
            let shared = result.clone();
            let url = current_url.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let response = crate::commit_ai::models(&url);
                if let Ok(mut slot) = shared.lock() {
                    *slot = Some(response);
                }
                ctx.request_repaint();
            });
            let state = (current_url, result);
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, state.clone()));
            state
        } else if let Some(state) = previous {
            state
        } else {
            return;
        };
        ui.add(egui::TextEdit::singleline(&mut self.commit_ai.ollama_model).desired_width(160.0));
        match state.1.lock().ok().and_then(|slot| slot.clone()) {
            None => {
                ui.spinner();
            }
            Some(Ok(models)) => {
                egui::ComboBox::from_id_salt("ollama-models")
                    .selected_text(crate::i18n::tr("Choose model"))
                    .show_ui(ui, |ui| {
                        for model in models {
                            ui.selectable_value(
                                &mut self.commit_ai.ollama_model,
                                model.clone(),
                                model,
                            );
                        }
                    });
            }
            Some(Err(error)) => {
                ui.colored_label(Tokens::get(ui.ctx()).danger, crate::i18n::tr(&error));
            }
        }
    }

    /// The zoom slider and its Apply button: the zoom changes once applied, not while the
    /// slider moves (the slider would move under the pointer as the window rescales).
    fn zoom(ui: &mut Ui, value: &mut f32) {
        let id = ui.id().with("zoom-draft");
        let mut draft = ui
            .data(|d| d.get_temp::<(f32, f32)>(id))
            .filter(|(saved, _)| saved == value)
            .map_or(*value, |(_, draft)| draft);
        ui.horizontal(|ui| {
            slider(ui, &mut draft, 0.7..=2.0, 0.05, SliderUnit::Percent);
            let pending = (draft - *value).abs() > 0.001;
            if ui
                .add_enabled(pending, egui::Button::new(crate::i18n::tr("Apply")))
                .clicked()
            {
                *value = draft;
            }
            if pending
                && ui
                    .add(egui::Button::new(crate::i18n::tr("Cancel")).frame(false))
                    .clicked()
            {
                draft = *value;
            }
        });
        ui.data_mut(|d| {
            if draft == *value {
                d.remove::<(f32, f32)>(id);
            } else {
                d.insert_temp(id, (*value, draft));
            }
        });
    }

    fn monitor_scale_ui(&mut self, ui: &mut Ui, monitor: Option<MonitorResolution>) {
        ui.vertical(|ui| {
            if let Some(resolution) = monitor {
                let label = resolution.label();
                ui.label(crate::i18n::message(
                    "Current monitor: {resolution}",
                    &[("resolution", &label)],
                ));
                if !self
                    .monitor_scales
                    .iter()
                    .any(|scale| scale.resolution == resolution)
                    && ui
                        .button(crate::i18n::tr("Add current resolution"))
                        .clicked()
                {
                    let zoom = self.zoom_for_monitor(None);
                    self.monitor_scales.push(MonitorScale { resolution, zoom });
                    self.monitor_scales.sort_by_key(|scale| scale.resolution);
                }
            } else {
                ui.label(crate::i18n::tr("Current monitor resolution unavailable"));
            }

            self.monitor_scales.retain_mut(|scale| {
                let mut remove = false;
                let id = ui
                    .id()
                    .with((scale.resolution.width, scale.resolution.height));
                ui.push_id(id, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(scale.resolution.label());
                        Self::zoom(ui, &mut scale.zoom);
                        remove = ui.button(crate::i18n::tr("Remove")).clicked();
                    });
                    if remove {
                        ui.data_mut(|d| d.remove::<(f32, f32)>(ui.id().with("zoom-draft")));
                    }
                });
                !remove
            });
        });
    }

    /// ramal's code styles as cards, the VS Code themes imported below them.
    fn themes(&mut self, ui: &mut Ui) {
        let t = Tokens::get(ui.ctx());
        egui::Grid::new("settings-themes")
            .num_columns(2)
            .spacing([12.0, 12.0])
            .show(ui, |ui| {
                for (i, style) in SyntaxStyle::ALL.into_iter().enumerate() {
                    let chosen = self.theme == CodeTheme::Builtin(style);
                    let card = Card {
                        label: style.label(),
                        theme: style.theme(t.dark()),
                        background: t.dock,
                        text: t.text,
                    };
                    if card.ui(ui, chosen, false).0.clicked() {
                        self.theme = CodeTheme::Builtin(style);
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        ui.add_space(12.0);
        self.import_button(ui);

        if self.imported_themes.is_empty() {
            return;
        }
        ui.add_space(14.0);
        ui.label(
            RichText::new(crate::i18n::tr("VS CODE THEMES"))
                .font(theme::semibold(10.5))
                .color(t.text_faint),
        );
        ui.label(
            RichText::new(crate::i18n::tr(
                "A VS Code theme colours the whole window, not just the code.",
            ))
            .color(t.text_faint)
            .small(),
        );
        ui.add_space(4.0);
        let mut remove = None;
        egui::Grid::new("settings-vscode-themes")
            .num_columns(2)
            .spacing([12.0, 12.0])
            .show(ui, |ui| {
                for (i, info) in self.imported_themes.iter().enumerate() {
                    let name = &info.name;
                    let chosen = self.theme == CodeTheme::VsCode(name.clone());
                    let (resp, removed) = match vscode::color_theme(info) {
                        Some(vs) => Card {
                            label: name,
                            theme: &vs.syntax,
                            background: vs.color("editor.background").unwrap_or(t.dock),
                            text: vs.color("editor.foreground").unwrap_or(t.text),
                        }
                        .ui(ui, chosen, true),
                        None => missing_card(ui, name),
                    };
                    if resp.clicked() {
                        self.theme = CodeTheme::VsCode(name.clone());
                    }
                    if removed {
                        remove = Some(i);
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        if let Some(i) = remove {
            let info = self.imported_themes.remove(i);
            if self.theme == CodeTheme::VsCode(info.name) {
                self.theme = CodeTheme::default();
            }
        }
    }

    /// "Import VS Code themes": a list of the colour themes installed in VS Code; picking one
    /// adds it to the VS Code themes.
    fn import_button(&mut self, ui: &mut Ui) {
        let t = Tokens::get(ui.ctx());
        let resp = ui.button(crate::i18n::tr("Import VS Code themes…"));
        egui::Popup::menu(&resp)
            .style(theme::menu_style)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let installed = vscode::color_themes();
                if installed.is_empty() {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(16, 4))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(crate::i18n::tr("No VS Code themes found"))
                                    .color(t.text_faint),
                            );
                        });
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        ui.set_width(280.0);
                        for info in installed {
                            let imported = self.imported_themes.iter().any(|t| t.name == info.name);
                            let kind = if info.dark { "dark" } else { "light" };
                            let label = ui.add_enabled(
                                !imported,
                                egui::Button::new(&info.name)
                                    .right_text(RichText::new(kind).color(t.text_faint).small())
                                    .frame(false)
                                    .min_size(egui::vec2(280.0, 0.0)),
                            );
                            if label.clicked() {
                                self.imported_themes.push(info);
                            }
                        }
                    });
            });
    }
}

/// A theme's preview in the settings: its name over the sample code in its colours.
struct Card<'a> {
    label: &'a str,
    theme: &'a syntect::highlighting::Theme,
    background: egui::Color32,
    text: egui::Color32,
}

const CARD_W: f32 = 312.0;

impl Card<'_> {
    /// Draws it, the chosen one outlined; with `removable`, a button to remove it shows on
    /// hover. Returns its response and whether it was removed.
    fn ui(&self, ui: &mut Ui, chosen: bool, removable: bool) -> (egui::Response, bool) {
        let t = Tokens::get(ui.ctx());
        let font = egui::FontId::monospace(11.0);
        let mut job = egui::text::LayoutJob::default();
        let lines = crate::repo::highlight::highlight_with(
            "sample.rs",
            self.theme,
            SAMPLE.lines(),
            self.text,
        )
        .unwrap_or_default();
        for (n, spans) in lines.iter().enumerate() {
            if n > 0 {
                job.append("\n", 0.0, egui::TextFormat::simple(font.clone(), self.text));
            }
            for (color, text) in spans {
                job.append(text, 0.0, egui::TextFormat::simple(font.clone(), *color));
            }
        }
        let galley = ui.painter().layout_job(job);
        let size = egui::vec2(CARD_W, galley.size().y + 42.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        card_frame(ui, rect, &resp, chosen, self.background);
        let p = ui.painter();
        let label = if chosen {
            self.text
        } else {
            self.text.gamma_multiply(0.75)
        };
        p.with_clip_rect(rect.shrink(2.0)).text(
            rect.left_top() + egui::vec2(12.0, 10.0),
            egui::Align2::LEFT_TOP,
            self.label,
            theme::semibold(12.0),
            label,
        );
        p.with_clip_rect(rect.shrink(2.0)).galley(
            rect.left_top() + egui::vec2(12.0, 32.0),
            galley,
            self.text,
        );
        let mut removed = false;
        if removable && ui.rect_contains_pointer(rect) {
            let close = egui::Rect::from_center_size(
                rect.right_top() + egui::vec2(-16.0, 16.0),
                egui::vec2(20.0, 20.0),
            );
            let x = ui.interact(close, resp.id.with("remove"), egui::Sense::click());
            let color = if x.hovered() { self.text } else { t.text_faint };
            crate::icons::paint(ui, close, "x", 14.0, color);
            removed = x.on_hover_text(crate::i18n::tr("Remove")).clicked();
        }
        (resp, removed)
    }
}

/// An imported theme VS Code no longer has: a card saying so, to remove it.
fn missing_card(ui: &mut Ui, name: &str) -> (egui::Response, bool) {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(CARD_W, 60.0), egui::Sense::hover());
    card_frame(ui, rect, &resp, false, t.dock);
    ui.painter().text(
        rect.left_top() + egui::vec2(12.0, 10.0),
        egui::Align2::LEFT_TOP,
        format!("{name}\nnot found in VS Code"),
        egui::FontId::proportional(12.0),
        t.text_faint,
    );
    let close = egui::Rect::from_center_size(
        rect.right_top() + egui::vec2(-16.0, 16.0),
        egui::vec2(20.0, 20.0),
    );
    let x = ui.interact(close, resp.id.with("remove"), egui::Sense::click());
    crate::icons::paint(ui, close, "x", 14.0, t.text_faint);
    let removed = x.on_hover_text(crate::i18n::tr("Remove")).clicked();
    (resp, removed)
}

fn card_frame(ui: &Ui, rect: egui::Rect, resp: &egui::Response, chosen: bool, fill: egui::Color32) {
    let t = Tokens::get(ui.ctx());
    let stroke = if chosen {
        egui::Stroke::new(2.0, t.accent)
    } else if resp.hovered() {
        egui::Stroke::new(1.0, t.text_faint)
    } else {
        egui::Stroke::new(1.0, t.field_border)
    };
    ui.painter()
        .rect(rect, t.radius, fill, stroke, egui::StrokeKind::Inside);
}

#[cfg(test)]
mod wsl_tests {
    use super::{MonitorResolution, MonitorScale, RepoGitSettings, Settings, SettingsArchive};

    #[test]
    fn monitor_resolution_uses_pixels_across_dpi_and_app_zoom() {
        let full_hd = MonitorResolution {
            width: 1920,
            height: 1080,
        };
        let uhd = MonitorResolution {
            width: 3840,
            height: 2160,
        };
        let mut settings = Settings::default();
        settings.monitor_scales = vec![
            MonitorScale {
                resolution: full_hd,
                zoom: 0.9,
            },
            MonitorScale {
                resolution: uhd,
                zoom: 1.4,
            },
        ];

        let mut previous_zoom = 1.0;
        for (physical_size, native_scale, expected) in [
            (egui::vec2(3840.0, 2160.0), 1.5, 1.4),
            (egui::vec2(1920.0, 1080.0), 1.5, 0.9),
            (egui::vec2(3840.0, 2160.0), 1.25, 1.4),
            (egui::vec2(2560.0, 1440.0), 1.0, 1.0),
        ] {
            let viewport = egui::ViewportInfo {
                monitor_size: Some(physical_size / (native_scale * previous_zoom)),
                native_pixels_per_point: Some(native_scale),
                ..Default::default()
            };
            previous_zoom = settings
                .zoom_for_monitor(MonitorResolution::from_viewport(&viewport, previous_zoom));
            assert_eq!(previous_zoom, expected);
        }
        let missing =
            MonitorResolution::from_viewport(&egui::ViewportInfo::default(), previous_zoom);
        assert_eq!(missing, None);
        assert_eq!(settings.zoom_for_monitor(missing), settings.ui_scale);
    }

    #[test]
    fn portable_archive_preserves_machine_settings_and_validates_input()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut source = Settings::default();
        source.monitor_scales.push(MonitorScale {
            resolution: MonitorResolution {
                width: 3840,
                height: 2160,
            },
            zoom: 1.35,
        });
        source.branch_priorities = vec!["feature/*".into(), "main".into()];
        source.git_program = "secret-path".into();
        source.commit_ai.instructions = "concise".into();
        let archive = SettingsArchive::from_settings(&source, crate::theme::ThemeKind::default())?;
        let encoded = serde_json::to_string(&archive)?;
        assert!(!encoded.contains("secret-path"));
        assert!(!encoded.contains("repository_git"));
        let mut target = Settings::default();
        target.git_program = "local-git".into();
        target.repository_git.push(RepoGitSettings::default());
        let (imported, _) = serde_json::from_str::<SettingsArchive>(&encoded)?.apply(&target)?;
        assert_eq!(imported.branch_priorities, source.branch_priorities);
        assert_eq!(imported.monitor_scales, source.monitor_scales);
        assert_eq!(imported.commit_ai.instructions, "concise");
        assert_eq!(imported.git_program, "local-git");
        assert_eq!(imported.repository_git, target.repository_git);
        let mut legacy: SettingsArchive = serde_json::from_str(&encoded)?;
        legacy.settings.remove("monitor_scales");
        let (from_legacy, _) = legacy.apply(&imported)?;
        assert_eq!(from_legacy.monitor_scales, imported.monitor_scales);
        let mut invalid: SettingsArchive = serde_json::from_str(&encoded)?;
        invalid.version = 2;
        assert!(invalid.apply(&target).is_err());
        let mut invalid: SettingsArchive = serde_json::from_str(&encoded)?;
        invalid
            .settings
            .insert("git_program".into(), "attacker".into());
        assert!(invalid.apply(&target).is_err());
        Ok(())
    }

    #[test]
    fn wsl_integration_is_opt_in_and_persisted() -> Result<(), serde_json::Error> {
        let old_settings: Settings = serde_json::from_str("{}")?;
        assert!(!old_settings.wsl_integration);
        let enabled = Settings {
            wsl_integration: true,
            ..old_settings
        };
        let restored: Settings = serde_json::from_str(&serde_json::to_string(&enabled)?)?;
        assert!(restored.wsl_integration);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_model_picker_does_not_query_until_refreshed() {
        type Lookup = std::sync::Arc<
            std::sync::Mutex<Option<Result<Vec<crate::commit_ai::ModelOption>, String>>>,
        >;
        for (provider, id) in [
            (crate::commit_ai::Provider::Codex, "codex-model-lookup"),
            (crate::commit_ai::Provider::Copilot, "copilot-model-lookup"),
        ] {
            let ctx = egui::Context::default();
            let mut settings = Settings::default();
            settings.commit_ai.provider = provider;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                settings.cli_models(ui);
            });
            output.textures_delta.clear();
            assert!(
                ctx.data(|data| data.get_temp::<Lookup>(egui::Id::new(id)))
                    .is_none()
            );
        }
    }

    #[test]
    fn repository_git_settings_round_trip_and_old_settings_default_to_auto()
    -> Result<(), serde_json::Error> {
        let mut settings: Settings = serde_json::from_str("{}")?;
        assert!(settings.repository_git.is_empty());
        settings.repository_git.push(RepoGitSettings {
            path: "test-repo".into(),
            mode: RepoGitMode::Wsl,
            distribution: "Ubuntu".into(),
            ssh_config: "/home/me/.ssh/work".into(),
            ..Default::default()
        });
        let restored: Settings = serde_json::from_str(&serde_json::to_string(&settings)?)?;
        assert_eq!(restored.repository_git, settings.repository_git);
        Ok(())
    }

    #[test]
    fn commit_row_colouring_defaults_off_and_is_saved() -> Result<(), serde_json::Error> {
        let mut settings: Settings = serde_json::from_str("{}")?;
        assert!(!settings.color_commit_rows);
        settings.color_commit_rows = true;
        let saved = serde_json::to_string(&settings)?;
        assert!(serde_json::from_str::<Settings>(&saved)?.color_commit_rows);
        Ok(())
    }

    #[test]
    fn branch_timeline_setting_round_trips_and_old_settings_enable_it()
    -> Result<(), serde_json::Error> {
        let mut settings: Settings = serde_json::from_str("{}")?;
        assert!(settings.show_branch_timeline);
        settings.show_branch_timeline = false;
        let restored: Settings = serde_json::from_str(&serde_json::to_string(&settings)?)?;
        assert!(!restored.show_branch_timeline);
        Ok(())
    }
}
