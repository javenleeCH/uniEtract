#!/usr/bin/env python3
"""End-to-end performance measurements for the ux binary.

Usage (from anywhere):
    python perf/bench.py                              # measure and print a table
    python perf/bench.py --record                     # also write perf/results/<version>@<label>.json
                                                      # and refresh docs/performance.md
    python perf/bench.py --only regex                 # only scenarios whose name contains "regex"
    python perf/bench.py --baseline target/release/ux # A/B against another binary, same machine
                                                      # with --record, the change per scenario
                                                      # is kept in the record
    python perf/bench.py --compare A.json B.json      # compare two recorded results
    python perf/bench.py --table                      # rewrite docs/performance.md from the records
    python perf/bench.py --check                      # fail if docs/performance.md is stale (CI)
    python perf/bench.py --quick                      # ten-times smaller inputs, for a smoke run

How to read the numbers:

- Every scenario runs the real binary end to end on a deterministic input
  generated in a temporary directory: stdin from a file, stdout to the null
  device, nothing goes through a shell.
- Each scenario is repeated --runs times and the best wall time is reported
  (the median is kept in the record). For a CPU-bound process on a machine
  with other activity, best-of-N is the estimate that varies least.
- Absolute numbers belong to the machine that produced them. A record carries
  a label (default "local") and the environment next to the measurements;
  the summary table gives every source its own column, and a comparison
  between records says when the environments differ. The comparison that does
  not depend on the machine is --baseline: it alternates the two binaries on
  the same input in the same minute, so both see the same noise. That is also
  how CI decides whether a change made ux slower.
- --quick exists to check that the harness still runs; its numbers are too
  small to mean anything and cannot be recorded.

Exit code: 0 on success, 1 on a failed measurement or a regression that was
asked to fail (--fail-on-regression), 2 on a setup problem.
"""

import argparse
import json
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime
from pathlib import Path

PERF = Path(__file__).resolve().parent
REPO = PERF.parent
RESULTS = PERF / "results"
DOC = REPO / "docs" / "performance.md"
SCHEMA = 1
# The one scenario whose input is a directory tree: its bytes say nothing
# about the work, so it is reported in files per second.
FILES_SCENARIO = "discover/list"


# ---------------------------------------------------------------- inputs

def json_lines(count):
    """Records with eight keys; one in ten has level ERROR."""
    out = bytearray()
    for i in range(count):
        level = b"ERROR" if i % 10 == 0 else b"INFO"
        out += (b'{"service":"render","level":"%s","ts":%d,"id":%d,"host":"node-%d",'
                b'"message":"finished frame %d","latency_ms":%d,"ok":true}\n'
                % (level, 1700000000 + i, i, i % 40, i, i % 250))
    return bytes(out)


def text_lines(count):
    """Log lines; one in ten is an ERROR line."""
    out = bytearray()
    for i in range(count):
        if i % 10 == 0:
            out += b"2026-01-01 node-%d ERROR: disk full on device %d\n" % (i % 40, i)
        else:
            out += b"2026-01-01 node-%d INFO frame %d finished\n" % (i % 40, i)
    return bytes(out)


def csv_rows(count):
    """Five columns, one of them quoted; one row in ten has level ERROR."""
    out = bytearray(b"id,host,level,latency_ms,message\n")
    for i in range(count):
        level = b"ERROR" if i % 10 == 0 else b"INFO"
        out += b'%d,node-%d,%s,%d,"finished frame %d"\n' % (i, i % 40, level, i % 250, i)
    return bytes(out)


