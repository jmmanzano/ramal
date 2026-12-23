//! Pull requests through the forges' own command-line tools: `gh` for GitHub, `glab` for
//! GitLab and `gt` for Gitea. They hold the user's login, so ramal never stores a token.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use crate::git::Remote;

mod pr_extras;
pub use pr_extras::{
    PrComment, PrFile, comments as pr_comments, files as pr_files, reviews as pr_reviews,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forge {
    GitHub,
    GitLab,
    Gitea,
}

impl Forge {
    pub fn tool(self) -> &'static str {
        match self {
            Forge::GitHub => "gh",
            Forge::GitLab => "glab",
            Forge::Gitea => "gt",
        }
    }

    pub fn allowed(self) -> bool {
        crate::enterprise::forge_allowed(self.tool())
    }

    /// "pull request" or "merge request".
    pub fn noun(self) -> &'static str {
        match self {
            Forge::GitHub | Forge::Gitea => "pull request",
            Forge::GitLab => "merge request",
        }
    }
}

/// The forge hosting `origin` (or the first remote), from its URL.
pub fn detect(remotes: &[Remote]) -> Option<Forge> {
    let remote = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or_else(|| remotes.first())?;
    let url = remote.url.to_lowercase();
    if url.contains("github.com") || url.contains("github.") {
        Some(Forge::GitHub)
    } else if url.contains("gitlab") {
        Some(Forge::GitLab)
    } else if location(&remote.url).is_some_and(|(host, _)| host.contains("gitea")) {
        Some(Forge::Gitea)
    } else {
        None
    }
}

/// Identify custom Gitea hosts using locally configured gt accounts, without network access.
pub fn detect_with_gt(repo: &Path, remotes: &[Remote]) -> Option<Forge> {
    if let Some(forge) = detect(remotes) {
        return forge.allowed().then_some(forge);
    }
    let remote = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or_else(|| remotes.first())?;
    let (host, _) = location(&remote.url)?;
    if !Forge::Gitea.allowed() {
        return None;
    }
    let output = tool(Forge::Gitea, repo, &["auth", "status", "--json", "host"]).ok()?;
    let accounts: serde_json::Value = serde_json::from_str(&output).ok()?;
    matches_gt_host(&host, &accounts).then_some(Forge::Gitea)
}

