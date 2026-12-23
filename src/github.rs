//! Post a review to a GitHub pull request: one review, with a comment on the diff for every
//! finding whose line is part of the change, and the rest in the review's body.

use crate::git::Repo;
use crate::review::{self, Review};
use crate::said::{self, Said};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

pub struct Pr {
    pub owner_repo: String,
    pub number: u64,
    pub title: String,
    pub base: String,
    pub head: String,
}

/// New commits on a branch.
pub struct Push {
    pub owner_repo: String,
    pub title: String,
    pub before: String,
    pub head: String,
}

fn event() -> Result<Value> {
    let path = std::env::var("GITHUB_EVENT_PATH").context(
        "GITHUB_EVENT_PATH is not set: run inside GitHub Actions, or pass --repo-name and --number",
    )?;
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

/// The push this GitHub Actions run is for. `None` when the push deleted the branch.
pub fn push_from_event() -> Result<Option<Push>> {
    push(&event()?)
}

fn push(event: &Value) -> Result<Option<Push>> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let head = text(&event["after"]);
    if head.is_empty() {
        bail!("this event is not a push");
    }
    if head.bytes().all(|b| b == b'0') {
        return Ok(None);
    }
    // The commits' first lines stand in for a pull request's title.
    let subjects: Vec<&str> = event["commits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["message"].as_str()?.lines().next())
        .take(10)
        .collect();
    Ok(Some(Push {
        owner_repo: text(&event["repository"]["full_name"]),
        title: subjects.join("; "),
        before: text(&event["before"]),
        head,
    }))
}

/// Post the review as one comment on the push's last commit.
pub fn post_on_commit(p: &Push, r: &Review) -> Result<()> {
    let server = std::env::var("GITHUB_SERVER_URL").unwrap_or_else(|_| "https://github.com".into());
    let files_at = format!("{server}/{}/blob/{}", p.owner_repo, p.head);
    api(
        "POST",
        &format!("/repos/{}/commits/{}/comments", p.owner_repo, p.head),
        Some(json!({ "body": review::markdown_with(r, &[], Some(&files_at)) })),
    )?;
    Ok(())
}

/// The pull request this GitHub Actions run is for, from the event file.
pub fn from_event() -> Result<Pr> {
    let event = event()?;
    let pr = &event["pull_request"];
    if pr.is_null() {
        bail!("this event is not a pull request");
    }
    Ok(Pr {
        owner_repo: event["repository"]["full_name"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        number: pr["number"].as_u64().unwrap_or_default(),
        title: pr["title"].as_str().unwrap_or_default().to_string(),
        base: pr["base"]["sha"].as_str().unwrap_or_default().to_string(),
        head: pr["head"]["sha"].as_str().unwrap_or_default().to_string(),
    })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        .try_proxy_from_env(true)
        .build()
}

fn api(method: &str, path: &str, body: Option<Value>) -> Result<Value> {
    let token = std::env::var("GITHUB_TOKEN").map_err(|_| anyhow!("GITHUB_TOKEN is not set"))?;
    let base = std::env::var("GITHUB_API_URL").unwrap_or_else(|_| "https://api.github.com".into());
    let req = agent()
        .request(method, &format!("{base}{path}"))
        .set("authorization", &format!("Bearer {token}"))
        .set("accept", "application/vnd.github+json")
        .set("x-github-api-version", "2022-11-28")
        .set("user-agent", "brug");
    let res = match body {
        Some(b) => req.send_json(b),
        None => req.call(),
    };
    match res {
        Ok(r) => Ok(r.into_json().unwrap_or(Value::Null)),
        Err(ureq::Error::Status(code, r)) => {
            bail!("github {code}: {}", r.into_string().unwrap_or_default())
        }
        Err(e) => bail!("github: {e}"),
    }
}

/// The PR's details from the API, for a run outside GitHub Actions.
pub fn fetch(owner_repo: &str, number: u64) -> Result<Pr> {
    let pr = api("GET", &format!("/repos/{owner_repo}/pulls/{number}"), None)?;
    Ok(Pr {
        owner_repo: owner_repo.to_string(),
        number,
        title: pr["title"].as_str().unwrap_or_default().to_string(),
        base: pr["base"]["sha"].as_str().unwrap_or_default().to_string(),
        head: pr["head"]["sha"].as_str().unwrap_or_default().to_string(),
    })
}

/// Every item of a list, page by page; the oldest thousand at most.
fn all(path: &str) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for page in 1..=10 {
        let items = api("GET", &format!("{path}?per_page=100&page={page}"), None)?;
        let items = items.as_array().cloned().unwrap_or_default();
        let last = items.len() < 100;
        out.extend(items);
        if last {
            break;
        }
    }
    Ok(out)
}

/// What brug reported on this pull request before; `None` when it has not reviewed it yet.
pub fn earlier(owner_repo: &str, number: u64, repo: &Repo) -> Result<Option<Vec<Said>>> {
    let at = format!("/repos/{owner_repo}/pulls/{number}");
    let reviews = all(&format!("{at}/reviews"))?;
    let comments = all(&format!("{at}/comments"))?;
    Ok(said::earlier(repo, &reviews, &comments))
}

/// What brug reported on the pull requests a push brings in, so merging one does not repeat it all.
pub fn earlier_on_push(p: &Push, repo: &Repo) -> Result<Vec<Said>> {
    let path = format!("/repos/{}/commits/{}/pulls", p.owner_repo, p.head);
    let mut said = Vec::new();
    for number in all(&path)?.iter().filter_map(|pr| pr["number"].as_u64()) {
        said.extend(earlier(&p.owner_repo, number, repo)?.unwrap_or_default());
    }
    Ok(said)
}

/// For each file, the lines of the new version that the diff shows (added or context): GitHub
/// only takes comments on those.
pub fn commentable(diff: &str) -> HashMap<String, Vec<(u64, u64)>> {
    let mut out: HashMap<String, Vec<(u64, u64)>> = HashMap::new();
    let mut file = String::new();
    // Inside a hunk an added line can read "+++ b/x" too, so its lines are counted off.
    let (mut old_left, mut new_left) = (0u64, 0u64);
    for line in diff.split_terminator('\n') {
        if old_left > 0 || new_left > 0 {
            match line.as_bytes().first() {
                Some(b'-') => old_left = old_left.saturating_sub(1),
                Some(b'+') => new_left = new_left.saturating_sub(1),
                Some(b'\\') => {}
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
            }
        } else if let Some(name) = line.strip_prefix("+++ b/") {
            // git ends a name that has a space in it with a tab
            file = name.trim_end_matches('\t').to_string();
        } else if let Some((old, (start, count))) = review::hunk(line) {
            (old_left, new_left) = (old.1, count);
            if count > 0 && !file.is_empty() {
                out.entry(file.clone())
                    .or_default()
                    .push((start, start + count - 1));
            }
        }
    }
    out
}

/// Post the review; `repeats` of its findings were left out because an earlier review has them.
pub fn post(pr: &Pr, r: &Review, diff: &str, repeats: usize) -> Result<()> {
    let lines = commentable(diff);
    let on_diff = |f: &review::Finding| {
        f.line.is_some_and(|l| {
            lines
                .get(&f.file)
                .is_some_and(|rs| rs.iter().any(|(a, b)| (*a..=*b).contains(&l)))
        })
    };
    let mut inline = Vec::new();
    let mut inline_idx = Vec::new();
    for (i, f) in r.findings.iter().enumerate() {
        if on_diff(f) {
            inline_idx.push(i);
            inline.push(json!({
                "path": f.file, "line": f.line, "side": "RIGHT",
                "body": review::finding_markdown(f),
            }));
        }
    }
    let path = format!("/repos/{}/pulls/{}/reviews", pr.owner_repo, pr.number);
    let mut tail = String::new();
    if repeats > 0 {
        let s = if repeats == 1 { "" } else { "s" };
        tail = format!("\n<sub>{repeats} finding{s} from an earlier review not repeated.</sub>\n");
    }
    tail.push_str(&said::note(&r.findings));
    let body = review::markdown_with(r, &inline_idx, None) + &tail;
    let first = api(
        "POST",
        &path,
        Some(json!({
            "commit_id": pr.head, "event": "COMMENT", "body": body, "comments": &inline,
        })),
    );
    if let Err(e) = first {
        // Only a line GitHub will not take is worth a second try. After any other error the review
        // may be there already, or a second one would fail the same way.
        if inline.is_empty() || !e.to_string().starts_with("github 422") {
            return Err(e);
        }
        eprintln!("review with line comments failed ({e:#}); posting it as one comment");
        api(
            "POST",
            &path,
            Some(json!({
                "commit_id": pr.head, "event": "COMMENT", "body": review::markdown(r) + &tail,
            })),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{commentable, push};
    use serde_json::json;

    #[test]
    fn a_push_is_read_from_its_event() {
        let mut e = json!({"before": "aa", "after": "bb", "repository": {"full_name": "o/r"},
            "commits": [{"message": "One\n\nmore"}, {"message": "Two"}]});
        let p = push(&e).unwrap().unwrap();
        assert_eq!(
            (p.owner_repo.as_str(), p.title.as_str()),
            ("o/r", "One; Two")
        );
        assert_eq!((p.before.as_str(), p.head.as_str()), ("aa", "bb"));
        e["after"] = json!("0000");
        assert!(push(&e).unwrap().is_none());
        assert!(push(&json!({"pull_request": {}})).is_err());
    }

    #[test]
    fn lines_that_take_comments_follow_the_hunks() {
        let diff = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,3 +10,5 @@ fn x()\n a\n+b\n+c\n d\n e\n@@ -40,0 +43 @@\n+z\ndiff --git a/new.md b/new.md\n--- /dev/null\n+++ b/new.md\n@@ -0,0 +1,2 @@\n+one\n+two\n";
        let c = commentable(diff);
        assert_eq!(c["src/a.rs"], vec![(10, 14), (43, 43)]);
        assert_eq!(c["new.md"], vec![(1, 2)]);
        // an added line that looks like a file header is not one
        let diff = "--- a/a.md\n+++ b/a.md\n@@ -1 +1,2 @@\n x\n+++ b/fake\n@@ -9 +10 @@\n-p\n+q\n";
        let c = commentable(diff);
        assert_eq!((c.len(), &c["a.md"]), (1, &vec![(1, 2), (10, 10)]));
    }
}
