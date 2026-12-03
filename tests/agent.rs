//! Executable contract for developers and AI agents.
//!
//! These tests pin the parts of the CLI an automation caller depends on:
//! stdout purity, structured stderr, stable exit codes, input inventory,
//! help/completions, and hard-limit behaviour.

use std::fs;

use assert_cmd::Command;
use serde_json::Value as JsonValue;
use tempfile::tempdir;

fn ux() -> Command {
    Command::cargo_bin("ux").unwrap()
}

fn json_lines(bytes: &[u8]) -> Vec<JsonValue> {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).expect("each diagnostic line must be JSON"))
        .collect()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn error_format_json_reports_usage_errors_as_one_object() {
    let assert = ux()
        .args([
            "-e",
            "tostring()",
            "--output-format",
            "text",
            "--with-source",
            "--error-format",
            "json",
        ])
        .assert()
        .code(2);
    let output = assert.get_output();
    assert!(output.stdout.is_empty(), "stdout must carry data only");
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "usage");
    assert_eq!(diagnostics[0]["exit_code"], 2);
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .contains("mutually exclusive")
    );
}

#[test]
fn error_format_json_reports_compile_and_runtime_errors() {
    let compile = ux()
        .args([
            "-e",
            "jq(. |",
            "--input-format",
            "json",
            "--error-format",
            "json",
        ])
        .write_stdin("{}")
        .assert()
        .code(2)
        .get_output()
        .clone();
    let diagnostic = json_lines(&compile.stderr);
    assert_eq!(diagnostic[0]["code"], "query");
    assert_eq!(diagnostic[0]["exit_code"], 2);

    let runtime = ux()
        .args([
            "--input-format",
            "xml",
            "-e",
            "tostring()",
            "--error-format",
            "json",
        ])
        .write_stdin("<root><broken></root>")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let diagnostic = json_lines(&runtime.stderr);
    assert_eq!(diagnostic[0]["code"], "runtime");
    assert_eq!(diagnostic[0]["exit_code"], 1);
    assert!(
        diagnostic[0]["message"]
            .as_str()
            .unwrap()
            .contains("invalid XML")
    );
}

#[test]
fn eval_diagnostics_carry_stage_and_origin() {
    let output = ux()
        .args([
            "--input-format",
            "json",
            "-e",
            r#"jq(error("boom"))"#,
            "--error-format",
            "json",
        ])
        .write_stdin("null")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let diagnostic = json_lines(&output.stderr);
    assert_eq!(diagnostic[0]["code"], "eval");
    assert_eq!(diagnostic[0]["stage"], "jq");
    assert_eq!(diagnostic[0]["path"], JsonValue::Null);
    assert!(diagnostic[0].get("line").is_some());
    assert!(diagnostic[0].get("record").is_some());
    assert!(diagnostic[0]["message"].as_str().unwrap().contains("boom"));
}

#[test]
fn json_error_format_keeps_stdout_parseable() {
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "-e",
            "jq(.)",
            "--compact",
            "--error-format",
            "json",
        ])
        .write_stdin("1\n2\n")
        .assert()
        .success()
        .get_output()
        .clone();
    let values = json_lines(&output.stdout);
    assert_eq!(values.len(), 2);
    assert_eq!(values[0], 1);
    assert_eq!(values[1], 2);
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "warning");
    assert_eq!(diagnostics[0]["exit_code"], 0);
}

