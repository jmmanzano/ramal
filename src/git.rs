//! Thin wrapper over the `git` command line. Every call shells out to the installed git, so
//! ramal behaves exactly like the user's own git (config, credentials, hooks).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

/// Recent Git invocations, kept in memory only. Never record the credential environment.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum CommandLevel {
    #[default]
    Operations,
    Queries,
    Detailed,
}

#[derive(Clone)]
pub struct LoggedCommand {
    pub level: CommandLevel,
    pub text: String,
}

static COMMAND_LOG: OnceLock<Mutex<VecDeque<LoggedCommand>>> = OnceLock::new();
const COMMAND_LOG_LIMIT: usize = 2000;

fn command_log() -> &'static Mutex<VecDeque<LoggedCommand>> {
    COMMAND_LOG.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Returns the recent invocations from all repositories in this session.
pub fn recent_commands() -> Vec<LoggedCommand> {
    command_log()
        .lock()
        .map(|log| log.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn clear_command_log() {
    if let Ok(mut log) = command_log().lock() {
        log.clear();
    }
}

fn safe_argument(value: &str) -> String {
    // URL user information and query parameters can contain tokens.
    let mut result = value.to_owned();
    if let Some(scheme) = result.find("://") {
        let authority = scheme + 3;
        let end = result[authority..]
            .find(['/', '?', '#'])
            .map_or(result.len(), |i| authority + i);
        if let Some(at) = result[authority..end].rfind('@') {
            result.replace_range(authority..authority + at, "[redacted]");
        }
        if let Some(query) = result.find(['?', '#']) {
            result.truncate(query);
            result.push_str("?[redacted]");
        }
    }
    if result.chars().any(|c| c.is_whitespace() || c == '\'') {
        format!("{:?}", result)
    } else {
        result
    }
}

fn command_level(args: &[&str]) -> CommandLevel {
    use CommandLevel::{Detailed, Operations, Queries};
    let Some(index) = args.iter().position(|arg| !arg.starts_with('-')) else {
        return Detailed;
    };
    let command = args[index];
    let rest = &args[index + 1..];
    match command {
        "apply" if rest.contains(&"--check") => Detailed,
        // Only explicit user-facing operations appear at the default level. Unknown
        // commands remain available in the detailed log instead of adding noise.
        "add" | "am" | "apply" | "checkout" | "cherry-pick" | "clean" | "clone" | "commit"
        | "fetch" | "init" | "merge" | "mv" | "pull" | "push" | "rebase" | "reset" | "restore"
        | "revert" | "rm" | "switch" => Operations,
        "branch"
            if rest.iter().any(|arg| {
                matches!(
                    *arg,
                    "-d" | "-D"
                        | "-m"
                        | "-M"
                        | "-c"
                        | "-C"
                        | "--delete"
                        | "--move"
                        | "--copy"
                        | "--set-upstream-to"
                        | "--unset-upstream"
                )
            }) =>
        {
            Operations
        }
        "branch"
            if rest.iter().any(|arg| {
                matches!(
                    *arg,
                    "--list"
                        | "-l"
                        | "--show-current"
                        | "-a"
                        | "--all"
                        | "-r"
                        | "--remotes"
                        | "-v"
                        | "-vv"
                        | "--contains"
                        | "--no-contains"
                        | "--merged"
                        | "--no-merged"
                        | "--points-at"
                )
            }) || rest.is_empty() =>
        {
            Queries
        }
        "branch" if rest.iter().any(|arg| !arg.starts_with('-')) => Operations,
        "branch" => Queries,
        "tag"
            if rest.iter().any(|arg| {
                matches!(
                    *arg,
                    "-d" | "--delete"
                        | "-a"
                        | "-s"
                        | "-u"
                        | "--annotate"
                        | "--sign"
                        | "-f"
                        | "--force"
                )
            }) =>
        {
            Operations
        }
        "tag"
            if rest.iter().any(|arg| {
                matches!(
                    *arg,
                    "-l" | "--list" | "-n" | "--contains" | "--merged" | "--points-at"
                )
            }) || rest.is_empty() =>
        {
            Queries
        }
        "tag" if rest.iter().any(|arg| !arg.starts_with('-')) => Operations,
        "tag" => Queries,
        "remote"
            if matches!(
                rest.first(),
                Some(
                    &"add"
                        | &"remove"
                        | &"rm"
                        | &"rename"
                        | &"set-url"
                        | &"set-head"
                        | &"set-branches"
                        | &"prune"
                        | &"update"
                )
            ) =>
        {
            Operations
        }
        "remote" => Queries,
        "worktree"
            if matches!(
                rest.first(),
                Some(&"add" | &"remove" | &"move" | &"lock" | &"unlock" | &"prune" | &"repair")
            ) =>
        {
            Operations
        }
        "worktree" => Queries,
        "stash"
            if matches!(
                rest.first(),
                None | Some(&"push" | &"save" | &"apply" | &"pop" | &"drop" | &"clear" | &"branch")
            ) =>
        {
            Operations
        }
        "stash" => Queries,
        "status" | "log" | "show" | "diff" | "blame" | "shortlog" | "describe" => Queries,
        _ => Detailed,
    }
}

fn record_command(dir: Option<&Path>, args: &[&str]) {
    record_command_at_level(dir, args, command_level(args));
}

fn record_command_at_level(dir: Option<&Path>, args: &[&str], level: CommandLevel) {
    let mut parts = vec!["git".to_owned()];
    if let Some(dir) = dir {
        parts.extend(["-C".into(), safe_argument(&dir.to_string_lossy())]);
    }
    let mut redact_next = false;
    let is_config = args.iter().any(|arg| *arg == "config");
    for (i, arg) in args.iter().enumerate() {
        if redact_next {
            parts.push("[redacted]".into());
            redact_next = false;
            continue;
        }
        if *arg == "-c" || *arg == "--config-env" {
            parts.push((*arg).into());
            redact_next = true;
            continue;
        }
        if arg.starts_with("--config-env=") || (arg.starts_with("-c") && arg.len() > 2) {
            parts.push("[redacted config]".into());
            continue;
        }
        // Configuration values can be credentials, including values supplied without a URL.
        if is_config && i > 0 && !arg.starts_with('-') && args[..i].iter().any(|v| v.contains('.'))
        {
            parts.push("[redacted]".into());
            continue;
        }
        parts.push(safe_argument(arg));
    }
    if let Ok(mut log) = command_log().lock() {
        if log.iter().filter(|entry| entry.level == level).count() >= COMMAND_LOG_LIMIT {
            if let Some(index) = log.iter().position(|entry| entry.level == level) {
                log.remove(index);
            }
        }
        log.push_back(LoggedCommand {
            level,
            text: parts.join(" "),
        });
    }
}

#[cfg(test)]
mod command_log_tests {
    use super::{CommandLevel, command_level, safe_argument};

    #[test]
    fn categorizes_git_commands() {
        assert_eq!(
            command_level(&["rev-parse", "--git-common-dir"]),
            CommandLevel::Detailed
        );
        assert_eq!(
            command_level(&["status", "--porcelain"]),
            CommandLevel::Queries
        );
        assert_eq!(
            command_level(&["commit", "-m", "change"]),
            CommandLevel::Operations
        );
        assert_eq!(
            command_level(&["branch", "-d", "old"]),
            CommandLevel::Operations
        );
        assert_eq!(
            command_level(&["config", "user.email", "new@example.com"]),
            CommandLevel::Detailed
        );
        assert_eq!(
            command_level(&["config", "--get", "user.email"]),
            CommandLevel::Detailed
        );
    }

    #[test]
    fn default_level_shows_only_typical_operations() {
        for command in [
            "checkout",
            "merge",
            "commit",
            "reset",
            "revert",
            "cherry-pick",
            "rebase",
            "push",
            "add",
        ] {
            assert_eq!(
                command_level(&[command, "HEAD"]),
                CommandLevel::Operations,
                "{command}"
            );
        }
        for args in [
            vec!["config", "user.name"],
            vec!["config", "--local", "user.email"],
            vec!["config", "user.email", "a@example.com"],
            vec!["update-index", "--refresh"],
            vec!["read-tree", "HEAD"],
            vec!["unexpected-command"],
        ] {
            assert_eq!(command_level(&args), CommandLevel::Detailed, "{args:?}");
        }
        assert_eq!(
            command_level(&["branch", "--list", "feature/*"]),
            CommandLevel::Queries
        );
        assert_eq!(
            command_level(&["branch", "feature/new"]),
            CommandLevel::Operations
        );
        assert_eq!(
            command_level(&["apply", "--check", "patch"]),
            CommandLevel::Detailed
        );
        assert_eq!(
            command_level(&["remote", "get-url", "origin"]),
            CommandLevel::Queries
        );
        assert_eq!(
            command_level(&["remote", "add", "origin", "url"]),
            CommandLevel::Operations
        );
        assert_eq!(command_level(&["stash", "list"]), CommandLevel::Queries);
        assert_eq!(command_level(&["stash", "pop"]), CommandLevel::Operations);
    }

    #[test]
    fn hides_credentials_in_urls() {
        let value = safe_argument("https://user:token@example.com/repo.git?token=secret");
        assert_eq!(value, "https://[redacted]@example.com/repo.git?[redacted]");
        assert!(!value.contains("secret"));
        assert!(!value.contains("user:token"));
    }

    #[test]
    fn quotes_arguments_containing_whitespace() {
        assert_eq!(safe_argument("hello world"), "\"hello world\"");
    }
}

#[derive(Clone, Debug, Default)]
struct GitBackend {
    program: String,
    #[cfg(windows)]
    distribution: String,
    ssh_config: String,
    error: Option<String>,
}

#[derive(Default)]
struct BackendRouting {
    default: GitBackend,
    repositories: Vec<crate::settings::RepoGitSettings>,
}

static BACKEND: OnceLock<BackendRouting> = OnceLock::new();
thread_local! { static ACTIVE_BACKEND: std::cell::RefCell<Option<GitBackend>> = const { std::cell::RefCell::new(None) }; }

/// A session uses one backend throughout, so in-flight operations cannot switch executables.
pub fn configure_backend(
    program: &str,
    distribution: &str,
    repositories: &[crate::settings::RepoGitSettings],
) {
    let _ = distribution;
    let _ = BACKEND.set(BackendRouting {
        default: GitBackend {
            program: if program.trim().is_empty() {
                "git".into()
            } else {
                program.trim().into()
            },
            #[cfg(windows)]
            distribution: distribution.trim().into(),
            ssh_config: String::new(),
            error: None,
        },
        repositories: repositories.to_vec(),
    });
}

fn routing() -> &'static BackendRouting {
    BACKEND.get_or_init(|| BackendRouting {
        default: GitBackend {
            program: "git".into(),
            ..Default::default()
        },
        repositories: Vec::new(),
    })
}

fn backend() -> GitBackend {
    ACTIVE_BACKEND
        .with(|current| current.borrow().clone())
        .unwrap_or_else(|| routing().default.clone())
}

pub(crate) fn windows_slash_path(path: &Path) -> String {
    let value = path.to_string_lossy().replace('\\', "/");
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("//?/unc/") {
        format!("//{}", &value[8..])
    } else if lower.starts_with("//?/") {
        value[4..].to_owned()
    } else {
        value
    }
}

/// A UNC path names its WSL distribution before any Git process is started.
pub(crate) fn wsl_distribution(path: &Path) -> Option<String> {
    let value = windows_slash_path(path);
    let mut parts = value.strip_prefix("//")?.split('/');
    let host = parts.next()?;
    if !host.eq_ignore_ascii_case("wsl.localhost") && !host.eq_ignore_ascii_case("wsl$") {
        return None;
    }
    let distro = parts.next()?;
    (!distro.is_empty()).then(|| distro.to_owned())
}

fn path_matches(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        fn normalized(p: &Path) -> String {
            let s = windows_slash_path(p);
            if let Some(distribution) = wsl_distribution(p) {
                let mut pieces = s.trim_start_matches('/').splitn(3, '/');
                let _ = pieces.next();
                let _ = pieces.next();
                let rest = pieces.next().unwrap_or_default().trim_end_matches('/');
                return format!("//wsl.localhost/{}/{}", distribution.to_lowercase(), rest)
                    .trim_end_matches('/')
                    .to_owned();
            }
            s.trim_end_matches('/').to_lowercase()
        }
        let path = normalized(path);
        let root = normalized(root);
        path == root
            || path
                .strip_prefix(&root)
                .is_some_and(|rest| rest.starts_with('/'))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

pub fn same_repo_path(a: &Path, b: &Path) -> bool {
    path_matches(a, b) && path_matches(b, a)
}

fn resolve_backend(path: &Path, routes: &BackendRouting) -> GitBackend {
    let chosen = routes
        .repositories
        .iter()
        .filter(|r| {
            path_matches(path, &r.path)
                && !path
                    .ancestors()
                    .take_while(|p| !same_repo_path(p, &r.path))
                    .any(|p| p.join(".git").exists())
        })
        .max_by_key(|r| r.path.as_os_str().len());
    let mut resolved = routes.default.clone();
    #[cfg(windows)]
    if let Some(distribution) = wsl_distribution(path) {
        if !distribution.eq_ignore_ascii_case(&resolved.distribution) {
            resolved.program = "git".into();
        }
        resolved.distribution = distribution;
    }
    if let Some(settings) = chosen {
        use crate::settings::RepoGitMode;
        #[cfg(windows)]
        match settings.mode {
            RepoGitMode::Automatic => {}
            RepoGitMode::Local => {
                resolved.distribution.clear();
                resolved.program = routes.default.program.clone();
            }
            RepoGitMode::Wsl => {
                resolved.distribution = settings.distribution.trim().to_owned();
                resolved.program = "git".into();
                if resolved.distribution.is_empty() {
                    resolved.error =
                        Some("A WSL distribution is required for this repository".into());
                }
            }
        }
        #[cfg(not(windows))]
        if settings.mode == RepoGitMode::Wsl {
            resolved.error = Some("WSL Git is only available on Windows".into());
        }
        if !settings.program.trim().is_empty() {
            resolved.program = settings.program.trim().to_owned();
        }
        resolved.ssh_config = settings.ssh_config.trim().to_owned();
    }
    resolved
}

fn with_repo<T>(path: Option<&Path>, f: impl FnOnce() -> T) -> T {
    let Some(path) = path else {
        return f();
    };
    let selected = resolve_backend(path, routing());
    with_selected_backend(selected, f)
}

fn with_selected_backend<T>(selected: GitBackend, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<GitBackend>);
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTIVE_BACKEND.with(|current| *current.borrow_mut() = self.0.take());
        }
    }
    let previous = ACTIVE_BACKEND.with(|current| current.replace(Some(selected)));
    let _restore = Restore(previous);
    f()
}

