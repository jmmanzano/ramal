//! Window shell: git check, browser-like tabs, the start page and cloning.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use egui::{Align2, Key, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::askpass;
use crate::code_theme::{self, CodeColors, SyntaxStyle};
use crate::fetch_schedule;
use crate::git;
use crate::icons;
use crate::repo::{BranchFilter, RepoTab};
use crate::settings::{CodeTheme, MonitorResolution, Settings};
use crate::tab_look::{self, TabLook};
use crate::theme::{self, ThemeKind, Tokens};
use crate::update;
use crate::vscode;

const TAB_H: f32 = 40.0;

/// Set by `main` when the window was closed maximized: it opens restored and is maximized once
/// it shows its first frame. Created maximized, winit shows the hidden window for an instant
/// (`ShowWindow(SW_MAXIMIZE)`) before anything is painted, a white flash on Windows.
pub static MAXIMIZE_WHEN_SHOWN: AtomicBool = AtomicBool::new(false);

/// What survives a restart.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    open: Vec<PathBuf>,
    active: usize,
    recent: Vec<PathBuf>,
    repository_tags: BTreeMap<PathBuf, String>,
    tag_looks: BTreeMap<String, TabLook>,
    theme: ThemeKind,
    clone_parent: Option<PathBuf>,
    last_repo_folder: Option<PathBuf>,
    settings: Settings,
    /// Unix time of the last update check.
    update_checked: i64,
    /// A release the user chose to skip.
    skipped_version: String,
    /// Repository tabs given their own icon or colour.
    tab_looks: BTreeMap<PathBuf, TabLook>,
    /// Branches hidden from or soloed in each repository's graph.
    branch_filters: BTreeMap<PathBuf, BranchFilter>,
    help: crate::manual::HelpState,
}

enum Tab {
    /// The start page ("new tab"): open, create or clone a repository.
    Home,
    Repo(Box<RepoTab>),
    Settings,
}

struct CloneForm {
    url: String,
    parent: String,
    name: String,
    /// The user typed a name; stop deriving it from the URL.
    name_edited: bool,
    error: Option<String>,
    focus: bool,
    /// The remote asked for a username and password / token.
    auth: bool,
    username: String,
    password: String,
}

pub struct App {
    audit_ctx: egui::Context,
    deferred_repos: Vec<PathBuf>,
    deferred_active: Option<usize>,
    git_version: Result<String, String>,
    tabs: Vec<Tab>,
    diff_windows: Vec<Box<crate::repo::RepoTab>>,
    active: usize,
    /// Repositories of a group just opened, waiting their turn to fetch (staggered).
    fetch_queue: VecDeque<PathBuf>,
    fetch_next: Option<std::time::Instant>,
    recent: Vec<PathBuf>,
    repository_tags: BTreeMap<PathBuf, String>,
    tag_looks: BTreeMap<String, TabLook>,
    theme: ThemeKind,
    clone_parent: Option<PathBuf>,
    last_repo_folder: Option<PathBuf>,
    error: Option<String>,
    was_focused: bool,
    clone_form: Option<CloneForm>,
    /// A clone running in the background: (destination, result).
    cloning: Option<(PathBuf, Receiver<Result<(), String>>)>,
    /// The form of the running clone, back on screen if it needs credentials.
    cloning_form: Option<CloneForm>,
    /// A newer release than this build.
    update: Option<update::Release>,
    update_rx: Option<Receiver<Result<update::Release, String>>>,
    update_check_channel: update::UpdateChannel,
    update_checked: i64,
    skipped_version: String,
    tab_looks: BTreeMap<PathBuf, TabLook>,
    branch_filters: BTreeMap<PathBuf, BranchFilter>,
    settings: Settings,
    settings_notice: Option<(String, bool)>,
    settings_tab: crate::settings::SettingsTab,
    monitor_resolution: Option<MonitorResolution>,
    applied_ui_scale: Option<f32>,
    pending_import: Option<(Settings, ThemeKind)>,
    confirm_settings_reset: bool,
    ssh_manager: crate::ssh_manager::SshManager,
    git_config: crate::git_config::Editor,
    manual_open: bool,
    manual_help: crate::manual::HelpState,
    help_window_open: bool,
    palette: Option<Palette>,
    toasts: Vec<Toast>,
    tab_drag: Option<TabDrag>,
    /// A question from ssh on screen, with what is typed in answer.
    askpass: Option<(askpass::Request, String)>,
    /// Tabs closed, latest last, with where they were: Ctrl+Shift+T opens them again.
    closed: Vec<(Closed, usize)>,
}

/// A tab closed, as it can be opened again.
enum Closed {
    Repo(PathBuf),
    Settings,
}

/// How many closed tabs are remembered.
const MAX_CLOSED: usize = 20;

/// A tab being dragged along the strip.
#[derive(Clone, Copy)]
struct TabDrag {
    /// Its index when the drag started.
    from: usize,
    /// Where the pointer holds it, from its left edge.
    grab: f32,
}

/// Seconds tabs take to slide into their place.
const TAB_SLIDE: f32 = 0.15;

/// The command palette (Ctrl+P): type to filter, Enter runs.
struct Palette {
    query: String,
    selected: usize,
    focus: bool,
}

struct Toast {
    text: String,
    error: bool,
    until: std::time::Instant,
}

/// What a palette entry does outside the open repository.
enum AppCommand {
    NewTab,
    ReopenTab,
    Open,
    Create,
    Clone,
    Settings,
    Manual,
    Situations,
    Theme(ThemeKind),
}

enum Entry {
    App(AppCommand),
    /// Index into the active repository's palette items.
    Repo(usize),
}

impl App {
    /// `open_arg`: a repository passed on the command line, opened (or focused) on start.
    pub fn new(cc: &eframe::CreationContext<'_>, open_arg: Option<PathBuf>) -> Self {
        let saved: Saved = cc
            .storage
            .and_then(|s| eframe::get_value(s, eframe::APP_KEY))
            .unwrap_or_default();
        let ctx = &cc.egui_ctx;
        crate::enterprise::initialize(ctx);
        egui_extras::install_image_loaders(ctx);
        askpass::init(ctx);
        theme::install_fonts(ctx);
        saved.settings.set(ctx);
        git::configure_backend(
            &saved.settings.git_program,
            "",
            &saved.settings.repository_git,
        );
        crate::desktop_entry::refresh();

        let mut app = Self {
            audit_ctx: ctx.clone(),
            deferred_repos: Vec::new(),
            deferred_active: None,
            git_version: git::version(),
            tabs: Vec::new(),
            diff_windows: Vec::new(),
            active: 0,
            fetch_queue: VecDeque::new(),
            fetch_next: None,
            recent: saved.recent,
            repository_tags: saved.repository_tags,
            tag_looks: saved.tag_looks,
            theme: saved.theme,
            clone_parent: saved.clone_parent,
            last_repo_folder: saved.last_repo_folder,
            settings: saved.settings.clone(),
            settings_notice: None,
            settings_tab: Default::default(),
            monitor_resolution: None,
            applied_ui_scale: None,
            pending_import: None,
            confirm_settings_reset: false,
            ssh_manager: crate::ssh_manager::SshManager::default(),
            git_config: crate::git_config::Editor::default(),
            manual_open: false,
            manual_help: saved.help,
            help_window_open: false,
            palette: None,
            toasts: Vec::new(),
            tab_drag: None,
            askpass: None,
            closed: Vec::new(),
            error: None,
            was_focused: true,
            clone_form: None,
            cloning: None,
            cloning_form: None,
            update: None,
            update_rx: None,
            update_check_channel: saved.settings.update_channel,
            update_checked: saved.update_checked,
            skipped_version: saved.skipped_version,
            tab_looks: saved.tab_looks,
            branch_filters: saved.branch_filters,
        };
        app.apply_theme(ctx);
        if !crate::enterprise::access_blocked(ctx)
            && crate::enterprise::permissions(ctx).updates
            && saved.settings.check_updates
            && git::now() - saved.update_checked > update::INTERVAL
        {
            let (tx, rx) = channel();
            let ctx2 = ctx.clone();
            let channel = saved.settings.update_channel;
            std::thread::spawn(move || {
                let _ = tx.send(update::latest(channel));
                ctx2.request_repaint();
            });
            app.update_rx = Some(rx);
        }
        for path in saved.open {
            if path.is_dir() {
                if crate::enterprise::access_blocked(ctx) {
                    app.deferred_repos.push(path);
                    continue;
                }
                let filter = app.branch_filters.get(&path).cloned().unwrap_or_default();
                app.tabs
                    .push(Tab::Repo(Box::new(RepoTab::with_filter(path, filter, ctx))));
            }
        }
        if !app.deferred_repos.is_empty() {
            app.deferred_active = Some(saved.active);
        }
        if app.tabs.is_empty() {
            app.tabs.push(Tab::Home);
        }
        app.active = saved.active.min(app.tabs.len() - 1);
        if let Some(path) = open_arg {
            app.open_repo(&path, ctx);
        }
        app
    }

    /// Opens `path` as the start page's "Open" button does (for `examples/ui_shot.rs`).
    pub fn open_tab(&mut self, path: &Path, ctx: &egui::Context) {
        self.open_repo(path, ctx);
    }