#[test]
fn quiet_suppresses_warnings_but_never_errors() {
    // Informational warnings (not result-affecting) stay suppressed by --quiet.
    // `--compact` with `--output-format text` triggers such a warning, and stdin avoids any
    // file-open errors.
    let suppressible = ux()
        .args([
            "-e",
            "tostring()",
            "--output-format",
            "text",
            "--compact",
            "--quiet",
        ])
        .write_stdin("null")
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(
        suppressible.stderr.is_empty(),
        "{:?}",
        text(&suppressible.stderr)
    );

    // Result-affecting warnings survive --quiet: an agent must still see that
    // zero inputs matched, even when it asked to silence warnings.
    let dir = tempdir().unwrap();
    let pattern = format!("{}/*.none", dir.path().to_str().unwrap());
    let result_set = ux()
        .args([
            "-e",
            "tostring()",
            "--quiet",
            "--error-format",
            "json",
            &pattern,
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(result_set.stdout.is_empty());
    let diagnostics = json_lines(&result_set.stderr);
    assert_eq!(diagnostics.len(), 1, "{:?}", text(&result_set.stderr));
    assert_eq!(diagnostics[0]["code"], "warning");
    assert_eq!(diagnostics[0]["category"], "result_set");
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .contains("no input files matched")
    );

    let failure = ux()
        .args([
            "-e",
            "tostring()",
            "--exclude",
            "[",
            "--quiet",
            "--error-format",
            "json",
        ])
        .assert()
        .code(2)
        .get_output()
        .clone();
    let diagnostics = json_lines(&failure.stderr);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "usage");
}

#[test]
fn warnings_are_structured_when_error_format_is_json() {
    let dir = tempdir().unwrap();
    let pattern = format!("{}/*.none", dir.path().to_str().unwrap());
    let output = ux()
        .args(["-e", "tostring()", "--error-format", "json", &pattern])
        .assert()
        .success()
        .get_output()
        .clone();
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "warning");
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .contains("no input files matched")
    );
}

#[test]
fn zsh_fish_and_elvish_completion_scripts_are_generated() {
    // bash and powershell are covered above; these three were never
    // asserted, so a clap_complete upgrade could break them unnoticed.
    for (shell, marker) in [
        ("zsh", "#compdef ux"),
        ("fish", "complete -c ux"),
        ("elvish", "use builtin;"),
    ] {
        let output = ux()
            .args(["--completions", shell])
            .assert()
            .success()
            .get_output()
            .clone();
        let script = text(&output.stdout);
        assert!(script.contains(marker), "{shell}: {script}");
        // Every flag reaches the script, including the newest one.
        assert!(script.contains("require-match"), "{shell}: {script}");
        assert!(output.stderr.is_empty(), "{shell}");
    }
}

#[test]
fn list_outputs_a_stable_inventory_without_a_pipeline() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("b.json"), "not json at all").unwrap();
    fs::write(dir.path().join("a.json"), "also not json").unwrap();
    let output = ux()
        .args(["--list", dir.path().to_str().unwrap()])
        .assert()
        .success()
        .get_output()
        .clone();
    let entries = json_lines(&output.stdout);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["type"], "file");
    assert_eq!(entries[1]["type"], "file");
    assert!(entries[0]["path"].as_str().unwrap().ends_with("a.json"));
    assert!(entries[1]["path"].as_str().unwrap().ends_with("b.json"));
    assert!(!entries[0]["path"].as_str().unwrap().contains('\\'));
    assert!(output.stderr.is_empty());
}

#[test]
fn list_marks_stdin_and_does_not_open_files() {
    let output = ux()
        .args(["--list", "-"])
        .assert()
        .success()
        .get_output()
        .clone();
    let entries = json_lines(&output.stdout);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["type"], "stdin");
    assert_eq!(entries[0]["path"], JsonValue::Null);
}

