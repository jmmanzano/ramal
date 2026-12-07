//! Repository-local preference for the history presentation.
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryView {
    #[default]
    Graph,
    Branches,
}

pub fn load(path: &Path) -> Result<HistoryView, String> {
    match std::fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HistoryView::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save(path: &Path, view: HistoryView) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().ok_or("Invalid settings path")?)
        .map_err(|e| e.to_string())?;
    let data = serde_json::to_vec(&view).map_err(|e| e.to_string())?;
    std::fs::write(path, data).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_each_repository_choice() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "ramal-history-view-{}-{}",
            std::process::id(),
            crate::git::now()
        ));
        let first = dir.join("first/history-view.json");
        let second = dir.join("second/history-view.json");
        assert_eq!(load(&first)?, HistoryView::Graph);
        save(&first, HistoryView::Branches)?;
        assert_eq!(load(&first)?, HistoryView::Branches);
        assert_eq!(load(&second)?, HistoryView::Graph);
        save(&first, HistoryView::Graph)?;
        assert_eq!(load(&first)?, HistoryView::Graph);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