fn matches_gt_host(host: &str, accounts: &serde_json::Value) -> bool {
    accounts.as_array().is_some_and(|accounts| {
        accounts.iter().any(|account| {
            account
                .get("host")
                .and_then(|v| v.as_str())
                .and_then(|instance| {
                    location(&format!("{}/owner/repo", instance.trim_end_matches('/')))
                })
                .is_some_and(|(configured, _)| configured.eq_ignore_ascii_case(host))
        })
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    /// The branch it proposes (head / source branch).
    pub branch: String,
    pub author: String,
    pub url: String,
    pub draft: bool,
}

#[derive(Clone, Debug)]
pub struct PrDetail {
    pub state: String,
    pub body: String,
    pub head: String,
    pub base: String,
    pub head_repo: String,
    pub head_oid: String,
    pub mergeable: String,
    pub review: String,
    pub checks: Option<(usize, usize, usize, usize)>,
}

pub fn detail(repo: &Path, forge: Forge, remote: &Remote, number: u64) -> Result<PrDetail, String> {
    let number_text = number.to_string();
    let output = match forge {
        Forge::GitHub => tool(
            forge,
            repo,
            &[
                "pr",
                "view",
                &number_text,
                "--repo",
                &github_repo(remote)?,
                "--json",
                "number,state,body,headRefName,headRefOid,baseRefName,headRepository,headRepositoryOwner,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup",
            ],
        )?,
        Forge::Gitea => tool(
            forge,
            repo,
            &[
                "pr",
                "view",
                &number_text,
                "--remote",
                &remote.name,
                "--json",
                "number,state,body,head,head_sha,base,head_repo,mergeable,review_decision,merged",
            ],
        )?,
        Forge::GitLab => return Err("Merge request details are unavailable".to_owned()),
    };
    parse_detail(forge, &output, number)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrSubmission {
    Approve,
    RequestChanges,
    Comment,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    pub fn flag(self) -> &'static str {
        match self {
            Self::Merge => "--merge",
            Self::Squash => "--squash",
            Self::Rebase => "--rebase",
        }
    }
}

fn merge_pr_args(
    forge: Forge,
    remote: &Remote,
    number: u64,
    head: &str,
    method: MergeMethod,
) -> Result<Vec<String>, String> {
    if !matches!(head.len(), 40 | 64) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(
            "The pull request head commit is unavailable. Reload the pull request.".to_owned(),
        );
    }
    let target = match forge {
        Forge::GitHub => github_repo(remote)?,
        Forge::Gitea => remote.name.clone(),
        Forge::GitLab => return Err("Merge request details are unavailable".to_owned()),
    };
    let mut args = vec![
        "pr".to_owned(),
        "merge".to_owned(),
        number.to_string(),
        if forge == Forge::GitHub {
            "--repo"
        } else {
            "--remote"
        }
        .to_owned(),
        target,
        method.flag().to_owned(),
        "--match-head-commit".to_owned(),
        head.to_owned(),
        "--delete-branch=false".to_owned(),
    ];
    if forge == Forge::Gitea {
        args.push("--yes".to_owned());
    }
    Ok(args)
}

pub fn merge_pr(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    number: u64,
    head: &str,
    method: MergeMethod,
) -> Result<String, String> {
    if !crate::git::remotes(repo)?.iter().any(|r| r == remote) {
        return Err("The remote changed. Reload the pull request before submitting.".to_owned());
    }
    let args = merge_pr_args(forge, remote, number, head, method)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    tool(forge, repo, &args)
}

/// Create from branches already published to the explicitly selected remotes.
/// The Gitea API avoids the implicit push and fork creation of `gt pr create`.
pub fn create_published_pr(
    repo: &Path,
    forge: Forge,
    source: &Remote,
    target: &Remote,
    branch: &str,
    base: &str,
    title: &str,
    body: &str,
) -> Result<String, String> {
    let remotes = crate::git::remotes(repo)?;
    if !remotes.contains(source) || !remotes.contains(target) {
        return Err("The remote changed. Reload the pull request before submitting.".to_owned());
    }
    let head = published_head(source, target, branch, base)?;
    match forge {
        Forge::GitHub => create(repo, forge, target, &head, base, title, body, false),
        Forge::Gitea => {
            let result = tool(
                forge,
                repo,
                &[
                    "api",
                    "repos/{owner}/{repo}/pulls",
                    "--remote",
                    &target.name,
                    "--method",
                    "POST",
                    "-f",
                    &format!("head={head}"),
                    "-f",
                    &format!("base={base}"),
                    "-f",
                    &format!("title={title}"),
                    "-f",
                    &format!("body={body}"),
                ],
            )?;
            Ok(serde_json::from_str::<serde_json::Value>(&result)
                .ok()
                .and_then(|v| v["html_url"].as_str().map(str::to_owned))
                .unwrap_or_default())
        }
        Forge::GitLab => Err("Merge request details are unavailable".to_owned()),
    }
}

fn published_head(
    source: &Remote,
    target: &Remote,
    branch: &str,
    base: &str,
) -> Result<String, String> {
    if branch.trim().is_empty() || base.trim().is_empty() {
        return Err("Select source and target branches.".to_owned());
    }
    let (source_host, source_path) =
        location(&source.url).ok_or_else(|| "Invalid source remote URL".to_owned())?;
    let (target_host, target_path) =
        location(&target.url).ok_or_else(|| "Invalid target remote URL".to_owned())?;
    if source_host != target_host {
        return Err("Source and target must use the same forge host.".to_owned());
    }
    if source_path.eq_ignore_ascii_case(&target_path) {
        if branch == base {
            return Err("Source and target branches must differ.".to_owned());
        }
        return Ok(branch.to_owned());
    }
    let (owner, source_repo) = source_path
        .split_once('/')
        .ok_or_else(|| "Invalid source remote URL".to_owned())?;
    let (target_owner, target_repo) = target_path
        .split_once('/')
        .ok_or_else(|| "Invalid target remote URL".to_owned())?;
    if source_repo.contains('/')
        || target_repo.contains('/')
        || !source_repo.eq_ignore_ascii_case(target_repo)
    {
        return Err("The source and target repository names must match for a fork.".to_owned());
    }
    if owner.eq_ignore_ascii_case(target_owner) {
        return Err("The source repository must be a fork of the target.".to_owned());
    }
    Ok(format!("{owner}:{branch}"))
}

/// Close a pull request without merging it or deleting either branch.
pub fn close_pr(repo: &Path, forge: Forge, remote: &Remote, number: u64) -> Result<String, String> {
    if !crate::git::remotes(repo)?.iter().any(|r| r == remote) {
        return Err("The remote changed. Reload the pull request before submitting.".to_owned());
    }
    let args = close_pr_args(forge, remote, number)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    tool(forge, repo, &args)
}

fn close_pr_args(forge: Forge, remote: &Remote, number: u64) -> Result<[String; 5], String> {
    let target = match forge {
        Forge::GitHub => github_repo(remote)?,
        Forge::Gitea => remote.name.clone(),
        Forge::GitLab => return Err("Merge request reviews are unavailable".to_owned()),
    };
    Ok([
        "pr".to_owned(),
        "close".to_owned(),
        number.to_string(),
        if forge == Forge::GitHub {
            "--repo"
        } else {
            "--remote"
        }
        .to_owned(),
        target,
    ])
}

pub fn submit_pr(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    number: u64,
    body: &str,
    action: PrSubmission,
) -> Result<String, String> {
    if !crate::git::remotes(repo)?.iter().any(|r| r == remote) {
        return Err("The remote changed. Reload the pull request before submitting.".to_owned());
    }
    if action != PrSubmission::Approve && body.trim().is_empty() {
        return Err("A comment is required.".to_owned());
    }
    let number = number.to_string();
    let target = match forge {
        Forge::GitHub => github_repo(remote)?,
        Forge::Gitea => remote.name.clone(),
        Forge::GitLab => return Err("Merge request reviews are unavailable".to_owned()),
    };
    let mut args: Vec<&str> = vec![
        "pr",
        if action == PrSubmission::Comment {
            "comment"
        } else {
            "review"
        },
    ];
    if forge == Forge::Gitea && action == PrSubmission::Comment {
        args.push("create");
    }
    args.extend([
        number.as_str(),
        if forge == Forge::GitHub {
            "--repo"
        } else {
            "--remote"
        },
        target.as_str(),
    ]);
    if action == PrSubmission::Approve {
        args.push("--approve");
    } else if action == PrSubmission::RequestChanges {
        args.push("--request-changes");
    }
    if !body.trim().is_empty() {
        args.extend(["--body", body]);
    }
    if forge == Forge::Gitea && action != PrSubmission::Comment {
        // The confirmation in the UI explicitly includes the pending review.
        args.push("--yes");
    }
    tool(forge, repo, &args)
}

pub struct PrDiff {
    pub text: String,
    pub truncated: bool,
}

pub fn pr_diff(repo: &Path, forge: Forge, remote: &Remote, number: u64) -> Result<PrDiff, String> {
    if !crate::git::remotes(repo)?.iter().any(|r| r == remote) {
        return Err("The remote changed. Reload the pull request before submitting.".to_owned());
    }
    let target = match forge {
        Forge::GitHub => github_repo(remote)?,
        Forge::Gitea => remote.name.clone(),
        Forge::GitLab => return Err("Merge request details are unavailable".to_owned()),
    };
    let args = [
        "pr",
        "diff",
        &number.to_string(),
        if forge == Forge::GitHub {
            "--repo"
        } else {
            "--remote"
        },
        &target,
        "--color",
        "never",
    ];
    if !forge.allowed() {
        return Err("This forge CLI is disabled by the enterprise policy.".into());
    }
    let mut cmd = Command::new(forge.tool());
    cmd.current_dir(repo)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_PROMPT", "1")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if forge == Forge::Gitea {
        cmd.arg("--no-input");
    }
    crate::shell_path::apply(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Diff output unavailable".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Diff error output unavailable".to_owned())?;
    let errors = std::thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        let mut stderr = stderr;
        let mut chunk = [0u8; 8192];
        while let Ok(count) = stderr.read(&mut chunk) {
            if count == 0 {
                break;
            }
            let keep = count.min(65536usize.saturating_sub(bytes.len()));
            bytes.extend_from_slice(&chunk[..keep]);
        }
        bytes
    });
    use std::io::Read;
    let mut bytes = Vec::new();
    let read = stdout.take((DIFF_LIMIT + 1) as u64).read_to_end(&mut bytes);
    let truncated = bytes.len() > DIFF_LIMIT;
    let exited = if truncated {
        child.try_wait().map_err(|e| e.to_string())?
    } else {
        None
    };
    if (truncated && exited.is_none()) || read.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let stderr = errors.join().unwrap_or_default();
    read.map_err(|e| e.to_string())?;
    if (!truncated || exited.is_some()) && !status.success() {
        return Err(String::from_utf8_lossy(&stderr).trim().to_owned());
    }
    bytes.truncate(DIFF_LIMIT);
    let mut diff = bounded_diff(&String::from_utf8_lossy(&bytes));
    diff.truncated |= truncated;
    Ok(diff)
}

