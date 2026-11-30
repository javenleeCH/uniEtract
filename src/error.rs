use serde_json::{Map, Value as JsonValue};
use thiserror::Error;

use crate::model::Origin;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("query error: {0}")]
    Query(String),

    #[error("{0}")]
    Usage(String),

    #[error("{origin}: stage `{stage}`: {message}")]
    Eval {
        origin: Origin,
        stage: String,
        message: String,
    },

    /// A record cannot be written in the requested output format (a table
    /// row that is not an object, or has a key outside the header). Reported
    /// like an `Eval` diagnostic (`code: eval` with `stage` set to the output
    /// format and the record's `path`/`line`/`record`) and, like a limit, it
    /// stops the whole run: rows after it would belong to a different table.
    #[error("{origin}: stage `{stage}`: {message}")]
    Output {
        origin: Origin,
        stage: String,
        message: String,
    },

    #[error("{0}")]
    Runtime(String),

    /// A hard output limit was reached. Unlike other runtime errors this must
    /// stop the whole run immediately: emitting more input would just repeat
    /// the same diagnostic and could produce a misleading partial aggregate.
    #[error("{0}")]
    Limit(String),

    /// The run produced no results and `--require-match` was given. Without
    /// the flag an empty result is a normal exit 0; this is the caller asking
    /// to be told about it, e.g. to notice an upstream that wrote nothing.
    #[error("{0}")]
    NoMatch(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Stable, machine-readable error classification. The string values are part
/// of the CLI contract: callers may branch on them across releases.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorCode {
    Query,
    Usage,
    Eval,
    Runtime,
    LimitExceeded,
    NoMatch,
    Io,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Query => "query",
            Self::Usage => "usage",
            Self::Eval => "eval",
            Self::Runtime => "runtime",
            Self::LimitExceeded => "limit_exceeded",
            Self::NoMatch => "no_match",
            Self::Io => "io",
        }
    }
}

