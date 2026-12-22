---
name: tests-and-ci
description: Reviewing the tests added with a change, and whether they will pass in CI on every platform the project runs.
---

# Reviewing tests and CI

## The test must prove the change

- A new test should fail without the change and pass with it. Ask which assertion would fail on the old code. If none would, the test does not cover the fix.
- Fixture files with an expected-findings list: check that every line meant to be reported is listed and every line meant to stay quiet is a real look-alike of the reported ones (same shape, one safe difference). A quiet line that another rule reports will break the fixture test.
- Before you say a test fails, follow its input through the code to the assertion and give the value it gets. If you cannot, leave it out.
- Check line numbers in expected lists after lines were added or moved.

## The test must not depend on the author's machine

- A test that runs the program end to end may need tools that happen to be installed locally: a coding agent, `git`, a shell, a browser, a network. Read the CI workflow (`.github/workflows/*.yml`): what is installed before the tests run? If the program looks for a tool on `PATH` and CI has none, the test fails only in CI. The fix is a stand-in tool and a config or `PATH` the test controls.
- Home folder, current directory, time zone, locale, terminal width and colour: tests that read them should set them (`HOME`, `NO_COLOR`, a temp dir) like the other tests in the file do.
- Windows: paths with `\`, drive letters, `canonicalize` returning `\\?\` paths, `sh` not existing, line endings. If CI runs Windows, a test that builds a shell command or compares paths needs a Windows branch.
- Order and time: tests that depend on the clock, on file system order or on parallel test runs sharing a folder.

## Rust specifics

- `cargo clippy --all-targets -- -D warnings` usually runs in CI. Report a lint only when you can name it and the code clearly matches it, such as an unused import in test-only code or a `#[cfg]` branch only built on one OS.
- Integration tests run the built binary (`env!("CARGO_BIN_EXE_name")`); they see the real environment unless the test sets it.

## What to write

Name the CI job or platform that would fail, the reason, and the smallest change to the test that removes the dependency.
