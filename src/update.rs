//! Checks the Ramal GitHub repository for a newer release.

use std::time::Duration;

/// This build's version.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/jmmanzano/ramal/releases/latest";
/// Seconds between two checks.
pub const INTERVAL: i64 = 12 * 3600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    pub url: String,
}

/// The latest published release.
pub fn latest() -> Result<Release, String> {
    let body = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent("ramal")
        .build()
        .get(LATEST)
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    release_from_json(&body)
}

fn release_from_json(body: &str) -> Result<Release, String> {
    #[derive(serde::Deserialize)]
    struct ReleaseMetadata {
        tag_name: String,
        html_url: String,
    }
    let release: ReleaseMetadata = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let version = release
        .tag_name
        .strip_prefix("release/")
        .unwrap_or(&release.tag_name)
        .trim_start_matches('v');
    if version.is_empty() || !version.as_bytes()[0].is_ascii_digit() {
        return Err("release tag does not contain a version".to_owned());
    }
    Ok(Release {
        version: version.to_owned(),
        url: release.html_url,
    })
}

/// Whether version `a` comes after `b` (`1.10.0` > `1.9.2`; pre-release suffixes are ignored).
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_release_metadata() {
        assert_eq!(
            release_from_json(
                r#"{"tag_name":"v0.2.0","html_url":"https://github.com/jmmanzano/ramal/releases/tag/v0.2.0"}"#
            ),
            Ok(Release {
                version: "0.2.0".into(),
                url: "https://github.com/jmmanzano/ramal/releases/tag/v0.2.0".into()
            })
        );
        assert_eq!(
            release_from_json(
                r#"{"tag_name":"release/v1.2.3","html_url":"https://example.test/release"}"#
            )
            .map(|release| release.version),
            Ok("1.2.3".to_owned())
        );
        assert!(
            release_from_json(r#"{"tag_name":"release/","html_url":"https://example.test"}"#)
                .is_err()
        );
    }

    #[test]
    fn version_order() {
        assert!(newer("0.2.0", "0.1.0"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.1"));
        assert!(!newer("1.0.0-rc1", "1.0.0"));
    }
}
