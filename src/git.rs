//! Read a repository at a given revision through `git`, without checking anything out.

use crate::review::clip;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Repo {
    dir: PathBuf,
    head: String,
}

const MAX_LINES: usize = 400;
const MAX_HITS: usize = 80;
/// The most characters shown of one line of a file, and of one search hit.
const MAX_LINE: usize = 1_000;
const MAX_HIT: usize = 300;
const MAX_ENTRIES: usize = 500;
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

    /// `git` in this repository, writing names such as `şema.rs` as they are, not as escapes.
    fn command(&self) -> Command {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&self.dir)
            .args(["-c", "core.quotePath=false"]);
        cmd
    }

    /// The head was built on another commit. This reads the commit itself, so it also knows when that
    /// other commit is not here, as after `actions/checkout` without `fetch-depth: 0`.
    pub fn has_parent(&self) -> bool {
        self.git(&["cat-file", "commit", &self.head])
            .is_ok_and(|text| {
                text.lines()
                    .take_while(|l| !l.is_empty())
                    .any(|l| l.starts_with("parent "))
            })
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        let out = self.command().args(args).output()?;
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
        // the prefixes are set here because a person's git settings can change them
        let mut args = vec![
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &unified,
            &range,
            "--",
            ":(top)",
        ];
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

    /// Whether `path` is the same at `commit` and at the head.
    pub fn is_unchanged(&self, commit: &str, path: &str) -> bool {
        !commit.is_empty()
            && self
                .git(&["diff", "--quiet", commit, &self.head, "--", path])
                .is_ok()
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
        if text.contains('\0') {
            return format!("{path} is a binary file");
        }
        let lines: Vec<&str> = text.lines().collect();
        let from = from.max(1);
        if from > lines.len() {
            return format!("{path} has only {} lines", lines.len());
        }
        let to = to.max(from).min(lines.len()).min(from + MAX_LINES - 1);
        let mut out = format!("{path} lines {from}-{to} of {}\n", lines.len());
        for (i, line) in lines[from - 1..to].iter().enumerate() {
            out.push_str(&format!("{:>6}  {}\n", from + i, clip(line, MAX_LINE)));
        }
        out
    }

    /// `git grep` at the head: an extended regex, optionally limited to a path pattern.
    pub fn search(&self, pattern: &str, path: Option<&str>) -> String {
        let mut cmd = self.command();
        cmd.args(["grep", "-n", "-I", "-E", "-e", pattern, &self.head, "--"]);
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
            .map(|l| clip(l, MAX_HIT).into_owned())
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
            Ok(out) if out.is_empty() => "(empty)".into(),
            Ok(out) => {
                let entries: Vec<&str> = out.lines().collect();
                let more = entries.len().saturating_sub(MAX_ENTRIES);
                let mut shown = entries[..entries.len() - more].join("\n");
                if more > 0 {
                    shown.push_str(&format!("\n… {more} more entries"));
                }
                shown
            }
            Err(e) => format!("error: {e}"),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::Repo;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A repository in the temp folder, gone when the test ends.
    pub struct TempRepo(PathBuf);

    impl TempRepo {
        pub fn new() -> TempRepo {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("brug-test-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let repo = TempRepo(dir);
            repo.git(&["init", "-q"]);
            repo
        }

        pub fn path(&self) -> &Path {
            &self.0
        }

        pub fn git(&self, args: &[&str]) -> String {
            let out = Command::new("git")
                .arg("-C")
                .arg(&self.0)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(["-c", "core.autocrlf=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        }

        /// Write a file and commit it; the commit's id.
        pub fn commit(&self, name: &str, text: &str) -> String {
            std::fs::write(self.0.join(name), text).unwrap();
            self.git(&["add", "."]);
            self.git(&["commit", "-q", "--no-gpg-sign", "-m", name]);
            self.git(&["rev-parse", "HEAD"])
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_push_is_compared_with_what_it_builds_on() {
        let dir = TempRepo::new();
        let first = dir.commit("first", "1");
        let old = dir.commit("old", "2");
        dir.git(&["checkout", "-q", "--detach", &first]);
        let theirs = dir.commit("theirs", "3");
        let head = dir.commit("rebased", "4");

        let base = |head: &str, before: &str| {
            let repo = Repo::new(dir.path(), head).unwrap();
            repo.push_base(before).map(|b| dir.git(&["rev-parse", &b]))
        };
        assert_eq!(base(&head, &first), Some(first.clone())); // an ordinary push of two commits
        assert_eq!(base(&head, &old), Some(theirs.clone())); // a forced push
        assert_eq!(base(&head, &"0".repeat(40)), Some(theirs)); // a new branch
        assert_eq!(base(&first, &"0".repeat(40)), None); // the first commit
    }

    #[test]
    fn a_clone_without_its_history_is_told_from_a_first_commit() {
        let dir = TempRepo::new();
        let path = dir.path().display().to_string().replace('\\', "/");
        let from = format!("file:///{}", path.trim_start_matches('/'));
        // the only commit there is, then one whose parent stays behind
        for (text, has_parent) in [("1", false), ("2", true)] {
            dir.commit("a", text);
            let copy = TempRepo::new();
            copy.git(&["fetch", "-q", "--depth=1", &from, "HEAD"]);
            let repo = Repo::new(copy.path(), "FETCH_HEAD").unwrap();
            assert_eq!(repo.push_base(&"0".repeat(40)), None);
            assert_eq!(repo.has_parent(), has_parent);
        }
    }

    #[test]
    fn names_are_read_as_they_are_whatever_the_settings() {
        let dir = TempRepo::new();
        let base = dir.commit("şema b.txt", "one\n");
        dir.commit("şema b.txt", "two\n");
        dir.git(&["config", "diff.noprefix", "true"]);
        let repo = Repo::new(dir.path(), "HEAD").unwrap();
        assert_eq!(repo.changed_files(&base).unwrap(), ["şema b.txt"]);
        let lines = crate::github::commentable(&repo.diff(&base, 3).unwrap());
        assert_eq!(lines["şema b.txt"], [(1, 1)]);
        assert_eq!(repo.list_dir(""), "şema b.txt");
        assert_eq!(repo.search("tw", None), "şema b.txt:1:two");
    }

    #[test]
    fn long_lines_and_binary_files_do_not_fill_an_answer() {
        let dir = TempRepo::new();
        dir.commit("long.js", &"ş".repeat(1_000_000));
        dir.commit("a.bin", "x\0y");
        let repo = Repo::new(dir.path(), "HEAD").unwrap();
        assert!(repo.read_file("long.js", 1, 400).chars().count() < 1_100);
        assert_eq!(repo.read_file("a.bin", 1, 9), "a.bin is a binary file");
        assert_eq!(
            repo.read_file("a.bin", usize::MAX, 9),
            "a.bin is a binary file"
        );
        assert_eq!(
            repo.read_file("long.js", usize::MAX, 9),
            "long.js has only 1 lines"
        );
    }
}
