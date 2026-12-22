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

fn append_page(
    result: &mut Vec<serde_json::Value>,
    previous: &mut Vec<serde_json::Value>,
    values: Vec<serde_json::Value>,
) -> Result<bool, String> {
    if values.is_empty() {
        return Ok(false);
    }
    if values == *previous {
        return Err("Gitea returned a repeated page; results may be incomplete.".to_owned());
    }
    *previous = values.clone();
    result.extend(values);
    Ok(true)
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
            let endpoint = format!("repos/{path}/{suffix}");
            tool(
                forge,
                repo,
                &[
                    "api",
                    &endpoint,
                    "--hostname",
                    &host,
                    "--paginate",
                    "--slurp",
                ],
            )?
        }
        Forge::Gitea => {
            let endpoint = format!("repos/{{owner}}/{{repo}}/{suffix}");
            let mut result = Vec::new();
            let mut previous = Vec::new();
            for page in 1..=1000 {
                let page = format!("page={page}");
                let output = tool(
                    forge,
                    repo,
                    &[
                        "api",
                        &endpoint,
                        "--remote",
                        &remote.name,
                        "--method",
                        "GET",
                        "--raw-field",
                        &page,
                        "--raw-field",
                        "limit=100",
                    ],
                )?;
                let values = pages(&output)?;
                if !append_page(&mut result, &mut previous, values)? {
                    return Ok(result);
                }
            }
            return Err("Pagination limit reached; results may be incomplete.".to_owned());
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

pub fn comments(
    repo: &Path,
    forge: Forge,
    remote: &Remote,
    number: u64,
    inline: bool,
) -> Result<Vec<PrComment>, String> {
    if inline && forge == Forge::Gitea {
        // The CLI exposes inline comments by page. Continue until an empty page,
        // since a server may clamp the requested page size.
        let mut result = Vec::new();
        let mut previous = Vec::new();
        for page in 1..=1000 {
            let output = tool(
                forge,
                repo,
                &[
                    "pr",
                    "review",
                    "comments",
                    &number.to_string(),
                    "--remote",
                    &remote.name,
                    "--limit",
                    "100",
                    "--page",
                    &page.to_string(),
                    "--json",
                    "author,body,path,line,old_line",
                ],
            )?;
            let values = pages(&output)?;
            let mut mapped = Vec::new();
            if !append_page(&mut mapped, &mut previous, values)? {
                return Ok(result);
            }
            for mut value in mapped {
                if value["line"].as_i64().is_none() {
                    value["line"] = value["old_line"].clone();
                }
                result.push(comment(&value)?);
            }
        }
        return Err(
            "Inline comment pagination limit reached; results may be incomplete.".to_owned(),
        );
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
    fn pagination_stops_on_empty_and_rejects_repeated_pages() -> Result<(), String> {
        let mut result = Vec::new();
        let mut previous = Vec::new();
        assert!(append_page(&mut result, &mut previous, pages("[1,2]")?)?);
        assert!(append_page(&mut result, &mut previous, pages("[3]")?)?);
        assert_eq!(result.len(), 3);
        assert!(append_page(&mut result, &mut previous, pages("[3]")?).is_err());
        assert!(!append_page(&mut result, &mut previous, pages("[]")?)?);
        assert_eq!(result.len(), 3);
        Ok(())
    }
    #[test]
    fn reads_paginated_and_slurped_responses() -> Result<(), String> {
        assert_eq!(
            pages("[[{\"filename\":\"a\"}],[{\"filename\":\"b\"}]]")?.len(),
            2
        );
        assert_eq!(pages("[]\n[{\"body\":\"hello\"}]")?.len(), 1);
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
        Ok(())
    }
}