def scenarios(scale):
    """Name, arguments and input of every measurement, in report order."""
    json_n = int(300_000 * scale)
    text_n = int(500_000 * scale)
    csv_n = int(200_000 * scale)
    files = int(2_000 * scale)
    jsonl = ["--input-format", "jsonl"]
    return [
        {
            "name": "jsonl/identity",
            "note": "30 万条 8 键记录解析后原样输出：JSON 进出的基线",
            "records": json_n,
            "args": jsonl + ["-e", "jq(.)"],
            "data": lambda: json_lines(json_n),
        },
        {
            "name": "jsonl/two-stages",
            "note": "同样的记录经过两次阶段转换",
            "records": json_n,
            "args": jsonl + ["-e", "jq(.) | jq(.)"],
            "data": lambda: json_lines(json_n),
        },
        {
            "name": "jsonl/project",
            "note": "每条记录重组为 4 个键的新对象",
            "records": json_n,
            "args": jsonl + ["-e", "jq({id, host, level, ts})"],
            "data": lambda: json_lines(json_n),
        },
        {
            "name": "jsonl/filter",
            "note": "只保留 10% 的记录",
            "records": json_n,
            "args": jsonl + ["-e", 'jq(select(.level == "ERROR"))'],
            "data": lambda: json_lines(json_n),
        },
        {
            "name": "jsonl/csv-output",
            "note": "同样的记录输出为 CSV",
            "records": json_n,
            "args": jsonl + ["--output-format", "csv", "-e", "jq(.)"],
            "data": lambda: json_lines(json_n),
        },
        {
            "name": "jsonl/with-source",
            "note": "每条结果附带来源对象",
            "records": json_n,
            "args": jsonl + ["--with-source", "-e", "jq(.)"],
            "data": lambda: json_lines(json_n),
        },
        {
            "name": "jsonl/slurp",
            "note": "全部记录聚合成一个数组再计数，内存随记录数增长",
            "records": json_n,
            "args": jsonl + ["--output-format", "text", "-e", "slurp() | jq(length)"],
            "data": lambda: json_lines(json_n),
        },
        {
            "name": "text/regex",
            "note": "50 万行文本逐行做正则命名捕获，命中 10%",
            "records": text_n,
            "args": ["--input-format", "text", "--output-format", "text",
                     "-e", 're(r"ERROR: (?<m>.*)") | jq(.m)'],
            "data": lambda: text_lines(text_n),
        },
        {
            "name": "csv/to-json",
            "note": "20 万行 CSV 解析为对象",
            "records": csv_n,
            "args": ["--input-format", "csv", "-e", "jq(.)"],
            "data": lambda: csv_rows(csv_n),
        },
        {
            "name": FILES_SCENARIO,
            "note": "在 40 个子目录里发现 2000 个文件，只列清单不读内容",
            "records": files,
            "files": files,
        },
    ]


