//! The identity Ramal commits with. The enterprise policy names the emails a company's
//! repositories may use, and the user's profiles name personal identities. Ramal passes the
//! chosen identity to Git with `-c` on each command that creates commits, so neither the
//! repository's configuration nor the global one changes. When the identity does not fit, Ramal
//! asks before committing and remembers the answer for that repository.
use crate::enterprise::{self, CompanyCommits};
use crate::git::{self, Identity};
use crate::settings::Profile;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Commands that create commits, directly or when they finish a stopped operation.
const CREATING: &[&str] = &["commit", "merge", "rebase", "cherry-pick", "revert", "pull"];

/// The answer remembered for one repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Choice {
    Company {
        name: String,
        email: String,
    },
    Personal {
        name: String,
        email: String,
    },
    /// Git's own identity, as the user confirmed.
    Git,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// A company repository with no permitted email chosen yet.
    NoEmail,
    /// A company repository with several permitted emails.
    Pick,
    /// The repository sets its own email, which the policy does not permit.
    NotPermitted,
    /// A personal repository where Git would use a company email.
    CompanyEmail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Company(String),
    Profile(String),
    NewPersonal,
    Git,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub source: Source,
    /// None keeps Git's own identity, or asks for a new personal one.
    pub identity: Option<Identity>,
    pub choice: Choice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Git's own identity applies.
    Git,
    /// Commit with this identity without asking. `personal_in_company` marks a personal
    /// identity used in a company repository, which the local audit records.
    Use {
        identity: Identity,
        personal_in_company: bool,
    },
    /// Ask before committing.
    Ask {
        reason: Reason,
        current: Identity,
        in_company: bool,
        options: Vec<Candidate>,
    },
}

/// What a decision depends on, read from the repository, the policy and the profiles.
#[derive(Clone, Debug)]
pub(crate) struct Facts {
    pub current: Identity,
    /// The repository sets `user.email` itself.
    pub local_email: bool,
    pub company: Option<CompanyCommits>,
    /// The current email belongs to a company, in a repository that is not a company's.
    pub belongs_to_company: bool,
    pub saved: Option<Choice>,
    pub profiles: Vec<Profile>,
}

fn ident(name: &str, email: &str) -> Identity {
    Identity {
        name: name.to_owned(),
        email: email.to_owned(),
        local: false,
    }
}

/// The name to commit with: the one Git uses, or else the first profile's.
fn display_name(f: &Facts) -> String {
    if f.current.name.is_empty() {
        f.profiles
            .first()
            .map(|p| p.name.clone())
            .unwrap_or_default()
    } else {
        f.current.name.clone()
    }
}

pub(crate) fn decide(f: &Facts) -> Plan {
    if f.saved == Some(Choice::Git) {
        return Plan::Git;
    }
    match &f.company {
        Some(company) => company_plan(f, company),
        None => personal_plan(f),
    }
}

fn company_plan(f: &Facts, company: &CompanyCommits) -> Plan {
    if f.local_email {
        // The repository's own email wins over the saved choice; it is respected and flagged.
        return if company.permits(&f.current.email) {
            Plan::Git
        } else {
            ask(f, Some(company), Reason::NotPermitted)
        };
    }
    match &f.saved {
        Some(Choice::Personal { name, email }) => {
            return Plan::Use {
                identity: ident(name, email),
                personal_in_company: true,
            };
        }
        Some(Choice::Company { name, email }) if company.permits(email) => {
            return Plan::Use {
                identity: ident(name, email),
                personal_in_company: false,
            };
        }
        _ => {}
    }
    if company.permits(&f.current.email) {
        return Plan::Git;
    }
    let name = display_name(f);
    let emails = company.listed();
    if let [only] = emails
        && !name.is_empty()
    {
        return Plan::Use {
            identity: ident(&name, only),
            personal_in_company: false,
        };
    }
    let reason = if emails.is_empty() {
        Reason::NoEmail
    } else {
        Reason::Pick
    };
    ask(f, Some(company), reason)
}

