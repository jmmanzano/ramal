//! One open repository: its state, background git work and the view
//! (branches on the left, commit graph or diff in the middle, commit detail / changes on the right).

mod branch_filter;
pub(crate) mod columns;
mod conflict;
mod detail;
mod dialogs;
mod diff;
mod editor;
mod file_view;
mod graph_view;
pub(crate) mod highlight;
mod history_view;
mod patch;
mod pr_detail;
mod rebase;
mod sidebar;
pub(crate) mod widgets;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use egui::{Key, Ui};

use crate::forge::{self, Forge, PullRequest};
use crate::git::{
    self, Commit, CommitDetail, Identity, InProgress, Refs, Remote, Stash, StatusFile, WorkStatus,
    Worktree,
};
use crate::graph::{self, Graph};
use crate::icons;
use crate::settings::Settings;
use crate::terminal::{ShellSpec, Terminal};
use crate::theme::Tokens;
pub(crate) use branch_filter::BranchFilter;

pub use dialogs::Dialog;
pub use widgets::primary_button;

/// Hash of the pseudo-commit that stands for uncommitted changes at the top of the graph.
pub(crate) const WIP_HASH: &str = "\u{0}wip";
/// Alt can change the logical digit on some keyboard layouts (notably macOS).
fn physical_or_logical_key(input: &egui::InputState, key: Key) -> bool {
    input.events.iter().any(|event| {
        matches!(event,
        egui::Event::Key { key: logical, physical_key, pressed: true, .. }
            if *logical == key || *physical_key == Some(key))
    })
}

/// A selected commit is the branch base; the changes row and an empty selection use HEAD.
fn shortcut_branch_base<'a>(
    commits: &'a [Commit],
    selected: Option<usize>,
    head: &'a str,
) -> Option<(&'a str, &'a str)> {
    let hash = selected
        .and_then(|row| commits.get(row))
        .map(|commit| commit.hash.as_str());
    let hash = match hash {
        Some(hash) if hash != WIP_HASH => hash,
        _ => head,
    };
    if hash.is_empty() {
        return None;
    }
    Some((
        hash,
        if Some(hash)
            == selected
                .and_then(|row| commits.get(row))
                .map(|c| c.hash.as_str())
        {
            short(hash)
        } else {
            "HEAD"
        },
    ))
}

/// Pick a visible file without wrapping at the ends of the list.
fn file_navigation_index(current: Option<usize>, len: usize, up: bool, down: bool) -> usize {
    debug_assert!(len > 0);
    match (current, up, down) {
        (Some(i), true, _) => i.saturating_sub(1),
        (Some(i), _, true) => (i + 1).min(len - 1),
        (Some(i), _, _) => i,
        (None, true, _) => len - 1,
        _ => 0,
    }
}

/// History deeper than this isn't loaded by scrolling or searching.
const MAX_HISTORY: usize = 100_000;
/// An operation that takes longer than this gets a notification when it ends.
const LONG_OP: Duration = Duration::from_secs(4);
/// Allow the forge a moment to make a newly created request visible.
const PR_REFRESH_DELAY: Duration = Duration::from_secs(3);

/// Results coming back from background git calls.
enum Msg {
    Editor(editor::Reply),
    CommitAi(u64, Result<crate::commit_ai::GeneratedMessage, String>),
    CommitAiReview(u64, Result<AiReview, String>),
    Loaded(Result<Box<Loaded>, String>),
    More(Result<Vec<Commit>, String>),
    Status(Result<WorkStatus, String>),
    Detail(String, Result<CommitDetail, String>),
    /// The answer to the diff request numbered so (see [`DiffView::next_request`]).
    Diff(u64, Result<diff::DiffData, String>),
    DiffColors(u64, Vec<Option<highlight::Spans>>),
    FileHistory(String, Option<String>, Result<Vec<git::FileCommit>, String>),
    Blame(String, Option<String>, Result<file_view::BlameData, String>),
    RebaseCommits {
        onto: String,
        label: String,
        result: Result<Vec<git::RebaseCommit>, String>,
    },
    Search(String, Result<Vec<String>, String>),
    /// A comparison's files, for the request numbered so.
    Compare(u64, Result<CompareData, String>),
    Prs(Forge, Remote, Result<Vec<PullRequest>, String>),
    PrDetail(u64, Result<forge::PrDetail, String>),
    PrDiff(u64, Result<forge::PrDiff, String>),
    PrFiles(u64, Result<Vec<forge::PrFile>, String>),
    PrComments(u64, bool, Result<Vec<forge::PrComment>, String>),
    PrReviews(u64, Result<Vec<forge::PrComment>, String>),
    PrApproved(u64, Result<String, String>),
    PrClosed(u64, Result<String, String>),
    PrMerged(u64, Result<String, String>),
    PatchDone {
        result: Result<String, String>,
        applied: bool,
    },
    /// The commits to replay for a quick edit of `hash`.
    QuickEditCommits {
        hash: String,
        edit: QuickEdit,
        result: Result<Vec<git::RebaseCommit>, String>,
    },
    OpDone {
        label: String,
        result: Result<String, String>,
        refresh: Refresh,
        kind: OpKind,
        quiet: bool,
    },
}

struct AiReview {
    target: Option<crate::enterprise::Target>,
    config: crate::commit_ai::Config,
    prepared: crate::commit_ai::PreparedDiff,
}

struct Loaded {
    refs: Refs,
    history: Vec<Commit>,
    work: WorkStatus,
    worktrees: Vec<Worktree>,
    stashes: Vec<Stash>,
    remotes: Vec<Remote>,
    company_name: Option<String>,
    forge: Option<Forge>,
    identity: Identity,
    commit_plan: crate::commit_identity::Plan,
    /// How many commits were asked for (more exist when that many came back).
    requested: usize,
}

/// What to re-read after an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refresh {
    /// Only the working tree (staging changes nothing else).
    Status,
    All,
}

/// How an operation can be undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Undo {
    None,
    /// Delete each branch separately and retain undo information for successful deletions.
    BranchGroup(Vec<(String, String)>),
    /// The operation moved HEAD (commit, merge, reset…): undo moves it back with
    /// `git reset <mode>`, redo forward again. `--soft` keeps the changes staged.
    HeadMove {
        mode: &'static str,
    },
    /// Explicit commands each way (branch create/delete/rename, checkout, tags, stash).
    Custom {
        undo: Vec<Vec<String>>,
        redo: Vec<Vec<String>>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct UndoEntry {
    label: String,
    undo: Vec<Vec<String>>,
    redo: Vec<Vec<String>>,
}

/// An operation as `run_ops_ex` got it, kept to retry it with credentials.
struct PendingOp {
    label: String,
    ops: Vec<Vec<String>>,
    refresh: Refresh,
    kind: OpKind,
    quiet: bool,
    autostash: bool,
}

/// Uncommitted changes stashed around an operation and applied again after it.
const AUTOSTASH: &str = "ramal: autostash";
/// Starts the error of an operation whose stashed changes didn't apply cleanly after it.
const AUTOSTASH_CONFLICT: &str = "Your changes conflict with the new files";

/// Choices shown in place of the toolbar for a moment, when what was asked needs one.
pub(crate) struct Prompt {
    text: String,
    /// (label, tooltip, what it does, whether it throws something away)
    options: Vec<(String, String, Action, bool)>,
}

/// Operations waiting for the answer to the commit identity question.
struct PendingOps {
    label: String,
    ops: Vec<Vec<String>>,
    refresh: Refresh,
    kind: OpKind,
    quiet: bool,
    autostash: bool,
}

/// A push that would send company-email commits to a remote that is not a company's.
struct PushAsk {
    warning: crate::commit_identity::PushWarning,
    pending: PendingOps,
}

/// The question about the commit identity, and what the user has typed for a new personal one.
struct IdentityAsk {
    plan: crate::commit_identity::Plan,
    name: String,
    email: String,
    error: Option<String>,
    pending: PendingOps,
}

/// How an option of the commit identity question is written.
fn identity_option_label(
    candidate: &crate::commit_identity::Candidate,
    current: &Identity,
) -> String {
    use crate::commit_identity::{Choice, Source};
    let message = crate::i18n::message;
    match (&candidate.source, &candidate.identity, &candidate.choice) {
        (Source::Company(company), Some(id), _) => message(
            "{company} email: {name} <{email}>",
            &[
                ("company", company.as_str()),
                ("name", id.name.as_str()),
                ("email", id.email.as_str()),
            ],
        ),
        (Source::Profile(label), Some(id), _) => message(
            "{label}: {name} <{email}>",
            &[
                ("label", label.as_str()),
                ("name", id.name.as_str()),
                ("email", id.email.as_str()),
            ],
        ),
        (Source::NewPersonal, _, _) => crate::i18n::tr("Add a personal identity").to_owned(),
        (_, _, Choice::Git) => message(
            "Keep Git's identity: {name} <{email}>",
            &[
                ("name", current.name.as_str()),
                ("email", current.email.as_str()),
            ],
        ),
        _ => String::new(),
    }
}

#[derive(Clone, Debug)]
enum OpKind {
    Normal(Undo, String),
    Partial(UndoEntry),
    CreatePr,
    Undo(UndoEntry),
    Redo(UndoEntry),
}

/// Which diff the central area shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DiffKey {
    Commit {
        hash: String,
        path: String,
    },
    Work(StatusFile),
    /// A file from one commit to another, or to the working tree (`to: None`).
    Range {
        from: String,
        to: Option<String>,
        path: String,
    },
}

pub(crate) struct DiffView {
    key: DiffKey,
    data: Option<Result<diff::DiffData, String>>,
    /// Changed lines clicked, to stage, unstage or discard only those.
    chosen: std::collections::BTreeSet<usize>,
    /// The last line clicked, where a Shift+click range starts.
    anchor: Option<usize>,
    /// Text selected by dragging over the lines, to copy.
    text_sel: Option<diff::TextSel>,
    /// The latest read of this diff: only its answer is shown, so a slower answer to an older
    /// read (before the whitespace or whole-file setting changed…) can't replace it.
    request: u64,
    request_options: git::DiffOptions,
    /// How far down it was scrolled last frame, to jump to the change before or after.
    scroll_y: f32,
}

/// Numbers the diff reads of every tab, so no two diffs ever wait for the same number.
static DIFF_REQUESTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl DiffView {
    fn new(key: DiffKey) -> Self {
        Self {
            key,
            data: None,
            chosen: Default::default(),
            anchor: None,
            text_sel: None,
            request: 0,
            request_options: git::DiffOptions::default(),
            scroll_y: 0.0,
        }
    }

    /// Numbers a new read of this diff; from now on only its answer is shown.
    fn next_request(&mut self) -> u64 {
        self.request = DIFF_REQUESTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        self.request
    }

    /// Shows the answer to the read numbered `request`, unless a newer read was made since.
    fn arrived(&mut self, request: u64, result: Result<diff::DiffData, String>) {
        if request != self.request {
            return;
        }
        self.data = Some(result);
        // The lines may have moved.
        self.chosen.clear();
        self.anchor = None;
        self.text_sel = None;
    }
}

/// A change to one commit of the checked-out branch, made from its menu (or its message in the
/// right pane) without the interactive rebase screen.
pub(crate) enum QuickEdit {
    Reword(String),
    Drop,
    /// Swapped with the commit after it.
    MoveUp,
    /// Swapped with the commit before it.
    MoveDown,
}

/// A commit's message being edited in the right pane (double-click on it).
pub(crate) struct Reword {
    pub hash: String,
    pub subject: String,
    pub body: String,
    /// Put the cursor in the summary on the next frame.
    pub focus: bool,
}

/// Two points of history side by side in the right pane: a branch against another, a commit
/// against the working tree…
pub(crate) struct Compare {
    base: String,
    base_label: String,
    /// `None`: the working tree.
    target: Option<String>,
    target_label: String,
    /// Only what the target changed since the two diverged (from their merge base), like a pull
    /// request shows it.
    since_fork: bool,
    data: Option<Result<CompareData, String>>,
    /// Numbers the requests, so an older answer doesn't replace a newer one.
    request: u64,
}

pub(crate) struct CompareData {
    /// Where the diff starts: the base's commit, or the merge base.
    from: String,
    /// The target's commit (`None`: the working tree).
    to: Option<String>,
    files: Vec<git::ChangedFile>,
    /// Commits only the base has, and only the target (HEAD for the working tree) has.
    apart: (u32, u32),
}

