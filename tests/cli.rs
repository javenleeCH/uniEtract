use std::fs;
use std::io::{Read, Write};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;

fn ux() -> Command {
    Command::cargo_bin("ux").unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json_lines(bytes: &[u8]) -> Vec<serde_json::Value> {
    text(bytes)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn help_documents_path_spec_contract_and_roadmap() {
    let output = ux()
        .args(["--help"])
        .assert()
        .success()
        .get_output()
        .clone();
    let help = String::from_utf8_lossy(&output.stdout).into_owned();
    for expected in [
        "PATH SPEC",
        "ROADMAP",
        "{name:re:...}",
        "{name:glob:...}",
        "Usage(2) before any directory is opened",
        "read-only string metadata",
        "--max-depth is ignored here",
        "no stable public API is promised",
        "Input-side BrokenPipe is a runtime(1) error with a diagnostic",
    ] {
        assert!(help.contains(expected), "--help is missing {expected}");
    }
}

#[test]
fn json_to_regex_to_jq_pipeline() {
    ux().args([
        "-e",
        r#"jq(.items[].msg) | re(r"user=(?<id>\d+)") | jq(.id)"#,
        "--output-format",
        "text",
    ])
    .write_stdin(r#"{"items":[{"msg":"user=42"},{"msg":"user=7"}]}"#)
    .assert()
    .success()
    .stdout("42\n7\n");
}

#[test]
fn jsonl_records_keep_line_and_record_numbers() {
    ux().args(["--input-format", "jsonl", "-e", "jq(.)", "--with-source"])
        .write_stdin("{\"a\":1}\n\n{\"a\":2}\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"record\":2"))
        .stdout(predicate::str::contains("\"line\":3"));
}

#[test]
fn yaml_toml_csv_tsv_are_normalized_to_data() {
    ux().args([
        "--input-format",
        "yaml",
        "--output-format",
        "text",
        "-e",
        "jq(.name)",
    ])
    .write_stdin("---\nname: alice\n---\nname: bob\n")
    .assert()
    .success()
    .stdout("alice\nbob\n");

    ux().args([
        "--input-format",
        "toml",
        "--output-format",
        "text",
        "-e",
        "jq(.name)",
    ])
    .write_stdin("name = \"carol\"\n")
    .assert()
    .success()
    .stdout("carol\n");

    ux().args([
        "--input-format",
        "csv",
        "--output-format",
        "text",
        "-e",
        "jq(.id)",
    ])
    .write_stdin("id,name\n1,a\n2,b\n")
    .assert()
    .success()
    .stdout("1\n2\n");

    ux().args([
        "--input-format",
        "tsv",
        "--output-format",
        "text",
        "-e",
        "jq(.id)",
    ])
    .write_stdin("id\tname\n3\tc\n")
    .assert()
    .success()
    .stdout("3\n");
}

#[test]
fn html_xpath_and_attribute_nodes() {
    ux().args([
        "--input-format",
        "html",
        "--output-format",
        "text",
        "-e",
        r#"xpath("//@href") | attr("href")"#,
    ])
    .write_stdin(r#"<html><body><a href="/one">x</a><a href="/two">y</a></body></html>"#)
    .assert()
    .success()
    .stdout("/one\n/two\n");
}

#[test]
fn malformed_xml_is_an_error() {
    ux().args(["--input-format", "xml", "-e", "tostring()"])
        .write_stdin("<root><broken></root>")
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid XML"));
}

#[test]
fn slurp_spans_files_and_empty_input_yields_empty_array() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.jsonl"), "{\"n\":1}\n{\"n\":2}\n").unwrap();
    fs::write(dir.path().join("b.jsonl"), "{\"n\":3}\n").unwrap();
    ux().args([
        "--input-format",
        "jsonl",
        "--output-format",
        "text",
        "-e",
        "slurp() | jq(length)",
        dir.path().join("a.jsonl").to_str().unwrap(),
        dir.path().join("b.jsonl").to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("3\n");

    ux().args(["--input-format", "jsonl", "-e", "slurp()"])
        .write_stdin("")
        .assert()
        .success()
        .stdout("[]\n");
}

#[test]
fn slurp_with_json_output_produces_nested_array() {
    // `--output-format json` wraps all results in one array, and slurp() has already made
    // its single result an array of every record from every file. The shape
    // [[record, record, ...]] is pinned by parsing, not by a substring.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.jsonl"), "{\"n\":1}\n{\"n\":2}\n").unwrap();
    fs::write(dir.path().join("b.jsonl"), "{\"n\":3}\n").unwrap();
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "json",
            "-e",
            "slurp() | jq(.)",
        ])
        .arg(dir.path())
        .assert()
        .success()
        .get_output()
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value, serde_json::json!([[{"n": 1}, {"n": 2}, {"n": 3}]]));
}

#[test]
fn split_drops_empty_fragments() {
    ux().args([
        "--input-format",
        "text",
        "--text-mode",
        "raw",
        "--output-format",
        "text",
        "-e",
        r#"split(r"\|")"#,
    ])
    .write_stdin("a|b||c")
    .assert()
    .success()
    .stdout("a\nb\nc\n");
}

#[test]
fn compile_time_type_checks_fail_before_reading_input() {
    ux().args(["--input-format", "jsonl", "-e", "slurp() | xpath(\"//a\")"])
        .write_stdin("{\"a\":1}\n")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("requires Node"));

    ux().args(["--input-format", "json", "-e", "xpath(\"//a\")"])
        .write_stdin("{}")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("produces Data"));
}

#[test]
fn parameter_contradictions_exit_two() {
    ux().args([
        "-e",
        "tostring()",
        "--output-format",
        "text",
        "--with-source",
    ])
    .assert()
    .code(2)
    .stderr(predicate::str::contains("mutually exclusive"));

    ux().args(["-e", "tostring()", "-", "-"]).assert().code(2);

    ux().args(["-e", "tostring()", "--exclude", "["])
        .assert()
        .code(2);
}

#[test]
fn max_results_errors_instead_of_truncating() {
    ux().args([
        "--input-format",
        "jsonl",
        "--output-format",
        "text",
        "--max-results",
        "1",
        "-e",
        "jq(.)",
    ])
    .write_stdin("1\n2\n")
    .assert()
    .code(1)
    .stdout("1\n")
    .stderr(predicate::str::contains("--max-results"));
}