fn personal_plan(f: &Facts) -> Plan {
    if let Some(Choice::Personal { name, email }) = &f.saved {
        return Plan::Use {
            identity: ident(name, email),
            personal_in_company: false,
        };
    }
    if f.belongs_to_company {
        return ask(f, None, Reason::CompanyEmail);
    }
    Plan::Git
}

fn ask(f: &Facts, company: Option<&CompanyCommits>, reason: Reason) -> Plan {
    let name = display_name(f);
    let mut options = Vec::new();
    if let Some(company) = company
        && !name.is_empty()
    {
        for email in company.listed() {
            options.push(Candidate {
                source: Source::Company(company.name.clone()),
                identity: Some(ident(&name, email)),
                choice: Choice::Company {
                    name: name.clone(),
                    email: email.clone(),
                },
            });
        }
    }
    for profile in &f.profiles {
        options.push(Candidate {
            source: Source::Profile(profile.label.clone()),
            identity: Some(ident(&profile.name, &profile.email)),
            choice: Choice::Personal {
                name: profile.name.clone(),
                email: profile.email.clone(),
            },
        });
    }
    if f.profiles.is_empty() {
        options.push(Candidate {
            source: Source::NewPersonal,
            identity: None,
            choice: Choice::Personal {
                name: String::new(),
                email: String::new(),
            },
        });
    }
    options.push(Candidate {
        source: Source::Git,
        identity: None,
        choice: Choice::Git,
    });
    Plan::Ask {
        reason,
        current: f.current.clone(),
        in_company: company.is_some(),
        options,
    }
}

/// The decision for a repository, read from Git, the policy and the saved answer.
pub(crate) fn plan(repo: &Path, profiles: &[Profile]) -> Plan {
    let current = git::identity(repo);
    let local_email = git::run(Some(repo), &["config", "--local", "user.email"])
        .is_ok_and(|s| !s.trim().is_empty());
    let urls = git::effective_remote_urls(repo).unwrap_or_default();
    let company = enterprise::commit_company(&urls);
    let belongs_to_company = company.is_none() && enterprise::belongs_to_company(&current.email);
    decide(&Facts {
        current,
        local_email,
        company,
        belongs_to_company,
        saved: load_choice(repo),
        profiles: profiles.to_vec(),
    })
}

/// Whether a git command creates commits, so the identity applies to it.
pub(crate) fn creates_commits(args: &[impl AsRef<str>]) -> bool {
    let Some(first) = args.first().map(|a| a.as_ref()) else {
        return false;
    };
    CREATING.contains(&first)
        && !args
            .iter()
            .any(|a| matches!(a.as_ref(), "--abort" | "--quit"))
}

/// Identities chosen for the repositories in use, keyed by path.
static IN_USE: Mutex<Vec<(PathBuf, Identity)>> = Mutex::new(Vec::new());

/// Sets (or clears, with `None`) the identity that commands on `repo` are made with.
pub(crate) fn use_for(repo: &Path, identity: Option<&Identity>) {
    let Ok(mut all) = IN_USE.lock() else {
        return;
    };
    all.retain(|(path, _)| path != repo);
    if let Some(identity) = identity {
        all.push((repo.to_path_buf(), identity.clone()));
    }
}

/// The `-c` options that give a commit-creating command its identity.
pub(crate) fn config_args(repo: Option<&Path>, args: &[&str]) -> Vec<String> {
    let Some(repo) = repo else {
        return Vec::new();
    };
    if !creates_commits(args) {
        return Vec::new();
    }
    let Ok(all) = IN_USE.lock() else {
        return Vec::new();
    };
    let Some((_, identity)) = all.iter().find(|(path, _)| path == repo) else {
        return Vec::new();
    };
    vec![
        "-c".to_owned(),
        format!("user.name={}", identity.name),
        "-c".to_owned(),
        format!("user.email={}", identity.email),
    ]
}

/// Commits a push would send to a remote that is not a company's, and that carry a company email.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PushWarning {
    pub remote: String,
    /// One line per commit: short hash, summary and the author with the email that matched.
    pub commits: Vec<String>,
}