impl Compare {
    /// How the comparison calls one of its two ends.
    fn name_of(&self, rev: &str) -> Option<String> {
        let data = self.data.as_ref()?.as_ref().ok()?;
        if data.to.as_deref() == Some(rev) {
            Some(self.target_label.clone())
        } else if data.from == rev && self.since_fork {
            Some(format!("merge base {}", short(rev)))
        } else if data.from == rev {
            Some(self.base_label.clone())
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Search {
    open: bool,
    focus: bool,
    /// Search what commits added or removed in files (`git log -S`), not their messages.
    code: bool,
    query: String,
    /// The query the results are for.
    searched: String,
    results: Vec<String>,
    matches: HashSet<String>,
    current: usize,
    running: bool,
    edited: Option<Instant>,
}

/// Everything the views ask for; applied after drawing so views only borrow the state.
pub(crate) enum Action {
    OpenPr(u64),
    Select(usize),
    SelectHash(String),
    SelectBranch(String, String),
    SelectStash(usize),
    OpenDiff(DiffKey),
    OpenHistoryDiff(DiffKey),
    FocusWorkFile(StatusFile),
    FocusDetailFile(DiffKey),
    FocusDiff,
    CloseDiff,
    ToggleDiffWindow,
    Ops {
        label: String,
        ops: Vec<Vec<String>>,
        refresh: Refresh,
    },
    UndoableOps {
        label: String,
        ops: Vec<Vec<String>>,
        refresh: Refresh,
        undo: Undo,
    },
    /// Merges with a message written in the merge dialog (see `Dialog::MergeMessage`).
    MergeWithMessage {
        branch: String,
        current: String,
        summary: String,
        body: String,
        no_ff: bool,
    },
    Checkout(String),
    /// Checks out a local branch behind its upstream, then fast-forwards it.
    /// Hides, shows or solos a branch in the graph.
    BranchFilter(branch_filter::Change),
    /// Moves local `branch` to `target` (further on): checks it out if needed and
    /// fast-forwards it, the uncommitted changes stashed around; when they have diverged, the
    /// toolbar offers what can be done instead.
    MoveBranch {
        branch: String,
        target: String,
    },
    CheckoutRemote(String),
    Dialog(Dialog),
    ApplyDraggedCommit {
        source: String,
        branch: String,
        expected_tip: String,
        merge: bool,
        no_commit: bool,
        include_source: bool,
    },
    Commit,
    CreatePatch {
        paths: Vec<String>,
        destination: PathBuf,
    },
    ApplyPatch(PathBuf),
    Fetch,
    Pull,
    PullBranch(String),
    Push,
    Reload,
    LoadMore,
    Undo,
    Redo,
    StashPush {
        message: String,
        paths: Vec<String>,
        snapshot: WorkStatus,
    },
    /// Open a folder (a worktree) in its own tab.
    OpenTab(PathBuf),
    ToggleTerminal,
    NewTerminal {
        shell: Option<ShellSpec>,
        cwd: Option<PathBuf>,
    },
    CloseTerminal(usize),
    SelectTerminal(usize),
    ToggleSearch,
    SearchStep(i32),
    CreatePr {
        branch: String,
        base: String,
        title: String,
        body: String,
        draft: bool,
    },
    CreatePublishedPr {
        source: Option<Remote>,
        target: Option<Remote>,
        branch: String,
        base: String,
        title: String,
        body: String,
    },
    OpenUrl(String),
    OpenTaskUrl(String, crate::task_links::Browser, String),
    /// Open a path (relative to the repository) with the system's default app.
    OpenPath(PathBuf),
    OpenInEditor(PathBuf),
    EditFile(String, Option<usize>),
    FindInFiles,
    /// A file in the editor, at a line (1-based).
    OpenInEditorAt(PathBuf, u32),
    /// A file or folder in a chosen editor (its command), at a line if there is one.
    OpenWith(PathBuf, String, Option<u32>),
    /// Resolves a conflicted file with the merge tool (`git mergetool`).
    ExternalMergetool(String),
    SetIdentity(String, String),
    /// Answers the question about the commit identity with the option at this index.
    IdentityAnswer(usize),
    IdentityCancel,
    /// Answers the push question: true sends the commits anyway.
    PushAnswer(bool),
    /// How diffs show: side by side, without whitespace changes, the whole file.
    SetDiffOptions {
        split: bool,
        ignore_ws: bool,
        whole_file: bool,
    },
    SaveConflict,
    /// A file's history or blame in the central pane (`rev`: the commit to blame at).
    FileView {
        path: String,
        rev: Option<String>,
        tab: file_view::FileTab,
    },
    CloseFileView,
    /// Open the interactive rebase editor for the commits after `onto`.
    /// Gives a commit of the checked-out branch a new message: amending the latest, rebasing
    /// for an older one.
    Reword {
        hash: String,
        message: String,
    },
    /// Drops a commit, or swaps it with its neighbour, by a rebase from below it.
    QuickEdit(String, QuickEdit),
    /// Shows a commit with its message open for editing in the right pane.
    EditMessage(String),
    InteractiveRebase {
        onto: String,
        label: String,
    },
    RunRebase,
    CloseRebase,
    /// Remember these HTTPS credentials and run the operation that needed them again.
    SignIn(git::Credentials),
    /// Add `pattern` to `.gitignore`; stop tracking `path` if git tracks it.
    Ignore {
        pattern: String,
        path: String,
    },
    /// Stage, unstage or discard these changed lines of the open diff.
    PickLines {
        pick: diff::Pick,
        lines: std::collections::BTreeSet<usize>,
    },
    /// Compare `base` with `target` (the working tree when `None`) in the right pane.
    Compare {
        base: String,
        base_label: String,
        target: Option<String>,
        target_label: String,
        since_fork: bool,
    },
    /// Show only the target's changes since the two diverged, or every difference.
    CompareSinceFork(bool),
    SwapCompare,
    CloseCompare,
    /// Search commit messages, or what commits changed in files.
    SearchCode(bool),
}

/// Empty paths means all changes; a nonempty list means a literal Git pathspec per file.
fn stash_selection(
    status: &WorkStatus,
    files: &[patch::PatchFile],
) -> Result<Vec<String>, &'static str> {
    if !status.conflicted.is_empty() {
        return Err("Resolve conflicts before stashing.");
    }
    if !files.iter().any(|file| file.selected) {
        return Err("Select at least one file.");
    }
    if files.iter().all(|file| file.selected) {
        return Ok(Vec::new());
    }
    if files
        .iter()
        .any(|file| file.selected && !file.old_paths.is_empty())
    {
        return Err("To stash a renamed file, select all files.");
    }
    if status.staged.iter().any(|staged| {
        files
            .iter()
            .any(|file| file.path == staged.path && !file.selected)
    }) {
        return Err("Select all staged files when stashing a subset.");
    }
    Ok(files
        .iter()
        .filter(|file| file.selected)
        .map(|file| file.path.clone())
        .collect())
}

pub struct RepoTab {
    pub path: PathBuf,
    pub name: String,
    pub company_name: Option<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    policy_check: Option<Receiver<Result<(), String>>>,
    policy_checked: Option<Instant>,
    policy_result: Option<Result<(), String>>,

    loading: bool,
    load_error: Option<String>,
    refs: Refs,
    /// Commits as git listed them.
    history: Vec<Commit>,
    has_more: bool,
    loading_more: bool,
    work: WorkStatus,
    /// Rows of the graph: the WIP pseudo-commit (when the tree is dirty) followed by `history`.
    commits: Vec<Commit>,
    graph: Graph,
    author_colors: crate::author_colors::AuthorColors,
    author_colors_error: Option<String>,
    author_colors_load_failed: bool,
    branch_style_path: Option<PathBuf>,
    branch_names: Option<Vec<String>>,
    branch_names_error: Option<String>,
    branch_names_load_failed: bool,
    branch_priorities: Option<Vec<String>>,
    branch_priorities_error: Option<String>,
    branch_priorities_load_failed: bool,
    branch_style_error: Option<String>,
    repo_settings_open: bool,
    confirm_repo_settings_reset: bool,
    repo_settings_reset_error: Option<String>,
    branch_style_local: Vec<crate::branch_styles::Rule>,
    branch_style_rules: Vec<crate::branch_styles::Rule>,
    branch_style_assignments: HashMap<String, usize>,
    branch_style_dirty: bool,
    task_template: Option<String>,
    task_link_error: Option<String>,
    task_link_load_failed: bool,
    repo_git_draft: crate::settings::RepoGitSettings,
    repo_git_error: Option<String>,
    patch_open: bool,
    patch_files: Vec<patch::PatchFile>,
    index: HashMap<String, usize>,
    worktrees: Vec<Worktree>,
    stashes: Vec<Stash>,
    remotes: Vec<Remote>,
    identity: Identity,
    /// The identity commits will use, from the enterprise policy and the saved answers.
    commit_plan: Option<crate::commit_identity::Plan>,
    /// The question about the commit identity, shown before the commit runs.
    identity_ask: Option<IdentityAsk>,
    /// Set when the answer to that question has been applied, so the commit does not ask again.
    identity_confirmed: bool,
    /// The question shown before a push that sends company-email commits elsewhere.
    push_ask: Option<PushAsk>,
    forge: Option<Forge>,
    prs: Vec<PullRequest>,
    prs_remote: Option<(Forge, Remote)>,
    pr_error: Option<String>,
    prs_loaded: Option<Instant>,
    pr_refresh_at: Option<Instant>,
    pr_detail: Option<pr_detail::View>,
    pr_request: u64,

    selected: Option<usize>,
    /// The branch most recently selected in the sidebar, until another graph item is selected.
    copy_selected_branch: Option<String>,
    /// A stash shown in the detail pane instead of a graph row.
    stash_view: Option<usize>,
    scroll_to: Option<usize>,
    timeline_branch_target: Option<(String, String)>,
    /// The commit the detail pane is about (a graph row or a stash).
    detail_hash: Option<String>,
    detail: Option<CommitDetail>,
    detail_error: Option<String>,
    snapshot_tab: bool,
    snapshot_filter: String,
    diff: Option<DiffView>,
    /// Recent immutable commit diffs, so revisiting a file does not run Git and colour it again.
    diff_cache: VecDeque<(DiffKey, git::DiffOptions, diff::DiffData)>,
    diff_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    diff_window: bool,
    diff_window_id: Option<egui::ViewportId>,
    pub(crate) detached_request: Option<Box<RepoTab>>,
    /// Keyboard navigation in the file list and its diff.
    work_keys: bool,
    work_key_file: Option<StatusFile>,
    work_scroll_to: Option<StatusFile>,
    visible_detail_files: RefCell<Vec<DiffKey>>,
    detail_key_file: Option<DiffKey>,
    detail_scroll_to: Option<DiffKey>,
    diff_keys: bool,
    compare: Option<Compare>,
    compare_requests: u64,
    file_view: Option<file_view::FileView>,
    editor: editor::Editor,
    rebase: Option<rebase::RebaseEditor>,
    /// The selected commit's message, being edited in the right pane.
    reword: Option<Reword>,
    /// HTTPS credentials typed in this session, used for every later git command of the tab.
    credentials: Option<git::Credentials>,
    /// The last operation started, to run again after signing in.
    last_op: Option<PendingOp>,
    /// The forge has been asked for avatars.
    avatars_hinted: bool,
    diff_ignore_ws: bool,
    conflict: Option<conflict::ConflictEditor>,

    commit_summary: String,
    /// Messages written in Ramal in this repository, newest first (see `commit_messages`).
    pub(super) commit_history: Vec<crate::commit_messages::Entry>,
    commit_body: String,
    /// Source already incorporated into the current cherry-pick draft.
    cherry_pick_draft_source: Option<String>,
    ai_generation: u64,
    ai_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ai_result: Option<Result<crate::commit_ai::GeneratedMessage, String>>,
    ai_review: Option<AiReview>,
    ai_confirm_apply: bool,
    amend: bool,
    dialog: Option<Dialog>,
    search: Search,
    /// A commit to select once enough history is loaded (search results, links).
    pending_goto: Option<String>,

    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,

    busy_op: Option<String>,
    op_started: Option<Instant>,
    status: Option<(String, bool)>,
    branch_filter: String,
    /// Jump to the changes row on the next rebuild (after an operation left conflicts).
    focus_wip: bool,
    /// A question in place of the toolbar (see [`Prompt`]).
    prompt: Option<Prompt>,
    /// A commit whose message opens for editing once its details are shown.
    edit_message: Option<String>,
    /// The file whose diff opens when the one shown leaves its list (staged, unstaged…).
    diff_successor: Option<git::StatusFile>,
    /// Branches hidden from the graph or soloed in it.
    pub(crate) graph_filter: BranchFilter,
    /// Alternate branch-first rendering of the same Git history.
    branch_history_view: bool,
    history_view_error: Option<String>,
    history_view_load_failed: bool,
    /// When this tab last started a fetch (or opened, before any).
    last_fetch: Instant,
    /// The repository's common Git directory, shared by its worktrees; resolved on first use.
    common_dir: Option<PathBuf>,

    terminals: Vec<Terminal>,
    active_terminal: usize,
    terminal_open: bool,
    terminal_error: Option<String>,

    watcher: Option<notify::RecommendedWatcher>,
    fs_rx: Option<Receiver<bool>>,
    /// A change on disk not yet reloaded: (inside .git, when).
    fs_pending: Option<(bool, Instant)>,

    /// Actions queued from outside (the command palette).
    queued: Vec<Action>,
    /// A folder the app should open in a new tab (taken by `App`).
    pub open_request: Option<PathBuf>,
    /// The app has a dialog of its own open (palette, settings): leave the keys to it.
    pub keys_blocked: bool,
    /// A long operation that just ended: (message, failed), for a notification (taken by `App`).
    pub finished: Option<(String, bool)>,
}

impl RepoTab {
    /// A tab whose graph starts with `filter`'s branches hidden or soloed.
    pub fn with_filter(path: PathBuf, filter: BranchFilter, ctx: &egui::Context) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let (tx, rx) = channel();
        let (branch_style_path, branch_style_local, branch_style_error) =
            match crate::branch_styles::path(&path) {
                Ok(p) => match crate::branch_styles::load(&p) {
                    Ok(rules) => (Some(p), rules, None),
                    Err(e) => (Some(p), Vec::new(), Some(e)),
                },
                Err(e) => (None, Vec::new(), Some(e)),
            };
        let (branch_priorities, branch_priorities_error) = match branch_style_path.as_deref() {
            Some(path) => match crate::branch_styles::load_priorities(
                &path.with_file_name("branch-priorities.json"),
            ) {
                Ok(priorities) => (priorities, None),
                Err(error) => (None, Some(error)),
            },
            None => (
                None,
                Some(crate::i18n::tr("Could not find the Git directory").to_owned()),
            ),
        };
        let (branch_names, branch_names_error) = match branch_style_path.as_deref() {
            Some(path) => match crate::branch_styles::load_priorities(
                &path.with_file_name("branch-names.json"),
            ) {
                Ok(names) => (names, None),
                Err(error) => (None, Some(error)),
            },
            None => (
                None,
                Some(crate::i18n::tr("Could not find the Git directory").to_owned()),
            ),
        };
        let (branch_history_view, history_view_error) = match branch_style_path.as_deref() {
            Some(path) => match history_view::load(&path.with_file_name("history-view.json")) {
                Ok(view) => (view == history_view::HistoryView::Branches, None),
                Err(error) => (false, Some(error)),
            },
            None => (
                false,
                Some(crate::i18n::tr("Could not find the Git directory").to_owned()),
            ),
        };
        let (author_colors, author_colors_error) = match branch_style_path.as_deref() {
            Some(path) => {
                match crate::author_colors::load(&path.with_file_name("author-colors.json")) {
                    Ok(colors) => (colors, None),
                    Err(error) => (Default::default(), Some(error)),
                }
            }
            None => (
                Default::default(),
                Some(crate::i18n::tr("Could not find the Git directory").to_owned()),
            ),
        };
        let (task_template, task_link_error) = match branch_style_path.as_deref() {
            Some(p) => match crate::task_links::load(&crate::task_links::repo_path(p)) {
                Ok(id) => (id, None),
                Err(e) => (Some(crate::task_links::DISABLED.to_owned()), Some(e)),
            },
            None => (
                Some(crate::task_links::DISABLED.to_owned()),
                Some(crate::i18n::tr("Could not find the Git directory").to_owned()),
            ),
        };
        let commit_history = crate::commit_messages::load(&path);
        let repo_git_draft = Settings::get(ctx)
            .repository_git
            .into_iter()
            .find(|entry| git::same_repo_path(&entry.path, &path))
            .unwrap_or_else(|| crate::settings::RepoGitSettings {
                path: path.clone(),
                ..Default::default()
            });
        let mut tab = Self {
            path,
            name,
            tx,
            rx,
            policy_check: None,
            policy_checked: None,
            policy_result: None,
            loading: false,
            load_error: None,
            refs: Refs::default(),
            history: Vec::new(),
            has_more: false,
            loading_more: false,
            work: WorkStatus::default(),
            commits: Vec::new(),
            graph: Graph {
                rows: Vec::new(),
                width: 0,
            },
            author_colors_load_failed: author_colors_error.is_some(),
            author_colors,
            author_colors_error,
            branch_style_path,
            branch_names,
            branch_names_load_failed: branch_names_error.is_some(),
            branch_names_error,
            branch_priorities,
            branch_priorities_load_failed: branch_priorities_error.is_some(),
            branch_priorities_error,
            branch_style_local,
            branch_style_error,
            repo_settings_open: false,
            confirm_repo_settings_reset: false,
            repo_settings_reset_error: None,
            branch_style_rules: Vec::new(),
            branch_style_assignments: HashMap::new(),
            branch_style_dirty: true,
            task_template,
            task_link_load_failed: task_link_error.is_some(),
            task_link_error,
            repo_git_draft,
            repo_git_error: None,
            patch_open: false,
            patch_files: Vec::new(),
            index: HashMap::new(),
            worktrees: Vec::new(),
            stashes: Vec::new(),
            remotes: Vec::new(),
            company_name: None,
            identity: Identity::default(),
            commit_plan: None,
            identity_ask: None,
            identity_confirmed: false,
            push_ask: None,
            forge: None,
            prs: Vec::new(),
            prs_remote: None,
            pr_error: None,
            prs_loaded: None,
            pr_refresh_at: None,
            pr_detail: None,
            pr_request: 0,
            selected: None,
            copy_selected_branch: None,
            stash_view: None,
            scroll_to: None,
            timeline_branch_target: None,
            detail_hash: None,
            detail: None,
            detail_error: None,
            snapshot_tab: false,
            snapshot_filter: String::new(),
            diff: None,
            diff_cache: VecDeque::new(),
            diff_generation: Default::default(),
            diff_window: false,
            diff_window_id: None,
            detached_request: None,
            work_keys: false,
            work_key_file: None,
            work_scroll_to: None,
            visible_detail_files: RefCell::new(Vec::new()),
            detail_key_file: None,
            detail_scroll_to: None,
            diff_keys: false,
            compare: None,
            compare_requests: 0,
            file_view: None,
            editor: editor::Editor::default(),
            rebase: None,
            reword: None,
            credentials: None,
            last_op: None,
            avatars_hinted: false,
            diff_ignore_ws: false,
            conflict: None,
            commit_summary: String::new(),
            commit_body: String::new(),
            commit_history,
            cherry_pick_draft_source: None,
            ai_generation: 0,
            ai_cancel: None,
            ai_result: None,
            ai_review: None,
            ai_confirm_apply: false,
            amend: false,
            dialog: None,
            search: Search::default(),
            pending_goto: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            busy_op: None,
            op_started: None,
            status: None,
            branch_filter: String::new(),
            focus_wip: false,
            prompt: None,
            edit_message: None,
            diff_successor: None,
            graph_filter: BranchFilter::default(),
            branch_history_view,
            history_view_load_failed: history_view_error.is_some(),
            history_view_error,
            last_fetch: Instant::now(),
            common_dir: None,
            terminals: Vec::new(),
            active_terminal: 0,
            terminal_open: false,
            terminal_error: None,
            watcher: None,
            fs_rx: None,
            fs_pending: None,
            queued: Vec::new(),
            open_request: None,
            keys_blocked: false,
            finished: None,
        };
        tab.watch(ctx);
        tab.graph_filter = filter;
        tab.reload(ctx);
        tab
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.busy_op.is_some()
    }

    /// Minutes between automatic fetches, or 0 when they are off (setting or enterprise policy).
    fn auto_fetch_minutes(&self, ctx: &egui::Context) -> u32 {
        if !crate::enterprise::permissions(ctx).background_fetch {
            0
        } else {
            Settings::get(ctx).auto_fetch_minutes
        }
    }

    /// The repository's common Git directory: the same for every worktree of it.
    pub(crate) fn common_dir(&mut self) -> PathBuf {
        if let Some(dir) = &self.common_dir {
            return dir.clone();
        }
        let dir = crate::fetch_schedule::common_dir(&self.path);
        self.common_dir = Some(dir.clone());
        dir
    }

    /// Starts a background `git fetch --all --prune` if automatic fetches are on, the repository
    /// has remotes and nothing else runs. Without `force`, it only starts when the last fetch of
    /// the repository, from any worktree, is older than the configured interval; `force` ignores
    /// the interval (a group of tabs opening). Returns whether it started.
    pub(crate) fn auto_fetch(&mut self, ctx: &egui::Context, force: bool) -> bool {
        let minutes = self.auto_fetch_minutes(ctx);
        if minutes == 0 || self.remotes.is_empty() || self.busy_op.is_some() {
            return false;
        }
        let common = self.common_dir();
        let now = Instant::now();
        if !force {
            // The tab's own last fetch counts too, so a tab opened just now waits a full interval.
            let last = crate::fetch_schedule::last_fetch(&common)
                .map_or(self.last_fetch, |shared| shared.max(self.last_fetch));
            let interval = Duration::from_secs(u64::from(minutes) * 60);
            if !crate::fetch_schedule::is_due(Some(last), now, interval) {
                return false;
            }
        }
        crate::fetch_schedule::mark_fetch(&common, now);
        self.last_fetch = now;
        self.run_ops_ex(
            crate::i18n::tr("Background fetch"),
            ops(&[&["fetch", "--all", "--prune", "--quiet"]]),
            Refresh::All,
            OpKind::Normal(Undo::None, String::new()),
            true,
            false,
            ctx,
        );
        true
    }

    /// Queues an action from outside the tab (the command palette).
    pub(crate) fn queue(&mut self, action: Action) {
        self.queued.push(action);
    }

    /// Re-reads refs, history, working tree, worktrees, stashes and remotes in the background.
    pub fn reload(&mut self, ctx: &egui::Context) {
        if self.loading {
            return;
        }
        self.loading = true;
        let path = self.path.clone();
        // Keep the pages already loaded.
        let count = self.history.len().clamp(git::LOG_PAGE, MAX_HISTORY);
        let revs = self.graph_filter.revs();
        let pull_requests = crate::enterprise::permissions(ctx).pull_requests;
        let profiles = crate::settings::Settings::get(ctx).profiles;
        spawn(&self.tx, ctx, move || {
            Msg::Loaded((|| {
                crate::enterprise::repository_allowed(&path)?;
                let refs = git::refs(&path)?;
                let history = git::log(&path, &revs, 0, count)?;
                let work = git::status(&path)?;
                // Very old gits have no `worktree list`; the section just stays empty.
                let worktrees = git::worktrees(&path).unwrap_or_default();
                let stashes = git::stashes(&path).unwrap_or_default();
                let remotes = git::remotes(&path).unwrap_or_default();
                let company_name = crate::enterprise::company_name(&remotes);
                let identity = git::identity(&path);
                let commit_plan = crate::commit_identity::plan(&path, &profiles);
                let forge = if pull_requests {
                    forge::detect_with_gt(&path, &remotes)
                } else {
                    None
                };
                Ok(Box::new(Loaded {
                    refs,
                    history,
                    work,
                    worktrees,
                    stashes,
                    remotes,
                    company_name,
                    forge,
                    identity,
                    commit_plan,
                    requested: count,
                }))
            })())
        });
    }

    fn reload_status(&mut self, ctx: &egui::Context) {
        let path = self.path.clone();
        spawn(&self.tx, ctx, move || Msg::Status(git::status(&path)));
    }

    fn load_more(&mut self, ctx: &egui::Context) {
        if self.loading_more || !self.has_more || self.history.len() >= MAX_HISTORY {
            return;
        }
        self.loading_more = true;
        let path = self.path.clone();
        let skip = self.history.len();
        let revs = self.graph_filter.revs();
        spawn(&self.tx, ctx, move || {
            Msg::More(git::log(&path, &revs, skip, git::LOG_PAGE))
        });
    }

    fn load_prs(&mut self, ctx: &egui::Context) {
        if !crate::enterprise::permissions(ctx).pull_requests {
            return;
        }
        let Some(forge) = self.forge else { return };
        self.prs_loaded = Some(Instant::now());
        let path = self.path.clone();
        let Some(remote) = self
            .default_remote()
            .and_then(|name| self.remotes.iter().find(|r| r.name == name).cloned())
        else {
            return;
        };
        spawn(&self.tx, ctx, move || {
            let result = forge::list(&path, forge, &remote);
            Msg::Prs(forge, remote, result)
        });
    }

    /// Watches the folder so changes made elsewhere (editor, terminal) show up by themselves.
    fn watch(&mut self, ctx: &egui::Context) {
        use notify::Watcher;
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let handler = move |res: notify::Result<notify::Event>| {
            let Ok(event) = res else { return };
            if matches!(event.kind, notify::EventKind::Access(_)) {
                return;
            }
            for path in &event.paths {
                let s = path.to_string_lossy().replace('\\', "/");
                match s.split_once("/.git/") {
                    // Refs, HEAD, the index and merge state matter; objects and logs don't.
                    Some((_, inside)) => {
                        let relevant = inside.starts_with("refs")
                            || inside == "HEAD"
                            || inside == "index"
                            || inside == "packed-refs"
                            || inside.ends_with("_HEAD")
                            || inside.starts_with("rebase-");
                        if relevant {
                            let _ = tx.send(true);
                            ctx.request_repaint_after(Duration::from_millis(500));
                        }
                    }
                    None => {
                        let _ = tx.send(false);
                        ctx.request_repaint_after(Duration::from_millis(500));
                    }
                }
            }
        };
        if let Ok(mut watcher) = notify::recommended_watcher(handler)
            && watcher
                .watch(&self.path, notify::RecursiveMode::Recursive)
                .is_ok()
        {
            self.watcher = Some(watcher);
            self.fs_rx = Some(rx);
        }
    }

    fn is_wip(&self, row: usize) -> bool {
        self.commits.get(row).is_some_and(|c| c.hash == WIP_HASH)
    }

    /// The stash a graph row stands for, if it's one.
    fn stash_at(&self, row: usize) -> Option<usize> {
        let hash = &self.commits.get(row)?.hash;
        self.stashes.iter().position(|s| &s.hash == hash)
    }

    fn selected_hash(&self) -> Option<String> {
        self.selected
            .and_then(|r| self.commits.get(r))
            .map(|c| c.hash.clone())
    }

    /// Rebuilds the graph rows from `history` and `work`, keeping the selection.
    fn rebuild(&mut self, ctx: &egui::Context) {
        let previous = self.selected_hash();
        self.commits.clear();
        if !self.work.is_clean() {
            self.commits.push(Commit {
                hash: WIP_HASH.to_owned(),
                parents: if self.refs.head.is_empty() {
                    Vec::new()
                } else {
                    vec![self.refs.head.clone()]
                },
                time: git::now(),
                ..Commit::default()
            });
        }
        // Each stash sits right above the commit it was made on, as a commit on no branch.
        for commit in &self.history {
            for stash in self.stashes.iter().filter(|s| s.base == commit.hash) {
                self.commits.push(Commit {
                    hash: stash.hash.clone(),
                    parents: vec![stash.base.clone()],
                    author: stash.author.clone(),
                    email: stash.email.clone(),
                    time: stash.time,
                    date: stash.date.clone(),
                    summary: stash.message.clone(),
                    ..Commit::default()
                });
            }
            self.commits.push(commit.clone());
        }
        self.graph = graph::layout(&self.commits);
        self.branch_style_dirty = true;
        self.index = self
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| (c.hash.clone(), i))
            .collect();

        // Keep the selection; otherwise start on the changes, or HEAD.
        let mut keep = previous.as_ref().and_then(|h| self.index.get(h).copied());
        // A newly detached view already has a diff before its history finishes loading.
        // Establish its selection without calling `select`, which would close that diff.
        if keep.is_none() && self.diff_window && self.diff.is_some() {
            let hash = match self.diff.as_ref().map(|view| &view.key) {
                Some(DiffKey::Commit { hash, .. }) => Some(hash.as_str()),
                Some(DiffKey::Work(_)) => Some(WIP_HASH),
                Some(DiffKey::Range { to, .. }) => to.as_deref().or(Some(WIP_HASH)),
                None => None,
            };
            keep = hash
                .and_then(|hash| self.index.get(hash).copied())
                .or_else(|| self.index.get(&self.refs.head).copied());
        }
        if std::mem::take(&mut self.focus_wip) && self.index.contains_key(WIP_HASH) {
            keep = None;
            self.stash_view = None;
        }
        if self.stash_view.is_none() {
            let target = keep
                .or_else(|| self.index.get(WIP_HASH).copied())
                .or_else(|| self.index.get(&self.refs.head).copied());
            match target {
                Some(row) if keep == Some(row) => self.selected = Some(row),
                Some(row) => {
                    self.selected = None;
                    self.select(row, ctx);
                    self.scroll_to = Some(row);
                }
                None => {
                    self.selected = None;
                    self.detail = None;
                }
            }
        } else {
            self.selected = self
                .stash_view
                .and_then(|i| self.index.get(&self.stashes.get(i)?.hash).copied());
        }

        // A merge or cherry-pick leaves a message to commit with.
        if let Some(msg) = &self.work.prepared_message {
            if self.commit_summary.is_empty() && self.commit_body.is_empty() {
                let (summary, body) = msg.split_once('\n').unwrap_or((msg.as_str(), ""));
                self.commit_summary = summary.trim().to_owned();
                self.commit_body = body.trim().to_owned();
            }
            // Preserve a previously written draft, while honoring -x even when Git stopped
            // on a conflict. Only incorporate each trailer once so it remains editable.
            if self.work.in_progress == Some(InProgress::CherryPick)
                && let Some(hash) = self.work.cherry_pick_head.as_deref()
                && detail::has_cherry_pick_reference(msg, hash)
                && self.cherry_pick_draft_source.as_deref() != Some(hash)
            {
                if !detail::has_cherry_pick_reference(&self.commit_body, hash) {
                    if !self.commit_body.trim().is_empty() {
                        self.commit_body.push_str("\n\n");
                    }
                    self.commit_body
                        .push_str(&format!("(cherry picked from commit {hash})"));
                }
                self.cherry_pick_draft_source = Some(hash.to_owned());
            }
        }
        if self.work.in_progress != Some(InProgress::CherryPick) {
            self.cherry_pick_draft_source = None;
        }

        // The diff of a file that's no longer listed (staged, committed…) is stale.
        if let Some(DiffView {
            key: DiffKey::Work(file),
            ..
        }) = &self.diff
        {
            let still = self
                .work
                .staged
                .iter()
                .chain(&self.work.unstaged)
                .chain(&self.work.conflicted)
                .any(|f| f == file);
            let key = DiffKey::Work(file.clone());
            if still && file.area != git::Area::Conflicted {
                // Shown as it was until the new diff is read (no flicker after staging lines).
                self.refresh_diff(ctx);
            } else {
                self.diff = None;
                self.conflict = None;
                if still {
                    self.open_diff(key, ctx);
                } else if let Some(next) = self.diff_successor.take() {
                    // Staged (or unstaged) away: on to the next file of the same list.
                    self.open_diff(DiffKey::Work(next), ctx);
                }
            }
        }
        self.diff_successor = None;

        if let Some(hash) = self.pending_goto.clone() {
            self.goto(&hash, ctx);
        }
    }

    /// When the file whose diff is shown leaves its list in `new`: the one to show instead.
    fn successor_in(&self, new: &git::WorkStatus) -> Option<git::StatusFile> {
        let Some(DiffView {
            key: DiffKey::Work(file),
            ..
        }) = &self.diff
        else {
            return None;
        };
        successor(&self.work, new, file)
    }

    fn select(&mut self, row: usize, ctx: &egui::Context) {
        let Some(commit) = self.commits.get(row) else {
            return;
        };
        let stash = self.stash_at(row);
        if self.selected == Some(row) && self.stash_view == stash {
            return;
        }
        let hash = commit.hash.clone();
        self.selected = Some(row);
        self.stash_view = stash;
        self.file_view = None;
        self.compare = None;
        if matches!(
            self.diff,
            Some(DiffView {
                key: DiffKey::Commit { .. } | DiffKey::Range { .. },
                ..
            })
        ) || hash != WIP_HASH
        {
            self.diff = None;
            self.conflict = None;
        }
        if hash == WIP_HASH {
            self.detail = None;
            self.detail_hash = None;
            return;
        }
        self.load_detail(hash, ctx);
    }

    fn load_detail(&mut self, hash: String, ctx: &egui::Context) {
        self.detail = None;
        self.reword = None;
        self.detail_error = None;
        self.detail_hash = Some(hash.clone());
        let path = self.path.clone();
        let is_stash = self.stashes.iter().any(|stash| stash.hash == hash);
        spawn_with_viewport(&self.tx, ctx, self.diff_viewport(), move || {
            let detail = if is_stash {
                git::stash_detail(&path, &hash)
            } else {
                git::commit_detail(&path, &hash)
            };
            Msg::Detail(hash, detail)
        });
    }

