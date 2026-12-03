#!/usr/bin/env python3
"""Assert the CLI's behaviour against the committed fixtures in sample/.

Usage (from anywhere):
    python sample/smoke.py                     # run every case
    python sample/smoke.py --only encoding    # run cases whose name matches
    python sample/smoke.py --ux path/to/ux    # use a specific binary

The script resolves the repo root from its own location, so paths inside
`args` are written as `sample/...`. It invokes ux directly through
subprocess (no shell), which also avoids MSYS2 rewriting `//a` into a UNC
path on Windows Git Bash -- see README's known-limits section.

Fixture layout:
    basic/      one canonical file per input format
    edge/       encodings, BOM, size limits, malformed input, HTML quirks
    discover/   deterministic ordering, default-ignore pruning, glob, fuzzy
    generate.py rebuilds every fixture (non-UTF-8 and binary ones included)

Exit code: 0 when all cases pass, 1 on any mismatch, 2 on setup failure.

Previously known issues, fixed in 0.3.0 (kept here so reviewers know why
these cases are not asserted as failures):
  * An unregistered XPath prefix used to panic inside sxd-xpath 0.4.2
    (rc=101, "No namespace for prefix"). It is now rejected at compile time
    as Query(2) with a hint to add --ns.
  * --ns help text used to claim namespace URIs are not matched. The
    `default-ns-with-uri` and `prefixed-same-uri` cases below show the
    opposite: a correctly bound URI matches default-namespaced and
    differently-prefixed documents, while a wrong URI does not. The CLI
    help and README now document URI matching correctly.
"""

import argparse
import subprocess
import sys
from pathlib import Path

SAMPLE = Path(__file__).resolve().parent
REPO = SAMPLE.parent
S = "sample/"


def case(name, args, **kw):
    item = {"name": name, "args": args, "rc": 0, "stdout": None}
    item.update(kw)
    return item