    /// Opens `path` in the active tab if it's a start page, otherwise in a new tab.
    fn open_repo(&mut self, path: &Path, ctx: &egui::Context) {
        if crate::enterprise::access_blocked(ctx) {
            if !self.deferred_repos.iter().any(|p| p == path) {
                self.deferred_repos.push(path.to_owned());
            }
            return;
        }
        let root = match git::toplevel(path) {
            Ok(root) => root,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        let root = strip_verbatim(root);
        self.last_repo_folder = root.parent().map(Path::to_path_buf);
        self.remember(&root);
        self.error = None;

        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| matches!(t, Tab::Repo(r) if r.path == root))
        {
            self.active = i;
            return;
        }
        let filter = self.branch_filters.get(&root).cloned().unwrap_or_default();
        let tab = Tab::Repo(Box::new(RepoTab::with_filter(root, filter, ctx)));
        if matches!(self.tabs.get(self.active), Some(Tab::Home)) {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
    }

    fn pick_existing(&mut self, ctx: &egui::Context) {
        match crate::desktop_integration::pick_folder(
            crate::i18n::tr("Open a git repository"),
            self.settings.wsl_integration,
            self.last_repo_folder
                .as_deref()
                .or(self.clone_parent.as_deref()),
        ) {
            Ok(Some(dir)) => self.open_repo(&dir, ctx),
            Ok(None) => {}
            Err(e) => self.error = Some(e),
        }
    }

    fn pick_new(&mut self, ctx: &egui::Context) {
        let dir = match crate::desktop_integration::pick_folder(
            crate::i18n::tr("Choose a folder for the new repository"),
            self.settings.wsl_integration,
            self.last_repo_folder
                .as_deref()
                .or(self.clone_parent.as_deref()),
        ) {
            Ok(Some(dir)) => dir,
            Ok(None) => return,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        // Already the root of a repository: just open it rather than re-initialising.
        if let Ok(root) = git::toplevel(&dir)
            && same_path(&root, &dir)
        {
            self.open_repo(&dir, ctx);
            return;
        }
        match git::init(&dir) {
            Ok(()) => self.open_repo(&dir, ctx),
            Err(e) => self.error = Some(format!("git init failed: {e}")),
        }
    }

    fn start_clone(&mut self) {
        let parent = self
            .last_repo_folder
            .clone()
            .or_else(|| self.clone_parent.clone())
            .or_else(|| {
                self.recent
                    .first()
                    .and_then(|p| p.parent())
                    .map(Path::to_path_buf)
            })
            .or_else(home_dir)
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.clone_form = Some(CloneForm {
            url: String::new(),
            parent,
            name: String::new(),
            name_edited: false,
            error: None,
            focus: true,
            auth: false,
            username: String::new(),
            password: String::new(),
        });
    }

    /// Opens the tab closed last again, where it was (Ctrl+Shift+T).
    fn reopen_tab(&mut self, ctx: &egui::Context) {
        let Some((closed, at)) = self.closed.pop() else {
            return;
        };
        let tab = match closed {
            Closed::Settings => {
                if let Some(i) = self.tabs.iter().position(|t| matches!(t, Tab::Settings)) {
                    self.active = i;
                    return;
                }
                Tab::Settings
            }
            Closed::Repo(path) => {
                if let Some(i) = self
                    .tabs
                    .iter()
                    .position(|t| matches!(t, Tab::Repo(r) if r.path == path))
                {
                    self.active = i;
                    return;
                }
                if !path.is_dir() {
                    return self.reopen_tab(ctx);
                }
                let filter = self.branch_filters.get(&path).cloned().unwrap_or_default();
                Tab::Repo(Box::new(RepoTab::with_filter(path, filter, ctx)))
            }
        };
        // A lone start page gives its place up.
        if self.tabs.len() == 1 && matches!(self.tabs.first(), Some(Tab::Home)) {
            self.tabs.clear();
        }
        let at = at.min(self.tabs.len());
        self.tabs.insert(at, tab);
        self.active = at;
    }

    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if let Some(Tab::Repo(repo)) = self.tabs.get_mut(i)
            && repo.guard_editor_close()
        {
            self.active = i;
            return;
        }
        let closed = match self.tabs.remove(i) {
            Tab::Repo(r) => {
                // Its graph filter outlives the tab.
                if r.graph_filter.is_active() {
                    self.branch_filters
                        .insert(r.path.clone(), r.graph_filter.clone());
                } else {
                    self.branch_filters.remove(&r.path);
                }
                Some(Closed::Repo(r.path.clone()))
            }
            Tab::Settings => Some(Closed::Settings),
            Tab::Home => None,
        };
        if let Some(closed) = closed {
            self.closed.push((closed, i));
            if self.closed.len() > MAX_CLOSED {
                self.closed.remove(0);
            }
        }
        if self.tabs.is_empty() {
            self.tabs.push(Tab::Home);
        }
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
    }

    /// Moves tab `from` to index `to`; the same tab stays active.
    fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = if self.active == from {
            to
        } else if from < self.active && to >= self.active {
            self.active - 1
        } else if from > self.active && to <= self.active {
            self.active + 1
        } else {
            self.active
        };
    }

    fn new_tab(&mut self) {
        self.tabs.push(Tab::Home);
        self.active = self.tabs.len() - 1;
    }

    fn set_theme(&mut self, ctx: &egui::Context, kind: ThemeKind) {
        self.theme = kind;
        self.apply_theme(ctx);
    }