#[test]
fn list_appends_an_extension_derived_format_hint() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.json"), "not json").unwrap();
    fs::write(dir.path().join("b.csv"), "not csv").unwrap();
    fs::write(dir.path().join("extensionless"), "not jsonl").unwrap();

    let output = ux()
        .args(["--list", dir.path().to_str().unwrap()])
        .assert()
        .success()
        .get_output()
        .clone();
    let entries = json_lines(&output.stdout);
    assert_eq!(entries.len(), 3);
    // Extension-derived hints (content-free: --list never opens files).
    let a = entries
        .iter()
        .find(|e| e["path"].as_str().unwrap().ends_with("a.json"))
        .unwrap();
    assert_eq!(a["format"], "json");
    let b = entries
        .iter()
        .find(|e| e["path"].as_str().unwrap().ends_with("b.csv"))
        .unwrap();
    assert_eq!(b["format"], "csv");
    // Unknown extension: field is omitted rather than guessed.
    let c = entries
        .iter()
        .find(|e| e["path"].as_str().unwrap().ends_with("extensionless"))
        .unwrap();
    assert!(c.get("format").is_none(), "{c}");

    // Explicit --input-format overrides the hint for every entry.
    let forced = ux()
        .args([
            "--list",
            "--input-format",
            "text",
            dir.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    for entry in json_lines(&forced.stdout) {
        assert_eq!(entry["format"], "text");
    }
}

#[test]
fn completions_script_is_generated_without_other_arguments() {
    let bash = ux()
        .args(["--completions", "bash"])
        .assert()
        .success()
        .get_output()
        .clone();
    let script = text(&bash.stdout);
    assert!(script.contains("_ux"));
    assert!(script.contains("complete"));
    assert!(bash.stderr.is_empty());

    let powershell = ux()
        .args(["--completions", "powershell"])
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(text(&powershell.stdout).contains("Register-ArgumentCompleter"));
}

#[test]
fn help_documents_the_agent_contract() {
    let long = ux()
        .args(["--help"])
        .assert()
        .success()
        .get_output()
        .clone();
    let help = text(&long.stdout);
    for expected in [
        "AGENT CONTRACT",
        "STAGES",
        "EXAMPLES",
        "--error-format",
        "--quiet",
        "--list",
        "--completions",
        "stdin",
    ] {
        assert!(help.contains(expected), "--help is missing {expected}");
    }
    assert!(
        help.contains("Usage: ux "),
        "help must use a stable bin name on every platform"
    );
    let short = ux().args(["-h"]).assert().success().get_output().clone();
    assert!(text(&short.stdout).contains("Examples:"));
}

#[test]
fn unbound_xpath_prefix_is_a_query_error_not_a_panic() {
    let output = ux()
        .args([
            "--input-format",
            "xml",
            "-e",
            r#"xpath("//x:book")"#,
            "--error-format",
            "json",
        ])
        .write_stdin(r#"<root xmlns:x="urn:books"><x:book/></root>"#)
        .assert()
        .code(2)
        .get_output()
        .clone();
    let diagnostic = json_lines(&output.stderr);
    assert_eq!(diagnostic[0]["code"], "query");
    assert!(
        diagnostic[0]["message"]
            .as_str()
            .unwrap()
            .contains("not bound")
    );
}

#[test]
fn namespace_binding_matches_by_uri() {
    ux().args([
        "--ns",
        "b=urn:books",
        "--input-format",
        "xml",
        "--output-format",
        "text",
        "-e",
        r#"xpath("//b:book") | attr("sku")"#,
    ])
    .write_stdin(r#"<root xmlns="urn:books"><book sku="NS-1"/></root>"#)
    .assert()
    .success()
    .stdout("NS-1\n");
}

#[test]
fn max_results_stops_immediately_across_files() {
    let dir = tempdir().unwrap();
    let first = dir.path().join("a.jsonl");
    let second = dir.path().join("b.jsonl");
    fs::write(&first, "1\n2\n").unwrap();
    fs::write(&second, "3\n4\n").unwrap();
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "text",
            "--max-results",
            "1",
            "-e",
            "jq(.)",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
        ])
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert_eq!(text(&output.stdout), "1\n");
    assert_eq!(
        text(&output.stderr).matches("--max-results").count(),
        1,
        "the limit diagnostic must be emitted exactly once"
    );
}

#[test]
fn max_results_never_emits_a_partial_json_aggregate() {
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "json",
            "--max-results",
            "1",
            "-e",
            "jq(.)",
        ])
        .write_stdin("1\n2\n")
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    let limited = ux()
        .args([
            "--input-format",
            "jsonl",
            "--max-results",
            "1",
            "-e",
            "jq(.)",
            "--error-format",
            "json",
        ])
        .write_stdin("1\n2\n")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let diagnostic = json_lines(&limited.stderr);
    assert_eq!(diagnostic[0]["code"], "limit_exceeded");
    assert_eq!(diagnostic[0]["exit_code"], 1);
}

