---
name: ux-extract
description: This skill should be used when an agent needs to extract structured data from local files, directories, logs, JSON/JSONL/YAML/TOML/XML/HTML/CSV/TSV or stdin using the ux (UniExtract) CLI, or when a task would otherwise be solved with ad-hoc jq, grep, regex or Python parsing scripts. Covers composing the 9-stage pipeline, previewing inputs with --list, selecting files with --path-spec, and interpreting stable JSON diagnostics and 0/1/2 exit codes.
---

# ux-extract

## Overview

`ux` is a single-process, serial Rust CLI that composes jq, XPath and regex stages over one record stream. It writes data only to stdout and one diagnostic per line to stderr, which makes it safe for scripts, CI and agents. Treat the CLI as the only stable interface; do not rely on the Rust library API.

## When to use

- Extract or reshape fields from JSON, JSONL, YAML, TOML, CSV/TSV, XML, HTML or text/log files.
- Pull matches from logs with regex, or select XML/HTML nodes with XPath.
- Select files by structured path before reading them (`--path-spec`), e.g. timestamped dump directories.
- Aggregate across many files, attach provenance with `--with-source`, or preview an input set without opening files.
- Replace a hand-written jq/grep/regex/Python one-liner with a deterministic, diagnosable command.

## Prerequisites

1. Locate the binary: prefer `ux` on PATH; otherwise `target/release/ux` (`ux.exe` on Windows) after `cargo build --release --locked`.
2. Run `python <skill-directory>/scripts/ux_probe.py` from the working directory that contains the target files. Read its JSON report; stop and fix the environment when `ok` is false. The script resolves `ux` on PATH or a local `target/release|debug` build. If Python is unavailable, skip the probe and check by hand instead: `ux --version` and `ux --help` must both succeed, and `--help` must show the `STAGES` and `AGENT CONTRACT` sections.
3. Read `ux --help` for the stage reference when the pipeline syntax is uncertain.

## Workflow

### 1. Preflight

Run the probe script. Never assume a version from `--version`: the working tree can implement the next version's behavior while still reporting the old number. Branch on `--help` and observed behavior instead. The report's `args_file` says whether this ux reads argument files (step 4); when it is `false`, the binary predates `--args-file`: use the inline form and mention the outdated binary in your result.

### 2. Establish the input set first

Run `ux --list <paths>` or `ux --list --path-spec <spec>` and inspect the JSONL inventory. This opens no file contents and needs no `-e`. Add `--no-stdin` in CI or agent loops so a missing path can never block on a terminal.

Choose `--path-spec` when paths themselves carry semantics; read `references/path-spec.md` before writing a spec.

### 3. Compose the pipeline

Pick stages from `references/cli-contract.md` and start from a recipe in `references/recipes.md`. `-e` is one argument: the `|` inside it separates ux stages and must never be interpreted by the shell.

### 4. Execute from an argument file

The recommended form: write the whole command line to a file, one argument per line, and hand ux the path. ux reads the file itself, so no shell can change a quote, a backslash or a `//` path, and the same file runs unchanged under bash, pwsh, Windows PowerShell 5.1 and cmd.exe:

```text
# job.args — one argument per line; blank lines and lines starting with # are skipped
--error-format
json
--input-format
text
--output-format
text
-e
re(r"ERROR: (?<message>.*)") | jq(.message)
app.log
```

```powershell
ux --args-file job.args
```

- Lines are taken verbatim: no escaping, no path conversion; UTF-8 or UTF-16 with a BOM.
- The file is expanded in place: `ux --args-file job.args extra.log` adds an input after it. A flag that appears both in the file and on the command line is an error, not an override. Never nest `--args-file` inside the file.
- Any recipe converts mechanically: each argument of the one-line command goes on its own line, `-e` copied whole.
- Keep `--error-format json` in the file so every stderr line is a parseable object. `--quiet` silences non-result-affecting warnings (encoding fallback, duplicate `--ns`, etc.); result-affecting warnings — skipped/empty/missing inputs and zero matches — always print with `"category":"result_set"`. Keep stdout and stderr separate; never merge them with `2>&1`.

