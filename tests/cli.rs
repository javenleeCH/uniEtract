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
        "-O",
        "text",
    ])
    .write_stdin(r#"{"items":[{"msg":"user=42"},{"msg":"user=7"}]}"#)
    .assert()
    .success()
    .stdout("42\n7\n");
}

#[test]
fn jsonl_records_keep_line_and_record_numbers() {
    ux().args(["-f", "jsonl", "-e", "jq(.)", "--with-source"])
        .write_stdin("{\"a\":1}\n\n{\"a\":2}\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"record\":2"))
        .stdout(predicate::str::contains("\"line\":3"));
}

#[test]
fn yaml_toml_csv_tsv_are_normalized_to_data() {
    ux().args(["-f", "yaml", "-O", "text", "-e", "jq(.name)"])
        .write_stdin("---\nname: alice\n---\nname: bob\n")
        .assert()
        .success()
        .stdout("alice\nbob\n");

    ux().args(["-f", "toml", "-O", "text", "-e", "jq(.name)"])
        .write_stdin("name = \"carol\"\n")
        .assert()
        .success()
        .stdout("carol\n");

    ux().args(["-f", "csv", "-O", "text", "-e", "jq(.id)"])
        .write_stdin("id,name\n1,a\n2,b\n")
        .assert()
        .success()
        .stdout("1\n2\n");

    ux().args(["-f", "tsv", "-O", "text", "-e", "jq(.id)"])
        .write_stdin("id\tname\n3\tc\n")
        .assert()
        .success()
        .stdout("3\n");
}

#[test]
fn html_xpath_and_attribute_nodes() {
    ux().args([
        "-f",
        "html",
        "-O",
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
    ux().args(["-f", "xml", "-e", "text()"])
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
        "-f",
        "jsonl",
        "-O",
        "text",
        "-e",
        "slurp() | jq(length)",
        dir.path().join("a.jsonl").to_str().unwrap(),
        dir.path().join("b.jsonl").to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("3\n");

    ux().args(["-f", "jsonl", "-e", "slurp()"])
        .write_stdin("")
        .assert()
        .success()
        .stdout("[]\n");
}

#[test]
fn slurp_with_json_output_produces_nested_array() {
    // `-O json` wraps all results in one array, and slurp() has already made
    // its single result an array of every record from every file. The shape
    // [[record, record, ...]] is pinned by parsing, not by a substring.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.jsonl"), "{\"n\":1}\n{\"n\":2}\n").unwrap();
    fs::write(dir.path().join("b.jsonl"), "{\"n\":3}\n").unwrap();
    let output = ux()
        .args(["-f", "jsonl", "-O", "json", "-e", "slurp() | jq(.)"])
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
        "-f",
        "text",
        "--text-mode",
        "raw",
        "-O",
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
    ux().args(["-f", "jsonl", "-e", "slurp() | xpath(\"//a\")"])
        .write_stdin("{\"a\":1}\n")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("requires Node"));

    ux().args(["-f", "json", "-e", "xpath(\"//a\")"])
        .write_stdin("{}")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("produces Data"));
}