    /// Applies the themes chosen: a VS Code one colours the whole window and the code; with
    /// ramal's own, the window takes the look picked in the theme menu and code the style
    /// picked in the settings. Open diffs are coloured again.
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let vs = self.settings.vscode_theme().and_then(vscode::color_theme);
        let (tokens, colors) = match vs {
            Some(vs) => (Tokens::with_vscode(&vs), CodeColors::VsCode(vs)),
            None => (
                Tokens::for_kind(self.theme),
                CodeColors::Builtin(match &self.settings.theme {
                    CodeTheme::Builtin(style) => *style,
                    CodeTheme::VsCode(_) => SyntaxStyle::default(),
                }),
            ),
        };
        code_theme::set_current(colors);
        theme::apply(ctx, tokens);
        for tab in &mut self.tabs {
            if let Tab::Repo(r) = tab {
                r.recolor(ctx);
            }
        }
    }

    /// PhotoCraft-style document tabs on a dark strip, `+` after them, the theme menu at the end.
    /// A tab can be dragged along the strip, the others sliding out of its way.
    fn tab_strip(&mut self, ui: &mut Ui) {
        let t = Tokens::get(ui.ctx());
        let mut select = None;
        let mut close = None;
        let mut add = false;
        let mut restyle = None;
        let default_look = TabLook::default();
        let mut moved = None;
        ui.horizontal(|ui| {
            const GAP: f32 = 1.0;
            ui.spacing_mut().item_spacing.x = GAP;
            let ctx = ui.ctx().clone();
            let n = self.tabs.len();
            // Each tab's title and width.
            let titles: Vec<_> = self
                .tabs
                .iter()
                .enumerate()
                .map(|(i, tab)| {
                    let active = i == self.active;
                    let title = match tab {
                        Tab::Home => crate::i18n::tr("New tab").to_owned(),
                        Tab::Repo(r) => r.name.clone(),
                        Tab::Settings => crate::i18n::tr("Settings").to_owned(),
                    };
                    let font = if active {
                        theme::medium(12.5)
                    } else {
                        egui::FontId::proportional(12.5)
                    };
                    let color = if active { t.text } else { t.text_dim };
                    let galley = ui.painter().layout_no_wrap(title, font, color);
                    let subtitle = match tab {
                        Tab::Repo(repo) => repo.company_name.as_ref().map(|name| {
                            ui.painter().layout_no_wrap(
                                name.clone(),
                                egui::FontId::proportional(10.0),
                                t.text_faint,
                            )
                        }),
                        _ => None,
                    };
                    let text_width = subtitle
                        .as_ref()
                        .map_or(galley.size().x, |s| s.size().x.max(galley.size().x));
                    let w = (text_width + 66.0).clamp(110.0, 260.0);
                    (galley, color, w, subtitle)
                })
                .collect();
            let width = |i: usize| titles.get(i).map_or(0.0, |g| g.2);
            let total: f32 = titles.iter().map(|g| g.2 + GAP).sum::<f32>() - GAP;
            let (strip, _) = ui.allocate_exact_size(vec2(total.max(0.0), TAB_H), Sense::hover());

            // The dragged tab follows the pointer; the slot it would drop into is where its
            // middle is among the others.
            let dragged = self.tab_drag.filter(|d| d.from < n).and_then(|d| {
                let x = ctx.pointer_interact_pos()?.x - d.grab;
                let max = (strip.right() - width(d.from)).max(strip.left());
                Some((d.from, x.clamp(strip.left(), max)))
            });
            let mut order: Vec<usize> = (0..n).collect();
            if let Some((from, x)) = dragged {
                let middle = x + width(from) / 2.0;
                let mut left = strip.left();
                let mut slot = 0;
                for j in (0..n).filter(|&j| j != from) {
                    if left + width(j) / 2.0 < middle {
                        slot += 1;
                    }
                    left += width(j) + GAP;
                }
                order.retain(|&j| j != from);
                order.insert(slot, from);
                if !ctx.input(|i| i.pointer.primary_down()) {
                    moved = Some((from, slot));
                }
            }
            let mut place = vec![strip.left(); n];
            let mut x = strip.left();
            for &j in &order {
                if let Some(p) = place.get_mut(j) {
                    *p = x;
                }
                x += width(j) + GAP;
            }

            // The dragged tab is drawn last, over the others.
            let dragging = dragged.map(|(from, _)| from);
            let paint_order = (0..n).filter(|&j| Some(j) != dragging).chain(dragging);
            let mut homes = 0;
            let ids: Vec<egui::Id> = self
                .tabs
                .iter()
                .map(|tab| match tab {
                    Tab::Repo(r) => egui::Id::new(("tab", &r.path)),
                    Tab::Home => {
                        homes += 1;
                        egui::Id::new(("tab-home", homes))
                    }
                    Tab::Settings => egui::Id::new("tab-settings"),
                })
                .collect();
            for i in paint_order {
                let (Some(tab), Some((galley, color, w, subtitle)), Some(&id)) =
                    (self.tabs.get(i), titles.get(i), ids.get(i))
                else {
                    continue;
                };
                let (galley, color, w) = (galley.clone(), *color, *w);
                let active = i == self.active;
                let (tooltip, busy) = match tab {
                    Tab::Home => (
                        crate::i18n::tr("Open, create or clone a repository").to_owned(),
                        false,
                    ),
                    Tab::Repo(r) => (r.path.display().to_string(), r.is_busy()),
                    Tab::Settings => (crate::i18n::tr("Settings").to_owned(), false),
                };
                let x = match dragged {
                    Some((from, x)) if from == i => {
                        ctx.animate_value_with_time(id.with("x"), x, 0.0)
                    }
                    _ => ctx.animate_value_with_time(
                        id.with("x"),
                        place.get(i).copied().unwrap_or(strip.left()),
                        TAB_SLIDE,
                    ),
                };
                let rect = Rect::from_min_size(pos2(x, strip.top()), vec2(w, TAB_H));
                let resp = ui.interact(rect, id, Sense::click_and_drag());
                // By the pointer, not `hovered()`: over the close button, that one has the hover.
                let hovered = dragging.is_none() && ui.rect_contains_pointer(rect);
                let look = match tab {
                    Tab::Repo(r) => effective_repo_look(
                        &r.path,
                        &self.repository_tags,
                        &self.tag_looks,
                        &self.tab_looks,
                    )
                    .unwrap_or(&default_look),
                    Tab::Home | Tab::Settings => &default_look,
                };
                let accent = look.color.color(&t);
                let p = ui.painter();
                if dragging == Some(i) && !active {
                    // Opaque, so the tabs it passes over don't show through.
                    p.rect_filled(rect, 0.0, t.hover);
                }
                if active {
                    p.rect_filled(rect, 0.0, t.chrome);
                    p.line_segment(
                        [
                            rect.left_top() + vec2(0.0, 1.0),
                            rect.right_top() + vec2(0.0, 1.0),
                        ],
                        Stroke::new(2.0, accent),
                    );
                } else if hovered {
                    p.rect_filled(rect, 0.0, t.hover.gamma_multiply(0.6));
                }
                let y = rect.center().y;
                let icon = match tab {
                    Tab::Home => "plus",
                    Tab::Settings => "settings",
                    Tab::Repo(_) => look.icon(),
                };
                // A chosen colour also marks the tab when it is in the background.
                let icon_tint = if active {
                    accent
                } else if look.color != tab_look::TabColor::default() {
                    accent.gamma_multiply(0.75)
                } else {
                    t.text_faint
                };
                icons::paint(
                    ui,
                    Rect::from_center_size(pos2(rect.left() + 18.0, y), vec2(16.0, 16.0)),
                    icon,
                    14.0,
                    icon_tint,
                );
                let text_clip = Rect::from_min_max(
                    pos2(rect.left() + 32.0, rect.top()),
                    pos2(rect.right() - 28.0, rect.bottom()),
                );
                let subtitle_height = subtitle.as_ref().map_or(0.0, |s| s.size().y + 1.0);
                let title_height = galley.size().y;
                ui.painter().with_clip_rect(text_clip).galley(
                    pos2(text_clip.left(), y - (title_height + subtitle_height) / 2.0),
                    galley,
                    color,
                );
                if let Some(subtitle) = subtitle {
                    ui.painter().with_clip_rect(text_clip).galley(
                        pos2(
                            text_clip.left(),
                            y - (title_height + subtitle_height) / 2.0 + title_height + 1.0,
                        ),
                        subtitle.clone(),
                        t.text_faint,
                    );
                }

                let close_rect =
                    Rect::from_center_size(pos2(rect.right() - 15.0, y), vec2(18.0, 18.0));
                if busy {
                    egui::Spinner::new().size(11.0).paint_at(ui, close_rect);
                } else {
                    // Always there to click; drawn on the active tab and the one under the pointer.
                    let c = ui.interact(close_rect, resp.id.with("close"), Sense::click());
                    if active || hovered {
                        if c.hovered() {
                            ui.painter().rect_filled(close_rect, t.radius_sm, t.pressed);
                        }
                        icons::paint(
                            ui,
                            close_rect,
                            "x",
                            12.0,
                            if c.hovered() { t.text } else { t.text_faint },
                        );
                    }
                    if c.clicked() || c.middle_clicked() {
                        close = Some(i);
                    }
                    if dragging.is_none() {
                        c.on_hover_text(crate::i18n::tr("Close tab (Ctrl+W)"));
                    }
                }
                if resp.drag_started_by(egui::PointerButton::Primary)
                    && let Some(origin) = ctx.input(|i| i.pointer.press_origin())
                {
                    self.tab_drag = Some(TabDrag {
                        from: i,
                        grab: origin.x - rect.left(),
                    });
                    select = Some(i);
                }
                if let Tab::Repo(r) = tab {
                    egui::Popup::context_menu(&resp)
                        .style(crate::theme::menu_style)
                        .show(|ui| {
                            let individual = self.tab_looks.get(&r.path).unwrap_or(&default_look);
                            if let Some(new) = tab_look::menu(ui, individual) {
                                restyle = Some((r.path.clone(), new));
                            }
                        });
                }
                if dragging.is_none() {
                    resp.clone().on_hover_text(tooltip);
                }
                if resp.clicked() && close.is_none() {
                    select = Some(i);
                }
                if resp.middle_clicked() {
                    close = Some(i);
                }
            }
            if !ctx.input(|i| i.pointer.primary_down()) {
                self.tab_drag = None;
            }
            ui.add_space(4.0);
            if icons::small_button(ui, "plus", "New tab (Ctrl+T)").clicked() {
                add = true;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                if icons::bar_button(ui, "settings", "Settings").clicked() {
                    self.open_settings();
                }
                if icons::bar_button(ui, "command", "Command palette (Ctrl+P)").clicked() {
                    self.open_palette();
                }
                let resp = icons::bar_button(ui, "palette", "Theme");
                egui::Popup::menu(&resp)
                    .style(crate::theme::menu_style)
                    .show(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::tr("THEME"))
                                .font(theme::semibold(10.5))
                                .color(t.text_faint),
                        );
                        let following = self.settings.vscode_theme().map(|vs| vs.name.clone());
                        ui.add_enabled_ui(following.is_none(), |ui| {
                            for kind in ThemeKind::ALL {
                                if ui.radio(self.theme == kind, kind.label()).clicked() {
                                    self.set_theme(ui.ctx(), kind);
                                }
                            }
                        });
                        if let Some(name) = following {
                            ui.separator();
                            egui::Frame::new()
                                .inner_margin(egui::Margin::symmetric(16, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(crate::i18n::message(
                                            "VS Code theme: {name}",
                                            &[("name", &name)],
                                        ))
                                        .color(t.text_faint)
                                        .small(),
                                    );
                                });
                            if ui.button(crate::i18n::tr("Use ramal's themes")).clicked() {
                                self.settings.theme = CodeTheme::default();
                                self.settings.set(ui.ctx());
                                self.apply_theme(ui.ctx());
                            }
                        }
                    });
                if icons::bar_button(ui, "book-open", "Manual and keyboard shortcuts (F1)")
                    .clicked()
                {
                    self.manual_help.situations = false;
                    self.manual_open = true;
                }
                // A newer release: first in the row, before the icons.
                if let Some(release) = self.update.clone() {
                    ui.add_space(4.0);
                    let pill = ui.add(
                        egui::Button::new(
                            RichText::new(crate::i18n::message(
                                "v{version} available",
                                &[("version", &release.version.to_string())],
                            ))
                            .color(t.accent_text)
                            .font(theme::medium(11.5)),
                        )
                        .fill(t.accent)
                        .corner_radius(10.0),
                    );
                    egui::Popup::menu(&pill)
                        .style(crate::theme::menu_style)
                        .show(|ui| {
                            // Menus have no side margin (their buttons pad themselves); the
                            // text gets the buttons' own.
                            egui::Frame::new()
                                .inner_margin(egui::Margin {
                                    left: 16,
                                    right: 16,
                                    top: 4,
                                    bottom: 8,
                                })
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(crate::i18n::message(
                                            "ramal {version} is out (you have {current}).",
                                            &[
                                                ("version", &release.version.to_string()),
                                                ("current", update::CURRENT),
                                            ],
                                        ))
                                        .color(t.text_dim),
                                    );
                                });
                            if ui
                                .button(crate::i18n::tr("Open the release page"))
                                .clicked()
                                && let Err(e) = crate::desktop_integration::open_url(
                                    &release.url,
                                    self.settings.wsl_integration,
                                )
                            {
                                self.error = Some(format!("Could not open URL: {e}"));
                            }
                            if ui.button(crate::i18n::tr("Skip this version")).clicked() {
                                self.skipped_version = release.version.clone();
                                self.update = None;
                            }
                        });
                }
            });
        });
        if let Some(i) = select {
            self.active = i;
        }
        if let Some((from, to)) = moved {
            self.move_tab(from, to);
        }
        if let Some((path, look)) = restyle {
            if look == TabLook::default() {
                self.tab_looks.remove(&path);
            } else {
                self.tab_looks.insert(path, look);
            }
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
        if add {
            self.new_tab();
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = Tokens::get(&ctx);
        let mut open = None;
        let mut forget = None;
        let mut action = None;
        let mut group_action: Option<(bool, Vec<PathBuf>)> = None;

        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.set_max_width(640.0);
                    ui.add_space((ui.available_height() * 0.10).max(32.0));
                    ui.horizontal(|ui| {
                        icons::inline(ui, "git-merge", 34.0, t.accent);
                        ui.label(RichText::new("Ramal").font(theme::semibold(30.0)));
                    });
                    ui.add_space(4.0);
                    if let Ok(v) = &self.git_version {
                        ui.horizontal(|ui| {
                            icons::inline(ui, "check", 14.0, t.success);
                            ui.label(RichText::new(v).color(t.text_dim));
                        });
                    } else if let Err(e) = &self.git_version {
                        ui.colored_label(
                            t.warning,
                            crate::i18n::tr(
                                "Local Git is unavailable; WSL repositories may still be opened.",
                            ),
                        );
                        ui.label(RichText::new(e).color(t.text_faint).small());
                    }
                    if let Some(appimage) = crate::desktop_entry::appimage()
                        && !crate::desktop_entry::installed()
                    {
                        ui.add_space(4.0);
                        let link = ui
                            .link(crate::i18n::tr("Add ramal to the applications menu"))
                            .on_hover_text(appimage.display().to_string());
                        if link.clicked() {
                            self.error = crate::desktop_entry::install(&appimage).err();
                        }
                    }
                    ui.add_space(26.0);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let w = (ui.available_width() - 24.0) / 3.0;
                        for (i, (icon, title, sub)) in [
                            ("folder-open", "Open", "An existing local repository"),
                            ("folder-plus", "Create", "A new repository (git init)"),
                            ("log-in", "Clone", "Copy a remote repository"),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if action_card(
                                ui,
                                w,
                                icon,
                                crate::i18n::tr(title),
                                crate::i18n::tr(sub),
                            )
                            .clicked()
                            {
                                action = Some(i);
                            }
                        }
                    });

                    if let Some(err) = &self.error {
                        ui.add_space(12.0);
                        ui.colored_label(t.danger, err);
                    }
                    if let Some((dest, _)) = &self.cloning {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(crate::i18n::message("Cloning into {path}…", &[("path", &dest.display().to_string())]));
                        });
                    }

                    if !self.recent.is_empty() {
                        ui.add_space(30.0);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.label(
                                RichText::new(crate::i18n::tr("REPOSITORIES"))
                                    .font(theme::semibold(10.5))
                                    .color(t.text_faint),
                            );
                            ui.add_space(4.0);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let mut groups: BTreeMap<Option<String>, Vec<usize>> = BTreeMap::new();
                            for (i, path) in self.recent.iter().enumerate() {
                                let tags = parse_repository_tags(
                                    self.repository_tags
                                        .get(path)
                                        .map(String::as_str)
                                        .unwrap_or(""),
                                );
                                if tags.is_empty() {
                                    groups.entry(None).or_default().push(i);
                                } else {
                                    for tag in tags {
                                        groups.entry(Some(tag)).or_default().push(i);
                                    }
                                }
                            }
                            let known_tags: Vec<String> =
                                groups.keys().filter_map(Clone::clone).collect();
                            let untagged = groups.remove(&None);
                            for (tag, indices) in groups
                                .into_iter()
                                .chain(untagged.into_iter().map(|indices| (None, indices)))
                            {
                                let title = tag.as_deref().unwrap_or(crate::i18n::tr("Untagged"));
                                let style = tag.as_ref().and_then(|tag| self.tag_looks.get(tag)).cloned();
                                let full_heading = format!("{} ({})", title, indices.len());
                                let mut display_heading = full_heading.clone();
                                let max_text_width = (ui.available_width() - 70.0).max(0.0);
                                let font = egui::TextStyle::Button.resolve(ui.style());
                                if ui.painter().layout_no_wrap(display_heading.clone(), font.clone(), t.text).size().x > max_text_width {
                                    while !display_heading.is_empty() && ui.painter().layout_no_wrap(format!("{display_heading}…"), font.clone(), t.text).size().x > max_text_width {
                                        display_heading.pop();
                                    }
                                    display_heading.push('…');
                                }
                                let mut heading = RichText::new(display_heading);
                                if let Some(look) = &style { heading = heading.color(look.color.color(&t)); }
                                let response = egui::CollapsingHeader::new(heading)
                                .id_salt(("repository_group", &tag))
                                .default_open(true)
                                .show(ui, |ui| {
                                    for i in indices {
                                        let path = &self.recent[i];
                                        let look = effective_repo_look(path, &self.repository_tags, &self.tag_looks, &self.tab_looks).cloned().unwrap_or_default();
                                        let tags =
                                            self.repository_tags.entry(path.clone()).or_default();
                                        ui.push_id((&tag, path), |ui| {
                                            match recent_row(ui, path, tags, &known_tags, &look) {
                                                Some(RecentClick::Open) => {
                                                    open = Some(path.clone())
                                                }
                                                Some(RecentClick::Forget) => forget = Some(i),
                                                None => {}
                                            }
                                        });
                                    }
                                });
                                if let Some(look) = &style {
                                    let rect = response.header_response.rect;
                                    icons::paint(ui, Rect::from_center_size(pos2(rect.right() + 12.0, rect.center().y), vec2(16.0, 16.0)), look.icon(), 14.0, look.color.color(&t));
                                }
                                response.header_response.clone().on_hover_text(full_heading);
                                if let Some(tag) = &tag {
                                    let paths: Vec<_> = self.recent.iter().filter(|path| self.repository_tags.get(*path).is_some_and(|tags| parse_repository_tags(tags).contains(tag))).cloned().collect();
                                    egui::Popup::context_menu(&response.header_response)
                                        .style(crate::theme::menu_style)
                                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                        .show(|ui| {
                                            if ui.button(crate::i18n::tr("Open all repositories in this tag")).clicked() {
                                                group_action = Some((true, paths.clone()));
                                                ui.close();
                                            }
                                            if ui.button(crate::i18n::tr("Close all repositories in this tag")).clicked() {
                                                group_action = Some((false, paths.clone()));
                                                ui.close();
                                            }
                                            ui.separator();
                                            ui.label(crate::i18n::tr("Tag appearance"));
                                            ui.label(RichText::new(crate::i18n::tr("The first styled tag in a repository's tag list takes precedence over its individual appearance.")).small());
                                            let look = style.clone().unwrap_or_default();
                                            if let Some(new) = tab_look::menu(ui, &look) {
                                                self.tag_looks.insert(tag.clone(), new);
                                            }
                                            if style.is_some() && ui.button(crate::i18n::tr("Remove tag appearance")).clicked() {
                                                self.tag_looks.remove(tag);
                                            }
                                        });
                                }
                            }
                        });
                    }
                });
            });

        match action {
            Some(0) => self.pick_existing(&ctx),
            Some(1) => self.pick_new(&ctx),
            Some(_) => self.start_clone(),
            None => {}
        }
        if let Some(path) = open {
            self.open_repo(&path, &ctx);
        }
        if let Some((opening, paths)) = group_action {
            if opening {
                let mut errors = Vec::new();
                for path in &paths {
                    self.open_repo(path, &ctx);
                    if let Some(error) = self.error.take() {
                        errors.push(format!("{}: {error}", path.display()));
                    }
                }
                self.queue_group_fetch(&paths);
                if !errors.is_empty() {
                    let error = errors.join("\n");
                    self.error = Some(error.clone());
                    self.toasts.push(Toast {
                        text: error,
                        error: true,
                        until: std::time::Instant::now() + std::time::Duration::from_secs(12),
                    });
                }
            } else {
                let mut skipped = false;
                for path in paths {
                    if let Some(i) = self.tabs.iter().position(
                        |tab| matches!(tab, Tab::Repo(repo) if same_path(&repo.path, &path)),
                    ) {
                        if matches!(self.tabs.get(i), Some(Tab::Repo(repo)) if repo.is_busy()) {
                            skipped = true;
                            continue;
                        }
                        let before = self.tabs.len();
                        self.close_tab(i);
                        if self.tabs.len() == before {
                            break;
                        }
                    }
                }
                if skipped {
                    self.toasts.push(Toast {
                        text: crate::i18n::tr("Busy repositories were not closed.").to_owned(),
                        error: true,
                        until: std::time::Instant::now() + std::time::Duration::from_secs(6),
                    });
                }
            }
        }
        if let Some(i) = forget {
            let path = self.recent.remove(i);
            self.repository_tags.remove(&path);
        }
    }

    fn clone_dialog(&mut self, ctx: &egui::Context) {
        let Some(form) = &mut self.clone_form else {
            return;
        };
        let t = Tokens::get(ctx);
        let managed = !crate::enterprise::permissions(ctx).clone_credentials;
        let mut submit = false;
        let mut cancel = false;
        let resp = theme::modal(ctx, egui::Id::new("clone-dialog"))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new(crate::i18n::tr("Clone repository")).font(theme::semibold(15.0)));
                ui.add_space(10.0);
                ui.label(RichText::new(crate::i18n::tr("URL")).color(t.text_dim).small());
                let url = ui.add(
                    egui::TextEdit::singleline(&mut form.url)
                        .hint_text("https://github.com/user/repo.git")
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(8, 6)),
                );
                if form.focus {
                    url.request_focus();
                    form.focus = false;
                }
                if url.changed() && !form.name_edited {
                    form.name = git::clone_dir_name(&form.url);
                }
                ui.add_space(6.0);
                ui.label(RichText::new(crate::i18n::tr("Into folder")).color(t.text_dim).small());
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut form.parent)
                            .desired_width(ui.available_width() - 90.0)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    if ui
                        .add(egui::Button::new(crate::i18n::tr("Browse…")).min_size(vec2(80.0, 28.0)))
                        .clicked()
                    {
                        match crate::desktop_integration::pick_folder(crate::i18n::tr("Clone into"), self.settings.wsl_integration, Some(Path::new(form.parent.trim()))) {
                            Ok(Some(dir)) => form.parent = dir.display().to_string(),
                            Ok(None) => {},
                            Err(e) => form.error = Some(e),
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(RichText::new(crate::i18n::tr("Name")).color(t.text_dim).small());
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut form.name)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6)),
                    )
                    .changed()
                {
                    form.name_edited = true;
                }
                let dest = PathBuf::from(form.parent.trim()).join(form.name.trim());
                ui.label(
                    RichText::new(dest.display().to_string())
                        .color(t.text_faint)
                        .small(),
                );
                if form.auth && !managed {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(crate::i18n::tr("The remote wants to know who you are. Most hosts take a personal access token as the password."))
                            .color(t.text_dim)
                            .small(),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut form.username)
                            .hint_text(crate::i18n::tr("Username"))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.password)
                            .password(true)
                            .hint_text(crate::i18n::tr("Password or token"))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                }
                if let Some(err) = &form.error {
                    ui.colored_label(t.danger, err);
                }
                ui.add_space(12.0);
                let valid = !form.url.trim().is_empty()
                    && !form.parent.trim().is_empty()
                    && !form.name.trim().is_empty();
                ui.horizontal(|ui| {
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if crate::repo::primary_button(ui, "Clone", valid, 90.0).clicked()
                        || (enter && valid)
                    {
                        submit = true;
                    }
                    if ui
                        .add(egui::Button::new(crate::i18n::tr("Cancel")).min_size(vec2(80.0, 30.0)))
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        if resp.should_close() {
            cancel = true;
        }

        if submit {
            let dest = PathBuf::from(form.parent.trim()).join(form.name.trim());
            let occupied = dest.exists()
                && std::fs::read_dir(&dest)
                    .map(|mut d| d.next().is_some())
                    .unwrap_or(true);
            if occupied {
                form.error = Some(format!("{} already exists and isn't empty", dest.display()));
                return;
            }
            let url = form.url.trim().to_owned();
            let creds = (!managed && form.auth && !form.username.trim().is_empty()).then(|| {
                git::Credentials {
                    username: form.username.trim().to_owned(),
                    password: form.password.clone(),
                }
            });
            self.clone_parent = Some(PathBuf::from(form.parent.trim()));
            let (tx, rx) = channel();
            let ctx2 = ctx.clone();
            let dest2 = dest.clone();
            std::thread::spawn(move || {
                let result = crate::enterprise::clone_allowed(&url)
                    .and_then(|()| git::clone(&url, &dest2, creds.as_ref()));
                let _ = tx.send(result);
                ctx2.request_repaint();
            });
            self.cloning = Some((dest, rx));
            self.cloning_form = self.clone_form.take();
            self.error = None;
        } else if cancel {
            self.clone_form = None;
        }
    }

    fn poll_update(&mut self) {
        let Some(rx) = &self.update_rx else { return };
        let Ok(result) = rx.try_recv() else { return };
        self.update_rx = None;
        // A failed check (offline…) is tried again next start.
        if let Ok(release) = result {
            self.update_checked = git::now();
            if update::newer(&release.version, update::CURRENT)
                && release.version != self.skipped_version
            {
                self.update = Some(release);
            }
        }
    }

    fn poll_clone(&mut self, ctx: &egui::Context) {
        let Some((dest, rx)) = &self.cloning else {
            return;
        };
        let Ok(result) = rx.try_recv() else { return };
        let dest = dest.clone();
        self.cloning = None;
        match result {
            Ok(()) => {
                // Show it in a start page tab if one is active, otherwise in a new tab.
                self.open_repo(&dest, ctx);
                // The credentials that cloned it also fetch and push in its tab.
                if let Some(form) = self
                    .cloning_form
                    .take()
                    .filter(|f| f.auth && crate::enterprise::permissions(ctx).clone_credentials)
                    && let Some(Tab::Repo(repo)) = self.tabs.get_mut(self.active)
                {
                    repo.set_credentials(git::Credentials {
                        username: form.username.trim().to_owned(),
                        password: form.password,
                    });
                }
            }
            // Back to the form, asking for credentials.
            Err(e) if git::is_auth_error(&e) => match self.cloning_form.take() {
                Some(mut form) => {
                    form.error = Some(if !crate::enterprise::permissions(ctx).clone_credentials {
                        crate::i18n::tr(
                            "Authenticate using the company's Git credential manager or SSH agent.",
                        )
                        .to_owned()
                    } else if form.auth {
                        crate::i18n::tr("Those credentials were refused.").to_owned()
                    } else {
                        crate::i18n::tr("This repository needs you to sign in.").to_owned()
                    });
                    form.auth = crate::enterprise::permissions(ctx).clone_credentials;
                    form.password.clear();
                    self.clone_form = Some(form);
                }
                None => {
                    self.error = Some(crate::i18n::message(
                        "Clone failed: {error}",
                        &[("error", &e)],
                    ))
                }
            },
            Err(e) => {
                self.error = Some(crate::i18n::message(
                    "Clone failed: {error}",
                    &[("error", &e)],
                ))
            }
        }
        self.cloning_form = None;
    }
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        crate::enterprise_audit::closed(&self.audit_ctx);
        crate::enterprise_audit::flush();
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        let monitor = input
            .viewports
            .get(&egui::ViewportId::ROOT)
            .and_then(|viewport| MonitorResolution::from_viewport(viewport, ctx.zoom_factor()));
        let zoom = self.settings.zoom_for_monitor(monitor);
        if monitor != self.monitor_resolution || self.applied_ui_scale != Some(zoom) {
            self.monitor_resolution = monitor;
            self.applied_ui_scale = Some(zoom);
            ctx.set_zoom_factor(zoom);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = Tokens::get(&ctx);
        if crate::enterprise::access_blocked(&ctx) {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(t.dock))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add_space((ui.available_height() * 0.18).max(24.0));
                        ui.vertical_centered(|ui| {
                            egui::Frame::group(ui.style())
                                .inner_margin(24)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width().min(440.0));
                                    crate::settings::policy_gate_ui(ui);
                                });
                        });
                    });
                });
            return;
        }
        let had_deferred = !self.deferred_repos.is_empty();
        for path in std::mem::take(&mut self.deferred_repos) {
            self.open_repo(&path, &ctx);
        }
        if had_deferred && let Some(index) = self.deferred_active.take() {
            self.active = index.min(self.tabs.len().saturating_sub(1));
        }
        // Settings changed outside the Settings tab (the diff view's options, the column widths
        // dragged in a graph header) live in the context; keep them for saving.
        self.settings = Settings::get(&ctx);

        #[cfg(target_os = "linux")]
        if self.settings.has_monitor_scales()
            && (std::env::var_os("WAYLAND_DISPLAY").is_some()
                || std::env::var_os("WAYLAND_SOCKET").is_some())
        {
            // Wayland may switch outputs without a move event or a DPI change.
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        // eframe shows the window after the first frame; maximize it on the next one.
        if MAXIMIZE_WHEN_SHOWN.load(Ordering::Relaxed) {
            if ctx.cumulative_frame_nr() >= 1 {
                MAXIMIZE_WHEN_SHOWN.store(false, Ordering::Relaxed);
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            } else {
                ctx.request_repaint();
            }
        }

        self.poll_clone(&ctx);
        if self.update_check_channel != self.settings.update_channel {
            self.update_check_channel = self.settings.update_channel;
            self.update = None;
            self.update_rx = None;
            self.update_checked = 0;
            if self.settings.check_updates && crate::enterprise::permissions(&ctx).updates {
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                let channel = self.settings.update_channel;
                std::thread::spawn(move || {
                    let _ = tx.send(update::latest(channel));
                    ctx2.request_repaint();
                });
                self.update_rx = Some(rx);
            }
        }
        if self.settings.check_updates && crate::enterprise::permissions(&ctx).updates {
            self.poll_update();
        } else {
            self.update = None;
            self.update_rx = None;
        }

        if ctx.input(|input| input.viewport().close_requested())
            && let Some(index) = self.tabs.iter_mut().position(|tab| match tab {
                Tab::Repo(repo) => repo.guard_editor_close(),
                _ => false,
            })
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.active = index;
        }

        // Shortcuts.
        // A focused text field or the terminal keeps these keys for itself.
        let modal_open = self.clone_form.is_some()
            || self.askpass.is_some()
            || self.palette.is_some()
            || self.manual_open
            || crate::terminal::keyboard_input_active(&ctx);
        let (new_tab, reopen, close, refresh, focused, palette, manual) = ctx.input(|i| {
            (
                i.modifiers.command
                    && !i.modifiers.shift
                    && !i.modifiers.alt
                    && i.key_pressed(Key::T),
                i.modifiers.command
                    && i.modifiers.shift
                    && !i.modifiers.alt
                    && i.key_pressed(Key::T),
                i.modifiers.command
                    && !i.modifiers.shift
                    && !i.modifiers.alt
                    && i.key_pressed(Key::W),
                i.key_pressed(Key::F5),
                i.focused,
                i.modifiers.command
                    && !i.modifiers.shift
                    && !i.modifiers.alt
                    && i.key_pressed(Key::P),
                i.key_pressed(Key::F1),
            )
        });
        if manual && self.clone_form.is_none() && self.palette.is_none() {
            if !self.manual_open {
                self.manual_help.situations = false;
            }
            self.manual_open = !self.manual_open;
        }
        if palette && self.clone_form.is_none() && !crate::terminal::terminal_has_focus(&ctx) {
            if self.palette.is_some() {
                self.palette = None;
            } else {
                self.open_palette();
            }
        }
        if new_tab && !modal_open {
            self.new_tab();
        }
        if reopen && !modal_open {
            self.reopen_tab(&ctx);
        }
        if close && !modal_open {
            self.close_tab(self.active);
        }
        // Coming back to the window (e.g. after using git elsewhere) refreshes the open repo.
        let regained = focused && !self.was_focused;
        self.was_focused = focused;
        if let Some(Tab::Repo(r)) = self.tabs.get_mut(self.active)
            && ((refresh && !modal_open) || regained)
        {
            r.reload(&ctx);
        }

        // Background repos still need their results drained.
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if let Tab::Repo(r) = tab
                && i != self.active
            {
                r.poll(&ctx, false);
            }
        }
        self.run_fetch_queue(&ctx);

        // egui resolves Tab and arrow focus while widgets are drawn, including the tab strip
        // above the repository. Let the active repository claim its pane navigation first.
        if let Some(Tab::Repo(repo)) = self.tabs.get_mut(self.active) {
            repo.keys_blocked = self.palette.is_some()
                || self.manual_open
                || self.clone_form.is_some()
                || self.askpass.is_some();
            repo.prepare_pane_keys(&ctx);
        }

        egui::Panel::top("tabs")
            .frame(
                egui::Frame::new()
                    .fill(t.tab_strip)
                    .inner_margin(egui::Margin {
                        left: 6,
                        right: 6,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(ui, |ui| self.tab_strip(ui));

        let active = self.active;
        match self.tabs.get_mut(active) {
            Some(Tab::Repo(repo)) => {
                repo.keys_blocked = self.palette.is_some()
                    || self.manual_open
                    || self.clone_form.is_some()
                    || self.askpass.is_some();
                repo.ui(ui);
                if let Some(window) = repo.detached_request.take() {
                    self.diff_windows.push(window);
                }
                // A worktree asked to be opened in its own tab.
                if let Some(path) = repo.open_request.take() {
                    self.open_repo(&path, &ctx);
                }
            }
            Some(Tab::Settings) => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(t.dock))
                    .show(ui, |ui| self.settings_page(ui));
            }
            _ => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(t.dock))
                    .show(ui, |ui| self.home(ui));
            }
        }
        self.diff_windows
            .retain_mut(|window| window.detached_ui(&ctx));
        self.clone_dialog(&ctx);
        self.palette_ui(&ctx);
        self.manual_ui(&ctx);
        if crate::manual::help_window(&ctx, &mut self.manual_help, &mut self.help_window_open) {
            self.manual_help.situations = true;
            self.manual_open = true;
        }
        self.askpass_ui(&ctx);

        // Long operations that ended: a toast, and a desktop notification when away.
        for tab in &mut self.tabs {
            if let Tab::Repo(r) = tab
                && let Some((text, error)) = r.finished.take()
            {
                if !focused && self.settings.notifications {
                    notify(&text);
                }
                self.toasts.push(Toast {
                    text,
                    error,
                    until: std::time::Instant::now() + std::time::Duration::from_secs(6),
                });
            }
        }
        if self.pending_import.is_some() || self.confirm_settings_reset {
            let importing = self.pending_import.is_some();
            theme::modal(&ctx, egui::Id::new("confirm-global-settings"))
                .show(&ctx, |ui| {
                    ui.heading(crate::i18n::tr(if importing { "Import settings?" } else { "Reset global settings?" }));
                    ui.label(crate::i18n::tr(if importing { "This replaces your portable global preferences. Repository settings and machine-specific settings are kept." } else { "This restores global settings to their defaults. Repository settings are kept. Restart Ramal to apply Git and SSH changes." }));
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Cancel")).clicked() { self.pending_import = None; self.confirm_settings_reset = false; }
                        if ui.button(crate::i18n::tr("Confirm")).clicked() {
                            if let Some((settings, appearance)) = self.pending_import.take() { self.settings = settings; self.theme = appearance; }
                            else { let repository_git = std::mem::take(&mut self.settings.repository_git); self.settings = Settings::default(); self.settings.repository_git = repository_git; self.theme = ThemeKind::default(); }
                            self.confirm_settings_reset = false;
                            self.settings.set(&ctx);
                            ctx.request_repaint();
                            self.apply_theme(&ctx);
                            self.settings_notice = Some((crate::i18n::tr("Settings updated.").to_owned(), false));
                        }
                    });
                });
        }
        self.toasts_ui(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // Each open repository's graph filter; one emptied is forgotten.
        for tab in &self.tabs {
            if let Tab::Repo(r) = tab {
                if r.graph_filter.is_active() {
                    self.branch_filters
                        .insert(r.path.clone(), r.graph_filter.clone());
                } else {
                    self.branch_filters.remove(&r.path);
                }
            }
        }
        let mut open: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|t| match t {
                Tab::Repo(r) => Some(r.path.clone()),
                Tab::Home | Tab::Settings => None,
            })
            .collect();
        open.extend(
            self.deferred_repos
                .iter()
                .filter(|p| !open.contains(p))
                .cloned()
                .collect::<Vec<_>>(),
        );
        // Index of the active tab among the saved (repo) tabs.
        let active = self.deferred_active.unwrap_or_else(|| {
            self.tabs
                .iter()
                .take(self.active + 1)
                .filter(|t| matches!(t, Tab::Repo(_)))
                .count()
                .saturating_sub(1)
        });
        let saved = Saved {
            open,
            active,
            recent: self.recent.clone(),
            repository_tags: self.repository_tags.clone(),
            tag_looks: self.tag_looks.clone(),
            theme: self.theme,
            clone_parent: self.clone_parent.clone(),
            last_repo_folder: self.last_repo_folder.clone(),
            settings: self.settings.clone(),
            update_checked: self.update_checked,
            skipped_version: self.skipped_version.clone(),
            tab_looks: self.tab_looks.clone(),
            branch_filters: self.branch_filters.clone(),
            help: self.manual_help.clone(),
        };
        eframe::set_value(storage, eframe::APP_KEY, &saved);
    }
}