def prepare(scenario, root):
    """Create the scenario's input once; return (args, stdin_path, size)."""
    stem = scenario["name"].replace("/", "-")
    if "files" in scenario:
        base = root / stem
        count = scenario["files"]
        for i in range(count):
            folder = base / ("d%02d" % (i * 40 // count))
            folder.mkdir(parents=True, exist_ok=True)
            (folder / ("file-%05d.txt" % i)).write_bytes(b'{"n":%d}\n' % i)
        stdin = root / (stem + ".in")
        stdin.write_bytes(b"")
        size = sum(path.stat().st_size for path in base.rglob("*.txt"))
        return ["--list", str(base)], stdin, size
    stdin = root / (stem + ".in")
    if not stdin.exists():
        stdin.write_bytes(scenario["data"]())
    return list(scenario["args"]), stdin, stdin.stat().st_size


# ---------------------------------------------------------------- measuring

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


def version_of(binary):
    out = subprocess.run([str(binary), "--version"], capture_output=True,
                         text=True, check=True).stdout.strip()
    return out.split()[-1] if out else ""


def one_run(binary, args, stdin, root, sink, errors):
    with open(stdin, "rb") as source:
        start = time.perf_counter()
        code = subprocess.call([str(binary), *args], stdin=source, stdout=sink,
                               stderr=errors, cwd=str(root))
        return time.perf_counter() - start, code


def check_exit(binary, args, code, errors):
    if code != 0:
        errors.seek(0)
        raise SystemExit(f"{Path(binary).name} exited {code} for {args}: "
                         f"{errors.read().decode(errors='replace').strip()}")


def result_row(scenario, size, best, median):
    return {
        "name": scenario["name"],
        "note": scenario["note"],
        "input_bytes": size,
        "records": scenario["records"],
        "best_s": round(best, 4),
        "median_s": round(median, 4),
        "mb_per_s": round(size / 1e6 / best, 2) if best else 0.0,
        "records_per_s": round(scenario["records"] / best) if best else 0,
    }


def measure(binary, chosen, runs, root):
    """Best and median over `runs` runs of one binary, scenario by scenario."""
    rows = []
    with open(os.devnull, "wb") as sink, tempfile.TemporaryFile() as errors:
        for scenario in chosen:
            args, stdin, size = prepare(scenario, root)
            times = []
            for _ in range(runs):
                elapsed, code = one_run(binary, args, stdin, root, sink, errors)
                check_exit(binary, args, code, errors)
                times.append(elapsed)
            rows.append(result_row(scenario, size, min(times), statistics.median(times)))
    return rows


def against_baseline(baseline, candidate, chosen, runs, root):
    """Alternate the two binaries on every run so both meet the same noise.

    Returns (changes, candidate_rows): the relative throughput change per
    scenario and the candidate's measurements, ready to be recorded.
    """
    changes = []
    candidate_rows = []
    with open(os.devnull, "wb") as sink, tempfile.TemporaryFile() as errors:
        for scenario in chosen:
            args, stdin, size = prepare(scenario, root)
            base_times, cand_times = [], []
            for _ in range(runs):
                for binary, bucket in ((baseline, base_times), (candidate, cand_times)):
                    elapsed, code = one_run(binary, args, stdin, root, sink, errors)
                    check_exit(binary, args, code, errors)
                    bucket.append(elapsed)
            # Throughput in the unit that suits the scenario: the directory
            # tree is counted in files, everything else in megabytes of input.
            def rate(seconds):
                if scenario["name"] == FILES_SCENARIO:
                    return scenario["records"] / min(seconds)
                return size / 1e6 / min(seconds)

            base, cand = rate(base_times), rate(cand_times)
            changes.append((scenario["name"], base, cand, cand / base - 1 if base else 0.0))
            candidate_rows.append(
                result_row(scenario, size, min(cand_times), statistics.median(cand_times)))
    return changes, candidate_rows


# ---------------------------------------------------------------- reports

def throughput(row):
    """One measurement in the unit that says something about the scenario."""
    if row["name"] == FILES_SCENARIO:
        return f"{row['records_per_s']:,.0f} 文件/秒"
    return f"{row['mb_per_s']:.2f} MB/s"


def report_rows(rows, markdown):
    if markdown:
        print("| 场景 | 最快一次 | 吞吐量 | 记录/秒 |")
        print("|---|---:|---:|---:|")
        for row in rows:
            print(f"| `{row['name']}` | {row['best_s']:.2f} s | {throughput(row)} | "
                  f"{row['records_per_s']:,.0f} |")
        return
    for row in rows:
        print(f"  {row['name']:<20} best {row['best_s']:6.2f} s   {throughput(row):>16}   "
              f"{row['records_per_s']:>10,.0f} records/s")


def report_changes(changes, base_version, cand_version, markdown):
    if markdown:
        print(f"\n与 {base_version} 在同一台机器上交替测量，当前版本 {cand_version}：\n")
        print("| 场景 | 基线 | 当前 | 变化 |")
        print("|---|---:|---:|---:|")
        for name, base, cand, change in changes:
            unit = "文件/秒" if name == FILES_SCENARIO else "MB/s"
            print(f"| `{name}` | {base:,.1f} {unit} | {cand:,.1f} {unit} | {change:+.1%} |")
        return
    print(f"\nA/B on one machine, {len(changes)} scenario{'' if len(changes) == 1 else 's'}, alternating runs")
    print(f"  baseline {base_version}, candidate {cand_version}")
    print(f"  {'scenario':<20} {'baseline':>14} {'candidate':>14} {'change':>8}")
    for name, base, cand, change in changes:
        unit = "files/s" if name == FILES_SCENARIO else "MB/s"
        print(f"  {name:<20} {base:>12,.1f} {unit:<3} {cand:>12,.1f} {unit:<3} {change:>+8.1%}")


# ---------------------------------------------------------------- records

def cpu_model():
    system = platform.system()
    try:
        if system == "Linux":
            for line in Path("/proc/cpuinfo").read_text().splitlines():
                if line.startswith("model name"):
                    return line.split(":", 1)[1].strip()
        elif system == "Darwin":
            return subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"],
                                           text=True).strip()
        elif system == "Windows":
            import winreg
            key = winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE,
                                 r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
            return winreg.QueryValueEx(key, "ProcessorNameString")[0].strip()
    except (OSError, ValueError, subprocess.CalledProcessError):
        pass
    return platform.processor() or "unknown"


def environment():
    return {
        "system": f"{platform.system()} {platform.release()}",
        "machine": platform.machine(),
        "cpu": cpu_model(),
        "cores": os.cpu_count(),
        "python": platform.python_version(),
    }


def git_head():
    try:
        return subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=str(REPO),
                                       text=True, stderr=subprocess.DEVNULL).strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def slug(label):
    return re.sub(r"[^a-z0-9]+", "-", label.lower()).strip("-") or "unlabelled"


