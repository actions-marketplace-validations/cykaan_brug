mod git;
mod github;
mod review;
mod said;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "brug", about = "Review a pull request's diff with Claude")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(clap::Args, Clone)]
struct Common {
    /// claude-haiku-5-5, claude-sonnet-5-6 or claude-opus-5-6
    #[arg(long, default_value = "claude-haiku-5-5")]
    model: String,
    /// Folder of skill files (Markdown) loaded into the system prompt.
    #[arg(long, default_value = "skills")]
    skills: PathBuf,
    /// Review without any skill files.
    #[arg(long)]
    no_skills: bool,
    #[arg(long, default_value_t = 16)]
    max_turns: usize,
    #[arg(long, default_value_t = 20)]
    context: usize,
}

#[derive(Subcommand)]
enum Cmd {
    /// Review base...head in a repository and print the findings.
    Review {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        base: String,
        #[arg(long, default_value = "HEAD")]
        head: String,
        #[arg(long, default_value = "")]
        title: String,
        /// Print JSON instead of Markdown.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Review a GitHub pull request and post the review on it. Inside GitHub Actions the PR
    /// comes from the event; elsewhere pass --repo-name and --number. Needs GITHUB_TOKEN.
    Pr {
        /// The checked-out repository (it needs the PR's base and head commits).
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// owner/name, when not running in GitHub Actions.
        #[arg(long, requires = "number")]
        repo_name: Option<String>,
        #[arg(long, requires = "repo_name")]
        number: Option<u64>,
        /// Print the review instead of posting it.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Review the commits of a push and, if there are problems, comment on its last commit. Only
    /// inside GitHub Actions, on a `push` event. Needs GITHUB_TOKEN.
    Push {
        /// The checked-out repository, with its history.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Print the review instead of posting it.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Run every case of a benchmark file and write the reviews and a score.
    Bench {
        #[arg(long, default_value = "bench/cases.json")]
        cases: PathBuf,
        /// Folder that holds the repositories named in the cases.
        #[arg(long)]
        repos: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Only cases whose id contains this text.
        #[arg(long)]
        only: Option<String>,
        #[command(flatten)]
        common: Common,
    },
}

#[derive(Deserialize)]
struct Case {
    id: String,
    repo: String,
    base: String,
    head: String,
    title: String,
    bugs: Vec<Bug>,
}

#[derive(Deserialize)]
struct Bug {
    id: String,
    keys: Vec<String>,
}

fn load_skills(dir: &Path) -> Result<String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading skills from {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    files.sort();
    let mut out = String::from("# Review skills\n\nUse the skills that fit the change.\n");
    for f in files {
        out.push_str("\n\n");
        out.push_str(&std::fs::read_to_string(&f)?);
    }
    Ok(out)
}

fn options(c: &Common, title: &str) -> Result<review::Options> {
    Ok(review::Options {
        model: c.model.clone(),
        skills: if c.no_skills {
            String::new()
        } else {
            load_skills(&c.skills)?
        },
        title: title.to_string(),
        max_turns: c.max_turns,
        context_lines: c.context,
        said: String::new(),
    })
}

fn history_hint(repo: &Path) -> String {
    format!(
        "{} does not have the commits to compare: in GitHub Actions, give actions/checkout `fetch-depth: 0`",
        repo.display()
    )
}

/// A review that could not be posted is paid for all the same: leave it in the log.
fn keep_on_error(posted: Result<()>, r: &review::Review) -> Result<()> {
    if posted.is_err() {
        eprintln!("the review could not be posted; here it is:\n");
        eprintln!("{}", review::markdown(r));
    }
    posted
}

/// Take out what the reviewer only guessed, and name it in the log so nothing goes missing unseen.
fn leave_out_guesses(r: &mut review::Review) {
    r.findings.retain(|f| {
        let guess = f.is_unsure() || f.is_format_guess();
        if guess {
            // quoted, so a title cannot start a line of its own that GitHub reads as a command
            eprintln!("left out as a guess: {:?} {:?}", f.file, f.title);
        }
        !guess
    });
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Review {
            repo,
            base,
            head,
            title,
            json,
            common,
        } => {
            let r = review::review(
                &git::Repo::new(&repo, &head)?,
                &base,
                &options(&common, &title)?,
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
            } else {
                print!("{}", review::markdown(&r));
            }
        }
        Cmd::Pr {
            repo,
            repo_name,
            number,
            dry_run,
            common,
        } => {
            let pr = match (repo_name, number) {
                (Some(name), Some(n)) => github::fetch(&name, n)?,
                _ => github::from_event()?,
            };
            let git = git::Repo::new(&repo, &pr.head).with_context(|| history_hint(&repo))?;
            // GitHub shows three lines around each change, and takes comments only there
            let shown = git.diff(&pr.base, 3).with_context(|| history_hint(&repo))?;
            if shown.is_empty() {
                eprintln!("no change to review (lock files and minified files are left out)");
                return Ok(());
            }
            // Without the earlier reviews this one is only longer than it has to be.
            let earlier = github::earlier(&pr.owner_repo, pr.number, &git).unwrap_or_else(|e| {
                eprintln!("earlier reviews could not be read ({e:#}); findings may repeat");
                None
            });
            let said = earlier.clone().unwrap_or_default();
            let mut opts = options(&common, &pr.title)?;
            if !said.is_empty() {
                opts.said = said::for_model(&said);
            }
            let mut r = review::review(&git, &pr.base, &opts)?;
            let reported = r.findings.len();
            leave_out_guesses(&mut r);
            // the summary was written with the guesses in mind: do not let it contradict the list
            if r.findings.is_empty() && reported > 0 {
                r.summary = "Read the change; only guesses came up, and they are left out.".into();
            }
            let found = r.findings.len();
            r.findings.retain(|f| !said::is_repeat(f, &said));
            let repeats = found - r.findings.len();
            if dry_run {
                print!("{}", review::markdown(&r));
            } else if r.findings.is_empty() && earlier.is_some() {
                eprintln!(
                    "nothing new since the last review ({repeats} repeated), ${:.4}: no comment",
                    r.cost_usd
                );
            } else {
                keep_on_error(github::post(&pr, &r, &shown, repeats), &r)?;
                eprintln!(
                    "posted: {} finding(s), ${:.4}",
                    r.findings.len(),
                    r.cost_usd
                );
            }
        }
        Cmd::Push {
            repo,
            dry_run,
            common,
        } => {
            let Some(push) = github::push_from_event()? else {
                eprintln!("the branch was deleted: nothing to review");
                return Ok(());
            };
            let git = git::Repo::new(&repo, &push.head)?;
            let Some(base) = git.push_base(&push.before) else {
                if git.has_parent() {
                    bail!("{}", history_hint(&repo));
                }
                eprintln!("the first commit of the repository: nothing to compare it with");
                return Ok(());
            };
            if git.diff(&base, 0)?.is_empty() {
                eprintln!("no change to review");
                return Ok(());
            }
            let said = github::earlier_on_push(&push, &git).unwrap_or_else(|e| {
                eprintln!(
                    "the pull request's reviews could not be read ({e:#}); findings may repeat"
                );
                Vec::new()
            });
            let mut opts = options(&common, &push.title)?;
            if !said.is_empty() {
                opts.said = said::for_model(&said);
            }
            let mut r = review::review(&git, &base, &opts)?;
            // Every comment sends an email: only problems this push made are worth one.
            r.findings
                .retain(|f| f.severity != "nit" && f.severity != "pre_existing");
            leave_out_guesses(&mut r);
            r.findings.retain(|f| !said::is_repeat(f, &said));
            if dry_run {
                print!("{}", review::markdown(&r));
            } else if r.findings.is_empty() {
                eprintln!("nothing new to report, ${:.4}: no comment", r.cost_usd);
            } else {
                keep_on_error(github::post_on_commit(&push, &r), &r)?;
                eprintln!(
                    "posted: {} finding(s), ${:.4}",
                    r.findings.len(),
                    r.cost_usd
                );
            }
        }
        Cmd::Bench {
            cases,
            repos,
            out,
            only,
            common,
        } => {
            let cases: Vec<Case> = serde_json::from_str(&std::fs::read_to_string(&cases)?)?;
            std::fs::create_dir_all(&out)?;
            let mut rows = Vec::new();
            let (mut found, mut total, mut extra, mut cost) = (0, 0, 0, 0.0);
            for case in cases
                .iter()
                .filter(|c| only.as_ref().is_none_or(|o| c.id.contains(o.as_str())))
            {
                eprintln!("{} {} ...", common.model, case.id);
                let repo = git::Repo::new(&repos.join(&case.repo), &case.head)?;
                let r = match review::review(&repo, &case.base, &options(&common, &case.title)?) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("  failed: {e:#}");
                        rows.push(json!({"case": case.id, "error": format!("{e:#}")}));
                        continue;
                    }
                };
                std::fs::write(
                    out.join(format!("{}.json", case.id)),
                    serde_json::to_string_pretty(&r)?,
                )?;
                std::fs::write(out.join(format!("{}.md", case.id)), review::markdown(&r))?;
                // A finding matches a known bug when its text holds one of the bug's key phrases.
                // This is a first pass; every result is read by hand before it counts.
                let texts: Vec<String> = r
                    .findings
                    .iter()
                    .filter(|f| f.severity != "pre_existing")
                    .map(|f| format!("{} {} {}", f.title, f.body, f.example).to_lowercase())
                    .collect();
                let mut used = vec![false; texts.len()];
                let mut hit = Vec::new();
                for bug in &case.bugs {
                    if let Some(i) = texts
                        .iter()
                        .position(|t| bug.keys.iter().any(|k| t.contains(&k.to_lowercase())))
                    {
                        used[i] = true;
                        hit.push(bug.id.clone());
                    }
                }
                let unmatched = used.iter().filter(|u| !**u).count();
                found += hit.len();
                total += case.bugs.len();
                extra += unmatched;
                cost += r.cost_usd;
                eprintln!(
                    "  {}/{} known bugs, {} other findings, ${:.4}",
                    hit.len(),
                    case.bugs.len(),
                    unmatched,
                    r.cost_usd
                );
                rows.push(json!({
                    "case": case.id, "known": case.bugs.len(), "found": hit, "other_findings": unmatched,
                    "cost_usd": r.cost_usd, "seconds": r.seconds, "usage": r.usage
                }));
            }
            let summary = json!({
                "model": common.model, "skills": !common.no_skills,
                "known_bugs_found": found, "known_bugs": total, "other_findings": extra,
                "cost_usd": cost, "cases": rows
            });
            std::fs::write(
                out.join("summary.json"),
                serde_json::to_string_pretty(&summary)?,
            )?;
            println!(
                "{} skills={} found {found}/{total} known bugs, {extra} other findings, ${cost:.4}",
                common.model, !common.no_skills
            );
        }
    }
    Ok(())
}