    fn select_stash(&mut self, i: usize, ctx: &egui::Context) {
        let Some(stash) = self.stashes.get(i) else {
            return;
        };
        let hash = stash.hash.clone();
        self.stash_view = Some(i);
        self.selected = self.index.get(&hash).copied();
        self.scroll_to = self.selected;
        self.file_view = None;
        self.compare = None;
        self.diff = None;
        self.conflict = None;
        self.load_detail(hash, ctx);
    }

    fn select_hash(&mut self, hash: &str, ctx: &egui::Context) {
        match self.index.get(hash).copied() {
            Some(row) => {
                self.select(row, ctx);
                self.scroll_to = Some(row);
            }
            None => {
                self.status = Some((
                    crate::i18n::message(
                        "Commit {hash} is not in the loaded history",
                        &[("hash", hash.get(..8).unwrap_or(hash))],
                    ),
                    true,
                ));
            }
        }
    }

    /// Selects `hash`, loading more history first if it's further down.
    fn goto(&mut self, hash: &str, ctx: &egui::Context) {
        if self.index.contains_key(hash) {
            self.pending_goto = None;
            self.select_hash(hash, ctx);
        } else if self.has_more && self.history.len() < MAX_HISTORY {
            self.pending_goto = Some(hash.to_owned());
            self.load_more(ctx);
        } else {
            self.pending_goto = None;
            self.select_hash(hash, ctx);
        }
    }

    /// Shows a diff (or the conflict editor) in the central area; asking for the open one
    /// closes it.
    fn open_diff(&mut self, key: DiffKey, ctx: &egui::Context) {
        if self.diff.as_ref().is_some_and(|d| d.key == key) {
            self.diff_generation
                .store(0, std::sync::atomic::Ordering::Relaxed);
            self.diff = None;
            self.conflict = None;
            return;
        }
        self.conflict = match &key {
            DiffKey::Work(file) if file.area == git::Area::Conflicted => {
                conflict::ConflictEditor::open(&self.path, &file.path, self.work.in_progress)
            }
            _ => None,
        };
        let options = git::DiffOptions {
            ignore_ws: self.diff_ignore_ws,
            whole_file: Settings::get(ctx).diff_whole_file,
        };
        let cached = self
            .diff_cache
            .iter()
            .position(|(cached, opts, _)| cached == &key && *opts == options)
            .and_then(|index| self.diff_cache.remove(index));
        let mut view = DiffView::new(key);
        if let Some((key, options, data)) = cached {
            self.diff_generation
                .store(0, std::sync::atomic::Ordering::Relaxed);
            view.data = Some(Ok(data.clone()));
            self.diff_cache.push_back((key, options, data));
            self.diff = Some(view);
            return;
        }
        self.diff = Some(view);
        self.refresh_diff(ctx);
    }

    /// Reads the open diff again, showing the old one meanwhile.
    fn refresh_diff(&mut self, ctx: &egui::Context) {
        let Some(view) = &mut self.diff else { return };
        let request = view.next_request();
        self.diff_generation
            .store(request, std::sync::atomic::Ordering::Relaxed);
        let generation = self.diff_generation.clone();
        let key = view.key.clone();
        let path = self.path.clone();
        let opts = git::DiffOptions {
            ignore_ws: self.diff_ignore_ws,
            whole_file: Settings::get(ctx).diff_whole_file,
        };
        view.request_options = opts;
        let dark = Tokens::get(ctx).dark();
        let tx = self.tx.clone();
        let repaint = RepaintTargets::new(ctx, self.diff_viewport());
        std::thread::spawn(move || {
            let result = diff::load(&path, &key, opts);
            if generation.load(std::sync::atomic::Ordering::Relaxed) != request {
                return;
            }
            let to_colour = result.as_ref().ok().map(|data| data.lines.clone());
            if tx.send(Msg::Diff(request, result)).is_err() {
                return;
            }
            repaint.request();
            if let Some(lines) = to_colour
                && generation.load(std::sync::atomic::Ordering::Relaxed) == request
            {
                let file = match &key {
                    DiffKey::Commit { path, .. } | DiffKey::Range { path, .. } => path,
                    DiffKey::Work(file) => &file.path,
                };
                let spans = diff::colour(file, &lines, dark);
                if tx.send(Msg::DiffColors(request, spans)).is_ok() {
                    repaint.request();
                }
            }
        });
    }

    /// The theme changed: the open diff is coloured again.
    pub(crate) fn recolor(&mut self, ctx: &egui::Context) {
        self.diff_cache.clear();
        self.refresh_diff(ctx);
    }

    /// Starts comparing two points of history (replacing the comparison shown).
    fn compare(&mut self, compare: Compare, ctx: &egui::Context) {
        if matches!(
            self.diff,
            Some(DiffView {
                key: DiffKey::Range { .. },
                ..
            })
        ) {
            self.diff = None;
        }
        self.file_view = None;
        self.compare = Some(compare);
        self.reload_compare(ctx);
    }

    /// Reads the comparison's files again (the working tree or a branch moved).
    fn reload_compare(&mut self, ctx: &egui::Context) {
        self.compare_requests += 1;
        let request = self.compare_requests;
        let Some(c) = &mut self.compare else { return };
        c.request = request;
        let (path, base, target, since_fork) = (
            self.path.clone(),
            c.base.clone(),
            c.target.clone(),
            c.since_fork,
        );
        spawn(&self.tx, ctx, move || {
            let result = (|| {
                let base = git::resolve(&path, &base)?;
                let to = target.map(|t| git::resolve(&path, &t)).transpose()?;
                // The working tree goes with HEAD's history.
                let other = match &to {
                    Some(to) => to.clone(),
                    None => git::resolve(&path, "HEAD")?,
                };
                let from = if since_fork {
                    git::merge_base(&path, &base, &other)?
                } else {
                    base.clone()
                };
                Ok(CompareData {
                    files: git::diff_files(&path, &from, to.as_deref())?,
                    apart: git::count_apart(&path, &base, &other)?,
                    from,
                    to,
                })
            })();
            Msg::Compare(request, result)
        });
    }

    /// Shows `path`'s history or blame, loading what that tab needs.
    fn open_file_view(
        &mut self,
        path: String,
        rev: Option<String>,
        tab: file_view::FileTab,
        ctx: &egui::Context,
    ) {
        self.diff = None;
        self.conflict = None;
        let mut view = match self.file_view.take() {
            Some(mut v) if v.path == path && v.rev == rev => {
                v.tab = tab;
                v
            }
            _ => file_view::FileView::new(&path, rev.clone(), tab),
        };
        let needs = view.needs(tab);
        if needs && tab == file_view::FileTab::History {
            view.history_loading = true;
        }
        self.file_view = Some(view);
        if !needs {
            return;
        }
        let repo = self.path.clone();
        match tab {
            file_view::FileTab::History => {
                spawn_with_viewport(&self.tx, ctx, self.diff_viewport(), move || {
                    let result = git::file_history(&repo, rev.as_deref(), &path);
                    Msg::FileHistory(path, rev, result)
                })
            }
            file_view::FileTab::Blame => {
                let dark = Tokens::get(ctx).dark();
                spawn(&self.tx, ctx, move || {
                    let result = file_view::load_blame(&repo, rev.as_deref(), &path, dark);
                    Msg::Blame(path, rev, result)
                })
            }
        }
    }

    /// Keep a file history available beside the detached diff, following renames as the
    /// selected history entry changes. Loading it must not close the current diff.
    fn ensure_window_history(&mut self, ctx: &egui::Context) {
        let Some(diff) = &self.diff else { return };
        let (path, rev) = match &diff.key {
            DiffKey::Commit { hash, path } => (path.clone(), Some(hash.clone())),
            DiffKey::Work(file) => (file.path.clone(), None),
            DiffKey::Range { path, to, .. } => (path.clone(), to.clone()),
        };
        let matches = self.file_view.as_ref().is_some_and(|view| {
            view.path == path
                || view
                    .history
                    .as_ref()
                    .and_then(|h| h.as_ref().ok())
                    .is_some_and(|history| {
                        file_view::history_position(history, &diff.key).is_some()
                    })
        });
        if !matches {
            let diff = self.diff.take();
            let conflict = self.conflict.take();
            self.open_file_view(path, rev, file_view::FileTab::History, ctx);
            self.diff = diff;
            self.conflict = conflict;
        } else if let Some(view) = self
            .file_view
            .as_ref()
            .filter(|view| view.history.is_none() && !view.history_loading)
        {
            let (path, rev) = (view.path.clone(), view.rev.clone());
            let diff = self.diff.take();
            let conflict = self.conflict.take();
            self.open_file_view(path, rev, file_view::FileTab::History, ctx);
            self.diff = diff;
            self.conflict = conflict;
        }
    }

    fn diff_viewport(&self) -> Option<egui::ViewportId> {
        self.diff_window_id.filter(|_| self.diff_window)
    }

    fn reopen_diff(&mut self, ctx: &egui::Context) {
        if let Some(view) = self.diff.take() {
            self.conflict = None;
            self.open_diff(view.key, ctx);
        }
    }

    /// Runs git commands one after another (stopping at the first failure), then refreshes.
    fn run_ops(
        &mut self,
        label: &str,
        ops: Vec<Vec<String>>,
        refresh: Refresh,
        kind: OpKind,
        ctx: &egui::Context,
    ) {
        self.run_ops_ex(label, ops, refresh, kind, false, false, ctx);
    }

