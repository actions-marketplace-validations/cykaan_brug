# brug

A small pull-request reviewer. It reads the diff of a pull request, gives it to Claude together
with a few review *skills* (Markdown files in `skills/`), lets Claude read and search the
repository at the PR's head, and prints the problems it found.

```sh
ANTHROPIC_API_KEY=... brug review --repo path/to/repo --base origin/main --head my-branch --title "fix: ..."
```

`--model` picks the model (`claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5`; Haiku with the skills is the default);
`--no-skills` reviews without the skill files.

## Benchmark

`bench/cases.json` holds pull requests whose problems are known (found by an outside reviewer and
fixed), and pull requests where none were found. `brug bench` reviews each one and counts how many
known problems were found, how many other findings came up, and what it cost. The key-phrase match
is only a first pass: every finding is read by hand before it counts.

The skills were written after the known problems were found, so the "with skills" score on this set
is optimistic; new cases are needed to measure them fairly.