def record_path(version, label):
    return RESULTS / f"{version}@{slug(label)}.json"


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def version_key(version):
    return [int(part) for part in re.findall(r"\d+", version)]


def records():
    """Every stored record: oldest version first, local before other sources."""
    found = []
    for path in sorted(RESULTS.glob("*.json")):
        found.append(load(path))
    return sorted(found, key=lambda r: (version_key(r["version"]), r.get("label", "")))


def write_record(version, label, rows, runs, force, commit=None, comparison=None):
    RESULTS.mkdir(parents=True, exist_ok=True)
    target = record_path(version, label)
    if target.exists() and not force:
        print(f"{target} already exists; pass --force to replace it", file=sys.stderr)
        return None
    record = {
        "schema": SCHEMA,
        "version": version,
        "label": label,
        "recorded_at": datetime.now().astimezone().isoformat(timespec="seconds"),
        # A binary built elsewhere (a tag checked out beside the harness)
        # must not be credited to whatever commit this checkout happens to be on.
        "commit": commit or git_head(),
        "environment": environment(),
        "runs": runs,
        "scenarios": rows,
    }
    # The absolute numbers above move with the machine and even from one run
    # to the next on a shared runner. The change against the baseline was
    # measured by alternating the two binaries, so it is the part of the
    # record that can be trusted when two versions are compared.
    if comparison:
        record["comparison"] = comparison
    target.write_text(json.dumps(record, ensure_ascii=False, indent=2) + "\n",
                      encoding="utf-8", newline="\n")
    return target


def same_machine(left, right):
    keys = ("system", "machine", "cpu", "cores")
    return all(left["environment"].get(key) == right["environment"].get(key) for key in keys)


def compare(base, cand, threshold):
    """Print one line per scenario; return those slower than `threshold` percent."""
    base_rows = {row["name"]: row for row in base["scenarios"]}
    cand_rows = {row["name"]: row for row in cand["scenarios"]}

    def name_of(record):
        return f"{record['version']} ({record.get('label', 'unlabelled')})"

    print(f"\n{name_of(cand)} against {name_of(base)}")
    if not same_machine(base, cand):
        print("  NOTE: the two records come from different machines; the changes below mix "
              "code changes with hardware differences.\n"
              "        Use --baseline to measure both binaries on one machine instead.")
    print(f"  {'scenario':<20} {base['version']:>10} {cand['version']:>10} {'change':>8}")
    slower = []
    for name in list(base_rows) + [n for n in cand_rows if n not in base_rows]:
        before = base_rows.get(name)
        after = cand_rows.get(name)
        if not before or not after:
            shown = "-" if not before else throughput(before)
            print(f"  {name:<20} {shown:>10} {'n/a':>19}")
            continue
        change = after["mb_per_s"] / before["mb_per_s"] - 1 if before["mb_per_s"] else 0.0
        print(f"  {name:<20} {throughput(before):>10} {throughput(after):>19} {change:>+8.1%}")
        if change < -threshold / 100:
            slower.append((name, change))
    return slower


