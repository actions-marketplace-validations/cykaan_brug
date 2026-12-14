---
name: paths-and-shell
description: Reviewing code that prints, shortens, quotes or expands file paths, or builds shell commands.
---

# Reviewing paths and shell text

## Shortening and expanding

- A function that turns the home folder into `~` must decide on the real path, not on the string it produced. A relative path literally named `~` (or `~/x`) is not the home folder; after shortening it looks the same as one.
- Round trip: `expand(shorten(p)) == p` for the home folder itself, a folder inside it, a folder outside it, a folder named `~`, and an empty home.
- Prefix checks on paths should compare components (`Path::strip_prefix`), not strings: `/home/kaan2` starts with the string `/home/kaan`.

## Quoting for a shell

- `~` and `$` only expand outside quotes. Leaving `~/` outside the quotes is how a home path stays expandable; leaving a whole value unquoted because it "looks plain" is how a literal `~`, `*`, space or `'` gets interpreted.
- Single quotes cannot contain a single quote; the escape is `'\''`.
- Text that will be pasted into a terminal by a person counts as a shell command too.

## Building commands

- A value joined into a command string (`"ls " + dir`, `format!("ls {dir}")`, `$"cmd /c {x}"`) runs as shell code if it reaches `sh -c`, `cmd /c`, `system`, `exec`, `popen`, backticks. Prefer passing arguments as a list.
- A program name taken from config or `PATH` lookups: what happens when it is missing, and is the error clear?

## What to write

Give the concrete path or value, the text the code produces, and what a shell would do with it.