/// The window and taskbar icon (the `.exe` gets the same picture from `build.rs`).
pub fn window_icon() -> egui::IconData {
    // On macOS this is the Dock's icon too, which Apple's grid draws with a margin around it.
    #[cfg(target_os = "macos")]
    let png: &[u8] = include_bytes!("../assets/app-icon/ramal-macos-1024.png");
    #[cfg(not(target_os = "macos"))]
    let png: &[u8] = include_bytes!("../assets/app-icon/ramal-256.png");
    eframe::icon_data::from_png_bytes(png).unwrap_or_default()
}

/// A large clickable card on the start page.
fn action_card(ui: &mut Ui, width: f32, icon: &str, title: &str, subtitle: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 116.0), Sense::click());
    let fill = if resp.hovered() { t.hover } else { t.card };
    let stroke = if resp.hovered() {
        t.accent
    } else {
        t.field_border
    };
    let p = ui.painter();
    p.rect(
        rect,
        t.radius_lg,
        fill,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 34.0), vec2(28.0, 28.0)),
        icon,
        26.0,
        t.accent,
    );
    p.text(
        pos2(rect.center().x, rect.top() + 68.0),
        Align2::CENTER_CENTER,
        title,
        theme::semibold(14.0),
        t.text,
    );
    p.text(
        pos2(rect.center().x, rect.top() + 90.0),
        Align2::CENTER_CENTER,
        subtitle,
        egui::FontId::proportional(11.5),
        t.text_dim,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

enum RecentClick {
    Open,
    Forget,
}

fn parse_repository_tags(tags: &str) -> Vec<String> {
    let mut result = Vec::new();
    for tag in tags.split(',').map(str::trim).filter(|tag| !tag.is_empty()) {
        if !result.iter().any(|existing| existing == tag) {
            result.push(tag.to_owned());
        }
    }
    result
}

fn effective_repo_look<'a>(
    path: &Path,
    tags: &BTreeMap<PathBuf, String>,
    tag_looks: &'a BTreeMap<String, TabLook>,
    individual: &'a BTreeMap<PathBuf, TabLook>,
) -> Option<&'a TabLook> {
    tags.get(path)
        .into_iter()
        .flat_map(|tags| parse_repository_tags(tags))
        .find_map(|tag| tag_looks.get(&tag))
        .or_else(|| individual.get(path))
}