fn ssh_command(path: &str, windows_paths: bool) -> String {
    let path = if windows_paths {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    let path = path.replace('\'', "'\\''");
    format!("ssh -F '{path}'")
}

pub fn process_path_for_repo(repo: &Path, path: &Path) -> Result<String, String> {
    with_repo(Some(repo), || process_path(path))
}

#[cfg(windows)]
fn wsl_active() -> bool {
    !backend().distribution.is_empty()
}

#[cfg(not(windows))]
fn wsl_active() -> bool {
    false
}

#[cfg(windows)]
fn wsl_path(flag: &str, path: &str) -> Result<String, String> {
    use std::collections::HashMap;
    use std::os::windows::process::CommandExt;
    use std::sync::Mutex;
    type PathCache = Mutex<HashMap<(String, String, String), String>>;
    static PATHS: OnceLock<PathCache> = OnceLock::new();
    let selected = backend();
    let key = (
        selected.distribution.clone(),
        flag.to_owned(),
        path.to_owned(),
    );
    if let Some(value) = PATHS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .ok()
        .and_then(|cache| cache.get(&key).cloned())
    {
        return Ok(value);
    }
    let out = Command::new("wsl.exe")
        .args([
            "--distribution",
            &selected.distribution,
            "--exec",
            "wslpath",
            flag,
            path,
        ])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "Could not translate path {path}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let value = String::from_utf8(out.stdout)
        .map(|s| s.trim_end_matches(['\r', '\n']).to_owned())
        .map_err(|e| e.to_string())?;
    if let Ok(mut cache) = PATHS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
        cache.insert(key, value.clone());
    }
    Ok(value)
}