const DIFF_LIMIT: usize = 2 * 1024 * 1024;

fn bounded_diff(output: &str) -> PrDiff {
    let mut end = output.len().min(DIFF_LIMIT);
    while !output.is_char_boundary(end) {
        end -= 1;
    }
    let text: String = output[..end]
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    PrDiff {
        text,
        truncated: end < output.len(),
    }
}

fn parse_detail(forge: Forge, json: &str, number: u64) -> Result<PrDetail, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if v["number"].as_u64() != Some(number) {
        return Err("Unexpected pull request number".to_owned());
    }
    let field = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
    let gh = forge == Forge::GitHub;
    let mergeable = if gh {
        field("mergeable")
    } else {
        match v["mergeable"].as_bool() {
            Some(true) => "MERGEABLE".to_owned(),
            Some(false) => "NOT_MERGEABLE".to_owned(),
            None => field("mergeable"),
        }
    };
    let checks = if gh {
        v["statusCheckRollup"].as_array().map(|items| {
            let (mut passed, mut failed, mut pending, mut neutral) = (0, 0, 0, 0);
            for item in items {
                let status = item["conclusion"]
                    .as_str()
                    .or_else(|| item["state"].as_str())
                    .unwrap_or_default();
                match status {
                    "SUCCESS" => passed += 1,
                    "NEUTRAL" | "SKIPPED" => neutral += 1,
                    "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED"
                    | "STARTUP_FAILURE" => failed += 1,
                    _ => pending += 1,
                }
            }
            (passed, failed, pending, neutral)
        })
    } else {
        None
    };
    let mut state = field("state");
    if !gh && v["merged"].as_bool() == Some(true) {
        state = "MERGED".to_owned();
    }
    let head_repo = if gh {
        v["headRepository"]["nameWithOwner"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| {
                let owner = v["headRepositoryOwner"]["login"].as_str()?;
                let name = v["headRepository"]["name"].as_str()?;
                Some(format!("{owner}/{name}"))
            })
            .unwrap_or_default()
    } else {
        field("head_repo")
    };
    Ok(PrDetail {
        state,
        body: field("body"),
        head: field(if gh { "headRefName" } else { "head" }),
        base: field(if gh { "baseRefName" } else { "base" }),
        head_repo,
        head_oid: field(if gh { "headRefOid" } else { "head_sha" }),
        mergeable,
        review: field(if gh {
            "reviewDecision"
        } else {
            "review_decision"
        }),
        checks,
    })
}