#[test]
fn transcoded_input_respects_max_input_size_before_decoding() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("utf16.txt");
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "hello world".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, bytes).unwrap();
    let output = ux()
        .args([
            "--encoding",
            "utf-16le",
            "--max-input-size",
            "4",
            "--input-format",
            "text",
            "-e",
            "tostring()",
            path.to_str().unwrap(),
        ])
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    assert!(text(&output.stderr).contains("--max-input-size"));
}

#[test]
fn zero_matches_is_success_with_clean_stderr() {
    let output = ux()
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            r#"re(r"ZZZ")"#,
        ])
        .write_stdin("abc\n")
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn file_zero_matches_emits_a_result_affecting_summary() {
    // A genuine zero match over *file* input is the highest-frequency silent
    // failure for agents; it must be observable on stderr (still exit 0).
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "abc\n").unwrap();

    let output = ux()
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            r#"re(r"ZZZ")"#,
            dir.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    // The summary text is documented; pin it exactly so a rewording cannot
    // slip through a "contains" check.
    assert_eq!(
        text(&output.stderr),
        "ux: warning: processed 1 file, 0 results; add --require-match to make an empty result fail\n"
    );

    // The summary is result-affecting, so it survives --quiet (still exit 0).
    let quiet = ux()
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "--quiet",
            "--error-format",
            "json",
            "-e",
            r#"re(r"ZZZ")"#,
            dir.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(quiet.stdout.is_empty());
    let diagnostics = json_lines(&quiet.stderr);
    assert_eq!(diagnostics.len(), 1, "{:?}", text(&quiet.stderr));
    assert_eq!(diagnostics[0]["category"], "result_set");
    assert_eq!(
        diagnostics[0]["message"],
        "processed 1 file, 0 results; add --require-match to make an empty result fail"
    );

    // More than one file: plural, same shape.
    fs::write(dir.path().join("b.txt"), "def\n").unwrap();
    let output = ux()
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            r#"re(r"ZZZ")"#,
            dir.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(
        text(&output.stderr),
        "ux: warning: processed 2 files, 0 results; add --require-match to make an empty result fail\n"
    );
}

#[test]
fn require_match_turns_an_empty_result_into_exit_one() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "abc\n").unwrap();

    // A genuine zero match over files: the error replaces the zero-result
    // warning and is the only diagnostic.
    let output = ux()
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            r#"re(r"ZZZ")"#,
            "--require-match",
            "--error-format",
            "json",
            dir.path().to_str().unwrap(),
        ])
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.len(), 1, "{:?}", text(&output.stderr));
    assert_eq!(diagnostics[0]["code"], "no_match");
    assert_eq!(diagnostics[0]["exit_code"], 1);
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .contains("--require-match")
    );

    // An empty stdin is the shape an upstream leaves when it wrote nothing.
    let output = ux()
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
        .write_stdin("")
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.len(), 1, "{:?}", text(&output.stderr));
    assert_eq!(diagnostics[0]["code"], "no_match");

    // A run that produced results is unaffected.
    let output = ux()
        .args([
            "--input-format",
            "jsonl",
            "--output-format",
            "text",
            "-e",
            "jq(.n)",
            "--require-match",
        ])
        .write_stdin("{\"n\":1}\n")
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    assert!(output.stderr.is_empty(), "{:?}", text(&output.stderr));
}