    /// [`run_undoable`](Self::run_undoable) with the uncommitted changes stashed first and
    /// applied again afterwards, whether the operation worked or not.
    fn run_undoable_autostash(
        &mut self,
        label: &str,
        ops: Vec<Vec<String>>,
        undo: Undo,
        ctx: &egui::Context,
    ) {
        let before = self.refs.head.clone();
        let autostash = !self.work.is_clean();
        self.run_ops_ex(
            label,
            ops,
            Refresh::All,
            OpKind::Normal(undo, before),
            false,
            autostash,
            ctx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn run_ops_ex(
        &mut self,
        label: &str,
        ops: Vec<Vec<String>>,
        refresh: Refresh,
        kind: OpKind,
        quiet: bool,
        autostash: bool,
        ctx: &egui::Context,
    ) {
        let confirmed = std::mem::take(&mut self.identity_confirmed);
        if self.busy_op.is_some() {
            return;
        }
        // Commits take the identity the policy and the saved answers give. When it does not fit,
        // the operation waits for the answer to the question.
        if !confirmed
            && ops
                .iter()
                .any(|op| crate::commit_identity::creates_commits(op))
        {
            let profiles = crate::settings::Settings::get(ctx).profiles;
            match crate::commit_identity::plan(&self.path, &profiles) {
                crate::commit_identity::Plan::Git => {
                    crate::commit_identity::use_for(&self.path, None);
                }
                crate::commit_identity::Plan::Use {
                    identity,
                    personal_in_company,
                } => {
                    crate::commit_identity::use_for(&self.path, Some(&identity));
                    if personal_in_company {
                        crate::enterprise_audit::personal_commit(ctx);
                    }
                }
                plan @ crate::commit_identity::Plan::Ask { .. } => {
                    self.identity_ask = Some(IdentityAsk {
                        plan,
                        name: String::new(),
                        email: String::new(),
                        error: None,
                        pending: PendingOps {
                            label: label.to_owned(),
                            ops,
                            refresh,
                            kind,
                            quiet,
                            autostash,
                        },
                    });
                    return;
                }
            }
        }
        // A push that would send company-email commits to another company's or a personal remote
        // waits for confirmation, the same as a commit with an identity that does not fit.
        if !confirmed
            && let Some(warning) = ops
                .iter()
                .find_map(|op| crate::commit_identity::push_warning(&self.path, op.as_slice()))
        {
            self.push_ask = Some(PushAsk {
                warning,
                pending: PendingOps {
                    label: label.to_owned(),
                    ops,
                    refresh,
                    kind,
                    quiet,
                    autostash,
                },
            });
            return;
        }
        self.prompt = None;
        self.busy_op = Some(label.to_owned());
        self.op_started = Some(Instant::now());
        if !quiet {
            self.status = None;
        }
        self.last_op = Some(PendingOp {
            label: label.to_owned(),
            ops: ops.clone(),
            refresh,
            kind: kind.clone(),
            quiet,
            autostash,
        });
        let path = self.path.clone();
        let label = label.to_owned();
        let creds = self.credentials.clone();
        spawn(&self.tx, ctx, move || {
            let mut result = Ok(String::new());
            let mut stashed = false;
            if autostash {
                match git::run(Some(&path), &["stash", "push", "-m", AUTOSTASH]) {
                    Ok(out) => stashed = !out.contains("No local changes"),
                    Err(e) => result = Err(format!("could not stash your changes: {e}")),
                }
            }
            let mut kind = kind;
            if let OpKind::Normal(Undo::BranchGroup(branches), _) = &kind {
                let mode = ops
                    .first()
                    .and_then(|op| op.get(1))
                    .map(String::as_str)
                    .unwrap_or("-d");
                (result, kind) = delete_branch_group(branches, &label, |name| {
                    git::run(Some(&path), &["branch", mode, "--", name])
                });
            } else {
                for op in &ops {
                    if result.is_err() {
                        break;
                    }
                    let args: Vec<&str> = op.iter().map(String::as_str).collect();
                    result = if quiet {
                        git::run_quiet_with(Some(&path), &args, creds.as_ref())
                    } else {
                        git::run_with(Some(&path), &args, creds.as_ref())
                    };
                }
            }
            // The changes come back however it went; staged ones staged again when possible.
            if stashed {
                let pop = git::run(Some(&path), &["stash", "pop", "--index"])
                    .or_else(|_| git::run(Some(&path), &["stash", "pop"]));
                if let Err(e) = pop {
                    result = Err(match result {
                        Ok(_) => format!("{AUTOSTASH_CONFLICT}: {e}"),
                        Err(before) => format!("{before}\n{AUTOSTASH_CONFLICT}: {e}"),
                    });
                }
            }
            // For HEAD moves, the new HEAD is what redo goes back to.
            let kind = match kind {
                OpKind::Normal(Undo::HeadMove { mode }, before) if result.is_ok() => {
                    OpKind::Normal(
                        Undo::HeadMove { mode },
                        format!("{before}\u{0}{}", git::head(&path)),
                    )
                }
                other => other,
            };
            Msg::OpDone {
                label,
                result,
                refresh,
                kind,
                quiet,
            }
        });
    }

    /// Runs `ops` as an undoable step.
    fn run_undoable(
        &mut self,
        label: &str,
        ops: Vec<Vec<String>>,
        refresh: Refresh,
        undo: Undo,
        ctx: &egui::Context,
    ) {
        let before = self.refs.head.clone();
        self.run_ops(label, ops, refresh, OpKind::Normal(undo, before), ctx);
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_dragged_commit(
        &mut self,
        source: String,
        branch: String,
        expected_tip: String,
        merge: bool,
        no_commit: bool,
        include_source: bool,
        ctx: &egui::Context,
    ) {
        if self.busy_op.is_some() {
            return;
        }
        let label = if merge { "Merge" } else { "Cherry-pick" }.to_owned();
        self.busy_op = Some(label.clone());
        self.op_started = Some(Instant::now());
        self.status = None;
        let path = self.path.clone();
        spawn(&self.tx, ctx, move || {
            let result = execute_dragged_commit(
                &path,
                &source,
                &branch,
                &expected_tip,
                merge,
                no_commit,
                include_source,
            );
            let kind = match &result {
                Ok((_, None)) if !(merge && no_commit) => OpKind::Normal(
                    Undo::HeadMove { mode: "--keep" },
                    format!("{expected_tip}\u{0}{}", git::head(&path)),
                ),
                Ok((_, Some(previous)))
                    if !(merge && no_commit) && git::head(&path) != expected_tip =>
                {
                    let after = git::head(&path);
                    OpKind::Normal(
                        Undo::Custom {
                            undo: ops(&[
                                &["checkout", previous],
                                &["branch", "-f", &branch, &expected_tip],
                            ]),
                            redo: ops(&[&["checkout", &branch], &["reset", "--keep", &after]]),
                        },
                        String::new(),
                    )
                }
                _ => OpKind::Normal(Undo::None, String::new()),
            };
            Msg::OpDone {
                label,
                result: result.map(|(out, _)| out),
                refresh: Refresh::All,
                kind,
                quiet: false,
            }
        });
    }

    fn checkout(&mut self, target: &str, ctx: &egui::Context) {
        let previous = self
            .refs
            .current
            .clone()
            .unwrap_or_else(|| self.refs.head.clone());
        let undo = if previous.is_empty() {
            Undo::None
        } else {
            Undo::Custom {
                undo: ops(&[&["checkout", &previous]]),
                redo: ops(&[&["checkout", target]]),
            }
        };
        self.run_undoable(
            &crate::i18n::message("Checkout {target}", &[("target", target)]),
            ops(&[&["checkout", target]]),
            Refresh::All,
            undo,
            ctx,
        );
    }

    /// Moves `branch` to `target`, further on: checks it out if it isn't, and fast-forwards
    /// it with the uncommitted changes stashed around. Branches that have diverged get the
    /// choice of rebasing, merging or resetting in the toolbar instead. Undoing goes back and
    /// puts the branch where it was.
    fn move_branch(&mut self, branch: &str, target: &str, ctx: &egui::Context) {
        let Some(was) = self
            .refs
            .local
            .iter()
            .find(|b| b.name == branch)
            .map(|b| b.target.clone())
        else {
            return self.checkout(branch, ctx);
        };
        let current = self.refs.current.as_deref() == Some(branch);
        let (only_here, only_there) = self.divergence(branch, target);
        if only_here > 0 {
            self.prompt = Some(self.diverged_prompt(branch, target, only_here, only_there));
            return;
        }
        let mut run = Vec::new();
        if !current {
            run.push(vec!["checkout".to_owned(), branch.to_owned()]);
        }
        run.push(vec![
            "merge".to_owned(),
            "--ff-only".to_owned(),
            target.to_owned(),
        ]);
        let (label, undo) = if current {
            (
                crate::i18n::message(
                    "Fast-forward {branch} to {target}",
                    &[("branch", branch), ("target", target)],
                ),
                Undo::HeadMove { mode: "--keep" },
            )
        } else {
            (
                crate::i18n::message(
                    "Checkout {branch} at {target}",
                    &[("branch", branch), ("target", target)],
                ),
                self.back_to_previous(branch, &was, run.clone()),
            )
        };
        self.run_undoable_autostash(&label, run, undo, ctx);
    }

    /// Undoing a move of `branch` that checked it out: back to the branch before, and
    /// `branch` back at `was`.
    fn back_to_previous(&self, branch: &str, was: &str, redo: Vec<Vec<String>>) -> Undo {
        let previous = self
            .refs
            .current
            .clone()
            .unwrap_or_else(|| self.refs.head.clone());
        if previous.is_empty() {
            return Undo::None;
        }
        Undo::Custom {
            undo: ops(&[&["checkout", &previous], &["branch", "-f", branch, was]]),
            redo,
        }
    }

    /// Commits only on `a`, and only on `b`.
    fn divergence(&self, a: &str, b: &str) -> (u32, u32) {
        let range = format!("{a}...{b}");
        git::run(
            Some(&self.path),
            &["rev-list", "--left-right", "--count", &range],
        )
        .ok()
        .and_then(|out| {
            let (l, r) = out.trim().split_once(char::is_whitespace)?;
            Some((l.trim().parse().ok()?, r.trim().parse().ok()?))
        })
        .unwrap_or((0, 0))
    }

    /// What can be done when `branch` can't simply move to `target`: rebase it, merge, or
    /// reset it there (git's own `--autostash` keeps the changes through each).
    fn diverged_prompt(&self, branch: &str, target: &str, here: u32, there: u32) -> Prompt {
        let current = self.refs.current.as_deref() == Some(branch);
        let was = self
            .refs
            .local
            .iter()
            .find(|b| b.name == branch)
            .map(|b| b.target.clone())
            .unwrap_or_default();
        let commits = |n: u32| {
            if n == 1 {
                crate::i18n::tr("1 commit").to_owned()
            } else {
                crate::i18n::message("{count} commits", &[("count", &n.to_string())])
            }
        };
        let option = |label: String, tip: String, step: &[&str], danger: bool| {
            let mut run = Vec::new();
            if !current {
                run.push(vec!["checkout".to_owned(), branch.to_owned()]);
            }
            run.push(step.iter().map(|s| (*s).to_owned()).collect());
            let undo = if current {
                Undo::HeadMove { mode: "--keep" }
            } else {
                self.back_to_previous(branch, &was, run.clone())
            };
            let action = Action::UndoableOps {
                label: label.clone(),
                ops: run,
                refresh: Refresh::All,
                undo,
            };
            (label, tip, action, danger)
        };
        Prompt {
            text: crate::i18n::message(
                "{branch} and {target} have diverged: {here} only on {branch}, {there} only on {target}.",
                &[
                    ("branch", branch),
                    ("target", target),
                    ("here", &commits(here)),
                    ("there", &commits(there)),
                ],
            ),
            options: vec![
                option(
                    crate::i18n::message(
                        "Rebase {branch} onto {target}",
                        &[("branch", branch), ("target", target)],
                    ),
                    crate::i18n::message(
                        "Replays {branch}'s {commits} on top of {target}",
                        &[
                            ("branch", branch),
                            ("commits", &commits(here)),
                            ("target", target),
                        ],
                    ),
                    &["rebase", "--autostash", target],
                    false,
                ),
                option(
                    crate::i18n::message(
                        "Merge {target} into {branch}",
                        &[("target", target), ("branch", branch)],
                    ),
                    crate::i18n::tr("A merge commit joins the two").to_owned(),
                    &["merge", "--autostash", "--no-edit", target],
                    false,
                ),
                option(
                    crate::i18n::message(
                        "Reset {branch} to {target}",
                        &[("branch", branch), ("target", target)],
                    ),
                    crate::i18n::message(
                        "Moves {branch} to {target}, leaving out its {commits}; Undo brings them back",
                        &[
                            ("branch", branch),
                            ("target", target),
                            ("commits", &commits(here)),
                        ],
                    ),
                    &["reset", "--keep", target],
                    true,
                ),
            ],
        }
    }

    /// The latest commit is amended (its message only, whatever is staged); an older one is
    /// reworded by an interactive rebase from its parent.
    fn reword_commit(&mut self, hash: String, message: String, ctx: &egui::Context) {
        if self.busy_op.is_some() {
            return;
        }
        self.reword = None;
        if hash == self.refs.head {
            let (subject, body) = message.split_once("\n\n").unwrap_or((&message, ""));
            let mut amend = vec![
                "commit",
                "--amend",
                "--only",
                "--allow-empty",
                "-m",
                subject,
            ];
            if !body.is_empty() {
                amend.extend(["-m", body]);
            }
            self.run_undoable(
                &crate::i18n::message("Edit the message of {hash}", &[("hash", short(&hash))]),
                ops(&[&amend]),
                Refresh::All,
                Undo::HeadMove { mode: "--keep" },
                ctx,
            );
            return;
        }
        self.quick_edit(hash, QuickEdit::Reword(message), ctx);
    }

    /// Lists the commits a quick edit of `hash` replays (from its parent; from its
    /// grandparent to move it down), then runs the rebase (see `Msg::QuickEditCommits`).
    fn quick_edit(&mut self, hash: String, edit: QuickEdit, ctx: &egui::Context) {
        if self.busy_op.is_some() {
            return;
        }
        // The latest commit dropped: a reset, which keeps the uncommitted changes.
        if matches!(edit, QuickEdit::Drop) && hash == self.refs.head {
            self.run_undoable(
                &crate::i18n::message("Drop {hash}", &[("hash", short(&hash))]),
                ops(&[&["reset", "--keep", &format!("{hash}^")]]),
                Refresh::All,
                Undo::HeadMove { mode: "--keep" },
                ctx,
            );
            return;
        }
        let onto = match edit {
            QuickEdit::MoveDown => format!("{hash}~2"),
            _ => format!("{hash}^"),
        };
        let path = self.path.clone();
        spawn(&self.tx, ctx, move || {
            let result = git::rebase_commits(&path, &onto);
            Msg::QuickEditCommits { hash, edit, result }
        });
    }

    fn checkout_remote(&mut self, remote_branch: &str, ctx: &egui::Context) {
        // `origin/feature` → local `feature` tracking it (or just switch if it exists).
        let local = remote_branch
            .split_once('/')
            .map(|(_, b)| b)
            .unwrap_or(remote_branch)
            .to_owned();
        if self.refs.local.iter().any(|b| b.name == local) {
            self.checkout(&local, ctx);
            return;
        }
        let previous = self
            .refs
            .current
            .clone()
            .unwrap_or_else(|| self.refs.head.clone());
        self.run_undoable(
            &crate::i18n::message("Checkout {target}", &[("target", &local)]),
            ops(&[&["checkout", "--track", remote_branch]]),
            Refresh::All,
            Undo::Custom {
                undo: ops(&[&["checkout", &previous], &["branch", "-D", &local]]),
                redo: ops(&[&["checkout", "--track", remote_branch]]),
            },
            ctx,
        );
    }

    /// Once per tab, on a GitHub / GitLab repository: tells the avatar loader where its authors'
    /// account pictures are.
    fn hint_avatars(&mut self, ctx: &egui::Context) {
        if self.avatars_hinted
            || !crate::enterprise::permissions(ctx).avatars
            || !Settings::get(ctx).avatars
        {
            return;
        }
        let Some(forge) = self.forge else { return };
        let Some((host, path)) = self
            .remotes
            .iter()
            .find(|r| r.name == "origin")
            .or_else(|| self.remotes.first())
            .and_then(|r| forge::location(&r.url))
        else {
            return;
        };
        self.avatars_hinted = true;
        let repo = self.path.clone();
        let mut emails: Vec<String> = self.history.iter().map(|c| c.email.clone()).collect();
        emails.sort();
        emails.dedup();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            match forge {
                Forge::GitHub => {
                    for (email, url) in forge::github_avatars(&repo, &host, &path) {
                        crate::avatars::hint(&email, crate::avatars::Hint::Url(url));
                    }
                }
                Forge::Gitea => {}
                Forge::GitLab => {
                    for email in emails {
                        crate::avatars::hint(&email, crate::avatars::Hint::GitLab(host.clone()));
                    }
                }
            }
            ctx.request_repaint();
        });
    }

    /// HTTPS credentials for this tab's git commands (from the clone that made it).
    pub fn set_credentials(&mut self, creds: git::Credentials) {
        self.credentials = Some(creds);
    }

    fn default_remote(&self) -> Option<String> {
        self.remotes
            .iter()
            .map(|r| r.name.as_str())
            .find(|r| *r == "origin")
            .or_else(|| self.remotes.first().map(|r| r.name.as_str()))
            .map(str::to_owned)
    }

    fn push(&mut self, ctx: &egui::Context) {
        let Some(current) = self.refs.current.clone() else {
            self.status = Some((
                crate::i18n::tr("Push needs a checked-out branch").to_owned(),
                true,
            ));
            return;
        };
        let has_upstream = self
            .refs
            .local
            .iter()
            .any(|b| b.name == current && !b.upstream.is_empty() && !b.upstream_gone());
        if has_upstream {
            self.run_ops(
                "Push",
                ops(&[&["push"]]),
                Refresh::All,
                OpKind::Normal(Undo::None, String::new()),
                ctx,
            );
            return;
        }
        // A first push to a multi-remote repository requires a destination choice.
        if self.remotes.len() > 1 {
            self.prompt = Some(Prompt {
                text: crate::i18n::tr("Choose a remote for the first push").to_owned(),
                options: self
                    .remotes
                    .iter()
                    .map(|remote| {
                        let label = crate::i18n::message(
                            "Push {branch} to {remote}",
                            &[("branch", &current), ("remote", &remote.name)],
                        );
                        (
                            label.clone(),
                            remote.url.clone(),
                            Action::Ops {
                                label,
                                ops: ops(&[&["push", "-u", &remote.name, &current]]),
                                refresh: Refresh::All,
                            },
                            false,
                        )
                    })
                    .collect(),
            });
            return;
        }
        // First push of a branch: publish it and track the remote one.
        match self.default_remote() {
            Some(remote) => self.run_ops(
                &crate::i18n::message(
                    "Push {branch} to {remote}",
                    &[("branch", &current), ("remote", &remote)],
                ),
                ops(&[&["push", "-u", &remote, &current]]),
                Refresh::All,
                OpKind::Normal(Undo::None, String::new()),
                ctx,
            ),
            None => {
                self.status = Some((
                    crate::i18n::tr("This repository has no remote to push to").to_owned(),
                    true,
                ))
            }
        }
    }

    fn push_options(&self, ui: &mut egui::Ui, acts: &mut Vec<Action>, idle: bool) {
        let Some(current) = &self.refs.current else {
            return;
        };
        let upstream_exists = self
            .refs
            .local
            .iter()
            .any(|b| &b.name == current && !b.upstream.is_empty() && !b.upstream_gone());
        for remote in &self.remotes {
            ui.label(egui::RichText::new(&remote.name).strong());
            if ui
                .add_enabled(
                    idle,
                    egui::Button::new(crate::i18n::message(
                        "Push to {remote}",
                        &[("remote", &remote.name)],
                    )),
                )
                .clicked()
            {
                let mut args = vec![
                    "push".to_owned(),
                    "--".to_owned(),
                    remote.name.clone(),
                    format!("refs/heads/{current}:refs/heads/{current}"),
                ];
                if !upstream_exists {
                    args.insert(1, "-u".to_owned());
                }
                acts.push(Action::Ops {
                    label: crate::i18n::message(
                        "Push {branch} to {remote}",
                        &[("branch", current), ("remote", &remote.name)],
                    ),
                    ops: vec![args],
                    refresh: Refresh::All,
                });
                ui.close();
            }
            if ui
                .add_enabled(idle, egui::Button::new(crate::i18n::tr("Force push…")))
                .clicked()
            {
                acts.push(Action::Dialog(force_push_dialog(current, &remote.name)));
                ui.close();
            }
            ui.separator();
        }
    }

    fn commit(&mut self, ctx: &egui::Context) {
        let summary = self.commit_summary.trim();
        if summary.is_empty() {
            self.status = Some((
                crate::i18n::tr("Write a commit summary first").to_owned(),
                true,
            ));
            return;
        }
        if !self.work.conflicted.is_empty() {
            self.status = Some((
                crate::i18n::tr("Resolve the conflicted files first").to_owned(),
                true,
            ));
            return;
        }
        self.commit_history =
            crate::commit_messages::record(&self.path, summary, self.commit_body.trim());
        let mut commit = vec!["commit".to_owned()];
        if self.amend {
            commit.push("--amend".to_owned());
        }
        commit.extend(["-m".to_owned(), summary.to_owned()]);
        let body = self.commit_body.trim();
        if !body.is_empty() {
            commit.extend(["-m".to_owned(), body.to_owned()]);
        }
        let mut steps = Vec::new();
        // A rebase stopped on conflicts finishes with `rebase --continue`, not a new commit.
        if self.work.in_progress == Some(InProgress::Rebase) {
            steps.push(vec!["rebase".to_owned(), "--continue".to_owned()]);
            self.run_ops(
                "Continue rebase",
                steps,
                Refresh::All,
                OpKind::Normal(Undo::None, String::new()),
                ctx,
            );
            return;
        }
        // Nothing staged: commit everything, like "Stage all and commit" (an amend with
        // nothing staged only rewrites the message).
        if self.work.staged.is_empty() && !self.amend {
            steps.push(vec!["add".to_owned(), "-A".to_owned()]);
        }
        steps.push(commit);
        let label = if self.amend { "Amend" } else { "Commit" };
        self.run_undoable(
            label,
            steps,
            Refresh::All,
            Undo::HeadMove { mode: "--soft" },
            ctx,
        );
    }

    /// Merges `branch` with a message the user wrote, and keeps that message in the history.
    fn merge_with_message(
        &mut self,
        branch: &str,
        current: &str,
        summary: &str,
        body: &str,
        no_ff: bool,
        ctx: &egui::Context,
    ) {
        self.commit_history = crate::commit_messages::record(&self.path, summary, body);
        let mut merge = vec!["merge".to_owned()];
        if no_ff {
            merge.push("--no-ff".to_owned());
        }
        // One -m keeps the summary and description as a single message.
        let message = if body.is_empty() {
            summary.to_owned()
        } else {
            format!("{summary}\n\n{body}")
        };
        merge.extend([
            "--no-edit".to_owned(),
            "-m".to_owned(),
            message,
            branch.to_owned(),
        ]);
        let label = crate::i18n::message(
            "Merge {branch} into {current}",
            &[("branch", branch), ("current", current)],
        );
        self.run_undoable(
            &label,
            vec![merge],
            Refresh::All,
            Undo::HeadMove { mode: "--keep" },
            ctx,
        );
    }

    fn stash_push(
        &mut self,
        message: &str,
        paths: &[String],
        snapshot: &WorkStatus,
        ctx: &egui::Context,
    ) {
        let current = match git::status(&self.path) {
            Ok(current) => current,
            Err(error) => {
                self.status = Some((error, true));
                return;
            }
        };
        if current.staged != snapshot.staged
            || current.unstaged != snapshot.unstaged
            || current.conflicted != snapshot.conflicted
        {
            self.status = Some((
                crate::i18n::tr("Changes have changed; reopen the stash dialog.").to_owned(),
                true,
            ));
            self.reload_status(ctx);
            return;
        }
        let mut args: Vec<String> =
            vec!["stash".into(), "push".into(), "--include-untracked".into()];
        if !message.trim().is_empty() {
            args.extend(["-m".into(), message.trim().to_owned()]);
        }
        if !paths.is_empty() {
            args.push("--".into());
            args.extend(paths.iter().map(|path| format!(":(literal){path}")));
        }
        let redo = vec![args.clone()];
        self.run_undoable(
            "Stash",
            vec![args],
            Refresh::All,
            Undo::Custom {
                undo: ops(&[&["stash", "pop", "--index"]]),
                redo,
            },
            ctx,
        );
    }

    fn undo(&mut self, ctx: &egui::Context) {
        if self.busy_op.is_some() {
            return;
        }
        if let Some(entry) = self.undo_stack.pop() {
            let label = crate::i18n::message("Undo {operation}", &[("operation", &entry.label)]);
            let steps = entry.undo.clone();
            self.run_ops(&label, steps, Refresh::All, OpKind::Undo(entry), ctx);
        }
    }

    fn redo(&mut self, ctx: &egui::Context) {
        if self.busy_op.is_some() {
            return;
        }
        if let Some(entry) = self.redo_stack.pop() {
            let label = crate::i18n::message("Redo {operation}", &[("operation", &entry.label)]);
            let steps = entry.redo.clone();
            self.run_ops(&label, steps, Refresh::All, OpKind::Redo(entry), ctx);
        }
    }

    fn run_search(&mut self, ctx: &egui::Context) {
        let query = self.search.query.trim().to_owned();
        self.search.edited = None;
        if query.is_empty() {
            self.search.results.clear();
            self.search.matches.clear();
            self.search.searched.clear();
            return;
        }
        self.search.running = true;
        let path = self.path.clone();
        let code = self.search.code;
        spawn(&self.tx, ctx, move || {
            let result = if code {
                git::search_code(&path, &query)
            } else {
                git::search(&path, &query)
            };
            Msg::Search(query, result)
        });
    }

    fn search_step(&mut self, delta: i32, ctx: &egui::Context) {
        let n = self.search.results.len();
        if n == 0 {
            return;
        }
        let cur = self.search.current as i32 + delta;
        self.search.current = cur.rem_euclid(n as i32) as usize;
        if let Some(hash) = self.search.results.get(self.search.current).cloned() {
            self.goto(&hash, ctx);
        }
    }

    fn start_terminal(
        &mut self,
        shell: Option<ShellSpec>,
        cwd: Option<PathBuf>,
        ctx: &egui::Context,
    ) {
        set_git_log_open(ctx, false);
        let shell = shell.unwrap_or_else(|| crate::terminal::default_shell(ctx));
        let cwd = cwd.unwrap_or_else(|| self.path.clone());
        match Terminal::spawn(&cwd, &shell, ctx) {
            Ok(term) => {
                self.terminals.push(term);
                self.active_terminal = self.terminals.len() - 1;
                self.terminal_error = None;
                self.terminal_open = true;
            }
            Err(e) => {
                self.terminal_error = Some(e);
                self.terminal_open = true;
            }
        }
    }

    fn check_repository_policy(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.policy_check {
            match rx.try_recv() {
                Ok(result) => {
                    self.policy_result = Some(result);
                    self.policy_check = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.policy_result = Some(Err(
                        "Cannot check repository remotes against the enterprise policy.".into(),
                    ));
                    self.policy_check = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.policy_check.is_none()
            && self
                .policy_checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            let (tx, rx) = channel();
            let path = self.path.clone();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let result = crate::enterprise::repository_allowed(&path);
                let _ = tx.send(result);
                repaint.request_repaint();
            });
            self.policy_check = Some(rx);
            self.policy_checked = Some(Instant::now());
        }
        ctx.request_repaint_after(Duration::from_secs(2));
    }

    /// Drains finished background work and file-system events.
    /// Drains the results of background work. `focused` says whether this tab is the one shown:
    /// only it fetch periodically (see [`Self::auto_fetch`]).
    pub fn poll(&mut self, ctx: &egui::Context, focused: bool) {
        self.check_repository_policy(ctx);
        if !matches!(self.policy_result, Some(Ok(()))) {
            return;
        }
        while let Ok(msg) = self.rx.try_recv() {
            self.handle(msg, ctx);
        }

        if let Some(at) = self.pr_refresh_at {
            let remaining = at.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.pr_refresh_at = None;
                self.load_prs(ctx);
            } else {
                ctx.request_repaint_after(remaining);
            }
        }

        // Changes on disk, debounced.
        if let Some(rx) = &self.fs_rx {
            while let Ok(git_dir) = rx.try_recv() {
                let was = self.fs_pending.map(|(g, _)| g).unwrap_or(false);
                self.fs_pending = Some((was || git_dir, Instant::now()));
            }
        }
        if let Some((git_dir, at)) = self.fs_pending
            && at.elapsed() > Duration::from_millis(400)
            && !self.loading
            && self.busy_op.is_none()
        {
            self.fs_pending = None;
            if git_dir {
                self.reload(ctx);
            } else {
                self.reload_status(ctx);
            }
        }

        // Background fetch: only the tab shown. The others wait until they take the focus.
        if focused {
            self.auto_fetch(ctx, false);
            if self.auto_fetch_minutes(ctx) > 0 {
                ctx.request_repaint_after(Duration::from_secs(30));
            }
        }

        // Debounced search while typing.
        if let Some(at) = self.search.edited
            && at.elapsed() > Duration::from_millis(350)
        {
            self.run_search(ctx);
        } else if self.search.edited.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn handle(&mut self, msg: Msg, ctx: &egui::Context) {
        match msg {
            Msg::Editor(reply) => self.editor_reply(reply, ctx),
            Msg::CommitAiReview(generation, result) => {
                if generation == self.ai_generation && self.ai_cancel.take().is_some() {
                    match result {
                        Ok(review) => self.ai_review = Some(review),
                        Err(error) => self.ai_result = Some(Err(error)),
                    }
                }
            }
            Msg::CommitAi(generation, result) => {
                if generation == self.ai_generation && self.ai_cancel.is_some() {
                    self.ai_cancel = None;
                    match result {
                        Ok(message)
                            if self.commit_summary.trim().is_empty()
                                && self.commit_body.trim().is_empty() =>
                        {
                            self.commit_summary = message.summary;
                            self.commit_body = message.description;
                            self.ai_result = None;
                            self.ai_confirm_apply = false;
                        }
                        Ok(message) => {
                            self.ai_result = Some(Ok(message));
                            self.ai_confirm_apply = true;
                        }
                        Err(error) => {
                            self.ai_result = Some(Err(error));
                            self.ai_confirm_apply = false;
                        }
                    }
                }
            }
            Msg::Loaded(result) => {
                self.loading = false;
                match result {
                    Ok(loaded) => {
                        crate::branch_history::observe(&self.path, &loaded.refs, &loaded.history);
                        self.load_error = None;
                        self.refs = loaded.refs;
                        self.has_more = loaded.history.len() >= loaded.requested;
                        self.history = loaded.history;
                        self.diff_successor = self.successor_in(&loaded.work);
                        self.work = loaded.work;
                        self.worktrees = loaded.worktrees;
                        // Stash numbers shift when one is pushed or dropped; follow the commit.
                        let viewed = self
                            .stash_view
                            .and_then(|i| self.stashes.get(i))
                            .map(|s| s.hash.clone());
                        self.stashes = loaded.stashes;
                        self.stash_view =
                            viewed.and_then(|h| self.stashes.iter().position(|s| s.hash == h));
                        self.identity = loaded.identity;
                        self.commit_plan = Some(loaded.commit_plan);
                        let forge = loaded.forge;
                        self.remotes = loaded.remotes;
                        self.company_name = loaded.company_name;
                        if forge != self.forge {
                            self.forge = forge;
                            self.prs.clear();
                            self.prs_loaded = None;
                        }
                        if self
                            .prs_loaded
                            .is_none_or(|t| t.elapsed() > Duration::from_secs(120))
                        {
                            self.load_prs(ctx);
                        }
                        self.rebuild(ctx);
                        self.hint_avatars(ctx);
                        self.reload_compare(ctx);
                    }
                    Err(e) => self.load_error = Some(e),
                }
            }
            Msg::More(result) => {
                self.loading_more = false;
                match result {
                    Ok(page) => {
                        self.has_more = page.len() == git::LOG_PAGE;
                        // A reload in between may have loaded these already.
                        let known: HashSet<&str> =
                            self.history.iter().map(|c| c.hash.as_str()).collect();
                        let fresh: Vec<Commit> = page
                            .into_iter()
                            .filter(|c| !known.contains(c.hash.as_str()))
                            .collect();
                        self.history.extend(fresh);
                        self.rebuild(ctx);
                    }
                    Err(e) => self.status = Some((e, true)),
                }
            }
            Msg::Status(result) => match result {
                Ok(work) => {
                    self.diff_successor = self.successor_in(&work);
                    self.work = work;
                    self.rebuild(ctx);
                    if self.compare.as_ref().is_some_and(|c| c.target.is_none()) {
                        self.reload_compare(ctx);
                    }
                }
                Err(e) => self.status = Some((e, true)),
            },
            Msg::Detail(hash, result) => {
                if self.detail_hash.as_deref() == Some(hash.as_str()) {
                    match result {
                        Ok(d) => self.detail = Some(d),
                        Err(e) => self.detail_error = Some(e),
                    }
                }
            }
            Msg::RebaseCommits {
                onto,
                label,
                result,
            } => match result {
                Ok(commits) if commits.is_empty() => {
                    self.status = Some((
                        crate::i18n::message(
                            "Nothing to rebase: {name} already contains every commit of this branch",
                            &[("name", &label)],
                        ),
                        true,
                    ));
                }
                Ok(commits) => {
                    self.diff = None;
                    self.conflict = None;
                    self.file_view = None;
                    self.rebase = Some(rebase::RebaseEditor::new(onto, label, commits));
                }
                Err(e) => {
                    self.status = Some((
                        crate::i18n::message("Interactive rebase: {error}", &[("error", &e)]),
                        true,
                    ))
                }
            },
            Msg::QuickEditCommits { hash, edit, result } => {
                let label = match &edit {
                    QuickEdit::Reword(_) => crate::i18n::message(
                        "Edit the message of {hash}",
                        &[("hash", short(&hash))],
                    ),
                    QuickEdit::Drop => {
                        crate::i18n::message("Drop {hash}", &[("hash", short(&hash))])
                    }
                    QuickEdit::MoveUp => {
                        crate::i18n::message("Move {hash} up", &[("hash", short(&hash))])
                    }
                    QuickEdit::MoveDown => {
                        crate::i18n::message("Move {hash} down", &[("hash", short(&hash))])
                    }
                };
                let result = result.and_then(|commits| {
                    let onto = match edit {
                        QuickEdit::MoveDown => format!("{hash}~2"),
                        _ => format!("{hash}^"),
                    };
                    let mut editor =
                        rebase::RebaseEditor::new(onto, short(&hash).to_owned(), commits);
                    let i = editor
                        .entries
                        .iter()
                        .position(|e| e.commit.hash == hash)
                        .ok_or("only commits of the checked-out branch can be edited")?;
                    match edit {
                        QuickEdit::Reword(message) => {
                            if let Some(entry) = editor.entries.get_mut(i) {
                                entry.step = rebase::Step::Reword;
                                entry.message = message;
                            }
                        }
                        QuickEdit::Drop => {
                            if let Some(entry) = editor.entries.get_mut(i) {
                                entry.step = rebase::Step::Drop;
                            }
                        }
                        // Oldest first: up is towards the end.
                        QuickEdit::MoveUp if i + 1 < editor.entries.len() => {
                            editor.entries.swap(i, i + 1);
                        }
                        QuickEdit::MoveDown if i > 0 => editor.entries.swap(i - 1, i),
                        QuickEdit::MoveUp | QuickEdit::MoveDown => {
                            return Err("there is no commit there to swap it with".to_owned());
                        }
                    }
                    if let Some(problem) = editor.problem() {
                        return Err(problem);
                    }
                    editor.command(&self.path)
                });
                match result {
                    Ok(command) => self.run_undoable(
                        &label,
                        vec![command],
                        Refresh::All,
                        Undo::HeadMove { mode: "--keep" },
                        ctx,
                    ),
                    Err(e) => self.status = Some((format!("{label}: {e}"), true)),
                }
            }
            Msg::FileHistory(path, rev, result) => {
                if let Some(view) = &mut self.file_view
                    && view.path == path
                    && view.rev == rev
                {
                    view.history = Some(result);
                    view.history_loading = false;
                }
            }
            Msg::Blame(path, rev, result) => {
                if let Some(view) = &mut self.file_view
                    && view.path == path
                    && view.rev == rev
                {
                    view.blame = Some(result);
                }
            }
            Msg::Diff(request, result) => {
                if let Some(view) = &mut self.diff {
                    view.arrived(request, result);
                }
            }
            Msg::DiffColors(request, spans) => {
                if let Some(view) = &mut self.diff
                    && view.request == request
                    && let Some(Ok(data)) = &mut view.data
                {
                    data.spans = spans;
                    if matches!(view.key, DiffKey::Commit { .. })
                        && data.lines.len() <= 1000
                        && data.lines.iter().map(|line| line.raw.len()).sum::<usize>() <= 512 * 1024
                    {
                        let options = view.request_options;
                        self.diff_cache.retain(|(key, _, _)| key != &view.key);
                        self.diff_cache
                            .push_back((view.key.clone(), options, data.clone()));
                        if self.diff_cache.len() > 8 {
                            self.diff_cache.pop_front();
                        }
                    }
                }
            }
            Msg::Compare(request, result) => {
                if let Some(c) = &mut self.compare
                    && c.request == request
                {
                    c.data = Some(result);
                }
            }
            Msg::Search(query, result) => {
                if query == self.search.query.trim() {
                    self.search.running = false;
                    self.search.searched = query;
                    match result {
                        Ok(hashes) => {
                            self.search.matches = hashes.iter().cloned().collect();
                            self.search.results = hashes;
                            self.search.current = 0;
                            if let Some(first) = self.search.results.first().cloned() {
                                self.goto(&first, ctx);
                            }
                        }
                        Err(e) => self.status = Some((e, true)),
                    }
                }
            }
            Msg::PatchDone { result, applied } => {
                self.busy_op = None;
                self.op_started = None;
                let label = crate::i18n::tr(if applied {
                    "Patch applied"
                } else {
                    "Patch saved"
                });
                self.status = Some(match result {
                    Ok(path) => (format!("{label}: {path}"), false),
                    Err(error) => (
                        format!(
                            "{}: {}",
                            crate::i18n::tr("Patch failed"),
                            crate::i18n::tr(&error)
                        ),
                        true,
                    ),
                });
                if applied {
                    self.reload_status(ctx);
                }
            }
            Msg::PrDetail(id, result) => {
                if let Some(view) = &mut self.pr_detail
                    && view.id == id
                {
                    view.result = Some(result);
                }
            }
            Msg::PrDiff(id, result) => {
                if let Some(view) = &mut self.pr_detail
                    && view.id == id
                {
                    view.diff = Some(result);
                }
            }
            Msg::PrFiles(id, result) => {
                if let Some(view) = &mut self.pr_detail
                    && view.id == id
                {
                    view.files = Some(result);
                }
            }
            Msg::PrComments(id, inline, result) => {
                if let Some(view) = &mut self.pr_detail
                    && view.id == id
                {
                    if inline {
                        view.inline = Some(result);
                    } else {
                        view.comments = Some(result);
                    }
                }
            }
            Msg::PrReviews(id, result) => {
                if let Some(view) = &mut self.pr_detail
                    && view.id == id
                {
                    view.reviews = Some(result);
                }
            }
            Msg::PrApproved(id, result) => self.pr_approved(id, result, ctx),
            Msg::PrClosed(id, result) => self.pr_closed(id, result, ctx),
            Msg::PrMerged(id, result) => self.pr_merged(id, result, ctx),
            Msg::Prs(forge, remote, result) => {
                if self.forge != Some(forge)
                    || self.default_remote().as_deref() != Some(remote.name.as_str())
                    || !self.remotes.contains(&remote)
                {
                    return;
                }
                match result {
                    Ok(prs) => {
                        self.prs = prs;
                        self.prs_remote = Some((forge, remote));
                        self.pr_error = None;
                    }
                    Err(e) => self.pr_error = Some(e),
                }
            }
            Msg::OpDone {
                label,
                result,
                refresh,
                kind,
                quiet,
            } => {
                self.busy_op = None;
                let long = self
                    .op_started
                    .take()
                    .is_some_and(|t| t.elapsed() > LONG_OP);
                match &result {
                    Ok(_) => {
                        if label == "Commit" || label == "Amend" || label == "Continue rebase" {
                            self.commit_summary.clear();
                            self.commit_body.clear();
                            self.amend = false;
                        }
                        // Quiet success for staging, which happens all the time.
                        if refresh == Refresh::All && !quiet {
                            self.status = Some((done(&label), false));
                        }
                        if label.contains("etch") {
                            self.load_prs(ctx);
                        }
                        if matches!(kind, OpKind::CreatePr) {
                            self.pr_refresh_at = Some(Instant::now() + PR_REFRESH_DELAY);
                            ctx.request_repaint_after(PR_REFRESH_DELAY);
                        }
                        self.record_undo(&label, kind);
                    }
                    Err(e) if git::is_auth_error(e) && !quiet => {
                        // Typed credentials that were refused are forgotten.
                        let refused = self.credentials.take().is_some();
                        self.status = Some((
                            crate::i18n::message(
                                "{operation}: sign-in needed",
                                &[("operation", crate::i18n::tr(&label))],
                            ),
                            true,
                        ));
                        let url = self
                            .default_remote()
                            .and_then(|r| self.remotes.iter().find(|x| x.name == r))
                            .map(|r| r.url.clone())
                            .unwrap_or_default();
                        self.dialog = Some(Dialog::credentials(&url, refused));
                    }
                    Err(e) if e.contains(AUTOSTASH_CONFLICT) => {
                        self.focus_wip = true;
                        self.status = Some((done(&label), false));
                        self.prompt = Some(Prompt {
                            text: crate::i18n::tr(
                                "Your changes didn't apply cleanly on top: fix the files marked as conflicted in Changes. They are kept in the stash as well.",
                            )
                            .to_owned(),
                            options: Vec::new(),
                        });
                        self.record_undo(&label, kind);
                    }
                    Err(e)
                        if label == "Pull"
                            && (e.contains("Not possible to fast-forward")
                                || e.contains("Diverging branches")) =>
                    {
                        let current = self.refs.current.clone().unwrap_or_default();
                        let upstream = self
                            .refs
                            .local
                            .iter()
                            .find(|b| b.name == current)
                            .map(|b| b.upstream.clone())
                            .unwrap_or_default();
                        let (here, there) = self.divergence(&current, &upstream);
                        self.prompt = Some(self.diverged_prompt(&current, &upstream, here, there));
                    }
                    Err(e) => {
                        self.focus_wip = e.contains("CONFLICT") || e.contains("could not apply");
                        self.status = Some((failed(&label, e), true));
                        // A failed undo stays undoable.
                        match kind {
                            OpKind::Undo(entry) => self.undo_stack.push(entry),
                            OpKind::Redo(entry) => self.redo_stack.push(entry),
                            OpKind::Partial(entry) => {
                                self.undo_stack.push(entry);
                                self.redo_stack.clear();
                            }
                            OpKind::Normal(..) | OpKind::CreatePr => {}
                        }
                    }
                }
                if long && !quiet {
                    self.finished = Some(match &result {
                        Ok(_) => (format!("{} · {}", self.name, done(&label)), false),
                        Err(e) => (
                            format!("{} · {}", self.name, failed(&label, &headline(e))),
                            true,
                        ),
                    });
                }
                match refresh {
                    Refresh::Status => self.reload_status(ctx),
                    Refresh::All => self.reload(ctx),
                }
            }
        }
    }

    fn record_undo(&mut self, label: &str, kind: OpKind) {
        match kind {
            OpKind::Normal(Undo::None | Undo::BranchGroup(_), _) | OpKind::CreatePr => {}
            OpKind::Partial(entry) => {
                self.undo_stack.push(entry);
                self.redo_stack.clear();
            }
            OpKind::Normal(Undo::HeadMove { mode }, heads) => {
                let (before, after) = heads.split_once('\u{0}').unwrap_or(("", ""));
                if before.is_empty() || after.is_empty() || before == after {
                    return;
                }
                self.undo_stack.push(UndoEntry {
                    label: label.to_owned(),
                    undo: ops(&[&["reset", mode, before]]),
                    redo: ops(&[&["reset", mode, after]]),
                });
                self.redo_stack.clear();
            }
            OpKind::Normal(Undo::Custom { undo, redo }, _) => {
                self.undo_stack.push(UndoEntry {
                    label: label.to_owned(),
                    undo,
                    redo,
                });
                self.redo_stack.clear();
            }
            OpKind::Undo(entry) => self.redo_stack.push(entry),
            OpKind::Redo(entry) => self.undo_stack.push(entry),
        }
        // Plenty for a session.
        if self.undo_stack.len() > 50 {
            self.undo_stack.remove(0);
        }
    }

    pub(crate) fn apply(&mut self, action: Action, ctx: &egui::Context) {
        if self.policy_result.as_ref().is_some_and(Result::is_err) {
            return;
        }
        let plain = OpKind::Normal(Undo::None, String::new());
        match action {
            Action::OpenPr(number) => self.open_pr(number, ctx),
            Action::CreatePatch { paths, destination } => {
                if self.busy_op.is_some() {
                    return;
                }
                self.busy_op = Some(crate::i18n::tr("Creating patch").to_owned());
                self.op_started = Some(Instant::now());
                self.status = None;
                let repo = self.path.clone();
                spawn(&self.tx, ctx, move || Msg::PatchDone {
                    result: git::create_patch(&repo, &paths, &destination),
                    applied: false,
                });
            }
            Action::ApplyPatch(path) => {
                if self.busy_op.is_some() {
                    return;
                }
                self.busy_op = Some(crate::i18n::tr("Applying patch").to_owned());
                self.op_started = Some(Instant::now());
                self.status = None;
                let repo = self.path.clone();
                spawn(&self.tx, ctx, move || Msg::PatchDone {
                    result: git::apply_patch(&repo, &path),
                    applied: true,
                });
            }
            Action::Select(row) => {
                self.copy_selected_branch = None;
                self.work_keys = false;
                self.diff_keys = false;
                self.select(row, ctx);
            }
            Action::SelectHash(hash) => {
                self.copy_selected_branch = None;
                self.goto(&hash, ctx);
            }
            Action::SelectBranch(name, hash) => {
                self.copy_selected_branch = Some(name.clone());
                self.work_keys = false;
                self.diff_keys = false;
                self.timeline_branch_target =
                    self.branch_history_view.then(|| (name, hash.clone()));
                self.goto(&hash, ctx);
            }
            Action::SelectStash(i) => {
                self.copy_selected_branch = None;
                self.select_stash(i, ctx);
            }
            Action::OpenDiff(key) => self.open_diff(key, ctx),
            Action::OpenHistoryDiff(key) => {
                if let DiffKey::Commit { hash, .. } = &key {
                    self.selected = self.index.get(hash).copied();
                    self.scroll_to = self.selected;
                    self.stash_view = None;
                    self.compare = None;
                    if self.detail_hash.as_deref() != Some(hash) {
                        self.load_detail(hash.clone(), ctx);
                    }
                }
                if self.diff.as_ref().is_none_or(|view| view.key != key) {
                    self.open_diff(key, ctx);
                }
            }
            Action::FocusWorkFile(file) => {
                self.work_keys = true;
                self.diff_keys = false;
                self.work_key_file = Some(file);
            }
            Action::FocusDetailFile(key) => {
                self.work_keys = true;
                self.diff_keys = false;
                self.detail_key_file = Some(key);
            }
            Action::FocusDiff => {
                self.work_keys = false;
                self.diff_keys = true;
            }
            Action::CloseDiff => {
                self.diff_generation
                    .store(0, std::sync::atomic::Ordering::Relaxed);
                self.work_keys = false;
                self.diff_keys = false;
                self.diff = None;
                self.diff_window = false;
                self.conflict = None;
            }
            Action::ToggleDiffWindow => {
                if self.diff_window {
                    self.diff_window = false;
                } else if let Some(key) = self.diff.as_ref().map(|view| view.key.clone()) {
                    static WINDOW_IDS: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(1);
                    let id = WINDOW_IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let mut window = Box::new(Self::with_filter(
                        self.path.clone(),
                        BranchFilter::default(),
                        ctx,
                    ));
                    window.diff_window = true;
                    window.diff_window_id =
                        Some(egui::ViewportId::from_hash_of(("diff_window", id)));
                    window.diff_ignore_ws = self.diff_ignore_ws;
                    if let Some(compare) = &self.compare {
                        window.apply(
                            Action::Compare {
                                base: compare.base.clone(),
                                base_label: compare.base_label.clone(),
                                target: compare.target.clone(),
                                target_label: compare.target_label.clone(),
                                since_fork: compare.since_fork,
                            },
                            ctx,
                        );
                    }
                    if let DiffKey::Commit { hash, .. } = &key {
                        window.load_detail(hash.clone(), ctx);
                    }
                    window.open_diff(key, ctx);
                    self.detached_request = Some(window);
                }
            }
            Action::Ops {
                label,
                ops,
                refresh,
            } => self.run_ops(&label, ops, refresh, plain, ctx),
            Action::UndoableOps {
                label,
                ops,
                refresh,
                undo,
            } => self.run_undoable(&label, ops, refresh, undo, ctx),
            Action::MergeWithMessage {
                branch,
                current,
                summary,
                body,
                no_ff,
            } => self.merge_with_message(&branch, &current, &summary, &body, no_ff, ctx),
            Action::Checkout(name) => self.checkout(&name, ctx),
            Action::MoveBranch { branch, target } => self.move_branch(&branch, &target, ctx),
            Action::BranchFilter(change) => {
                self.graph_filter.apply(change);
                self.reload(ctx);
            }
            Action::CheckoutRemote(name) => self.checkout_remote(&name, ctx),
            Action::Dialog(dialog) => self.dialog = Some(dialog),
            Action::ApplyDraggedCommit {
                source,
                branch,
                expected_tip,
                merge,
                no_commit,
                include_source,
            } => {
                self.apply_dragged_commit(
                    source,
                    branch,
                    expected_tip,
                    merge,
                    no_commit,
                    include_source,
                    ctx,
                );
            }
            Action::Commit => self.commit(ctx),
            Action::Fetch => {
                self.last_fetch = Instant::now();
                // Worktrees share the remotes: the automatic fetch of the others waits too.
                let common = self.common_dir();
                crate::fetch_schedule::mark_fetch(&common, self.last_fetch);
                self.run_ops(
                    "Fetch",
                    ops(&[&["fetch", "--all", "--prune"]]),
                    Refresh::All,
                    plain,
                    ctx,
                )
            }
            Action::Pull => self.run_undoable(
                "Pull",
                ops(&[&["pull", "--ff-only", "--autostash"]]),
                Refresh::All,
                Undo::HeadMove { mode: "--keep" },
                ctx,
            ),
            Action::PullBranch(branch) => {
                let remote_key = format!("branch.{branch}.remote");
                let merge_key = format!("branch.{branch}.merge");
                let config = git::run(Some(&self.path), &["config", "--get", &remote_key])
                    .and_then(|remote| {
                        git::run(Some(&self.path), &["config", "--get", &merge_key])
                            .map(|merge| (remote, merge))
                    });
                match config {
                    Ok((remote, merge))
                        if !remote.trim().is_empty() && merge.trim().starts_with("refs/heads/") =>
                    {
                        let refspec = format!("{}:refs/heads/{branch}", merge.trim());
                        self.run_ops(
                            &crate::i18n::message("Update {branch}", &[("branch", &branch)]),
                            vec![vec![
                                "fetch".into(),
                                "--".into(),
                                remote.trim().into(),
                                refspec,
                            ]],
                            Refresh::All,
                            plain,
                            ctx,
                        );
                    }
                    _ => {
                        self.status = Some((
                            crate::i18n::message(
                                "Cannot update {branch}: no valid upstream configured",
                                &[("branch", &branch)],
                            ),
                            true,
                        ))
                    }
                }
            }
            Action::Push => self.push(ctx),
            Action::Reload => self.reload(ctx),
            Action::LoadMore => self.load_more(ctx),
            Action::Undo => self.undo(ctx),
            Action::Redo => self.redo(ctx),
            Action::StashPush {
                message,
                paths,
                snapshot,
            } => self.stash_push(&message, &paths, &snapshot, ctx),
            Action::OpenTab(path) => self.open_request = Some(path),
            Action::ToggleTerminal => {
                if git_log_open(ctx) {
                    set_git_log_open(ctx, false);
                    self.terminal_open = false;
                }
                self.terminal_open = !self.terminal_open;
                if self.terminal_open && self.terminals.is_empty() {
                    self.start_terminal(None, None, ctx);
                }
            }
            Action::NewTerminal { shell, cwd } => self.start_terminal(shell, cwd, ctx),
            Action::CloseTerminal(i) => {
                if i < self.terminals.len() {
                    self.terminals.remove(i);
                }
                self.active_terminal = self
                    .active_terminal
                    .min(self.terminals.len().saturating_sub(1));
                if self.terminals.is_empty() {
                    self.terminal_open = false;
                }
            }
            Action::SelectTerminal(i) => self.active_terminal = i,
            Action::ToggleSearch => {
                self.search.open = !self.search.open;
                self.search.focus = self.search.open;
                if !self.search.open {
                    self.search.matches.clear();
                    self.search.results.clear();
                    self.search.searched.clear();
                }
            }
            Action::SearchStep(d) => self.search_step(d, ctx),
            Action::CreatePublishedPr {
                source,
                target,
                branch,
                base,
                title,
                body,
            } => {
                let (Some(forge @ (Forge::GitHub | Forge::Gitea)), Some(source), Some(target)) =
                    (self.forge, source, target)
                else {
                    return;
                };
                if self.busy_op.is_some() || !crate::enterprise::permissions(ctx).pull_requests {
                    return;
                }
                let expected_host = self
                    .default_remote()
                    .and_then(|name| self.remotes.iter().find(|r| r.name == name))
                    .and_then(|r| forge::location(&r.url))
                    .map(|(host, _)| host);
                if !forge::location(&target.url)
                    .is_some_and(|(host, _)| Some(host) == expected_host)
                {
                    self.status = Some((
                        crate::i18n::tr("The target remote must use the selected forge host.")
                            .to_owned(),
                        true,
                    ));
                    return;
                }
                let label = crate::i18n::message("Create {kind}", &[("kind", forge.noun())]);
                self.busy_op = Some(label.clone());
                self.op_started = Some(Instant::now());
                let path = self.path.clone();
                spawn(&self.tx, ctx, move || {
                    let result = forge::create_published_pr(
                        &path, forge, &source, &target, &branch, &base, &title, &body,
                    );
                    Msg::OpDone {
                        label,
                        result,
                        refresh: Refresh::All,
                        kind: OpKind::CreatePr,
                        quiet: false,
                    }
                });
            }
            Action::CreatePr {
                branch,
                base,
                title,
                body,
                draft,
            } => {
                let Some(forge) = self.forge else { return };
                if self.busy_op.is_some() || !crate::enterprise::permissions(ctx).pull_requests {
                    return;
                }
                let label = crate::i18n::message("Create {kind}", &[("kind", forge.noun())]);
                self.busy_op = Some(label.clone());
                self.op_started = Some(Instant::now());
                let path = self.path.clone();
                // Forge detection and PR listing use the default remote; publish there too.
                let remote = self
                    .default_remote()
                    .and_then(|name| self.remotes.iter().find(|r| r.name == name).cloned());
                let Some(remote) = remote else {
                    self.busy_op = None;
                    return;
                };
                spawn(&self.tx, ctx, move || {
                    // Preserve existing upstream configuration when publishing for a PR.
                    let pushed = git::run(
                        Some(&path),
                        &[
                            "push",
                            &remote.name,
                            &format!("refs/heads/{branch}:refs/heads/{branch}"),
                        ],
                    );
                    let result = pushed.and_then(|_| {
                        forge::create(&path, forge, &remote, &branch, &base, &title, &body, draft)
                    });
                    Msg::OpDone {
                        label,
                        result,
                        refresh: Refresh::All,
                        kind: OpKind::CreatePr,
                        quiet: false,
                    }
                });
            }
            Action::OpenUrl(url) => {
                let result =
                    crate::desktop_integration::open_url(&url, Settings::get(ctx).wsl_integration);
                if let Err(e) = result {
                    self.status = Some((
                        format!("{}: {e}", crate::i18n::tr("Could not open URL")),
                        true,
                    ));
                }
            }
            Action::OpenTaskUrl(url, browser, custom) => {
                if let Err(e) = crate::task_links::open(
                    &url,
                    &browser,
                    &custom,
                    Settings::get(ctx).wsl_integration,
                ) {
                    self.status = Some((
                        format!("{}: {e}", crate::i18n::tr("Could not open URL")),
                        true,
                    ));
                }
            }
            Action::OpenPath(rel) => {
                let path = crate::desktop_integration::desktop_path(&self.path.join(rel));
                let settings = Settings::get(ctx);
                let result = if path.is_file() {
                    crate::desktop_integration::open_file(
                        &path,
                        &settings.file_apps,
                        settings.windows_apps,
                    )
                } else {
                    open::that_detached(path).map_err(|e| e.to_string())
                };
                if let Err(e) = result {
                    self.status = Some((
                        format!("{}: {e}", crate::i18n::tr("Could not open path")),
                        true,
                    ));
                }
            }
            Action::FindInFiles => self.open_file_search(ctx),
            Action::EditFile(path, line) => self.open_text_editor(path, line, ctx),
            Action::OpenInEditor(rel) => {
                let settings = Settings::get(ctx);
                if let Err(e) = open_in_editor(
                    &settings.editor,
                    &self.path.join(rel),
                    None,
                    settings.windows_apps,
                ) {
                    self.status = Some((e, true));
                }
            }
            Action::OpenInEditorAt(rel, line) => {
                let settings = Settings::get(ctx);
                if let Err(e) = open_in_editor(
                    &settings.editor,
                    &self.path.join(rel),
                    Some(line),
                    settings.windows_apps,
                ) {
                    self.status = Some((e, true));
                }
            }
            Action::OpenWith(rel, editor, line) => {
                let settings = Settings::get(ctx);
                if let Err(e) =
                    open_in_editor(&editor, &self.path.join(rel), line, settings.windows_apps)
                {
                    self.status = Some((e, true));
                }
            }
            Action::ExternalMergetool(path) => {
                let tool = Settings::get(ctx).merge_tool;
                let mut args = vec!["mergetool".to_owned(), "--no-prompt".to_owned()];
                if !tool.trim().is_empty() {
                    args.push(format!("--tool={}", tool.trim()));
                }
                args.push("--".to_owned());
                args.push(path.clone());
                // The editor would keep the file as it was before the tool; closing it avoids
                // saving that stale text over the merge. The status refresh reopens it from disk.
                self.conflict = None;
                self.run_ops(
                    &crate::i18n::message("Merge tool for {path}", &[("path", &path)]),
                    vec![args],
                    Refresh::All,
                    plain,
                    ctx,
                );
            }
            Action::SetIdentity(name, email) => self.run_ops(
                crate::i18n::tr("Set identity"),
                ops(&[
                    &["config", "--local", "user.name", &name],
                    &["config", "--local", "user.email", &email],
                ]),
                Refresh::All,
                plain,
                ctx,
            ),
            Action::IdentityAnswer(index) => self.identity_answer(index, ctx),
            Action::IdentityCancel => self.identity_ask = None,
            Action::PushAnswer(go) => self.push_answer(go, ctx),
            Action::SetDiffOptions {
                split,
                ignore_ws,
                whole_file,
            } => {
                // Side by side and the whole file are kept for next time; whitespace is per tab.
                let mut settings = Settings::get(ctx);
                let reload =
                    ignore_ws != self.diff_ignore_ws || whole_file != settings.diff_whole_file;
                settings.diff_split = split;
                settings.diff_whole_file = whole_file;
                settings.set(ctx);
                self.diff_ignore_ws = ignore_ws;
                if reload {
                    self.diff_cache.clear();
                    self.reopen_diff(ctx);
                }
            }
            Action::FileView { path, rev, tab } => self.open_file_view(path, rev, tab, ctx),
            Action::CloseFileView => self.file_view = None,
            Action::InteractiveRebase { onto, label } => {
                let path = self.path.clone();
                spawn(&self.tx, ctx, move || {
                    let result = git::rebase_commits(&path, &onto);
                    Msg::RebaseCommits {
                        onto,
                        label,
                        result,
                    }
                });
            }
            Action::Reword { hash, message } => self.reword_commit(hash, message, ctx),
            Action::QuickEdit(hash, edit) => self.quick_edit(hash, edit, ctx),
            Action::EditMessage(hash) => {
                self.goto(&hash, ctx);
                self.edit_message = Some(hash);
            }
            Action::RunRebase => {
                let Some(editor) = &self.rebase else { return };
                if editor.problem().is_some() || self.busy_op.is_some() {
                    return;
                }
                match editor.command(&self.path) {
                    Ok(command) => {
                        let label = crate::i18n::message(
                            "Interactive rebase onto {target}",
                            &[("target", &editor.onto_label)],
                        );
                        self.rebase = None;
                        self.run_undoable(
                            &label,
                            vec![command],
                            Refresh::All,
                            Undo::HeadMove { mode: "--keep" },
                            ctx,
                        );
                    }
                    Err(e) => self.status = Some((e, true)),
                }
            }
            Action::CloseRebase => self.rebase = None,
            Action::SignIn(creds) => {
                self.credentials = Some(creds);
                if let Some(op) = self.last_op.take() {
                    self.run_ops_ex(
                        &op.label,
                        op.ops,
                        op.refresh,
                        op.kind,
                        op.quiet,
                        op.autostash,
                        ctx,
                    );
                }
            }
            Action::Ignore { pattern, path } => match git::add_to_gitignore(&self.path, &pattern) {
                Err(e) => self.status = Some((e, true)),
                Ok(added) => {
                    if git::is_tracked(&self.path, &path) {
                        self.run_ops(
                            &crate::i18n::message("Ignore {pattern}", &[("pattern", &pattern)]),
                            ops(&[&["rm", "-r", "--cached", "--quiet", "--", &path]]),
                            Refresh::Status,
                            plain,
                            ctx,
                        );
                    } else {
                        let msg = if added {
                            crate::i18n::message(
                                "Added {pattern} to .gitignore",
                                &[("pattern", &pattern)],
                            )
                        } else {
                            format!("{pattern} was already in .gitignore")
                        };
                        self.status = Some((msg, false));
                        self.reload_status(ctx);
                    }
                }
            },
            Action::PickLines { pick, lines } => {
                let Some(DiffView {
                    key,
                    data: Some(Ok(data)),
                    ..
                }) = &self.diff
                else {
                    return;
                };
                let comparison = matches!(pick, diff::Pick::RestoreLeft | diff::Pick::RestoreRight);
                let path = match (key, comparison) {
                    (DiffKey::Work(file), false) => &file.path,
                    (DiffKey::Range { path, to, .. }, true)
                        if pick != diff::Pick::RestoreRight || to.is_some() =>
                    {
                        path
                    }
                    _ => return,
                };
                let Some(patch) = diff::partial_patch(&data.header, &data.lines, &lines, pick)
                else {
                    return;
                };
                let patch = match git::save_patch(&patch) {
                    Ok(p) => p.to_string_lossy().into_owned(),
                    Err(e) => {
                        self.status = Some((e, true));
                        return;
                    }
                };
                let n = lines.len();
                let label = format!(
                    "{} {n} line{} of {}",
                    pick.verb(),
                    if n == 1 { "" } else { "s" },
                    path
                );
                let mut args = pick.args().to_vec();
                args.push(&patch);
                if comparison {
                    let opposite: Vec<&str> = if pick == diff::Pick::RestoreLeft {
                        vec!["apply", &patch]
                    } else {
                        vec!["apply", "--reverse", &patch]
                    };
                    let undo = Undo::Custom {
                        undo: ops(&[&opposite]),
                        redo: ops(&[&args]),
                    };
                    self.dialog = Some(Dialog::confirm(
                        "Apply comparison changes",
                        crate::i18n::message("Apply the selected changes from the {side} to “{path}” in the working tree? Git will reject the patch if its context does not match.", &[("path", path), ("side", crate::i18n::tr(if pick == diff::Pick::RestoreLeft { "left side" } else { "right side" }))]),
                        "Apply changes",
                        ops(&[&args]),
                        None,
                    ).undo(undo).refresh(Refresh::Status));
                } else if pick == diff::Pick::Discard {
                    // Applying the same patch forward brings the lines back.
                    let undo = Undo::Custom {
                        undo: ops(&[&["apply", &patch]]),
                        redo: ops(&[&args]),
                    };
                    self.run_undoable(&label, ops(&[&args]), Refresh::Status, undo, ctx);
                } else {
                    self.run_ops(&label, ops(&[&args]), Refresh::Status, plain, ctx);
                }
            }
            Action::Compare {
                base,
                base_label,
                target,
                target_label,
                since_fork,
            } => self.compare(
                Compare {
                    base,
                    base_label,
                    target,
                    target_label,
                    since_fork,
                    data: None,
                    request: 0,
                },
                ctx,
            ),
            Action::CompareSinceFork(on) => {
                if let Some(c) = &mut self.compare {
                    c.since_fork = on;
                    self.reload_compare(ctx);
                }
            }
            Action::SwapCompare => {
                // The working tree stays the newer end.
                if let Some(c) = self.compare.take_if(|c| c.target.is_some())
                    && let Some(target) = c.target
                {
                    self.compare(
                        Compare {
                            base: target,
                            base_label: c.target_label,
                            target: Some(c.base),
                            target_label: c.base_label,
                            data: None,
                            ..c
                        },
                        ctx,
                    );
                }
            }
            Action::CloseCompare => {
                self.compare = None;
                if matches!(
                    self.diff,
                    Some(DiffView {
                        key: DiffKey::Range { .. },
                        ..
                    })
                ) {
                    self.diff = None;
                }
            }
            Action::SearchCode(on) => {
                if self.search.code != on {
                    self.search.code = on;
                    self.run_search(ctx);
                }
                self.search.focus = true;
            }
            Action::SaveConflict => {
                if let Some(editor) = &self.conflict {
                    match editor.save(&self.path) {
                        Ok(()) => {
                            let file = editor.path.clone();
                            self.run_ops(
                                "Mark resolved",
                                ops(&[&["add", "--", &file]]),
                                Refresh::Status,
                                plain,
                                ctx,
                            );
                        }
                        Err(e) => self.status = Some((e, true)),
                    }
                }
            }
        }
    }

    fn has_file_navigation(&self) -> bool {
        (self.selected.is_some_and(|row| self.is_wip(row)) && self.compare.is_none())
            || !self.visible_detail_files.borrow().is_empty()
    }

    /// Prevent egui from moving focus before the repository panes handle their keys.
    pub(crate) fn prepare_pane_keys(&self, ctx: &egui::Context) {
        if self.keys_blocked
            || self.editor.open
            || self.repo_settings_open
            || self.dialog.is_some()
            || crate::terminal::keyboard_input_active(&ctx)
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let files = self.has_file_navigation();
        let navigation = ctx.input(|i| {
            !i.modifiers.any()
                && (i.key_pressed(Key::ArrowUp)
                    || i.key_pressed(Key::ArrowDown)
                    || ((self.work_keys || self.diff_keys)
                        && files
                        && self.diff.is_some()
                        && self.conflict.is_none()
                        && i.key_pressed(Key::Tab)))
        });
        if navigation {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.ui_inner(ui, false);
    }

    pub(crate) fn detached_ui(&mut self, ctx: &egui::Context) -> bool {
        if self.diff_window
            && self.diff.is_some()
            && let Some(id) = self.diff_viewport()
        {
            self.ensure_window_history(ctx);
            let file = self
                .diff
                .as_ref()
                .map(|view| match &view.key {
                    DiffKey::Commit { path, .. } | DiffKey::Range { path, .. } => path.as_str(),
                    DiffKey::Work(file) => file.path.as_str(),
                })
                .unwrap_or_default();
            let title = format!(
                "Ramal — {} — {} — {}",
                self.name,
                crate::i18n::tr("Differences"),
                file
            );
            ctx.show_viewport_immediate(
                id,
                egui::ViewportBuilder::default()
                    .with_title(title)
                    .with_inner_size([1100.0, 750.0])
                    .with_min_inner_size([900.0, 400.0]),
                |ctx, _class| {
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.diff_window = false;
                    } else {
                        egui::CentralPanel::default().show(ctx, |ui| self.ui_inner(ui, true));
                    }
                },
            );
        } else if self.diff.is_none() {
            self.diff_window = false;
        }
        self.diff_window
    }

    fn ui_inner(&mut self, ui: &mut Ui, detached: bool) {
        let ctx = ui.ctx().clone();
        self.check_repository_policy(&ctx);
        if !matches!(self.policy_result, Some(Ok(()))) {
            self.queued.clear();
            egui::CentralPanel::default().show(ui, |ui| {
                ui.heading(crate::i18n::tr("Repository access"));
                if let Some(Err(error)) = &self.policy_result {
                    ui.label(crate::i18n::tr(error));
                } else {
                    ui.spinner();
                    ui.label(crate::i18n::tr("Checking repository access…"));
                }
            });
            return;
        }
        self.poll(&ctx, true);
        if !detached
            && !self.keys_blocked
            && self.dialog.is_none()
            && !crate::terminal::terminal_has_focus(&ctx)
            && !egui::Popup::is_any_open(&ctx)
            && ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::F)
            })
        {
            self.open_file_search(&ctx);
        }
        if !detached
            && self.repo_settings_open
            && !self.keys_blocked
            && self.dialog.is_none()
            && !egui::Popup::is_any_open(&ctx)
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.repo_settings_open = false;
        }
        let t = Tokens::get(&ctx);
        let mut acts: Vec<Action> = std::mem::take(&mut self.queued);

        let free_keys = self.dialog.is_none()
            && !self.keys_blocked
            && !self.editor.open
            && !self.repo_settings_open
            && !crate::terminal::keyboard_input_active(&ctx)
            && !egui::Popup::is_any_open(&ctx);
        if free_keys
            && !detached
            && self.busy_op.is_none()
            && ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::N)
            })
            && let Some((hash, label)) =
                shortcut_branch_base(&self.commits, self.selected, &self.refs.head)
        {
            acts.push(Action::Dialog(Dialog::create_branch(hash, label)));
        }
        if free_keys {
            if !detached
                && !self.work_keys
                && !self.diff_keys
                && ctx.input_mut(|input| widgets::consume_context_shortcut(input, Key::C))
            {
                let selected = self.copy_selected_branch.as_deref().or_else(|| {
                    self.selected
                        .and_then(|row| self.commits.get(row))
                        .map(|commit| commit.hash.as_str())
                        .filter(|hash| *hash != WIP_HASH)
                });
                if let Some(selected) = selected {
                    ctx.copy_text(selected.to_owned());
                }
            }
            let (esc, undo, redo, find) = ctx.input(|i| {
                (
                    i.key_pressed(Key::Escape),
                    i.modifiers.command && !i.modifiers.shift && i.key_pressed(Key::Z),
                    i.modifiers.command
                        && (i.key_pressed(Key::Y) || (i.modifiers.shift && i.key_pressed(Key::Z))),
                    i.modifiers.command
                        && !i.modifiers.shift
                        && !i.modifiers.alt
                        && i.key_pressed(Key::F),
                )
            });
            if esc {
                self.work_keys = false;
                self.diff_keys = false;
            }
            if esc && self.diff.is_some() {
                acts.push(Action::CloseDiff);
            } else if esc && self.rebase.is_some() {
                acts.push(Action::CloseRebase);
            } else if esc && self.file_view.is_some() {
                acts.push(Action::CloseFileView);
            } else if esc && self.compare.is_some() {
                acts.push(Action::CloseCompare);
            } else if esc && self.search.open {
                acts.push(Action::ToggleSearch);
            }
            if undo {
                acts.push(Action::Undo);
            }
            if redo {
                acts.push(Action::Redo);
            }
            if find {
                self.search.open = true;
                self.search.focus = true;
            }
        } else if !self.editor.open
            && !self.repo_settings_open
            && !self.keys_blocked
            && self.dialog.is_none()
            && !crate::terminal::terminal_has_focus(&ctx)
            && self.search.open
            && !egui::Popup::is_any_open(&ctx)
            && ctx.input(|i| {
                i.modifiers.command
                    && !i.modifiers.shift
                    && !i.modifiers.alt
                    && i.key_pressed(Key::F)
            })
        {
            self.search.focus = true;
        }

        if free_keys {
            let (files, diff, up, down, tab, history, blame) = ctx.input(|i| {
                let alt = i.modifiers.alt
                    && !i.modifiers.ctrl
                    && !i.modifiers.shift
                    && !i.modifiers.mac_cmd;
                let plain = !i.modifiers.any();
                let command_shift = i.modifiers.command && i.modifiers.shift && !i.modifiers.alt;
                (
                    alt && physical_or_logical_key(i, Key::Num1),
                    alt && physical_or_logical_key(i, Key::Num2),
                    plain && i.key_pressed(Key::ArrowUp),
                    plain && i.key_pressed(Key::ArrowDown),
                    plain && i.key_pressed(Key::Tab),
                    command_shift && i.key_pressed(Key::H),
                    command_shift && i.key_pressed(Key::B),
                )
            });
            let wip = self.selected.is_some_and(|row| self.is_wip(row)) && self.compare.is_none();
            let has_files = self.has_file_navigation();
            let switch = tab
                && has_files
                && self.diff.is_some()
                && self.conflict.is_none()
                && (self.work_keys || self.diff_keys);
            if switch {
                std::mem::swap(&mut self.work_keys, &mut self.diff_keys);
            }
            // egui also uses arrows and Tab to move widget focus. Leave these keys with
            // the active pane, otherwise focus can jump to a button after one press.
            if (self.work_keys && has_files || self.diff_keys && self.diff.is_some())
                && (up || down || switch)
            {
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
            if files && has_files {
                self.work_keys = true;
                self.diff_keys = false;
            } else if diff && self.diff.is_some() && self.conflict.is_none() {
                self.work_keys = false;
                self.diff_keys = true;
            }
            if self.work_keys && wip && (files || up || down || switch) {
                let list: Vec<_> = self
                    .work
                    .conflicted
                    .iter()
                    .chain(&self.work.unstaged)
                    .chain(&self.work.staged)
                    .cloned()
                    .collect();
                let current = match self.diff.as_ref().map(|d| &d.key) {
                    Some(DiffKey::Work(f)) => Some(f),
                    _ => self.work_key_file.as_ref(),
                };
                if !list.is_empty() {
                    let index = current.and_then(|f| list.iter().position(|item| item == f));
                    let next = file_navigation_index(index, list.len(), up, down);
                    let file = list[next].clone();
                    self.work_key_file = Some(file.clone());
                    self.work_scroll_to = Some(file.clone());
                    let key = DiffKey::Work(file);
                    if self.diff.as_ref().is_none_or(|d| d.key != key) {
                        acts.push(Action::OpenDiff(key));
                    }
                }
            }
            if self.work_keys && !wip && has_files && (files || up || down || switch) {
                let list = self.visible_detail_files.borrow();
                let current = self
                    .diff
                    .as_ref()
                    .map(|d| &d.key)
                    .or(self.detail_key_file.as_ref());
                if !list.is_empty() {
                    let index = current.and_then(|key| list.iter().position(|item| item == key));
                    let next = file_navigation_index(index, list.len(), up, down);
                    let key = list[next].clone();
                    self.detail_key_file = Some(key.clone());
                    self.detail_scroll_to = Some(key.clone());
                    if self.diff.as_ref().is_none_or(|d| d.key != key) {
                        acts.push(Action::OpenDiff(key));
                    }
                }
            }
            if (history || blame) && !egui::Popup::is_any_open(&ctx) {
                let target = self
                    .diff
                    .as_ref()
                    .and_then(|d| match &d.key {
                        DiffKey::Work(f) if f.code != 'D' => Some((f.path.clone(), None)),
                        DiffKey::Commit { hash, path } => Some((path.clone(), Some(hash.clone()))),
                        DiffKey::Range { to, path, .. } => Some((path.clone(), to.clone())),
                        _ => None,
                    })
                    .or_else(|| {
                        self.file_view
                            .as_ref()
                            .map(|v| (v.path.clone(), v.rev.clone()))
                    });
                if let Some((path, rev)) = target {
                    acts.push(Action::FileView {
                        path,
                        rev,
                        tab: if history {
                            file_view::FileTab::History
                        } else {
                            file_view::FileTab::Blame
                        },
                    });
                    self.work_keys = false;
                    self.diff_keys = false;
                }
            }
        }

        self.visible_detail_files.borrow_mut().clear();

        let side = egui::Frame::new().fill(t.card);
        if !detached {
            egui::Panel::top("repo_toolbar")
                .frame(
                    egui::Frame::new()
                        .fill(t.chrome)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .stroke(egui::Stroke::new(1.0, t.separator)),
                )
                .show(ui, |ui| self.toolbar(ui, &mut acts));
            egui::Panel::left("repo_branches")
                .resizable(true)
                .default_size(270.0)
                .size_range(170.0..=520.0)
                .frame(side)
                .show(ui, |ui| self.sidebar(ui, &mut acts));
        }
        if detached {
            egui::Panel::left("diff_window_changes")
                .resizable(true)
                .default_size(230.0)
                .size_range(160.0..=450.0)
                .frame(side)
                .show(ui, |ui| self.window_history_panel(ui, &mut acts));
        }
        egui::Panel::right(if detached {
            "diff_window_detail"
        } else {
            "repo_detail"
        })
        .resizable(true)
        .default_size(420.0)
        .size_range(280.0..=900.0)
        .frame(side)
        .show(ui, |ui| self.detail_panel(ui, &mut acts));
        let git_log = git_log_open(ui.ctx());
        if (self.terminal_open || git_log) && !detached {
            egui::Panel::bottom("repo_terminal")
                .resizable(true)
                .default_size(260.0)
                .size_range(90.0..=900.0)
                // The command log reads like an output console: the input colour (white in the light theme).
                .frame(egui::Frame::new().fill(if git_log { t.field } else { t.card }))
                .show(ui, |ui| {
                    if git_log {
                        self.git_log_panel(ui);
                    } else {
                        self.terminal_panel(ui, &mut acts);
                    }
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.dock))
            .show(ui, |ui| {
                if !detached && self.editor.open {
                    self.editor_ui(ui);
                } else if !detached && self.repo_settings_open {
                    self.repository_settings_panel(ui);
                } else if self.conflict.is_some() {
                    self.conflict_view(ui, &mut acts);
                } else if self.rebase.is_some() {
                    self.rebase_view(ui, &mut acts);
                } else if self.diff.is_some() && (detached || !self.diff_window) {
                    self.diff_view(ui, &mut acts);
                } else if self.file_view.is_some() && !detached {
                    self.file_view(ui, &mut acts);
                } else {
                    self.graph_view(ui, &mut acts);
                }
            });

        self.work_scroll_to = None;
        self.detail_scroll_to = None;
        if !detached {
            self.patch_window(&ctx, &mut acts);
            self.dialogs(&ctx, &mut acts);
            self.pr_detail_ui(&ctx);
        }
        if detached && !acts.is_empty() {
            // These actions run after both panes have been drawn. Show the new selection and
            // loading state immediately, without waiting for a background Git command.
            ctx.request_repaint();
            ctx.request_repaint_of(ctx.parent_viewport_id());
        }
        for action in acts {
            self.apply(action, &ctx);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        self.identity_window(ui.ctx(), acts);
        self.push_window(ui.ctx(), acts);
        if self.prompt.is_some() {
            return self.prompt_bar(ui, acts);
        }
        let t = Tokens::get(ui.ctx());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let idle = self.busy_op.is_none();

            let undo_tip = match self.undo_stack.last() {
                Some(e) => {
                    crate::i18n::message("Undo {operation} (Ctrl+Z)", &[("operation", &e.label)])
                }
                None => crate::i18n::tr("Nothing to undo").to_owned(),
            };
            if icons::tool_button(ui, "undo-2", "", idle && !self.undo_stack.is_empty())
                .on_hover_text(undo_tip)
                .on_disabled_hover_text(crate::i18n::tr("Nothing to undo"))
                .clicked()
            {
                acts.push(Action::Undo);
            }
            let redo_tip = match self.redo_stack.last() {
                Some(e) => {
                    crate::i18n::message("Redo {operation} (Ctrl+Y)", &[("operation", &e.label)])
                }
                None => crate::i18n::tr("Nothing to redo").to_owned(),
            };
            if icons::tool_button(ui, "redo-2", "", idle && !self.redo_stack.is_empty())
                .on_hover_text(redo_tip)
                .on_disabled_hover_text(crate::i18n::tr("Nothing to redo"))
                .clicked()
            {
                acts.push(Action::Redo);
            }
            widgets::toolbar_separator(ui);

            let has_remote = !self.remotes.is_empty();
            let fetched = format!(
                "{}\n{}",
                crate::i18n::tr("Fetch all remotes (git fetch --all --prune)"),
                crate::i18n::message(
                    "Last fetched {time} ago",
                    &[("time", &short_duration(self.last_fetch.elapsed()))]
                )
            );
            if icons::tool_button(ui, "cloud-download", "Fetch", idle && has_remote)
                .on_hover_text(fetched)
                .clicked()
            {
                acts.push(Action::Fetch);
            }
            let (ahead, behind) = self
                .refs
                .current
                .as_ref()
                .and_then(|c| self.refs.local.iter().find(|b| &b.name == c))
                .map(|b| b.ahead_behind())
                .unwrap_or((0, 0));
            if icons::tool_button_count(
                ui,
                "arrow-down-to-line",
                "Pull",
                behind,
                idle && has_remote,
            )
            .on_hover_text(crate::i18n::tr(
                "Fast-forward the current branch (git pull --ff-only)",
            ))
            .clicked()
            {
                acts.push(Action::Pull);
            }
            let push = icons::tool_button_count(
                ui,
                "arrow-up-from-line",
                "Push",
                ahead,
                idle && has_remote,
            )
            .on_hover_text(crate::i18n::tr(
                "Push the current branch (publishes it if it has no upstream yet)",
            ));
            if push.clicked() {
                acts.push(Action::Push);
            }
            push.clone()
                .on_hover_text(crate::i18n::tr("Right-click for push options"));
            egui::Popup::context_menu(&push)
                .style(crate::theme::menu_style)
                .show(|ui| {
                    self.push_options(ui, acts, idle);
                });
            let push_menu = icons::tool_button(ui, "chevron-down", "", idle && has_remote)
                .on_hover_text(crate::i18n::tr("Push options"));
            egui::Popup::menu(&push_menu)
                .style(crate::theme::menu_style)
                .show(|ui| self.push_options(ui, acts, idle));
            widgets::toolbar_separator(ui);
            let head = self.refs.head.clone();
            if icons::tool_button(ui, "git-branch-plus", "Branch", idle && !head.is_empty())
                .on_hover_text(crate::i18n::tr("Create a branch at HEAD"))
                .clicked()
            {
                acts.push(Action::Dialog(Dialog::create_branch(&head, "HEAD")));
            }
            if icons::tool_button(ui, "archive", "Stash", idle && !self.work.is_clean())
                .on_hover_text(crate::i18n::tr(
                    "Stash selected changes, including untracked files",
                ))
                .on_disabled_hover_text(crate::i18n::tr("No changes to stash"))
                .clicked()
            {
                acts.push(Action::Dialog(Dialog::stash(&self.work)));
            }
            let terminal = icons::tool_button(ui, "square-terminal", "Terminal", true)
                .on_hover_text(crate::i18n::tr("Terminal in the repository folder"));
            let git_log = git_log_open(ui.ctx());
            if self.terminal_open && !git_log {
                widgets::active_underline(ui, terminal.rect, t.accent);
            }
            if terminal.clicked() {
                if git_log {
                    set_git_log_open(ui.ctx(), false);
                    self.terminal_open = true;
                    if self.terminals.is_empty() {
                        self.start_terminal(None, None, ui.ctx());
                    }
                } else {
                    acts.push(Action::ToggleTerminal);
                }
            }
            let git_log_button = icons::tool_button(ui, "list", "Git log", true)
                .on_hover_text(crate::i18n::tr("Show Git commands"));
            if git_log {
                widgets::active_underline(ui, git_log_button.rect, t.accent);
            }
            if git_log_button.clicked() {
                set_git_log_open(ui.ctx(), !git_log);
                if !git_log {
                    self.terminal_open = false;
                }
            }

            let patch_label = format!("{}   ", crate::i18n::tr("Patches"));
            let patch = icons::tool_button(ui, "file-diff", &patch_label, idle)
                .on_hover_text(crate::i18n::tr("Patches"));
            icons::paint(
                ui,
                egui::Rect::from_center_size(
                    egui::pos2(patch.rect.right() - 10.0, patch.rect.center().y),
                    egui::vec2(12.0, 12.0),
                ),
                "chevron-down",
                12.0,
                if idle { t.icon } else { t.text_faint },
            );
            egui::Popup::menu(&patch)
                .style(crate::theme::menu_style)
                .show(|ui| {
                    if ui.button(crate::i18n::tr("Create patch…")).clicked() {
                        self.open_patch_export();
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Apply patch…")).clicked() {
                        match crate::desktop_integration::pick_patch(
                            false,
                            Settings::get(ui.ctx()).wsl_integration,
                        ) {
                            Ok(Some(path)) => acts.push(Action::ApplyPatch(path)),
                            Ok(None) => {}
                            Err(error) => self.status = Some((error, true)),
                        }
                        ui.close();
                    }
                });
            let search = icons::tool_button(ui, "search", "", true)
                .on_hover_text(crate::i18n::tr("Search commits (Ctrl+F)"));
            if self.search.open {
                widgets::active_underline(ui, search.rect, t.accent);
            }
            if search.clicked() {
                acts.push(Action::ToggleSearch);
            }
            if icons::tool_button(ui, "folder-tree", "", true)
                .on_hover_text(crate::i18n::tr("Find in files (Ctrl+Shift+F)"))
                .clicked()
            {
                acts.push(Action::FindInFiles);
            }
            let open = icons::tool_button(ui, "external-link", "", true)
                .on_hover_text(crate::i18n::tr("Open the folder…"));
            egui::Popup::menu(&open)
                .style(crate::theme::menu_style)
                .show(|ui| {
                    if ui.button(reveal_label()).clicked() {
                        acts.push(Action::OpenPath(PathBuf::new()));
                    }
                    if ui.button(crate::i18n::tr("Open in editor")).clicked() {
                        acts.push(Action::OpenInEditor(PathBuf::new()));
                    }
                    widgets::open_with_menu(ui, Path::new(""), None, acts);
                    if ui.button(crate::i18n::tr("Copy path")).clicked() {
                        ui.ctx().copy_text(
                            crate::desktop_integration::desktop_path(&self.path)
                                .display()
                                .to_string(),
                        );
                    }
                });
            widgets::toolbar_separator(ui);
            if icons::tool_button(ui, "refresh-cw", "", !self.loading)
                .on_hover_text(crate::i18n::tr("Reload (F5)"))
                .clicked()
            {
                acts.push(Action::Reload);
            }
            widgets::toolbar_separator(ui);

            match &self.refs.current {
                Some(branch) => {
                    icons::inline(ui, "git-branch", 14.0, t.text_dim);
                    ui.label(egui::RichText::new(branch).font(crate::theme::medium(12.5)));
                }
                None if self.refs.head.is_empty() => {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr("No commits yet")).color(t.text_dim),
                    );
                }
                None => {
                    ui.label(
                        egui::RichText::new(format!(
                            "Detached HEAD at {}",
                            self.refs.head.get(..8).unwrap_or(&self.refs.head)
                        ))
                        .color(t.warning),
                    );
                }
            }

            // Branches left out of the graph: how many, and a way back to all of them.
            if self.graph_filter.is_active() {
                ui.add_space(10.0);
                let f = &self.graph_filter;
                let text = if f.solo.is_empty() {
                    let n = f.hidden.len();
                    format!("{n} branch{} hidden", if n == 1 { "" } else { "es" })
                } else {
                    let n = f.solo.len();
                    format!("{n} branch{} soloed", if n == 1 { "" } else { "es" })
                };
                if icons::tool_button(ui, "eye-off", &text, true)
                    .on_hover_text(crate::i18n::tr("Show every branch in the graph again"))
                    .clicked()
                {
                    acts.push(Action::BranchFilter(branch_filter::Change::Clear));
                }
            }

            if let Some(state) = self.work.in_progress {
                ui.add_space(10.0);
                widgets::chip(
                    ui,
                    &crate::i18n::message(
                        "{operation} in progress",
                        &[("operation", state.label())],
                    ),
                    t.warning,
                );
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(crate::i18n::message(
                            "Abort {operation}",
                            &[("operation", &state.label().to_lowercase())],
                        )),
                    )
                    .clicked()
                {
                    acts.push(abort_action(state));
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let settings = icons::tool_button(ui, "settings", "", true)
                    .on_hover_text(crate::i18n::tr("Repository settings"));
                if self.repo_settings_open {
                    widgets::active_underline(ui, settings.rect, t.accent);
                }
                if settings.clicked() {
                    if !self.editor.open || !self.guard_editor_close() {
                        self.editor.open = false;
                        self.repo_settings_open = !self.repo_settings_open;
                    }
                }
                if let Some((msg, is_err)) = &self.status {
                    let color = if *is_err { t.danger } else { t.text_dim };
                    let first_line = headline(msg);
                    ui.add(
                        egui::Label::new(egui::RichText::new(first_line).color(color)).truncate(),
                    )
                    .on_hover_text(msg.as_str());
                }
                if let Some(op) = &self.busy_op {
                    ui.label(egui::RichText::new(format!("{op}…")).color(t.text_dim));
                    ui.spinner();
                } else if self.loading {
                    ui.spinner();
                }
            });
        });
    }

    fn git_log_panel(&mut self, ui: &mut Ui) {
        let t = Tokens::get(ui.ctx());
        ui.horizontal(|ui| {
            ui.strong(crate::i18n::tr("Git commands"));
            let level_name = |level| {
                crate::i18n::tr(match level {
                    crate::git::CommandLevel::Operations => "Operations",
                    crate::git::CommandLevel::Queries => "Operations and queries",
                    crate::git::CommandLevel::Detailed => "All commands",
                })
            };
            let mut settings = Settings::get(ui.ctx());
            let before = settings.git_log_level;
            egui::ComboBox::from_id_salt("git_log_level")
                .selected_text(level_name(settings.git_log_level))
                .show_ui(ui, |ui| {
                    for level in [
                        crate::git::CommandLevel::Operations,
                        crate::git::CommandLevel::Queries,
                        crate::git::CommandLevel::Detailed,
                    ] {
                        ui.selectable_value(&mut settings.git_log_level, level, level_name(level));
                    }
                });
            if settings.git_log_level != before {
                settings.set(ui.ctx());
            }
            if ui.button(crate::i18n::tr("Clear")).clicked() {
                crate::git::clear_command_log();
            }
            if ui.button(crate::i18n::tr("Close")).clicked() {
                set_git_log_open(ui.ctx(), false);
            }
        });
        let commands: Vec<_> = crate::git::recent_commands()
            .into_iter()
            .filter(|command| command.level <= Settings::get(ui.ctx()).git_log_level)
            .collect();
        if commands.is_empty() {
            ui.colored_label(t.text_dim, crate::i18n::tr("No commands at this level."));
        }
        egui::ScrollArea::both()
            .id_salt("git_command_log")
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for command in commands {
                    ui.add(
                        egui::Label::new(egui::RichText::new(command.text).monospace())
                            .selectable(true),
                    );
                }
            });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }

    /// The bottom panel: terminal tabs and the active shell.
    fn terminal_panel(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        widgets::terminal_tabs(ui, &self.terminals, self.active_terminal, acts);
        if let Some(err) = &self.terminal_error {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.colored_label(t.danger, err);
            });
            if self.terminals.is_empty() {
                return;
            }
        }
        let i = self.active_terminal;
        let Some(term) = self.terminals.get_mut(i) else {
            return;
        };
        if term.has_exited() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::tr("The shell has exited.")).color(t.text_dim),
                );
                if ui.button(crate::i18n::tr("Close")).clicked() {
                    acts.push(Action::CloseTerminal(i));
                }
            });
            return;
        }
        term.ui(ui);
    }

    /// What the command palette offers for this repository.
    pub(crate) fn palette_items(&self, ctx: &egui::Context) -> Vec<(String, String, Action)> {
        let mut items: Vec<(String, String, Action)> = vec![
            ("Fetch".into(), "remote".into(), Action::Fetch),
            ("Pull".into(), "remote".into(), Action::Pull),
            ("Push".into(), "remote".into(), Action::Push),
            ("Undo".into(), "Ctrl+Z".into(), Action::Undo),
            ("Redo".into(), "Ctrl+Y".into(), Action::Redo),
            (
                crate::i18n::tr("Stash changes").into(),
                "stash".into(),
                Action::Dialog(Dialog::stash(&self.work)),
            ),
            (
                crate::i18n::tr("Search commits").into(),
                "Ctrl+F".into(),
                Action::ToggleSearch,
            ),
            (
                crate::i18n::tr("Toggle terminal").into(),
                "terminal".into(),
                Action::ToggleTerminal,
            ),
            (
                crate::i18n::tr("New terminal").into(),
                "terminal".into(),
                Action::NewTerminal {
                    shell: None,
                    cwd: None,
                },
            ),
            (
                crate::i18n::tr("Reload").into(),
                "F5".into(),
                Action::Reload,
            ),
            (
                reveal_label().into(),
                "folder".into(),
                Action::OpenPath(PathBuf::new()),
            ),
            (
                crate::i18n::tr("Open in editor").into(),
                "folder".into(),
                Action::OpenInEditor(PathBuf::new()),
            ),
        ];
        for editor in Settings::get(ctx).editors {
            if !editor.command.trim().is_empty() {
                items.push((
                    crate::i18n::message("Open in {editor}", &[("editor", &editor.name)]),
                    "folder".into(),
                    Action::OpenWith(PathBuf::new(), editor.command, None),
                ));
            }
        }
        if !self.refs.head.is_empty() {
            items.push((
                crate::i18n::tr("Create branch").into(),
                "branch".into(),
                Action::Dialog(Dialog::create_branch(&self.refs.head, "HEAD")),
            ));
            items.push((
                crate::i18n::tr("Create tag").into(),
                "tag".into(),
                Action::Dialog(Dialog::tag(&self.refs.head, "HEAD", self.default_remote())),
            ));
        }
        for b in &self.refs.local {
            if !b.is_head {
                items.push((
                    crate::i18n::message("Check out {branch}", &[("branch", &b.name)]),
                    "branch".into(),
                    Action::Checkout(b.name.clone()),
                ));
            }
        }
        if let Some(current) = &self.refs.current {
            for b in &self.refs.local {
                if !b.is_head {
                    items.push((
                        crate::i18n::message(
                            "Changes {branch} adds to {current}",
                            &[("branch", &b.name), ("current", current)],
                        ),
                        "compare".into(),
                        compare_action(current, &b.name, true),
                    ));
                    items.push((
                        crate::i18n::message(
                            "Compare {current} with {branch}",
                            &[("current", current), ("branch", &b.name)],
                        ),
                        "compare".into(),
                        compare_action(current, &b.name, false),
                    ));
                    items.push((
                        crate::i18n::message(
                            "Merge {target} into {branch}",
                            &[("target", &b.name), ("branch", current)],
                        ),
                        "merge".into(),
                        merge_action(&b.name, current),
                    ));
                    items.push((
                        crate::i18n::message(
                            "Rebase {branch} onto {target}",
                            &[("branch", current), ("target", &b.name)],
                        ),
                        "rebase".into(),
                        rebase_action(&b.name, current),
                    ));
                }
            }
        }
        for (remote, branches) in &self.refs.remotes {
            for b in branches {
                items.push((
                    crate::i18n::message("Check out {branch}", &[("branch", &b.name)]),
                    remote.clone(),
                    Action::CheckoutRemote(b.name.clone()),
                ));
            }
        }
        items
    }
}

