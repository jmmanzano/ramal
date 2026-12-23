//! Paginated pull request files and conversations.
use super::*;

#[derive(Clone, Debug)]
pub struct PrFile {
    pub path: String,
    pub status: String,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct PrComment {
    pub author: String,
    pub body: String,
    pub path: String,
    pub line: Option<i64>,
}

fn pages(json: &str) -> Result<Vec<serde_json::Value>, String> {
    let mut result = Vec::new();
    for page in serde_json::Deserializer::from_str(json).into_iter::<serde_json::Value>() {
        let page = page.map_err(|e| format!("Invalid API response: {e}"))?;
        let items = page
            .as_array()
            .ok_or_else(|| "Expected an API array".to_owned())?;
        for item in items {
            if let Some(nested) = item.as_array() {
                result.extend(nested.iter().cloned());
            } else {
                result.push(item.clone());
            }
        }
    }
    if json.trim().is_empty() {
        return Err("Empty API response".to_owned());
    }
    Ok(result)
}

fn api(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    suffix: &str,
) -> Result<Vec<serde_json::Value>, String> {
    let output = match forge {
        Forge::GitHub => {
            let (host, path) =
                location(&remote.url).ok_or_else(|| "Invalid GitHub remote URL".to_owned())?;
            if !path.split('/').all(|part| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
            }) {
                return Err("Invalid GitHub repository path".to_owned());
            }
            // `--paginate` works with older gh releases without `--slurp`.
            // Each REST page is emitted as a separate JSON array.
            let endpoint = format!("repos/{path}/{suffix}?per_page=100");
            tool(
                forge,
                repo,
                &["api", &endpoint, "--hostname", &host, "--paginate"],
            )?
        }
        Forge::Gitea => {
            let endpoint = format!("repos/{{owner}}/{{repo}}/{suffix}");
            tool(
                forge,
                repo,
                &["api", &endpoint, "--remote", &remote.name, "--paginate"],
            )?
        }
        Forge::GitLab => return Err("Merge request details are unavailable".to_owned()),
    };
    pages(&output)
}

pub fn files(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    number: u64,
) -> Result<Vec<PrFile>, String> {
    let values = api(repo, forge, remote, &format!("pulls/{number}/files"))?;
    values
        .into_iter()
        .map(|v| {
            let path = v["filename"]
                .as_str()
                .ok_or_else(|| "File name missing from API response".to_owned())?;
            Ok(PrFile {
                path: path.to_owned(),
                status: v["status"].as_str().unwrap_or_default().to_owned(),
                additions: v["additions"].as_u64(),
                deletions: v["deletions"].as_u64(),
            })
        })
        .collect()
}

fn comment(v: &serde_json::Value) -> Result<PrComment, String> {
    let body = v["body"]
        .as_str()
        .ok_or_else(|| "Comment body missing from API response".to_owned())?;
    Ok(PrComment {
        author: v["user"]["login"]
            .as_str()
            .or_else(|| v["author"]["login"].as_str())
            .or_else(|| v["author"].as_str())
            .unwrap_or_default()
            .to_owned(),
        body: body.to_owned(),
        path: v["path"].as_str().unwrap_or_default().to_owned(),
        line: v["line"].as_i64().or_else(|| v["original_line"].as_i64()),
    })
}

fn gitea_inline_comment(v: &serde_json::Value) -> Result<PrComment, String> {
    let mut result = comment(v)?;
    result.line = result.line.or_else(|| {
        ["position", "original_position"]
            .iter()
            .find_map(|key| v[*key].as_i64().filter(|line| *line > 0))
    });
    Ok(result)
}

pub fn comments(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    number: u64,
    inline: bool,
) -> Result<Vec<PrComment>, String> {
    if inline && forge == Forge::Gitea {
        // Gitea exposes inline comments through each pull request review.
        let mut result = Vec::new();
        for review in api(repo, forge, remote, &format!("pulls/{number}/reviews"))? {
            if review["comments_count"].as_u64() == Some(0) {
                continue;
            }
            let id = review["id"]
                .as_u64()
                .ok_or_else(|| "Review ID missing from API response".to_owned())?;
            for value in api(
                repo,
                forge,
                remote,
                &format!("pulls/{number}/reviews/{id}/comments"),
            )? {
                result.push(gitea_inline_comment(&value)?);
            }
        }
        return Ok(result);
    }
    let suffix = if inline {
        format!("pulls/{number}/comments")
    } else {
        format!("issues/{number}/comments")
    };
    api(repo, forge, remote, &suffix)?
        .iter()
        .map(comment)
        .collect()
}

pub fn reviews(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    number: u64,
) -> Result<Vec<PrComment>, String> {
    api(repo, forge, remote, &format!("pulls/{number}/reviews"))?
        .iter()
        .filter(|v| {
            v["body"]
                .as_str()
                .is_some_and(|body| !body.trim().is_empty())
        })
        .map(comment)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_paginated_and_slurped_responses() -> Result<(), String> {
        assert_eq!(
            pages("[[{\"filename\":\"a\"}],[{\"filename\":\"b\"}]]")?.len(),
            2
        );
        assert_eq!(pages("[]\n[{\"body\":\"hello\"}]")?.len(), 1);
        assert_eq!(
            pages("[{\"filename\":\"a\"}]\n[{\"filename\":\"b\"}]")?[1]["filename"],
            "b"
        );
        assert!(pages("[{\"body\":\"ok\"}]\n{\"message\":\"error\"}").is_err());
        assert!(pages("{}").is_err());
        assert!(pages("").is_err());
        Ok(())
    }
    #[test]
    fn parses_inline_comment_without_guessing_author() -> Result<(), String> {
        let c = comment(
            &serde_json::json!({"body":"fix", "user":{"login":"ana"}, "path":"src/lib.rs", "line":12}),
        )?;
        assert_eq!(c.author, "ana");
        assert_eq!(c.line, Some(12));
        assert!(comment(&serde_json::json!({"path":"x"})).is_err());
        let c = gitea_inline_comment(
            &serde_json::json!({"body":"fix", "user":{"login":"ana"}, "path":"src/lib.rs", "position":0, "original_position":7}),
        )?;
        assert_eq!(c.author, "ana");
        assert_eq!(c.line, Some(7));
        Ok(())
    }
}