CASES = [
    # ---------------- basic: one per input format ----------------
    case("basic/json-regex-jq",
         ["-e", r'jq(.users[].msg) | re(r"user=(?<id>\d+)") | jq({id})', S + "basic/users.json"],
         stdout='{"id":"42"}\n{"id":"7"}\n{"id":"99"}\n'),
    case("basic/jsonl-with-source",
         ["--with-source", "-e", "jq(.n)", S + "basic/events.jsonl"],
         stdout_contains=['"line":1', '"record":1', '"value":1', '"value":3']),
    case("basic/yaml",
         ["--output-format", "text", "-e", "jq(.database.host)", S + "basic/config.yaml"],
         stdout="db.internal\n"),
    case("basic/toml",
         ["--output-format", "text", "-e", "jq(.server.port)", S + "basic/config.toml"],
         stdout="8080\n"),
    case("basic/xml-ns-attr",
         ["--ns", "b=urn:books", "-e", 'xpath("//b:book") | attr("sku")', S + "basic/books.xml"],
         stdout='"ABC-123"\n"DEF-456"\n'),
    case("basic/html-attr",
         ["--output-format", "text", "-e", 'xpath("//a") | attr("href")', S + "basic/page.html"],
         stdout="https://example.com/x\nhttps://example.org/y\n"),
    case("basic/csv-select",
         ["-e", 'jq(select(.status == "failed") | {id, error})', S + "basic/jobs.csv"],
         stdout='{"error":"disk full","id":"2"}\n{"error":"disk, full","id":"3"}\n'),
    case("basic/tsv",
         ["--output-format", "text", "-e", "jq(.name)", S + "basic/jobs.tsv"],
         stdout="alice\nbob\n"),
    case("basic/text-log-regex",
         ["--input-format", "text", "--output-format", "text", "-e", r're(r"ERROR: (?<m>.*)") | jq(.m)', S + "basic/app.log"],
         stdout="disk full\nconnection reset\n"),
    case("basic/text-lines",
         ["--input-format", "text", "--output-format", "text", "-e", "tostring()", S + "basic/notes.txt"],
         stdout="第一行：中文\nsecond line\nthird line\n"),

    # ---------------- edge: encodings and byte-level hygiene ----------------
    case("edge/text-raw-split",
         ["--input-format", "text", "--text-mode", "raw", "-e",
          r'split(r"\r?\n----------------\r?\n") | re(r"id=(?<id>\d{6})")',
          S + "edge/split.txt"],
         stdout='{"0":"id=123456","1":"123456","id":"123456"}\n'
                '{"0":"id=654321","1":"654321","id":"654321"}\n'),
    case("edge/bom-utf8",
         ["--output-format", "text", "-e", "jq(.n)", S + "edge/bom-utf8.jsonl"],
         stdout="1\n2\n"),
    case("edge/gbk-auto-fallback",
         ["--encoding", "auto", "--input-format", "text", "--output-format", "text", "-e", "tostring()", S + "edge/gbk.txt"],
         stdout="中文 GBK 样本\n错误: 磁盘满\n", stderr_contains="assumed GB18030"),
    case("edge/utf16le",
         ["--encoding", "utf-16le", "--input-format", "text", "--output-format", "text", "-e", "tostring()",
          S + "edge/utf16le.txt"],
         stdout="UTF-16LE 文本\n第二行\n"),
    case("edge/utf16be-xml-declaration",
         ["--encoding", "utf-16be", "--output-format", "text", "-e",
          'xpath("//item") | attr("id")', S + "edge/utf16be.xml"],
         stdout="i1\n"),
    case("edge/crlf-stripped",
         ["--input-format", "text", "--output-format", "text", "-e", "tostring()", S + "edge/crlf.log"],
         stdout="INFO ok\nERROR: crlf\n"),
    case("edge/empty-jsonl",
         ["-e", "jq(.)", S + "edge/empty.jsonl"], stdout=""),
    case("edge/blank-lines-origin",
         ["--with-source", "-e", "jq(.n)", S + "edge/blank-lines.jsonl"],
         stdout_contains=['"line":1', '"record":1', '"line":3', '"record":2']),
    case("edge/big-integer",
         ["-e", "jq(.n)", S + "edge/big-integer.json"],
         stdout="123456789012345678901234567890\n"),
    case("edge/multi-document-yaml",
         ["--output-format", "text", "-e", "jq(.name)", S + "edge/multi-doc.yaml"],
         stdout="alice\nbob\n"),
    case("edge/csv-quoted-fields",
         ["--output-format", "text", "-e", "jq(.note)", S + "edge/csv-quotes.csv"],
         stdout='contains, comma\nsay "hi"\n'),
    case("edge/malformed-xml",
         ["-e", "tostring()", S + "edge/malformed.xml"],
         rc=1, stdout="", stderr_contains="invalid XML"),
    case("edge/invalid-utf8",
         ["-e", "tostring()", S + "edge/binary.bin"],
         rc=1, stdout="", stderr_contains="not valid UTF-8"),
    case("edge/binary-stdin-skip",
         ["-e", "tostring()"], stdin=b"plain\x00binary\n",
         stdout="", stderr_contains="binary input skipped"),
    case("edge/max-record-size",
         ["--max-record-size", "1KiB", "--input-format", "text", "-e", "tostring()", S + "edge/long-line.txt"],
         rc=1, stdout="", stderr_contains="line exceeds --max-record-size"),
    case("edge/no-extension-auto-misdetects",
         ["-e", "jq(.)", S + "edge/no-extension-jsonl"],
         rc=1, stdout="", stderr_contains="invalid JSON"),
    case("edge/no-extension-explicit-jsonl",
         ["--input-format", "jsonl", "--output-format", "text", "-e", "jq(.n)", S + "edge/no-extension-jsonl"],
         stdout="1\n2\n"),

    # ---------------- edge: HTML parser tree shape ----------------
    case("edge/implicit-tbody-not-visible",
         ["--input-format", "html", "--output-format", "text", "-e", 'xpath("//table/tr") | tostring()',
          S + "edge/html-tbody.html"], stdout=""),
    case("edge/explicit-tbody-visible",
         ["--input-format", "html", "--output-format", "text", "-e", 'xpath("//table/tbody/tr") | tostring()',
          S + "edge/html-tbody.html"], stdout="x\n"),
    case("edge/template-contents-in-dom",
         ["--input-format", "html", "--output-format", "text", "-e", 'xpath("//p") | attr("id")',
          S + "edge/html-template.html"], stdout="t\no\n"),
    case("edge/noscript-is-raw-text",
         ["--input-format", "html", "--output-format", "text", "-e", 'xpath("//p") | attr("id")',
          S + "edge/html-noscript.html"], stdout="o\n"),
    case("edge/html-case-folding",
         ["--input-format", "html", "--output-format", "text", "-e", 'xpath("//a") | attr("href")',
          S + "edge/html-uppercase.html"], stdout="/u\n"),

    # ---------------- edge: XML namespace reality ----------------
    case("edge/default-ns-with-uri",
         ["--ns", "b=urn:books", "--input-format", "xml", "--output-format", "text", "-e",
          'xpath("//b:book") | attr("sku")', S + "edge/default-ns.xml"],
         stdout="NS-1\n"),
    case("edge/default-ns-wrong-uri",
         ["--ns", "b=urn:other", "--input-format", "xml", "--output-format", "text", "-e",
          'xpath("//b:book") | attr("sku")', S + "edge/default-ns.xml"],
         stdout=""),
    case("edge/prefixed-same-uri",
         ["--ns", "b=urn:books", "--input-format", "xml", "--output-format", "text", "-e",
          'xpath("//b:book") | attr("sku")', S + "edge/prefixed.xml"],
         stdout="PRE-1\n"),

    # ---------------- aggregation, output modes, CLI contract ----------------
    case("cli/slurp-across-files",
         ["--input-format", "jsonl", "--output-format", "text", "-e", "slurp() | jq(length)",
          S + "basic/events.jsonl", S + "edge/blank-lines.jsonl"],
         stdout="5\n"),
    case("cli/json-pretty",
         ["--output-format", "json", "-e", "jq(.)", S + "basic/events.jsonl"],
         stdout='[\n  {\n    "level": "INFO",\n    "n": 1\n  },\n'
                '  {\n    "level": "ERROR",\n    "n": 2\n  },\n'
                '  {\n    "level": "INFO",\n    "n": 3\n  }\n]\n'),
    case("cli/json-compact",
         ["--output-format", "json", "--compact", "-e", "jq(.)", S + "basic/events.jsonl"],
         stdout='[{"level":"INFO","n":1},{"level":"ERROR","n":2},{"level":"INFO","n":3}]\n'),
    case("cli/max-results-is-not-silent",
         ["--max-results", "2", "-e", "jq(.n)", S + "basic/events.jsonl"],
         rc=1, stdout="1\n2\n", stderr_contains="--max-results"),
    case("cli/with-source-text-conflict",
         ["--output-format", "text", "--with-source", "-e", "tostring()", S + "basic/notes.txt"],
         rc=2, stdout="", stderr_contains="mutually exclusive"),
    case("cli/nesting-guard",
         ["--input-format", "json", "-e", "jq(" + "(" * 300 + ".a" + ")" * 300 + ")"],
         stdin=b"null\n", rc=2, stdout="", stderr_contains="nesting exceeds 128"),

    # csv/tsv: one row per object (README, "CSV / TSV 输出").
    case("cli/csv-output",
         ["--output-format", "csv", "-e", 'jq(.users[] | {id, label: .name + ", " + .msg})',
          S + "basic/users.json"],
         stdout='id,label\n1,"alice, user=42"\n2,"bob, user=7"\n3,"carol, user=99"\n'),
    case("cli/csv-columns-order",
         ["--output-format", "csv", "--csv-columns", "name,id", "-e", "jq(.users[])",
          S + "basic/users.json"],
         stdout="name,id\nalice,1\nbob,2\ncarol,3\n"),
    case("cli/tsv-output",
         ["--output-format", "tsv", "-e", "jq(.users[] | {id, name})", S + "basic/users.json"],
         stdout="id\tname\n1\talice\n2\tbob\n3\tcarol\n"),
    case("cli/csv-header-only",
         ["--output-format", "csv", "--csv-columns", "n,level", "-e", "jq(select(.n > 99))",
          S + "basic/events.jsonl"],
         stdout="n,level\n"),
    case("cli/csv-extra-key-stops-the-run",
         ["--output-format", "csv", "--error-format", "json", "-e",
          "jq(if .n == 3 then . + {extra: true} else . end)", S + "basic/events.jsonl"],
         rc=1, stdout="level,n\nINFO,1\nERROR,2\n",
         stderr_contains=['"code":"eval"', '"stage":"csv"', "not in the header: `extra`"]),
    case("cli/csv-non-object-is-an-error",
         ["--output-format", "csv", "-e", "jq(.n)", S + "basic/events.jsonl"],
         rc=1, stdout="", stderr_contains="csv output needs an object, got a number"),
    case("cli/csv-with-source",
         ["--output-format", "csv", "--with-source", "-e", "jq({n})", S + "basic/events.jsonl"],
         stdout="source_path,source_line,source_record,n\n"
                "sample/basic/events.jsonl,1,1,1\nsample/basic/events.jsonl,2,2,2\n"
                "sample/basic/events.jsonl,3,3,3\n"),
    case("cli/json-key-order",
         ["--input-format", "jsonl", "--key-order", "level,n", "-e", "jq(.)", S + "basic/events.jsonl"],
         stdout='{"level":"INFO","n":1}\n{"level":"ERROR","n":2}\n{"level":"INFO","n":3}\n'),
    case("cli/retired-flags-point-forward",
         ["-f", "jsonl", "-e", "jq(.)", S + "basic/events.jsonl"],
         rc=2, stdout="", stderr_contains=["was removed", "--input-format"]),
    case("cli/text-stage-still-accepted",
         ["--input-format", "jsonl", "--output-format", "text", "-e", "text()",
          S + "edge/no-extension-jsonl"],
         stdout='{"n":1}\n{"n":2}\n'),

    # ---------------- file discovery ----------------
    case("discover/default-ignore-prunes",
         ["--fuzzy", "noise", "-e", "tostring()", S + "discover"], stdout=""),
    case("discover/fuzzy",
         ["--fuzzy", "prodconfig", "--output-format", "text", "-e", "jq(.database.host)", S + "discover"],
         stdout="db.prod\n"),
    case("discover/glob-order",
         ["--input-format", "csv", "--output-format", "text", "-e", "jq(.total)", S + "discover/reports/*.csv"],
         stdout="10\n20\n"),
    case("discover/skip-incompatible",
         ["--skip-incompatible", "--output-format", "text", "-e", "jq(.n)",
          S + "discover/alpha.json", S + "basic/page.html"],
         stdout="1\n"),
]


