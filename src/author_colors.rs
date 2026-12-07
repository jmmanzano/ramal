//! Repository-local colours for Git author identities.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuthorColors {
    pub enabled: bool,
    pub colors: BTreeMap<String, [u8; 3]>,
}

pub fn key(email: &str, name: &str) -> String {
    if email.trim().is_empty() {
        format!("name:{}", name.trim().to_lowercase())
    } else {
        format!("email:{}", email.trim().to_lowercase())
    }
}

pub fn load(path: &Path) -> Result<AuthorColors, String> {
    match std::fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AuthorColors::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save(path: &Path, colors: &AuthorColors) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().ok_or("Invalid settings path")?)
        .map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec_pretty(colors).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_repository_settings_round_trip() -> Result<(), serde_json::Error> {
        assert_eq!(
            key(" Person@Example.com ", "First"),
            key("person@example.com", "Other")
        );
        assert_ne!(key("", "person@example.com"), key("person@example.com", ""));
        let mut settings = AuthorColors {
            enabled: true,
            ..Default::default()
        };
        settings
            .colors
            .insert(key("person@example.com", ""), [3, 42, 250]);
        assert_eq!(
            serde_json::from_slice::<AuthorColors>(&serde_json::to_vec(&settings)?)?,
            settings
        );
        Ok(())
    }
}