/// The remote a push sends to: the one named on the command line, else the branch's push
/// remote, else `remote.pushDefault`. `None` when Git would choose it and Ramal cannot tell.
fn push_remote(repo: &Path, args: &[&str]) -> Option<String> {
    if let Some(name) = args.iter().skip(1).find(|a| !a.starts_with('-')) {
        return Some((*name).to_owned());
    }
    let upstream = git::run(
        Some(repo),
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{push}",
        ],
    );
    if let Some(name) = upstream
        .ok()
        .as_deref()
        .and_then(|u| u.trim().split('/').next())
        .filter(|name| !name.is_empty())
    {
        return Some(name.to_owned());
    }
    git::run(Some(repo), &["config", "remote.pushDefault"])
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// The commits a push would send to a non-company remote that carry a company email, as author
/// or committer. Company remotes, and pushes with nothing to send, give no warning. When Git
/// chooses the destination itself, the commits no remote has yet are checked, with an empty
/// `remote` in the warning.
pub(crate) fn push_warning(repo: &Path, args: &[impl AsRef<str>]) -> Option<PushWarning> {
    let args: Vec<&str> = args.iter().map(|a| a.as_ref()).collect();
    if args.first() != Some(&"push") {
        return None;
    }
    let (remote, range) = match push_remote(repo, &args) {
        Some(name) => match git::run(
            Some(repo),
            &["remote", "get-url", "--all", "--push", "--", name.as_str()],
        ) {
            Ok(output) => {
                let urls: Vec<String> = output.lines().map(str::to_owned).collect();
                if enterprise::commit_company(&urls).is_some() {
                    return None;
                }
                let range = format!("--remotes={name}");
                (name, range)
            }
            Err(_) => {
                // Not a configured remote, such as a URL or a path: judged by its own text.
                if enterprise::commit_company(std::slice::from_ref(&name)).is_some() {
                    return None;
                }
                (name, "--remotes".to_owned())
            }
        },
        None => (String::new(), "--remotes".to_owned()),
    };
    let log = git::run(
        Some(repo),
        &[
            "log",
            "--format=%h%x1f%an%x1f%ae%x1f%cn%x1f%ce%x1f%s%x1e",
            "HEAD",
            "--not",
            range.as_str(),
        ],
    )
    .ok()?;
    let mut commits = Vec::new();
    for record in log.split('\u{1e}') {
        let fields: Vec<&str> = record.trim().split('\u{1f}').collect();
        let [hash, author, author_email, _, committer_email, subject] = fields[..] else {
            continue;
        };
        if enterprise::belongs_to_company(author_email)
            || enterprise::belongs_to_company(committer_email)
        {
            commits.push(format!("{hash} {subject} · {author} <{author_email}>"));
        }
    }
    (!commits.is_empty()).then_some(PushWarning { remote, commits })
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    choice: Option<Choice>,
}

fn store_path(repo: &Path) -> Option<PathBuf> {
    let raw = git::run(Some(repo), &["rev-parse", "--git-common-dir"]).ok()?;
    Some(
        git::path_from_output(repo, raw.trim())
            .ok()?
            .join("ramal")
            .join("commit-identity.json"),
    )
}

fn load_choice(repo: &Path) -> Option<Choice> {
    let path = store_path(repo)?;
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Store>(&bytes).ok())
        .and_then(|store| store.choice)
}