#[test]
fn utf8_bom_is_stripped_from_first_record() {
    let mut input = vec![0xEF, 0xBB, 0xBF];
    input.extend_from_slice(b"{\"a\":1}\n");
    let mut command = ux();
    command.args([
        "--input-format",
        "jsonl",
        "--output-format",
        "text",
        "-e",
        "jq(.a)",
    ]);
    command.write_stdin(input);
    command.assert().success().stdout("1\n");
}

#[test]
fn gbk_fallback_is_decoded() {
    let mut command = ux();
    command.args([
        "--input-format",
        "text",
        "--text-mode",
        "raw",
        "--encoding",
        "auto",
        "--output-format",
        "text",
        "-e",
        "tostring()",
    ]);
    command.write_stdin(vec![0xD6, 0xD0, 0xCE, 0xC4]);
    command
        .assert()
        .success()
        .stdout("中文\n")
        .stderr(predicate::str::contains("assumed GB18030"));
}

#[test]
fn explicit_gbk_and_gb18030_decode_without_fallback_warning() {
    // GBK bytes for "中文" (also valid GB18030, its superset).
    let gbk = vec![0xD6, 0xD0, 0xCE, 0xC4];
    for encoding in ["gbk", "gb18030"] {
        let mut command = ux();
        command.args([
            "--input-format",
            "text",
            "--text-mode",
            "raw",
            "--encoding",
            encoding,
            "--output-format",
            "text",
            "-e",
            "tostring()",
        ]);
        command.write_stdin(gbk.clone());
        let output = command.assert().success().get_output().clone();
        assert_eq!(output.stdout, "中文\n".as_bytes(), "encoding={encoding}");
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("assumed"),
            "encoding={encoding} must not warn about fallback: {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn gbk_and_gb18030_decode_identically() {
    // U+20000 (𠀀) in GB18030 is the 4-byte sequence 0x95 0x32 0x82 0x36.
    // encoding_rs maps the WHATWG `gbk` label to the same gb18030 decoder, so
    // `--encoding gbk` and `--encoding gb18030` are functional aliases: both
    // accept the 4-byte codepoint. Pin that behavior so a future assumption
    // that GBK "rejects 4-byte sequences" cannot silently change deps' meaning.
    let four_byte = vec![0x95, 0x32, 0x82, 0x36];
    for encoding in ["gbk", "gb18030"] {
        let mut command = ux();
        command.args([
            "--input-format",
            "text",
            "--text-mode",
            "raw",
            "--encoding",
            encoding,
            "--output-format",
            "text",
            "-e",
            "tostring()",
        ]);
        command.write_stdin(four_byte.clone());
        let out = command.assert().success().get_output().clone();
        assert_eq!(out.stdout, "𠀀\n".as_bytes(), "encoding={encoding}");
    }
}

#[test]
fn binary_input_is_skipped_with_warning() {
    let mut command = ux();
    command.args([
        "--input-format",
        "text",
        "--text-mode",
        "raw",
        "-e",
        "tostring()",
    ]);
    command.write_stdin(b"a\0b".to_vec());
    command
        .assert()
        .success()
        .stderr(predicate::str::contains("binary input skipped"));
}

#[test]
fn force_text_bypasses_binary_detection() {
    // stdin: the NUL byte would normally trip the binary guard, but
    // --force-text reads it as text instead of skipping it.
    let mut stdin = ux();
    stdin.args([
        "--input-format",
        "text",
        "--text-mode",
        "raw",
        "--force-text",
        "--output-format",
        "text",
        "-e",
        "tostring()",
    ]);
    stdin.write_stdin(b"a\0b".to_vec());
    let output = stdin.assert().success().get_output().clone();
    assert_eq!(output.stdout, b"a\0b\n");

    // Explicit binary file: --force-text reads it instead of rejecting it.
    let dir = tempdir().unwrap();
    let path = dir.path().join("bin.dat");
    fs::write(&path, b"x\0y").unwrap();
    let mut explicit = ux();
    explicit.args([
        "--input-format",
        "text",
        "--text-mode",
        "raw",
        "--force-text",
        "--output-format",
        "text",
        "-e",
        "tostring()",
        path.to_str().unwrap(),
    ]);
    let out = explicit.assert().success().get_output().clone();
    assert_eq!(out.stdout, b"x\0y\n");
}

#[test]
fn strict_stops_at_the_first_file_error() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a_good.json"), "{\"n\":1}").unwrap();
    fs::write(dir.path().join("b_bad.json"), "{oops").unwrap();
    fs::write(dir.path().join("c_good.json"), "{\"n\":3}").unwrap();

    // Non-strict: continues past the bad file and still processes c_good.
    ux().args([
        "--input-format",
        "json",
        "--output-format",
        "text",
        "-e",
        "jq(.n)",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .code(1)
    .stdout("1\n3\n")
    .stderr(predicate::str::contains("invalid JSON"));

    // Strict: stops at b_bad and never reaches c_good.
    ux().args([
        "--input-format",
        "json",
        "--strict",
        "--output-format",
        "text",
        "-e",
        "jq(.n)",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .code(1)
    .stdout("1\n")
    .stderr(predicate::str::contains("invalid JSON"));
}

#[test]
fn no_default_ignore_reincludes_ignored_directories() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("keep.txt"), "keep").unwrap();
    fs::create_dir_all(dir.path().join("target")).unwrap();
    fs::write(dir.path().join("target/generated.txt"), "gen").unwrap();

    // Default: target/ is pruned.
    ux().args([
        "--input-format",
        "text",
        "--output-format",
        "text",
        "-e",
        "tostring()",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("keep\n");

    // --no-default-ignore: target/ contents are included.
    ux().args([
        "--input-format",
        "text",
        "--no-default-ignore",
        "--output-format",
        "text",
        "-e",
        "tostring()",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("keep\ngen\n");
}

#[test]
fn path_regex_post_filters_the_normalized_relative_path() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("logs")).unwrap();
    fs::create_dir_all(dir.path().join("data")).unwrap();
    fs::write(dir.path().join("logs/app_a.log"), "a").unwrap();
    fs::write(dir.path().join("logs/app_b.log"), "b").unwrap();
    fs::write(dir.path().join("data/x.json"), "x").unwrap();

    ux().args([
        "--input-format",
        "text",
        "--output-format",
        "text",
        "-e",
        "tostring()",
        "--path-regex",
        r"logs/.*\.log",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("a\nb\n");
}

#[test]
fn root_reanchors_relative_paths() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("sub");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("a.txt"), "a").unwrap();

    ux().args([
        "--input-format",
        "text",
        "--output-format",
        "text",
        "-e",
        "tostring()",
        "--root",
        root.to_str().unwrap(),
        "a.txt",
    ])
    .assert()
    .success()
    .stdout("a\n");
}

#[test]
fn invalid_path_regex_is_a_query_error_before_reading() {
    ux().args(["-e", "tostring()", "--path-regex", "(", "."])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid --path-regex"));
}

#[test]
fn post_filters_that_remove_every_file_are_not_silent() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "a").unwrap();
    // Candidates exist, so "no input files matched" is not emitted, and no
    // file is opened, so the zero-result summary is not either. The run must
    // still say why its output is empty.
    for filter in [["--path-regex", "zzzz"], ["--fuzzy", "zzzzzzzz"]] {
        let mut args = vec![
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            "tostring()",
        ];
        args.extend_from_slice(&filter);
        args.push(dir.path().to_str().unwrap());
        let output = ux().args(&args).output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{filter:?}");
        assert!(output.stdout.is_empty(), "{filter:?}");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            stderr.contains("no input files left after --fuzzy/--path-regex filtering"),
            "{filter:?}: {stderr}"
        );
    }

    // Result-affecting: it survives --quiet and carries the category field.
    let output = ux()
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            "tostring()",
            "--path-regex",
            "zzzz",
            "--quiet",
            "--error-format",
            "json",
            dir.path().to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("no input files left"), "{stderr}");
    assert!(stderr.contains("\"category\":\"result_set\""), "{stderr}");
}

