//! `--args-file PATH`: arguments read from a file instead of the shell.
//!
//! Every shell has its own rules for quotes, backslashes and `@`, and some of
//! them change a pipeline before `ux` sees it: Windows PowerShell 5.1 and
//! cmd.exe pass a literal `"` only as `\"`, Git Bash / MSYS2 rewrites `//a`
//! into a UNC path. An argument file takes the shell out of the loop: `ux`
//! reads the file itself, and nothing in it is unescaped or converted.
//!
//! Format: one argument per line, taken verbatim, leading and trailing
//! whitespace included. Blank lines are skipped, and so is a line whose first
//! character is `#`. The file is UTF-8 (a BOM is fine) or UTF-16 with a BOM.
//! The option is expanded where it appears, so it combines with arguments
//! given on the command line. An argument file may not contain `--args-file`
//! itself, and nothing after a bare `--` is expanded.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::error::AppError;

pub const FLAG: &str = "--args-file";

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const UTF16LE_BOM: &[u8] = &[0xFF, 0xFE];
const UTF16BE_BOM: &[u8] = &[0xFE, 0xFF];

/// The command line with every `--args-file PATH` replaced by the lines of
/// that file. Runs before the command line is parsed, so arguments from a file
/// go through exactly the same parsing as typed ones.
pub fn expand<I, S>(args: I) -> Result<Vec<OsString>, AppError>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut out = Vec::new();
    let mut args = args.into_iter().map(Into::into);
    let mut literal = false;
    while let Some(arg) = args.next() {
        if literal || arg == "--" {
            literal = true;
            out.push(arg);
            continue;
        }
        let bytes = arg.as_encoded_bytes();
        let path = if bytes == FLAG.as_bytes() {
            args.next().ok_or_else(missing_path)?
        } else if let Some(path) = bytes.strip_prefix(EQUAL_FORM) {
            // `--args-file=PATH`. A path that is not UTF-8 cannot be written
            // this way; the space form takes the argument exactly as it is.
            match std::str::from_utf8(path) {
                Ok(path) if !path.is_empty() => OsString::from(path),
                Ok(_) => return Err(missing_path()),
                Err(_) => {
                    return Err(AppError::Usage(
                        "--args-file=PATH: the path is not valid UTF-8; write `--args-file PATH` with a space instead"
                            .to_owned(),
                    ));
                }
            }
        } else {
            out.push(arg);
            continue;
        };
        for line in read_lines(Path::new(&path), &path)? {
            let bytes = line.as_encoded_bytes();
            if bytes == FLAG.as_bytes() || bytes.starts_with(EQUAL_FORM) {
                return Err(AppError::Usage(format!(
                    "--args-file may not be nested: `{}` lists --args-file; put those arguments in the same file",
                    path.to_string_lossy()
                )));
            }
            out.push(line);
        }
    }
    Ok(out)
}

/// The flag and its `=` form, compared against the platform's own encoding
/// of an argument, which needs no decoding for ASCII prefixes.
const EQUAL_FORM: &[u8] = b"--args-file=";

fn missing_path() -> AppError {
    AppError::Usage("--args-file needs the path of a file to read arguments from".to_owned())
}

fn read_lines(path: &Path, shown: &OsStr) -> Result<Vec<OsString>, AppError> {
    let label = shown.to_string_lossy();
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::Usage(format!("--args-file {label}: cannot read: {error}")))?;
    let text = decode(&bytes, &label)?;
    Ok(text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(OsString::from)
        .collect())
}

