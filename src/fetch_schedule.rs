//! Cuándo se hace el fetch automático de cada repositorio.
//!
//! Solo la pestaña activa hace fetch periódico. Una pestaña en segundo plano espera a tomar el
//! foco; entonces hace fetch si el último ya es más viejo que el intervalo configurado. Los
//! worktrees abiertos en varias pestañas comparten remotos y referencias, así que el último fetch
//! se guarda por repositorio común (`git rev-parse --git-common-dir`) y no por pestaña.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Separación entre los fetch de un grupo de pestañas que se abre a la vez, para no saturar la red.
pub const GROUP_STAGGER: Duration = Duration::from_millis(1500);

static LAST_FETCH: LazyLock<Mutex<HashMap<PathBuf, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Último fetch conocido del repositorio común `common`, sea cual sea el worktree que lo lanzó.
pub fn last_fetch(common: &Path) -> Option<Instant> {
    LAST_FETCH
        .lock()
        .ok()
        .and_then(|map| map.get(common).copied())
}

/// Anota un fetch que acaba de empezar en el repositorio común `common`.
pub fn mark_fetch(common: &Path, at: Instant) {
    if let Ok(mut map) = LAST_FETCH.lock() {
        map.insert(common.to_path_buf(), at);
    }
}

/// Indica si toca un fetch automático: nunca hecho, o el último es más viejo que `interval`.
pub fn is_due(last: Option<Instant>, now: Instant, interval: Duration) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) > interval)
}

/// Directorio común de Git de `path`, con la ruta absoluta y canónica cuando es posible.
pub fn common_dir(path: &Path) -> PathBuf {
    match crate::git::run(Some(path), &["rev-parse", "--git-common-dir"]) {
        Ok(raw) => {
            let raw = PathBuf::from(raw.trim());
            let dir = if raw.is_absolute() {
                raw
            } else {
                path.join(raw)
            };
            std::fs::canonicalize(&dir).unwrap_or(dir)
        }
        Err(_) => path.to_path_buf(),
    }
}

/// Posiciones de los repositorios que hay que consultar, una por repositorio común y en el orden
/// recibido: varios worktrees del mismo repositorio hacen un único fetch.
pub fn group_positions(common_dirs: &[PathBuf]) -> Vec<usize> {
    let mut seen: Vec<&PathBuf> = Vec::new();
    let mut positions = Vec::new();
    for (position, dir) in common_dirs.iter().enumerate() {
        if !seen.contains(&dir) {
            seen.push(dir);
            positions.push(position);
        }
    }
    positions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_only_after_the_interval_or_when_never_fetched() {
        let now = Instant::now();
        let interval = Duration::from_secs(600);
        assert!(is_due(None, now, interval));
        assert!(!is_due(Some(now), now, interval));
        assert!(!is_due(Some(now - Duration::from_secs(600)), now, interval));
        assert!(is_due(Some(now - Duration::from_secs(601)), now, interval));
    }

    #[test]
    fn a_fetch_marked_for_one_worktree_counts_for_its_repository() {
        let dir = PathBuf::from("/nonexistent/ramal-fetch-schedule/.git");
        assert_eq!(last_fetch(&dir), None);
        let at = Instant::now();
        mark_fetch(&dir, at);
        assert_eq!(last_fetch(&dir), Some(at));
        // Another repository is not affected.
        assert_eq!(last_fetch(Path::new("/nonexistent/ramal-other/.git")), None);
    }

    #[test]
    fn a_group_fetches_each_repository_once() {
        let a = PathBuf::from("/r/a/.git");
        let b = PathBuf::from("/r/b/.git");
        assert_eq!(
            group_positions(&[a.clone(), b.clone(), a.clone(), b, a]),
            vec![0, 1]
        );
        assert!(group_positions(&[]).is_empty());
    }

    #[test]
    fn worktrees_share_one_common_directory() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!(
            "ramal-fetch-worktrees-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let repo = root.join("repo");
        let worktree = root.join("worktree");
        std::fs::create_dir_all(&repo)?;
        let run = |dir: &Path, args: &[&str]| crate::git::run(Some(dir), args);
        run(&repo, &["init", "-q"])?;
        run(
            &repo,
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ],
        )?;
        run(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "--detach",
                worktree.to_string_lossy().as_ref(),
            ],
        )?;
        let main = common_dir(&repo);
        let linked = common_dir(&worktree);
        assert_eq!(main, linked);
        assert!(main.ends_with(".git"));
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