/// Compares branch (or commit) `base` with `target`; `since_fork`: only what `target` changed
/// since they diverged.
/// Whether the Git commands panel is open. It is one setting for the whole app, so it
/// stays open across repository tabs and restarts until it is closed.
fn git_log_open(ctx: &egui::Context) -> bool {
    Settings::get(ctx).git_log_open
}

fn set_git_log_open(ctx: &egui::Context, open: bool) {
    let mut settings = Settings::get(ctx);
    if settings.git_log_open != open {
        settings.git_log_open = open;
        settings.set(ctx);
    }
}

pub(crate) fn compare_action(base: &str, target: &str, since_fork: bool) -> Action {
    Action::Compare {
        base: base.to_owned(),
        base_label: base.to_owned(),
        target: Some(target.to_owned()),
        target_label: target.to_owned(),
        since_fork,
    }
}

pub(crate) fn merge_action(branch: &str, current: &str) -> Action {
    Action::UndoableOps {
        label: format!("Merge {branch} into {current}"),
        ops: ops(&[&["merge", "--no-edit", branch]]),
        refresh: Refresh::All,
        undo: Undo::HeadMove { mode: "--keep" },
    }
}

/// Moves the current branch forward to `branch`; fails (and says so) if they have diverged.
pub(crate) fn fast_forward_action(branch: &str, current: &str) -> Action {
    Action::UndoableOps {
        label: format!("Fast-forward {current} to {branch}"),
        ops: ops(&[&["merge", "--ff-only", branch]]),
        refresh: Refresh::All,
        undo: Undo::HeadMove { mode: "--keep" },
    }
}

