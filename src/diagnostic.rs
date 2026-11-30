use std::io::Write;

use serde_json::{Map, Value as JsonValue};

use crate::cli::ErrorFormat;
use crate::error::AppError;

/// Single funnel for every stderr write. Keeping warnings and errors behind one
/// type makes `--quiet`, `--error-format json` and the text format consistent,
/// including the warnings emitted from discovery and input hygiene.
pub struct Reporter<'a> {
    stderr: &'a mut dyn Write,
    format: ErrorFormat,
    quiet: bool,
}

impl<'a> Reporter<'a> {
    pub fn new(stderr: &'a mut dyn Write, format: ErrorFormat, quiet: bool) -> Self {
        Self {
            stderr,
            format,
            quiet,
        }
    }

    /// Non-fatal diagnostics. `--quiet` suppresses them, never errors.
    pub fn warn(&mut self, message: &str) {
        if self.quiet {
            return;
        }
        self.emit_warning(message, None, false);
    }

    /// Non-fatal diagnostics that change the result set (skipped files, skipped
    /// inputs, empty inputs, zero matches). These are never suppressed by
    /// `--quiet`: an agent that silenced warnings must still see that it may be
    /// processing fewer inputs than it asked for. In `--error-format json` they
    /// carry `"category": "result_set"` so consumers can distinguish them.
    pub fn warn_result_affecting(&mut self, message: &str) {
        self.emit_warning(message, None, true);
    }

    /// A diagnostic about one input: `path` is that file, or `None` for stdin.
    /// In `--error-format json` the diagnostic carries `path` (forward slashes,
    /// `null` for stdin), so a consumer does not have to parse it out of the
    /// message text. `result_affecting` selects the same rule as
    /// `warn_result_affecting`.
    pub fn warn_for(
        &mut self,
        path: Option<&std::path::Path>,
        message: &str,
        result_affecting: bool,
    ) {
        if !result_affecting && self.quiet {
            return;
        }
        self.emit_warning(message, Some(path), result_affecting);
    }

    /// `path: None` means the diagnostic is not about a particular input (no
    /// `path` key); `Some(None)` means it is about stdin (`"path": null`).
    fn emit_warning(
        &mut self,
        message: &str,
        path: Option<Option<&std::path::Path>>,
        result_affecting: bool,
    ) {
        match self.format {
            ErrorFormat::Text => {
                let _ = writeln!(self.stderr, "ux: warning: {message}");
            }
            ErrorFormat::Json => {
                let mut object = Map::new();
                object.insert("code".to_owned(), JsonValue::String("warning".to_owned()));
                object.insert("message".to_owned(), JsonValue::String(message.to_owned()));
                object.insert("exit_code".to_owned(), JsonValue::Number(0.into()));
                if let Some(path) = path {
                    object.insert(
                        "path".to_owned(),
                        path.map(|path| JsonValue::String(crate::model::slash_normalize(path)))
                            .unwrap_or(JsonValue::Null),
                    );
                }
                if result_affecting {
                    object.insert(
                        "category".to_owned(),
                        JsonValue::String("result_set".to_owned()),
                    );
                }
                let _ = writeln!(self.stderr, "{}", JsonValue::Object(object));
            }
        }
    }

    /// Report one error and return the process exit code. stdout is never
    /// touched here, so `--output-format json` stays parseable even on failure.
    pub fn error(&mut self, error: &AppError) -> u8 {
        if error.is_broken_pipe() {
            return 0;
        }
        match self.format {
            ErrorFormat::Text => {
                let _ = writeln!(self.stderr, "ux: {error}");
            }
            ErrorFormat::Json => {
                let encoded = serde_json::to_string(&error.diagnostic())
                    .unwrap_or_else(|_| "{\"code\":\"io\",\"message\":\"diagnostic serialization failed\",\"exit_code\":1}".to_owned());
                let _ = writeln!(self.stderr, "{encoded}");
            }
        }
        error.exit_code()
    }

    pub fn fatal(&mut self, error: AppError) -> u8 {
        self.error(&error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::ErrorFormat;

    fn report(format: ErrorFormat, quiet: bool, error: Option<&AppError>) -> String {
        let mut bytes = Vec::new();
        {
            let mut reporter = Reporter::new(&mut bytes, format, quiet);
            reporter.warn("heads up");
            if let Some(error) = error {
                reporter.error(error);
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn warnings_about_one_input_carry_its_path_in_json() {
        let collect = |quiet: bool| -> Vec<JsonValue> {
            let mut bytes = Vec::new();
            {
                let mut reporter = Reporter::new(&mut bytes, ErrorFormat::Json, quiet);
                reporter.warn_for(Some(std::path::Path::new(r"data\a.txt")), "file", true);
                reporter.warn_for(None, "stdin", false);
                reporter.warn_for(Some(std::path::Path::new(r"data\b.txt")), "quieted", false);
                reporter.warn("not about an input");
            }
            String::from_utf8(bytes)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        };

        let lines = collect(false);
        assert_eq!(lines[0]["path"], "data/a.txt");
        assert_eq!(lines[0]["category"], "result_set");
        assert_eq!(lines[1]["path"], JsonValue::Null);
        assert!(lines[1].get("category").is_none());
        assert_eq!(lines[2]["path"], "data/b.txt");
        assert!(lines[3].get("path").is_none(), "{:?}", lines[3]);

        // --quiet drops every informational one; the result-affecting
        // warning about the file is the only line left.
        let lines = collect(true);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0]["path"], "data/a.txt");
    }

    #[test]
    fn text_format_keeps_the_legacy_shape() {
        let text = report(
            ErrorFormat::Text,
            false,
            Some(&AppError::Usage("bad".to_owned())),
        );
        assert!(text.contains("ux: warning: heads up"));
        assert!(text.contains("ux: bad"));
    }

    #[test]
    fn json_format_emits_one_parseable_object_per_line() {
        let text = report(
            ErrorFormat::Json,
            false,
            Some(&AppError::Usage("bad".to_owned())),
        );
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let warning: JsonValue = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(warning["code"], "warning");
        assert_eq!(warning["exit_code"], 0);
        let error: JsonValue = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(error["code"], "usage");
        assert_eq!(error["exit_code"], 2);
        assert_eq!(error["message"], "bad");
    }

    #[test]
    fn quiet_suppresses_warnings_but_not_errors() {
        let text = report(
            ErrorFormat::Text,
            true,
            Some(&AppError::Usage("bad".to_owned())),
        );
        assert!(!text.contains("heads up"));
        assert!(text.contains("ux: bad"));

        let json = report(
            ErrorFormat::Json,
            true,
            Some(&AppError::Usage("bad".to_owned())),
        );
        assert_eq!(json.lines().count(), 1);
        let error: JsonValue = serde_json::from_str(json.trim()).unwrap();
        assert_eq!(error["code"], "usage");
    }
}