fn decode(bytes: &[u8], label: &str) -> Result<String, AppError> {
    let invalid = |detail: String| {
        AppError::Usage(format!(
            "--args-file {label}: {detail}; save the file as UTF-8 (a BOM is fine) or UTF-16 with a BOM"
        ))
    };
    let (decoder, body): (Option<&'static encoding_rs::Encoding>, &[u8]) =
        if bytes.starts_with(UTF16LE_BOM) {
            (Some(encoding_rs::UTF_16LE), &bytes[UTF16LE_BOM.len()..])
        } else if bytes.starts_with(UTF16BE_BOM) {
            (Some(encoding_rs::UTF_16BE), &bytes[UTF16BE_BOM.len()..])
        } else if bytes.starts_with(UTF8_BOM) {
            (None, &bytes[UTF8_BOM.len()..])
        } else {
            (None, bytes)
        };
    match decoder {
        Some(decoder) => {
            let (text, _, had_errors) = decoder.decode(body);
            if had_errors {
                return Err(invalid("not valid UTF-16".to_owned()));
            }
            Ok(text.into_owned())
        }
        None => std::str::from_utf8(body)
            .map(|text| text.strip_prefix('\u{feff}').unwrap_or(text).to_owned())
            .map_err(|error| invalid(format!("not valid UTF-8 at byte {}", error.valid_up_to()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    /// A file holding `contents`, returned as the text of its path.
    fn file(contents: &[u8]) -> (tempfile::TempDir, String) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("job.args");
        std::fs::write(&path, contents).unwrap();
        (dir, path.display().to_string())
    }

    fn run(args: &[&str]) -> Result<Vec<OsString>, AppError> {
        expand(args.iter().map(OsString::from))
    }

    fn show(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn expands_in_place_and_keeps_the_other_arguments() {
        let (_dir, path) =
            file("--input-format\ntext\n-e\nre(r\"(?<k>\\w+)\")\n# a comment\n\n".as_bytes());
        let args = run(&["ux", FLAG, &path, "--output-format", "jsonl"]).unwrap();
        assert_eq!(
            show(&args),
            [
                "ux",
                "--input-format",
                "text",
                "-e",
                "re(r\"(?<k>\\w+)\")",
                "--output-format",
                "jsonl",
            ]
        );
    }

    #[test]
    fn equals_form_and_verbatim_lines() {
        // A line is the argument: leading and trailing whitespace, CR from
        // CRLF aside, are part of it. Only a `#` in the first column comments.
        let (_dir, path) = file(b"--fuzzy\n  prod config \n#comment\n  # not a comment\n--\n");
        let args = run(&["ux", &format!("--args-file={path}")]).unwrap();
        assert_eq!(
            show(&args),
            ["ux", "--fuzzy", "  prod config ", "  # not a comment", "--"]
        );
        // An empty `=` form is the flag without a path.
        assert!(
            run(&["ux", "--args-file="])
                .unwrap_err()
                .to_string()
                .contains("needs the path")
        );
        // A longer spelling is some other argument, left for the parser.
        assert_eq!(
            show(&run(&["ux", "--args-foobar"]).unwrap()),
            ["ux", "--args-foobar"]
        );
    }

    #[test]
    fn after_a_bare_dash_dash_nothing_is_expanded() {
        let args = run(&["ux", "--", FLAG, "x"]).unwrap();
        assert_eq!(show(&args), ["ux", "--", "--args-file", "x"]);
    }

    #[test]
    fn nesting_is_refused() {
        let (_dir, path) = file(b"--list\n--args-file\nother.args\n");
        let error = run(&["ux", FLAG, &path]).err().unwrap();
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().contains("may not be nested"), "{error}");

        let (_dir, path) = file(b"--args-file=other.args\n");
        assert!(run(&["ux", FLAG, &path]).is_err());
    }

    #[test]
    fn unreadable_or_undecodable_files_are_usage_errors() {
        let error = run(&["ux", FLAG, "missing.args"]).err().unwrap();
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().contains("cannot read"), "{error}");

        let error = run(&["ux", FLAG]).err().unwrap();
        assert!(error.to_string().contains("needs the path"), "{error}");

        let (_dir, path) = file(b"-e\nre(r\"\xff\")\n");
        let error = run(&["ux", FLAG, &path]).err().unwrap();
        assert!(
            error.to_string().contains("not valid UTF-8 at byte 8"),
            "{error}"
        );
    }

    #[test]
    fn bom_is_accepted_in_utf8_and_utf16() {
        let (_dir, path) = file("\u{feff}--list\n".as_bytes());
        assert_eq!(show(&run(&["ux", FLAG, &path]).unwrap()), ["ux", "--list"]);

        let utf16: Vec<u8> = UTF16LE_BOM
            .iter()
            .copied()
            .chain("-e\njq(.)\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let (_dir, path) = file(&utf16);
        assert_eq!(
            show(&run(&["ux", FLAG, &path]).unwrap()),
            ["ux", "-e", "jq(.)"]
        );
    }
}
