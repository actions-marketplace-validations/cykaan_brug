---
name: review-style
description: How to write the review itself. Always loaded.
---

# How to review

- Report only problems you can show with a concrete input, file and line. No style opinions, no "consider adding tests" without naming the case, no praise.
- Never report formatting: line length, wrapping, what `rustfmt`, `prettier` or another formatter would change. You cannot run it, and CI does.
- Before reporting, check the problem is real: read the code around the change (use the tools), find the caller, the helper, the test, the CI file. If you could not verify it, leave it out.
- What the repository cannot show is not a finding: whether a site is up, a repository setting is on, a secret or an account is there, a package is published. The author knows; you do not. A link to a file that is not in the repository is a finding.
- A problem that existed before the change and is not made worse by it is `pre_existing`, not a finding against the change.
- Rank by harm: wrong results and crashes first, then missed cases, then nits. Say which.
- Fewer, correct findings beat many guesses. A false alarm costs the author more time than a missed nit.
- Write plain English, short sentences. For each finding: what is wrong, one input that shows it, what the code does now, what it should do.