# ---------------------------------------------------------------- table

def column_title(record):
    return f"{record['version']}（{record.get('label', 'unlabelled')}）"


def cell(row):
    return "—" if row is None else throughput(row)


def render(found):
    out = []
    add = out.append
    add("# 性能记录")
    add("")
    add("> 本文件由 `python perf/bench.py --table` 从 `perf/results/` 下的记录生成，**请勿手工编辑**。")
    add("> 每个场景取 5 次运行中最好的一次，单位是输入吞吐量 MB/s（1 MB = 10<sup>6</sup> 字节）；"
        "目录发现场景的输入很小，按每秒发现的文件数计。")
    add("> 数字只在产生它的机器上有意义，所以每一列都标明了来源，不同来源的列之间不能直接比较。"
        "`github-ubuntu-latest` 由 GitHub Actions 在打 tag 时自动记录，每个版本一条；"
        "`local` 是在开发机上手动记录的。")
    add("> **不要用下表的数字比较两个版本的快慢。** 共享的 CI 机器每次分到的硬件不同，同一个二进制在两次运行里的"
        "绝对数字可能相差两成以上。请看下一节「相对上一版本的变化」，那是把两个二进制放在同一个任务里交替运行测得的；"
        "或者在本机运行 `python perf/bench.py --baseline <旧版本的二进制>`，它用的是同样的方法。")
    add("")
    if not found:
        add("还没有记录。")
        return "\n".join(out) + "\n"
    add("## 各版本吞吐量")
    add("")
    add("| 场景 | 说明 | " + " | ".join(column_title(r) for r in found) + " |")
    add("|" + "---|" * 2 + "---:|" * len(found))
    for scenario in scenarios(1):
        cells = []
        for record in found:
            row = next((r for r in record["scenarios"] if r["name"] == scenario["name"]), None)
            cells.append(cell(row))
        add(f"| `{scenario['name']}` | {scenario['note']} | " + " | ".join(cells) + " |")
    add("")
    compared = [r for r in found if r.get("comparison")]
    if compared:
        add("## 相对上一版本的变化")
        add("")
        add("正值表示比上一版本快。只在两个版本使用同一套参数名时才能这样比较；没有这一列的记录，"
            "是因为它的上一版本还不认识这些参数。")
        add("")
        add("| 场景 | " + " | ".join(
            f"{r['version']} 对 {r['comparison']['baseline']}（{r.get('label', 'unlabelled')}）"
            for r in compared) + " |")
        add("|---|" + "---:|" * len(compared))
        for scenario in scenarios(1):
            cells = []
            for record in compared:
                change = next((c["change"] for c in record["comparison"]["changes"]
                               if c["name"] == scenario["name"]), None)
                cells.append("—" if change is None else f"{change:+.1%}")
            add(f"| `{scenario['name']}` | " + " | ".join(cells) + " |")
        add("")
    add("## 记录时的环境")
    add("")
    add("| 版本 | 来源 | 记录时间 | 提交 | 系统 | CPU | 核数 |")
    add("|---|---|---|---|---|---|---:|")
    for record in found:
        env = record["environment"]
        commit = record.get("commit") or "—"
        add(f"| {record['version']} | {record.get('label', 'unlabelled')} | "
            f"{record['recorded_at'][:10]} | `{commit[:7]}` | "
            f"{env['system']} | {env['cpu']} | {env['cores']} |")
    add("")
    return "\n".join(out) + "\n"


def write_table():
    DOC.write_text(render(records()), encoding="utf-8", newline="\n")


# ---------------------------------------------------------------- main