fn tool(forge: Forge, repo: &Path, args: &[&str]) -> Result<String, String> {
    if !forge.allowed() {
        return Err("This forge CLI is disabled by the enterprise policy.".into());
    }
    let mut cmd = Command::new(forge.tool());
    cmd.current_dir(repo).args(args);
    cmd.env("GH_PROMPT_DISABLED", "1").env("NO_PROMPT", "1");
    if forge == Forge::Gitea {
        cmd.arg("--no-input");
    }
    crate::shell_path::apply(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|_| {
        format!(
            "{} isn't installed: ramal uses it for {}s",
            forge.tool(),
            forge.noun()
        )
    })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

fn github_repo(remote: &Remote) -> Result<String, String> {
    let (host, path) =
        location(&remote.url).ok_or_else(|| "Invalid GitHub remote URL".to_owned())?;
    Ok(format!("{host}/{path}"))
}

pub fn list(repo: &Path, forge: Forge, remote: &Remote) -> Result<Vec<PullRequest>, String> {
    let github_target = if forge == Forge::GitHub {
        Some(github_repo(remote)?)
    } else {
        None
    };
    let out = match forge {
        Forge::GitHub => tool(
            forge,
            repo,
            &[
                "pr",
                "list",
                "--repo",
                github_target.as_deref().unwrap_or_default(),
                "--state",
                "open",
                "--limit",
                "100",
                "--json",
                "number,title,headRefName,author,url,isDraft",
            ],
        )?,
        Forge::GitLab => tool(forge, repo, &["mr", "list", "--output", "json"])?,
        Forge::Gitea => tool(
            forge,
            repo,
            &[
                "pr",
                "list",
                "--remote",
                &remote.name,
                "--state",
                "open",
                "--limit",
                "100",
                "--json",
                "number,title,head,author,url,draft",
            ],
        )?,
    };
    parse(forge, &out)
}

fn parse(forge: Forge, json: &str) -> Result<Vec<PullRequest>, String> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("unexpected {} output: {e}", forge.tool()))?;
    let items = value.as_array().cloned().unwrap_or_default();
    let s = |v: &serde_json::Value, path: &[&str]| -> String {
        let mut cur = v;
        for key in path {
            match cur.get(*key) {
                Some(next) => cur = next,
                None => return String::new(),
            }
        }
        cur.as_str().map(str::to_owned).unwrap_or_default()
    };
    Ok(items
        .iter()
        .map(|item| match forge {
            Forge::GitHub => PullRequest {
                number: item.get("number").and_then(|n| n.as_u64()).unwrap_or(0),
                title: s(item, &["title"]),
                branch: s(item, &["headRefName"]),
                author: s(item, &["author", "login"]),
                url: s(item, &["url"]),
                draft: item
                    .get("isDraft")
                    .and_then(|d| d.as_bool())
                    .unwrap_or(false),
            },
            Forge::Gitea => PullRequest {
                number: item.get("number").and_then(|n| n.as_u64()).unwrap_or(0),
                title: s(item, &["title"]),
                branch: s(item, &["head"]),
                author: s(item, &["author"]),
                url: s(item, &["url"]),
                draft: item.get("draft").and_then(|d| d.as_bool()).unwrap_or(false),
            },
            Forge::GitLab => PullRequest {
                number: item.get("iid").and_then(|n| n.as_u64()).unwrap_or(0),
                title: s(item, &["title"]),
                branch: s(item, &["source_branch"]),
                author: s(item, &["author", "username"]),
                url: s(item, &["web_url"]),
                draft: item.get("draft").and_then(|d| d.as_bool()).unwrap_or(false),
            },
        })
        .collect())
}