/// Convert paths only at Git's process boundary; the rest of the app uses native paths.
pub fn process_path(path: &Path) -> Result<String, String> {
    if let Some(error) = &backend().error {
        return Err(error.clone());
    }
    let value = path.to_str().ok_or("Git path is not valid Unicode")?;
    #[cfg(windows)]
    if wsl_active() {
        let normalized = windows_slash_path(path);
        if normalized.starts_with("//") {
            let mut pieces = normalized.trim_start_matches('/').splitn(3, '/');
            let host = pieces.next().unwrap_or_default();
            let distro = pieces.next().unwrap_or_default();
            if host.eq_ignore_ascii_case("wsl.localhost") || host.eq_ignore_ascii_case("wsl$") {
                if !distro.eq_ignore_ascii_case(&backend().distribution) {
                    return Err(format!(
                        "The path belongs to WSL {distro}, but Git uses {}",
                        backend().distribution
                    ));
                }
                return Ok(format!("/{}", pieces.next().unwrap_or_default()));
            }
        }
        return wsl_path("-u", &normalized);
    }
    #[cfg(windows)]
    {
        if let Some(rest) = value.strip_prefix(r"\\?\UNC\") {
            return Ok(format!(r"\\{rest}"));
        }
        if let Some(rest) = value.strip_prefix(r"\\?\")
            && rest.as_bytes().get(1) == Some(&b':')
        {
            return Ok(rest.to_owned());
        }
    }
    Ok(value.to_owned())
}

fn git_path_arg(path: &Path) -> Result<std::ffi::OsString, String> {
    #[cfg(windows)]
    {
        process_path(path).map(Into::into)
    }
    #[cfg(not(windows))]
    {
        Ok(path.as_os_str().to_owned())
    }
}

/// Convert a path returned by Git to one the running app can use.
pub fn path_from_output(repo: &Path, path: &str) -> Result<PathBuf, String> {
    with_repo(Some(repo), || path_from_output_inner(repo, path))
}

fn path_from_output_inner(repo: &Path, path: &str) -> Result<PathBuf, String> {
    #[cfg(windows)]
    if wsl_active() && path.starts_with('/') {
        return Ok(PathBuf::from(wsl_path("-w", path)?));
    }
    let path = PathBuf::from(path);
    Ok(if path.is_absolute() {
        path
    } else {
        repo.join(path)
    })
}

fn command_args(args: &[&str]) -> Result<Vec<String>, String> {
    let mut result: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    if !wsl_active() {
        return Ok(result);
    }
    // These arguments are filesystem paths; branch names, messages and pathspecs are not.
    let indexes: Vec<usize> = match args {
        ["clone", "--", _, _] => vec![2, 3],
        ["worktree", "add", "-b", _, _, ..] => vec![4],
        ["worktree", "add", _, ..] => vec![2],
        ["worktree", "lock" | "unlock", _, ..] => vec![2],
        ["worktree", "remove", rest @ ..] => rest
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.starts_with('-'))
            .map(|(i, _)| i + 2)
            .collect(),
        ["apply", ..] => args
            .iter()
            .position(|a| *a == "--")
            .map(|i| (i + 1..args.len()).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    for i in indexes {
        if let Some(value) = result.get_mut(i) {
            let p = Path::new(value.as_str());
            if p.is_absolute() {
                *value = process_path(p)?;
            }
        }
    }
    Ok(result)
}

/// Field and record separators for `--format` strings (unit/record separator control chars).
const FS: char = '\x1f';
const RS: char = '\x1e';

/// How many commits the graph loads at a time; scrolling to the end loads the next page.
pub const LOG_PAGE: usize = 1500;

fn git_cmd() -> Command {
    let selected = backend();
    #[cfg(windows)]
    let mut cmd = if wsl_active() {
        let mut cmd = Command::new("wsl.exe");
        cmd.args([
            "--distribution",
            &selected.distribution,
            "--exec",
            "env",
            "-u",
            "GIT_SEQUENCE_EDITOR",
        ]);
        if !selected.ssh_config.is_empty() {
            cmd.args(["-u", "GIT_SSH_COMMAND"]);
        }
        cmd.args([
            "GIT_TERMINAL_PROMPT=0",
            "GIT_OPTIONAL_LOCKS=0",
            "GIT_EDITOR=true",
            &selected.program,
        ]);
        let existing = std::env::var("WSLENV").unwrap_or_default();
        let names: Vec<&str> = existing
            .split(':')
            .filter(|s| !s.is_empty())
            .filter(|s| {
                !matches!(
                    s.split('/').next(),
                    Some("RAMAL_GIT_USERNAME" | "RAMAL_GIT_PASSWORD" | "GIT_INDEX_FILE")
                )
            })
            .collect();
        cmd.env("WSLENV", names.join(":"));
        cmd.env_remove("RAMAL_GIT_USERNAME")
            .env_remove("RAMAL_GIT_PASSWORD")
            .env_remove("GIT_INDEX_FILE");
        cmd
    } else {
        Command::new(&selected.program)
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new(&selected.program);
    // Never block on an interactive prompt: credential helpers with a GUI still work.
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.env("GIT_OPTIONAL_LOCKS", "0");
    // `rebase --continue`, `merge --continue`… would otherwise open an editor nobody sees.
    cmd.env("GIT_EDITOR", "true");
    // Interactive rebases set `sequence.editor` themselves; an inherited one would win.
    cmd.env_remove("GIT_SEQUENCE_EDITOR");
    if !selected.ssh_config.is_empty() {
        // Git invokes core.sshCommand through a shell; quote the path as one argument.
        cmd.env_remove("GIT_SSH_COMMAND");
        cmd.args([
            "-c",
            &format!(
                "core.sshCommand={}",
                ssh_command(&selected.ssh_config, cfg!(windows) && !wsl_active())
            ),
        ]);
    }
    crate::shell_path::apply(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn set_git_env(cmd: &mut Command, name: &str, value: impl AsRef<std::ffi::OsStr>) {
    cmd.env(name, value);
    #[cfg(windows)]
    if wsl_active() {
        let existing = cmd
            .get_envs()
            .find(|(k, _)| k.eq_ignore_ascii_case("WSLENV"))
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut names: Vec<&str> = existing.split(':').filter(|s| !s.is_empty()).collect();
        names.push(name);
        cmd.env("WSLENV", names.join(":"));
    }
}

/// Runs git in `dir` and returns stdout, or the error output.
/// Validate configuration syntax with the configured local Git without expanding includes.
pub fn validate_config(content: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = prepare_command(
        None,
        &["config", "--file", "-", "--no-includes", "--list"],
        None,
        false,
    )?
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|e| e.to_string())?;
    let write = child
        .stdin
        .take()
        .ok_or_else(|| "Could not open Git stdin".to_owned())?
        .write_all(content.as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    write.map_err(|e| e.to_string())
}

pub fn run(dir: Option<&Path>, args: &[&str]) -> Result<String, String> {
    run_ok_codes(dir, args, &[0])
}

/// Runs git and returns stdout as raw bytes (file contents: images…).
pub fn run_bytes(dir: Option<&Path>, args: &[&str]) -> Result<Vec<u8>, String> {
    with_repo(dir, || run_bytes_inner(dir, args))
}

fn run_bytes_inner(dir: Option<&Path>, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = prepare_command(dir, args, None, false)?
        .output()
        .map_err(|e| format!("could not run git: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Like [`run`], but exit codes in `ok` count as success (`diff --no-index` exits 1 on changes).
pub fn run_ok_codes(dir: Option<&Path>, args: &[&str], ok: &[i32]) -> Result<String, String> {
    run_inner(dir, args, ok, None, true)
}

/// A username and password (or token) for an HTTPS remote, typed into ramal.
#[derive(Clone)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

/// A credential helper that answers git's `get` from the environment, so the secret never shows
/// up in a command line. git tries the user's own helpers first and, when the operation works,
/// asks them to store what this one gave.
const ENV_HELPER: &str = "credential.helper=!f() { test \"$1\" = get && echo \"username=$RAMAL_GIT_USERNAME\" && echo \"password=$RAMAL_GIT_PASSWORD\"; }; f";

/// [`run`], answering a credential request with `creds` when given.
pub fn run_with(
    dir: Option<&Path>,
    args: &[&str],
    creds: Option<&Credentials>,
) -> Result<String, String> {
    run_inner(dir, args, &[0], creds, true)
}

/// [`run_with`] for work in the background (the periodic fetch): ssh asks the user nothing and
/// fails instead, as it can't be answered by someone who didn't start it.
pub fn run_quiet_with(
    dir: Option<&Path>,
    args: &[&str],
    creds: Option<&Credentials>,
) -> Result<String, String> {
    run_inner(dir, args, &[0], creds, false)
}

/// Whether `err` says git needed a username / password it couldn't get or that were refused.
pub fn is_auth_error(err: &str) -> bool {
    let e = err.to_lowercase();
    [
        "terminal prompts disabled",
        "could not read username",
        "could not read password",
        "authentication failed",
        "invalid username or password",
        "http basic: access denied",
        "the requested url returned error: 401",
        "the requested url returned error: 403",
    ]
    .iter()
    .any(|s| e.contains(s))
}

fn run_inner(
    dir: Option<&Path>,
    args: &[&str],
    ok: &[i32],
    creds: Option<&Credentials>,
    ask: bool,
) -> Result<String, String> {
    with_repo(dir, || run_inner_scoped(dir, args, ok, creds, ask))
}

fn run_inner_scoped(
    dir: Option<&Path>,
    args: &[&str],
    ok: &[i32],
    creds: Option<&Credentials>,
    ask: bool,
) -> Result<String, String> {
    let out = prepare_command(dir, args, creds, ask)?
        .output()
        .map_err(|e| format!("could not run git: {e}"))?;
    if out.status.code().is_some_and(|c| ok.contains(&c)) {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        // Merges and pulls report conflicts on stdout and the summary on stderr.
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let err = match (stderr.is_empty(), stdout.is_empty()) {
            (true, true) => format!("git {} failed ({})", args.join(" "), out.status),
            (false, true) => stderr,
            (true, false) => stdout,
            (false, false) => format!("{stderr}\n{stdout}"),
        };
        Err(err)
    }
}

fn prepare_command(
    dir: Option<&Path>,
    args: &[&str],
    creds: Option<&Credentials>,
    ask: bool,
) -> Result<Command, String> {
    if let Some(error) = &backend().error {
        return Err(error.clone());
    }
    let mut cmd = git_cmd();
    if ask {
        crate::askpass::apply(&mut cmd);
    }
    if let Some(dir) = dir {
        cmd.arg("-C").arg(git_path_arg(dir)?);
    }
    if let Some(c) = creds {
        cmd.args(["-c", ENV_HELPER]);
        set_git_env(&mut cmd, "RAMAL_GIT_USERNAME", &c.username);
        set_git_env(&mut cmd, "RAMAL_GIT_PASSWORD", &c.password);
    }
    cmd.args(crate::commit_identity::config_args(dir, args));
    cmd.args(command_args(args)?);
    record_command(dir, args);
    Ok(cmd)
}

/// `git clone url dest`, run from `dest`'s parent.
pub fn clone(url: &str, dest: &Path, creds: Option<&Credentials>) -> Result<(), String> {
    with_repo(Some(dest), || {
        let dest = dest.to_string_lossy();
        run_with(None, &["clone", "--", url, &dest], creds).map(|_| ())
    })
}

/// The folder name `git clone` would pick for `url`.
pub fn clone_dir_name(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches(['/', '\\']);
    let last = trimmed.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    last.strip_suffix(".git").unwrap_or(last).to_owned()
}

/// `git --version`, or an error if git isn't installed / not on PATH.
pub fn version() -> Result<String, String> {
    run(None, &["--version"]).map(|s| s.trim().to_owned())
}

/// The top-level folder of the repository containing `path`.
pub fn toplevel(path: &Path) -> Result<PathBuf, String> {
    let out = run(Some(path), &["rev-parse", "--show-toplevel"])
        .map_err(|e| format!("{}: {e}", path.display()))?;
    path_from_output(path, out.trim())
}

pub fn init(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| format!("could not create folder: {e}"))?;
    run(Some(path), &["init"]).map(|_| ())
}

#[derive(Clone, Debug)]
pub struct Branch {
    /// Short name, e.g. `main` or `origin/main`.
    pub name: String,
    pub target: String,
    pub is_head: bool,
    pub upstream: String,
    /// e.g. `[ahead 1, behind 2]`.
    pub track: String,
}

impl Branch {
    /// Commits ahead of / behind the upstream, from `[ahead 1, behind 2]`.
    pub fn ahead_behind(&self) -> (u32, u32) {
        let inner = self.track.trim_start_matches('[').trim_end_matches(']');
        let mut result = (0, 0);
        for part in inner.split(", ") {
            if let Some(n) = part.strip_prefix("ahead ") {
                result.0 = n.parse().unwrap_or(0);
            } else if let Some(n) = part.strip_prefix("behind ") {
                result.1 = n.parse().unwrap_or(0);
            }
        }
        result
    }

    /// The upstream branch was deleted on the remote.
    pub fn upstream_gone(&self) -> bool {
        self.track == "[gone]"
    }
}

#[derive(Clone, Debug, Default)]
pub struct Refs {
    pub local: Vec<Branch>,
    /// Remote name → branches of that remote.
    pub remotes: Vec<(String, Vec<Branch>)>,
    pub tags: Vec<Branch>,
    pub head: String,
    /// Current branch name, or `None` when HEAD is detached / unborn.
    pub current: Option<String>,
}

pub fn refs(repo: &Path) -> Result<Refs, String> {
    let format = format!(
        "%(refname){FS}%(refname:short){FS}%(objectname){FS}%(HEAD){FS}%(upstream:short){FS}%(upstream:track){FS}%(*objectname)"
    );
    let out = run(
        Some(repo),
        &[
            "for-each-ref",
            &format!("--format={format}"),
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
    )?;
    let mut refs = Refs::default();
    for line in out.lines() {
        let f: Vec<&str> = line.split(FS).collect();
        let [full, short, oid, head, upstream, track, peeled] = f[..] else {
            continue;
        };
        // Annotated tags point at a tag object; the commit is the peeled id.
        let target = if peeled.is_empty() { oid } else { peeled };
        let branch = Branch {
            name: short.to_owned(),
            target: target.to_owned(),
            is_head: head == "*",
            upstream: upstream.to_owned(),
            track: track.to_owned(),
        };
        if full.starts_with("refs/heads/") {
            if branch.is_head {
                refs.current = Some(branch.name.clone());
            }
            refs.local.push(branch);
        } else if let Some(rest) = full.strip_prefix("refs/remotes/") {
            if rest.ends_with("/HEAD") {
                continue;
            }
            let remote = rest.split('/').next().unwrap_or_default().to_owned();
            match refs.remotes.iter_mut().find(|(r, _)| *r == remote) {
                Some((_, list)) => list.push(branch),
                None => refs.remotes.push((remote, vec![branch])),
            }
        } else if full.starts_with("refs/tags/") {
            refs.tags.push(branch);
        }
    }
    refs.head = run(Some(repo), &["rev-parse", "--verify", "-q", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    Ok(refs)
}

#[derive(Clone, Debug, Default)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// Author time, seconds since the Unix epoch.
    pub time: i64,
    pub date: String,
    pub summary: String,
    /// The rest of the message on one line (paragraphs joined by spaces), possibly empty.
    pub body: String,
    /// Explicit source references recorded in the complete commit message.
    pub references: Vec<CommitReference>,
    /// Decorations (`HEAD -> main`, `origin/main`, `tag: v1`), as git prints them.
    pub refs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitReference {
    CherryPick(String),
    Revert(String),
}

fn commit_references(body: &str) -> Vec<CommitReference> {
    body.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (hash, cherry_pick) = if let Some(hash) = line
                .strip_prefix("(cherry picked from commit ")
                .and_then(|line| line.strip_suffix(')'))
            {
                (hash, true)
            } else if let Some(hash) = line
                .strip_prefix("This reverts commit ")
                .and_then(|line| line.strip_suffix('.'))
            {
                (hash, false)
            } else {
                return None;
            };
            if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            Some(if cherry_pick {
                CommitReference::CherryPick(hash.to_ascii_lowercase())
            } else {
                CommitReference::Revert(hash.to_ascii_lowercase())
            })
        })
        .collect()
}

/// The commits reachable from `revs` (every branch but the stash, unless the graph hides or
/// solos some), newest first, in an order fit for drawing the graph: `limit` of them after the
/// first `skip`.
pub fn log(repo: &Path, revs: &[String], skip: usize, limit: usize) -> Result<Vec<Commit>, String> {
    let format = format!("--format=%H{FS}%P{FS}%an{FS}%ae{FS}%at{FS}%ad{FS}%s{FS}%D{FS}%b{RS}");
    let limit = format!("--max-count={limit}");
    let skip = format!("--skip={skip}");
    let mut args = vec!["log"];
    args.extend(revs.iter().map(String::as_str));
    args.extend([
        "--date-order",
        "--date=format-local:%Y-%m-%d %H:%M",
        &skip,
        &limit,
        &format,
    ]);
    let out = match run(Some(repo), &args) {
        Ok(out) => out,
        // A freshly initialised repository has no commits yet.
        Err(e) if e.contains("does not have any commits") => String::new(),
        Err(e) => return Err(e),
    };
    let mut commits = Vec::new();
    for record in out.split(RS) {
        let record = record.trim_start_matches('\n');
        if record.is_empty() {
            continue;
        }
        let f: Vec<&str> = record.split(FS).collect();
        let [
            hash,
            parents,
            author,
            email,
            time,
            date,
            summary,
            decor,
            body,
        ] = f[..]
        else {
            continue;
        };
        commits.push(Commit {
            hash: hash.to_owned(),
            parents: parents.split_whitespace().map(str::to_owned).collect(),
            author: author.to_owned(),
            email: email.to_owned(),
            time: time.parse().unwrap_or(0),
            date: date.to_owned(),
            summary: summary.to_owned(),
            body: one_line(body),
            references: commit_references(body),
            refs: decor
                .split(", ")
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        });
    }
    Ok(commits)
}

/// A commit body as one line: whitespace runs (line breaks included) become single spaces. Long
/// bodies are cut, the graph only shows their start.
fn one_line(body: &str) -> String {
    const MAX_CHARS: usize = 400;
    body.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_CHARS)
        .collect()
}

#[derive(Clone, Debug)]
pub struct ChangedFile {
    /// `A`, `M`, `D`, `R`, `C`, `T`…
    pub status: char,
    pub path: String,
    /// Original path for renames and copies.
    pub old_path: Option<String>,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct CommitDetail {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub author_date: String,
    pub committer: String,
    pub commit_date: String,
    pub message: String,
    pub files: Vec<ChangedFile>,
    /// Untracked files in a stash live in its optional third parent.
    pub stash_untracked: Option<(String, Vec<ChangedFile>)>,
    /// Paths present in this commit, independent of the working tree.
    pub snapshot_files: Result<Vec<ChangedFile>, String>,
    /// Whether the checked-out branch (HEAD) contains it, so its message can be edited.
    pub in_head: bool,
    /// Whether HEAD has merges after it, which rewording it by a rebase would flatten.
    pub merges_after: bool,
}

impl CommitDetail {
    /// The revision whose patch contains this file. Stashed untracked files belong to a root commit.
    pub fn file_revision(&self, path: &str) -> &str {
        self.stash_untracked
            .as_ref()
            .filter(|(_, files)| files.iter().any(|file| file.path == path))
            .map(|(hash, _)| hash.as_str())
            .unwrap_or(&self.hash)
    }
}

/// A stash stores tracked changes in its own tree and optional untracked files in its third parent.
pub fn stash_detail(repo: &Path, hash: &str) -> Result<CommitDetail, String> {
    let mut detail = commit_detail(repo, hash)?;
    if let Some(parent) = detail.parents.get(2) {
        let args = |kind: &'static str| {
            [
                "show",
                "--root",
                "--format=",
                "-M",
                kind,
                "-z",
                parent.as_str(),
            ]
        };
        let mut files = parse_name_status(&run(Some(repo), &args("--name-status"))?);
        for (path, added, removed) in parse_numstat(&run(Some(repo), &args("--numstat"))?) {
            if let Some(file) = files.iter_mut().find(|file| file.path == path) {
                file.added = added;
                file.removed = removed;
            }
        }
        if let Ok(snapshot) = &mut detail.snapshot_files {
            for file in &files {
                if !snapshot.iter().any(|entry| entry.path == file.path) {
                    snapshot.push(ChangedFile {
                        status: ' ',
                        ..file.clone()
                    });
                }
            }
            snapshot.sort_by(|a, b| a.path.cmp(&b.path));
        }
        detail.files.extend(files.iter().cloned());
        detail.files.sort_by(|a, b| a.path.cmp(&b.path));
        detail.stash_untracked = Some((parent.clone(), files));
    }
    Ok(detail)
}

pub fn commit_detail(repo: &Path, hash: &str) -> Result<CommitDetail, String> {
    let format = format!("--format=%H{FS}%P{FS}%an{FS}%ae{FS}%ad{FS}%cn{FS}%cd{FS}%B");
    let out = run(
        Some(repo),
        &[
            "show",
            "-s",
            "--date=format-local:%Y-%m-%d %H:%M:%S",
            &format,
            hash,
        ],
    )?;
    let f: Vec<&str> = out.splitn(8, FS).collect();
    let [h, parents, author, email, adate, committer, cdate, message] = f[..] else {
        return Err("unexpected output from git show".to_owned());
    };

    // Merges are shown against their first parent, like most GUIs do.
    let diff_args = |kind: &'static str| {
        [
            "show",
            "--format=",
            "--diff-merges=first-parent",
            "-M",
            kind,
            "-z",
            hash,
        ]
    };
    let status_out = run(Some(repo), &diff_args("--name-status"))?;
    let numstat_out = run(Some(repo), &diff_args("--numstat"))?;

    let mut files = parse_name_status(&status_out);
    for (path, added, removed) in parse_numstat(&numstat_out) {
        if let Some(file) = files.iter_mut().find(|f| f.path == path) {
            file.added = added;
            file.removed = removed;
        }
    }

    let snapshot_files = run(Some(repo), &["ls-tree", "-r", "--name-only", "-z", h]).map(|out| {
        out.split('\0')
            .filter(|path| !path.is_empty())
            .map(|path| ChangedFile {
                status: ' ',
                path: path.to_owned(),
                old_path: None,
                added: None,
                removed: None,
            })
            .collect()
    });

    let in_head = run(Some(repo), &["merge-base", "--is-ancestor", h, "HEAD"]).is_ok();
    let merges_after = in_head
        && run(
            Some(repo),
            &["rev-list", "--merges", "--count", &format!("{h}..HEAD")],
        )
        .is_ok_and(|n| n.trim() != "0");
    Ok(CommitDetail {
        hash: h.to_owned(),
        parents: parents.split_whitespace().map(str::to_owned).collect(),
        author: author.to_owned(),
        email: email.to_owned(),
        author_date: adate.to_owned(),
        committer: committer.to_owned(),
        commit_date: cdate.to_owned(),
        message: message.trim_end().to_owned(),
        files,
        stash_untracked: None,
        snapshot_files,
        in_head,
        merges_after,
    })
}

/// `--name-status -z`: `STATUS\0path\0` or, for renames/copies, `R100\0old\0new\0`.
fn parse_name_status(out: &str) -> Vec<ChangedFile> {
    let mut files = Vec::new();
    let mut it = out.split('\0').filter(|s| !s.is_empty());
    while let Some(status) = it.next() {
        let code = status.chars().next().unwrap_or('?');
        let Some(first) = it.next() else { break };
        if matches!(code, 'R' | 'C') {
            let Some(second) = it.next() else { break };
            files.push(ChangedFile {
                status: code,
                path: second.to_owned(),
                old_path: Some(first.to_owned()),
                added: None,
                removed: None,
            });
        } else {
            files.push(ChangedFile {
                status: code,
                path: first.to_owned(),
                old_path: None,
                added: None,
                removed: None,
            });
        }
    }
    files
}

/// `--numstat -z`: `add\tdel\tpath\0` or, for renames, `add\tdel\t\0old\0new\0`.
fn parse_numstat(out: &str) -> Vec<(String, Option<u32>, Option<u32>)> {
    let mut result = Vec::new();
    let mut it = out.split('\0');
    while let Some(entry) = it.next() {
        let entry = entry.trim_start_matches('\n');
        if entry.is_empty() {
            continue;
        }
        let mut parts = entry.splitn(3, '\t');
        let (Some(a), Some(d), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let path = if path.is_empty() {
            // Rename: old path, then new path.
            let _old = it.next();
            it.next().unwrap_or_default().to_owned()
        } else {
            path.to_owned()
        };
        // Binary files report `-`.
        result.push((path, a.parse().ok(), d.parse().ok()));
    }
    result
}

/// How a patch is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    /// `-w`.
    pub ignore_ws: bool,
    /// The whole file as context, not just the lines around the changes.
    pub whole_file: bool,
}

impl DiffOptions {
    fn push_args(self, args: &mut Vec<&str>) {
        if self.ignore_ws {
            args.push("-w");
        }
        if self.whole_file {
            // More context than any file has lines: git shows each file as one hunk.
            args.push("--unified=999999999");
        }
    }
}

/// The patch of one file in a commit.
pub fn file_diff(repo: &Path, hash: &str, path: &str, opts: DiffOptions) -> Result<String, String> {
    let mut args = vec![
        "--literal-pathspecs",
        "show",
        "--root",
        "--format=",
        "--diff-merges=first-parent",
        "-M",
    ];
    opts.push_args(&mut args);
    args.extend([hash, "--", path]);
    run(Some(repo), &args)
}

/// The files that differ from `from` to `to` (a commit, or the working tree when `None`), with
/// their line counts.
pub fn diff_files(repo: &Path, from: &str, to: Option<&str>) -> Result<Vec<ChangedFile>, String> {
    let args = |kind: &'static str| {
        let mut args = vec!["diff", "-M", kind, "-z", from];
        args.extend(to);
        args.push("--");
        args
    };
    let mut files = parse_name_status(&run(Some(repo), &args("--name-status"))?);
    for (path, added, removed) in parse_numstat(&run(Some(repo), &args("--numstat"))?) {
        if let Some(file) = files.iter_mut().find(|f| f.path == path) {
            file.added = added;
            file.removed = removed;
        }
    }
    Ok(files)
}

/// The patch of one file from `from` to `to` (the working tree when `None`).
pub fn range_file_diff(
    repo: &Path,
    from: &str,
    to: Option<&str>,
    path: &str,
    opts: DiffOptions,
) -> Result<String, String> {
    let mut args = vec!["--literal-pathspecs", "diff", "-M"];
    opts.push_args(&mut args);
    args.push(from);
    args.extend(to);
    args.extend(["--", path]);
    run(Some(repo), &args)
}

/// The best common ancestor of two commits.
pub fn merge_base(repo: &Path, a: &str, b: &str) -> Result<String, String> {
    run(Some(repo), &["merge-base", a, b]).map(|s| s.trim().to_owned())
}

/// The full hash of a branch, tag or abbreviated hash.
pub fn resolve(repo: &Path, rev: &str) -> Result<String, String> {
    run(
        Some(repo),
        &["rev-parse", "--verify", "-q", &format!("{rev}^{{commit}}")],
    )
    .map(|s| s.trim().to_owned())
    .map_err(|_| format!("{rev} is not a commit"))
}

/// How many commits `a` has that `b` hasn't, and the other way round.
pub fn count_apart(repo: &Path, a: &str, b: &str) -> Result<(u32, u32), String> {
    let out = run(
        Some(repo),
        &["rev-list", "--left-right", "--count", &format!("{a}...{b}")],
    )?;
    let mut n = out.split_whitespace().map(|x| x.parse().unwrap_or(0));
    Ok((n.next().unwrap_or(0), n.next().unwrap_or(0)))
}

/// Saves `patch` to a temporary file for `git apply`, which reads it from there (so the
/// operation is a plain list of git commands, which undo can replay). Patches older than a day
/// are cleared on the way.
pub fn save_patch(patch: &str) -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join("ramal-patches");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 24 * 3600);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{}-{}-{n}.patch", std::process::id(), now()));
    std::fs::write(&path, patch).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Which side of the index a working-tree file is listed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Staged,
    Unstaged,
    Untracked,
    Conflicted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusFile {
    pub path: String,
    pub old_path: Option<String>,
    /// Porcelain status letter for this side (`M`, `A`, `D`, `R`, `?`, `U`…).
    pub code: char,
    pub area: Area,
}

/// An operation git left half done (conflicts to resolve).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InProgress {
    Merge,
    CherryPick,
    Revert,
    Rebase,
}

impl InProgress {
    pub fn label(self) -> &'static str {
        match self {
            InProgress::Merge => "Merge",
            InProgress::CherryPick => "Cherry-pick",
            InProgress::Revert => "Revert",
            InProgress::Rebase => "Rebase",
        }
    }

    /// The git subcommand whose `--abort` cancels it.
    pub fn command(self) -> &'static str {
        match self {
            InProgress::Merge => "merge",
            InProgress::CherryPick => "cherry-pick",
            InProgress::Revert => "revert",
            InProgress::Rebase => "rebase",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct WorkStatus {
    pub staged: Vec<StatusFile>,
    pub unstaged: Vec<StatusFile>,
    pub conflicted: Vec<StatusFile>,
    pub in_progress: Option<InProgress>,
    pub cherry_pick_head: Option<String>,
    /// Message git prepared for the pending merge / cherry-pick / revert commit.
    pub prepared_message: Option<String>,
}

impl WorkStatus {
    pub fn is_clean(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty() && self.conflicted.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: String,
    /// Short branch name, `None` when detached.
    pub branch: Option<String>,
    pub bare: bool,
    /// Lock reason (may be empty) when locked.
    pub locked: Option<String>,
    /// Why git would prune it (its folder is gone…).
    pub prunable: Option<String>,
    /// The main worktree (the first one git lists).
    pub main: bool,
    /// The worktree this tab shows.
    pub current: bool,
}

impl Worktree {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

pub fn worktrees(repo: &Path) -> Result<Vec<Worktree>, String> {
    let out = run(Some(repo), &["worktree", "list", "--porcelain", "-z"])?;
    let mut list = parse_worktrees(&out);
    let here = std::fs::canonicalize(repo).ok();
    for wt in &mut list {
        wt.path = path_from_output(repo, &wt.path.to_string_lossy())?;
        wt.current = here.is_some() && std::fs::canonicalize(&wt.path).ok() == here;
    }
    Ok(list)
}

/// `worktree list --porcelain -z`: `key value\0` lines, an empty line between worktrees.
fn parse_worktrees(out: &str) -> Vec<Worktree> {
    let mut list: Vec<Worktree> = Vec::new();
    let mut current: Option<Worktree> = None;
    for line in out.split('\0') {
        if line.is_empty() {
            list.extend(current.take());
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            list.extend(current.take());
            current = Some(Worktree {
                path: PathBuf::from(value),
                main: list.is_empty(),
                ..Worktree::default()
            });
            continue;
        }
        let Some(wt) = current.as_mut() else { continue };
        match key {
            "HEAD" => wt.head = value.to_owned(),
            "branch" => {
                wt.branch = Some(
                    value
                        .strip_prefix("refs/heads/")
                        .unwrap_or(value)
                        .to_owned(),
                )
            }
            "bare" => wt.bare = true,
            "locked" => wt.locked = Some(value.to_owned()),
            "prunable" => wt.prunable = Some(value.to_owned()),
            _ => {}
        }
    }
    list.extend(current);
    list
}

pub fn status(repo: &Path) -> Result<WorkStatus, String> {
    let out = run(
        Some(repo),
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )?;
    let mut status = parse_status(&out);
    for dir in ["rebase-merge", "rebase-apply"] {
        if let Ok(path) = run(Some(repo), &["rev-parse", "--git-path", dir])
            && path_from_output(repo, path.trim()).is_ok_and(|p| p.is_dir())
        {
            status.in_progress = Some(InProgress::Rebase);
        }
    }
    for (state, head) in [
        (InProgress::Merge, "MERGE_HEAD"),
        (InProgress::CherryPick, "CHERRY_PICK_HEAD"),
        (InProgress::Revert, "REVERT_HEAD"),
    ] {
        if status.in_progress.is_none()
            && run(Some(repo), &["rev-parse", "-q", "--verify", head]).is_ok()
        {
            status.in_progress = Some(state);
            break;
        }
    }
    if status.in_progress == Some(InProgress::CherryPick) {
        status.cherry_pick_head = run(Some(repo), &["rev-parse", "--verify", "CHERRY_PICK_HEAD"])
            .ok()
            .map(|hash| hash.trim().to_owned());
    }
    if status.in_progress.is_some()
        && let Ok(path) = run(Some(repo), &["rev-parse", "--git-path", "MERGE_MSG"])
    {
        status.prepared_message = path_from_output(repo, path.trim())
            .ok()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|m| {
                // Drop git's `#` comment lines.
                m.lines()
                    .filter(|l| !l.starts_with('#'))
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_owned()
            });
    }
    Ok(status)
}

/// `status --porcelain=v1 -z`: `XY path\0`, renames and copies `XY new\0old\0`.
fn parse_status(out: &str) -> WorkStatus {
    let mut status = WorkStatus::default();
    let mut it = out.split('\0');
    while let Some(entry) = it.next() {
        let mut chars = entry.chars();
        let (Some(x), Some(y), Some(' ')) = (chars.next(), chars.next(), chars.next()) else {
            continue;
        };
        let path = chars.as_str().to_owned();
        let old_path = if matches!(x, 'R' | 'C') {
            it.next().map(str::to_owned)
        } else {
            None
        };
        let file = |code, area| StatusFile {
            path: path.clone(),
            old_path: old_path.clone(),
            code,
            area,
        };
        let conflicted = x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D');
        if conflicted {
            status.conflicted.push(file('U', Area::Conflicted));
        } else if x == '?' {
            status.unstaged.push(file('?', Area::Untracked));
        } else if x == '!' {
            continue;
        } else {
            if x != ' ' {
                status.staged.push(file(x, Area::Staged));
            }
            if y != ' ' {
                status.unstaged.push(file(y, Area::Unstaged));
            }
        }
    }
    status
}

/// The patch of one uncommitted file.
pub fn work_diff(repo: &Path, file: &StatusFile, opts: DiffOptions) -> Result<String, String> {
    let path = file.path.as_str();
    let mut args: Vec<&str> = match file.area {
        Area::Staged => vec!["diff", "--cached", "-M"],
        _ => vec!["diff"],
    };
    opts.push_args(&mut args);
    args.extend(["--", path]);
    match file.area {
        Area::Staged | Area::Unstaged | Area::Conflicted => run(Some(repo), &args),
        // An untracked file has no history: show it as all added.
        Area::Untracked => run_ok_codes(
            Some(repo),
            &["diff", "--no-index", "--", "/dev/null", path],
            &[0, 1],
        ),
    }
}

/// Tracked and non-ignored untracked paths, as NUL-delimited raw Git output.
pub fn worktree_files(repo: &Path) -> Result<Vec<u8>, String> {
    run_bytes(
        Some(repo),
        &[
            "ls-files",
            "-z",
            "--deduplicate",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ],
    )
}

/// The contents of `path` at `rev` (`HEAD`, a hash, or `""` for the index), or from disk when
/// `rev` is `None`.
pub fn file_at(repo: &Path, rev: Option<&str>, path: &str) -> Result<Vec<u8>, String> {
    match rev {
        None => std::fs::read(repo.join(path)).map_err(|e| format!("{path}: {e}")),
        Some(rev) => run_bytes(Some(repo), &["show", &format!("{rev}:{path}")]),
    }
}

/// HEAD's commit hash, or empty before the first commit.
pub fn head(repo: &Path) -> String {
    run(Some(repo), &["rev-parse", "--verify", "-q", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

/// The full message of HEAD (to amend it).
pub fn head_message(repo: &Path) -> Result<String, String> {
    run(Some(repo), &["log", "-1", "--format=%B"]).map(|s| s.trim_end().to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stash {
    /// `stash@{0}`.
    pub name: String,
    pub hash: String,
    /// The commit the changes were stashed on (the stash commit's first parent).
    pub base: String,
    pub message: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub date: String,
}

pub fn stashes(repo: &Path) -> Result<Vec<Stash>, String> {
    let out = run(
        Some(repo),
        &[
            "stash",
            "list",
            "--date=format-local:%Y-%m-%d %H:%M",
            &format!("--format=%H{FS}%P{FS}%gs{FS}%an{FS}%ae{FS}%at{FS}%ad"),
        ],
    )?;
    Ok(out
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let f: Vec<&str> = line.split(FS).collect();
            let [hash, parents, message, author, email, time, date] = f[..] else {
                return None;
            };
            // `On main: wip` / `WIP on main: 1234 msg` → the part after the colon reads better.
            let message = message
                .split_once(": ")
                .map(|(_, m)| m)
                .unwrap_or(message)
                .to_owned();
            Some(Stash {
                // Not `%gd`: with a date format it names the stash by its date, which two
                // stashes made in the same minute share.
                name: format!("stash@{{{i}}}"),
                hash: hash.to_owned(),
                base: parents
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                message,
                author: author.to_owned(),
                email: email.to_owned(),
                time: time.parse().unwrap_or(0),
                date: date.to_owned(),
            })
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub url: String,
}

pub fn remotes(repo: &Path) -> Result<Vec<Remote>, String> {
    let out = run(Some(repo), &["remote", "-v"])?;
    let mut list: Vec<Remote> = Vec::new();
    for line in out.lines() {
        let mut parts = line.split_whitespace();
        let (Some(name), Some(url)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !list.iter().any(|r| r.name == name) {
            list.push(Remote {
                name: name.to_owned(),
                url: url.to_owned(),
            });
        }
    }
    Ok(list)
}

/// All configured fetch and push URLs, including Git's URL rewrites.
pub(crate) fn effective_remote_urls(repo: &Path) -> Result<Vec<String>, String> {
    let remote_output = run_bytes(Some(repo), &["remote"])?;
    let names = std::str::from_utf8(&remote_output).map_err(|e| e.to_string())?;
    let mut urls = Vec::new();
    for name in names.lines() {
        for push in [false, true] {
            let mut args = vec!["remote", "get-url", "--all"];
            if push {
                args.push("--push");
            }
            args.extend(["--", name]);
            let output = run_bytes(Some(repo), &args)?;
            let text = std::str::from_utf8(&output).map_err(|e| e.to_string())?;
            if text.is_empty() {
                return Err("Missing remote URL".into());
            }
            urls.extend(text.lines().map(str::to_owned));
        }
    }
    Ok(urls)
}

/// Resolve Git's URL rewriting for a clone without contacting the remote.
pub(crate) fn effective_clone_url(url: &str) -> Result<String, String> {
    let output = run_bytes(None, &["ls-remote", "--get-url", "--", url])?;
    let resolved = std::str::from_utf8(&output)
        .map_err(|e| e.to_string())?
        .trim();
    if resolved.is_empty() || resolved.lines().count() != 1 {
        return Err("Missing remote URL".into());
    }
    Ok(resolved.to_owned())
}

pub(crate) fn effective_email(repo: &Path, variable: &str) -> Option<String> {
    let output = run_bytes(Some(repo), &["var", variable]).ok()?;
    let ident = std::str::from_utf8(&output).ok()?.trim_end();
    let (person, _) = ident.rsplit_once("> ")?;
    let (_, email) = person.rsplit_once(" <")?;
    Some(email.to_owned())
}

/// Commits whose message or author matches `query` (case-insensitive), or whose hash starts
/// with it, newest first.
pub fn search(repo: &Path, query: &str) -> Result<Vec<String>, String> {
    let mut hashes: Vec<String> = Vec::new();
    let base = [
        "log",
        "--exclude=refs/stash",
        "--all",
        "--date-order",
        "-i",
        "--format=%H",
    ];
    for filter in [format!("--grep={query}"), format!("--author={query}")] {
        let mut args = base.to_vec();
        args.push("--fixed-strings");
        args.push(&filter);
        if let Ok(out) = run(Some(repo), &args) {
            for h in out.lines() {
                if !hashes.iter().any(|x| x == h) {
                    hashes.push(h.to_owned());
                }
            }
        }
    }
    let q = query.trim();
    if q.len() >= 4
        && q.chars().all(|c| c.is_ascii_hexdigit())
        && let Ok(h) = run(
            Some(repo),
            &["rev-parse", "--verify", "-q", &format!("{q}^{{commit}}")],
        )
    {
        hashes.insert(0, h.trim().to_owned());
    }
    Ok(hashes)
}

/// Commits that added or removed `query` in a file's contents (`git log -S`), newest first.
pub fn search_code(repo: &Path, query: &str) -> Result<Vec<String>, String> {
    let pickaxe = format!("-S{query}");
    let out = run(
        Some(repo),
        &[
            "log",
            "--exclude=refs/stash",
            "--all",
            "--date-order",
            "--format=%H",
            &pickaxe,
        ],
    )?;
    Ok(out.lines().map(str::to_owned).collect())
}

/// The name and email commits are made with here, and whether they're set for this repository
/// only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
    pub local: bool,
}

pub fn identity(repo: &Path) -> Identity {
    let get = |args: &[&str]| run(Some(repo), args).map(|s| s.trim().to_owned()).ok();
    Identity {
        name: get(&["config", "user.name"]).unwrap_or_default(),
        email: get(&["config", "user.email"]).unwrap_or_default(),
        local: get(&["config", "--local", "user.name"]).is_some(),
    }
}

/// A commit an interactive rebase would rewrite.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RebaseCommit {
    pub hash: String,
    pub author: String,
    pub email: String,
    pub summary: String,
    /// The whole message (summary and body).
    pub message: String,
    pub merge: bool,
}

/// The commits `git rebase -i onto` would list (`onto..HEAD`), oldest first.
pub fn rebase_commits(repo: &Path, onto: &str) -> Result<Vec<RebaseCommit>, String> {
    let format = format!("--format={RS}%H{FS}%P{FS}%an{FS}%ae{FS}%s{FS}%B");
    let range = format!("{onto}..HEAD");
    let out = run(Some(repo), &["log", "--reverse", &format, &range])?;
    Ok(parse_rebase_commits(&out))
}

fn parse_rebase_commits(out: &str) -> Vec<RebaseCommit> {
    out.split(RS)
        .filter_map(|record| {
            let mut f = record.splitn(6, FS);
            let hash = f.next()?.trim().to_owned();
            if hash.is_empty() {
                return None;
            }
            Some(RebaseCommit {
                hash,
                merge: f.next()?.split_whitespace().count() > 1,
                author: f.next()?.to_owned(),
                email: f.next()?.to_owned(),
                summary: f.next()?.to_owned(),
                message: f.next()?.trim_end().to_owned(),
            })
        })
        .collect()
}

/// Adds `pattern` as a line of the repository's top `.gitignore` (created if missing). `false`
/// when it was already there.
pub fn add_to_gitignore(repo: &Path, pattern: &str) -> Result<bool, String> {
    let file = repo.join(".gitignore");
    let existing = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("could not read .gitignore: {e}")),
    };
    match gitignore_with(&existing, pattern) {
        Some(updated) => std::fs::write(&file, updated)
            .map(|_| true)
            .map_err(|e| format!("could not write .gitignore: {e}")),
        None => Ok(false),
    }
}

/// `existing` with `pattern` appended on a line of its own (keeping its line endings), or `None`
/// when the line is already there.
fn gitignore_with(existing: &str, pattern: &str) -> Option<String> {
    if existing.lines().any(|l| l.trim() == pattern) {
        return None;
    }
    let nl = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = existing.to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(nl);
    }
    out.push_str(pattern);
    out.push_str(nl);
    Some(out)
}

/// Whether git tracks `path` (so ignoring it also needs `git rm --cached`).
pub fn is_tracked(repo: &Path, path: &str) -> bool {
    run(Some(repo), &["ls-files", "--error-unmatch", "--", path]).is_ok()
}

/// One commit in a file's history, with the file's path at that commit (renames are followed).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileCommit {
    pub hash: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub summary: String,
    pub path: String,
}

/// Every commit that changed `path` up to `rev` (HEAD when `None`), newest first, following
/// renames.
pub fn file_history(repo: &Path, rev: Option<&str>, path: &str) -> Result<Vec<FileCommit>, String> {
    let format = format!("--format={RS}%H{FS}%an{FS}%ae{FS}%at{FS}%s");
    let mut args = vec![
        "-c",
        "core.quotePath=false",
        "log",
        "--follow",
        "--name-only",
        &format,
    ];
    if let Some(rev) = rev {
        args.push(rev);
    }
    args.extend(["--", path]);
    let out = run(Some(repo), &args)?;
    Ok(parse_file_history(&out))
}

fn parse_file_history(out: &str) -> Vec<FileCommit> {
    out.split(RS)
        .filter_map(|record| {
            let mut lines = record.lines();
            let mut f = lines.next()?.split(FS);
            let mut c = FileCommit {
                hash: f.next()?.to_owned(),
                author: f.next().unwrap_or_default().to_owned(),
                email: f.next().unwrap_or_default().to_owned(),
                time: f.next().and_then(|t| t.parse().ok()).unwrap_or(0),
                summary: f.next().unwrap_or_default().to_owned(),
                path: String::new(),
            };
            c.path = lines.rfind(|l| !l.trim().is_empty())?.to_owned();
            Some(c)
        })
        .collect()
}

/// One line of `git blame`: who last changed it, in which commit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlameLine {
    pub hash: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub summary: String,
    pub text: String,
}

impl BlameLine {
    /// Lines changed in the working tree and not committed yet.
    pub fn uncommitted(&self) -> bool {
        self.hash.bytes().all(|b| b == b'0')
    }
}

/// `git blame` of `path`, as of `rev` (the working tree when `None`).
pub fn blame(repo: &Path, rev: Option<&str>, path: &str) -> Result<Vec<BlameLine>, String> {
    let mut args = vec!["blame", "--porcelain"];
    if let Some(rev) = rev {
        args.push(rev);
    }
    args.extend(["--", path]);
    Ok(parse_blame(&run(Some(repo), &args)?))
}

fn parse_blame(out: &str) -> Vec<BlameLine> {
    use std::collections::HashMap;
    // The porcelain format describes each commit once, the first time it shows up.
    let mut known: HashMap<String, BlameLine> = HashMap::new();
    let mut lines = Vec::new();
    let mut current: Option<BlameLine> = None;
    for line in out.lines() {
        if let Some(text) = line.strip_prefix('\t') {
            if let Some(mut c) = current.take() {
                known.entry(c.hash.clone()).or_insert_with(|| c.clone());
                c.text = text.to_owned();
                lines.push(c);
            }
            continue;
        }
        let Some(c) = current.as_mut() else {
            let hash = line.split(' ').next().unwrap_or_default();
            if hash.len() == 40 {
                current = Some(known.get(hash).cloned().unwrap_or_else(|| BlameLine {
                    hash: hash.to_owned(),
                    ..BlameLine::default()
                }));
            }
            continue;
        };
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "author" => c.author = value.to_owned(),
            "author-mail" => c.email = value.trim_matches(['<', '>']).to_owned(),
            "author-time" => c.time = value.parse().unwrap_or(0),
            "summary" => c.summary = value.to_owned(),
            _ => {}
        }
    }
    lines
}

/// "3 minutes ago", "2 days ago"… for `time` seen from `now` (both Unix seconds).
pub fn relative_time(time: i64, now: i64) -> String {
    let secs = (now - time).max(0);
    let (n, unit) = match secs {
        0..60 => return "just now".to_owned(),
        60..3_600 => (secs / 60, "minute"),
        3_600..86_400 => (secs / 3_600, "hour"),
        86_400..604_800 => (secs / 86_400, "day"),
        604_800..2_629_800 => (secs / 604_800, "week"),
        2_629_800..31_557_600 => (secs / 2_629_800, "month"),
        _ => (secs / 31_557_600, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_references_use_complete_exact_trailers() {
        let cherry = "a".repeat(40);
        let revert = "b".repeat(64);
        let body = format!(
            "{}\n\n(cherry picked from commit {cherry})\nThis reverts commit {revert}.\nquoted (cherry picked from commit {cherry})\nThis reverts commit deadbeef.\n",
            "long description ".repeat(50)
        );
        assert_eq!(
            commit_references(&body),
            vec![
                CommitReference::CherryPick(cherry),
                CommitReference::Revert(revert)
            ]
        );
    }

    #[test]
    fn cherry_pick_source_is_preserved_in_clean_and_conflicted_picks()
    -> Result<(), Box<dyn std::error::Error>> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let repo =
            std::env::temp_dir().join(format!("ramal-cherry-pick-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&repo)?;
        let git = |args: &[&str]| run(Some(&repo), args);
        git(&["init", "-b", "main"])?;
        git(&["config", "user.name", "Test"])?;
        git(&["config", "user.email", "test@example.invalid"])?;
        std::fs::write(repo.join("file"), "base\n")?;
        git(&["add", "file"])?;
        git(&["commit", "-m", "base"])?;
        git(&["checkout", "-b", "source"])?;
        std::fs::write(repo.join("file"), "source\n")?;
        git(&["commit", "-am", "source"])?;
        let source = git(&["rev-parse", "HEAD"])?.trim().to_owned();
        git(&["checkout", "main"])?;
        git(&["cherry-pick", "-x", &source])?;
        assert!(
            git(&["log", "-1", "--format=%B"])?
                .contains(&format!("(cherry picked from commit {source})"))
        );
        let picked = git(&["rev-parse", "HEAD"])?.trim().to_owned();
        git(&["revert", "--no-edit", "HEAD"])?;
        let commits = log(&repo, &["main".to_owned()], 0, 3)?;
        assert_eq!(commits[0].references, [CommitReference::Revert(picked)]);
        assert_eq!(
            commits[1].references,
            [CommitReference::CherryPick(source.clone())]
        );
        git(&["reset", "--hard", "HEAD~2"])?;
        std::fs::write(repo.join("file"), "conflict\n")?;
        git(&["commit", "-am", "conflict"])?;
        assert!(git(&["cherry-pick", "-x", &source]).is_err());
        let work = status(&repo)?;
        assert_eq!(work.cherry_pick_head.as_deref(), Some(source.as_str()));
        assert!(
            work.prepared_message
                .as_deref()
                .is_some_and(|msg| msg.contains(&format!("(cherry picked from commit {source})")))
        );
        git(&["cherry-pick", "--abort"])?;
        assert!(git(&["cherry-pick", &source]).is_err());
        let work = status(&repo)?;
        assert_eq!(work.cherry_pick_head.as_deref(), Some(source.as_str()));
        assert!(
            !work
                .prepared_message
                .as_deref()
                .is_some_and(|msg| msg.contains(&format!("(cherry picked from commit {source})")))
        );
        git(&["cherry-pick", "--abort"])?;
        std::fs::remove_dir_all(repo)?;
        Ok(())
    }

    #[test]
    fn recognizes_wsl_network_paths() {
        assert_eq!(
            wsl_distribution(Path::new(r"\\wsl.localhost\Ubuntu\home\repo")).as_deref(),
            Some("Ubuntu")
        );
        assert_eq!(
            wsl_distribution(Path::new(r"\\?\UNC\wsl$\Debian\home\repo")).as_deref(),
            Some("Debian")
        );
        assert_eq!(wsl_distribution(Path::new(r"\\server\share\repo")), None);
    }

    #[test]
    fn ssh_config_paths_are_quoted_as_one_argument() {
        assert_eq!(
            ssh_command(r"C:\work files\o'brien\config", true),
            "ssh -F 'C:/work files/o'\\''brien/config'"
        );
        assert_eq!(
            ssh_command(r"/home/user/a\b", false),
            r"ssh -F '/home/user/a\b'"
        );
    }

    #[test]
    fn backend_scopes_do_not_leak_between_threads() {
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let threads: Vec<_> = ["first", "second"]
            .into_iter()
            .map(|name| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let selected = GitBackend {
                        program: name.to_owned(),
                        ..Default::default()
                    };
                    with_selected_backend(selected, || {
                        barrier.wait();
                        assert_eq!(backend().program, name);
                    });
                    assert_ne!(backend().program, name);
                })
            })
            .collect();
        for thread in threads {
            assert!(thread.join().is_ok());
        }
    }

    #[test]
    fn nested_repositories_do_not_inherit_the_parent_override()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::settings::RepoGitSettings;
        let dir =
            std::env::temp_dir().join(format!("ramal-route-test-{}-{}", std::process::id(), now()));
        let nested = dir.join("nested");
        std::fs::create_dir_all(nested.join(".git"))?;
        let routes = BackendRouting {
            default: GitBackend {
                program: "default-git".into(),
                ..Default::default()
            },
            repositories: vec![RepoGitSettings {
                path: dir.clone(),
                program: "parent-git".into(),
                ..Default::default()
            }],
        };
        assert_eq!(resolve_backend(&dir, &routes).program, "parent-git");
        assert_eq!(resolve_backend(&nested, &routes).program, "default-git");
        std::fs::remove_dir(nested.join(".git"))?;
        std::fs::remove_dir(nested)?;
        std::fs::remove_dir(dir)?;
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn repository_routing_supports_local_wsl_and_overrides() {
        use crate::settings::{RepoGitMode, RepoGitSettings};
        let local = PathBuf::from(r"C:\work\repo");
        let wsl = PathBuf::from(r"\\wsl.localhost\Ubuntu\home\repo");
        let routes = BackendRouting {
            default: GitBackend {
                program: "git.exe".into(),
                ..Default::default()
            },
            repositories: vec![RepoGitSettings {
                path: local.clone(),
                mode: RepoGitMode::Wsl,
                distribution: "Debian".into(),
                program: "/usr/bin/git".into(),
                ssh_config: "/home/me/.ssh/work config".into(),
            }],
        };
        let automatic = resolve_backend(&wsl, &routes);
        assert_eq!(
            (automatic.program.as_str(), automatic.distribution.as_str()),
            ("git", "Ubuntu")
        );
        let selected = resolve_backend(&local.join("subdir"), &routes);
        assert_eq!(
            (selected.program.as_str(), selected.distribution.as_str()),
            ("/usr/bin/git", "Debian")
        );
        assert_eq!(selected.ssh_config, "/home/me/.ssh/work config");
        let other = resolve_backend(Path::new(r"C:\work\other"), &routes);
        assert_eq!(
            (other.program.as_str(), other.distribution.as_str()),
            ("git.exe", "")
        );
        assert!(same_repo_path(Path::new(r"\\wsl$\Ubuntu\home\repo"), &wsl));
        assert!(!same_repo_path(Path::new(r"\\wsl$\Ubuntu\home\Repo"), &wsl));
    }

    #[test]
    fn gitignore_lines() {
        assert_eq!(gitignore_with("", "/a.log").as_deref(), Some("/a.log\n"));
        assert_eq!(
            gitignore_with("target\n", "*.log").as_deref(),
            Some("target\n*.log\n")
        );
        // No trailing newline, CRLF kept.
        assert_eq!(
            gitignore_with("a\r\nb", "c").as_deref(),
            Some("a\r\nb\r\nc\r\n")
        );
        assert_eq!(gitignore_with("x\n*.log\n", "*.log"), None);
    }

    #[test]
    fn file_history_follows_renames() {
        let out = format!(
            "{RS}aaa{FS}Ann{FS}ann@x{FS}200{FS}Rename\n\nsrc/new.rs\n{RS}bbb{FS}Bob{FS}bob@x{FS}100{FS}Add\n\nold.rs\n"
        );
        let h = parse_file_history(&out);
        assert_eq!(h.len(), 2);
        assert_eq!(
            (h[0].hash.as_str(), h[0].path.as_str()),
            ("aaa", "src/new.rs")
        );
        assert_eq!(
            (h[1].author.as_str(), h[1].time, h[1].path.as_str()),
            ("Bob", 100, "old.rs")
        );
    }

    #[test]
    fn blame_reuses_commit_headers() {
        let a = "a".repeat(40);
        let z = "0".repeat(40);
        let out = format!(
            "{a} 1 1 2\nauthor Ann\nauthor-mail <ann@x>\nauthor-time 100\nsummary First\nfilename f\n\tone\n\
             {a} 2 2\n\ttwo\n\
             {z} 3 3 1\nauthor Not Committed Yet\nauthor-mail <not.committed.yet>\nauthor-time 200\nsummary Version of f from f\nfilename f\n\tthree\n"
        );
        let b = parse_blame(&out);
        assert_eq!(b.len(), 3);
        assert_eq!(
            (
                b[0].author.as_str(),
                b[0].email.as_str(),
                b[0].text.as_str()
            ),
            ("Ann", "ann@x", "one")
        );
        assert_eq!(
            (b[1].summary.as_str(), b[1].time, b[1].text.as_str()),
            ("First", 100, "two")
        );
        assert!(!b[1].uncommitted() && b[2].uncommitted());
    }

    #[test]
    fn status_sides_renames_and_conflicts() {
        let s =
            parse_status("MM both.rs\0R  new.rs\0old.rs\0?? fresh.txt\0UU clash.rs\0 D gone.rs\0");
        let staged: Vec<_> = s.staged.iter().map(|f| (f.code, f.path.as_str())).collect();
        assert_eq!(staged, vec![('M', "both.rs"), ('R', "new.rs")]);
        assert_eq!(s.staged[1].old_path.as_deref(), Some("old.rs"));
        let unstaged: Vec<_> = s
            .unstaged
            .iter()
            .map(|f| (f.code, f.path.as_str()))
            .collect();
        assert_eq!(
            unstaged,
            vec![('M', "both.rs"), ('?', "fresh.txt"), ('D', "gone.rs")]
        );
        assert_eq!(s.conflicted.len(), 1);
    }

    #[test]
    fn relative_times() {
        assert_eq!(relative_time(1000, 1030), "just now");
        assert_eq!(relative_time(0, 60), "1 minute ago");
        assert_eq!(relative_time(0, 2 * 3_600), "2 hours ago");
        assert_eq!(relative_time(0, 5 * 86_400), "5 days ago");
        assert_eq!(relative_time(0, 3 * 604_800), "3 weeks ago");
        assert_eq!(relative_time(0, 400 * 86_400), "1 year ago");
        assert_eq!(relative_time(100, 50), "just now");
    }

    #[test]
    fn worktree_list() {
        let out = "worktree C:/src/app\0HEAD abc\0branch refs/heads/main\0\0\
                   worktree C:/src/app-fix\0HEAD def\0detached\0locked moving disks\0\0\
                   worktree C:/gone\0HEAD 123\0branch refs/heads/old\0prunable gitdir file points to non-existent location\0\0";
        let list = parse_worktrees(out);
        assert_eq!(list.len(), 3);
        assert!(list[0].main && !list[1].main);
        assert_eq!(list[0].branch.as_deref(), Some("main"));
        assert_eq!(list[1].branch, None);
        assert_eq!(list[1].locked.as_deref(), Some("moving disks"));
        assert!(list[2].prunable.is_some());
        assert_eq!(list[1].name(), "app-fix");
    }

    #[test]
    fn clone_folder_names() {
        assert_eq!(clone_dir_name("https://github.com/a/b.git"), "b");
        assert_eq!(clone_dir_name("git@github.com:a/b.git"), "b");
        assert_eq!(clone_dir_name("C:\\repos\\thing\\"), "thing");
        assert_eq!(clone_dir_name("git@host:proj"), "proj");
    }

    #[test]
    fn bodies_fit_on_one_line() {
        assert_eq!(
            one_line(
                "First line
second.

- a
- b
"
            ),
            "First line second. - a - b"
        );
        assert_eq!(one_line(""), "");
        assert_eq!(one_line(&"x ".repeat(500)).chars().count(), 400);
    }

    #[test]
    fn name_status_with_rename() {
        let files = parse_name_status("M\0a.txt\0R090\0old.rs\0new.rs\0D\0gone\0");
        assert_eq!(files.len(), 3);
        assert_eq!(files[1].status, 'R');
        assert_eq!(files[1].path, "new.rs");
        assert_eq!(files[1].old_path.as_deref(), Some("old.rs"));
    }

    #[test]
    fn numstat_with_rename_and_binary() {
        let stats = parse_numstat("1\t2\ta.txt\0-\t-\timg.png\0\n3\t0\t\0old.rs\0new.rs\0");
        assert_eq!(stats.len(), 3);
        assert_eq!(stats[0], ("a.txt".to_owned(), Some(1), Some(2)));
        assert_eq!(stats[1], ("img.png".to_owned(), None, None));
        assert_eq!(stats[2], ("new.rs".to_owned(), Some(3), Some(0)));
    }

    #[test]
    fn commit_snapshot_lists_files_at_the_selected_revision() {
        let dir = std::env::temp_dir().join(format!("ramal-snapshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let git = |args: &[&str]| run(Some(&dir), args);
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "t"],
            &["config", "user.email", "t@t"],
        ] {
            assert!(git(args).is_ok());
        }
        assert!(std::fs::write(dir.join("first file"), "first\n").is_ok());
        assert!(git(&["add", "."]).is_ok());
        assert!(git(&["commit", "-q", "-m", "first"]).is_ok());
        let first = git(&["rev-parse", "HEAD"]).unwrap_or_default();
        assert!(std::fs::write(dir.join("later"), "second\n").is_ok());
        assert!(git(&["add", "."]).is_ok());
        assert!(git(&["commit", "-q", "-m", "second"]).is_ok());
        let detail = commit_detail(&dir, first.trim());
        let _ = std::fs::remove_dir_all(&dir);
        let paths: Vec<String> = detail
            .ok()
            .and_then(|d| d.snapshot_files.ok())
            .unwrap_or_default()
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(paths, ["first file"]);
    }

    /// Two stashes made in the same minute keep names of their own, and each knows its commit.
    #[test]
    fn stashes_are_named_by_number() {
        let dir = std::env::temp_dir().join(format!("ramal-stashes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let git = |args: &[&str]| run(Some(&dir), args);
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "t"],
            &["config", "user.email", "t@t"],
        ] {
            assert!(git(args).is_ok());
        }
        let file = dir.join("f.txt");
        let _ = std::fs::write(&file, "a\n");
        assert!(git(&["add", "."]).is_ok());
        assert!(git(&["commit", "-q", "-m", "base"]).is_ok());
        let head = git(&["rev-parse", "HEAD"]).unwrap_or_default();
        for text in ["b\n", "c\n"] {
            let _ = std::fs::write(&file, text);
            assert!(git(&["stash", "push", "-q", "-m", text.trim()]).is_ok());
        }
        let list = stashes(&dir).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["stash@{0}", "stash@{1}"]);
        assert_eq!(list[0].message, "c");
        assert!(list.iter().all(|s| s.base == head.trim()));
    }
}

/// A private temporary directory, removed after making a patch, even when Git fails.
struct PatchTemp(PathBuf);
impl PatchTemp {
    fn new() -> Result<Self, String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..100 {
            let dir = std::env::temp_dir().join(format!(
                "ramal-patch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Could not create temporary directory: {e}")),
            }
        }
        Err("Could not create temporary directory".into())
    }
}
impl Drop for PatchTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Export the selected working-tree files against HEAD without changing the real Git index.
pub fn create_patch(repo: &Path, paths: &[String], destination: &Path) -> Result<String, String> {
    with_repo(Some(repo), || create_patch_scoped(repo, paths, destination))
}

fn create_patch_scoped(
    repo: &Path,
    paths: &[String],
    destination: &Path,
) -> Result<String, String> {
    if paths.is_empty() {
        return Err("Select at least one file".into());
    }
    let current = status(repo)?;
    if current.conflicted.iter().any(|file| {
        paths.contains(&file.path) || file.old_path.as_ref().is_some_and(|p| paths.contains(p))
    }) {
        return Err("A selected file has conflicts; resolve them before exporting".into());
    }
    let tmp = PatchTemp::new()?;
    let index = tmp.0.join("index");
    let git = |args: &[&str]| -> Result<Vec<u8>, String> {
        let mut cmd = git_cmd();
        // These commands modify only the temporary patch index.
        record_command_at_level(Some(repo), args, CommandLevel::Detailed);
        set_git_env(&mut cmd, "GIT_INDEX_FILE", git_path_arg(&index)?);
        let out = cmd
            .arg("-C")
            .arg(git_path_arg(repo)?)
            .arg("--literal-pathspecs")
            .args(args)
            .output()
            .map_err(|e| format!("could not run git: {e}"))?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
        }
    };
    let head_exists = !head(repo).is_empty();
    git(&["read-tree", if head_exists { "HEAD" } else { "--empty" }])?;
    let mut index_entries = vec!["ls-files", "--stage", "-z", "--"];
    index_entries.extend(paths.iter().map(String::as_str));
    let has_submodule = |entries: &[u8]| {
        entries
            .split(|b| *b == 0)
            .any(|line| line.starts_with(b"160000 "))
    };
    if has_submodule(&git(&index_entries)?) {
        return Err("Patches cannot include submodules".into());
    }
    let mut add = vec!["add", "-A", "--"];
    add.extend(paths.iter().map(String::as_str));
    git(&add)?;
    if has_submodule(&git(&index_entries)?) {
        return Err("Patches cannot include submodules".into());
    }
    let patch = git(&[
        "diff",
        "--cached",
        "--binary",
        "--full-index",
        "--no-ext-diff",
        "--no-textconv",
    ])?;
    if patch.is_empty() {
        return Err("The selected files have no changes relative to HEAD".into());
    }
    std::fs::write(destination, patch).map_err(|e| format!("Could not save patch: {e}"))?;
    Ok(destination.display().to_string())
}