def regression_message(slower, threshold):
    listed = ", ".join(f"{name} {change:+.1%}" for name, change in slower)
    return f"regression over {threshold:.0f}%: {listed}"


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", help="binary to measure (default: target/release, then debug)")
    parser.add_argument("--only", help="run only scenarios whose name contains this text")
    parser.add_argument("--runs", type=int, default=5, help="runs per scenario, best is reported (default 5)")
    parser.add_argument("--quick", action="store_true", help="ten-times smaller inputs; a smoke run only")
    parser.add_argument("--record", action="store_true", help="write perf/results/<version>@<label>.json and the table")
    parser.add_argument("--label", default="local", help="where the record comes from (default local)")
    parser.add_argument("--commit", help="commit the measured binary was built from (default: HEAD of this checkout)")
    parser.add_argument("--force", action="store_true", help="let --record replace an existing record")
    parser.add_argument("--baseline", help="also measure this binary, alternating with --binary (A/B)")
    parser.add_argument("--compare", nargs=2, metavar=("OLD", "NEW"), help="compare two recorded result files")
    parser.add_argument("--threshold", type=float, default=15.0, help="percent slowdown that counts as a regression (default 15)")
    parser.add_argument("--fail-on-regression", action="store_true", help="exit 1 if any scenario is slower than --threshold")
    parser.add_argument("--markdown", action="store_true", help="print the tables as Markdown (for a CI job summary)")
    parser.add_argument("--table", action="store_true", help="rewrite docs/performance.md from the records")
    parser.add_argument("--check", action="store_true", help="fail if docs/performance.md is stale")
    options = parser.parse_args()

    if options.compare:
        slower = compare(load(options.compare[0]), load(options.compare[1]), options.threshold)
        if slower and options.fail_on_regression:
            print("\n" + regression_message(slower, options.threshold))
            return 1
        return 0
    if options.table:
        write_table()
        print(f"wrote {DOC}")
        return 0
    if options.check:
        current = DOC.read_text(encoding="utf-8") if DOC.exists() else None
        expected = render(records())
        if current != expected:
            print("docs/performance.md is stale; run `python perf/bench.py --table`", file=sys.stderr)
            return 1
        print(f"docs/performance.md is up to date ({len(records())} record{'' if len(records()) == 1 else 's'})")
        return 0
    if options.record and options.quick:
        print("--quick numbers cannot be recorded", file=sys.stderr)
        return 2
    if options.record and options.only:
        print("--record needs every scenario; drop --only", file=sys.stderr)
        return 2

    binary = find_ux(options.binary)
    if binary is None or not binary.is_file():
        print("ux binary not found; run `cargo build --release` or pass --binary", file=sys.stderr)
        return 2
    chosen = [s for s in scenarios(0.1 if options.quick else 1)
              if not options.only or options.only in s["name"]]
    if not chosen:
        print(f"no scenario matches {options.only!r}", file=sys.stderr)
        return 2

    version = version_of(binary)
    env = environment()
    print(f"ux {version} at {binary}")
    print(f"environment: {env['system']}, {env['cpu']}, {env['cores']} cores")
    with tempfile.TemporaryDirectory(prefix="ux-perf-") as folder:
        root = Path(folder)
        if options.baseline:
            baseline = Path(options.baseline).resolve()
            if not baseline.is_file():
                print(f"baseline binary not found: {baseline}", file=sys.stderr)
                return 2
            base_version = version_of(baseline)
            print(f"baseline: ux {base_version} at {baseline}")
            changes, candidate_rows = against_baseline(baseline, binary, chosen, options.runs, root)
            report_changes(changes, base_version, version, options.markdown)
            slower = [(name, change) for name, _, _, change in changes
                      if change < -options.threshold / 100]
            if options.record:
                comparison = {
                    "baseline": base_version,
                    "changes": [
                        {"name": name, "change": round(change, 4)}
                        for name, _, _, change in changes
                    ],
                }
                target = write_record(version, options.label, candidate_rows, options.runs,
                                      options.force, options.commit, comparison)
                if target:
                    write_table()
                    print(f"\nwrote {target} and {DOC}")
            if slower and options.fail_on_regression:
                print("\n" + regression_message(slower, options.threshold))
                return 1
            return 0

        rows = measure(binary, chosen, options.runs, root)
        report_rows(rows, options.markdown)
        if options.record:
            target = write_record(version, options.label, rows, options.runs, options.force, options.commit)
            if target:
                write_table()
                print(f"\nwrote {target} and {DOC}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