#[test]
fn parameter_contradictions_exit_two() {
    ux().args(["-e", "text()", "-O", "text", "--with-source"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("mutually exclusive"));

    ux().args(["-e", "text()", "-", "-"]).assert().code(2);

    ux().args(["-e", "text()", "--exclude", "["])
        .assert()
        .code(2);
}

#[test]
fn max_results_errors_instead_of_truncating() {
    ux().args([
        "-f",
        "jsonl",
        "-O",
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
    command.args(["-f", "jsonl", "-O", "text", "-e", "jq(.a)"]);
    command.write_stdin(input);
    command.assert().success().stdout("1\n");
}

#[test]
fn gbk_fallback_is_decoded() {
    let mut command = ux();
    command.args([
        "-f",
        "text",
        "--text-mode",
        "raw",
        "--encoding",
        "auto",
        "-O",
        "text",
        "-e",
        "text()",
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
            "-f",
            "text",
            "--text-mode",
            "raw",
            "--encoding",
            encoding,
            "-O",
            "text",
            "-e",
            "text()",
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
            "-f",
            "text",
            "--text-mode",
            "raw",
            "--encoding",
            encoding,
            "-O",
            "text",
            "-e",
            "text()",
        ]);
        command.write_stdin(four_byte.clone());
        let out = command.assert().success().get_output().clone();
        assert_eq!(out.stdout, "𠀀\n".as_bytes(), "encoding={encoding}");
    }
}

#[test]
fn binary_input_is_skipped_with_warning() {
    let mut command = ux();
    command.args(["-f", "text", "--text-mode", "raw", "-e", "text()"]);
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
        "-f",
        "text",
        "--text-mode",
        "raw",
        "--force-text",
        "-O",
        "text",
        "-e",
        "text()",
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
        "-f",
        "text",
        "--text-mode",
        "raw",
        "--force-text",
        "-O",
        "text",
        "-e",
        "text()",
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
        "-f",
        "json",
        "-O",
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
        "-f",
        "json",
        "--strict",
        "-O",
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
        "-f",
        "text",
        "-O",
        "text",
        "-e",
        "text()",
        dir.path().to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout("keep\n");

    // --no-default-ignore: target/ contents are included.
    ux().args([
        "-f",
        "text",
        "--no-default-ignore",
        "-O",
        "text",
        "-e",
        "text()",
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
        "-f",
        "text",
        "-O",
        "text",
        "-e",
        "text()",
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
        "-f",
        "text",
        "-O",
        "text",
        "-e",
        "text()",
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
    ux().args(["-e", "text()", "--path-regex", "(", "."])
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
        let mut args = vec!["-f", "text", "-O", "text", "-e", "text()"];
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
            "-f",
            "text",
            "-O",
            "text",
            "-e",
            "text()",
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
            "-f",
            "jsonl",
            "-O",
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
        .args(["-f", "jsonl", "-O", "text", "-e", "jq(.n)"])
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
        .args(["-f", "jsonl", "--with-source", "-e", "slurp()"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert_eq!(plain.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&plain.stderr).into_owned();
    assert!(stderr.contains("slurp() with --with-source"), "{stderr}");

    // The warning is informational: --quiet drops it and leaves the data alone.
    let quiet = ux()
        .args(["-f", "jsonl", "--with-source", "-e", "slurp()", "--quiet"])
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
        .args(["-f", "jsonl", "--with-source", "-e", "jq(.n)"])
        .arg(dir.path())
        .output()
        .unwrap();
    let slurp_only = ux()
        .args(["-f", "jsonl", "-e", "slurp()"])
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
            "-f",
            "jsonl",
            "-O",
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
    // JSON Lines read as one document -> suggests -f jsonl.
    let output = ux()
        .args(["-f", "auto", "-O", "text", "-e", "jq(.n)"])
        .write_stdin("{\"n\":1}\n{\"n\":2}\n")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("-f jsonl"), "{stderr}");

    // One pretty-printed document read as JSON Lines -> suggests -f json.
    let output = ux()
        .args(["-f", "jsonl", "-O", "text", "-e", "jq(.n)"])
        .write_stdin("{\n  \"n\": 1\n}\n")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("pass -f json"), "{stderr}");
    assert!(!stderr.contains("-f jsonl"), "{stderr}");

    // A plain malformed document gets no misleading hint.
    let output = ux()
        .args(["-f", "json", "-O", "text", "-e", "jq(.n)"])
        .write_stdin("{oops")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("invalid JSON"), "{stderr}");
    assert!(
        !stderr.contains("-f jsonl") && !stderr.contains("pass -f json"),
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
        command.args(["-f", "text", "-O", "text", "-e", "text()"]);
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
        ("xml", "<a>1</a>", "text()"),
        ("html", "<p>1</p>", "text()"),
    ];
    for (format, input, pipeline) in whole_document {
        let size = input.len().to_string();
        let below = (input.len() - 1).to_string();
        let output = ux()
            .args([
                "-f",
                format,
                "--max-input-size",
                size.as_str(),
                "-O",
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
            "-f",
            format,
            "--max-input-size",
            below.as_str(),
            "-O",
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
        ("text", "abc", "text()", "abc"),
    ];
    for (format, line, pipeline, expected) in lines {
        let size = line.len().to_string();
        let below = (line.len() - 1).to_string();
        ux().args([
            "-f",
            format,
            "--max-record-size",
            size.as_str(),
            "-O",
            "text",
            "-e",
            pipeline,
        ])
        .write_stdin(format!("{line}\n"))
        .assert()
        .success()
        .stdout(format!("{expected}\n"));
        ux().args([
            "-f",
            format,
            "--max-record-size",
            below.as_str(),
            "-O",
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
                "-f",
                "csv",
                "--max-record-size",
                &limit.to_string(),
                "-O",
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
        ux().args(["-f", format, "-O", "text", "-e", "jq(.)"])
            .write_stdin(empty)
            .assert()
            .code(1)
            .stdout("")
            .stderr(predicate::str::contains(format!(
                "{label} headers must not be empty"
            )));
        let duplicate = format!("id{separator}id{separator}1{separator}2");
        ux().args(["-f", format, "-O", "text", "-e", "jq(.)"])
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
            "-f",
            "xml",
            "-O",
            "text",
            "-e",
            r#"xpath("//b:t") | text()"#,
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
        .args(["-f", "text", "-O", "text", "-e", "text()"])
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
        ux().args(["--skip-incompatible", "-O", "text", "-e", pipeline])
            .arg(dir.path())
            .output()
            .unwrap()
    };
    let stderr =
        |output: &std::process::Output| String::from_utf8_lossy(&output.stderr).into_owned();

    // xpath needs a node: only the XML file is processed.
    let output = run(r#"xpath("//a") | text()"#);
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
    for pipeline in ["slurp() | jq(length)", "text()", "captures()"] {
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
    ux().args(["-f", "text", "-O", "text", "-e", "re(r\"(?#c)a\")"])
        .write_stdin("a\n")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unrecognized flag"));

    ux().args([
        "-f",
        "text",
        "-O",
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
        "-f",
        "text",
        "-O",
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
fn check_stage_asserts_each_record_and_passes_through() {
    // check() passes the record through unchanged when the filter is truthy.
    ux().args(["-f", "jsonl", "-O", "text", "-e", "check(.n > 0) | jq(.n)"])
        .write_stdin("{\"n\":1}\n{\"n\":2}\n")
        .assert()
        .success()
        .stdout("1\n2\n");
}

#[test]
fn check_stage_fails_the_run_on_a_violating_record() {
    // A record that fails the assertion is an eval error (exit 1), not silent.
    ux().args(["-f", "jsonl", "-O", "text", "-e", "check(.n > 0) | jq(.n)"])
        .write_stdin("{\"n\":1}\n{\"n\":-5}\n")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("check failed"));
}

#[test]
fn size_limits_report_clear_errors() {
    ux().args(["-f", "json", "--max-input-size", "3", "-e", "text()"])
        .write_stdin("{\"a\":1}")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("--max-input-size"));

    ux().args(["-f", "jsonl", "--max-record-size", "3", "-e", "text()"])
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
        "-f",
        "jsonl",
        "-O",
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
        "-f",
        "text",
        "--fuzzy",
        "prodconfig",
        "-O",
        "text",
        "-e",
        "text()",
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
    ux().args(["-e", "text()", &pattern])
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
        "-O",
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
    ux().args(["-f", "jsonl", "-O", "json", "-e", "jq(.)"])
        .write_stdin("1\n2\n")
        .assert()
        .success()
        .stdout("[\n  1,\n  2\n]\n");

    ux().args(["-f", "jsonl", "-O", "json", "--compact", "-e", "jq(.)"])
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
            "-f",
            "text",
            "-O",
            "text",
            "-e",
            "text()",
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
    ux().args(["-f", "json", "-e", "jq(nan)"])
        .write_stdin("null")
        .assert()
        .success()
        .stdout("null\n");

    ux().args(["-f", "json", "-e", "jq(.)"])
        .write_stdin(r#"{"n":123456789012345678901234567890}"#)
        .assert()
        .success()
        .stdout(predicate::str::contains("123456789012345678901234567890"));
}

// §6.4 HTML 容错专项：这些用例固定 sxd_html/html5ever 的实际行为，
// 升级 DOM 后端或 html5ever 版本时必须重跑，避免静默改变查询结果。

fn html_stdout(html: &str, pipeline: &str) -> String {
    let output = ux()
        .args(["-f", "html", "-O", "text", "-e", pipeline])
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
    assert_eq!(html_stdout(html, r#"xpath("//table/tr") | text()"#), "");
    assert_eq!(
        html_stdout(html, r#"xpath("//table/tbody/tr") | text()"#),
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
        html_stdout(html, r#"xpath("//noscript") | text()"#),
        "<p id=\"n\">inside</p>\n"
    );
}

#[test]
fn html_folds_element_and_attribute_names_to_lowercase() {
    let html = r#"<DIV ID="upper"><A HREF="/u">x</A></DIV>"#;
    assert_eq!(html_stdout(html, r#"xpath("//a") | attr("href")"#), "/u\n");
    assert_eq!(html_stdout(html, r#"xpath("//A") | attr("HREF")"#), "");
}
