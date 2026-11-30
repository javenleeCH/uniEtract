//! Executable compatibility set for the locked jaq trio (3.1.2 / 3.0.4 / 2.0.3).
//!
//! v3 §8.5 asked for a generated `COMPAT.md`; an executable test is used instead
//! because it cannot drift from the code and fails CI on a dependency upgrade.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(filter: &str, input: &str) -> (String, String, i32) {
    let pipeline = format!("jq({filter})");
    let mut child = Command::new(env!("CARGO_BIN_EXE_ux"))
        .args([
            "--input-format",
            "json",
            "--output-format",
            "text",
            "-e",
            &pipeline,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn supported_core_filters() {
    let cases: &[(&str, &str, &str, &str)] = &[
        ("field access", ".a", r#"{"a":1}"#, "1\n"),
        ("array iteration", ".[]", "[1,2]", "1\n2\n"),
        ("select", "select(. > 1)", "2", "2\n"),
        (
            "object construction",
            "{id: .a}",
            r#"{"a":7}"#,
            "{\"id\":7}\n",
        ),
        ("inner pipe", ".a | .b", r#"{"a":{"b":3}}"#, "3\n"),
        ("map", "map(.a)", r#"[{"a":1},{"a":2}]"#, "[1,2]\n"),
        ("length", "length", "[1,2,3]", "3\n"),
        ("keys", "keys", r#"{"b":1,"a":2}"#, "[\"a\",\"b\"]\n"),
        ("tonumber", "tonumber", r#""12""#, "12\n"),
        ("add", "add", "[1,2,3]", "6\n"),
        ("sort", "sort", "[3,1,2]", "[1,2,3]\n"),
        ("unique", "unique", "[1,1,2]", "[1,2]\n"),
        ("nan becomes null", "nan", "null", "null\n"),
        ("infinite becomes null", "infinite", "null", "null\n"),
        (
            "arbitrary precision integer",
            ".",
            r#"123456789012345678901234567890"#,
            "123456789012345678901234567890\n",
        ),
    ];
    for (name, filter, input, expected) in cases {
        let (stdout, stderr, code) = run(filter, input);
        assert_eq!(code, 0, "{name}: stderr={stderr}");
        assert_eq!(stdout, *expected, "{name}");
    }
}

#[test]
fn runtime_errors_are_reported_not_swallowed() {
    let (stdout, stderr, code) = run("error(\"boom\")", "null");
    assert_eq!(code, 1);
    assert!(stdout.is_empty());
    assert!(stderr.contains("boom"));
}

#[test]
fn unknown_jq_syntax_fails_at_compile_time() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ux"))
        .args(["-e", "jq(. |", "--input-format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"{}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("query error"));
}

// The four tests below are what README's "jq() 阶段与 jq 的差异" section is
// written from. A failure means a dependency upgrade changed something the
// docs promise: fix the code or the docs, never just the expectation.

#[test]
fn documented_supported_builtins_keep_working() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "paths",
            r#"path(.a.b) | join(".")"#,
            r#"{"a":{"b":[1]}}"#,
            "a.b\n",
        ),
        (
            "getpath",
            r#"getpath(["a","b"])"#,
            r#"{"a":{"b":7}}"#,
            "7\n",
        ),
        (
            "to_entries",
            ".a | to_entries | .[0].key",
            r#"{"a":{"b":1}}"#,
            "b\n",
        ),
        (
            "from_entries",
            r#"[{key:"x",value:2}] | from_entries | .x"#,
            "null",
            "2\n",
        ),
        (
            "walk",
            r#"walk(if type == "number" then . + 1 else . end) | .n"#,
            r#"{"n":1}"#,
            "2\n",
        ),
        (
            "recursive descent",
            "[.. | numbers] | add",
            r#"{"a":[1,2],"b":3}"#,
            "6\n",
        ),
        (
            "type filters",
            "[.. | strings] | length",
            r#"{"a":"x"}"#,
            "1\n",
        ),
        ("reduce", "reduce .[] as $x (0; . + $x)", "[1,2,3]", "6\n"),
        (
            "foreach",
            "[foreach .[] as $x (0; . + $x; .)] | @json",
            "[1,2]",
            "[1,3]\n",
        ),
        (
            "label/break",
            "label $out | .[] | if . == 2 then break $out else . end",
            "[1,2,3]",
            "1\n",
        ),
        (
            "destructuring",
            ".a as {b: [$x, $y]} | $y",
            r#"{"a":{"b":[1,2]}}"#,
            "2\n",
        ),
        (
            "group_by",
            r#"group_by(.k) | length"#,
            r#"[{"k":"a"},{"k":"b"},{"k":"a"}]"#,
            "2\n",
        ),
        (
            "regex capture",
            r#".s | capture("(?<w>[a-z]+)") | .w"#,
            r#"{"s":"ab cd"}"#,
            "ab\n",
        ),
        (
            "sub with flags",
            r#".s | sub("o"; "0"; "g")"#,
            r#"{"s":"foo"}"#,
            "f00\n",
        ),
        ("trim", ". | trim", "\"  x  \"", "x\n"),
        (
            "explode/implode",
            ". | explode | implode",
            "\"héllo\"",
            "héllo\n",
        ),
        ("@base64", ". | @base64 | @base64d", "\"abc\"", "abc\n"),
        ("math", "[floor, ceil] | @json", "4", "[4,4]\n"),
        ("pow", "pow(.; 2) | floor", "4", "16\n"),
        ("time", "0 | todate", "null", "1970-01-01T00:00:00Z\n"),
        ("env", "env | type", "null", "object\n"),
        (
            "transpose",
            "transpose | @json",
            "[[1,2],[3,4]]",
            "[[1,3],[2,4]]\n",
        ),
        (
            "combinations",
            "[combinations] | @json",
            "[[1,2],[3]]",
            "[[1,3],[2,3]]\n",
        ),
        (
            "pick",
            r#"pick(.a) | keys | @json"#,
            r#"{"a":1,"b":2}"#,
            "[\"a\"]\n",
        ),
        (
            "update assignment",
            r#".a |= map(. * 2) | .a | @json"#,
            r#"{"a":[1,2]}"#,
            "[2,4]\n",
        ),
    ];
    for (name, filter, input, expected) in cases {
        let (stdout, stderr, code) = run(filter, input);
        assert_eq!(code, 0, "{name}: {stderr}");
        assert_eq!(stdout, *expected, "{name}");
        assert!(stderr.is_empty(), "{name}: {stderr}");
    }
}

#[test]
fn documented_unsupported_builtins_are_rejected_at_compile_time() {
    for filter in [
        "[1,\"a\"] | @csv",
        "[1,\"a\"] | @tsv",
        ". | @base32",
        ". | @base32d",
        "[\"a\"] | ascii",
        "input",
        "[inputs]",
        "input_filename",
        "input_line_number",
        "$ENV | type",
        "$__loc__ | .file",
        "builtins | length",
        "leaf_paths | length",
        "[. | tostream] | length",
        "[. | truncate_stream(1)] | length",
        "1 | toarray",
        "isvalid(.)",
        r#"getpath(["a","b"]; 0)"#,
        "8 | ldexp(1)",
        "have_decnum",
        "have_literal_numbers",
        "1710000000 | date",
        r#"1710000000 | dateadd("seconds"; 1)"#,
    ] {
        let (stdout, stderr, code) = run(filter, "null");
        assert_eq!(code, 2, "{filter}: {stderr}");
        assert!(stdout.is_empty(), "{filter}");
        assert!(stderr.contains("invalid jq filter"), "{filter}: {stderr}");
    }
}

#[test]
fn from_entries_reads_only_key_and_value() {
    // jq also accepts k/v, name/value and friends; here the key is lost and
    // becomes null, which is why the README calls it out.
    let (stdout, _, code) = run(r#"[{key:"x",value:2}] | from_entries | .x"#, "null");
    assert_eq!((code, stdout.as_str()), (0, "2\n"));
    let (stdout, _, code) = run(r#"[{k:"x",v:2}] | from_entries"#, "null");
    assert_eq!((code, stdout.as_str()), (0, "{\"null\":null}\n"));
}

#[test]
fn debug_and_stderr_write_nothing() {
    // Unlike jq these produce no output at all, so stderr stays ux's own
    // diagnostic channel (and stays pure JSON under --error-format json).
    for filter in [".n | debug", r#".n | debug("tag")"#, ".n | stderr"] {
        let (stdout, stderr, code) = run(filter, r#"{"n":1}"#);
        assert_eq!(code, 0, "{filter}");
        assert_eq!(stdout, "1\n", "{filter}");
        assert_eq!(stderr, "", "{filter}");
    }
}
