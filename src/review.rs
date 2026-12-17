//! One review: the diff goes to Claude with the skills as the system prompt; Claude may read
//! files and search the repository through tools, and ends by calling `report`.

use crate::git::Repo;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Finding {
    pub file: String,
    #[serde(default)]
    pub line: Option<u64>,
    pub severity: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub example: String,
}

impl Finding {
    /// The reviewer itself says it could not check this one. Only its own ways of saying so count:
    /// "the server could not verify the token" is about the code.
    pub fn is_unsure(&self) -> bool {
        const SAYS_SO: [&str; 9] = [
            "Unverified:",
            "Unverified.",
            "(unverified)",
            "`unverified`",
            "not verified here",
            "I could not verify",
            "I could not confirm",
            "I could not check",
            "if that is right",
        ];
        [&self.title, &self.body, &self.example]
            .iter()
            .any(|text| SAYS_SO.iter().any(|s| text.contains(s)))
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub calls: u64,
    pub tool_calls: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Review {
    pub model: String,
    pub findings: Vec<Finding>,
    pub summary: String,
    pub usage: Usage,
    pub cost_usd: f64,
    pub seconds: f64,
    /// The diff was too long, and only its first part was reviewed.
    #[serde(default)]
    pub cut: bool,
}

pub struct Options {
    pub model: String,
    pub skills: String,
    pub title: String,
    pub max_turns: usize,
    pub context_lines: usize,
}

/// USD per million tokens: input, output, cache read, cache write (5 minutes).
fn prices(model: &str) -> (f64, f64, f64, f64) {
    if model.contains("haiku") {
        (0.10, 0.50, 0.01, 0.125)
    } else if model.contains("opus") {
        (4.0, 20.0, 0.20, 5.0)
    } else {
        (2.0, 10.0, 0.10, 2.50)
    }
}

pub fn cost(model: &str, u: &Usage) -> f64 {
    let (i, o, r, w) = prices(model);
    (u.input as f64 * i + u.output as f64 * o + u.cache_read as f64 * r + u.cache_write as f64 * w)
        / 1e6
}

const ROLE: &str = "You review pull requests. You get the PR title, the list of changed files and the diff. \
You can read any file of the repository at the PR's head and search it, and you should: check how changed code \
is called, what helpers it relies on, what the tests and CI configuration expect. Report only problems you have \
checked. When you are done, call the `report` tool exactly once with your findings (an empty list is a fine \
answer). Do not write the review as plain text.";

fn tools() -> Value {
    json!([
        {
            "name": "read_file",
            "description": "Read lines of a file at the PR head. Lines are numbered. At most 400 lines per call.",
            "input_schema": {"type": "object", "properties": {
                "path": {"type": "string"},
                "from": {"type": "integer", "description": "first line, 1-based"},
                "to": {"type": "integer", "description": "last line, inclusive"}
            }, "required": ["path", "from", "to"]}
        },
        {
            "name": "search",
            "description": "git grep -E at the PR head. Returns file:line:text, at most 80 hits.",
            "input_schema": {"type": "object", "properties": {
                "pattern": {"type": "string", "description": "extended regular expression"},
                "path": {"type": "string", "description": "optional path or glob, e.g. src/ or '*.yml'"}
            }, "required": ["pattern"]}
        },
        {
            "name": "list_dir",
            "description": "List a directory at the PR head ('' for the root).",
            "input_schema": {"type": "object", "properties": {"dir": {"type": "string"}}, "required": ["dir"]}
        },
        {
            "name": "report",
            "description": "Finish the review. Call exactly once.",
            "input_schema": {"type": "object", "properties": {
                "summary": {"type": "string", "description": "one or two sentences"},
                "findings": {"type": "array", "items": {"type": "object", "properties": {
                    "file": {"type": "string"},
                    "line": {"type": "integer", "description": "the line that is wrong, by the number shown in the diff or by read_file"},
                    "severity": {"type": "string", "enum": ["bug", "missed_case", "test", "nit", "pre_existing"]},
                    "title": {"type": "string"},
                    "body": {"type": "string", "description": "what is wrong and why"},
                    "example": {"type": "string", "description": "one concrete input and what happens with it"}
                }, "required": ["file", "severity", "title", "body"]}}
            }, "required": ["summary", "findings"]}
        }
    ])
}

/// The diff with each line's number in the new file in front of it, so the model reads line
/// numbers instead of counting them. Removed lines have no number there.
fn numbered(diff: &str) -> String {
    let mut out = String::with_capacity(diff.len() * 5 / 4);
    let (mut next, mut old_left, mut new_left) = (0u64, 0u64, 0u64);
    for line in diff.split_terminator('\n') {
        let mut number = None;
        if old_left == 0 && new_left == 0 {
            if let Some((old, new)) = hunk(line) {
                old_left = old.1;
                (next, new_left) = new;
            }
        } else if line.starts_with('-') {
            old_left = old_left.saturating_sub(1);
        } else if !line.starts_with('\\') {
            if !line.starts_with('+') {
                old_left = old_left.saturating_sub(1);
            }
            new_left = new_left.saturating_sub(1);
            number = Some(next);
            next += 1;
        }
        match number {
            Some(n) => out.push_str(&format!("{n:>6} {line}\n")),
            None => out.push_str(&format!("{:>6} {line}\n", "")),
        }
    }
    out
}

/// `@@ -a,b +c,d @@` as ((a, b), (c, d)); a missing count is 1.
fn hunk(line: &str) -> Option<((u64, u64), (u64, u64))> {
    let mut words = line.strip_prefix("@@ ")?.split(' ');
    let mut range = |sign: char| {
        let word = words.next()?.strip_prefix(sign)?;
        let (start, count) = word.split_once(',').unwrap_or((word, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    Some((range('-')?, range('+')?))
}

/// The longest diff sent to the model, in bytes (about 100,000 tokens).
const MAX_DIFF: usize = 300_000;

/// The whole lines of `text` that fit in `max` bytes, and whether anything was left out.
fn cut(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let end = text.as_bytes()[..max]
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |i| i + 1);
    (&text[..end], true)
}

fn api_call(body: &Value) -> Result<Value> {
    let key =
        std::env::var("ANTHROPIC_API_KEY").map_err(|_| anyhow!("ANTHROPIC_API_KEY is not set"))?;
    let base = std::env::var("BRUG_API_URL").unwrap_or_else(|_| "https://api.anthropic.com".into());
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(300))
        .try_proxy_from_env(true)
        .build();
    let mut wait = 5;
    for attempt in 0..5 {
        let res = agent
            .post(&format!("{}/v1/messages", base.trim_end_matches('/')))
            .set("x-api-key", &key)
            .set("anthropic-version", "2023-06-01")
            .set("content-type", "application/json")
            .send_json(body.clone());
        match res {
            Ok(r) => return Ok(r.into_json()?),
            Err(ureq::Error::Status(code, r)) if (code == 429 || code >= 500) && attempt < 4 => {
                let text = r.into_string().unwrap_or_default();
                eprintln!(
                    "api {code}, retrying in {wait}s: {}",
                    text.chars().take(200).collect::<String>()
                );
                std::thread::sleep(Duration::from_secs(wait));
                wait *= 2;
            }
            Err(ureq::Error::Status(code, r)) => {
                bail!("api {code}: {}", r.into_string().unwrap_or_default())
            }
            Err(e) => bail!("api: {e}"),
        }
    }
    unreachable!()
}

fn run_tool(repo: &Repo, name: &str, input: &Value) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    let n = |k: &str| input.get(k).and_then(Value::as_u64).unwrap_or(1) as usize;
    match name {
        "read_file" => repo.read_file(s("path"), n("from"), n("to")),
        "search" => repo.search(
            s("pattern"),
            input
                .get("path")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty()),
        ),
        "list_dir" => repo.list_dir(s("dir")),
        other => format!("unknown tool {other}"),
    }
}

pub fn review(repo: &Repo, base: &str, opts: &Options) -> Result<Review> {
    let started = std::time::Instant::now();
    let diff = repo.diff(base, opts.context_lines)?;
    let files = repo.changed_files(base)?;
    let diff = numbered(&diff);
    let (diff, is_cut) = cut(&diff, MAX_DIFF);
    let mut system = vec![json!({"type": "text", "text": ROLE})];
    if !opts.skills.is_empty() {
        system.push(
            json!({"type": "text", "text": opts.skills, "cache_control": {"type": "ephemeral"}}),
        );
    }
    let first = format!(
        "PR title: {}\n\nChanged files:\n{}\n\nDiff (the number before a line is its line number in the new file; \
         removed lines have none):\n```diff\n{}\n```{}",
        opts.title,
        files.join("\n"),
        diff,
        if is_cut {
            "\n\nThe diff was too long: only its first part is shown. Report only what you can see or read."
        } else {
            ""
        }
    );
    let mut messages = vec![
        json!({"role": "user", "content": [{"type": "text", "text": first, "cache_control": {"type": "ephemeral"}}]}),
    ];
    let mut usage = Usage::default();
    for turn in 0..opts.max_turns {
        let last = turn + 1 == opts.max_turns;
        let mut body = json!({
            "model": opts.model,
            "max_tokens": 8000,
            "system": system,
            "tools": tools(),
            "messages": messages,
        });
        if last {
            body["tool_choice"] = json!({"type": "tool", "name": "report"});
        }
        let res = api_call(&body)?;
        usage.calls += 1;
        let u = &res["usage"];
        usage.input += u["input_tokens"].as_u64().unwrap_or(0);
        usage.output += u["output_tokens"].as_u64().unwrap_or(0);
        usage.cache_read += u["cache_read_input_tokens"].as_u64().unwrap_or(0);
        usage.cache_write += u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
        let content = res["content"].as_array().cloned().unwrap_or_default();
        let mut results = Vec::new();
        for block in &content {
            if block["type"] != "tool_use" {
                continue;
            }
            let name = block["name"].as_str().unwrap_or("");
            if name == "report" {
                let (summary, findings) = match read_report(&block["input"]) {
                    Ok(r) => r,
                    // a report that cannot be read must not pass as "no problems": ask again,
                    // and fail the run if it is still unreadable on the last turn
                    Err(e) if !last => {
                        results.push(json!({
                            "type": "tool_result",
                            "tool_use_id": block["id"],
                            "is_error": true,
                            "content": format!(
                                "The report could not be read ({e}). Call report again: summary \
                                 is plain text, findings is a JSON array of objects."
                            ),
                        }));
                        continue;
                    }
                    Err(e) => bail!("the review's report could not be read: {e}"),
                };
                return Ok(Review {
                    model: opts.model.clone(),
                    findings,
                    summary,
                    cost_usd: cost(&opts.model, &usage),
                    usage,
                    seconds: started.elapsed().as_secs_f64(),
                    cut: is_cut,
                });
            }
            usage.tool_calls += 1;
            let out = run_tool(repo, name, &block["input"]);
            results
                .push(json!({"type": "tool_result", "tool_use_id": block["id"], "content": out}));
        }
        messages.push(json!({"role": "assistant", "content": content}));
        if results.is_empty() {
            messages.push(
                json!({"role": "user", "content": "Call the report tool now with your findings."}),
            );
        } else {
            messages.push(json!({"role": "user", "content": results}));
        }
    }
    bail!("no report after {} turns", opts.max_turns)
}

/// The summary and findings of a `report` call. Some models write the findings into the
/// summary as raw tool-call text (`...</summary>\n<parameter name="findings">[...]`) and leave
/// `findings` empty; those are recovered from the summary. Findings sent as a JSON string are
/// parsed too. Anything else that does not read as findings is an error, never "no problems".
fn read_report(input: &Value) -> std::result::Result<(String, Vec<Finding>), String> {
    let mut summary = input["summary"].as_str().unwrap_or("").to_string();
    let parse = |v: Value| -> std::result::Result<Vec<Finding>, String> {
        serde_json::from_value(v).map_err(|e| format!("findings: {e}"))
    };
    let mut findings = match &input["findings"] {
        Value::Null => Vec::new(),
        Value::String(t) if t.trim().is_empty() => Vec::new(),
        Value::String(t) => parse(serde_json::from_str(t).map_err(|e| format!("findings: {e}"))?)?,
        v => parse(v.clone())?,
    };
    const LEAK: &str = "<parameter name=\"findings\">";
    if let Some(at) = summary.find(LEAK) {
        let rest = &summary[at + LEAK.len()..];
        let leaked = match (rest.find('['), rest.rfind(']')) {
            (Some(a), Some(b)) if b > a => serde_json::from_str::<Value>(&rest[a..=b])
                .map_err(|e| format!("findings written into the summary: {e}"))
                .and_then(parse),
            _ => Err("findings written into the summary, but no list there".to_string()),
        };
        let mut note = "";
        match leaked {
            // both lists: keep every finding once
            Ok(more) => {
                for f in more {
                    if !findings.contains(&f) {
                        findings.push(f);
                    }
                }
            }
            // a broken leak only fails the report when it is all there is; beside readable
            // findings it is dropped, and the summary says so
            Err(e) if findings.is_empty() => return Err(e),
            Err(_) => {
                note = " (Part of the reviewer's findings could not be read and is left out.)"
            }
        }
        summary = summary[..at]
            .trim_end()
            .trim_end_matches("</summary>")
            .trim_end()
            .to_string()
            + note;
    }
    Ok((summary, findings))
}

/// Brug's animation for a review with `n` problems: one bonk per problem, at most five.
const ART: [&str; 6] = [
    include_str!("../assets/brug-0.txt"),
    include_str!("../assets/brug-1.txt"),
    include_str!("../assets/brug-2.txt"),
    include_str!("../assets/brug-3.txt"),
    include_str!("../assets/brug-4.txt"),
    include_str!("../assets/brug-5.txt"),
];
const ART_URL: &str = "https://raw.githubusercontent.com/cykaan/brug/main/assets";

/// One finding, as a comment on its line.
pub fn finding_markdown(f: &Finding) -> String {
    let mut out = format!("**{}** — {}\n\n{}\n", f.severity, f.title, f.body);
    if !f.example.is_empty() {
        out.push_str(&format!("\nExample: {}\n", f.example));
    }
    out.push_str("\n<sub>— brug</sub>\n");
    out
}

/// The review as Markdown, the way a PR comment would show it.
pub fn markdown(r: &Review) -> String {
    markdown_with(r, &[], None)
}

/// The review's main comment. Findings whose index is in `on_diff` are posted on their lines,
/// so here they are only counted. With `files_at` (the address of the repository's files at the
/// head) each other finding links to its line.
pub fn markdown_with(r: &Review, on_diff: &[usize], files_at: Option<&str>) -> String {
    let problems = r
        .findings
        .iter()
        .filter(|f| f.severity != "pre_existing")
        .count();
    let n = problems.min(5);
    let mut out = format!(
        "<img src=\"{ART_URL}/brug-{n}.gif\" alt=\"Brug bonks {problems} villager(s)\" width=\"720\">\n\n"
    );
    out.push_str(&format!("**brug** — {}\n\n", r.summary));
    if r.cut {
        out.push_str("This change is very large: only its first part was reviewed.\n\n");
    }
    if r.findings.is_empty() {
        out.push_str("No problems found.\n");
    }
    if !on_diff.is_empty() {
        out.push_str(&format!(
            "{} finding{} on the changed lines below.\n",
            on_diff.len(),
            if on_diff.len() == 1 { "" } else { "s" }
        ));
    }
    for (i, f) in r.findings.iter().enumerate() {
        if on_diff.contains(&i) {
            continue;
        }
        let mut at = match f.line {
            Some(l) => format!("`{}:{l}`", f.file),
            None => format!("`{}`", f.file),
        };
        if let Some(root) = files_at {
            let line = f.line.map(|l| format!("#L{l}")).unwrap_or_default();
            at = format!("[{at}]({root}/{}{line})", f.file.replace(' ', "%20"));
        }
        out.push_str(&format!(
            "- **{}** {} — {}\n  {}\n",
            f.severity, at, f.title, f.body
        ));
        if !f.example.is_empty() {
            out.push_str(&format!("  Example: {}\n", f.example));
        }
    }
    out.push_str(&format!(
        "\n<details><summary>Brug's club</summary>\n\n```text\n{}```\n</details>\n",
        ART[n]
    ));
    out.push_str(&format!(
        "\n<sub>brug · {} · {} calls, {} tool calls, ${:.4}, {:.0}s</sub>\n",
        r.model, r.usage.calls, r.usage.tool_calls, r.cost_usd, r.seconds
    ));
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_finding_the_reviewer_doubts_is_unsure() {
        let unsure = |body: &str| {
            let f = json!({"file": "a", "severity": "bug", "title": "t", "body": body});
            serde_json::from_value::<Finding>(f).unwrap().is_unsure()
        };
        assert!(unsure("Every PR fails. Unverified: depends on the action."));
        assert!(unsure("I could not check the API's rules."));
        assert!(!unsure("An unverified user can log in."));
        assert!(!unsure(
            "It returns Ok when it could not verify the signature."
        ));
    }

    use super::{cut, numbered, read_report, Finding};
    use serde_json::json;

    #[test]
    fn findings_leaked_into_the_summary_are_recovered() {
        // as posted on cykaan/fl0wers#3: the findings came back inside the summary text
        let input = json!({
            "summary": "Adds a hotel style. One ordering change matters.</summary>\n<parameter name=\"findings\">[{\"file\":\"src/style.rs\",\"line\":1166,\"severity\":\"missed_case\",\"title\":\"t1\",\"body\":\"b1\"},{\"file\":\"src/style.rs\",\"line\":1172,\"severity\":\"nit\",\"title\":\"t2\",\"body\":\"b2\"}]",
            "findings": []
        });
        let (summary, f) = read_report(&input).unwrap();
        assert_eq!(summary, "Adds a hotel style. One ordering change matters.");
        assert_eq!(f.len(), 2);
        assert_eq!((f[0].line, f[1].severity.as_str()), (Some(1166), "nit"));
    }

    #[test]
    fn both_lists_are_merged_and_a_broken_leak_beside_good_findings_is_ignored() {
        let one = json!({"file": "a.rs", "severity": "bug", "title": "t1", "body": "b1"});
        let input = json!({
            "summary": "Short.</summary>\n<parameter name=\"findings\">[{\"file\":\"a.rs\",\"severity\":\"bug\",\"title\":\"t1\",\"body\":\"b1\"},{\"file\":\"a.rs\",\"severity\":\"nit\",\"title\":\"t2\",\"body\":\"b2\"}]",
            "findings": [one.clone()]
        });
        let (summary, f) = read_report(&input).unwrap();
        assert_eq!(summary, "Short.");
        let titles: Vec<&str> = f.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["t1", "t2"]);
        let broken = json!({"summary": "x</summary><parameter name=\"findings\">[{\"file\": ]", "findings": [one]});
        let (summary, f) = read_report(&broken).unwrap();
        assert!(summary.starts_with("x (Part of the reviewer's findings could not be read"));
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn findings_as_a_string_or_missing_are_read() {
        let s = json!({"summary": "x", "findings": "[{\"file\":\"a\",\"severity\":\"bug\",\"title\":\"t\",\"body\":\"b\"}]"});
        assert_eq!(read_report(&s).unwrap().1.len(), 1);
        let none = json!({"summary": "fine"});
        assert_eq!(read_report(&none).unwrap(), ("fine".to_string(), vec![]));
    }

    #[test]
    fn unreadable_findings_are_an_error_not_a_clean_review() {
        assert!(read_report(&json!({"summary": "x", "findings": [{"file": 3}]})).is_err());
        assert!(read_report(&json!({"summary": "x", "findings": "not json"})).is_err());
        let broken = json!({"summary": "x</summary><parameter name=\"findings\">[{\"file\": ", "findings": []});
        assert!(read_report(&broken).is_err());
    }

    #[test]
    fn a_long_diff_is_cut_after_a_whole_line() {
        assert_eq!(cut("ab\ncd\n", 6), ("ab\ncd\n", false));
        assert_eq!(cut("ab\nçd\n", 4), ("ab\n", true)); // the limit falls inside "ç"
        assert_eq!(cut("abcdef", 3), ("", true));
    }

    #[test]
    fn diff_lines_carry_their_number_in_the_new_file() {
        // "--- x" and "+++ y" inside a hunk are a removed and an added line, not file headers.
        let diff = "--- a/a.rs\n+++ b/a.rs\n@@ -10,3 +10,4 @@ fn x()\n a\n--- x\n+++ y\n+c\n d\n\\ No newline at end of file\n@@ -40 +43 @@\n-p\n+q\n--- /dev/null\n+++ b/n.md\n@@ -0,0 +1 @@\n+one\n";
        let want = [
            "       --- a/a.rs",
            "       +++ b/a.rs",
            "       @@ -10,3 +10,4 @@ fn x()",
            "    10  a",
            "       --- x",
            "    11 +++ y",
            "    12 +c",
            "    13  d",
            "       \\ No newline at end of file",
            "       @@ -40 +43 @@",
            "       -p",
            "    43 +q",
            "       --- /dev/null",
            "       +++ b/n.md",
            "       @@ -0,0 +1 @@",
            "     1 +one",
        ];
        assert_eq!(numbered(diff).lines().collect::<Vec<_>>(), want);
    }
}