fn recent_row(
    ui: &mut Ui,
    path: &Path,
    tags: &mut String,
    known_tags: &[String],
    look: &TabLook,
) -> Option<RecentClick> {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, t.radius, t.hover);
    }
    let y = rect.center().y;
    icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.left() + 20.0, y), vec2(18.0, 18.0)),
        look.icon(),
        16.0,
        look.color.color(&t),
    );
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Leave room for the remove button; long paths are cut at the row's edge.
    let p = ui.painter_at(rect.with_max_x(rect.right() - 70.0));
    p.text(
        pos2(rect.left() + 40.0, y - 8.0),
        Align2::LEFT_CENTER,
        name,
        theme::medium(12.5),
        t.text,
    );
    p.text(
        pos2(rect.left() + 40.0, y + 8.0),
        Align2::LEFT_CENTER,
        path.display().to_string(),
        egui::FontId::proportional(11.0),
        t.text_faint,
    );
    let mut forget = false;
    {
        let tag_rect = Rect::from_center_size(pos2(rect.right() - 48.0, y), vec2(24.0, 24.0));
        let tag_button = ui
            .interact(tag_rect, resp.id.with("tags"), Sense::click())
            .on_hover_text(crate::i18n::tr("Edit tags"));
        icons::paint(ui, tag_rect.shrink(4.0), "tag", 14.0, t.text_faint);
        let draft_id = resp.id.with("tags-draft");
        let query_id = resp.id.with("tags-query");
        if tag_button.clicked() {
            ui.data_mut(|d| {
                d.insert_temp(draft_id, parse_repository_tags(tags));
                d.insert_temp(query_id, String::new());
            });
        }
        egui::Popup::menu(&tag_button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.label(crate::i18n::tr("Tags"));
                let mut draft = ui
                    .data(|d| d.get_temp::<Vec<String>>(draft_id))
                    .unwrap_or_else(|| parse_repository_tags(tags));
                let mut query = ui
                    .data(|d| d.get_temp::<String>(query_id))
                    .unwrap_or_default();
                let mut remove = None;
                for (i, tag) in draft.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(tag);
                        if ui
                            .small_button("×")
                            .on_hover_text(crate::i18n::tr("Remove tag"))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    draft.remove(i);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text(crate::i18n::tr("Find or add a tag")),
                );
                let needle = query.trim().to_lowercase();
                let suggestions: Vec<_> = known_tags
                    .iter()
                    .filter(|tag| !draft.contains(tag) && tag.to_lowercase().contains(&needle))
                    .cloned()
                    .collect();
                egui::ScrollArea::vertical()
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for tag in suggestions {
                            if ui.selectable_label(false, &tag).clicked() {
                                draft.push(tag);
                                query.clear();
                            }
                        }
                    });
                let new_tag = query.trim();
                if !new_tag.is_empty()
                    && !known_tags
                        .iter()
                        .any(|tag| tag.eq_ignore_ascii_case(new_tag))
                    && !draft.iter().any(|tag| tag.eq_ignore_ascii_case(new_tag))
                    && !new_tag.contains(',')
                    && ui
                        .button(crate::i18n::message("Add ‘{tag}’", &[("tag", new_tag)]))
                        .clicked()
                {
                    draft.push(new_tag.to_owned());
                    query.clear();
                }
                if ui.button(crate::i18n::tr("Save tags")).clicked() {
                    *tags = draft.join(", ");
                    ui.close();
                }
                ui.data_mut(|d| {
                    d.insert_temp(draft_id, draft);
                    d.insert_temp(query_id, query);
                });
            });
    }
    if hovered || ui.rect_contains_pointer(rect) {
        let x_rect = Rect::from_center_size(pos2(rect.right() - 18.0, y), vec2(20.0, 20.0));
        let x = ui
            .interact(x_rect, resp.id.with("forget"), Sense::click())
            .on_hover_text(crate::i18n::tr("Remove from list"));
        if x.hovered() {
            ui.painter().rect_filled(x_rect, t.radius_sm, t.pressed);
        }
        icons::paint(ui, x_rect, "x", 12.0, t.text_faint);
        forget = x.clicked();
    }
    if forget {
        Some(RecentClick::Forget)
    } else if resp.clicked() {
        Some(RecentClick::Open)
    } else {
        None
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// `canonicalize` on Windows returns `\\?\C:\…`; show and store the familiar form.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

impl App {
    /// Queues a fetch for each repository of a group just opened: one per repository, even when
    /// several of its worktrees are in the group, and staggered so the network is not flooded.
    fn queue_group_fetch(&mut self, paths: &[PathBuf]) {
        let mut dirs = Vec::new();
        let mut opened = Vec::new();
        for path in paths {
            let Some(tab) = self.tabs.iter_mut().find_map(|tab| match tab {
                Tab::Repo(repo) if same_path(&repo.path, path) => Some(repo),
                _ => None,
            }) else {
                continue;
            };
            dirs.push(tab.common_dir());
            opened.push(path.clone());
        }
        for position in fetch_schedule::group_positions(&dirs) {
            let path = &opened[position];
            if !self.fetch_queue.contains(path) {
                self.fetch_queue.push_back(path.clone());
            }
        }
        if !self.fetch_queue.is_empty() {
            self.fetch_next.get_or_insert_with(std::time::Instant::now);
        }
    }

    /// Starts the next queued group fetch once its turn comes; a busy repository goes to the back.
    fn run_fetch_queue(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        let Some(next) = self.fetch_next else {
            return;
        };
        if self.fetch_queue.is_empty() {
            self.fetch_next = None;
            return;
        }
        if now < next {
            ctx.request_repaint_after(next - now);
            return;
        }
        let Some(path) = self.fetch_queue.pop_front() else {
            return;
        };
        let tab = self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Repo(repo) if same_path(&repo.path, &path) => Some(repo),
            _ => None,
        });
        match tab {
            // The tab was closed meanwhile: nothing to fetch.
            None => {}
            Some(repo) if repo.is_busy() => self.fetch_queue.push_back(path),
            Some(repo) => {
                repo.auto_fetch(ctx, true);
            }
        }
        if self.fetch_queue.is_empty() {
            self.fetch_next = None;
        } else {
            self.fetch_next = Some(now + fetch_schedule::GROUP_STAGGER);
            ctx.request_repaint_after(fetch_schedule::GROUP_STAGGER);
        }
    }

    fn open_palette(&mut self) {
        self.palette = Some(Palette {
            query: String::new(),
            selected: 0,
            focus: true,
        });
    }

    /// Every palette entry: (label, hint, what it runs).
    fn palette_entries(&self, ctx: &egui::Context) -> Vec<(String, String, Entry)> {
        let mut list = vec![
            (
                crate::i18n::tr("New tab").to_owned(),
                "Ctrl+T".to_owned(),
                Entry::App(AppCommand::NewTab),
            ),
            (
                crate::i18n::tr("Reopen closed tab").to_owned(),
                "Ctrl+Shift+T".to_owned(),
                Entry::App(AppCommand::ReopenTab),
            ),
            (
                crate::i18n::tr("Open repository…").to_owned(),
                "app".to_owned(),
                Entry::App(AppCommand::Open),
            ),
            (
                crate::i18n::tr("Create repository…").to_owned(),
                "app".to_owned(),
                Entry::App(AppCommand::Create),
            ),
            (
                crate::i18n::tr("Clone repository…").to_owned(),
                "app".to_owned(),
                Entry::App(AppCommand::Clone),
            ),
            (
                crate::i18n::tr("Settings").to_owned(),
                "app".to_owned(),
                Entry::App(AppCommand::Settings),
            ),
            (
                crate::i18n::tr("Manual and keyboard shortcuts").to_owned(),
                "F1".to_owned(),
                Entry::App(AppCommand::Manual),
            ),
            (
                crate::i18n::tr("Common situations").to_owned(),
                "help".to_owned(),
                Entry::App(AppCommand::Situations),
            ),
        ];
        for kind in ThemeKind::ALL {
            list.push((
                crate::i18n::message("Theme: {name}", &[("name", crate::i18n::tr(kind.label()))]),
                "theme".to_owned(),
                Entry::App(AppCommand::Theme(kind)),
            ));
        }
        if let Some(Tab::Repo(repo)) = self.tabs.get(self.active) {
            for (i, (label, hint, _)) in repo.palette_items(ctx).into_iter().enumerate() {
                list.push((label, hint, Entry::Repo(i)));
            }
        }
        list
    }

    fn run_entry(&mut self, entry: Entry, ctx: &egui::Context) {
        match entry {
            Entry::App(AppCommand::NewTab) => self.new_tab(),
            Entry::App(AppCommand::ReopenTab) => self.reopen_tab(ctx),
            Entry::App(AppCommand::Open) => self.pick_existing(ctx),
            Entry::App(AppCommand::Create) => self.pick_new(ctx),
            Entry::App(AppCommand::Clone) => self.start_clone(),
            Entry::App(AppCommand::Settings) => self.open_settings(),
            Entry::App(AppCommand::Manual) => {
                self.manual_help.situations = false;
                self.manual_open = true;
            }
            Entry::App(AppCommand::Situations) => {
                self.manual_help.situations = true;
                self.manual_open = true;
            }
            Entry::App(AppCommand::Theme(kind)) => self.set_theme(ctx, kind),
            Entry::Repo(i) => {
                if let Some(Tab::Repo(repo)) = self.tabs.get_mut(self.active)
                    && let Some((_, _, action)) = repo.palette_items(ctx).into_iter().nth(i)
                {
                    repo.queue(action);
                    ctx.request_repaint();
                }
            }
        }
    }

    fn palette_ui(&mut self, ctx: &egui::Context) {
        if self.palette.is_none() {
            return;
        }
        let t = Tokens::get(ctx);
        let entries = self.palette_entries(ctx);
        let Some(palette) = &mut self.palette else {
            return;
        };
        let query = palette.query.to_lowercase();
        let shown: Vec<usize> = (0..entries.len())
            .filter(|&i| fuzzy(&entries[i].0.to_lowercase(), &query))
            .take(60)
            .collect();
        palette.selected = palette.selected.min(shown.len().saturating_sub(1));
        let (up, down, enter, esc) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Escape),
            )
        });
        if down {
            palette.selected = (palette.selected + 1).min(shown.len().saturating_sub(1));
        }
        if up {
            palette.selected = palette.selected.saturating_sub(1);
        }
        let mut run = None;
        let mut close = esc;
        let frame = egui::Frame::new()
            .fill(t.card)
            .stroke(Stroke::new(1.0, t.field_border))
            .corner_radius(t.radius_lg)
            .inner_margin(egui::Margin::same(10))
            .shadow(ctx.global_style().visuals.window_shadow);
        let area = egui::Area::new(egui::Id::new("palette"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, vec2(0.0, 70.0));
        let resp = area.show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(560.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut palette.query)
                        .hint_text(crate::i18n::tr("Type a command or a branch…"))
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(10, 8))
                        .font(theme::medium(14.0)),
                );
                if std::mem::take(&mut palette.focus) {
                    edit.request_focus();
                }
                if edit.changed() {
                    palette.selected = 0;
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (k, &i) in shown.iter().enumerate() {
                            let (label, hint, _) = &entries[i];
                            let (rect, r) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 28.0),
                                Sense::click(),
                            );
                            if k == palette.selected {
                                ui.painter().rect_filled(rect, t.radius_sm, t.row_selected);
                                if up || down {
                                    ui.scroll_to_rect(rect, None);
                                }
                            } else if r.hovered() {
                                ui.painter().rect_filled(rect, t.radius_sm, t.hover);
                            }
                            ui.painter().text(
                                pos2(rect.left() + 10.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                egui::FontId::proportional(13.0),
                                t.text,
                            );
                            ui.painter().text(
                                pos2(rect.right() - 10.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                hint,
                                egui::FontId::proportional(11.0),
                                t.text_faint,
                            );
                            if r.clicked() {
                                run = Some(i);
                            }
                        }
                        if shown.is_empty() {
                            ui.label(
                                RichText::new(crate::i18n::tr("Nothing matches"))
                                    .color(t.text_faint),
                            );
                        }
                    });
            });
        });
        if enter && let Some(&i) = shown.get(palette.selected) {
            run = Some(i);
        }
        if resp.response.clicked_elsewhere()
            && ctx.input(|i| i.pointer.any_pressed())
            && run.is_none()
        {
            close = true;
        }
        if close || run.is_some() {
            self.palette = None;
        }
        if let Some(i) = run
            && let Some((_, _, entry)) = entries.into_iter().nth(i)
        {
            self.run_entry(entry, ctx);
        }
    }

    /// Focuses the settings tab, opening it after the others when there is none.
    fn open_settings(&mut self) {
        if let Some(i) = self.tabs.iter().position(|t| matches!(t, Tab::Settings)) {
            self.active = i;
        } else {
            self.tabs.push(Tab::Settings);
            self.active = self.tabs.len() - 1;
        }
    }

    /// The settings tab: the form in a centred column, scrolling as a whole.
    fn settings_page(&mut self, ui: &mut Ui) {
        const WIDTH: f32 = 640.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let side = ((ui.available_width() - WIDTH) / 2.0).max(24.0);
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(WIDTH.min(ui.available_width() - 24.0));
                        ui.add_space(32.0);
                        ui.label(
                            RichText::new(crate::i18n::tr("Settings")).font(theme::semibold(22.0)),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for tab in crate::settings::SettingsTab::ALL {
                                let chosen = self.settings_tab == tab;
                                let response = ui.selectable_label(chosen, crate::i18n::tr(tab.label()));
                                if chosen {
                                    let accent = Tokens::get(ui.ctx()).accent;
                                    crate::repo::widgets::active_underline(ui, response.rect, accent);
                                }
                                if response.clicked() {
                                    self.settings_tab = tab;
                                }
                            }
                        });
                        if self.settings_tab == crate::settings::SettingsTab::General {
                            crate::settings::section(ui, "IMPORT, EXPORT AND RESET", |ui| {
                            ui.label(crate::i18n::tr("Exported preferences can contain task URLs and AI instructions. Machine paths, Git identities and repository settings are excluded."));
                            ui.horizontal_wrapped(|ui| {
                                if crate::repo::widgets::secondary_button(ui, "Export settings", true, 0.0).clicked() {
                                    if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name("ramal-settings.json").save_file() {
                                        let result = crate::settings::SettingsArchive::from_settings(&self.settings, self.theme)
                                            .and_then(|archive| serde_json::to_vec_pretty(&archive).map_err(|e| e.to_string()))
                                            .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()));
                                        self.settings_notice = Some(match result { Ok(()) => (crate::i18n::tr("Settings exported.").to_owned(), false), Err(e) => (e, true) });
                                    }
                                }
                                if crate::repo::widgets::secondary_button(ui, "Import settings", true, 0.0).clicked() {
                                    if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                                        let result = std::fs::read(path).map_err(|e| e.to_string())
                                            .and_then(|bytes| serde_json::from_slice::<crate::settings::SettingsArchive>(&bytes).map_err(|e| e.to_string()))
                                            .and_then(|archive| archive.apply(&self.settings));
                                        match result { Ok(settings) => self.pending_import = Some(settings), Err(e) => self.settings_notice = Some((e, true)) }
                                    }
                                }
                                if crate::repo::widgets::secondary_button(ui, "Reset global settings", true, 0.0).clicked() { self.confirm_settings_reset = true; }
                            });
                            if let Some((message, error)) = &self.settings_notice { if *error { ui.colored_label(Tokens::get(ui.ctx()).danger, message); } else { ui.label(message); } }
                        });
                        }
                        let before = self.settings.clone();
                        if self.settings.ui(
                            ui,
                            self.settings_tab,
                            &mut self.git_config,
                            self.monitor_resolution,
                        ) {
                            self.settings.set(ui.ctx());
                            ui.ctx().request_repaint();
                            if self.settings.theme != before.theme
                                || self.settings.imported_themes != before.imported_themes
                            {
                                self.apply_theme(ui.ctx());
                            }
                        }
                        if self.settings_tab == crate::settings::SettingsTab::Git {
                            crate::settings::section(ui, "SSH MANAGEMENT", |ui| {
                                self.ssh_manager.ui(ui)
                            });
                        }
                        let distributions = self.ssh_manager.distribution_names();
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("wsl-distributions"), distributions)
                        });
                        ui.add_space(32.0);
                    });
                });
            });
    }

    /// ssh asking for a password or passphrase, or whether to trust a host it hasn't seen.
    fn askpass_ui(&mut self, ctx: &egui::Context) {
        if self.askpass.is_none() {
            self.askpass = askpass::take().map(|r| (r, String::new()));
        }
        let Some((request, typed)) = &mut self.askpass else {
            return;
        };
        let t = Tokens::get(ctx);
        let confirm = request.is_confirmation();
        let mut answer: Option<Option<String>> = None;
        let resp = theme::modal(ctx, egui::Id::new("askpass")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                icons::inline(ui, "server", 16.0, t.icon);
                let title = if confirm {
                    crate::i18n::tr("Trust this host?")
                } else if request.prompt.to_lowercase().contains("passphrase") {
                    crate::i18n::tr("SSH asks for your key's passphrase")
                } else {
                    crate::i18n::tr("SSH asks for a password")
                };
                ui.label(RichText::new(title).font(theme::semibold(15.0)));
            });
            ui.add_space(8.0);
            ui.label(RichText::new(&request.prompt).color(t.text_dim));
            ui.add_space(10.0);
            if !confirm {
                let field = ui.add(
                    egui::TextEdit::singleline(typed)
                        .password(true)
                        .desired_width(f32::INFINITY),
                );
                if !field.has_focus() {
                    field.request_focus();
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    answer = Some(Some(typed.clone()));
                }
                ui.add_space(10.0);
            }
            ui.horizontal(|ui| {
                let ok = if confirm {
                    crate::i18n::tr("Trust and connect")
                } else {
                    "OK"
                };
                let primary =
                    egui::Button::new(RichText::new(ok).color(t.accent_text)).fill(t.accent);
                if ui.add(primary).clicked() {
                    answer = Some(Some(if confirm {
                        "yes".to_owned()
                    } else {
                        typed.clone()
                    }));
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    answer = Some(None);
                }
            });
        });
        if resp.should_close() && answer.is_none() {
            answer = Some(None);
        }
        if let Some(answer) = answer
            && let Some((request, _)) = self.askpass.take()
        {
            request.answer(answer);
        }
    }

    fn manual_ui(&mut self, ctx: &egui::Context) {
        if !self.manual_open {
            return;
        }
        let t = Tokens::get(ctx);
        let mut close = false;
        let mut detach = false;
        let resp = theme::modal(ctx, egui::Id::new("manual")).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::tr("Manual")).font(theme::semibold(16.0)));
                ui.label(RichText::new(format!("ramal {}", update::CURRENT)).color(t.text_faint));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::small_button(ui, "x", "Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            crate::manual::navigation(ui, &mut self.manual_help);
            if self.manual_help.situations
                && ui
                    .button(crate::i18n::tr("Open help in a separate window"))
                    .clicked()
            {
                detach = true;
            }
            let max = (ctx.content_rect().height() - 140.0).max(240.0);
            egui::ScrollArea::vertical()
                .id_salt(("manual-scroll", self.manual_help.situations))
                .auto_shrink([false, false])
                .max_height(max)
                .min_scrolled_height(max)
                .show(ui, |ui| crate::manual::contents(ui, &mut self.manual_help));
        });
        if detach {
            self.help_window_open = true;
        }
        if close || detach || resp.should_close() {
            self.manual_open = false;
        }
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        let t = Tokens::get(ctx);
        egui::Area::new(egui::Id::new("toasts"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-16.0, -16.0))
            .show(ctx, |ui| {
                for toast in &self.toasts {
                    egui::Frame::new()
                        .fill(t.card)
                        .stroke(Stroke::new(
                            1.0,
                            if toast.error { t.danger } else { t.success },
                        ))
                        .corner_radius(t.radius_lg)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .shadow(ctx.global_style().visuals.popup_shadow)
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            ui.horizontal(|ui| {
                                let icon = if toast.error { "circle-alert" } else { "check" };
                                icons::inline(
                                    ui,
                                    icon,
                                    16.0,
                                    if toast.error { t.danger } else { t.success },
                                );
                                ui.add(egui::Label::new(&toast.text).wrap());
                            });
                        });
                    ui.add_space(6.0);
                }
            });
    }
}