pub(crate) fn rebase_action(onto: &str, current: &str) -> Action {
    Action::UndoableOps {
        label: crate::i18n::message(
            "Rebase {branch} onto {target}",
            &[("branch", current), ("target", onto)],
        ),
        ops: ops(&[&["rebase", onto]]),
        refresh: Refresh::All,
        undo: Undo::HeadMove { mode: "--keep" },
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_dragged_commit(
    path: &std::path::Path,
    source: &str,
    branch: &str,
    expected_tip: &str,
    merge: bool,
    no_commit: bool,
    include_source: bool,
) -> Result<(String, Option<String>), String> {
    let refs = git::refs(path)?;
    let work = git::status(path)?;
    if !work.is_clean() || work.in_progress.is_some() {
        return Err(crate::i18n::tr(
            "The working tree must be clean and no operation can be in progress.",
        )
        .to_owned());
    }
    if !refs
        .local
        .iter()
        .any(|b| b.name == branch && b.target == expected_tip)
    {
        return Err(
            crate::i18n::tr("The destination branch changed; drag the commit again.").to_owned(),
        );
    }
    let switched = refs.current.as_deref() != Some(branch);
    let previous = switched.then(|| refs.current.clone().unwrap_or_else(|| refs.head.clone()));
    if switched {
        git::run(Some(path), &["switch", "--", branch])?;
    }
    let args = dragged_commit_args(source, merge, no_commit, include_source);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    git::run(Some(path), &refs).map(|out| (out, previous))
}

fn dragged_commit_args(
    source: &str,
    merge: bool,
    no_commit: bool,
    include_source: bool,
) -> Vec<String> {
    let mut args = Vec::new();
    if merge {
        args.push("merge".to_owned());
        if no_commit {
            args.extend(["--no-ff".to_owned(), "--no-commit".to_owned()]);
        } else {
            args.push("--no-edit".to_owned());
        }
    } else {
        args.push("cherry-pick".to_owned());
        if include_source {
            args.push("-x".to_owned());
        }
    }
    args.push(source.to_owned());
    args
}

fn abort_action(state: InProgress) -> Action {
    Action::Ops {
        label: crate::i18n::message(
            "Abort {operation}",
            &[("operation", &state.label().to_lowercase())],
        ),
        ops: ops(&[&[state.command(), "--abort"]]),
        refresh: Refresh::All,
    }
}

pub(crate) fn reveal_label() -> &'static str {
    crate::i18n::tr(if cfg!(windows) {
        "Show in Explorer"
    } else if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Open folder"
    })
}

