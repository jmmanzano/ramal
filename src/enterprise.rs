//! Machine policy for commit message generation. Repository settings cannot grant access.
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use url::{Host, Url};

const MAX_POLICY: u64 = 64 * 1024;
const INVALID_POLICY: &str = "The enterprise policy is invalid or unreadable.";
const NO_PROFILE: &str = "The repository remotes do not belong to one authorised company.";
const WRONG_IDENTITY: &str = "Use an authorised Git email for this company before generating.";
const NO_SESSION: &str = "Sign in through your company's AI gateway to generate a message.";

#[derive(Clone, Debug)]
pub(crate) enum Mode {
    Personal,
    Managed(Vec<String>),
    Blocked,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    version: u32,
    companies: Vec<Company>,
    #[serde(default)]
    permissions: Permissions,
    #[serde(default)]
    branch_names: Option<Vec<String>>,
}

/// Omitted permissions retain the behavior of existing version 1 policies.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Permissions {
    pub avatars: bool,
    pub updates: bool,
    pub background_fetch: bool,
    pub pull_requests: bool,
    pub clone_credentials: bool,
    pub personal_ai: bool,
    pub enterprise_ai: bool,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            avatars: false,
            updates: false,
            background_fetch: false,
            pull_requests: false,
            clone_credentials: false,
            personal_ai: false,
            enterprise_ai: true,
        }
    }
}

