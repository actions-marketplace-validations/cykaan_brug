//! Read a repository at a given revision through `git`, without checking anything out.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Repo {
    dir: PathBuf,
    head: String,
}

const MAX_LINES: usize = 400;
const MAX_HITS: usize = 80;
/// Files nobody writes by hand: they fill the diff and hold nothing to review.
const GENERATED: [&str; 10] = [
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "poetry.lock",
    "uv.lock",
    "*.min.js",
    "*.min.css",
    "*.js.map",
];

impl Repo {
    pub fn new(dir: &Path, head: &str) -> Result<Repo> {
        let repo = Repo {
            dir: dir.to_path_buf(),
            head: head.to_string(),
        };
        repo.git(&["rev-parse", "--verify", &format!("{head}^{{commit}}")])
            .with_context(|| format!("{head} is not a commit in {}", dir.display()))?;
        Ok(repo)
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.dir)
            .args(args)
            .output()?;
        if !out.status.success() {
            bail!(
                "git {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// The change from `base` to the head, with `context` lines around each hunk.
    pub fn diff(&self, base: &str, context: usize) -> Result<String> {
        let range = format!("{base}...{}", self.head);
        let unified = format!("-U{context}");
        let skip: Vec<String> = GENERATED
            .iter()
            .map(|g| format!(":(exclude,glob,top)**/{g}"))
            .collect();
        let mut args = vec!["diff", "--no-color", &unified, &range, "--", ":(top)"];
        args.extend(skip.iter().map(String::as_str));
        self.git(&args)
    }

    /// What a push to a branch is compared with: the commit the branch was at before, or the
    /// head's parent when there is none (a new branch) or the head does not build on it (a forced
    /// push: from where the two part, the diff would hold commits this push did not bring).
    /// `None` for a repository's very first commit.
    pub fn push_base(&self, before: &str) -> Option<String> {
        [before.to_string(), format!("{}^", self.head)]
            .into_iter()
            .find(|c| {
                !c.is_empty()
                    && self
                        .git(&["merge-base", "--is-ancestor", c, &self.head])
                        .is_ok()
            })
    }

    pub fn changed_files(&self, base: &str) -> Result<Vec<String>> {
        let range = format!("{base}...{}", self.head);
        Ok(self
            .git(&["diff", "--name-only", &range])?
            .lines()
            .map(str::to_string)
            .collect())
    }

    /// Lines `from..=to` (1-based) of a file at the head, numbered.
    pub fn read_file(&self, path: &str, from: usize, to: usize) -> String {
        let text = match self.git(&["show", &format!("{}:{}", self.head, path)]) {
            Ok(t) => t,
            Err(e) => return format!("error: {e}"),
        };
        let lines: Vec<&str> = text.lines().collect();
        let from = from.max(1);
        let to = to.max(from).min(lines.len()).min(from + MAX_LINES - 1);
        if from > lines.len() {
            return format!("{path} has only {} lines", lines.len());
        }
        let mut out = format!("{path} lines {from}-{to} of {}\n", lines.len());
        for (i, line) in lines[from - 1..to].iter().enumerate() {
            out.push_str(&format!("{:>6}  {}\n", from + i, line));
        }
        out
    }

    /// `git grep` at the head: an extended regex, optionally limited to a path pattern.
    pub fn search(&self, pattern: &str, path: Option<&str>) -> String {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&self.dir)
            .args(["grep", "-n", "-I", "-E", "-e", pattern, &self.head, "--"]);
        if let Some(p) = path {
            cmd.arg(p);
        }
        let out = match cmd.output() {
            Ok(o) => o,
            Err(e) => return format!("error: {e}"),
        };
        match out.status.code() {
            Some(0) => {}
            Some(1) => return "no matches".into(),
            _ => return format!("error: {}", String::from_utf8_lossy(&out.stderr).trim()),
        }
        let prefix = format!("{}:", self.head);
        let text = String::from_utf8_lossy(&out.stdout);
        let hits: Vec<String> = text
            .lines()
            .map(|l| l.strip_prefix(&prefix).unwrap_or(l))
            .map(|l| match l.char_indices().nth(300) {
                Some((cut, _)) => format!("{}…", &l[..cut]),
                None => l.to_string(),
            })
            .collect();
        let more = hits.len().saturating_sub(MAX_HITS);
        let mut joined = hits
            .into_iter()
            .take(MAX_HITS)
            .collect::<Vec<_>>()
            .join("\n");
        if more > 0 {
            joined.push_str(&format!(
                "\n… {more} more matches; narrow the pattern or the path"
            ));
        }
        joined
    }

    pub fn list_dir(&self, dir: &str) -> String {
        let spec = if dir.is_empty() || dir == "." {
            self.head.clone()
        } else {
            format!("{}:{}", self.head, dir.trim_end_matches('/'))
        };
        match self.git(&["ls-tree", "--name-only", &spec]) {
            Ok(out) => out,
            Err(e) => format!("error: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Repo;
    use std::process::Command;

    #[test]
    fn a_push_is_compared_with_what_it_builds_on() {
        let dir = std::env::temp_dir().join(format!("brug-push-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        let commit = |name: &str| {
            std::fs::write(dir.join(name), name).unwrap();
            git(&["add", "."]);
            git(&["commit", "-q", "--no-gpg-sign", "-m", name]);
            git(&["rev-parse", "HEAD"])
        };
        git(&["init", "-q"]);
        let first = commit("first");
        let old = commit("old");
        git(&["checkout", "-q", "--detach", &first]);
        let theirs = commit("theirs");
        let head = commit("rebased");

        let base = |head: &str, before: &str| {
            let repo = Repo::new(&dir, head).unwrap();
            repo.push_base(before).map(|b| git(&["rev-parse", &b]))
        };
        assert_eq!(base(&head, &first), Some(first.clone())); // an ordinary push of two commits
        assert_eq!(base(&head, &old), Some(theirs.clone())); // a forced push
        assert_eq!(base(&head, &"0".repeat(40)), Some(theirs)); // a new branch
        assert_eq!(base(&first, &"0".repeat(40)), None); // the first commit
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