/// Runs the user's editor command with `path`, at `line` when the editor is one that can be
/// told (through `cmd` on Windows, where editors are usually `.cmd` scripts).
///
/// With `windows` set inside WSL, the editor is a Windows program: it starts through `cmd.exe`
/// and gets the file's Windows path (`\\wsl.localhost\…`).
pub(crate) fn open_in_editor(
    editor: &str,
    path: &Path,
    line: Option<u32>,
    windows: bool,
) -> Result<(), String> {
    let editor = if editor.trim().is_empty() {
        "code"
    } else {
        editor.trim()
    };
    let target = if windows && crate::desktop_integration::in_wsl() {
        crate::desktop_integration::windows_path(path)?
    } else {
        path.to_path_buf()
    };
    let args = editor_args(editor, &target, line);
    crate::desktop_integration::run_program(editor, &args, windows)
}

/// The arguments that open `path` at `line` in `editor`, by the editor's family; just the path
/// for an editor that isn't known.
fn editor_args(editor: &str, path: &Path, line: Option<u32>) -> Vec<std::ffi::OsString> {
    let Some(line) = line else {
        return vec![path.into()];
    };
    let program = editor.split_whitespace().next().unwrap_or(editor);
    let name = Path::new(program)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let at = |sep: &str| {
        let mut s = path.as_os_str().to_owned();
        s.push(format!("{sep}{line}"));
        s
    };
    match name.as_str() {
        "code" | "code-insiders" | "codium" | "vscodium" | "cursor" | "windsurf" => {
            vec!["-g".into(), at(":")]
        }
        "subl" | "sublime_text" | "zed" | "zeditor" | "atom" | "pulsar" | "lapce" => vec![at(":")],
        "notepad++" => vec![format!("-n{line}").into(), path.into()],
        "idea" | "idea64" | "pycharm" | "pycharm64" | "webstorm" | "webstorm64" | "phpstorm"
        | "phpstorm64" | "rider" | "rider64" | "clion" | "clion64" | "goland" | "goland64"
        | "rubymine" | "rubymine64" | "rustrover" | "rustrover64" | "studio" | "studio64" => {
            vec!["--line".into(), line.to_string().into(), path.into()]
        }
        "vim" | "nvim" | "gvim" | "mvim" | "emacs" | "emacsclient" | "nano" | "micro" | "kak" => {
            vec![format!("+{line}").into(), path.into()]
        }
        _ => vec![path.into()],
    }
}

fn short_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        _ => format!("{} h", s / 3600),
    }
}

impl RepoTab {
    /// A question in place of the toolbar: what happened, the choices, and a close button
    /// (Esc) that puts the toolbar back.
    /// Applies the option the user picked in the identity question, then runs the commit.
    fn identity_answer(&mut self, index: usize, ctx: &egui::Context) {
        use crate::commit_identity::{Choice, Plan, Source};
        let Some(mut ask) = self.identity_ask.take() else {
            return;
        };
        let Plan::Ask {
            options,
            in_company,
            ..
        } = ask.plan.clone()
        else {
            return;
        };
        let Some(candidate) = options.get(index).cloned() else {
            return;
        };
        let (identity, choice) = match (&candidate.identity, &candidate.choice) {
            (Some(identity), choice) => (Some(identity.clone()), choice.clone()),
            (None, Choice::Personal { .. }) => {
                let name = ask.name.trim().to_owned();
                let email = ask.email.trim().to_owned();
                if name.is_empty() || !email.contains('@') {
                    ask.error = Some(
                        crate::i18n::tr("Enter a name and an email with an @ sign").to_owned(),
                    );
                    self.identity_ask = Some(ask);
                    return;
                }
                let identity = git::Identity {
                    name: name.clone(),
                    email: email.clone(),
                    local: false,
                };
                (Some(identity), Choice::Personal { name, email })
            }
            // Keep Git's own identity.
            (None, choice) => (None, choice.clone()),
        };
        if let Err(error) = crate::commit_identity::save_choice(&self.path, &choice) {
            ask.error = Some(error);
            self.identity_ask = Some(ask);
            return;
        }
        if matches!(candidate.source, Source::NewPersonal)
            && let Some(identity) = &identity
        {
            let mut settings = crate::settings::Settings::get(ctx);
            settings.profiles.push(crate::settings::Profile {
                label: crate::i18n::tr("Personal").to_owned(),
                name: identity.name.clone(),
                email: identity.email.clone(),
            });
            settings.set(ctx);
        }
        crate::commit_identity::use_for(&self.path, identity.as_ref());
        if in_company && matches!(choice, Choice::Personal { .. }) {
            crate::enterprise_audit::personal_commit(ctx);
        }
        let PendingOps {
            label,
            ops,
            refresh,
            kind,
            quiet,
            autostash,
        } = ask.pending;
        self.identity_confirmed = true;
        self.run_ops_ex(&label, ops, refresh, kind, quiet, autostash, ctx);
    }