#[test]
fn upstream_closing_stdin_is_eof_not_a_read_error() {
    // A real pipe, unlike the mocks in tests/lib_run.rs. An upstream that
    // exits only closes the write end: ux sees EOF, keeps the complete
    // records it read and exits 0, like every other filter. Whether the
    // upstream succeeded is the shell's business (pipefail), not ux's.
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_ux"))
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "text",
            "-e",
            "jq(.n)",
            "--error-format",
            "json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"{\"n\":1}\n{\"n\":2}\n").unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n2\n");
    assert!(
        output.stderr.is_empty(),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn upstream_cut_off_inside_a_record_is_reported() {
    // Closing the pipe mid-record leaves a truncated last line. That is a real
    // error (exit 1); the complete records before it stay visible.
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_ux"))
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "text",
            "-e",
            "jq(.n)",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"{\"n\":1}\n{\"n\":2").unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("invalid JSONL record"),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn slurp_with_source_warns_that_only_the_first_source_is_kept() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.jsonl"), "{\"n\":1}\n").unwrap();
    fs::write(dir.path().join("b.jsonl"), "{\"n\":2}\n").unwrap();

    let plain = ux()
        .args(["--input-format", "jsonl", "--with-source", "-e", "slurp()"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert_eq!(plain.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&plain.stderr).into_owned();
    assert!(stderr.contains("slurp() with --with-source"), "{stderr}");

    // The warning is informational: --quiet drops it and leaves the data alone.
    let quiet = ux()
        .args([
            "--input-format",
            "jsonl",
            "--with-source",
            "-e",
            "slurp()",
            "--quiet",
        ])
        .arg(dir.path())
        .output()
        .unwrap();
    assert_eq!(quiet.status.code(), Some(0));
    assert!(
        quiet.stderr.is_empty(),
        "{:?}",
        String::from_utf8_lossy(&quiet.stderr)
    );
    assert_eq!(quiet.stdout, plain.stdout);

    // Neither --with-source alone nor slurp() alone triggers it.
    let with_source_only = ux()
        .args(["--input-format", "jsonl", "--with-source", "-e", "jq(.n)"])
        .arg(dir.path())
        .output()
        .unwrap();
    let slurp_only = ux()
        .args(["--input-format", "jsonl", "-e", "slurp()"])
        .arg(dir.path())
        .output()
        .unwrap();
    for output in [with_source_only, slurp_only] {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(
            output.stderr.is_empty(),
            "{:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn require_match_fails_when_the_upstream_wrote_nothing() {
    // The motivating case for the flag: over stdin, an upstream that exits
    // before writing anything is indistinguishable from a genuine zero match.
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_ux"))
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "text",
            "-e",
            "jq(.n)",
            "--require-match",
            "--error-format",
            "json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(r#""code":"no_match""#),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn format_mixups_point_at_the_right_flag() {
    // JSON Lines read as one document -> suggests --input-format jsonl.
    let output = ux()
        .args([
            "--input-format",
            "auto",
            "--output-format",
            "text",
            "-e",
            "jq(.n)",
        ])
        .write_stdin("{\"n\":1}\n{\"n\":2}\n")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("--input-format jsonl"), "{stderr}");

    // One pretty-printed document read as JSON Lines -> suggests --input-format json.
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "text",
            "-e",
            "jq(.n)",
        ])
        .write_stdin("{\n  \"n\": 1\n}\n")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("pass --input-format json"), "{stderr}");
    assert!(!stderr.contains("--input-format jsonl"), "{stderr}");

    // A plain malformed document gets no misleading hint.
    let output = ux()
        .args([
            "--input-format",
            "json",
            "--output-format",
            "text",
            "-e",
            "jq(.n)",
        ])
        .write_stdin("{oops")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("invalid JSON"), "{stderr}");
    assert!(
        !stderr.contains("--input-format jsonl") && !stderr.contains("pass --input-format json"),
        "{stderr}"
    );
}