/// Check first; Git then applies the patch atomically to the working tree, leaving the index alone.
pub fn apply_patch(repo: &Path, patch: &Path) -> Result<String, String> {
    with_repo(Some(repo), || apply_patch_scoped(repo, patch))
}

fn apply_patch_scoped(repo: &Path, patch: &Path) -> Result<String, String> {
    if let Some(error) = &backend().error {
        return Err(error.clone());
    }
    let patch = std::fs::canonicalize(patch).map_err(|e| format!("Could not open patch: {e}"))?;
    let contents = std::fs::read(&patch).map_err(|e| format!("Could not open patch: {e}"))?;
    if contents.split(|b| *b == b'\n').any(|line| {
        (line.starts_with(b"index ") && line.ends_with(b" 160000"))
            || [
                b"old mode 160000".as_slice(),
                b"new mode 160000",
                b"new file mode 160000",
                b"deleted file mode 160000",
            ]
            .contains(&line)
    }) {
        return Err("Patches cannot include submodules".into());
    }
    for check in [true, false] {
        let patch_arg = patch.to_string_lossy();
        if check {
            record_command(Some(repo), &["apply", "--check", "--", &patch_arg]);
        } else {
            record_command(Some(repo), &["apply", "--", &patch_arg]);
        }
        let mut cmd = git_cmd();
        cmd.arg("-C").arg(git_path_arg(repo)?).arg("apply");
        if check {
            cmd.arg("--check");
        }
        let out = cmd
            .arg("--")
            .arg(git_path_arg(&patch)?)
            .output()
            .map_err(|e| format!("could not run git: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
    }
    Ok(patch.display().to_string())
}

#[cfg(test)]
mod patch_tests {
    use super::*;

    #[test]
    fn stash_details_include_untracked_files_and_their_patches() -> Result<(), String> {
        let tmp = PatchTemp::new()?;
        let repo = &tmp.0;
        let git = |args: &[&str]| run(Some(repo), args);
        git(&["init", "-q"])?;
        git(&["config", "user.name", "Test"])?;
        git(&["config", "user.email", "test@example.com"])?;
        std::fs::write(repo.join("tracked"), "base\n").map_err(|e| e.to_string())?;
        git(&["add", "tracked"])?;
        git(&["commit", "-qm", "base"])?;
        std::fs::write(repo.join("new [1].txt"), "untracked content\n")
            .map_err(|e| e.to_string())?;
        git(&["stash", "push", "-qu"])?;
        let hash = git(&["rev-parse", "refs/stash"])?;
        let detail = stash_detail(repo, hash.trim())?;
        assert_eq!(detail.files.len(), 1);
        assert_eq!(detail.files[0].path, "new [1].txt");
        let patch = file_diff(
            repo,
            detail.file_revision("new [1].txt"),
            "new [1].txt",
            DiffOptions::default(),
        )?;
        assert!(patch.contains("+untracked content"));
        assert!(
            detail
                .snapshot_files?
                .iter()
                .any(|f| f.path == "new [1].txt")
        );

        std::fs::write(repo.join("tracked"), "changed\n").map_err(|e| e.to_string())?;
        std::fs::write(repo.join("another"), "new\n").map_err(|e| e.to_string())?;
        git(&["stash", "push", "-qu"])?;
        let hash = git(&["rev-parse", "refs/stash"])?;
        let detail = stash_detail(repo, hash.trim())?;
        assert_eq!(detail.files.len(), 2);
        assert_eq!(detail.file_revision("tracked"), hash.trim());
        let patch = file_diff(
            repo,
            detail.file_revision("tracked"),
            "tracked",
            DiffOptions::default(),
        )?;
        assert!(patch.contains("+changed"));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn canonical_windows_paths_are_usable_by_git() -> Result<(), String> {
        assert_eq!(
            process_path(Path::new(r"\\?\C:\work\changes.patch"))?,
            r"C:\work\changes.patch"
        );
        assert_eq!(
            process_path(Path::new(r"\\?\UNC\server\share\changes.patch"))?,
            r"\\server\share\changes.patch"
        );
        Ok(())
    }

    fn write(dir: &Path, path: &str, data: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
        let file = dir.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(file, data)?;
        Ok(())
    }
    fn command(dir: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
        Ok(run(Some(dir), args)?)
    }
    fn init(repo: &Path) -> Result<(), Box<dyn std::error::Error>> {
        std::fs::create_dir_all(repo)?;
        command(repo, &["init", "-q"])?;
        command(repo, &["config", "user.name", "Test"])?;
        command(repo, &["config", "user.email", "test@example.invalid"])?;
        command(repo, &["config", "core.autocrlf", "false"])?;
        Ok(())
    }

    #[test]
    fn commit_file_diff_treats_the_selected_path_literally()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = PatchTemp::new()?;
        let repo = tmp.0.join("repo");
        init(&repo)?;
        write(&repo, "a[1].txt", b"old literal\n")?;
        write(&repo, "a1.txt", b"old other\n")?;
        command(&repo, &["add", "."])?;
        command(&repo, &["commit", "-qm", "base"])?;
        write(&repo, "a[1].txt", b"new literal\n")?;
        write(&repo, "a1.txt", b"new other\n")?;
        command(&repo, &["commit", "-qam", "change"])?;
        let diff = file_diff(&repo, "HEAD", "a[1].txt", DiffOptions::default())?;
        assert!(diff.contains("+new literal"));
        assert!(!diff.contains("+new other"));
        Ok(())
    }

    #[test]
    fn portable_patch_preserves_index_and_includes_binary_and_renames()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = PatchTemp::new()?;
        let source = tmp.0.join("source");
        let target = tmp.0.join("target");
        let patch = tmp.0.join("changes.patch");
        init(&source)?;
        write(&source, "both.txt", b"base\n")?;
        write(&source, "old.txt", b"rename me\n")?;
        write(&source, "ignored.txt", b"unchanged\n")?;
        command(&source, &["add", "."])?;
        command(&source, &["commit", "-qm", "base"])?;
        command(
            &tmp.0,
            &[
                "clone",
                "-c",
                "core.autocrlf=false",
                "-q",
                "source",
                "target",
            ],
        )?;
        write(&source, "both.txt", b"staged\n")?;
        command(&source, &["add", "both.txt"])?;
        write(&source, "both.txt", b"staged and unstaged\n")?;
        command(&source, &["mv", "old.txt", "new.txt"])?;
        write(&source, "new.txt", b"rename me\nchanged\n")?;
        write(&source, "binary[1].bin", &[0, 1, 2, 255, 0, 10])?;
        write(&source, "ignored.txt", b"not selected\n")?;
        let before = command(&source, &["diff", "--cached", "--binary"])?;
        let paths = ["both.txt", "old.txt", "new.txt", "binary[1].bin"].map(str::to_owned);
        create_patch(&source, &paths, &patch)?;
        assert_eq!(command(&source, &["diff", "--cached", "--binary"])?, before);
        apply_patch(&target, &patch)?;
        assert_eq!(
            std::fs::read(target.join("both.txt"))?,
            b"staged and unstaged\n"
        );
        assert_eq!(
            std::fs::read(target.join("new.txt"))?,
            b"rename me\nchanged\n"
        );
        assert!(!target.join("old.txt").exists());
        assert_eq!(
            std::fs::read(target.join("binary[1].bin"))?,
            [0, 1, 2, 255, 0, 10]
        );
        assert_eq!(std::fs::read(target.join("ignored.txt"))?, b"unchanged\n");
        assert!(command(&target, &["diff", "--cached"])?.is_empty());
        Ok(())
    }

    #[test]
    fn patch_rejects_conflicts_without_partial_application()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = PatchTemp::new()?;
        let source = tmp.0.join("source");
        let target = tmp.0.join("target");
        let patch = tmp.0.join("changes.patch");
        init(&source)?;
        write(&source, "a.txt", b"a\n")?;
        write(&source, "b.txt", b"b\n")?;
        command(&source, &["add", "."])?;
        command(&source, &["commit", "-qm", "base"])?;
        command(
            &tmp.0,
            &[
                "clone",
                "-c",
                "core.autocrlf=false",
                "-q",
                "source",
                "target",
            ],
        )?;
        write(&source, "a.txt", b"changed a\n")?;
        write(&source, "b.txt", b"changed b\n")?;
        create_patch(&source, &["a.txt".into(), "b.txt".into()], &patch)?;
        write(&target, "b.txt", b"local change\n")?;
        assert!(apply_patch(&target, &patch).is_err());
        assert_eq!(std::fs::read(target.join("a.txt"))?, b"a\n");
        assert_eq!(std::fs::read(target.join("b.txt"))?, b"local change\n");
        Ok(())
    }

    #[test]
    fn submodules_are_not_silently_exported_or_applied() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = PatchTemp::new()?;
        let repo = tmp.0.join("source");
        init(&repo)?;
        write(&repo, "file.txt", b"base\n")?;
        command(&repo, &["add", "."])?;
        command(&repo, &["commit", "-qm", "base"])?;
        let commit = command(&repo, &["rev-parse", "HEAD"])?;
        command(
            &repo,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                "160000",
                commit.trim(),
                "module",
            ],
        )?;
        command(&repo, &["commit", "-qm", "submodule"])?;
        let patch = tmp.0.join("submodule.patch");
        assert_eq!(
            create_patch(&repo, &["module".into()], &patch)
                .err()
                .as_deref(),
            Some("Patches cannot include submodules")
        );
        std::fs::write(
            &patch,
            b"diff --git a/module b/module\nindex 1234567..7654321 160000\n",
        )?;
        assert_eq!(
            apply_patch(&repo, &patch).err().as_deref(),
            Some("Patches cannot include submodules")
        );
        Ok(())
    }

    #[test]
    fn partial_stash_keeps_unselected_files_and_restores_index()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = PatchTemp::new()?;
        let repo = tmp.0.join("source");
        init(&repo)?;
        write(&repo, "tracked.txt", b"base\n")?;
        write(&repo, "other.txt", b"base\n")?;
        command(&repo, &["add", "."])?;
        command(&repo, &["commit", "-qm", "base"])?;
        write(&repo, "tracked.txt", b"staged\n")?;
        command(&repo, &["add", "tracked.txt"])?;
        write(&repo, "tracked.txt", b"working\n")?;
        write(&repo, "other.txt", b"untouched change\n")?;
        write(&repo, "new[1].txt", b"new\n")?;
        command(
            &repo,
            &[
                "stash",
                "push",
                "--include-untracked",
                "--",
                ":(literal)tracked.txt",
                ":(literal)new[1].txt",
            ],
        )?;
        assert_eq!(
            std::fs::read(repo.join("other.txt"))?,
            b"untouched change\n"
        );
        assert_eq!(std::fs::read(repo.join("tracked.txt"))?, b"base\n");
        assert!(!repo.join("new[1].txt").exists());
        assert!(!command(&repo, &["stash", "show", "--include-untracked"])?.contains("other.txt"));
        command(&repo, &["stash", "pop", "--index"])?;
        assert_eq!(
            std::fs::read(repo.join("other.txt"))?,
            b"untouched change\n"
        );
        assert_eq!(std::fs::read(repo.join("tracked.txt"))?, b"working\n");
        assert_eq!(std::fs::read(repo.join("new[1].txt"))?, b"new\n");
        assert!(command(&repo, &["diff", "--cached", "--", "tracked.txt"])?.contains("+staged"));
        Ok(())
    }

    #[test]
    fn patch_from_unborn_repository() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = PatchTemp::new()?;
        let source = tmp.0.join("source");
        let target = tmp.0.join("target");
        init(&source)?;
        init(&target)?;
        write(&source, "new.txt", b"new file\n")?;
        let patch = tmp.0.join("new.patch");
        create_patch(&source, &["new.txt".into()], &patch)?;
        apply_patch(&target, &patch)?;
        assert_eq!(std::fs::read(target.join("new.txt"))?, b"new file\n");
        assert!(command(&source, &["diff", "--cached"])?.is_empty());
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod wsl_backend_tests {
    use super::*;

    struct WslTemp {
        root: PathBuf,
        path: PathBuf,
    }
    impl Drop for WslTemp {
        fn drop(&mut self) {
            if self.path.is_absolute()
                && self.path.parent() == Some(self.root.as_path())
                && self
                    .path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("ramal-wsl-test-"))
            {
                let _ = std::fs::remove_dir_all(&self.path);
            }
        }
    }

    /// Run separately because the backend is intentionally fixed for an entire process.
    #[test]
    #[ignore = "requires a configured WSL distribution"]
    fn exercises_wsl_git_on_an_isolated_repository() -> Result<(), Box<dyn std::error::Error>> {
        use crate::settings::{RepoGitMode, RepoGitSettings};
        let distro = std::env::var("RAMAL_TEST_WSL_DISTRO")?;
        let tmp = PatchTemp::new()?;
        let repo = tmp.0.join("source repo");
        let copy = tmp.0.join("clone repo");
        let override_repo = RepoGitSettings {
            path: repo.clone(),
            mode: RepoGitMode::Wsl,
            distribution: distro.clone(),
            ssh_config: "/home/test/.ssh/work config".into(),
            ..Default::default()
        };
        let mut override_copy = override_repo.clone();
        override_copy.path = copy.clone();
        override_copy.ssh_config.clear();
        configure_backend("", "", &[override_repo.clone(), override_copy]);
        init(&repo)?;
        assert_eq!(
            run(Some(&repo), &["config", "--get", "core.sshCommand"])?.trim(),
            "ssh -F '/home/test/.ssh/work config'"
        );
        run(Some(&repo), &["config", "user.name", "Ramal Test"])?;
        run(
            Some(&repo),
            &["config", "user.email", "ramal-test@example.invalid"],
        )?;
        std::fs::write(repo.join("file.txt"), "first\n")?;
        run(Some(&repo), &["add", "--", "file.txt"]).map_err(|e| format!("add: {e}"))?;
        run(Some(&repo), &["commit", "-m", "initial"]).map_err(|e| format!("commit: {e}"))?;
        assert_eq!(
            std::fs::canonicalize(toplevel(&repo)?)?,
            std::fs::canonicalize(&repo)?
        );
        assert!(worktrees(&repo)?.iter().any(|wt| wt.current));
        std::fs::write(repo.join("file.txt"), "changed\n")?;
        assert!(!status(&repo)?.unstaged.is_empty());
        let patch = tmp.0.join("change.patch");
        create_patch(&repo, &["file.txt".into()], &patch)
            .map_err(|e| format!("create patch: {e}"))?;
        clone(&repo.to_string_lossy(), &copy, None).map_err(|e| format!("clone: {e}"))?;
        apply_patch(&copy, &patch).map_err(|e| format!("apply patch: {e}"))?;
        assert_eq!(std::fs::read_to_string(copy.join("file.txt"))?, "changed\n");

        // Exercise the same path conversion for a repository inside the Linux filesystem.
        if distro.contains(['/', '\\']) {
            return Err("invalid distribution name".into());
        }
        let root = PathBuf::from(format!(r"\\wsl.localhost\{distro}\tmp"));
        let path = root.join(format!("ramal-wsl-test-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&path)?;
        let linux_tmp = WslTemp { root, path };
        let linux_repo = linux_tmp.path.join("linux repo");
        init(&linux_repo)?;
        let native_repo = tmp.0.join("native repo");
        init(&native_repo)?;
        let native = native_repo.clone();
        let linux = linux_repo.clone();
        let local_check = std::thread::spawn(move || run(Some(&native), &["--version"]));
        let wsl_check = std::thread::spawn(move || run(Some(&linux), &["--version"]));
        let local_version = local_check
            .join()
            .map_err(|_| "native Git thread failed")??;
        let wsl_version = wsl_check.join().map_err(|_| "WSL Git thread failed")??;
        assert!(local_version.to_ascii_lowercase().contains("windows"));
        assert!(!wsl_version.to_ascii_lowercase().contains("windows"));
        run(Some(&linux_repo), &["config", "user.name", "Ramal Test"])?;
        run(
            Some(&linux_repo),
            &["config", "user.email", "ramal-test@example.invalid"],
        )?;
        std::fs::write(linux_repo.join("file.txt"), "linux\n")?;
        run(Some(&linux_repo), &["add", "--", "file.txt"])?;
        run(Some(&linux_repo), &["commit", "-m", "initial"])?;
        assert_eq!(
            std::fs::canonicalize(toplevel(&linux_repo)?)?,
            std::fs::canonicalize(&linux_repo)?
        );
        assert!(worktrees(&linux_repo)?.iter().any(|wt| wt.current));
        Ok(())
    }
}