impl Permissions {
    fn personal() -> Self {
        Self {
            avatars: true,
            updates: true,
            background_fetch: true,
            pull_requests: true,
            clone_credentials: true,
            personal_ai: true,
            enterprise_ai: false,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Company {
    id: String,
    name: String,
    git_emails: Vec<String>,
    #[serde(default)]
    ai_emails: Option<Vec<String>>,
    repositories: Vec<String>,
    provider: Option<Provider>,
    #[serde(alias = "ollama_url")]
    url: Option<String>,
    gateway: Option<String>,
    model: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Ollama,
    Codex,
    Copilot,
    Gateway,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Ollama(Url),
    Codex,
    Copilot,
    Gateway(Url),
}

impl Destination {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Ollama(_) => "Ollama",
            Self::Codex => "Codex CLI",
            Self::Copilot => "GitHub Copilot CLI",
            Self::Gateway(_) => "Company gateway",
        }
    }

    pub(crate) fn endpoint(&self) -> Option<&Url> {
        match self {
            Self::Ollama(url) | Self::Gateway(url) => Some(url),
            Self::Codex | Self::Copilot => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub id: String,
    pub company: String,
    pub destination: Destination,
    pub model: Option<String>,
    pub ai_emails: Option<Vec<String>>,
}

#[derive(PartialEq, Eq)]
struct Repository {
    scheme: String,
    host: String,
    port: u16,
    username: String,
    path: String,
}

impl Repository {
    fn parse(value: &str) -> Option<Self> {
        if value
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
            || value.contains(['%', '\\'])
            || value
                .split(['/', ':'])
                .any(|segment| matches!(segment, "." | ".."))
        {
            return None;
        }
        let url = if value.contains("://") {
            Url::parse(value).ok()?
        } else {
            let (authority, path) = value.split_once(':')?;
            if !authority.contains('@') || path.starts_with('/') {
                return None;
            }
            Url::parse(&format!("ssh://{authority}/{path}")).ok()?
        };
        let scheme = url.scheme();
        let host = match url.host()? {
            Host::Domain(host) => host.to_ascii_lowercase(),
            _ => return None,
        };
        let port = match scheme {
            "https" if url.username().is_empty() => url.port().unwrap_or(443),
            "ssh" => url.port().unwrap_or(22),
            _ => return None,
        };
        if url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
            return None;
        }
        let path = url.path().strip_prefix('/')?.trim_end_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        if path.split('/').any(|part| {
            part.is_empty()
                || matches!(part, "." | "..")
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        }) {
            return None;
        }
        Some(Self {
            scheme: scheme.into(),
            host,
            port,
            username: url.username().into(),
            path: path.into(),
        })
    }

    fn matches(&self, rule: &str) -> bool {
        let (rule, subtree) = rule.strip_suffix("/*").map_or((rule, false), |r| (r, true));
        let Some(rule) = Self::parse(rule) else {
            return false;
        };
        if self.scheme != rule.scheme
            || self.host != rule.host
            || self.port != rule.port
            || self.username != rule.username
        {
            return false;
        }
        if subtree {
            self.path
                .strip_prefix(&rule.path)
                .is_some_and(|suffix| suffix.starts_with('/'))
        } else {
            self.path == rule.path
        }
    }
}

fn service_url(value: &str, allow_loopback_http: bool) -> Option<Url> {
    let mut url = Url::parse(value).ok()?;
    if allow_loopback_http && url.scheme() == "http" && url.host_str() == Some("localhost") {
        // Keep loopback HTTP local even if the machine's name resolution is customised.
        url.set_host(Some("127.0.0.1")).ok()?;
    }
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    ((url.scheme() == "https" || (allow_loopback_http && loopback && url.scheme() == "http"))
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

impl Company {
    fn effective_model(&self) -> Option<String> {
        self.model.as_ref().map(|model| {
            let trimmed = model.trim();
            // Codex displays OpenAI model slugs with capital letters in the picker.
            // Keep other providers and custom identifiers unchanged.
            if matches!(self.provider, Some(Provider::Codex))
                && trimmed
                    .get(..4)
                    .is_some_and(|p| p.eq_ignore_ascii_case("gpt-"))
                && trimmed
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
            {
                trimmed.to_ascii_lowercase()
            } else {
                trimmed.to_owned()
            }
        })
    }

    fn destination(&self) -> Option<Destination> {
        if self.model.as_deref().is_some_and(|model| {
            model.trim().is_empty()
                || model.trim_start().starts_with('-')
                || model.chars().any(char::is_control)
        }) {
            return None;
        }
        // Existing policies used a gateway without an explicit provider.
        let provider = self
            .provider
            .or(self.gateway.as_ref().map(|_| Provider::Gateway))?;
        match provider {
            Provider::Codex if self.url.is_none() && self.gateway.is_none() => {
                Some(Destination::Codex)
            }
            Provider::Copilot if self.url.is_none() && self.gateway.is_none() => {
                Some(Destination::Copilot)
            }
            Provider::Ollama if self.gateway.is_none() && self.model.is_some() => {
                let mut url = service_url(
                    self.url.as_deref().unwrap_or("http://127.0.0.1:11434"),
                    true,
                )?;
                url.path_segments_mut()
                    .ok()?
                    .pop_if_empty()
                    .extend(["api", "generate"]);
                Some(Destination::Ollama(url))
            }
            Provider::Gateway if self.url.is_none() && self.model.is_some() => Some(
                Destination::Gateway(service_url(self.gateway.as_deref()?, false)?),
            ),
            _ => None,
        }
    }
}

fn machine_path() -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(r"C:\ProgramData\Ramal\enterprise.json");
    #[cfg(not(windows))]
    PathBuf::from("/etc/ramal/enterprise.json")
}

fn user_path() -> Option<PathBuf> {
    eframe::storage_dir("ramal").map(|dir| dir.join("enterprise.json"))
}

/// A machine policy takes precedence when present. The ordinary application may
/// otherwise use an explicitly imported user policy.
pub(crate) fn machine_policy_present() -> bool {
    !matches!(std::fs::symlink_metadata(machine_path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

pub(crate) fn path() -> PathBuf {
    if machine_policy_present() {
        machine_path()
    } else {
        user_path().unwrap_or_else(machine_path)
    }
}

fn load(path: &Path) -> Result<Option<Policy>, &'static str> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(INVALID_POLICY),
    };
    if !metadata.is_file() || metadata.len() > MAX_POLICY {
        return Err(INVALID_POLICY);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if path == machine_path() && (metadata.uid() != 0 || metadata.mode() & 0o022 != 0) {
            return Err(INVALID_POLICY);
        }
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_POLICY + 1).read_to_end(&mut bytes))
        .map_err(|_| INVALID_POLICY)?;
    if bytes.len() as u64 > MAX_POLICY {
        return Err(INVALID_POLICY);
    }
    Ok(Some(parse_policy(&bytes)?))
}

fn parse_policy(bytes: &[u8]) -> Result<Policy, &'static str> {
    if bytes.len() as u64 > MAX_POLICY {
        return Err(INVALID_POLICY);
    }
    let policy: Policy = serde_json::from_slice(bytes).map_err(|_| INVALID_POLICY)?;
    let mut ids = std::collections::HashSet::new();
    if policy.version != 1
        || policy.branch_names.as_ref().is_some_and(|rules| {
            rules
                .iter()
                .any(|rule| !crate::branch_names::valid_rule(rule))
        })
        || policy.companies.iter().any(|company| {
            company.id.is_empty()
                || !company
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(&company.id)
                || company.name.trim().is_empty()
                || company.destination().is_none()
                || company.git_emails.is_empty()
                || company.git_emails.iter().any(|email| {
                    !email.contains('@')
                        || email
                            .bytes()
                            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
                })
                || company.ai_emails.as_ref().is_some_and(|emails| {
                    !matches!(company.provider, Some(Provider::Codex))
                        || emails.is_empty()
                        || emails.iter().any(|email| {
                            !email.contains('@')
                                || email
                                    .bytes()
                                    .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
                        })
                })
                || company.repositories.is_empty()
                || company.repositories.iter().any(|rule| {
                    Repository::parse(rule.strip_suffix("/*").unwrap_or(rule)).is_none()
                })
        })
    {
        return Err(INVALID_POLICY);
    }
    Ok(policy)
}

pub(crate) fn import_user_policy(source: &Path) -> Result<(), String> {
    if machine_policy_present() {
        return Err("A machine enterprise policy is installed.".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(source)
        .and_then(|file| file.take(MAX_POLICY + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    parse_policy(&bytes)?;
    let target = user_path().ok_or("Could not find the application data directory.")?;
    let parent = target.parent().ok_or(INVALID_POLICY)?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = parent.join(format!("enterprise-import-{}.tmp", std::process::id()));
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| std::fs::rename(&temp, &target));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(|e| e.to_string())
}

pub(crate) fn remove_user_policy() -> Result<(), String> {
    if machine_policy_present() {
        return Err("A machine enterprise policy is installed.".into());
    }
    let target = user_path().ok_or("Could not find the application data directory.")?;
    match std::fs::remove_file(target) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn initialize(ctx: &egui::Context) {
    let (mode, permissions, names) = match load(&path()) {
        Ok(None) => (Mode::Personal, Permissions::personal(), None),
        Ok(Some(policy)) => (
            Mode::Managed(policy.companies.into_iter().map(|c| c.name).collect()),
            policy.permissions,
            policy.branch_names,
        ),
        Err(_) => (
            Mode::Blocked,
            Permissions {
                enterprise_ai: false,
                ..Permissions::default()
            },
            None,
        ),
    };
    ctx.data_mut(|d| {
        d.insert_temp(mode_id(), mode);
        d.insert_temp(mode_id(), permissions);
        d.insert_temp(mode_id(), names);
    });
}

fn mode_id() -> egui::Id {
    egui::Id::new("ramal-machine-enterprise-policy")
}

pub(crate) fn mode(ctx: &egui::Context) -> Mode {
    ctx.data(|d| d.get_temp::<Mode>(mode_id()))
        .unwrap_or(Mode::Personal)
}

pub(crate) fn permissions(ctx: &egui::Context) -> Permissions {
    ctx.data(|d| d.get_temp::<Permissions>(mode_id()))
        .unwrap_or_else(Permissions::personal)
}

pub(crate) fn branch_names(ctx: &egui::Context) -> Option<Vec<String>> {
    ctx.data(|d| d.get_temp::<Option<Vec<String>>>(mode_id()))
        .flatten()
}

pub(crate) fn personal_ai_allowed() -> bool {
    match load(&path()) {
        Ok(None) => true,
        Ok(Some(policy)) => policy.permissions.personal_ai,
        Err(_) => false,
    }
}

impl Policy {
    fn company(
        &self,
        urls: &[String],
        author: &str,
        committer: &str,
    ) -> Result<Target, &'static str> {
        let mut selected = None;
        for value in urls {
            let remote = Repository::parse(value).ok_or(NO_PROFILE)?;
            let mut candidates = self.companies.iter().enumerate().filter(|(_, company)| {
                company.repositories.iter().any(|rule| remote.matches(rule))
            });
            let (index, _) = candidates.next().ok_or(NO_PROFILE)?;
            if candidates.next().is_some() || selected.is_some_and(|other| other != index) {
                return Err(NO_PROFILE);
            }
            selected = Some(index);
        }
        let company = &self.companies[selected.ok_or(NO_PROFILE)?];
        let allowed = |email: &str| {
            company
                .git_emails
                .iter()
                .any(|e| e.eq_ignore_ascii_case(email))
        };
        if !allowed(author) || !allowed(committer) {
            return Err(WRONG_IDENTITY);
        }
        Ok(Target {
            id: company.id.clone(),
            company: company.name.clone(),
            destination: company.destination().ok_or(INVALID_POLICY)?,
            model: company.effective_model(),
            ai_emails: company.ai_emails.clone(),
        })
    }
}

pub(crate) fn authorize(repo: &Path) -> Result<Target, String> {
    let policy = load(&path())?.ok_or(INVALID_POLICY)?;
    if !policy.permissions.enterprise_ai {
        return Err("Enterprise AI is disabled by the policy.".into());
    }
    let urls = crate::git::effective_remote_urls(repo).map_err(|_| NO_PROFILE)?;
    let author = crate::git::effective_email(repo, "GIT_AUTHOR_IDENT").ok_or(WRONG_IDENTITY)?;
    let committer =
        crate::git::effective_email(repo, "GIT_COMMITTER_IDENT").ok_or(WRONG_IDENTITY)?;
    Ok(policy.company(&urls, &author, &committer)?)
}

pub(crate) fn token(target: &Target) -> Result<String, String> {
    #[cfg(windows)]
    let data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("Ramal"));
    #[cfg(not(windows))]
    let data = eframe::storage_dir("ramal");
    let path = data
        .ok_or(NO_SESSION)?
        .join("enterprise-session")
        .join(format!("{}.token", target.id));
    let metadata = std::fs::symlink_metadata(&path).map_err(|_| NO_SESSION)?;
    if !metadata.is_file() || metadata.len() > 8192 {
        return Err(NO_SESSION.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(NO_SESSION.into());
        }
    }
    let mut value = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(8193).read_to_string(&mut value))
        .map_err(|_| NO_SESSION)?;
    let value = value.trim();
    if value.is_empty()
        || value.len() > 8192
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
    {
        return Err(NO_SESSION.into());
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn policy_permissions_and_branch_rules_are_optional_and_validated() -> Result<(), &'static str>
    {
        let legacy = parse_policy(br#"{"version":1,"companies":[]}"#)?;
        assert_eq!(legacy.permissions, Permissions::default());
        assert!(legacy.branch_names.is_none());
        let config = parse_policy(
            br#"{
            "version":1,"companies":[],
            "permissions":{"pull_requests":true,"personal_ai":true,"enterprise_ai":false},
            "branch_names":["main","feature/","fix/"]
        }"#,
        )?;
        assert!(config.permissions.pull_requests);
        assert!(config.permissions.personal_ai);
        assert!(!config.permissions.enterprise_ai);
        assert!(!config.permissions.avatars);
        assert_eq!(
            config.branch_names,
            Some(vec!["main".into(), "feature/".into(), "fix/".into()])
        );
        assert!(
            parse_policy(br#"{"version":1,"companies":[],"branch_names":["feature/*"]}"#).is_err()
        );
        assert!(
            parse_policy(br#"{"version":1,"companies":[],"permissions":{"unknown":true}}"#)
                .is_err()
        );
        Ok(())
    }

    use super::*;

    fn example_policy() -> Result<Policy, serde_json::Error> {
        serde_json::from_str(
            r#"{
            "version": 1,
            "companies": [
                {"id":"a","name":"Company A","git_emails":["dev@a.example"],
                 "repositories":["https://git.example/group/*", "ssh://git@git.example/group/*"],
                 "provider":"codex","model":"corp-a"},
                {"id":"b","name":"Company B","git_emails":["dev@b.example"],
                 "repositories":["https://git.example/other/repo.git"],
                 "provider":"copilot"}
            ]
        }"#,
        )
    }

    #[test]
    fn only_a_single_company_and_its_git_identities_can_send()
    -> Result<(), Box<dyn std::error::Error>> {
        let policy = example_policy()?;
        let a = "dev@a.example";
        let b = "dev@b.example";
        let origin = "https://git.example/group/repo.git".to_owned();
        let other_company = "https://git.example/other/repo.git".to_owned();
        assert_eq!(
            policy
                .company(
                    &[origin.clone(), "git@git.example:group/repo.git".into()],
                    a,
                    a
                )?
                .id,
            "a"
        );
        let target = policy.company(std::slice::from_ref(&other_company), b, b)?;
        assert_eq!(target.id, "b");
        assert_eq!(target.destination, Destination::Copilot);
        assert!(target.model.is_none());
        assert_eq!(
            policy
                .company(std::slice::from_ref(&origin), a, a)?
                .destination,
            Destination::Codex
        );
        assert!(policy.company(&[], a, a).is_err());
        assert!(policy.company(std::slice::from_ref(&origin), a, b).is_err());
        assert!(
            policy
                .company(&[origin.clone(), other_company], a, a)
                .is_err()
        );
        for url in [
            "https://git.example/group-extra/repo",
            "https://git.example.evil.example/group/repo",
            "https://git.example:444/group/repo",
            "git@git.example:group/../other/repo",
            "ssh://another@git.example/group/repo",
            "file:///group/repo",
        ] {
            assert!(policy.company(&[origin.clone(), url.into()], a, a).is_err());
        }
        let mut overlapping = example_policy()?;
        overlapping.companies[1]
            .repositories
            .push("https://git.example/group/repo".into());
        assert!(overlapping.company(&[origin], a, a).is_err());
        Ok(())
    }

    #[test]
    fn git_expands_fetch_and_push_destinations_before_policy_check()
    -> Result<(), Box<dyn std::error::Error>> {
        struct TestDir(PathBuf);
        impl Drop for TestDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let path = std::env::temp_dir().join(format!(
            "ramal-enterprise-test-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        std::fs::create_dir(&path)?;
        let dir = TestDir(path);
        let repo = &dir.0;
        let run = |args: &[&str]| crate::git::run(Some(repo), args);
        run(&["init", "-q"])?;
        run(&["remote", "add", "origin", "corp:group/repo.git"])?;
        run(&["config", "url.https://git.example/.insteadOf", "corp:"])?;
        run(&["config", "user.email", "dev@a.example"])?;
        run(&["config", "user.name", "Company developer"])?;
        let policy = example_policy()?;
        let urls = crate::git::effective_remote_urls(repo)?;
        assert!(
            urls.iter()
                .all(|url| url == "https://git.example/group/repo.git")
        );
        let email =
            crate::git::effective_email(repo, "GIT_AUTHOR_IDENT").ok_or("missing author")?;
        assert_eq!(policy.company(&urls, &email, &email)?.id, "a");
        run(&[
            "config",
            "--add",
            "remote.origin.pushurl",
            "https://git.example/group/repo.git",
        ])?;
        run(&[
            "config",
            "--add",
            "remote.origin.pushurl",
            "https://outside.example/repo.git",
        ])?;
        let urls = crate::git::effective_remote_urls(repo)?;
        assert!(policy.company(&urls, &email, &email).is_err());
        Ok(())
    }

    #[test]
    fn enterprise_providers_validate_destinations_and_preserve_legacy_gateways()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut policy = example_policy()?;
        let company = &mut policy.companies[0];
        company.provider = Some(Provider::Ollama);
        assert_eq!(
            company
                .destination()
                .and_then(|d| d.endpoint().cloned())
                .as_ref()
                .map(Url::as_str),
            Some("http://127.0.0.1:11434/api/generate")
        );
        company.url = Some("http://localhost:11434/ollama/".into());
        assert_eq!(
            company
                .destination()
                .and_then(|d| d.endpoint().cloned())
                .as_ref()
                .map(Url::as_str),
            Some("http://127.0.0.1:11434/ollama/api/generate")
        );
        company.url = Some("http://remote.example".into());
        assert!(company.destination().is_none());
        company.provider = Some(Provider::Copilot);
        assert!(company.destination().is_none());
        company.provider = None;
        company.url = None;
        company.gateway = Some("https://ai.company.example/api/generate".into());
        assert!(matches!(
            company.destination(),
            Some(Destination::Gateway(_))
        ));
        for invalid in [
            "http://ai.company.example/api/generate",
            "https://user:pass@ai.company.example/api/generate",
            "https://ai.company.example/api/generate?token=example",
        ] {
            company.gateway = Some(invalid.into());
            assert!(company.destination().is_none());
        }
        Ok(())
    }

    #[test]
    fn codex_uses_the_canonical_gpt_slug_without_changing_custom_models()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut policy = example_policy()?;
        policy.companies[0].model = Some(" GPT-6-Luna ".into());
        let target = policy.company(
            &["https://git.example/group/repo.git".into()],
            "dev@a.example",
            "dev@a.example",
        )?;
        assert_eq!(target.model.as_deref(), Some("gpt-6-luna"));
        policy.companies[0].model = Some("Custom/Model-A".into());
        assert_eq!(
            policy.companies[0].effective_model().as_deref(),
            Some("Custom/Model-A")
        );
        policy.companies[0].provider = Some(Provider::Copilot);
        policy.companies[0].model = Some("GPT-6-Luna".into());
        assert_eq!(
            policy.companies[0].effective_model().as_deref(),
            Some("GPT-6-Luna")
        );
        Ok(())
    }

    #[test]
    fn ai_email_rules_require_codex_and_valid_addresses() {
        let valid = br#"{"version":1,"companies":[{"id":"a","name":"A","git_emails":["dev@example.com"],"ai_emails":["ai@example.com"],"repositories":["https://git.example/group/repo"],"provider":"codex"}]}"#;
        assert!(parse_policy(valid).is_ok());
        let invalid = String::from_utf8_lossy(valid).replace("\"codex\"", "\"copilot\"");
        assert!(parse_policy(invalid.as_bytes()).is_err());
        let invalid = String::from_utf8_lossy(valid).replace("ai@example.com", "invalid");
        assert!(parse_policy(invalid.as_bytes()).is_err());
    }
}