#[test]
fn several_path_regex_patterns_must_all_match() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("logs")).unwrap();
    fs::create_dir_all(dir.path().join("data")).unwrap();
    for relative in ["logs/a-app.log", "logs/b-app.log", "data/a-app.json"] {
        fs::write(dir.path().join(relative), format!("{relative}\n")).unwrap();
    }
    let run = |patterns: &[&str]| {
        let mut command = ux();
        command.args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            "tostring()",
        ]);
        for pattern in patterns {
            command.args(["--path-regex", pattern]);
        }
        command.arg(dir.path()).output().unwrap()
    };
    let stdout =
        |output: &std::process::Output| String::from_utf8_lossy(&output.stdout).into_owned();

    let output = run(&[r"^logs/"]);
    assert_eq!(stdout(&output), "logs/a-app.log\nlogs/b-app.log\n");

    // Repeatable: every pattern has to match (AND).
    let output = run(&[r"^logs/", r"a-app\.log$"]);
    assert_eq!(stdout(&output), "logs/a-app.log\n");

    // Contradictory patterns leave nothing; the run says so instead of
    // exiting silently.
    let output = run(&[r"^logs/", r"^data/"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("no input files left after --fuzzy/--path-regex filtering"),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn size_limits_pass_at_exactly_the_limit_and_fail_one_byte_below() {
    // Whole-document formats count the raw input bytes.
    let whole_document: &[(&str, &str, &str)] = &[
        ("json", "{\"a\":1}", "jq(.a)"),
        ("yaml", "a: 1", "jq(.)"),
        ("toml", "a = 1", "jq(.)"),
        ("xml", "<a>1</a>", "tostring()"),
        ("html", "<p>1</p>", "tostring()"),
    ];
    for (format, input, pipeline) in whole_document {
        let size = input.len().to_string();
        let below = (input.len() - 1).to_string();
        let output = ux()
            .args([
                "--input-format",
                format,
                "--max-input-size",
                size.as_str(),
                "--output-format",
                "text",
                "-e",
                pipeline,
            ])
            .write_stdin(*input)
            .assert()
            .success()
            .get_output()
            .clone();
        assert!(!output.stdout.is_empty(), "{format}: {output:?}");
        ux().args([
            "--input-format",
            format,
            "--max-input-size",
            below.as_str(),
            "--output-format",
            "text",
            "-e",
            pipeline,
        ])
        .write_stdin(*input)
        .assert()
        .code(1)
        .stdout("")
        .stderr(predicate::str::contains("--max-input-size"));
    }

    // Line-oriented formats count the line without its terminator.
    let lines: &[(&str, &str, &str, &str)] = &[
        ("jsonl", "{\"a\":1}", "jq(.a)", "1"),
        ("text", "abc", "tostring()", "abc"),
    ];
    for (format, line, pipeline, expected) in lines {
        let size = line.len().to_string();
        let below = (line.len() - 1).to_string();
        ux().args([
            "--input-format",
            format,
            "--max-record-size",
            size.as_str(),
            "--output-format",
            "text",
            "-e",
            pipeline,
        ])
        .write_stdin(format!("{line}\n"))
        .assert()
        .success()
        .stdout(format!("{expected}\n"));
        ux().args([
            "--input-format",
            format,
            "--max-record-size",
            below.as_str(),
            "--output-format",
            "text",
            "-e",
            pipeline,
        ])
        .write_stdin(format!("{line}\n"))
        .assert()
        .code(1)
        .stdout("")
        .stderr(predicate::str::contains("--max-record-size"));
    }
}

#[test]
fn csv_record_size_counts_field_bytes_without_delimiters() {
    // The limit counts the fields' own bytes: delimiters, the quotes around
    // a field and the record terminator are left out; a line break inside a
    // quoted field is content and counts. The README states this rule.
    let cases: &[(&str, usize)] = &[
        ("1,ok", 3),
        ("\"12345678901234567890\",x", 21),
        ("\"ab\ncd\",y", 6),
    ];
    for (record, field_bytes) in cases {
        let input = format!("id,x\n{record}\n");
        let run = |limit: usize| {
            ux().args([
                "--input-format",
                "csv",
                "--max-record-size",
                &limit.to_string(),
                "--output-format",
                "jsonl",
                "-e",
                "jq(.id | length)",
            ])
            .write_stdin(input.as_bytes().to_vec())
            .assert()
        };
        run(*field_bytes).success();
        run(field_bytes - 1)
            .code(1)
            .stderr(predicate::str::contains(
                "CSV record exceeds --max-record-size",
            ));
    }
}

#[test]
fn csv_and_tsv_reject_empty_and_duplicate_headers() {
    for (format, separator, label) in [("csv", ',', "CSV"), ("tsv", '\t', "TSV")] {
        let empty = format!("id{separator}{separator}x{separator}1{separator}2{separator}3");
        ux().args([
            "--input-format",
            format,
            "--output-format",
            "text",
            "-e",
            "jq(.)",
        ])
        .write_stdin(empty)
        .assert()
        .code(1)
        .stdout("")
        .stderr(predicate::str::contains(format!(
            "{label} headers must not be empty"
        )));
        let duplicate = format!("id{separator}id{separator}1{separator}2");
        ux().args([
            "--input-format",
            format,
            "--output-format",
            "text",
            "-e",
            "jq(.)",
        ])
        .write_stdin(duplicate)
        .assert()
        .code(1)
        .stdout("")
        .stderr(predicate::str::contains(format!(
            "duplicate {label} header `id`"
        )));
    }
}

#[test]
fn duplicate_namespace_prefixes_warn_and_the_last_binding_wins() {
    let xml = r#"<r xmlns:b="urn:books"><b:t>x</b:t></r>"#;
    let run = |bindings: &[&str]| {
        let mut command = ux();
        command.args(bindings).args([
            "--input-format",
            "xml",
            "--output-format",
            "text",
            "-e",
            r#"xpath("//b:t") | tostring()"#,
        ]);
        command
            .write_stdin(xml)
            .assert()
            .success()
            .get_output()
            .clone()
    };

    // The later binding (urn:books) is the one the document uses.
    let output = run(&["--ns", "b=urn:a", "--ns", "b=urn:books"]);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "x\n");
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("duplicate --ns prefix `b`; the later binding wins"),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Reversed, the overriding binding no longer matches the document.
    let output = run(&["--ns", "b=urn:books", "--ns", "b=urn:a"]);
    assert!(output.stdout.is_empty(), "{output:?}");
}

#[test]
fn fuzzy_and_exclude_combine_and_list_agrees_with_the_run() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("logs")).unwrap();
    fs::create_dir_all(dir.path().join("data")).unwrap();
    for relative in [
        "logs/a-prod.log",
        "logs/b-prod.log",
        "logs/c-dev.log",
        "data/a-prod.json",
    ] {
        fs::write(dir.path().join(relative), format!("{relative}\n")).unwrap();
    }
    let filters = ["--exclude", "data/*", "--fuzzy", "prod"];

    let run = ux()
        .args(filters)
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            "tostring()",
        ])
        .arg(dir.path())
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "logs/a-prod.log\nlogs/b-prod.log\n"
    );

    // --list must show exactly the set the run processes.
    let list = ux()
        .args(filters)
        .args(["--list"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert_eq!(list.status.code(), Some(0));
    let listed = String::from_utf8_lossy(&list.stdout).into_owned();
    assert!(
        listed.contains("a-prod.log") && listed.contains("b-prod.log"),
        "{listed}"
    );
    assert!(!listed.contains("c-dev.log"), "{listed}");
    assert!(!listed.contains("a-prod.json"), "{listed}");
}

#[test]
fn skip_incompatible_follows_the_first_stage() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.json"), "{\"a\":1}").unwrap();
    fs::write(dir.path().join("a.txt"), "abc\n").unwrap();
    fs::write(dir.path().join("a.xml"), "<a>1</a>").unwrap();
    let run = |pipeline: &str| {
        ux().args([
            "--skip-incompatible",
            "--output-format",
            "text",
            "-e",
            pipeline,
        ])
        .arg(dir.path())
        .output()
        .unwrap()
    };
    let stderr =
        |output: &std::process::Output| String::from_utf8_lossy(&output.stderr).into_owned();

    // xpath needs a node: only the XML file is processed.
    let output = run(r#"xpath("//a") | tostring()"#);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    let warnings = stderr(&output);
    assert!(
        warnings.contains("a.json") && warnings.contains("a.txt"),
        "{warnings}"
    );
    assert!(!warnings.contains("a.xml"), "{warnings}");

    // re needs text: the JSON document and the XML tree are skipped.
    let output = run(r#"re(r"a")"#);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "a\n");
    let warnings = stderr(&output);
    assert!(
        warnings.contains("a.json") && warnings.contains("a.xml"),
        "{warnings}"
    );
    assert!(!warnings.contains("a.txt"), "{warnings}");

    // First stages that accept any input skip nothing.
    for pipeline in ["slurp() | jq(length)", "tostring()", "captures()"] {
        let output = run(pipeline);
        assert_eq!(output.status.code(), Some(0), "{pipeline}: {output:?}");
        assert!(!stderr(&output).contains("incompatible"), "{pipeline}");
    }

    // check() takes data and text only, as its row in the stage table says,
    // so a node input is skipped like it would be for jq().
    let output = run("check(. != null)");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "{\"a\":1}\nabc\n");
    assert!(stderr(&output).contains("a.xml"), "{output:?}");
}

#[test]
fn verbose_regexes_take_comments_including_across_lines() {
    // The regex crate spells comments with the verbose flag; `(?#...)` is not
    // regex syntax at all and is rejected as an ordinary query error.
    ux().args([
        "--input-format",
        "text",
        "--output-format",
        "text",
        "-e",
        "re(r\"(?#c)a\")",
    ])
    .write_stdin("a\n")
    .assert()
    .code(2)
    .stderr(predicate::str::contains("unrecognized flag"));

    ux().args([
        "--input-format",
        "text",
        "--output-format",
        "text",
        "-e",
        "re(r\"(?x) a   # the letter\")",
    ])
    .write_stdin("a\nb\n")
    .assert()
    .success()
    .stdout("a\n");

    // A stage argument may span lines, so a verbose regex can be laid out.
    // (`|` inside the stage's string is regex syntax, not a stage separator.)
    ux().args([
        "--input-format",
        "text",
        "--output-format",
        "text",
        "-e",
        "re(r\"(?x)\n  a      # the letter\n  | b    # or this one\n\")",
    ])
    .write_stdin("a\nb\nc\n")
    .assert()
    .success()
    .stdout("a\nb\n");
}

#[test]
fn csv_and_tsv_write_one_row_per_object() {
    let input = "{\"b\":1,\"a\":\"x\"}\n{\"a\":\"with, comma\",\"b\":null}\n";

    // Without --csv-columns the header is the first record's keys in
    // lexicographic order; null leaves the cell empty.
    let csv = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "-e",
            "jq(.)",
        ])
        .write_stdin(input)
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(
        String::from_utf8_lossy(&csv.stdout),
        "a,b\nx,1\n\"with, comma\",\n"
    );
    assert!(csv.stderr.is_empty(), "{:?}", text(&csv.stderr));

    // TSV separates with a tab: a comma is no longer special, a tab is.
    let tsv = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "tsv",
            "--csv-columns",
            "b,a",
            "-e",
            "jq(.)",
        ])
        .write_stdin("{\"b\":\"x\\ty\",\"a\":\"with, comma\"}\n")
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(
        String::from_utf8_lossy(&tsv.stdout),
        "b\ta\n\"x\ty\"\twith, comma\n"
    );
}