The inline form `ux -e '...'` is for a short pipeline typed by hand in bash, zsh or pwsh 7+ (single quotes around `-e`). Windows PowerShell 5.1 needs `\"` for a literal quote and cmd.exe cannot carry a quoted `-e` at all: there, use the argument file.

### 5. Interpret the result

Read `code` and `exit_code` from stderr, not human wording. Use the decision table in `references/cli-contract.md` when stdout is empty. On `usage` or `query`, fix arguments or pipeline syntax; on `runtime`, `io` or `eval`, inspect the data; on `limit_exceeded`, raise `--max-results` or narrow the input. An `eval` with `stage` `csv` or `tsv` means a record could not become a table row: shape the records with `jq({column: .})`, or fix the columns with `--csv-columns`.

## Hard rules

- Keep stdout as pure data. Do not combine `--with-source` with `--output-format text` (mutually exclusive, `Usage(2)`). With csv/tsv, `--with-source` adds `source_path`, `source_line` and `source_record` columns in front of the data columns (`source_captures` as well under `--path-spec`), so keep data keys from using those names.
- Write the flags out in full: `--input-format` and `--output-format` have no short names. The old `-f` / `-O` are gone (exit 2 with the new spelling in the message), and the stage is `tostring()`; the old stage name `text()` still parses but appears nowhere in the docs, `--help` or diagnostics.
- `--args-file PATH` is the shell-proof way to pass any argument: one argument per line, verbatim; blank lines and lines starting with `#` are skipped; expanded in place so it combines with typed arguments; never nested. Use it whenever the pipeline contains `"`, a backslash, `//`, or when the shell is Windows PowerShell 5.1, cmd.exe or Git Bash / MSYS2 and you are not sure what it does to quotes.
- For a table use `--output-format csv` or `tsv`: one row per object, nothing else can become a row. Pass `--csv-columns a,b,c` whenever the column order matters or the records may not all carry the same keys (data columns only; never a `source_` column); without it the header is the first record's keys, and a record with any other key stops the whole run with `eval`, `stage: csv` (never a silently missing column).
- Specify `--input-format` explicitly for extension-less JSONL, YAML, TOML, CSV/TSV; `--input-format auto` misdetects extension-less JSONL.
- Use `--output-format jsonl` for large inputs; `--output-format json` and `slurp()` buffer everything before the first byte.
- Add `--line-buffered` when a long-lived pipe needs output before EOF.
- Treat `--max-results` as a hard error (exit 1), not a silent truncation.
- Bind XPath prefixes with `--ns PREFIX=URI`; unbound prefixes fail at compile time with `Query(2)`.
- HTML is parsed by html5ever: it inserts an implicit `<tbody>` and lower-cases element and attribute names, so `//table/tr` or `//A` match nothing without an error. Write XPath against the parsed DOM (`//table/tbody/tr`, `//a`, `attr("href")`); check this first when an HTML result is unexpectedly empty.
- On Windows Git Bash / MSYS2, pass the arguments through `--args-file`, or set `MSYS2_ARG_CONV_EXCL='*'`, or use PowerShell; otherwise `//a` inside `-e` becomes a UNC path and XPath silently matches nothing.
- A read error on stdin is never silence: since 0.4.0 it is a `runtime(1)` diagnostic with `rc=1`. An upstream command that exits early is not a read error: it only closes the pipe, so ux sees EOF, processes the complete records it already read and exits 0 (only a record cut off mid-way is reported, as `invalid JSONL record`).
- `rc=0` with empty stdout and empty stderr over stdin means "EOF, no record matched"; that also describes an upstream that failed before writing anything. When completeness matters, read from files or check the upstream exit status (`pipefail`). Over file inputs an empty result always comes with a result-affecting warning that survives `--quiet`: `no input files matched` (no path matched), `no input files left after --fuzzy/--path-regex filtering` (post-filters removed every candidate), or `processed N file(s), 0 results` (files were opened but produced nothing). Each of these warnings ends by naming `--require-match`; add it whenever an empty result must fail, for example in a CI gate.
- When an empty result must fail (a CI gate, or stdin fed by a command that may exit before writing), pass `--require-match`: no results then exits 1 with code `no_match`, whatever the cause, and an empty `--list` fails the same way.
- Do not invent new flags or stages beyond the shipped CLI; the shipped selection surface is `--path-spec`, `--path-regex`/`--root`, and the shipped stages include `captures()` (explicit capture injection) and `check(FILTER)` (per-record assertion).
- Do not silently work around a tool defect or an ambiguous semantic. Report it once per distinct problem (see below), then continue with the documented workaround.

