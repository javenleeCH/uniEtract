#!/usr/bin/env python3
"""Keep the documented test inventory equal to what cargo really runs.

The table under "Rust 测试共 **N 项**" in docs/cli-design.md is the single
source of truth for the test inventory. This script asks cargo which test
executables `--all-targets` would run, lists each one (no test body executes),
groups the counts by source location and compares them with that table row by
row. Nothing is hard-coded here, so adding a test means updating one table,
and a new test file cannot go undocumented.

    python .github/scripts/check_test_count.py            # verify (CI)
    python .github/scripts/check_test_count.py --write    # refresh the numbers
    python .github/scripts/check_test_count.py --selftest # offline parser check

Invoked through argv only (no shell quoting, no third-party deps), so it
behaves the same under bash and pwsh.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DOC = ROOT / "docs" / "cli-design.md"

# "23 tests, 0 benchmarks" — libtest's summary line under `--list`.
SUMMARY = re.compile(r"^(\d+) tests?, \d+ benchmarks?")
LISTED = re.compile(r": test$")
# The docs line reads "Rust 测试共 **182 项**：" — the unit sits inside the bold.
TOTAL = re.compile(r"^Rust 测试共 \*\*(\d+) 项\*\*：")
TOTAL_SUB = re.compile(r"^(Rust 测试共 \*\*)\d+( 项\*\*：)")
ROW = re.compile(r"^(\| `([^`]+)`[^|]*\| )(\d+)( \|)")


# ---------------------------------------------------------------- cargo side


def location_of(src_path):
    """Map a target's source path to the location used in the docs table:
    anything under src/ is `src/*` (inline unit tests), tests keep their path."""
    try:
        relative = os.path.relpath(os.path.normcase(src_path), os.path.normcase(str(ROOT)))
    except ValueError:  # different drives on Windows
        relative = None
    if relative is None or relative.startswith(".."):
        return Path(src_path).as_posix()
    relative = relative.replace("\\", "/")
    return "src/*" if relative.startswith("src/") else relative


def parse_artifacts(text):
    """[(executable, location)] for every test target, from cargo's JSON
    `--message-format` output. Dependencies are compiled too, but their
    artifacts are not test builds and are skipped."""
    found = []
    for line in text.splitlines():
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") != "compiler-artifact" or not message.get("executable"):
            continue
        if not message.get("profile", {}).get("test"):
            continue
        found.append((message["executable"], location_of(message["target"]["src_path"])))
    return found


def parse_listing(text):
    """Test count of one binary's `--list` output. libtest prints a summary
    line; should a future libtest drop it, fall back to counting the names."""
    for line in text.splitlines():
        summary = SUMMARY.match(line.strip())
        if summary:
            return int(summary.group(1))
    return sum(1 for line in text.splitlines() if LISTED.search(line))


def actual_counts():
    run = subprocess.run(
        ["cargo", "test", "--all-targets", "--locked", "--no-run", "--message-format=json"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if run.returncode != 0:
        print(run.stderr[-2000:])
        return None
    counts = {}
    for executable, location in parse_artifacts(run.stdout):
        listed = subprocess.run(
            [executable, "--list"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
        )
        if listed.returncode != 0:
            print(f"{location}: `{executable} --list` exited {listed.returncode}")
            print(listed.stderr[-2000:])
            return None
        counts[location] = counts.get(location, 0) + parse_listing(listed.stdout)
    return counts


# ------------------------------------------------------------------ doc side


def read_doc():
    # newline="" keeps the file's own line endings untouched.
    with open(DOC, encoding="utf-8", newline="") as handle:
        return handle.read()


def parse_doc(text):
    """[(line index, location, count)] for the rows of the docs table, or
    None when the table cannot be found. Only the contiguous table right
    below the "Rust 测试共" line counts."""
    lines = text.split("\n")
    total = next((i for i, line in enumerate(lines) if TOTAL.match(line)), None)
    if total is None:
        return None
    index = total + 1
    while index < len(lines) and not lines[index].startswith("|"):
        index += 1  # blank line, then the table header
    rows = []
    while index < len(lines) and lines[index].startswith("|"):
        match = ROW.match(lines[index])
        if match:
            rows.append((index, match.group(2), int(match.group(3))))
        index += 1
    return rows


def documented_total(text):
    for line in text.split("\n"):
        match = TOTAL.match(line)
        if match:
            return int(match.group(1))
    return None


def compare(actual, rows):
    """Return (errors, structural). `structural` is True when a row is missing
    or stale, which --write cannot fix on its own."""
    errors, structural = [], False
    shown = {location: count for _, location, count in rows}
    for location, count in actual.items():
        if location not in shown:
            errors.append(
                f"no row for `{location}` in the docs/cli-design.md test table; add one, then run --write"
            )
            structural = True
        elif shown[location] != count:
            errors.append(f"`{location}`: docs say {shown[location]}, cargo reports {count}")
    for location in shown:
        if location not in actual:
            errors.append(f"docs list `{location}`, but cargo built no such test binary")
            structural = True
    return errors, structural


def write_doc(actual, rows):
    lines = read_doc().split("\n")
    for index, location, _ in rows:
        lines[index] = ROW.sub(
            lambda m: f"{m.group(1)}{actual[location]}{m.group(4)}", lines[index], count=1
        )
    for index, line in enumerate(lines):
        if TOTAL.match(line):
            lines[index] = TOTAL_SUB.sub(
                lambda m: f"{m.group(1)}{sum(actual.values())}{m.group(2)}", line, count=1
            )
            break
    with open(DOC, "w", encoding="utf-8", newline="") as handle:
        handle.write("\n".join(lines))
    print(f"updated {DOC.relative_to(ROOT).as_posix()}: {sum(actual.values())} tests")


def selftest():
    lib = str(ROOT / "src" / "lib.rs")
    artifacts = "\n".join(
        [
            "   Compiling ux v0.0.0",
            json.dumps(
                {
                    "reason": "compiler-artifact",
                    "profile": {"test": True},
                    "executable": "/t/deps/uniextract-1",
                    "target": {"kind": ["lib"], "src_path": lib},
                }
            ),
            json.dumps(
                {
                    "reason": "compiler-artifact",
                    "profile": {"test": False},
                    "executable": "/t/deps/assert_cmd-1",
                    "target": {"kind": ["lib"], "src_path": "/reg/assert_cmd/src/lib.rs"},
                }
            ),
            json.dumps(
                {
                    "reason": "compiler-finished",
                    "profile": {"test": True},
                    "executable": "/t/deps/ignored",
                    "target": {"src_path": lib},
                }
            ),
            json.dumps(
                {
                    "reason": "compiler-artifact",
                    "profile": {"test": True},
                    "executable": "/t/deps/cli-1",
                    "target": {"kind": ["test"], "src_path": str(ROOT / "tests" / "cli.rs")},
                }
            ),
        ]
    )
    doc = (
        "## 7. 测试与门禁\n\n"
        "Rust 测试共 **95 项**：\n\n"
        "| 位置 | 项数 | 覆盖 |\n|---|---|---|\n"
        "| `src/*` 内嵌单测 | 93 | unit |\n"
        "| `tests/cli.rs` | 2 | end to end |\n\n"
        "工程门禁：\n\n| `later.rs` | 99 | not part of the table |\n"
    )
    expected = {"src/*": 93, "tests/cli.rs": 2}
    rows = parse_doc(doc)
    checks = [
        (
            parse_artifacts(artifacts) == [("/t/deps/uniextract-1", "src/*"), ("/t/deps/cli-1", "tests/cli.rs")],
            "test executables are picked out of cargo's JSON",
        ),
        (parse_listing("a: test\nb: test\n\n2 tests, 0 benchmarks\n") == 2, "summary line"),
        (parse_listing("a: test\nb: test\nc: test\n") == 3, "listed names without a summary"),
        (parse_doc(doc) is not None, "table header is found"),
        (documented_total(doc) == 95, "documented total"),
        ([(loc, n) for _, loc, n in rows or []] == [("src/*", 93), ("tests/cli.rs", 2)], "doc rows"),
        (compare(expected, rows or []) == ([], False), "matching inventory"),
        (
            compare({"src/*": 94, "tests/cli.rs": 2}, rows)[0]
            == ["`src/*`: docs say 93, cargo reports 94"],
            "count mismatch is reported and writable",
        ),
        (
            compare({"src/*": 93, "tests/new.rs": 2}, rows)[1] is True,
            "a new test file needs a row first",
        ),
        (parse_doc("no table here") is None, "missing table"),
    ]
    failed = [name for ok, name in checks if not ok]
    for name in failed:
        print(f"selftest failed: {name}")
    print(f"selftest {'FAILED' if failed else 'OK'} ({len(checks)} checks)")
    return 1 if failed else 0


def main():
    argv = sys.argv[1:]
    if argv == ["--selftest"]:
        return selftest()
    write = argv == ["--write"]
    if argv and not write:
        print("usage: check_test_count.py [--write | --selftest]")
        return 2

    actual = actual_counts()
    if actual is None:
        return 1
    text = read_doc()
    rows = parse_doc(text)
    if not rows:
        print("docs/cli-design.md has no 'Rust 测试共 **N 项**' table to compare against")
        return 1

    errors, structural = compare(actual, rows)
    if structural:
        for error in errors:
            print(f"test inventory: {error}")
        return 1
    if write:
        write_doc(actual, rows)
        return 0
    if errors:
        for error in errors:
            print(f"test inventory: {error}")
        print("hint: python .github/scripts/check_test_count.py --write")
        return 1

    total = documented_total(text)
    if total != sum(actual.values()):
        print(f"test inventory: docs say {total} in total, cargo reports {sum(actual.values())}")
        print("hint: python .github/scripts/check_test_count.py --write")
        return 1
    breakdown = ", ".join(f"{location}: {count}" for location, count in actual.items())
    print(f"test inventory OK: {sum(actual.values())} ({breakdown})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
