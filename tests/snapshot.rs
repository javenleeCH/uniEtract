//! Byte-for-byte snapshots of the outputs the contract calls stable.
//!
//! Each case runs the real binary on fixed input and compares stdout and
//! stderr with the committed files under `tests/snapshots/`. Input comes from
//! stdin or from files the case creates under a scratch directory, which is
//! also the working directory, so nothing in the output depends on the
//! machine. This is the evidence behind "multiple invocations are
//! byte-identical": a change in key order, indentation, wording or line
//! endings fails here instead of surfacing in a downstream diff.
//!
//! After an intended change, regenerate and review the diff like code:
//!
//!     UX_BLESS=1 cargo test --test snapshot

use std::fs;
use std::path::PathBuf;
use std::process::Output;

use assert_cmd::Command;

const SNAPSHOTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots");

struct Case {
    name: &'static str,
    /// (relative path, content) created under the scratch directory.
    files: &'static [(&'static str, &'static str)],
    args: &'static [&'static str],
    stdin: &'static str,
    code: i32,
}

fn run(case: &Case) -> Output {
    let scratch = tempfile::tempdir().unwrap();
    for (relative, content) in case.files {
        let path = scratch.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content.as_bytes()).unwrap();
    }
    Command::cargo_bin("ux")
        .unwrap()
        .current_dir(scratch.path())
        .args(case.args)
        .write_stdin(case.stdin.as_bytes().to_vec())
        .output()
        .unwrap()
}

fn check(case: Case) {
    let output = run(&case);
    let bless = std::env::var_os("UX_BLESS").is_some();
    for (channel, actual) in [("out", &output.stdout), ("err", &output.stderr)] {
        let path = PathBuf::from(SNAPSHOTS).join(format!("{}.{}", case.name, channel));
        if bless {
            fs::create_dir_all(SNAPSHOTS).unwrap();
            fs::write(&path, actual).unwrap();
        }
        let expected = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => panic!(
                "missing snapshot {} ({error}); run with UX_BLESS=1 to create it",
                path.display()
            ),
        };
        assert_eq!(
            actual[..],
            expected[..],
            "{channel} differs from {}; run with UX_BLESS=1 only if the change is intended",
            path.display()
        );
    }
    assert_eq!(
        output.status.code(),
        Some(case.code),
        "{} exited with a different code",
        case.name
    );
}

macro_rules! snapshot {
    ($($name:ident => $case:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                check($case);
            }
        )*
    };
}

