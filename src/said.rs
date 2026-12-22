//! What brug has already said on a pull request, so a new push does not bring the same findings again.
//!
//! Each review carries its findings in a hidden note. Where a line has moved since, the place comes
//! from the comment GitHub keeps on it.

use crate::git::Repo;
use crate::review::Finding;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const NOTE: &str = "<!-- brug said: ";
const NOTE_END: &str = " -->";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Said {
    pub file: String,
    /// The line it is on now; none when it had no line or the code there has changed.
    #[serde(default)]
    pub line: Option<u64>,
    pub title: String,
}

/// The findings as a hidden note for the review's comment.
pub fn note(findings: &[Finding]) -> String {
    let said: Vec<Said> = findings
        .iter()
        .map(|f| Said {
            file: f.file.clone(),
            line: f.line,
            title: f.title.clone(),
        })
        .collect();
    let json = serde_json::to_string(&said).unwrap_or_default();
    // "-->" in a title would end the note
    format!("{NOTE}{}{NOTE_END}", json.replace('>', "\\u003e"))
}

fn read_note(body: &str) -> Option<Vec<Said>> {
    let rest = &body[body.rfind(NOTE)? + NOTE.len()..];
    serde_json::from_str(&rest[..rest.find(NOTE_END)?]).ok()
}

/// A stranger may comment on a public pull request too: a note only counts from an app or from
/// someone who can write to the repository.
fn trusted(comment: &Value) -> bool {
    comment["user"]["type"] == "Bot"
        || ["OWNER", "MEMBER", "COLLABORATOR"]
            .iter()
            .any(|a| comment["author_association"] == *a)
}

/// Every finding in brug's earlier `reviews`, placed with the `comments` on the pull request's lines.
/// `None` when brug has not reviewed it before.
pub fn earlier(repo: &Repo, reviews: &[Value], comments: &[Value]) -> Option<Vec<Said>> {
    let mut all: Option<Vec<Said>> = None;
    for review in reviews.iter().filter(|r| trusted(r)) {
        let Some(said) = review["body"].as_str().and_then(read_note) else {
            continue;
        };
        let commit = review["commit_id"].as_str().unwrap_or_default();
        let list = all.get_or_insert_with(Vec::new);
        for mut s in said {
            let comment = comments.iter().find(|c| {
                c["pull_request_review_id"] == review["id"]
                    && c["path"] == s.file.as_str()
                    && c["original_line"].as_u64() == s.line
            });
            s.line = match comment {
                Some(c) => c["line"].as_u64(),
                None => s.line.filter(|_| repo.is_unchanged(commit, &s.file)),
            };
            list.push(s);
        }
    }
    all
}

/// The earlier findings, for the model.
pub fn for_model(said: &[Said]) -> String {
    let mut out = String::from(
        "Your earlier reviews of this change already reported these. Do not report them again, \
         not in other words either; report every other problem as usual:\n",
    );
    for s in said {
        let line = s.line.map(|l| format!(":{l}")).unwrap_or_default();
        out.push_str(&format!("- {}{line}: {}\n", s.file, s.title));
    }
    out
}

fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| w.chars().count() > 3)
        .map(str::to_string)
        .collect();
    words.sort();
    words.dedup();
    words
}

/// How far the model's line may be from the earlier one.
const NEAR: u64 = 3;