/// Remembers the user's answer for `repo`. It is shared by worktrees, like the other local data.
pub(crate) fn save_choice(repo: &Path, choice: &Choice) -> Result<(), String> {
    let path = store_path(repo)
        .ok_or_else(|| crate::i18n::tr("Could not save the identity choice").to_owned())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(&Store {
        choice: Some(choice.clone()),
    })
    .map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn company(emails: &[&str], patterns: &[&str]) -> CompanyCommits {
        CompanyCommits {
            name: "Empresa".into(),
            emails: emails.iter().map(|s| (*s).to_owned()).collect(),
            patterns: patterns.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn facts(email: &str, company: Option<CompanyCommits>) -> Facts {
        Facts {
            current: ident("Jose", email),
            local_email: false,
            company,
            belongs_to_company: false,
            saved: None,
            profiles: vec![Profile {
                label: "Personal".into(),
                name: "Jose".into(),
                email: "jose@personal.example".into(),
            }],
        }
    }

    #[test]
    fn company_repository_with_a_permitted_global_email_keeps_git() {
        let f = facts(
            "jose@empresa.example",
            Some(company(&["jose@empresa.example"], &[])),
        );
        assert_eq!(decide(&f), Plan::Git);
    }

    #[test]
    fn company_repository_with_one_permitted_email_uses_it_without_asking() {
        let f = facts(
            "jose@personal.example",
            Some(company(&["jose@empresa.example"], &[])),
        );
        assert_eq!(
            decide(&f),
            Plan::Use {
                identity: ident("Jose", "jose@empresa.example"),
                personal_in_company: false,
            }
        );
    }

    #[test]
    fn company_repository_with_several_emails_asks() {
        let f = facts(
            "jose@personal.example",
            Some(company(&["a@empresa.example", "b@empresa.example"], &[])),
        );
        let plan = decide(&f);
        assert!(matches!(
            &plan,
            Plan::Ask { reason: Reason::Pick, options, .. } if options.len() == 4
        ));
    }

    #[test]
    fn local_email_not_permitted_asks_and_is_respected_until_answered() {
        let mut f = facts(
            "jose@personal.example",
            Some(company(&["jose@empresa.example"], &[])),
        );
        f.local_email = true;
        assert!(matches!(
            decide(&f),
            Plan::Ask {
                reason: Reason::NotPermitted,
                ..
            }
        ));
    }

    #[test]
    fn saved_git_choice_keeps_git_even_when_the_email_is_not_permitted() {
        let mut f = facts(
            "jose@personal.example",
            Some(company(&["jose@empresa.example"], &[])),
        );
        f.local_email = true;
        f.saved = Some(Choice::Git);
        assert_eq!(decide(&f), Plan::Git);
    }

    #[test]
    fn personal_repository_with_a_company_global_email_asks() {
        let mut f = facts("jose@empresa.example", None);
        f.belongs_to_company = true;
        assert!(matches!(
            decide(&f),
            Plan::Ask {
                reason: Reason::CompanyEmail,
                in_company: false,
                ..
            }
        ));
    }

    #[test]
    fn personal_repository_with_a_personal_email_keeps_git() {
        let f = facts("jose@personal.example", None);
        assert_eq!(decide(&f), Plan::Git);
    }

    #[test]
    fn saved_personal_choice_in_a_company_repository_is_used_and_audited() {
        let mut f = facts(
            "jose@personal.example",
            Some(company(&["a@empresa.example", "b@empresa.example"], &[])),
        );
        f.saved = Some(Choice::Personal {
            name: "Jose".into(),
            email: "jose@personal.example".into(),
        });
        assert_eq!(
            decide(&f),
            Plan::Use {
                identity: ident("Jose", "jose@personal.example"),
                personal_in_company: true,
            }
        );
    }

    #[test]
    fn only_commit_creating_commands_get_the_identity() {
        assert!(creates_commits(&["commit", "-m", "x"]));
        assert!(creates_commits(&["rebase", "--continue"]));
        assert!(!creates_commits(&["merge", "--abort"]));
        assert!(!creates_commits(&["status"]));
    }

    #[test]
    fn config_args_follow_the_identity_in_use() {
        let repo = Path::new("/tmp/ramal-identity-test-config-args");
        use_for(repo, Some(&ident("Otra", "otra@example.invalid")));
        assert_eq!(
            config_args(Some(repo), &["commit", "-m", "x"]),
            vec![
                "-c",
                "user.name=Otra",
                "-c",
                "user.email=otra@example.invalid"
            ]
        );
        assert!(config_args(Some(repo), &["status"]).is_empty());
        use_for(repo, None);
        assert!(config_args(Some(repo), &["commit"]).is_empty());
    }

    #[test]
    fn commits_use_the_identity_in_use_without_changing_the_config() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!(
            "ramal-identity-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let repo = dir.as_path();
        git::run(Some(repo), &["init", "-q"])?;
        git::run(Some(repo), &["config", "user.name", "Base"])?;
        git::run(
            Some(repo),
            &["config", "user.email", "base@example.invalid"],
        )?;
        std::fs::write(dir.join("a.txt"), "a").map_err(|e| e.to_string())?;
        git::run(Some(repo), &["add", "-A"])?;
        use_for(repo, Some(&ident("Otra", "otra@example.invalid")));
        git::run(Some(repo), &["commit", "-qm", "x"])?;
        use_for(repo, None);
        let author = git::run(Some(repo), &["log", "-1", "--format=%an <%ae>"])?;
        let local = git::run(Some(repo), &["config", "--local", "user.email"])?;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(author.trim(), "Otra <otra@example.invalid>");
        assert_eq!(local.trim(), "base@example.invalid");
        Ok(())
    }

    fn e2e_repo(root: &Path, name: &str, remotes: &[(&str, &str)]) -> Result<PathBuf, String> {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        git::run(Some(&dir), &["init", "-q", "-b", "main"])?;
        for (remote, url) in remotes {
            git::run(Some(&dir), &["remote", "add", remote, url])?;
        }
        Ok(dir)
    }

    fn e2e_commit(repo: &Path, file: &str, message: &str) -> Result<(), String> {
        std::fs::write(repo.join(file), message).map_err(|e| e.to_string())?;
        git::run(Some(repo), &["add", "-A"])?;
        git::run(Some(repo), &["commit", "-qm", message]).map(|_| ())
    }

    fn e2e_author(repo: &Path, format: &str) -> Result<String, String> {
        Ok(
            git::run(Some(repo), &["log", "-1", &format!("--format={format}")])?
                .trim()
                .to_owned(),
        )
    }

    /// End to end, against a signed test policy. The harness in the report sets
    /// `RAMAL_E2E_DIR` (scratch folder), `RAMAL_E2E_GLOBAL` (`corp` or `personal`: which email
    /// the global Git identity has) and the policy's data directory, so the user's
    /// configuration is never read or changed. Run with `--ignored`.
    #[test]
    #[ignore = "needs the RAMAL_E2E_DIR harness described in the report"]
    fn end_to_end_with_a_signed_test_policy() -> Result<(), String> {
        let root = PathBuf::from(std::env::var("RAMAL_E2E_DIR").map_err(|e| e.to_string())?);
        let global = std::env::var("RAMAL_E2E_GLOBAL").unwrap_or_default();
        let company_url = "https://git.acme.example/group/repo.git";
        let foreign_url = "https://github.example/x/y.git";
        let corp = "jose@acme.example";
        let personal = "jose@personal.example";
        assert!(
            enterprise::commit_company(&[company_url.to_owned()]).is_some(),
            "the test policy is not loaded from {}",
            enterprise::path().display()
        );
        if global == "personal" {
            // The global identity is personal; the company repository still has a permitted email.
            let repo = e2e_repo(&root, "c", &[("origin", company_url)])?;
            let plan = plan(&repo, &[]);
            assert!(
                matches!(&plan, Plan::Use { identity, personal_in_company: false } if identity.email == corp),
                "company repo with personal global: {plan:?}"
            );
            let foreign = e2e_repo(&root, "c-foreign", &[("origin", foreign_url)])?;
            assert_eq!(plan_of(&foreign), Plan::Git);
            return Ok(());
        }
        // Global identity: the corporate email.
        let a = e2e_repo(&root, "a", &[("origin", company_url)])?;
        assert_eq!(plan_of(&a), Plan::Git, "company repo, corporate global");
        e2e_commit(&a, "a.txt", "a")?;

        let b = e2e_repo(&root, "b", &[("origin", foreign_url)])?;
        assert!(
            matches!(
                plan_of(&b),
                Plan::Ask {
                    reason: Reason::CompanyEmail,
                    in_company: false,
                    ..
                }
            ),
            "foreign repo with corporate global must ask"
        );
        save_choice(
            &b,
            &Choice::Personal {
                name: "Jose Miguel".into(),
                email: personal.into(),
            },
        )?;
        let b_plan = plan_of(&b);
        let Plan::Use { identity, .. } = &b_plan else {
            return Err(format!("saved personal choice not used: {b_plan:?}"));
        };
        use_for(&b, Some(identity));
        e2e_commit(&b, "b.txt", "b")?;
        use_for(&b, None);
        assert_eq!(
            e2e_author(&b, "%ae")?,
            personal,
            "commit in foreign repo uses personal"
        );

        let bare = root.join("public.git");
        git::run(Some(&root), &["init", "-q", "--bare", "public.git"])?;
        let bare_url = bare.to_string_lossy().into_owned();
        let d = e2e_repo(
            &root,
            "d",
            &[("origin", company_url), ("public", bare_url.as_str())],
        )?;
        e2e_commit(&d, "d.txt", "d")?;
        let w = push_warning(&d, &["push", "public", "HEAD"]);
        assert_eq!(
            w.as_ref().map(|w| w.commits.len()),
            Some(1),
            "push to public warns"
        );
        assert!(
            push_warning(&d, &["push", "origin", "HEAD"]).is_none(),
            "company remote is silent"
        );
        assert!(push_warning(&d, &["status"]).is_none());

        // Default remote: the upstream's remote decides.
        git::run(Some(&d), &["push", "-q", "-u", "public", "HEAD"])?;
        e2e_commit(&d, "e.txt", "e")?;
        let default_push = push_warning(&d, &["push"]);
        assert_eq!(
            default_push
                .as_ref()
                .map(|w| (w.remote.clone(), w.commits.len())),
            Some(("public".to_owned(), 1)),
            "default push follows the upstream remote"
        );

        // Upstream on the company remote: the same unpushed commit is no longer warned about there.
        git::run(
            Some(&d),
            &["update-ref", "refs/remotes/origin/main", "HEAD~1"],
        )?;
        git::run(Some(&d), &["branch", "-u", "origin/main"])?;
        assert!(
            push_warning(&d, &["push"]).is_none(),
            "upstream on the company remote is silent"
        );

        // First push of a new branch, no upstream and no remote named: Git would pick the remote
        // itself, so the warning covers every commit no remote has yet, with no remote named.
        let h = e2e_repo(
            &root,
            "h",
            &[("origin", company_url), ("public", bare_url.as_str())],
        )?;
        e2e_commit(&h, "h.txt", "h")?;
        let unknown = push_warning(&h, &["push"]);
        assert!(
            matches!(&unknown, Some(w) if w.remote.is_empty() && w.commits.len() == 1),
            "unknown destination still warns: {unknown:?}"
        );
        // remote.pushDefault decides when set.
        git::run(Some(&h), &["config", "remote.pushDefault", "public"])?;
        let by_default = push_warning(&h, &["push"]);
        assert_eq!(
            by_default.as_ref().map(|w| w.remote.clone()),
            Some("public".to_owned()),
            "remote.pushDefault names the destination"
        );
        git::run(Some(&h), &["config", "remote.pushDefault", "origin"])?;
        assert!(
            push_warning(&h, &["push"]).is_none(),
            "a company remote named by pushDefault is silent"
        );

        // Amend: Git keeps the original author; only the committer changes.
        let f = e2e_repo(&root, "f", &[("public", bare_url.as_str())])?;
        e2e_commit(&f, "f.txt", "f")?;
        use_for(&f, Some(&ident("Jose Miguel", personal)));
        git::run(Some(&f), &["commit", "-q", "--amend", "-m", "f2"])?;
        use_for(&f, None);
        assert_eq!(
            e2e_author(&f, "%ae")?,
            corp,
            "amend keeps the corporate author"
        );
        assert_eq!(
            e2e_author(&f, "%ce")?,
            personal,
            "amend changes the committer"
        );
        assert!(
            push_warning(&f, &["push", "public", "HEAD"]).is_some(),
            "push still warns about the corporate author after amend"
        );
        Ok(())
    }

    fn plan_of(repo: &Path) -> Plan {
        plan(repo, &[])
    }
}
