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
        args: &["-f", "jsonl", "-O", "json", "-e", "jq(.)"],
        stdin: "{\"b\":1,\"a\":[1,2]}\n{\"z\":null,\"a\":3}\n",
        code: 0,
    },
    with_source_reports_line_and_record => Case {
        name: "with_source_reports_line_and_record",
        files: &[],
        args: &["-f", "jsonl", "--with-source", "-e", "jq(.n)"],
        // A blank line is not a record, so line 3 is record 2.
        stdin: "{\"n\":1}\n\n{\"n\":2}\n",
        code: 0,
    },
    text_lines_keep_empty_lines_and_strip_crlf => Case {
        name: "text_lines_keep_empty_lines_and_strip_crlf",
        files: &[],
        args: &["-f", "text", "--with-source", "-e", "text()"],
        stdin: "a\r\n\nb\n",
        code: 0,
    },
    text_raw_is_one_record_and_split_inherits_it => Case {
        name: "text_raw_is_one_record_and_split_inherits_it",
        files: &[],
        args: &["-f", "text", "--text-mode", "raw", "--with-source", "-e", "split(r\"\\n\")"],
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
        args: &["-f", "text", "-O", "text", "-e", "text()", "--error-format", "json", "."],
        stdin: "",
        code: 0,
    },
    format_mixup_suggests_jsonl => Case {
        name: "format_mixup_suggests_jsonl",
        files: &[],
        args: &["-f", "auto", "-O", "text", "-e", "jq(.n)"],
        stdin: "{\"n\":1}\n{\"n\":2}\n",
        code: 1,
    },
    format_mixup_suggests_json => Case {
        name: "format_mixup_suggests_json",
        files: &[],
        args: &["-f", "jsonl", "-O", "text", "-e", "jq(.n)"],
        stdin: "{\n  \"n\": 1\n}\n",
        code: 1,
    },
    require_match_reports_no_match => Case {
        name: "require_match_reports_no_match",
        files: &[],
        args: &["-f", "jsonl", "-O", "json", "-e", "jq(.)", "--require-match", "--error-format", "json"],
        stdin: "",
        code: 1,
    },
    long_help => Case {
        name: "long_help",
        files: &[],
        args: &["--help"],
        stdin: "",
        code: 0,
    },
}