/// Whether `f` is one of the earlier findings: at about the same place, with the
/// same title or one that shares half its words. The same title further away in the file is a new
/// problem, unless the earlier one has no line any more to tell them apart by.
pub fn is_repeat(f: &Finding, said: &[Said]) -> bool {
    let mine = words(&f.title);
    said.iter().filter(|s| s.file == f.file).any(|s| {
        if s.title == f.title {
            return match (s.line, f.line) {
                (Some(a), Some(b)) => a.abs_diff(b) <= NEAR,
                _ => true,
            };
        }
        let theirs = words(&s.title);
        let shared = mine.iter().filter(|w| theirs.contains(w)).count();
        let near = matches!((s.line, f.line), (Some(a), Some(b)) if a.abs_diff(b) <= NEAR);
        near && shared > 0 && shared * 2 >= mine.len().min(theirs.len())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::TempRepo;
    use serde_json::json;

    fn finding(line: u64, title: &str) -> Finding {
        serde_json::from_value(
            json!({"file": "a.rs", "line": line, "severity": "bug", "title": title, "body": "b"}),
        )
        .unwrap()
    }

    #[test]
    fn a_finding_from_the_pull_request_is_known_after_the_merge() {
        // as posted on cykaan/kimilti#81, and again on its merge commit eleven minutes later
        let said = [Said {
            file: "a.rs".into(),
            line: Some(21),
            title: "Live-site links point to a page that is not published until Pages is enabled"
                .into(),
        }];
        let again = finding(21, "Live-site link may 404 until GitHub Pages is enabled");
        assert!(is_repeat(&again, &said));
        assert!(!is_repeat(&finding(21, "The scene count is wrong"), &said));
    }

    #[test]
    fn a_note_is_read_back_whatever_the_title_holds() {
        let body = format!(
            "text\n{}\nmore",
            note(&[finding(3, "`a --> b` is \"wrong\"")])
        );
        let said = read_note(&body).unwrap();
        assert_eq!(
            (said[0].line, said[0].title.as_str()),
            (Some(3), "`a --> b` is \"wrong\"")
        );
        assert_eq!(read_note(&note(&[])), Some(vec![]));
        assert_eq!(read_note("no note"), None);
    }

    #[test]
    fn earlier_findings_are_found_where_they_are_now() {
        let dir = TempRepo::new();
        let old = dir.commit("a.rs", "1\n");
        dir.commit("b.rs", "1\n");
        let repo = Repo::new(dir.path(), "HEAD").unwrap();
        let review = |id: u64, who: &str, f: &[Finding]| json!({"id": id, "commit_id": old, "body": note(f), "author_association": "NONE", "user": {"type": who}});
        let comments = [
            json!({"pull_request_review_id": 1, "path": "a.rs", "original_line": 5, "line": 9}),
            json!({"pull_request_review_id": 1, "path": "a.rs", "original_line": 6, "line": null}),
        ];
        let reviews = [
            review(
                1,
                "Bot",
                &[
                    finding(5, "moved"),
                    finding(6, "changed"),
                    finding(7, "in the body"),
                ],
            ),
            review(2, "User", &[finding(1, "a stranger's")]),
        ];
        let lines: Vec<_> = earlier(&repo, &reviews, &comments)
            .unwrap()
            .into_iter()
            .map(|s| s.line)
            .collect();
        assert_eq!(lines, [Some(9), None, Some(7)]);
        assert_eq!(earlier(&repo, &reviews[1..], &comments), None);

        dir.commit("a.rs", "2\n"); // the file changed: line 7 may be another line now
        let repo = Repo::new(dir.path(), "HEAD").unwrap();
        assert_eq!(earlier(&repo, &reviews, &comments).unwrap()[2].line, None);
    }

    #[test]
    fn only_the_same_problem_is_a_repeat() {
        let said = [Said {
            file: "a.rs".into(),
            line: Some(9),
            title: "Regex only reads one digit per number".into(),
        }];
        let again = |line, title: &str| is_repeat(&finding(line, title), &said);
        assert!(again(11, "Regex only reads one digit per number"));
        assert!(!again(40, "Regex only reads one digit per number"));
        assert!(again(9, "The regex reads only one digit"));
        assert!(!again(9, "An empty string returns zero"));
        assert!(again(10, "The regex reads only one digit"));
        assert!(!again(13, "The regex reads only one digit"));
        assert!(!is_repeat(
            &Finding {
                file: "b.rs".into(),
                ..finding(9, &said[0].title)
            },
            &said
        ));
    }
}