#[test]
fn csv_columns_project_and_reorder() {
    // Keys outside the list are dropped on purpose: the caller defined the
    // table. Missing keys are left empty.
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "--csv-columns",
            "name,id",
            "-e",
            "jq(.)",
        ])
        .write_stdin("{\"id\":1,\"name\":\"Ann\",\"extra\":true}\n{\"id\":2}\n")
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "name,id\nAnn,1\n,2\n"
    );
}

#[test]
fn csv_columns_give_a_header_only_table_for_no_results() {
    // With a fixed column list the schema is known without any record, so an
    // empty result is still a readable table.
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "--csv-columns",
            "id,name",
            "-e",
            "jq(select(false))",
        ])
        .write_stdin("{\"id\":1}\n")
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "id,name\n");

    // Without the list there is nothing to derive a header from.
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "-e",
            "jq(select(false))",
        ])
        .write_stdin("{\"id\":1}\n")
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(output.stdout.is_empty(), "{output:?}");
}

#[test]
fn a_key_outside_the_header_stops_the_whole_run() {
    let dir = tempdir().unwrap();
    let first = dir.path().join("a.jsonl");
    let second = dir.path().join("b.jsonl");
    fs::write(&first, "{\"id\":1}\n{\"id\":2,\"extra\":\"x\"}\n").unwrap();
    fs::write(&second, "{\"id\":3}\n").unwrap();

    // --strict or not, nothing after the offending record is produced: the
    // rows before it stay, b.jsonl is never read.
    for strict in [false, true] {
        let mut command = ux();
        command.args(["--input-format", "jsonl", "--output-format", "csv"]);
        if strict {
            command.arg("--strict");
        }
        let output = command
            .args(["--error-format", "json", "-e", "jq(.)"])
            .arg(&first)
            .arg(&second)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "strict={strict}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "id\n1\n",
            "strict={strict}"
        );
        let diagnostics = json_lines(&output.stderr);
        assert_eq!(diagnostics.len(), 1, "strict={strict}: {diagnostics:?}");
        let error = &diagnostics[0];
        assert_eq!(error["code"], "eval");
        assert_eq!(error["stage"], "csv");
        assert_eq!(error["line"], 2);
        assert_eq!(error["record"], 2);
        let path = error["path"].as_str().unwrap();
        assert!(path.ends_with("a.jsonl") && !path.contains('\\'), "{path}");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("`extra`") && message.contains("--csv-columns"),
            "{message}"
        );
    }
}

