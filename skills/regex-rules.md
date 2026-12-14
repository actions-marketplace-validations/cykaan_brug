---
name: regex-rules
description: Reviewing a change to a regular expression that detects something in source code or text (a linter, scanner or detector rule).
---

# Reviewing a detection regex

A detector rule is wrong in two ways: it misses a real case (false negative) or it reports a safe one (false positive). For every changed pattern, try to build one input of each kind before accepting it.

## Where the match starts

- `\b` needs a word character on one side and a non-word character on the other. After an escape sequence written in source (`"a\nTOKEN"`), the `n` and the first letter of the token are both word characters, so `\bTOKEN` misses it. Check whether the target can follow `\n`, `\r`, `\t` written as two characters.
- When the pattern consumes a prefix to find the start (`(?:\\[nrt]|\b)(TOKEN)`), the value that is reported or masked must be a capture group, not the whole match.
- A name prefix such as `(?:\b|_)token` also starts inside longer names (`reset_token`, `tokenCount`). Check what the exemption list does with each.

## Where the match ends

- `[^\n]*` or `.*` between a name and a call runs to the end of the line. Ask: can a second statement (`;`), a second array or object entry (`,` / `=>`), or a second attribute sit on the same line? Then a safe value on the left can be reported because of an unsafe call on the right, and an exemption that discards the first match can swallow a real finding after it, because the scanner resumes after the match end.
- Bound the gap to the construct it means: one statement (`[^;\n]`), one entry (stop at the next `=>` or `,`), one tag (`[^<>]`), one call (balanced parentheses are not possible in most regex engines; say what is approximated).
- A trailing check written as a consumed character (`(?:[^A-Za-z0-9]|\z)`) eats the first character of the next token, so two adjacent tokens are not both found. Prefer a look-ahead or a separate boundary check.

## Case

- Languages and formats where names ignore case: PHP function names, HTML tag and attribute names, SQL keywords, Windows paths, HTTP header names. A pattern written in lower case misses `RAND(`, `<SPAN CLASS=`, `SELECT`. Ask whether the target is case-insensitive in the language, then whether the pattern is.
- The opposite mistake: a case-insensitive flag added to a whole pattern makes it match things it should not, for example `className` vs a JSX component, or `data-CLASS` as if it were `class`.
- Values usually keep their case even where names do not: `id=SR-ONLY` is not the class `sr-only`. A normaliser that lowers names must not lower values, quoted or unquoted.

## Names vs values vs substrings

- A test like `/\bsr-only\b/.test(attrs)` on the whole attribute string also matches an attribute *name* (`data-sr-only="false"`) or text inside another attribute. Test the value of the one attribute meant.
- `(?:class|className)\s*=` without a left boundary also matches `data-class=`; add `(?<![\w-])` or equivalent. Keep forms that are really the attribute (Vue `:class`).
- Comments and string literals: does the rule fire inside them? Should it?

## Scope of a normaliser or helper

- When a change routes code through a shared helper (lower-casing, unescaping, stripping comments), list the file types the helper accepts and the file types the rule runs on. A type that reaches the rule but not the helper (`.html.erb`, `.blade.php`, `.cshtml`) silently keeps the old behaviour.
- A helper change affects every rule that calls it. Look for another rule whose check assumed the old output (a role check that only accepts lower case after the helper stops lowering values).

## What to write

For each problem give one concrete input line, what the rule does with it now, and what it should do.
