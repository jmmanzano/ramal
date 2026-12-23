//! Checks the Ramal GitHub repository for a newer release.

use std::time::Duration;

/// This build's version.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://api.github.com/repos/jmmanzano/ramal/releases";
/// Seconds between two checks.
pub const INTERVAL: i64 = 12 * 3600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Latest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    pub url: String,
}

#[derive(serde::Deserialize)]
struct ReleaseMetadata {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
}

/// Query all pages and choose the highest semantic version allowed by the channel.
pub fn latest(channel: UpdateChannel) -> Result<Release, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent("ramal")
        .build();
    let mut best = None;
    for page in 1..=20 {
        let body = agent
            .get(&format!("{RELEASES}?per_page=100&page={page}"))
            .call()
            .map_err(|e| e.to_string())?
            .into_string()
            .map_err(|e| e.to_string())?;
        let releases: Vec<ReleaseMetadata> =
            serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let count = releases.len();
        select_releases(&mut best, releases, channel);
        if count < 100 {
            return best
                .map(|(_, release)| release)
                .ok_or_else(|| "No matching release found".into());
        }
    }
    Err("Too many release pages to select an update".into())
}

fn select_releases(
    best: &mut Option<(semver::Version, Release)>,
    releases: Vec<ReleaseMetadata>,
    channel: UpdateChannel,
) {
    for entry in releases {
        if entry.draft {
            continue;
        }
        let version = entry
            .tag_name
            .strip_prefix("release/")
            .unwrap_or(&entry.tag_name)
            .trim_start_matches('v');
        let Ok(parsed) = semver::Version::parse(version) else {
            continue;
        };
        if channel == UpdateChannel::Stable && (entry.prerelease || !parsed.pre.is_empty()) {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(current, _)| parsed.cmp_precedence(current).is_gt())
        {
            *best = Some((
                parsed,
                Release {
                    version: version.to_owned(),
                    url: entry.html_url,
                },
            ));
        }
    }
}

/// Whether version `a` comes after `b`, including SemVer prerelease ordering.
pub fn newer(a: &str, b: &str) -> bool {
    if let (Ok(a), Ok(b)) = (
        semver::Version::parse(a.trim_start_matches('v')),
        semver::Version::parse(b.trim_start_matches('v')),
    ) {
        return a.cmp_precedence(&b).is_gt();
    }
    let parse = |v: &str| {
        let version = v
            .trim_start_matches('v')
            .split('+')
            .next()
            .unwrap_or_default();
        let (base, pre) = version.split_once('-').unwrap_or((version, ""));
        let parts: Vec<u64> = base.split('.').map(|n| n.parse().unwrap_or(0)).collect();
        (parts, pre.to_owned())
    };
    let ((a, pre_a), (b, pre_b)) = (parse(a), parse(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    match (pre_a.is_empty(), pre_b.is_empty()) {
        (true, false) => true,
        (false, true) | (true, true) => false,
        (false, false) => {
            let mut left = pre_a.split('.');
            let mut right = pre_b.split('.');
            loop {
                match (left.next(), right.next()) {
                    (None, None) | (None, Some(_)) => return false,
                    (Some(_), None) => return true,
                    (Some(x), Some(y)) if x == y => continue,
                    (Some(x), Some(y)) => {
                        return match (x.parse::<u64>(), y.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x > y,
                            (Ok(_), Err(_)) => false,
                            (Err(_), Ok(_)) => true,
                            (Err(_), Err(_)) => x > y,
                        };
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_default_to_the_stable_channel() -> Result<(), serde_json::Error> {
        let settings: crate::settings::Settings = serde_json::from_str("{}")?;
        assert_eq!(settings.update_channel, UpdateChannel::Stable);
        let settings: crate::settings::Settings =
            serde_json::from_str(r#"{"update_channel":"latest"}"#)?;
        assert_eq!(settings.update_channel, UpdateChannel::Latest);
        Ok(())
    }

    #[test]
    fn release_channels_filter_and_sort_versions() -> Result<(), Box<dyn std::error::Error>> {
        let json = r#"[
            {"tag_name":"v2.0.0-rc.2","html_url":"rc2","prerelease":true},
            {"tag_name":"v2.0.0-rc.10","html_url":"rc10","prerelease":true},
            {"tag_name":"v1.9.9","html_url":"stable"},
            {"tag_name":"v2.5.0","html_url":"flagged-prerelease","prerelease":true},
            {"tag_name":"v3.0.0-rc.1","html_url":"unmarked-rc"},
            {"tag_name":"v4.0.0","html_url":"draft","draft":true},
            {"tag_name":"not-a-version","html_url":"invalid"}
        ]"#;
        let mut stable = None;
        select_releases(
            &mut stable,
            serde_json::from_str(json)?,
            UpdateChannel::Stable,
        );
        assert_eq!(stable.ok_or("missing stable")?.1.version, "1.9.9");
        let mut latest = None;
        select_releases(
            &mut latest,
            serde_json::from_str(json)?,
            UpdateChannel::Latest,
        );
        assert_eq!(latest.ok_or("missing latest")?.1.version, "3.0.0-rc.1");
        let mut newest_stable = None;
        select_releases(
            &mut newest_stable,
            serde_json::from_str(
                r#"[{"tag_name":"v2.0.0-rc.10","html_url":"rc","prerelease":true},{"tag_name":"v2.0.0","html_url":"stable"}]"#,
            )?,
            UpdateChannel::Latest,
        );
        assert_eq!(newest_stable.ok_or("missing version")?.1.version, "2.0.0");
        Ok(())
    }

    #[test]
    fn version_order() {
        assert!(newer("0.2.0", "0.1.0"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.1"));
        assert!(!newer("1.0.0-rc1", "1.0.0"));
        assert!(newer("2.0.0", "2.0.0-rc.1"));
        assert!(newer("2.0.0-rc.10", "2.0.0-rc.2"));
        assert!(!newer("2.0.0-rc.1", "2.0.0-rc.2"));
    }
}
