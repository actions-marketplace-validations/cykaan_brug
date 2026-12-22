<p align="center">
  <img src="assets/logo.png" alt="Brug Bonks: one big B shared by the two words, in shaded red dots" width="300">
</p>

<h1 align="center">brug</h1>

<p align="center"><em>Brug bald. Brug have stick.<br>
Brug read your code, and Brug not mad. Only bonk.</em></p>

<p align="center"><strong>Every bug costs a villager a bonk.</strong><br>
<b>Hatayı bulur, köylüye vurur.</b> A small code reviewer for GitHub. It reads each push and each pull
request with Claude, looks things up in your repository before it speaks, and comments on the line
that is wrong. One villager gets bonked per problem. When there is nothing to say about a push, it says
nothing.</p>

<p align="center">
  <a href="https://github.com/cykaan/brug/actions/workflows/brug.yml"><img alt="Reviewed by brug" src="https://github.com/cykaan/brug/actions/workflows/brug.yml/badge.svg"></a>
  <a href="#license"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="#made-in-türkiye"><img alt="Made in Türkiye" src="https://img.shields.io/badge/made%20in-T%C3%BCrkiye-e30a17"></a>
</p>

```yaml
- uses: cykaan/brug@v1
  with:
    anthropic-api-key: ${{ secrets.ANTHROPIC_API_KEY }}
```

![Brug walks up to three villagers, bonks each on the head and collects the gold they drop](assets/brug-3.gif)

*Three problems, three bonks. This is the top of a real review comment.*

## A real run