    /// Sends the push that waited for the question, when the user chose to send it.
    fn push_answer(&mut self, go: bool, ctx: &egui::Context) {
        let Some(ask) = self.push_ask.take() else {
            return;
        };
        if !go {
            return;
        }
        let PendingOps {
            label,
            ops,
            refresh,
            kind,
            quiet,
            autostash,
        } = ask.pending;
        self.identity_confirmed = true;
        self.run_ops_ex(&label, ops, refresh, kind, quiet, autostash, ctx);
    }

    /// The question before a push of company-email commits, shown above the repository.
    fn push_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let idle = self.busy_op.is_none();
        let Some(ask) = self.push_ask.as_ref() else {
            return;
        };
        let t = Tokens::get(ctx);
        let warning = &ask.warning;
        let remote = if warning.remote.is_empty() {
            crate::i18n::tr("The destination remote").to_owned()
        } else {
            warning.remote.clone()
        };
        let mut answer = None;
        egui::Window::new(crate::i18n::tr("Confirm the push"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 90.0])
            .show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.label(
                    egui::RichText::new(crate::i18n::message(
                        "{remote} is not a company repository, and these commits use a company email:",
                        &[("remote", remote.as_str())],
                    ))
                    .color(t.text),
                );
                for commit in warning.commits.iter().take(10) {
                    ui.label(egui::RichText::new(commit).color(t.text_faint).monospace());
                }
                if warning.commits.len() > 10 {
                    let more = (warning.commits.len() - 10).to_string();
                    ui.label(
                        egui::RichText::new(crate::i18n::message(
                            "and {count} more",
                            &[("count", more.as_str())],
                        ))
                        .color(t.text_faint),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(idle, egui::Button::new(crate::i18n::tr("Push anyway")))
                        .clicked()
                    {
                        answer = Some(true);
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        answer = Some(false);
                    }
                });
            });
        if let Some(go) = answer {
            acts.push(Action::PushAnswer(go));
        }
    }

    /// The question about the commit identity, shown above the repository until answered.
    fn identity_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        use crate::commit_identity::{Choice, Plan, Reason};
        let idle = self.busy_op.is_none();
        let Some(ask) = self.identity_ask.as_mut() else {
            return;
        };
        let Plan::Ask {
            reason,
            current,
            options,
            ..
        } = &ask.plan
        else {
            return;
        };
        let t = Tokens::get(ctx);
        let question = match reason {
            Reason::NoEmail => crate::i18n::tr(
                "This company's repository has no permitted email saved for you. Choose a profile, or keep Git's identity.",
            ),
            Reason::Pick => crate::i18n::tr(
                "This company accepts several emails. Choose the one for this repository.",
            ),
            Reason::NotPermitted => crate::i18n::tr(
                "This repository sets its own email, and the company policy does not permit it.",
            ),
            Reason::CompanyEmail => crate::i18n::tr(
                "Git would commit with a company email in a repository that is not the company's. Choose your personal identity.",
            ),
        };
        let mut chosen = None;
        let mut cancel = false;
        egui::Window::new(crate::i18n::tr("Confirm the commit identity"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 90.0])
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(egui::RichText::new(question).color(t.text));
                ui.label(
                    egui::RichText::new(crate::i18n::message(
                        "Git would commit as {name} <{email}>",
                        &[
                            ("name", current.name.as_str()),
                            ("email", current.email.as_str()),
                        ],
                    ))
                    .color(t.text_faint),
                );
                ui.add_space(6.0);
                for (i, candidate) in options.iter().enumerate() {
                    let label = identity_option_label(candidate, current);
                    if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
                        chosen = Some(i);
                    }
                }
                if options
                    .iter()
                    .any(|c| c.identity.is_none() && matches!(c.choice, Choice::Personal { .. }))
                {
                    ui.add(
                        egui::TextEdit::singleline(&mut ask.name)
                            .hint_text(crate::i18n::tr("Name")),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ask.email)
                            .hint_text(crate::i18n::tr("Email")),
                    );
                }
                if let Some(error) = &ask.error {
                    ui.colored_label(t.danger, error);
                }
                ui.add_space(6.0);
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        if let Some(i) = chosen {
            acts.push(Action::IdentityAnswer(i));
        }
        if cancel {
            acts.push(Action::IdentityCancel);
        }
    }

    fn prompt_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = Tokens::get(ui.ctx());
        let mut chosen = None;
        let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape)) && !self.keys_blocked;
        if let Some(prompt) = &self.prompt {
            ui.horizontal(|ui| {
                ui.set_min_height(ui.spacing().interact_size.y + 4.0);
                ui.add_space(4.0);
                icons::inline(ui, "circle-alert", 16.0, t.warning);
                ui.label(egui::RichText::new(&prompt.text).color(t.text));
                ui.add_space(6.0);
                let idle = self.busy_op.is_none();
                for (i, (label, tip, _, danger)) in prompt.options.iter().enumerate() {
                    let text = if *danger {
                        egui::RichText::new(label).color(t.danger)
                    } else if i == 0 {
                        egui::RichText::new(label).color(t.accent_text)
                    } else {
                        egui::RichText::new(label)
                    };
                    let mut button = egui::Button::new(text);
                    if i == 0 && !*danger {
                        button = button.fill(t.accent);
                    }
                    if ui
                        .add_enabled(idle, button)
                        .on_hover_text(tip.as_str())
                        .clicked()
                    {
                        chosen = Some(i);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::small_button(ui, "x", "Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
        }
        if let Some(i) = chosen
            && let Some(prompt) = self.prompt.take()
            && let Some((_, _, action, _)) = prompt.options.into_iter().nth(i)
        {
            acts.push(action);
        } else if close {
            self.prompt = None;
        }
    }
}

/// `file` left its list between `old` and `new`: the next file of that list still in it, or the
/// one before when it was the last.
fn successor(
    old: &git::WorkStatus,
    new: &git::WorkStatus,
    file: &git::StatusFile,
) -> Option<git::StatusFile> {
    let list = |w: &'_ git::WorkStatus| -> Vec<git::StatusFile> {
        match file.area {
            git::Area::Staged => w.staged.clone(),
            git::Area::Conflicted => w.conflicted.clone(),
            _ => w.unstaged.clone(),
        }
    };
    let (before, after) = (list(old), list(new));
    if after.contains(file) {
        return None;
    }
    let i = before.iter().position(|f| f == file)?;
    let remains = |f: &&git::StatusFile| after.contains(f);
    before
        .get(i + 1..)
        .and_then(|rest| rest.iter().find(remains))
        .or_else(|| {
            before
                .get(..i)
                .and_then(|rest| rest.iter().rev().find(remains))
        })
        .cloned()
}

/// "Pull: done" in the interface language. Fixed labels are translated here, because the code
/// also compares them; labels with names in them arrive already translated.
fn done(label: &str) -> String {
    crate::i18n::message(
        "{operation}: done",
        &[("operation", crate::i18n::tr(label))],
    )
}

fn failed(label: &str, error: &str) -> String {
    crate::i18n::message(
        "{operation} failed: {error}",
        &[("operation", crate::i18n::tr(label)), ("error", error)],
    )
}

/// The line of a git error worth showing in the toolbar: conflicts and `error:`/`fatal:` lines
/// beat progress chatter like "Auto-merging x".
fn headline(msg: &str) -> String {
    let (label, body) = msg.split_once(": ").unwrap_or(("", msg));
    let conflicts = body.lines().filter(|l| l.starts_with("CONFLICT")).count();
    if conflicts > 0 {
        let files = if conflicts == 1 { "file" } else { "files" };
        return format!("{label}: conflicts in {conflicts} {files}, resolve them in Changes");
    }
    let line = body
        .lines()
        .find(|l| l.starts_with("error:") || l.starts_with("fatal:"))
        .or_else(|| body.lines().find(|l| !l.trim().is_empty()))
        .unwrap_or_default();
    if label.is_empty() {
        line.to_owned()
    } else {
        format!("{label}: {line}")
    }
}

/// A hash as the UI shows it: its first 8 characters.
pub(crate) fn short(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

fn force_push_dialog(branch: &str, remote: &str) -> Dialog {
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    Dialog::confirm(
        "Force push",
        crate::i18n::message(
            "Rewrite branch “{branch}” on “{remote}”? The default uses --force-with-lease to reject the push if the remote differs from the locally tracked version. This can overwrite published commits.",
            &[("branch", branch), ("remote", remote)],
        ),
        "Force push",
        ops(&[&["push", "--force-with-lease", "--", remote, &refspec]]),
        Some((
            "Force without lease (may overwrite others’ changes)".to_owned(),
            ops(&[&["push", "--force", "--", remote, &refspec]]),
        )),
    )
}

/// `&[&["checkout", "main"]]` → owned argument lists.
fn delete_branch_group(
    branches: &[(String, String)],
    label: &str,
    mut delete: impl FnMut(&str) -> Result<String, String>,
) -> (Result<String, String>, OpKind) {
    let mut undo = Vec::new();
    let mut redo = Vec::new();
    let mut errors = Vec::new();
    for (name, target) in branches {
        match delete(name) {
            Ok(_) => {
                undo.push(vec![
                    "branch".into(),
                    "--".into(),
                    name.clone(),
                    target.clone(),
                ]);
                redo.push(vec![
                    "branch".into(),
                    "-D".into(),
                    "--".into(),
                    name.clone(),
                ]);
            }
            Err(error) => errors.push(format!("{name}: {error}")),
        }
    }
    if errors.is_empty() {
        (
            Ok(String::new()),
            OpKind::Normal(Undo::Custom { undo, redo }, String::new()),
        )
    } else {
        let kind = if undo.is_empty() {
            OpKind::Normal(Undo::None, String::new())
        } else {
            OpKind::Partial(UndoEntry {
                label: label.to_owned(),
                undo,
                redo,
            })
        };
        (Err(errors.join("\n")), kind)
    }
}

pub(crate) fn ops(list: &[&[&str]]) -> Vec<Vec<String>> {
    list.iter()
        .map(|args| args.iter().map(|a| (*a).to_owned()).collect())
        .collect()
}

/// Runs `job` on a background thread and wakes the UI when its message is sent.
fn spawn(tx: &Sender<Msg>, ctx: &egui::Context, job: impl FnOnce() -> Msg + Send + 'static) {
    spawn_with_viewport(tx, ctx, None, job);
}

fn spawn_with_viewport(
    tx: &Sender<Msg>,
    ctx: &egui::Context,
    additional: Option<egui::ViewportId>,
    job: impl FnOnce() -> Msg + Send + 'static,
) {
    let tx = tx.clone();
    let repaint = RepaintTargets::new(ctx, additional);
    std::thread::spawn(move || {
        let _ = tx.send(job());
        repaint.request();
    });
}

struct RepaintTargets {
    ctx: egui::Context,
    viewport: egui::ViewportId,
    parent: egui::ViewportId,
    additional: Option<egui::ViewportId>,
}

impl RepaintTargets {
    fn new(ctx: &egui::Context, additional: Option<egui::ViewportId>) -> Self {
        Self {
            ctx: ctx.clone(),
            viewport: ctx.viewport_id(),
            parent: ctx.parent_viewport_id(),
            additional,
        }
    }

    fn request(&self) {
        self.ctx.request_repaint_of(self.viewport);
        self.ctx.request_repaint_of(self.parent);
        if let Some(viewport) = self.additional {
            self.ctx.request_repaint_of(viewport);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn branch_group_only_undoes_successful_deletions() {
        let branches = vec![
            ("feature/a".to_owned(), "aaa".to_owned()),
            ("feature/b".to_owned(), "bbb".to_owned()),
        ];
        let (result, kind) = super::delete_branch_group(&branches, "Delete", |name| {
            if name == "feature/a" {
                Ok(String::new())
            } else {
                Err("not merged".to_owned())
            }
        });
        assert!(result.is_err());
        assert!(matches!(&kind, super::OpKind::Partial(_)));
        if let super::OpKind::Partial(entry) = kind {
            assert_eq!(entry.undo.len(), 1);
            assert_eq!(entry.undo[0], ["branch", "--", "feature/a", "aaa"]);
            assert_eq!(entry.redo.len(), 1);
        }
    }

    #[test]
    fn dragged_merge_requires_clean_matching_branch_and_can_remain_uncommitted()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::{execute_dragged_commit, git};
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let repo = std::env::temp_dir().join(format!("ramal-drag-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&repo)?;
        let run = |args: &[&str]| git::run(Some(&repo), args);
        run(&["init", "-b", "main"])?;
        run(&["config", "user.name", "Test"])?;
        run(&["config", "user.email", "test@example.invalid"])?;
        std::fs::write(repo.join("file"), "base\n")?;
        run(&["add", "file"])?;
        run(&["commit", "-m", "base"])?;
        let base = run(&["rev-parse", "HEAD"])?.trim().to_owned();
        run(&["switch", "-c", "source"])?;
        std::fs::write(repo.join("file"), "source\n")?;
        run(&["commit", "-am", "source"])?;
        let source = run(&["rev-parse", "HEAD"])?.trim().to_owned();
        assert!(
            execute_dragged_commit(&repo, &source, "main", "invalid", true, true, true).is_err()
        );
        std::fs::write(repo.join("untracked"), "unsaved")?;
        assert!(execute_dragged_commit(&repo, &source, "main", &base, true, true, true).is_err());
        assert_eq!(git::refs(&repo)?.current.as_deref(), Some("source"));
        std::fs::remove_file(repo.join("untracked"))?;
        let (_, previous) =
            execute_dragged_commit(&repo, &source, "main", &base, true, true, true)?;
        assert_eq!(previous.as_deref(), Some("source"));
        assert_eq!(git::head(&repo), base);
        assert_eq!(
            git::status(&repo)?.in_progress,
            Some(git::InProgress::Merge)
        );
        run(&["merge", "--abort"])?;
        std::fs::write(repo.join("file"), "conflicting\n")?;
        run(&["commit", "-am", "destination"])?;
        let destination = git::head(&repo);
        assert!(
            execute_dragged_commit(&repo, &source, "main", &destination, true, true, true).is_err()
        );
        let status = git::status(&repo)?;
        assert_eq!(status.in_progress, Some(git::InProgress::Merge));
        assert!(!status.conflicted.is_empty());
        run(&["merge", "--abort"])?;
        run(&["reset", "--hard", &base])?;
        execute_dragged_commit(&repo, &source, "main", &base, false, false, true)?;
        assert!(
            run(&["log", "-1", "--format=%B"])?
                .contains(&format!("(cherry picked from commit {source})"))
        );
        std::fs::remove_dir_all(repo)?;
        Ok(())
    }

    #[test]
    fn force_push_requires_confirmation_and_defaults_to_lease() -> Result<(), &'static str> {
        let super::Dialog::Confirm {
            ops,
            alternative: Some((_, force)),
            use_alternative,
            ..
        } = super::force_push_dialog("feature/test", "upstream")
        else {
            return Err("expected force push confirmation");
        };
        assert!(!use_alternative);
        assert_eq!(
            ops[0],
            [
                "push",
                "--force-with-lease",
                "--",
                "upstream",
                "refs/heads/feature/test:refs/heads/feature/test"
            ]
        );
        assert_eq!(force[0][1], "--force");
        Ok(())
    }
    #[test]
    fn detached_diffs_keep_independent_selections_and_viewports()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::{Action, BranchFilter, Commit, DiffKey, DiffView, RepoTab};
        let path = std::env::temp_dir().join(format!("ramal-detached-test-{}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        let ctx = egui::Context::default();
        let mut repo = RepoTab::with_filter(path.clone(), BranchFilter::default(), &ctx);
        let key = DiffKey::Commit {
            hash: "first".into(),
            path: "a.txt".into(),
        };
        repo.diff = Some(DiffView::new(key.clone()));
        repo.apply(Action::ToggleDiffWindow, &ctx);
        let mut first = repo.detached_request.take().ok_or("missing first window")?;
        repo.apply(Action::ToggleDiffWindow, &ctx);
        let second = repo
            .detached_request
            .take()
            .ok_or("missing second window")?;
        assert_ne!(first.diff_viewport(), second.diff_viewport());
        assert_eq!(repo.diff.as_ref().map(|view| &view.key), Some(&key));
        first.refs.head = "first".into();
        first.history = vec![Commit {
            hash: "first".into(),
            ..Default::default()
        }];
        first.rebuild(&ctx);
        assert_eq!(first.diff.as_ref().map(|view| &view.key), Some(&key));
        first.apply(Action::CloseDiff, &ctx);
        assert!(first.diff.is_none());
        assert_eq!(second.diff.as_ref().map(|view| &view.key), Some(&key));
        assert_eq!(repo.diff.as_ref().map(|view| &view.key), Some(&key));
        drop(first);
        drop(second);
        drop(repo);
        std::fs::remove_dir_all(path)?;
        Ok(())
    }

    #[test]
    fn branch_shortcut_uses_the_selected_commit_or_head_for_changes() {
        use super::{Commit, WIP_HASH, shortcut_branch_base};
        let commits = vec![
            Commit {
                hash: WIP_HASH.into(),
                ..Default::default()
            },
            Commit {
                hash: "0123456789abcdef".into(),
                ..Default::default()
            },
        ];
        assert_eq!(
            shortcut_branch_base(&commits, Some(1), "head"),
            Some(("0123456789abcdef", "01234567"))
        );
        assert_eq!(
            shortcut_branch_base(&commits, Some(0), "head"),
            Some(("head", "HEAD"))
        );
        assert_eq!(
            shortcut_branch_base(&commits, None, "head"),
            Some(("head", "HEAD"))
        );
        assert_eq!(shortcut_branch_base(&commits, None, ""), None);
    }

    #[test]
    fn file_navigation_moves_and_stops_at_visible_list_edges() {
        use super::file_navigation_index;
        assert_eq!(file_navigation_index(None, 3, false, false), 0);
        assert_eq!(file_navigation_index(None, 3, true, false), 2);
        assert_eq!(file_navigation_index(Some(0), 3, true, false), 0);
        assert_eq!(file_navigation_index(Some(0), 3, false, true), 1);
        assert_eq!(file_navigation_index(Some(2), 3, false, true), 2);
    }
    #[test]
    fn editors_open_at_a_line_their_own_way() {
        use std::ffi::OsString;
        let p = std::path::Path::new("src/a.rs");
        let args = |e: &str, l| super::editor_args(e, p, l);
        let os = |v: &[&str]| v.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(args("code", Some(12)), os(&["-g", "src/a.rs:12"]));
        assert_eq!(
            args("C:/Tools/Cursor.exe", Some(3)),
            os(&["-g", "src/a.rs:3"])
        );
        assert_eq!(args("subl", Some(4)), os(&["src/a.rs:4"]));
        assert_eq!(args("idea64", Some(5)), os(&["--line", "5", "src/a.rs"]));
        assert_eq!(args("nvim", Some(6)), os(&["+6", "src/a.rs"]));
        assert_eq!(args("notepad++", Some(7)), os(&["-n7", "src/a.rs"]));
        assert_eq!(args("notepad++.exe", None), os(&["src/a.rs"]));
        assert_eq!(args("code", None), os(&["src/a.rs"]));
    }

    use super::{DiffKey, DiffView, headline, successor};
    use crate::git;

    #[test]
    fn the_next_file_follows_one_staged_away() {
        let file = |p: &str, area| git::StatusFile {
            path: p.to_owned(),
            old_path: None,
            code: 'M',
            area,
        };
        let unstaged = |names: &[&str]| git::WorkStatus {
            unstaged: names.iter().map(|n| file(n, git::Area::Unstaged)).collect(),
            ..Default::default()
        };
        let old = unstaged(&["a", "b", "c"]);
        let pick = |new: &git::WorkStatus, p: &str| {
            successor(&old, new, &file(p, git::Area::Unstaged)).map(|f| f.path)
        };
        // The next one, or the one before when the last went.
        assert_eq!(pick(&unstaged(&["a", "c"]), "b").as_deref(), Some("c"));
        assert_eq!(pick(&unstaged(&["a", "b"]), "c").as_deref(), Some("b"));
        // Still listed (lines staged, not all): nothing changes; the list emptied: nothing.
        assert_eq!(pick(&unstaged(&["a", "b", "c"]), "b"), None);
        assert_eq!(pick(&unstaged(&[]), "b"), None);
    }

    #[test]
    fn an_older_diff_answer_does_not_replace_a_newer_one() {
        let key = DiffKey::Commit {
            hash: "abc".to_owned(),
            path: "a.rs".to_owned(),
        };
        let mut view = DiffView::new(key.clone());
        let older = view.next_request();
        let newer = view.next_request();
        view.arrived(newer, Err("newer".to_owned()));
        view.arrived(older, Err("older".to_owned()));
        assert!(matches!(&view.data, Some(Err(e)) if e == "newer"));
        // Nor an answer to a diff opened before, of the same file.
        let mut reopened = DiffView::new(key);
        let request = reopened.next_request();
        reopened.arrived(newer, Err("closed".to_owned()));
        assert!(reopened.data.is_none());
        reopened.arrived(request, Err("open".to_owned()));
        assert!(matches!(&reopened.data, Some(Err(e)) if e == "open"));
    }

    #[test]
    fn partial_stash_requires_safe_selection() -> Result<(), &'static str> {
        use crate::git::{Area, StatusFile, WorkStatus};
        let file = |path: &str, area| StatusFile {
            path: path.into(),
            old_path: None,
            code: 'M',
            area,
        };
        let status = WorkStatus {
            staged: vec![file("staged", Area::Staged)],
            unstaged: vec![file("other", Area::Unstaged)],
            ..WorkStatus::default()
        };
        let mut files = super::patch::files(&status);
        assert_eq!(super::stash_selection(&status, &files), Ok(Vec::new()));
        files
            .iter_mut()
            .find(|f| f.path == "staged")
            .ok_or("missing staged file")?
            .selected = false;
        assert!(super::stash_selection(&status, &files).is_err());
        for f in &mut files {
            f.selected = f.path == "staged";
        }
        assert_eq!(
            super::stash_selection(&status, &files),
            Ok(vec!["staged".to_owned()])
        );
        files
            .iter_mut()
            .find(|f| f.path == "staged")
            .ok_or("missing staged file")?
            .old_paths
            .push("old".into());
        assert!(super::stash_selection(&status, &files).is_err());
        for f in &mut files {
            f.selected = false;
        }
        assert!(super::stash_selection(&status, &files).is_err());
        Ok(())
    }

    #[test]
    fn headline_prefers_conflicts_and_errors() {
        let merge = "Merge x failed: Auto-merging a.rs
CONFLICT (content): Merge conflict in a.rs
Automatic merge failed";
        assert_eq!(
            headline(merge),
            "Merge x failed: conflicts in 1 file, resolve them in Changes"
        );
        let push = "Push failed: To origin
 ! [rejected] main
error: failed to push some refs";
        assert_eq!(
            headline(push),
            "Push failed: error: failed to push some refs"
        );
        assert_eq!(headline("Fetch: done"), "Fetch: done");
    }
}