#[test]
fn require_match_covers_empty_inventories() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "x").unwrap();
    let none = format!("{}/*.none", dir.path().to_str().unwrap());

    // --list: an empty inventory is a failure.
    let output = ux()
        .args(["--list", "--require-match", "--error-format", "json", &none])
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.last().unwrap()["code"], "no_match");

    // So is a run whose input set is empty.
    let output = ux()
        .args([
            "-e",
            "tostring()",
            "--require-match",
            "--error-format",
            "json",
            &none,
        ])
        .assert()
        .code(1)
        .get_output()
        .clone();
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.last().unwrap()["code"], "no_match");

    // A non-empty inventory stays a success.
    ux().args(["--list", "--require-match", dir.path().to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicates::str::contains("a.txt"));
}

#[test]
fn input_warnings_carry_a_structured_path() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("empty.txt"), "").unwrap();

    // A file: forward slashes, so it joins --list and source.path.
    let output = ux()
        .args([
            "--input-format",
            "text",
            "--output-format",
            "text",
            "-e",
            "tostring()",
            "--error-format",
            "json",
            dir.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    let diagnostics = json_lines(&output.stderr);
    let empty = diagnostics
        .iter()
        .find(|line| line["message"].as_str().unwrap().contains("empty file"))
        .unwrap();
    let path = empty["path"].as_str().unwrap();
    assert!(
        path.ends_with("empty.txt") && !path.contains('\\'),
        "{path}"
    );

    // stdin: an explicit null rather than a missing key.
    let mut command = ux();
    command.args([
        "--input-format",
        "text",
        "--text-mode",
        "raw",
        "--encoding",
        "auto",
        "--error-format",
        "json",
        "-e",
        "tostring()",
    ]);
    command.write_stdin(vec![0xD6, 0xD0, 0xCE, 0xC4]);
    let output = command.assert().success().get_output().clone();
    let diagnostics = json_lines(&output.stderr);
    let assumed = diagnostics
        .iter()
        .find(|line| {
            line["message"]
                .as_str()
                .unwrap()
                .contains("assumed GB18030")
        })
        .unwrap();
    assert_eq!(assumed["path"], JsonValue::Null);

    // A warning that is not about one input has no path key at all.
    let pattern = format!("{}/*.none", dir.path().to_str().unwrap());
    let output = ux()
        .args(["-e", "tostring()", "--error-format", "json", &pattern])
        .assert()
        .success()
        .get_output()
        .clone();
    let diagnostics = json_lines(&output.stderr);
    assert!(!diagnostics.is_empty());
    assert!(
        diagnostics.iter().all(|line| line.get("path").is_none()),
        "{diagnostics:?}"
    );
}

#[test]
fn empty_result_warnings_say_how_to_make_them_fail() {
    // rc=0 with nothing on stdout is the shape of a skipped input as much as
    // of a genuine zero match. Each warning that announces an empty result
    // therefore names the switch that turns it into a failure.
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "abc\n").unwrap();
    let hint = "; add --require-match to make an empty result fail";
    let messages = |command: &mut assert_cmd::Command| -> Vec<String> {
        command.args(["--error-format", "json"]);
        let output = command.assert().success().get_output().clone();
        json_lines(&output.stderr)
            .iter()
            .map(|line| line["message"].as_str().unwrap().to_owned())
            .collect()
    };
    let none = format!("{}/*.none", dir.path().to_str().unwrap());

    // Files were opened but produced nothing.
    let output = messages(ux().args(["-e", r#"re(r"ZZZ")"#]).arg(dir.path()));
    assert_eq!(output, [format!("processed 1 file, 0 results{hint}")]);

    // Candidates existed but a post-filter removed every one.
    let output = messages(
        ux().args(["--fuzzy", "nothing-matches-this", "-e", "tostring()"])
            .arg(dir.path()),
    );
    assert_eq!(
        output,
        [format!(
            "no input files left after --fuzzy/--path-regex filtering{hint}"
        )]
    );

    // Nothing matched the path at all.
    let output = messages(ux().args(["-e", "tostring()", &none]));
    assert_eq!(output, [format!("no input files matched{hint}")]);

    // Once the caller has acted on it, the run fails instead of succeeding
    // with nothing: the summary warning gives way to the error.
    let output = ux()
        .args([
            "--error-format",
            "json",
            "--require-match",
            "-e",
            r#"re(r"ZZZ")"#,
        ])
        .arg(dir.path())
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(output.stdout.is_empty());
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0]["code"], "no_match");

    // The discovery warning still explains the cause, but no longer suggests
    // a flag the caller has already passed.
    let output = ux()
        .args([
            "--error-format",
            "json",
            "--require-match",
            "-e",
            "tostring()",
            &none,
        ])
        .assert()
        .code(1)
        .get_output()
        .clone();
    let diagnostics = json_lines(&output.stderr);
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    assert_eq!(diagnostics[0]["message"], "no input files matched");
    assert_eq!(diagnostics[1]["code"], "no_match");
}

#[test]
fn version_is_discoverable() {
    ux().args(["--version"])
        .assert()
        .success()
        .stdout(predicates::str::starts_with("ux "));
}

#[test]
fn no_stdin_rejects_implicit_stdin() {
    let output = ux()
        .args(["-e", "tostring()", "--no-stdin", "--error-format", "json"])
        .assert()
        .code(2)
        .get_output()
        .clone();
    let diagnostic = json_lines(&output.stderr);
    assert_eq!(diagnostic[0]["code"], "usage");
    assert!(diagnostic[0]["message"].as_str().unwrap().contains("stdin"));
}

#[test]
fn dry_run_alias_lists_inputs() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.json"), "{}").unwrap();
    let output = ux()
        .args(["--dry-run", dir.path().to_str().unwrap()])
        .assert()
        .success()
        .get_output()
        .clone();
    assert_eq!(json_lines(&output.stdout).len(), 1);
}