## Reporting problems and questions

`ux` is maintained from public reports: every reproducible bug and every unclear semantic that is filed becomes a fix, a contract-doc sentence, or a release note. When the preflight, `--help`, `references/cli-contract.md` and `--error-format json` still cannot explain what you see, file one report instead of guessing or silently bypassing:

```powershell
python <skill-directory>/scripts/ux_feedback.py report --kind bug --title "..." `
  --summary "..." --command "ux -e ..." --expected "..." --actual "..." --probe
```

If you already wrote the whole report (the four things listed below), pipe it in one step and let the script append environment facts:

```powershell
python <skill-directory>/scripts/ux_feedback.py report --kind bug `
  --title "..." --raw-body - < report.md
```

- `--kind bug` files a GitHub **issue** (reproducible defect: wrong output, wrong exit code, silent drop, contract contradiction).
- `--kind question` files a **Q&A discussion** (semantics, boundaries, "is this intended?").
- Run `ux_feedback.py search --query TEXT` first and comment on an existing report instead of duplicating it.
- The script submits through `gh`; without network or `gh` it writes the full report to `.ux-feedback/outbox/` and prints the exact submit command. Exit code `3` means "prepared, not submitted": hand the file to the human.
- Without Python, file it directly: `gh issue create --repo javenleeCH/uniEtract --label agent-report --title "..." --body-file report.md` for bugs, or open `https://github.com/javenleeCH/uniEtract/discussions/new?category=q-a` for questions.
- Never include credentials, personal data or proprietary file contents. Use a minimal synthetic sample.
- Details and the four things a report must state: `references/feedback.md`. Maintainer-side triage: repository `docs/feedback-loop.md`.

## Bundled resources

| Resource | When to load |
|---|---|
| `scripts/ux_probe.py` | Run at the start of every task; deterministic preflight with a JSON report |
| `scripts/ux_feedback.py` | File a problem report (issue) or usage question (discussion); `search` for duplicates first |
| `scripts/install.py` | Human-only: installs this skill into another agent. Do not run during extraction tasks |
| `INSTALL.md` | Human-only installation guide bundled in the zip. Do not load for extraction tasks |
| `references/feedback.md` | How to write, dedupe and submit a report or question; privacy rules |
| `references/cli-contract.md` | Flags, stages, formats, diagnostics, exit codes, decision table, traps |
| `references/path-spec.md` | Writing or debugging `--path-spec`, captures, pruning, NativeHeap example |
| `references/recipes.md` | Copy-paste commands by input type and task |

## Troubleshooting

- Zero matches with exit 0: re-run `ux --list`, check `--input-format`, and check HTML implicit `tbody` and lowercase tag names. A `empty file (no records)` warning means a 0-byte file was opened (reconcile as empty, not missing); nested named groups in `re:` fragments join captures since 0.4.0.
- `Usage(2)` before any file opens: validate `--path-spec` placeholders and argument combinations.
- `query` / `Query(2)`: check stage names, raw-string delimiters and XPath prefix bindings.
- `invalid pipeline at byte 0: expected stage` or `re requires one quoted string` on a command that reads correctly: the shell changed the quotes before ux saw them (Windows PowerShell 5.1, cmd.exe, Git Bash). Move the command into an argument file and run `ux --args-file`.
- Warning `assumed GB18030`: pass an explicit `--encoding` for deterministic transcoding.
- `rc=1` with partial jsonl output: non-strict mode continues after a file error; inspect the last diagnostic and add `--strict` if partial results are unacceptable. csv/tsv table errors and `--max-results` already stop the whole run on their own.
- `exit 2` saying a spelling "was removed": the command predates the rename. Use the `--input-format` / `--output-format` spelling given in the message.
