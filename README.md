# brug

A small reviewer for pull requests and pushes. It reads the diff, gives it to Claude together
with a few review *skills* (Markdown files in `skills/`), lets Claude read and search the
repository at that revision, and prints the problems it found.

```sh
ANTHROPIC_API_KEY=... brug review --repo path/to/repo --base origin/main --head my-branch --title "fix: ..."
```

`--model` picks the model (`claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5`; Haiku with the skills is the default);
`--no-skills` reviews without the skill files.

## Review every pull request

Add `ANTHROPIC_API_KEY` as a repository secret, then this workflow as
`.github/workflows/brug.yml`:

```yaml
name: brug
on:
  pull_request:
    types: [opened, synchronize, reopened, ready_for_review]
permissions:
  contents: read
  pull-requests: write
jobs:
  review:
    if: github.event.pull_request.head.repo.full_name == github.repository && !github.event.pull_request.draft
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - uses: cykaan/brug@main
        with:
          anthropic-api-key: ${{ secrets.ANTHROPIC_API_KEY }}
          # Optional: post as the brug-bonks app instead of github-actions.
          app-id: 6220148
          app-private-key: ${{ secrets.BRUG_PRIVATE_KEY }}
```

brug posts one review per push: findings on changed lines become comments on those lines, the
rest go in the review's body, under Brug's animation (one bonked villager per problem).

## Review every push

For a project whose changes go straight to the main branch, let the same workflow run on pushes too:

```yaml
on:
  push:
    branches: [main]
  pull_request:
    types: [opened, synchronize, reopened, ready_for_review]
```

and let the job's condition through for them:

```yaml
    if: github.event_name == 'push' || (github.event.pull_request.head.repo.full_name == github.repository && !github.event.pull_request.draft)
```

brug then reviews all the commits of a push together and comments on the last one. Nits and
problems that were there before are left out, and when nothing remains it posts nothing.

Until `ANTHROPIC_API_KEY` is added to the repository, the action only says so and passes.

Lock files and minified files are left out of the diff, and a diff over 300 KB is cut (the comment
says so).

To review a pull request by hand: `GITHUB_TOKEN=... ANTHROPIC_API_KEY=... brug pr --repo-name owner/name --number 12`
(add `--dry-run` to print the review instead of posting it).

## Benchmark

`bench/cases.json` holds pull requests whose problems are known (found by an outside reviewer and
fixed), and pull requests where none were found. `brug bench` reviews each one and counts how many
known problems were found, how many other findings came up, and what it cost. The key-phrase match
is only a first pass: every finding is read by hand before it counts.

The skills were written after the known problems were found, so the "with skills" score on this set
is optimistic; new cases are needed to measure them fairly.
