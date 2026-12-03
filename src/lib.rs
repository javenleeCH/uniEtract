pub mod argsfile;
pub mod cli;
mod diagnostic;
mod discover;
mod dsl;
mod engine;
mod error;
mod input;
mod markup;
mod model;
mod output;
mod pathspec;
mod source;
mod stage;
mod types;

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;

use cli::{Cli, InputFormat, OutputMode};
use diagnostic::Reporter;
use discover::{Input, discover};
use engine::{Pipeline, Relay};
use error::AppError;
use input::process_source;
use model::ItemSink;
use output::{OutputOptions, OutputSink};
use serde_json::{Value as JsonValue, json};
use source::{InputSource, Opened};
use types::Limits;

pub fn run(
    cli: &Cli,
    stdin: &mut dyn BufRead,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let mut reporter = Reporter::new(stderr, cli.error_format, cli.quiet);
    // Agents rely on 0/1/2. An unexpected panic must never surface as 101:
    // convert it into a normal structured runtime diagnostic instead.
    match catch_unwind(AssertUnwindSafe(|| {
        run_inner(cli, stdin, stdout, &mut reporter)
    })) {
        Ok(code) => code,
        Err(payload) => {
            let detail = panic_message(payload.as_ref());
            reporter.error(&AppError::Runtime(format!(
                "internal error (panic): {detail}"
            )))
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unexpected panic".to_owned()
    }
}

fn run_inner(
    cli: &Cli,
    stdin: &mut dyn BufRead,
    stdout: &mut dyn Write,
    reporter: &mut Reporter<'_>,
) -> u8 {
    if let Err(error) = cli.validate() {
        return reporter.fatal(error);
    }

    // Agents need to know the exact input set before deciding whether to run a
    // pipeline. --list performs discovery only and writes one JSON object per
    // input to stdout; no file is opened and no pipeline is compiled.
    if cli.list {
        let inputs = match discover(cli, reporter) {
            Ok(inputs) => inputs,
            Err(error) => return reporter.error(&error),
        };
        if inputs.is_empty() && cli.require_match {
            return reporter.error(&AppError::NoMatch(
                "--require-match: the input inventory is empty".to_owned(),
            ));
        }
        for input in inputs {
            let entry = match input {
                Input::Stdin => json!({ "type": "stdin", "path": null }),
                Input::File(path) => {
                    let mut entry = json!({
                        "type": "file",
                        "path": model::slash_normalize(&path)
                    });
                    add_format_hint(&mut entry, cli, &path);
                    entry
                }
                Input::Matched { path, captures } => {
                    let mut entry = json!({
                        "type": "file",
                        "path": model::slash_normalize(&path),
                        "captures": (*captures).clone()
                    });
                    add_format_hint(&mut entry, cli, &path);
                    entry
                }
            };
            if let Err(error) = writeln!(stdout, "{entry}") {
                return reporter.error(&AppError::Io(error));
            }
        }
        return 0;
    }

    /// Extension-only, content-free format hint for a `--list` inventory entry.
    /// `--list` never opens files, so this is a *hint* (extension-derived) and
    /// is only present when the format is deterministic from `--input-format` or the
    /// extension; unknown/extension-less files omit the field rather than guess.
    fn add_format_hint(entry: &mut JsonValue, cli: &Cli, path: &std::path::Path) {
        let format = if cli.input_format != InputFormat::Auto {
            Some(cli.input_format)
        } else {
            crate::source::detect_format_by_extension(Some(path))
        };
        if let Some(format) = format {
            if let Some(object) = entry.as_object_mut() {
                object.insert(
                    "format".to_owned(),
                    JsonValue::String(format.as_str().to_owned()),
                );
            }
        }
    }

    let pipeline_source = match cli.pipeline.as_deref() {
        Some(source) => source,
        None => {
            return reporter.fatal(AppError::Usage(
                "-e/--extract is required unless --list or --completions is used".to_owned(),
            ));
        }
    };
    let pipeline = match Pipeline::compile(
        pipeline_source,
        &cli.namespaces,
        cli.input_format,
        Limits {
            max_record_size: cli.max_record_size,
        },
    ) {
        Ok(pipeline) => pipeline,
        Err(error) => return reporter.fatal(error),
    };

    if cli.compact && cli.output_format != OutputMode::Json {
        reporter.warn("--compact only affects --output-format json; ignoring");
    }
    if cli.with_source && pipeline.aggregates() {
        // An aggregate has one source object for many records; say up front
        // that it cannot describe every record that went into it.
        reporter.warn(
            "slurp() with --with-source: the aggregated array carries the source of its first record only",
        );
    }
    let mut seen_namespaces = HashSet::new();
    for (prefix, _) in &cli.namespaces {
        if !seen_namespaces.insert(prefix.as_str()) {
            reporter.warn(&format!(
                "duplicate --ns prefix `{prefix}`; the later binding wins"
            ));
        }
    }

    let inputs = match discover(cli, reporter) {
        Ok(inputs) => inputs,
        Err(error) => return reporter.fatal(error),
    };

    let mut output = OutputSink::new(
        stdout,
        cli.output_format,
        cli.with_source,
        OutputOptions {
            compact: cli.compact,
            line_buffered: cli.line_buffered || cli.interactive,
            max_results: cli.max_results,
            csv_columns: cli
                .csv_columns
                .clone()
                .map(|list| list.0)
                .unwrap_or_default(),
            // Under --path-spec every input carries captures; the table
            // formats then have a column for them.
            source_captures: cli.path_spec.is_some(),
            key_order: cli.key_order.clone().map(|list| list.0).unwrap_or_default(),
        },
    );
    let mut session = pipeline.session();
    let mut had_errors = false;
    let mut opened_files = 0_u64;
    let mut read_stdin = false;

    for input in inputs {
        let captures: Option<Arc<JsonValue>> = match &input {
            Input::Matched { captures, .. } => Some(captures.clone()),
            _ => None,
        };
        let (reader, path): (Box<dyn BufRead + '_>, Option<Arc<PathBuf>>) = match input {
            Input::Stdin => {
                read_stdin = true;
                (Box::new(&mut *stdin), None)
            }
            Input::File(path) | Input::Matched { path, .. } => match File::open(&path) {
                Ok(file) => (Box::new(BufReader::new(file)), Some(Arc::new(path))),
                Err(error) => {
                    reporter.error(&AppError::Runtime(format!(
                        "{}: cannot open: {error}",
                        path.display()
                    )));
                    had_errors = true;
                    if cli.strict {
                        break;
                    }
                    continue;
                }
            },
        };
        if path.is_some() {
            opened_files += 1;
        }

        // The path moves into `InputSource::open`; keep a handle for a skip
        // warning, which must name the input it is about.
        let skipped_path = path.clone();
        let mut source = match InputSource::open(reader, path, captures, cli, reporter) {
            Ok(Opened::Ready(source)) => source,
            Ok(Opened::Skipped(warning)) => {
                reporter.warn_for(
                    skipped_path.as_ref().map(|path| path.as_path()),
                    &warning,
                    true,
                );
                continue;
            }
            Err(error) => {
                if error.is_broken_pipe() {
                    return 0;
                }
                reporter.error(&error);
                had_errors = true;
                if cli.strict {
                    break;
                }
                continue;
            }
        };

        if cli.skip_incompatible && !pipeline.accepts_source(source.format) {
            reporter.warn_for(
                source.path.as_ref().map(|path| path.as_path()),
                &format!(
                    "skipping {}: source type is incompatible with the first pipeline stage",
                    source.path.as_ref().map_or("<stdin>".to_owned(), |path| {
                        crate::model::slash_normalize(path)
                    })
                ),
                true,
            );
            continue;
        }

        let result = {
            let mut relay = Relay {
                pipeline: &pipeline,
                downstream: &mut output,
            };
            let sink: &mut dyn ItemSink = match session.as_mut() {
                Some(session) => session,
                None => &mut relay,
            };
            process_source(&mut source, cli, sink)
        };
        if let Err(error) = result {
            if error.is_broken_pipe() {
                return 0;
            }
            let stops_run = error.is_fatal();
            let code = reporter.error(&error);
            if stops_run {
                // A hard limit or a table-shape error ends the run wherever it
                // happens, `--strict` or not: do not emit a partial aggregate,
                // and do not keep walking files. Rows written before a table
                // error stay visible; nothing after it is produced.
                output.abandon();
                let _ = output.flush();
                return code;
            }
            had_errors = true;
            if cli.strict {
                break;
            }
        }
    }

    // A slurp session deliberately emits nothing until every input succeeded:
    // a partial aggregate would look like a complete statistic (P2/P3).
    if session.is_some() && had_errors {
        return 1;
    }
    if let Some(session) = session
        && let Err(error) = session.finish(&mut output)
    {
        if error.is_broken_pipe() {
            return 0;
        }
        return reporter.error(&error);
    }

    // A failed `--output-format json` run must not publish a partial array.
    // jsonl/text/table records already written stay visible (partial success
    // is intentional).
    if had_errors {
        output.abandon();
    }
    if let Err(error) = output.finish() {
        if error.is_broken_pipe() {
            return 0;
        }
        return reporter.error(&error);
    }
    // Observable zero-match: an Agent relying on exit codes alone cannot tell a
    // genuine zero match from a silently skipped / empty input set. When the run
    // produced zero results with no error, say so; with --require-match the
    // caller asked for that to be a failure instead.
    if !had_errors && output.emitted() == 0 {
        let files = format!(
            "{} file{}",
            opened_files,
            if opened_files == 1 { "" } else { "s" }
        );
        if cli.require_match {
            // Say where the (missing) records should have come from.
            let source = if opened_files == 0 && read_stdin {
                "stdin".to_owned()
            } else {
                format!("{files} opened")
            };
            return reporter.error(&AppError::NoMatch(format!(
                "--require-match: no results ({source})"
            )));
        }
        if opened_files > 0 {
            // Result-affecting, so it survives --quiet.
            reporter.warn_result_affecting(&format!(
                "processed {files}, 0 results{}",
                cli.empty_result_hint()
            ));
        }
    }
    u8::from(had_errors)
}

/// Public, panic-free entry point used by the DSL fuzz target.
/// Returns the number of parsed stages; malformed input is a normal `Err`.
pub fn parse_pipeline(source: &str) -> Result<usize, String> {
    dsl::parse(source)
        .map(|stages| stages.len())
        .map_err(|error| error.to_string())
}

/// Public, panic-free entry point used by the path-spec fuzz target.
/// Returns the number of compiled segments; malformed input is a normal `Err`.
pub fn parse_pathspec(spec: &str) -> Result<usize, String> {
    pathspec::compile(spec)
        .map(|compiled| compiled.segment_count())
        .map_err(|error| error.to_string())
}