snapshot! {
    json_output_is_pretty_and_keys_are_sorted => Case {
        name: "json_output_is_pretty_and_keys_are_sorted",
        files: &[],
        args: &["--input-format", "jsonl", "--output-format", "json", "-e", "jq(.)"],
        stdin: "{\"b\":1,\"a\":[1,2]}\n{\"z\":null,\"a\":3}\n",
        code: 0,
    },
    with_source_reports_line_and_record => Case {
        name: "with_source_reports_line_and_record",
        files: &[],
        args: &["--input-format", "jsonl", "--with-source", "-e", "jq(.n)"],
        // A blank line is not a record, so line 3 is record 2.
        stdin: "{\"n\":1}\n\n{\"n\":2}\n",
        code: 0,
    },
    text_lines_keep_empty_lines_and_strip_crlf => Case {
        name: "text_lines_keep_empty_lines_and_strip_crlf",
        files: &[],
        args: &["--input-format", "text", "--with-source", "-e", "tostring()"],
        stdin: "a\r\n\nb\n",
        code: 0,
    },
    text_raw_is_one_record_and_split_inherits_it => Case {
        name: "text_raw_is_one_record_and_split_inherits_it",
        files: &[],
        args: &["--input-format", "text", "--text-mode", "raw", "--with-source", "-e", "split(r\"\\n\")"],
        stdin: "a\nb\nc",
        code: 0,
    },
    list_inventory => Case {
        name: "list_inventory",
        files: &[
            ("data/b.json", "{}"),
            ("data/a.txt", "x"),
            ("data/noext", "{}"),
            ("logs/a.log", "x"),
        ],
        // Argument order is kept; within an argument paths sort.
        args: &["--list", "data", "logs"],
        stdin: "",
        code: 0,
    },
    warnings_for_skipped_and_empty_inputs => Case {
        name: "warnings_for_skipped_and_empty_inputs",
        files: &[("empty.txt", ""), ("bin.dat", "a\0b")],
        args: &["--input-format", "text", "--output-format", "text", "-e", "tostring()", "--error-format", "json", "."],
        stdin: "",
        code: 0,
    },
    format_mixup_suggests_jsonl => Case {
        name: "format_mixup_suggests_jsonl",
        files: &[],
        args: &["--input-format", "auto", "--output-format", "text", "-e", "jq(.n)"],
        stdin: "{\"n\":1}\n{\"n\":2}\n",
        code: 1,
    },
    format_mixup_suggests_json => Case {
        name: "format_mixup_suggests_json",
        files: &[],
        args: &["--input-format", "jsonl", "--output-format", "text", "-e", "jq(.n)"],
        stdin: "{\n  \"n\": 1\n}\n",
        code: 1,
    },
    require_match_reports_no_match => Case {
        name: "require_match_reports_no_match",
        files: &[],
        args: &["--input-format", "jsonl", "--output-format", "json", "-e", "jq(.)", "--require-match", "--error-format", "json"],
        stdin: "",
        code: 1,
    },
    csv_table => Case {
        name: "csv_table",
        files: &[],
        args: &["--input-format", "jsonl", "--output-format", "csv", "-e", "jq(.)"],
        // Header from the first record (lexicographic); quoting only where a
        // comma, a quote or a line break makes it necessary; null is empty.
        stdin: "{\"b\":\"with, comma and \\\"quote\\\"\",\"a\":1}\n{\"b\":\"line\\nbreak\",\"a\":\"x\"}\n{\"a\":\"plain\"}\n",
        code: 0,
    },
    tsv_fixed_columns => Case {
        name: "tsv_fixed_columns",
        files: &[],
        args: &["--input-format", "jsonl", "--output-format", "tsv", "--csv-columns", "b,a", "-e", "jq(.)"],
        stdin: "{\"a\":\"x,y\",\"b\":\"tab\\there\",\"c\":3}\n",
        code: 0,
    },
    csv_extra_key_stops_the_run => Case {
        name: "csv_extra_key_stops_the_run",
        files: &[
            ("events.jsonl", "{\"n\":1}\n{\"n\":2,\"extra\":true}\n"),
            ("later.jsonl", "{\"n\":3}\n"),
        ],
        // The row before the offending record stays, later.jsonl is never
        // read, and the diagnostic points at the exact record.
        args: &[
            "--input-format",
            "jsonl",
            "--output-format",
            "csv",
            "--error-format",
            "json",
            "-e",
            "jq(.)",
            "events.jsonl",
            "later.jsonl",
        ],
        stdin: "",
        code: 1,
    },
    csv_with_source => Case {
        name: "csv_with_source",
        files: &[
            ("a.jsonl", "{\"n\":1}\n{\"n\":2}\n"),
            ("b.jsonl", "{\"n\":3}\n"),
        ],
        // --with-source puts source_path, source_line and source_record in
        // front of the data columns; the path is the one given on the command
        // line, with forward slashes.
        args: &[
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
        stdin: "",
        code: 0,
    },
    jsonl_key_order => Case {
        name: "jsonl_key_order",
        files: &[],
        // The listed keys come first in the given order; the rest follow in
        // the lexicographic order of the default encoding.
        args: &["--input-format", "jsonl", "--key-order", "z,a", "-e", "jq(.)"],
        stdin: "{\"m\":3,\"z\":1,\"a\":2}\n",
        code: 0,
    },
    long_help => Case {
        name: "long_help",
        files: &[],
        args: &["--help"],
        stdin: "",
        code: 0,
    },
}