A pull request with two mistakes put in on purpose ([#2](https://github.com/cykaan/brug/pull/2)):

```python
for number, unit in re.findall(r"(\d)([hms])", text):
```

> **bug**: Regex only reads one digit per number, so "1h30m" parses as 3600 seconds
>
> Example: parse("1h30m") returns 3600; parse("12m") returns 120. Expected 5400 and 720.

Both mistakes found, each on its own line, for $0.0010.

## What it costs

You pay Anthropic for the Claude API under your own key; brug itself is free. These numbers are from the 261
reviews brug did in three repositories between 14 and 17 December 2026, with the default model. By size, for
the 82 of them that were pushes to the main branch:

| Lines changed in the push | Usual cost (median) | Nine in ten cost less than |
| --- | --- | --- |
| up to 50 | $0.001 | $0.013 |
| 51 to 200 | $0.007 | $0.011 |
| 201 to 500 | $0.012 | $0.023 |
| 501 to 1,000 | $0.013 | $0.031 |
| more than 1,000 | $0.015 | $0.031 |

The dearest of all 261 was $0.061. Over a month, at the average of $0.0136 a review:

| Pushes and pull request updates a day | About, per month |
| --- | --- |
| 5 | $2 |
| 20 | $8 |
| 50 | $20 |
| 150 (two projects with AI agents pushing all day) | $61 |

Haiku's price per token is five times as high for a request over 100,000 tokens, which only a very large
change reaches. Until 22 December 2026 brug did not count that, so the largest reviews above may have cost
more than shown.

Other models cost more. In the benchmark below a review came to about $0.004 with Haiku, $0.06 with Sonnet
and $0.22 with Opus. Every review comment ends with what it cost, and a push with no findings has its cost
in the Actions log.

GitHub runs brug for free in public repositories. In private ones each run uses some of your plan's Actions
minutes. The program is one 2.4 MB file, built once and then cached.

## How good is it?

Good enough to be worth a cent, not good enough to replace you. On 13 pull requests with 14 known
problems, every finding read by hand:

| Model | Known problems found | Findings on the 6 clean ones | Cost for all 13 |
| --- | --- | --- | --- |
| **Haiku 5.5** (default) | 5 of 14 | 0 | $0.05 |
| Sonnet 5.5 | 6 of 14 | 3 | $0.72 |
| Opus 5.5 | 8 of 14 | 0 | $2.82 |

Haiku found 6 when the test was repeated two days later, so read these as "about". The review skills were
written after these problems were known, which flatters the numbers. The whole story:
[`bench/RESULTS-2026-12-14.md`](bench/RESULTS-2026-12-14.md).

## What it does

- **Reads before it talks.** Claude gets the diff and can open files, list folders and search the
  repository at that exact revision, to find the caller, the helper or the test.
- **Comments where it hurts.** On a pull request, findings land on the changed lines and the rest go in
  the summary. On a push, one comment on the last commit links to each line.
- **Keeps quiet.** On a push, nits and problems that were there before are left out, and a clean push
  gets no comment. Findings brug could not check itself are never posted, nor
  are guesses at what a code formatter would say. When a pull request gets new
  commits or is merged, what brug said before is not said again, and if there is nothing new there is no comment.
- **Shows an input that breaks it.** A finding says what goes in, what comes out and what should have.
- **Learns from plain text.** What it knows about reviewing is in [`skills/`](skills): four short Markdown
  files on regular expressions, tests and CI, paths and shell, and how to write a review.
- **Skips the noise.** Lock files and minified files are left out. When a diff is over
  300 KB, short files are still read whole and the longest are cut; the comment names them.
- **Never passes a broken review as clean.** An answer that was cut or cannot be read is asked for again,
  and if that fails, the run fails.
- **Bonks.** Up to five villagers, drawn in text characters by [`scripts/animate.py`](scripts/animate.py).

| Nothing wrong | One problem | Five or more |
| --- | --- | --- |
| ![](assets/brug-0.gif) | ![](assets/brug-1.gif) | ![](assets/brug-5.gif) |

## Install

1. Get a [Claude API key](https://platform.claude.com/settings/keys) and add it to your repository as a
   secret named `ANTHROPIC_API_KEY` (Settings > Secrets and variables > Actions).
2. Save this as `.github/workflows/brug.yml`:

```yaml
name: brug
on:
  push:
    branches: [main]
  pull_request:
    types: [opened, synchronize, reopened, ready_for_review]
permissions:
  contents: write # to comment on commits; "read" is enough for pull requests only
  pull-requests: write
jobs:
  review:
    if: >-
      github.event_name == 'push' ||
      (github.event.pull_request.head.repo.full_name == github.repository && !github.event.pull_request.draft)
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - uses: cykaan/brug@v1
        with:
          anthropic-api-key: ${{ secrets.ANTHROPIC_API_KEY }}
```

Leave out the `push` part if your changes always come as pull requests. Until the key is there, brug
passes without reviewing. What to expect on the bill: [What it costs](#what-it-costs).

| Option | What it is for |
| --- | --- |
| `model` | `claude-haiku-5-5` (default), `claude-sonnet-5-6` or `claude-opus-5-6` |
| `app-id`, `app-private-key` | post under the name and picture of a GitHub App of your own, instead of github-actions |

## Commands

On your own computer, with [Rust](https://rustup.rs) installed:

```sh
git clone https://github.com/cykaan/brug && cd brug && cargo build --release
```

```text
brug review --repo <path> --base origin/main      review a branch and print the findings
brug pr --repo-name owner/name --number 12        review a pull request and post it
brug pr ... --dry-run                             the same, printed instead of posted
brug bench --repos <path> --out <path>            the benchmark above
```

All need `ANTHROPIC_API_KEY`; `pr` also needs `GITHUB_TOKEN` and a clone that has the pull request's commits.
Run them from the brug folder, or say where the skills are with `--skills <path>/skills`.

## What it won't do

- **It won't find everything.** See the table above. Keep your tests and your own eyes.
- **It won't change your code.** It comments; you decide.
- **It won't run your code.** It reads, so what only shows when running can slip past.
- **It won't review pull requests from forks.** GitHub does not give them your secrets.
- **It isn't private by magic.** The diff and the files it opens are sent to the Claude API under your key.

If Brug bonked an innocent villager, [open an issue](https://github.com/cykaan/brug/issues) with a link to
the comment. Wrong findings are the most useful thing you can send.

## Standing on

[Claude](https://platform.claude.com/docs) by Anthropic, which does the reading.
[CodeRabbit](https://www.coderabbit.ai), whose reviews showed how useful a comment on the right line is, and
whose findings are the known problems in the benchmark.

## Made in Türkiye

Made in Türkiye 🇹🇷 by [Kaan](https://github.com/cykaan) ([@themightybok](https://x.com/themightybok)),
who also makes [Fl0wers](https://github.com/cykaan/fl0wers) (real cities as game levels),
[kımıltı](https://github.com/cykaan/kimilti) (motion for `.glb` scenes) and
[Sculta-TR](https://github.com/cykaan/sculta-tr) (3D modelling for agents, Turkish first).
Brug reviews the first two on every push.

## License

[MIT](LICENSE). Use it in any project, open or closed.

© 2026 Kaan and the brug contributors.
