//! Commit messages for the commit panel and merges: the messages written in Ramal (kept per
//! repository, local and not synchronised) and the messages of the commits a merge brings.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Most recent messages kept for each repository.
pub const LIMIT: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub summary: String,
    #[serde(default)]
    pub body: String,
    /// Seconds since the Unix epoch when it was recorded.
    #[serde(default)]
    pub at: i64,
}

impl Entry {
    /// The whole message, summary first, as Git stores it.
    pub fn text(&self) -> String {
        if self.body.trim().is_empty() {
            self.summary.clone()
        } else {
            format!("{}\n\n{}", self.summary, self.body)
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    messages: Vec<Entry>,
}

/// Where a suggested message comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A commit the merge brings in from the branch.
    Branch,
    /// A message written in Ramal in this repository.
    History,
}

/// Puts `entry` first and drops any earlier copy of the same message; keeps `LIMIT` entries.
pub fn push_front(messages: &mut Vec<Entry>, entry: Entry) {
    messages.retain(|old| !(old.summary == entry.summary && old.body == entry.body));
    messages.insert(0, entry);
    messages.truncate(LIMIT);
}

/// Writes a message to the history. Empty summaries are not kept.
pub fn record(repo: &Path, summary: &str, body: &str) -> Vec<Entry> {
    let mut messages = load(repo);
    let summary = summary.trim();
    if summary.is_empty() {
        return messages;
    }
    push_front(
        &mut messages,
        Entry {
            summary: summary.to_owned(),
            body: body.trim().to_owned(),
            at: crate::git::now(),
        },
    );
    if let Ok(path) = path(repo) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&Store {
            messages: messages.clone(),
        }) {
            let _ = std::fs::write(path, bytes);
        }
    }
    messages
}

/// The messages recorded for this repository, newest first.
pub fn load(repo: &Path) -> Vec<Entry> {
    let Ok(path) = path(repo) else {
        return Vec::new();
    };
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Store>(&bytes).ok())
        .map(|store| store.messages)
        .unwrap_or_default()
        .into_iter()
        .take(LIMIT)
        .collect()
}

fn path(repo: &Path) -> Result<PathBuf, String> {
    let raw = crate::git::run(Some(repo), &["rev-parse", "--git-common-dir"])?;
    Ok(crate::git::path_from_output(repo, raw.trim())?
        .join("ramal")
        .join("commit-messages.json"))
}

/// Messages of the commits `current..branch`, newest first: what a merge would bring in.
pub fn branch_messages(repo: &Path, current: &str, branch: &str) -> Result<Vec<Entry>, String> {
    const FS: char = '\u{1f}';
    const RS: char = '\u{1e}';
    let range = format!("{current}..{branch}");
    let format = format!("--format=%s{FS}%b{RS}");
    let out = crate::git::run(Some(repo), &["log", &format, &range, "--max-count=50"])?;
    Ok(out
        .split(RS)
        .filter_map(|record| {
            let (summary, body) = record.split_once(FS)?;
            let summary = summary.trim();
            (!summary.is_empty()).then(|| Entry {
                summary: summary.to_owned(),
                body: body.trim().to_owned(),
                at: 0,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(summary: &str, body: &str) -> Entry {
        Entry {
            summary: summary.to_owned(),
            body: body.to_owned(),
            at: 0,
        }
    }

    #[test]
    fn newest_message_comes_first_without_duplicates() {
        let mut messages = vec![entry("uno", ""), entry("dos", "cuerpo")];
        push_front(&mut messages, entry("dos", "cuerpo"));
        let summaries: Vec<&str> = messages.iter().map(|m| m.summary.as_str()).collect();
        assert_eq!(summaries, ["dos", "uno"]);
    }

    #[test]
    fn same_summary_with_other_body_is_kept_apart() {
        let mut messages = vec![entry("x", "a")];
        push_front(&mut messages, entry("x", "b"));
        assert_eq!(messages.len(), 2);
    }

    #[test]
    fn history_keeps_only_the_limit() {
        let mut messages = Vec::new();
        for i in 0..(LIMIT + 5) {
            push_front(&mut messages, entry(&format!("m{i}"), ""));
        }
        assert_eq!(messages.len(), LIMIT);
        assert_eq!(messages[0].summary, format!("m{}", LIMIT + 4));
    }

    #[test]
    fn text_joins_summary_and_body_with_a_blank_line() {
        assert_eq!(entry("resumen", "").text(), "resumen");
        assert_eq!(entry("resumen", "detalle").text(), "resumen\n\ndetalle");
    }

    #[test]
    fn history_is_per_repository_and_merge_candidates_come_from_git()
    -> Result<(), Box<dyn std::error::Error>> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let repo = std::env::temp_dir().join(format!(
            "ramal-commit-messages-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&repo)?;
        let git = |args: &[&str]| crate::git::run(Some(&repo), args);
        git(&["init", "-b", "main"])?;
        git(&["config", "user.name", "Test"])?;
        git(&["config", "user.email", "test@example.invalid"])?;
        std::fs::write(repo.join("file"), "base\n")?;
        git(&["add", "file"])?;
        git(&["commit", "-m", "base"])?;
        git(&["checkout", "-b", "feature"])?;
        std::fs::write(repo.join("file"), "uno\n")?;
        git(&["commit", "-am", "uno", "-m", "cuerpo uno"])?;
        std::fs::write(repo.join("file"), "dos\n")?;
        git(&["commit", "-am", "dos"])?;

        let candidates = branch_messages(&repo, "main", "feature")?;
        let summaries: Vec<&str> = candidates.iter().map(|e| e.summary.as_str()).collect();
        assert_eq!(summaries, ["dos", "uno"]);
        assert_eq!(candidates[1].body, "cuerpo uno");

        assert!(load(&repo).is_empty());
        let recorded = record(&repo, "  Mensaje  ", "detalle");
        assert_eq!(recorded[0].summary, "Mensaje");
        assert_eq!(recorded[0].body, "detalle");
        record(&repo, "Otro", "");
        let again = record(&repo, "Mensaje", "detalle");
        assert_eq!(again.len(), 2);
        assert_eq!(again[0].summary, "Mensaje");
        assert_eq!(load(&repo), again);
        assert_eq!(record(&repo, "   ", "x").len(), 2);

        let _ = std::fs::remove_dir_all(&repo);
        Ok(())
    }
}