def find_ux(explicit):
    if explicit:
        return Path(explicit).resolve()
    names = ["ux.exe", "ux"] if sys.platform == "win32" else ["ux", "ux.exe"]
    for profile in ("release", "debug"):
        for name in names:
            candidate = REPO / "target" / profile / name
            if candidate.is_file():
                return candidate
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ux", help="path to the ux binary")
    parser.add_argument("--only", help="run only cases whose name contains this text")
    options = parser.parse_args()

    ux = find_ux(options.ux)
    if ux is None or not ux.is_file():
        print("ux binary not found; run `cargo build --release` or pass --ux", file=sys.stderr)
        return 2

    selected = [c for c in CASES if not options.only or options.only in c["name"]]
    if not selected:
        print(f"no case matches {options.only!r}", file=sys.stderr)
        return 2

    print(f"ux: {ux}")
    print(f"cases: {len(selected)}\n")
    failures = []

    for item in selected:
        stdin = item.get("stdin")
        if isinstance(stdin, str):
            stdin = stdin.encode("utf-8")
        result = subprocess.run(
            [str(ux)] + item["args"],
            input=stdin,
            capture_output=True,
            cwd=str(REPO),
        )
        out = result.stdout.decode("utf-8", "replace")
        err = result.stderr.decode("utf-8", "replace")
        problems = []

        if result.returncode != item["rc"]:
            problems.append(f"rc: expected {item['rc']}, got {result.returncode}")
        expected_out = item.get("stdout")
        if expected_out is not None and out != expected_out:
            problems.append(f"stdout: expected {expected_out!r}, got {out!r}")
        for needle in item.get("stdout_contains", []):
            if needle not in out:
                problems.append(f"stdout missing {needle!r} (got {out!r})")
        # `stderr_contains` is one substring or a list of them.
        stderr_needle = item.get("stderr_contains")
        if isinstance(stderr_needle, str):
            stderr_needle = [stderr_needle]
        for needle in stderr_needle or []:
            if needle not in err:
                problems.append(f"stderr missing {needle!r} (got {err!r})")

        if problems:
            failures.append(item["name"])
            print(f"FAIL  {item['name']}")
            for problem in problems:
                print(f"        {problem}")
        else:
            print(f"PASS  {item['name']}")

    print(f"\n{len(selected) - len(failures)}/{len(selected)} passed")
    if failures:
        print("failed: " + ", ".join(failures))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