/// Opens a pull request from `branch` into `base`; returns what the tool printed (its URL).
pub fn create(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    branch: &str,
    base: &str,
    title: &str,
    body: &str,
    draft: bool,
) -> Result<String, String> {
    let github_target = if forge == Forge::GitHub {
        Some(github_repo(remote)?)
    } else {
        None
    };
    let mut args: Vec<&str> = match forge {
        Forge::GitHub => vec![
            "pr",
            "create",
            "--repo",
            github_target.as_deref().unwrap_or_default(),
            "--head",
            branch,
            "--base",
            base,
            "--title",
            title,
            "--body",
            body,
        ],
        Forge::Gitea => vec![
            "pr",
            "create",
            "--remote",
            &remote.name,
            "--head",
            branch,
            "--base",
            base,
            "--title",
            title,
            "--body",
            body,
        ],
        Forge::GitLab => vec![
            "mr",
            "create",
            "--source-branch",
            branch,
            "--target-branch",
            base,
            "--title",
            title,
            "--description",
            body,
            "--yes",
        ],
    };
    if draft {
        args.push("--draft");
    }
    tool(forge, repo, &args).map(|out| out.trim().to_owned())
}

/// The web host and `owner/repo` path of a remote URL: `https://host/owner/repo.git`,
/// `git@host:owner/repo.git` or `ssh://git@host[:port]/owner/repo`.
pub fn location(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => {
            let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
            let (host, path) = rest.split_once('/')?;
            (host.split(':').next().unwrap_or(host), path)
        }
        None => {
            let rest = url.rsplit_once('@').map_or(url, |(_, r)| r);
            rest.split_once(':')?
        }
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    (!host.is_empty() && path.contains('/')).then(|| (host.to_lowercase(), path.to_owned()))
}

