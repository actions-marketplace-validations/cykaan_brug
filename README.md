# brug

A small pull-request reviewer. It reads the diff of a pull request, gives it to Claude together
with a few review *skills* (Markdown files in `skills/`), lets Claude read and search the
repository at the PR's head, and prints the problems it found.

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
          # Optional: post as the brug-review app instead of github-actions.
          app-id: 6220148
          app-private-key: ${{ secrets.BRUG_PRIVATE_KEY }}
```

brug posts one review per push: findings on changed lines become comments on those lines, the
rest go in the review's body, under Brug's animation (one bonked villager per problem).

To review a pull request by hand: `GITHUB_TOKEN=... ANTHROPIC_API_KEY=... brug pr --repo-name owner/name --number 12`
(add `--dry-run` to print the review instead of posting it).

## Benchmark

`bench/cases.json` holds pull requests whose problems are known (found by an outside reviewer and
fixed), and pull requests where none were found. `brug bench` reviews each one and counts how many
known problems were found, how many other findings came up, and what it cost. The key-phrase match
is only a first pass: every finding is read by hand before it counts.

The skills were written after the known problems were found, so the "with skills" score on this set
is optimistic; new cases are needed to measure them fairly.
