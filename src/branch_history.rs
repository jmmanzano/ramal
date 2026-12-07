//! Local, non-synchronised visual references for branches.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BranchOrigin {
    pub target: String,
    pub observed_at: i64,
    pub kind: OriginKind,
    #[serde(default)]
    pub source_branch: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginKind {
    Detected,
    Created,
}

/// Record a branch created from the application before its Git operation is queued.
pub fn record_created(repo: &Path, name: &str, target: &str, source: Option<String>) {
    let Ok(path) = path(repo) else { return };
    let mut store: Store = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    store.branches.insert(
        name.to_owned(),
        BranchOrigin {
            target: target.to_owned(),
            observed_at: crate::git::now(),
            kind: OriginKind::Created,
            source_branch: source,
        },
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&store) {
        let _ = std::fs::write(path, bytes);
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    branches: BTreeMap<String, BranchOrigin>,
}

pub fn load(repo: &Path) -> BTreeMap<String, BranchOrigin> {
    let Ok(path) = path(repo) else {
        return BTreeMap::new();
    };
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Store>(&b).ok())
        .map_or_else(BTreeMap::new, |s| s.branches)
}

fn path(repo: &Path) -> Result<PathBuf, String> {
    let raw = crate::git::run(Some(repo), &["rev-parse", "--git-common-dir"])?;
    Ok(crate::git::path_from_output(repo, raw.trim())?
        .join("ramal")
        .join("branch-history.json"))
}

/// Preserve the first observed tip for every branch; ordinary refs remain untouched.
pub fn observe(repo: &Path, refs: &crate::git::Refs, commits: &[crate::git::Commit]) {
    let Ok(path) = path(repo) else { return };
    let mut store: Store = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let dates: BTreeMap<&str, i64> = commits.iter().map(|c| (c.hash.as_str(), c.time)).collect();
    let mut changed = false;
    for branch in &refs.local {
        if store.branches.contains_key(&branch.name) {
            continue;
        }
        let time = dates.get(branch.target.as_str()).copied().or_else(|| {
            crate::git::run(Some(repo), &["show", "-s", "--format=%at", &branch.target])
                .ok()?
                .trim()
                .parse()
                .ok()
        });
        if let Some(observed_at) = time {
            store.branches.insert(
                branch.name.clone(),
                BranchOrigin {
                    target: branch.target.clone(),
                    observed_at,
                    kind: OriginKind::Detected,
                    source_branch: None,
                },
            );
            changed = true;
        }
    }
    if changed {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&store) {
            let _ = std::fs::write(path, bytes);
        }
    }
}