impl AppError {
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Query(_) => ErrorCode::Query,
            Self::Usage(_) => ErrorCode::Usage,
            Self::Eval { .. } | Self::Output { .. } => ErrorCode::Eval,
            Self::Runtime(_) => ErrorCode::Runtime,
            Self::Limit(_) => ErrorCode::LimitExceeded,
            Self::NoMatch(_) => ErrorCode::NoMatch,
            Self::Io(_) => ErrorCode::Io,
        }
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Query(_) | Self::Usage(_) => 2,
            _ => 1,
        }
    }

    pub fn is_broken_pipe(&self) -> bool {
        matches!(self, Self::Io(error) if error.kind() == std::io::ErrorKind::BrokenPipe)
    }

    pub fn is_limit(&self) -> bool {
        matches!(self, Self::Limit(_))
    }

    /// Errors that end the run wherever they happen, `--strict` or not: the
    /// remaining records could only repeat the diagnostic or mislead.
    pub fn is_fatal(&self) -> bool {
        matches!(self, Self::Limit(_) | Self::Output { .. })
    }

    pub fn eval(origin: &Origin, stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Eval {
            origin: origin.clone(),
            stage: stage.into(),
            message: message.into(),
        }
    }

    pub fn output(origin: &Origin, stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Output {
            origin: origin.clone(),
            stage: stage.into(),
            message: message.into(),
        }
    }

    /// One JSON object per diagnostic line. `message` mirrors the human-readable
    /// text format so both channels always describe the same failure.
    pub fn diagnostic(&self) -> JsonValue {
        let mut object = Map::new();
        object.insert(
            "code".to_owned(),
            JsonValue::String(self.code().as_str().to_owned()),
        );
        object.insert("message".to_owned(), JsonValue::String(self.to_string()));
        object.insert(
            "exit_code".to_owned(),
            JsonValue::Number(self.exit_code().into()),
        );
        if let Self::Eval { origin, stage, .. } | Self::Output { origin, stage, .. } = self {
            object.insert("stage".to_owned(), JsonValue::String(stage.clone()));
            object.insert(
                "path".to_owned(),
                origin
                    .path
                    .as_ref()
                    // `--list` (lib.rs) and `source.path` (model.rs) both emit
                    // forward slashes; the eval diagnostic `path` must join them
                    // so an Agent can reconcile all three outputs on Windows.
                    .map(|path| JsonValue::String(crate::model::slash_normalize(path)))
                    .unwrap_or(JsonValue::Null),
            );
            object.insert(
                "line".to_owned(),
                origin
                    .line
                    .map(|line| JsonValue::Number(line.into()))
                    .unwrap_or(JsonValue::Null),
            );
            object.insert("record".to_owned(), JsonValue::Number(origin.record.into()));
        }
        object.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn json(error: &AppError) -> JsonValue {
        error.diagnostic()
    }

    #[test]
    fn codes_and_exit_codes_are_stable() {
        let cases = [
            (AppError::Query("bad".to_owned()), "query", 2),
            (AppError::Usage("bad".to_owned()), "usage", 2),
            (AppError::Runtime("bad".to_owned()), "runtime", 1),
            (
                AppError::Limit("--max-results".to_owned()),
                "limit_exceeded",
                1,
            ),
            (
                AppError::NoMatch("--require-match".to_owned()),
                "no_match",
                1,
            ),
            (
                AppError::output(&Origin::default(), "csv", "needs an object"),
                "eval",
                1,
            ),
        ];
        for (error, code, exit_code) in cases {
            assert_eq!(error.code().as_str(), code);
            assert_eq!(error.exit_code(), exit_code);
            assert_eq!(json(&error)["code"], code);
            assert_eq!(json(&error)["exit_code"], exit_code);
            assert!(json(&error)["message"].is_string());
        }
    }

    #[test]
    fn table_errors_stop_the_run_and_look_like_eval() {
        let origin = Origin {
            path: Some(Arc::new(PathBuf::from("a.json"))),
            line: Some(7),
            record: 3,
            captures: None,
        };
        let error = AppError::output(&origin, "csv", "key outside the header");
        let diagnostic = json(&error);
        assert_eq!(diagnostic["stage"], "csv");
        assert_eq!(diagnostic["path"], "a.json");
        assert_eq!(diagnostic["line"], 7);
        assert_eq!(diagnostic["record"], 3);
        assert_eq!(
            error.to_string(),
            "a.json:7 (record 3): stage `csv`: key outside the header"
        );

        assert!(error.is_fatal());
        assert!(AppError::Limit("--max-results".to_owned()).is_fatal());
        assert!(!AppError::eval(&origin, "jq", "boom").is_fatal());
        assert!(!AppError::Runtime("boom".to_owned()).is_fatal());
    }

    #[test]
    fn eval_diagnostics_carry_stage_and_origin() {
        let origin = Origin {
            path: Some(Arc::new(PathBuf::from("a.json"))),
            line: Some(7),
            record: 3,
            captures: None,
        };
        let error = AppError::eval(&origin, "jq", "boom");
        let diagnostic = json(&error);
        assert_eq!(diagnostic["stage"], "jq");
        assert_eq!(diagnostic["path"], "a.json");
        assert_eq!(diagnostic["line"], 7);
        assert_eq!(diagnostic["record"], 3);
    }

    #[test]
    fn eval_diagnostic_path_uses_forward_slashes_like_list_and_source() {
        // `--list` and `source.path` normalize `D:\x` -> `D:/x`; the eval
        // diagnostic must match so the three outputs reconcile on Windows.
        let origin = Origin {
            path: Some(Arc::new(PathBuf::from(r"D:\OH\group\case\dump.txt"))),
            line: None,
            record: 1,
            captures: None,
        };
        let diagnostic = AppError::eval(&origin, "jq", "boom").diagnostic();
        assert_eq!(
            diagnostic["path"].as_str(),
            Some("D:/OH/group/case/dump.txt")
        );
    }

    #[test]
    fn stdin_origin_is_null_not_a_missing_key() {
        let error = AppError::eval(&Origin::default(), "re", "boom");
        let diagnostic = json(&error);
        assert_eq!(diagnostic["path"], JsonValue::Null);
        assert_eq!(diagnostic["line"], JsonValue::Null);
    }

    #[test]
    fn limit_errors_are_distinguishable() {
        assert!(AppError::Limit("x".to_owned()).is_limit());
        assert!(!AppError::Runtime("x".to_owned()).is_limit());
    }
}