#[test]
fn failed_json_run_does_not_emit_partial_array() {
    let dir = tempdir().unwrap();
    let good = dir.path().join("good.json");
    let bad = dir.path().join("bad.json");
    fs::write(&good, "{\"a\":1}").unwrap();
    fs::write(&bad, "{oops").unwrap();
    let output = ux()
        .args([
            "--input-format",
            "json",
            "--output-format",
            "json",
            "-e",
            "jq(.)",
            good.to_str().unwrap(),
            bad.to_str().unwrap(),
        ])
        .assert()
        .code(1)
        .get_output()
        .clone();
    assert!(
        output.stdout.is_empty(),
        "a failed run must discard its partial aggregate"
    );
    assert!(text(&output.stderr).contains("invalid JSON"));
}

#[test]
fn list_is_byte_stable_and_error_codes_are_stable() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("a.json"), "{}").unwrap();
    fs::write(dir.path().join("b.json"), "{}").unwrap();
    let mut snapshots = Vec::new();
    for _ in 0..3 {
        snapshots.push(
            ux().args(["--list", dir.path().to_str().unwrap()])
                .assert()
                .success()
                .get_output()
                .stdout
                .clone(),
        );
    }
    assert_eq!(snapshots[0], snapshots[1]);
    assert_eq!(snapshots[1], snapshots[2]);

    let mut codes = Vec::new();
    for _ in 0..3 {
        let output = ux()
            .args([
                "-e",
                "tostring()",
                "--output-format",
                "text",
                "--with-source",
                "--error-format",
                "json",
            ])
            .assert()
            .code(2)
            .get_output()
            .clone();
        codes.push(json_lines(&output.stderr)[0]["code"].clone());
    }
    assert!(codes.iter().all(|code| code == "usage"));
}