#[test]
fn table_output_rejects_non_objects_with_a_pointed_message() {
    for (record, kind) in [
        ("[1]", "an array"),
        ("\"s\"", "a string"),
        ("7", "a number"),
        ("true", "a boolean"),
        ("null", "null"),
    ] {
        let output = ux()
            .args([
                "--input-format",
                "jsonl",
                "--output-format",
                "csv",
                "-e",
                "jq(.)",
            ])
            .write_stdin(format!("{record}\n"))
            .assert()
            .code(1)
            .get_output()
            .clone();
        assert!(output.stdout.is_empty(), "{kind}: no header without a row");
        let stderr = text(&output.stderr);
        assert!(
            stderr.contains(&format!("csv output needs an object, got {kind}")),
            "{kind}: {stderr}"
        );
        assert!(stderr.contains("jq({column: .})"), "{kind}: {stderr}");
    }

    // A text value is a string too, whatever stage produced it.
    let output = ux()
        .args([
            "--input-format",
            "json",
            "--output-format",
            "csv",
            "-e",
            "tostring()",
        ])
        .write_stdin("{}")
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(text(&output.stderr).contains("got a string"), "{output:?}");
}

#[test]
fn text_is_an_undocumented_spelling_of_tostring() {
    // The retired name keeps working, so an old pipeline neither breaks nor
    // needs a rewrite; diagnostics only ever say tostring().
    for stage in ["tostring()", "text()"] {
        let output = ux()
            .args([
                "--input-format",
                "json",
                "--output-format",
                "text",
                "-e",
                stage,
            ])
            .write_stdin("{\"a\":1}")
            .assert()
            .success()
            .get_output()
            .clone();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "{\"a\":1}\n",
            "{stage}"
        );
        assert!(output.stderr.is_empty(), "{stage}");
    }
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "-e",
            "tostring() | xpath(\"//a\")",
        ])
        .write_stdin("{}")
        .assert()
        .code(2)
        .get_output()
        .clone();
    assert!(text(&output.stderr).contains("`tostring`"), "{output:?}");

    let output = ux()
        .args(["--input-format", "jsonl", "-e", "jq(.) | re(r\"a\")"])
        .write_stdin("{}")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("got a Data object") && stderr.contains("jq(.field)"),
        "{output:?}"
    );
}

#[test]
fn a_capturing_re_cannot_feed_a_text_stage() {
    // Decided while the pipeline is compiled: exit 2 and the `query` code, with
    // the message naming both stages, before stdin is read.
    let output = ux()
        .args([
            "--input-format",
            "text",
            "-e",
            r#"re(r"(?<x>a)") | re(r"b")"#,
        ])
        .write_stdin("a")
        .assert()
        .code(2)
        .get_output()
        .clone();
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("can only produce Data, but stage 2 `re` requires Text"),
        "{output:?}"
    );
}

#[test]
fn args_file_passes_arguments_through_without_a_shell() {
    // Quotes and backslashes in the file reach the pipeline exactly as
    // written: no shell sits between the file and the argument parser.
    let dir = tempdir().unwrap();
    let args = dir.path().join("job.args");
    std::fs::write(
        &args,
        "--input-format\ntext\n-e\nre(r\"native (?<k>\\w+)\") | jq(.k)\n# output\n--output-format\njsonl\n",
    )
    .unwrap();
    let output = ux()
        .arg("--args-file")
        .arg(&args)
        .write_stdin("native heap")
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(text(&output.stdout), "\"heap\"\n");
}

#[test]
fn args_file_expands_in_place() {
    // The file's flags come where the option was; the path typed after it
    // still follows them.
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "x").unwrap();
    let args = dir.path().join("list.args");
    std::fs::write(&args, "--list\n--no-stdin\n").unwrap();
    let output = ux()
        .arg("--args-file")
        .arg(&args)
        .arg(dir.path().join("a.txt"))
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(text(&output.stdout).contains("a.txt"), "{output:?}");
}

#[test]
fn args_file_problems_are_usage_errors_before_any_input() {
    let output = ux()
        .args(["--args-file", "nowhere.args"])
        .write_stdin("{}")
        .assert()
        .code(2)
        .get_output()
        .clone();
    assert!(
        text(&output.stderr).contains("ux: --args-file nowhere.args: cannot read"),
        "{output:?}"
    );

    let dir = tempdir().unwrap();
    let args = dir.path().join("nested.args");
    std::fs::write(&args, "--args-file\nother.args\n").unwrap();
    let output = ux()
        .arg("--args-file")
        .arg(&args)
        .assert()
        .code(2)
        .get_output()
        .clone();
    assert!(
        text(&output.stderr).contains("may not be nested"),
        "{output:?}"
    );
}

#[test]
fn retired_flag_spellings_fail_with_the_replacement() {
    // The old names are gone from the interface, but an old script is told
    // exactly what to type instead of "unexpected argument".
    for (arguments, replacement) in [
        (vec!["-f", "jsonl"], "`--input-format <INPUT_FORMAT>`"),
        (vec!["--format", "jsonl"], "`--input-format <INPUT_FORMAT>`"),
        (vec!["-O", "text"], "`--output-format <OUTPUT_FORMAT>`"),
        (
            vec!["--output", "text"],
            "`--output-format <OUTPUT_FORMAT>`",
        ),
    ] {
        let output = ux()
            .args(arguments)
            .args(["-e", "tostring()", "--error-format", "json"])
            .write_stdin("{}")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = text(&output.stderr);
        assert!(stderr.contains("was removed"), "{stderr}");
        assert!(stderr.contains(replacement), "{stderr}");
    }

    // What an agent reads only shows the new spellings.
    let help = ux().args(["--help"]).output().unwrap();
    let help = text(&help.stdout);
    for current in [
        "--input-format <INPUT_FORMAT>",
        "--output-format <OUTPUT_FORMAT>",
        "--csv-columns <COLUMNS>",
        "[possible values: jsonl, text, json, csv, tsv]",
    ] {
        assert!(help.contains(current), "--help is missing {current}");
    }
    for retired in ["-f, --format", "-O, --output", "text()          "] {
        assert!(!help.contains(retired), "--help still advertises {retired}");
    }
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let script = ux().args(["--completions", shell]).output().unwrap();
        let script = text(&script.stdout);
        for current in ["input-format", "output-format", "csv-columns"] {
            assert!(script.contains(current), "{shell}: {current}");
        }
        // A retired long name would appear as a token of its own; the new
        // names only contain it as a prefix, followed by a hyphen.
        for retired in [
            "--output ",
            "--output[",
            "--output=",
            "--output)",
            "\"--output\"",
            "-l output ",
            "--format ",
            "--format[",
            "--format=",
            "\"--format\"",
            "-l format ",
        ] {
            assert!(
                !script.contains(retired),
                "{shell} still completes {retired}"
            );
        }
    }
}