/// GitHub accounts' avatars by commit email, from the repository's latest commits (the API ties
/// each commit to the account its email belongs to). Through `gh` when it's installed (private
/// repositories, higher limits), else GitHub's public API.
pub fn github_avatars(repo: &Path, host: &str, path: &str) -> HashMap<String, String> {
    let endpoint = format!("repos/{path}/commits?per_page=100");
    let mut args = vec!["api", endpoint.as_str()];
    if host != "github.com" {
        args.extend(["--hostname", host]);
    }
    let json = tool(Forge::GitHub, repo, &args).or_else(|e| {
        if host != "github.com" {
            return Err(e);
        }
        ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent("ramal")
            .build()
            .get(&format!("https://api.github.com/{endpoint}"))
            .call()
            .map_err(|e| e.to_string())?
            .into_string()
            .map_err(|e| e.to_string())
    });
    json.map(|j| parse_github_avatars(&j)).unwrap_or_default()
}

fn parse_github_avatars(json: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str(json) else {
        return out;
    };
    for item in &items {
        for (who, account) in [("author", "author"), ("committer", "committer")] {
            let email = item
                .pointer(&format!("/commit/{who}/email"))
                .and_then(|e| e.as_str());
            let avatar = item
                .pointer(&format!("/{account}/avatar_url"))
                .and_then(|a| a.as_str());
            if let (Some(email), Some(avatar)) = (email, avatar) {
                out.entry(email.trim().to_lowercase())
                    .or_insert_with(|| avatar.to_owned());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_pins_head_and_never_requests_branch_deletion() {
        let remote = Remote {
            name: "upstream".into(),
            url: "git@github.com:owner/project.git".into(),
        };
        let sha = "a".repeat(40);
        for forge in [Forge::GitHub, Forge::Gitea] {
            for method in [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase] {
                let args = merge_pr_args(forge, &remote, 42, &sha, method).unwrap_or_default();
                assert!(args.contains(&method.flag().to_owned()));
                assert!(args.contains(&"--delete-branch=false".to_owned()));
                assert!(
                    args.windows(2)
                        .any(|w| w[0] == "--match-head-commit" && w[1] == sha)
                );
                assert!(!args.contains(&"--admin".to_owned()));
                assert!(!args.contains(&"--auto".to_owned()));
            }
        }
        assert!(merge_pr_args(Forge::GitHub, &remote, 42, "", MergeMethod::Merge).is_err());
    }

    #[test]
    fn published_pr_uses_explicit_fork_identity() {
        let remote = |name: &str, url: &str| Remote {
            name: name.into(),
            url: url.into(),
        };
        let target = remote("upstream", "https://github.com/team/project.git");
        let fork = remote("fork", "git@github.com:alice/project.git");
        assert_eq!(
            published_head(&fork, &target, "feature/a", "main").as_deref(),
            Ok("alice:feature/a")
        );
        assert_eq!(
            published_head(&target, &target, "feature/a", "main").as_deref(),
            Ok("feature/a")
        );
        assert!(published_head(&target, &target, "main", "main").is_err());
        assert!(
            published_head(
                &remote("other", "https://github.com/alice/other"),
                &target,
                "x",
                "main"
            )
            .is_err()
        );
        assert!(
            published_head(
                &remote("other", "https://example.org/alice/project"),
                &target,
                "x",
                "main"
            )
            .is_err()
        );
    }

    #[test]
    fn closing_a_pr_preserves_branches_and_targets_the_selected_remote() {
        let remote = Remote {
            name: "upstream".into(),
            url: "git@github.com:owner/project.git".into(),
        };
        assert_eq!(
            close_pr_args(Forge::GitHub, &remote, 42).ok(),
            Some(["pr", "close", "42", "--repo", "github.com/owner/project"].map(str::to_owned))
        );
        assert_eq!(
            close_pr_args(Forge::Gitea, &remote, 42).ok(),
            Some(["pr", "close", "42", "--remote", "upstream"].map(str::to_owned))
        );
        assert!(close_pr_args(Forge::GitLab, &remote, 42).is_err());
    }

    #[test]
    fn diff_display_respects_utf8_boundaries_and_removes_controls() {
        let short = bounded_diff("a\u{1b}b\n");
        assert_eq!(short.text, "ab\n");
        assert!(!short.truncated);
        let long = format!("{}é", "x".repeat(DIFF_LIMIT - 1));
        let diff = bounded_diff(&long);
        assert!(diff.truncated);
        assert_eq!(diff.text.len(), DIFF_LIMIT - 1);
    }

    #[test]
    fn pull_request_details_preserve_fork_identity_and_checks() -> Result<(), String> {
        let detail = parse_detail(
            Forge::GitHub,
            r#"{"number":42,"state":"OPEN","headRefName":"fix","baseRefName":"main","headRepository":{"name":"fork"},"headRepositoryOwner":{"login":"alice"},"mergeable":"CONFLICTING","reviewDecision":"REVIEW_REQUIRED","statusCheckRollup":[{"conclusion":"SUCCESS"},{"state":"FAILURE"},{"status":"IN_PROGRESS","conclusion":null}]}"#,
            42,
        )?;
        assert_eq!(detail.head_repo, "alice/fork");
        assert_eq!(detail.base, "main");
        assert_eq!(detail.mergeable, "CONFLICTING");
        assert_eq!(detail.checks, Some((1, 1, 1, 0)));
        assert!(parse_detail(Forge::GitHub, r#"{"number":43}"#, 42).is_err());
        Ok(())
    }

    #[test]
    fn gitea_detail_handles_merged_and_unknown_fields() -> Result<(), String> {
        let detail = parse_detail(
            Forge::Gitea,
            r#"{"number":3,"state":"closed","merged":true,"head":"fix","base":"main","mergeable":false}"#,
            3,
        )?;
        assert_eq!(detail.state, "MERGED");
        assert_eq!(detail.mergeable, "NOT_MERGEABLE");
        assert!(detail.head_repo.is_empty());
        assert!(detail.checks.is_none());
        Ok(())
    }

    #[test]
    fn remote_locations() {
        let gh = Some(("github.com".to_owned(), "owner/repo".to_owned()));
        assert_eq!(location("https://github.com/owner/repo.git"), gh);
        assert_eq!(location("https://user@github.com/owner/repo/"), gh);
        assert_eq!(location("git@github.com:owner/repo.git"), gh);
        assert_eq!(location("ssh://git@github.com:22/owner/repo"), gh);
        assert_eq!(
            location("https://gitlab.example.org/group/sub/proj.git"),
            Some(("gitlab.example.org".to_owned(), "group/sub/proj".to_owned()))
        );
        assert_eq!(location("/srv/git/repo.git"), None);
    }

    #[test]
    fn github_avatars_by_email() {
        let json = r#"[
            {"commit": {"author": {"email": "Ann@x.org"}, "committer": {"email": "noreply@github.com"}},
             "author": {"avatar_url": "https://a/1?v=4"}, "committer": {"avatar_url": "https://a/web?v=4"}},
            {"commit": {"author": {"email": "nobody@x.org"}, "committer": {"email": "nobody@x.org"}},
             "author": null, "committer": null}
        ]"#;
        let m = parse_github_avatars(json);
        assert_eq!(
            m.get("ann@x.org").map(String::as_str),
            Some("https://a/1?v=4")
        );
        assert!(m.contains_key("noreply@github.com"));
        assert!(!m.contains_key("nobody@x.org"));
    }

    #[test]
    fn detects_forge_from_origin() {
        let r = |name: &str, url: &str| Remote {
            name: name.into(),
            url: url.into(),
        };
        assert_eq!(
            detect(&[r("origin", "git@github.com:a/b.git")]),
            Some(Forge::GitHub)
        );
        assert_eq!(
            detect(&[
                r("up", "https://github.com/x/y"),
                r("origin", "https://gitlab.com/a/b")
            ]),
            Some(Forge::GitLab)
        );
        assert_eq!(
            detect(&[r("origin", "https://gitea.example.org/a/b")]),
            Some(Forge::Gitea)
        );
        assert_eq!(
            detect(&[r("origin", "https://example.org/gitea/project")]),
            None
        );
        assert_eq!(detect(&[r("origin", "C:/repos/bare.git")]), None);
    }

    #[test]
    fn github_target_uses_the_selected_remote() {
        let origin = Remote {
            name: "origin".into(),
            url: "git@github.com:owner/project.git".into(),
        };
        assert_eq!(
            github_repo(&origin).as_deref(),
            Ok("github.com/owner/project")
        );
        let enterprise = Remote {
            name: "upstream".into(),
            url: "https://github.example.org/team/project.git".into(),
        };
        assert_eq!(
            github_repo(&enterprise).as_deref(),
            Ok("github.example.org/team/project")
        );
        let invalid = Remote {
            name: "origin".into(),
            url: "/srv/repo.git".into(),
        };
        assert!(github_repo(&invalid).is_err());
    }

    #[test]
    fn detects_configured_gt_hosts() {
        let accounts = serde_json::json!([{ "host": "https://git.example.org:3000" }]);
        assert!(matches_gt_host("git.example.org", &accounts));
        assert!(!matches_gt_host("other.example.org", &accounts));
        assert!(!matches_gt_host("example.org", &accounts));
    }

    #[test]
    fn parses_both_forges() {
        let gh = r#"[{"number":7,"title":"Fix","headRefName":"fix/x","author":{"login":"ana"},"url":"https://g/7","isDraft":true}]"#;
        let prs = parse(Forge::GitHub, gh).unwrap_or_default();
        assert_eq!(prs.len(), 1);
        assert_eq!(
            (prs[0].number, prs[0].branch.as_str(), prs[0].draft),
            (7, "fix/x", true)
        );
        let gt = r#"[{"number":9,"title":"Fix","head":"fix/x","author":"ana","url":"https://g/9","draft":true}]"#;
        let prs = parse(Forge::Gitea, gt).unwrap_or_default();
        assert_eq!(
            (
                prs[0].number,
                prs[0].branch.as_str(),
                prs[0].author.as_str(),
                prs[0].draft
            ),
            (9, "fix/x", "ana", true)
        );
        let gl = r#"[{"iid":3,"title":"Add","source_branch":"feat","author":{"username":"bo"},"web_url":"u","draft":false}]"#;
        let mrs = parse(Forge::GitLab, gl).unwrap_or_default();
        assert_eq!((mrs[0].number, mrs[0].author.as_str()), (3, "bo"));
    }
}