/// `needle`'s characters appear in `haystack` in order ("cmain" → "Check out main").
fn fuzzy(haystack: &str, needle: &str) -> bool {
    let mut chars = haystack.chars();
    needle
        .chars()
        .filter(|c| !c.is_whitespace())
        .all(|n| chars.any(|h| h == n))
}

/// A desktop notification, on its own thread (it can take a moment to show).
fn notify(text: &str) {
    let text = text.to_owned();
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .appname("ramal")
            .summary("ramal")
            .body(&text)
            .show();
    });
}

#[cfg(test)]
mod tests {
    use super::{Saved, effective_repo_look, fuzzy, parse_repository_tags, window_icon};
    use crate::tab_look::{TabColor, TabLook};

    #[test]
    fn repository_tags_ignore_empty_and_duplicate_values() {
        assert_eq!(
            parse_repository_tags(" work, personal, work, ,"),
            vec!["work", "personal"]
        );
    }

    #[test]
    fn older_saved_state_keeps_repositories_without_tags() -> Result<(), serde_json::Error> {
        let saved: Saved = serde_json::from_str(r#"{"recent":["/tmp/repo"]}"#)?;
        assert_eq!(saved.recent.len(), 1);
        assert!(saved.repository_tags.is_empty());
        assert!(saved.tag_looks.is_empty());
        Ok(())
    }

    /// A storage that keeps strings in memory, as eframe's own does on disk.
    #[derive(Default)]
    struct Memory(std::collections::HashMap<String, String>);

    impl eframe::Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn tab_looks_survive_a_restart() {
        let look = TabLook {
            icon: Some("rocket".to_owned()),
            color: TabColor::Purple,
        };
        let mut saved = Saved::default();
        saved.tab_looks.insert("C:/code/app".into(), look.clone());
        let mut storage = Memory::default();
        eframe::set_value(&mut storage, eframe::APP_KEY, &saved);
        let back: Option<Saved> = eframe::get_value(&storage, eframe::APP_KEY);
        assert!(
            back.is_some_and(
                |b| b.tab_looks.get(std::path::Path::new("C:/code/app")) == Some(&look)
            )
        );
    }

    #[test]
    fn tag_looks_persist_and_follow_label_order_without_destroying_individual_style()
    -> Result<(), serde_json::Error> {
        let path = std::path::PathBuf::from("/repo");
        let individual = TabLook {
            icon: Some("code".into()),
            color: TabColor::Green,
        };
        let first = TabLook {
            icon: Some("rocket".into()),
            color: TabColor::Purple,
        };
        let second = TabLook {
            icon: Some("server".into()),
            color: TabColor::Red,
        };
        let mut saved = Saved::default();
        saved
            .repository_tags
            .insert(path.clone(), "work, personal".into());
        saved.tab_looks.insert(path.clone(), individual.clone());
        saved.tag_looks.insert("work".into(), first.clone());
        saved.tag_looks.insert("personal".into(), second.clone());
        let json = serde_json::to_string(&saved)?;
        let mut restored: Saved = serde_json::from_str(&json)?;
        assert!(
            effective_repo_look(
                &path,
                &restored.repository_tags,
                &restored.tag_looks,
                &restored.tab_looks
            ) == Some(&first)
        );
        restored.tag_looks.remove("work");
        assert!(
            effective_repo_look(
                &path,
                &restored.repository_tags,
                &restored.tag_looks,
                &restored.tab_looks
            ) == Some(&second)
        );
        restored.tag_looks.clear();
        assert!(
            effective_repo_look(
                &path,
                &restored.repository_tags,
                &restored.tag_looks,
                &restored.tab_looks
            ) == Some(&individual)
        );
        Ok(())
    }

    #[test]
    fn last_repository_folder_persists_and_old_state_is_compatible() -> Result<(), serde_json::Error>
    {
        let old: Saved = serde_json::from_str("{}")?;
        assert_eq!(old.last_repo_folder, None);
        let saved = Saved {
            last_repo_folder: Some(std::path::PathBuf::from("folder/repositories")),
            ..Default::default()
        };
        let restored: Saved = serde_json::from_str(&serde_json::to_string(&saved)?)?;
        assert_eq!(restored.last_repo_folder, saved.last_repo_folder);
        Ok(())
    }

    #[test]
    fn window_icon_decodes() {
        let icon = window_icon();
        // macOS gets the 1024 px picture drawn in Apple's grid.
        let size = if cfg!(target_os = "macos") { 1024 } else { 256 };
        assert_eq!((icon.width, icon.height), (size, size));
        assert!(
            icon.rgba.chunks(4).any(|p| p[3] > 0),
            "the icon isn't blank"
        );
    }

    #[test]
    fn fuzzy_matching() {
        assert!(fuzzy("check out main", "cmain"));
        assert!(fuzzy("check out main", "co main"));
        assert!(!fuzzy("fetch", "push"));
        assert!(fuzzy("anything", ""));
    }
}