#[test]
fn with_source_adds_leading_columns_to_tables() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.jsonl"), "{\"n\":1}\n{\"n\":2}\n").unwrap();
    fs::write(dir.path().join("b.jsonl"), "{\"n\":3}\n").unwrap();
    let run = |arguments: &[&str], stdin: &str| -> std::process::Output {
        let mut command = ux();
        command
            .current_dir(dir.path())
            .args(arguments)
            .write_stdin(stdin.as_bytes().to_vec())
            .output()
            .unwrap()
    };
    let stdout =
        |output: &std::process::Output| String::from_utf8_lossy(&output.stdout).into_owned();

    // Files: the path as given, then the line and the record of each row.
    let output = run(
        &[
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "--with-source",
            "-e",
            "jq({n})",
            "a.jsonl",
            "b.jsonl",
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        stdout(&output),
        "source_path,source_line,source_record,n\na.jsonl,1,1,1\na.jsonl,2,2,2\nb.jsonl,1,1,3\n"
    );

    // stdin has no path but still has line numbers; --csv-columns names data
    // columns only.
    let output = run(
        &[
            "--input-format",
            "jsonl",
            "--output-format",
            "tsv",
            "--with-source",
            "--csv-columns",
            "n",
            "-e",
            "jq({n, other: 1})",
        ],
        "{\"n\":1}\n",
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        stdout(&output),
        "source_path\tsource_line\tsource_record\tn\n\t1\t1\t1\n"
    );

    // A raw document has no line number.
    let output = run(
        &[
            "--input-format",
            "text",
            "--text-mode",
            "raw",
            "--output-format",
            "csv",
            "--with-source",
            "-e",
            "jq({text: .})",
        ],
        "abc",
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        stdout(&output),
        "source_path,source_line,source_record,text\n,,1,abc\n"
    );

    // Under --path-spec the captures get a column of their own.
    let output = run(
        &[
            "--path-spec",
            "{f:glob:*.jsonl}",
            "--root",
            ".",
            "--output-format",
            "csv",
            "--with-source",
            "-e",
            "jq({n})",
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let table = stdout(&output);
    assert!(
        table.starts_with("source_path,source_line,source_record,source_captures,n\n"),
        "{table}"
    );
    assert!(
        table.contains(",1,1,\"{\"\"f\"\":\"\"a.jsonl\"\"}\",1\n"),
        "{table}"
    );

    // A data key with the name of a source column is refused before any
    // output: two columns with one name would make the row ambiguous.
    let output = run(
        &[
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "--with-source",
            "--error-format",
            "json",
            "-e",
            "jq({source_record: .n})",
        ],
        "{\"n\":1}\n",
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = &json_lines(&output.stderr)[0];
    assert_eq!(error["stage"], "csv");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("collides with the source column `source_record`"),
        "{message}"
    );

    // --csv-columns cannot place a source column itself.
    let output = run(
        &[
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "--with-source",
            "--csv-columns",
            "n,source_path",
            "-e",
            "jq(.)",
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        text(&output.stderr).contains("list data columns only"),
        "{output:?}"
    );
}

#[test]
fn key_order_writes_the_listed_keys_first() {
    // The default keeps every object in lexicographic key order; the option
    // is the way to choose another order without a cost for anyone else.
    let input = "{\"m\":3,\"z\":1,\"a\":2}\n";
    let plain = ux()
        .args(["--input-format", "jsonl", "-e", "jq(.)"])
        .write_stdin(input)
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "{\"a\":2,\"m\":3,\"z\":1}\n"
    );

    let ordered = ux()
        .args([
            "--input-format",
            "jsonl",
            "--key-order",
            "z,m",
            "-e",
            "jq(.)",
        ])
        .write_stdin(input)
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(ordered.stderr.is_empty(), "{ordered:?}");
    assert_eq!(
        String::from_utf8_lossy(&ordered.stdout),
        "{\"z\":1,\"m\":3,\"a\":2}\n"
    );

    // The array output follows suit, pretty or compact.
    for (extra, expected) in [
        (vec!["--compact"], "[{\"z\":1,\"m\":3,\"a\":2}]\n"),
        (
            vec![],
            "[\n  {\n    \"z\": 1,\n    \"m\": 3,\n    \"a\": 2\n  }\n]\n",
        ),
    ] {
        let output = ux()
            .args([
                "--input-format",
                "jsonl",
                "--output-format",
                "json",
                "--key-order",
                "z,m",
            ])
            .args(extra)
            .arg("-e")
            .arg("jq(.)")
            .write_stdin(input)
            .assert()
            .success()
            .get_output()
            .clone();
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    }

    // Listing the keys in their default order changes nothing.
    let same = ux()
        .args([
            "--input-format",
            "jsonl",
            "--key-order",
            "a,m,z",
            "-e",
            "jq(.)",
        ])
        .write_stdin(input)
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(same.stdout, plain.stdout);
}

#[test]
fn check_stage_asserts_each_record_and_passes_through() {
    // check() passes the record through unchanged when the filter is truthy.
    ux().args([
        "--input-format",
        "jsonl",
        "--output-format",
        "text",
        "-e",
        "check(.n > 0) | jq(.n)",
    ])
    .write_stdin("{\"n\":1}\n{\"n\":2}\n")
    .assert()
    .success()
    .stdout("1\n2\n");
}

#[test]
fn check_stage_fails_the_run_on_a_violating_record() {
    // A record that fails the assertion is an eval error (exit 1), not silent.
    ux().args([
        "--input-format",
        "jsonl",
        "--output-format",
        "text",
        "-e",
        "check(.n > 0) | jq(.n)",
    ])
    .write_stdin("{\"n\":1}\n{\"n\":-5}\n")
    .assert()
    .code(1)
    .stderr(predicate::str::contains("check failed"));
}

#[test]
fn size_limits_report_clear_errors() {
    ux().args([
        "--input-format",
        "json",
        "--max-input-size",
        "3",
        "-e",
        "tostring()",
    ])
    .write_stdin("{\"a\":1}")
    .assert()
    .code(1)
    .stderr(predicate::str::contains("--max-input-size"));

    ux().args([
        "--input-format",
        "jsonl",
        "--max-record-size",
        "3",
        "-e",
        "tostring()",
    ])
    .write_stdin("{\"a\":1}\n")
    .assert()
    .code(1)
    .stderr(predicate::str::contains("--max-record-size"));
}

#[test]
fn file_discovery_is_deterministic_and_prunes_ignored_dirs() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("b.json"), "{\"n\":2}\n").unwrap();
    fs::write(dir.path().join("a.json"), "{\"n\":1}\n").unwrap();
    fs::create_dir_all(dir.path().join("target")).unwrap();
    fs::write(dir.path().join("target/generated.json"), "{\"n\":9}\n").unwrap();

    ux().args([
        "--input-format",
        "jsonl",
        "--output-format",
        "text",
        "-e",
        "jq(.n)",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("1\n2\n");
}

#[test]
fn fuzzy_filters_discovered_files() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("prodconfig.yaml"), "hit\n").unwrap();
    fs::write(dir.path().join("unrelated.txt"), "miss\n").unwrap();
    ux().args([
        "--input-format",
        "text",
        "--fuzzy",
        "prodconfig",
        "--output-format",
        "text",
        "-e",
        "tostring()",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("hit\n");
}

#[test]
fn empty_glob_succeeds_with_warning() {
    let dir = tempdir().unwrap();
    let pattern = format!("{}/*.none", dir.path().to_str().unwrap());
    ux().args(["-e", "tostring()", &pattern])
        .assert()
        .success()
        .stderr(predicate::str::contains("no input files matched"));
}

#[test]
fn skip_incompatible_only_handles_the_first_stage() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("data.json"), "{\"a\":1}\n").unwrap();
    fs::write(dir.path().join("page.html"), "<a href=\"/x\">x</a>").unwrap();
    ux().args([
        "--skip-incompatible",
        "--output-format",
        "text",
        "-e",
        r#"xpath("//a") | attr("href")"#,
        dir.path().join("data.json").to_str().unwrap(),
        dir.path().join("page.html").to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("/x\n")
    .stderr(predicate::str::contains("incompatible"));
}

#[test]
fn json_output_is_pretty_and_compact_flag_works() {
    ux().args([
        "--input-format",
        "jsonl",
        "--output-format",
        "json",
        "-e",
        "jq(.)",
    ])
    .write_stdin("1\n2\n")
    .assert()
    .success()
    .stdout("[\n  1,\n  2\n]\n");

    ux().args([
        "--input-format",
        "jsonl",
        "--output-format",
        "json",
        "--compact",
        "-e",
        "jq(.)",
    ])
    .write_stdin("1\n2\n")
    .assert()
    .success()
    .stdout("[1,2]\n");
}

#[test]
fn line_buffered_emits_before_stdin_is_closed() {
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_ux"))
        .args([
            "--line-buffered",
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            "tostring()",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"hello\n").unwrap();
    stdin.flush().unwrap();

    let mut stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut buffer = [0_u8; 64];
        let read = stdout.read(&mut buffer).unwrap();
        let _ = sender.send(String::from_utf8_lossy(&buffer[..read]).into_owned());
    });

    let received = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("--line-buffered produced no output before EOF");
    assert_eq!(received, "hello\n");
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
}

#[test]
fn nan_and_large_integers_follow_the_jq_contract() {
    ux().args(["--input-format", "json", "-e", "jq(nan)"])
        .write_stdin("null")
        .assert()
        .success()
        .stdout("null\n");

    ux().args(["--input-format", "json", "-e", "jq(.)"])
        .write_stdin(r#"{"n":123456789012345678901234567890}"#)
        .assert()
        .success()
        .stdout(predicate::str::contains("123456789012345678901234567890"));
}

// §6.4 HTML 容错专项：这些用例固定 sxd_html/html5ever 的实际行为，
// 升级 DOM 后端或 html5ever 版本时必须重跑，避免静默改变查询结果。

fn html_stdout(html: &str, pipeline: &str) -> String {
    let output = ux()
        .args([
            "--input-format",
            "html",
            "--output-format",
            "text",
            "-e",
            pipeline,
        ])
        .write_stdin(html)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    String::from_utf8(output).unwrap()
}

#[test]
fn html_implicit_tbody_breaks_direct_table_tr_xpath() {
    let html = "<table><tr><td>x</td></tr></table>";
    // html5ever inserts <tbody>, so //table/tr is a zero-match, not an error.
    assert_eq!(html_stdout(html, r#"xpath("//table/tr") | tostring()"#), "");
    assert_eq!(
        html_stdout(html, r#"xpath("//table/tbody/tr") | tostring()"#),
        "x\n"
    );
}

#[test]
fn html_template_contents_are_visible_to_xpath() {
    let html = r#"<template><p id="t">inside</p></template><p id="o">outside</p>"#;
    assert_eq!(html_stdout(html, r#"xpath("//p") | attr("id")"#), "t\no\n");
}

#[test]
fn html_noscript_markup_stays_raw_text() {
    let html = r#"<noscript><p id="n">inside</p></noscript><p id="o">outside</p>"#;
    // With scripting enabled, noscript body is raw text: no <p> element inside it.
    assert_eq!(html_stdout(html, r#"xpath("//p") | attr("id")"#), "o\n");
    assert_eq!(
        html_stdout(html, r#"xpath("//noscript") | tostring()"#),
        "<p id=\"n\">inside</p>\n"
    );
}

#[test]
fn html_folds_element_and_attribute_names_to_lowercase() {
    let html = r#"<DIV ID="upper"><A HREF="/u">x</A></DIV>"#;
    assert_eq!(html_stdout(html, r#"xpath("//a") | attr("href")"#), "/u\n");
    assert_eq!(html_stdout(html, r#"xpath("//A") | attr("HREF")"#), "");
}
