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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Company {
    id: String,
    name: String,
    git_emails: Vec<String>,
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
}

pub(crate) struct Review {
    pub target: Target,
    pub diff: String,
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

pub(crate) fn path() -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(r"C:\ProgramData\Ramal\enterprise.json");
    #[cfg(not(windows))]
    PathBuf::from("/etc/ramal/enterprise.json")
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
        if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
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
    let policy: Policy = serde_json::from_slice(&bytes).map_err(|_| INVALID_POLICY)?;
    let mut ids = std::collections::HashSet::new();
    if policy.version != 1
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
                || company.repositories.is_empty()
                || company.repositories.iter().any(|rule| {
                    Repository::parse(rule.strip_suffix("/*").unwrap_or(rule)).is_none()
                })
        })
    {
        return Err(INVALID_POLICY);
    }
    Ok(Some(policy))
}

pub(crate) fn initialize(ctx: &egui::Context) {
    let mode = match load(&path()) {
        Ok(None) => Mode::Personal,
        Ok(Some(policy)) => Mode::Managed(policy.companies.into_iter().map(|c| c.name).collect()),
        Err(_) => Mode::Blocked,
    };
    ctx.data_mut(|d| {
        d.insert_temp(mode_id(), !matches!(mode, Mode::Personal));
        d.insert_temp(mode_id(), mode);
    });
}

fn mode_id() -> egui::Id {
    egui::Id::new("ramal-machine-enterprise-policy")
}

pub(crate) fn mode(ctx: &egui::Context) -> Mode {
    ctx.data(|d| d.get_temp::<Mode>(mode_id()))
        .unwrap_or(Mode::Personal)
}

pub(crate) fn managed(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(mode_id())).unwrap_or(false)
}

pub(crate) fn personal_ai_allowed() -> bool {
    matches!(load(&path()), Ok(None))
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
            model: company.model.clone(),
        })
    }
}

pub(crate) fn authorize(repo: &Path) -> Result<Target, String> {
    let policy = load(&path())?.ok_or(INVALID_POLICY)?;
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
}
