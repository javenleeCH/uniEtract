use clap::{Parser, ValueEnum};
use std::path::Path;

use crate::error::AppError;

/// Shown after `-h`.
const EXAMPLES: &str = "Examples:\n  ux -e 'jq(.items[].msg)' data.json\n  ux --input-format jsonl --output-format text -e 'slurp() | jq(length)' a.jsonl\n  ux --output-format csv --csv-columns id,name -e 'jq({id, name})' users.jsonl\n  ux --list .\n\nRun `ux --help` for the stage reference and agent contract.";

/// Shown after `--help`. The wording is pinned by tests/snapshots and read by
/// agents that never open the README: say what is true, and name every limit.
const LONG_HELP: &str = r#"STAGES
  jq(FILTER)      JSON filter (jaq, a jq subset; README lists what differs)
  xpath(EXPR)     XPath 1.0 over XML/HTML nodes
  re(PATTERN)     Rust regex; captures become objects with 0/1/named keys
  tostring()      string form of any item: strings as-is, other values as JSON
  attr(NAME)      attribute value of an element or attribute node
  split(PATTERN)  split text into fragments
  slurp()         collect ALL inputs into one array (the only cross-record reduce;
                  memory grows with record count; like jq -s)
  captures()      path-spec captures object (opt-in; null without --path-spec)
  check(FILTER)   assert each record satisfies FILTER; passes it through unchanged

  Every stage is per-record map; only slurp() aggregates across records.
  jaq is NOT full jq: there is no input/inputs, @csv/@tsv or $ENV. For large
  reduce jobs, stream with --output-format jsonl and hand off to a real engine.

INPUT / OUTPUT
  Formats  auto|json|jsonl|yaml|toml|xml|html|text|csv|tsv
  Output   jsonl (default) | text | json | csv | tsv
  --input-format auto follows the file extension; name the format for
  JSONL/YAML/TOML/CSV files without one.
  --output-format json and slurp() buffer everything before the first byte;
  the other formats stream.
  csv/tsv take one row per object. The header is the first record's keys, or
  --csv-columns; a record with a key outside the header stops the run (eval, 1).
  --with-source adds source_path/source_line/source_record columns in front
  of them (and source_captures with --path-spec).
  JSON output sorts object keys; --key-order id,name writes those keys first.

AGENT CONTRACT
  stdout   data only; --list writes a JSONL inventory of the inputs instead
  stderr   one diagnostic per line; --error-format json emits {code,message,exit_code}
  --quiet  suppresses non-result-affecting warnings, never errors
  codes    0 success (including zero matches), 1 runtime, 2 usage/compile
  empty    rc=0 with no output can mean an upstream wrote nothing; add
  --require-match to make an empty result exit 1 (code no_match)
  stdin    no paths reads stdin; an interactive stdin is rejected unless - is given
  --args-file PATH reads arguments from a file instead of the shell: one per
           line, verbatim; blank lines and lines starting with # are skipped;
           expanded in place, never nested, nothing after a bare -- is expanded
  shells   arguments arrive verbatim; the shell decides what gets through.
           bash / zsh / pwsh 7+: single-quote -e. Windows PowerShell 5.1 and
           cmd.exe pass a literal " only as \". Git Bash / MSYS2 rewrite //a
           to a UNC path: set MSYS2_ARG_CONV_EXCL='*'. In doubt, --args-file.
  --completions bash|zsh|fish|powershell|elvish prints a completion script

PATH SPEC
  Segments are /-separated; placeholders must be {name:re:...} or {name:glob:...}.
  Since 0.3.1, time:/lit:/shorthand forms, unknown kinds and calendar
  validation are gone: they fail with Usage(2) before any directory is opened.
  Express validity in the re: fragment. Captures are read-only string metadata
  in --list and --with-source; they never feed the pipeline unless you call
  captures() to inject them explicitly (0.4.0 opt-in).
  A directory-ending spec does not append **; spell out the file segment.
  Anchored at the current directory unless --root is given; conflicts with
  positional paths.
  glob rejects [...] character classes; re: rejects top-level | and unbalanced
  parentheses. --max-depth is ignored here (segment count defines depth).
  Up to 64 segments and 32 named captures in total, nested groups included;
  more is Usage(2) before any directory is opened.

ROADMAP
  0.4.0 ships --path-regex/--root alongside --path-spec and an opt-in
  captures() stage. slurp() and --output-format json stay. Extraction hints
  are not planned. The library surface stays internal:
  no stable public API is promised.
  Input-side BrokenPipe is a runtime(1) error with a diagnostic; only the
  output side (e.g. `| head`) exits 0 as a normal termination. An upstream
  that exits early only closes stdin: that is EOF, so the complete records
  already read are processed and the exit code is 0.

EXAMPLES
  ux -e 'jq(.items[].msg)' data.json
  ux --input-format html -e 'xpath("//a") | attr("href")' page.html
  ux --input-format jsonl --output-format text -e 'slurp() | jq(length)' a.jsonl b.jsonl
  ux --output-format csv --csv-columns id,name -e 'jq({id, name})' users.jsonl
  ux --list .
  ux --error-format json -e 'jq(.id)' data.json"#;

#[derive(Debug, Parser)]
#[command(
    name = "ux",
    bin_name = "ux",
    version,
    about = "Compose jq, XPath and regex extraction stages",
    long_about = "Compose jq, XPath and regex extraction stages into one record stream.\n\nReads files, directories, globs or stdin and emits JSONL by default. Diagnostics go to stderr with stable exit codes; stdout carries data only.",
    after_help = EXAMPLES,
    after_long_help = LONG_HELP
)]
pub struct Cli {
    /// Extraction pipeline, for example: jq(.items[]) | re(r"id=(\d+)")
    /// Omit it only with --list or --completions.
    #[arg(
        short = 'e',
        long = "extract",
        value_name = "PIPELINE",
        required_unless_present_any = ["list", "completions"]
    )]
    pub pipeline: Option<String>,

    /// Input format of the sources
    #[arg(
        long = "input-format",
        value_enum,
        value_name = "INPUT_FORMAT",
        default_value_t = InputFormat::Auto
    )]
    pub input_format: InputFormat,

    /// Output format: jsonl (one compact JSON value per line), text (strings
    /// unquoted), json (one array), csv/tsv (one row per object)
    #[arg(
        long = "output-format",
        value_enum,
        value_name = "OUTPUT_FORMAT",
        default_value_t = OutputMode::Jsonl
    )]
    pub output_format: OutputMode,

    /// Column order for --output-format csv|tsv, as a comma-separated list.
    /// Keys outside the list are dropped and missing keys are left empty;
    /// without it the header is the first record's keys
    #[arg(
        long = "csv-columns",
        value_name = "COLUMNS",
        value_parser = parse_name_list
    )]
    pub csv_columns: Option<NameList>,

    /// For --output-format jsonl|json: write the listed keys of each result
    /// first, in this order; other keys follow in lexicographic order. Nested
    /// objects are not affected
    #[arg(
        long = "key-order",
        value_name = "KEYS",
        value_parser = parse_name_list
    )]
    pub key_order: Option<NameList>,

    /// Read text as lines or as one raw document
    #[arg(long, value_enum, default_value_t = TextMode::Lines)]
    pub text_mode: TextMode,

    /// XPath prefix binding (PREFIX=URI); the URI is matched against document namespaces
    #[arg(long = "ns", value_name = "PREFIX=URI", value_parser = parse_namespace)]
    pub namespaces: Vec<(String, String)>,

    /// Fuzzy-filter discovered files by normalized relative path
    #[arg(long, value_name = "QUERY")]
    pub fuzzy: Option<String>,

    /// Match files with a structured path spec, e.g.
    /// 'data/{ts:re:\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}}_SRRG/{f:glob:*.txt}'
    #[arg(long = "path-spec", value_name = "SPEC", conflicts_with = "paths")]
    pub path_spec: Option<String>,

    /// Post-filter discovered files by a regex over the normalized relative path
    /// (repeatable, all patterns must match). Unlike --path-spec this does not
    /// prune directories during traversal; combine with --fuzzy for rankingless
    /// path selection.
    #[arg(long = "path-regex", value_name = "REGEX")]
    pub path_regex: Vec<String>,

    /// Base directory for relative positional paths and for --path-spec. Both
    /// default to the current directory. --list and --with-source print paths
    /// that start with this anchor.
    #[arg(long = "root", value_name = "DIR")]
    pub root: Option<String>,

    /// Sort --path-spec inputs by a named capture before processing, overriding
    /// the default lexicographic path order. Value is `CAPTURE` (compare the
    /// capture as strings) or `CAPTURE:num` (compare numerically when both
    /// parse as integers, falling back to string). The capture must be one the
    /// spec produces. Requires --path-spec.
    #[arg(long = "sort-by", value_name = "CAPTURE[:num]", requires = "path_spec")]
    pub sort_by: Option<String>,

    /// Maximum directory recursion depth (0 = direct children only)
    #[arg(long, value_name = "N")]
    pub max_depth: Option<usize>,

    /// Additional exclusion glob, matched against normalized relative paths (repeatable)
    #[arg(long = "exclude", value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// Do not apply the default directory ignore list
    #[arg(long)]
    pub no_default_ignore: bool,

    /// Skip files whose source type cannot feed the first pipeline stage
    #[arg(long)]
    pub skip_incompatible: bool,

    /// Wrap each output value with its source location; with csv/tsv, put
    /// source_path, source_line and source_record columns in front of every row
    #[arg(long)]
    pub with_source: bool,

    /// Stop at the first file error instead of processing remaining files
    #[arg(long)]
    pub strict: bool,

    /// Source encoding
    #[arg(long, value_enum, default_value_t = Encoding::Utf8)]
    pub encoding: Encoding,

    /// Treat every input as text, bypassing binary detection
    #[arg(long)]
    pub force_text: bool,

    /// Maximum size for whole-document formats (0 = unlimited)
    #[arg(long, value_name = "SIZE", default_value = "256MiB", value_parser = parse_size)]
    pub max_input_size: u64,

    /// Maximum size of a single line, record or split fragment (0 = unlimited)
    #[arg(long, value_name = "SIZE", default_value = "8MiB", value_parser = parse_size)]
    pub max_record_size: u64,

    /// Stop with an error when a further result would be produced (0 = unlimited)
    #[arg(long, value_name = "N", default_value_t = 0)]
    pub max_results: u64,

    /// Exit 1 (code no_match) when the run produces no results at all: no input
    /// file matches, or nothing matched the pipeline. Lets a pipeline notice an
    /// upstream that wrote nothing, which otherwise looks like a normal zero match
    #[arg(long)]
    pub require_match: bool,

    /// Flush stdout after every result (for pipelines needing output before EOF)
    #[arg(long)]
    pub line_buffered: bool,

    /// Disable pretty printing for --output-format json
    #[arg(long)]
    pub compact: bool,

    /// Emit diagnostics as newline-delimited JSON on stderr (for agents)
    #[arg(long = "error-format", value_enum, value_name = "FORMAT", default_value_t = ErrorFormat::Text)]
    pub error_format: ErrorFormat,

    /// Suppress non-fatal warnings that do NOT change the result set; warnings
    /// about skipped/empty/missing inputs always print (result-affecting)
    #[arg(long, visible_alias = "silent")]
    pub quiet: bool,

    /// List discovered inputs as JSONL on stdout and exit without extracting
    #[arg(long, visible_alias = "dry-run")]
    pub list: bool,

    /// Reject stdin entirely (implicit or `-`); useful in CI/agent pipelines
    #[arg(long)]
    pub no_stdin: bool,

    /// Print a shell completion script to stdout and exit
    #[arg(long = "completions", value_enum, value_name = "SHELL")]
    pub completions: Option<CompletionShell>,

    /// Set by main.rs when stdout is a terminal; enables per-result flushing.
    #[arg(skip)]
    pub interactive: bool,

    /// Set by main.rs when stdin is a terminal; guards accidental blocking.
    #[arg(skip)]
    pub stdin_is_terminal: bool,

    /// Input files, directories, glob patterns, or - for stdin
    #[arg(value_name = "PATH|GLOB|-")]
    pub paths: Vec<String>,
}

impl Cli {
    /// Suffix for the warnings that announce an empty result before the run
    /// ends: say how to turn that into a failure, unless the caller already
    /// asked for it. The exit code alone cannot tell an empty result from a
    /// skipped input, so the warning itself has to name the way out.
    pub fn empty_result_hint(&self) -> &'static str {
        if self.require_match {
            ""
        } else {
            "; add --require-match to make an empty result fail"
        }
    }

    /// Reject contradictory or malformed arguments before any input is read.
    pub fn validate(&self) -> Result<(), AppError> {
        // --list and --completions never read input or produce extracted data,
        // so output/aggregation options are irrelevant to them.
        if self.no_stdin
            && self.completions.is_none()
            && self.path_spec.is_none()
            && (self.paths.is_empty() || self.paths.iter().any(|path| path == "-"))
        {
            return Err(AppError::Usage(
                "--no-stdin forbids stdin, but no file paths were given (or `-` was used)"
                    .to_owned(),
            ));
        }
        // P5: compile the path spec before the first input is opened. Both
        // --list and a normal run go through here, so a bad spec is Usage(2)
        // in either mode.
        let compiled_spec = match &self.path_spec {
            Some(spec) => Some(crate::pathspec::compile(spec)?),
            None => None,
        };
        for pattern in &self.path_regex {
            regex::Regex::new(pattern).map_err(|error| {
                AppError::Query(format!("invalid --path-regex `{pattern}`: {error}"))
            })?;
        }
        if let Some(root) = &self.root {
            let root = Path::new(root);
            if !root.is_dir() {
                return Err(AppError::Usage(format!(
                    "--root `{}` is not a directory",
                    root.display()
                )));
            }
        }
        if let Some(raw) = &self.sort_by {
            // A capture name the spec never produces used to fall back to path
            // order silently; reject it here, like a bad --path-spec.
            let Some(sort_by) = parse_sort_by(raw) else {
                return Err(AppError::Usage(format!(
                    "--sort-by `{raw}` must be CAPTURE or CAPTURE:num"
                )));
            };
            let known = compiled_spec.as_ref().is_some_and(|compiled| {
                compiled.capture_names().any(|name| name == sort_by.capture)
            });
            if !known {
                return Err(AppError::Usage(format!(
                    "--sort-by `{}` is not a capture produced by --path-spec",
                    sort_by.capture
                )));
            }
        }
        if self.list || self.completions.is_some() {
            return Ok(());
        }
        // --with-source wraps each value in an object, or puts source columns
        // in front of a table row; only `text` prints a bare value and cannot
        // carry it.
        if self.with_source && self.output_format == OutputMode::Text {
            return Err(AppError::Usage(
                "--with-source and --output-format text are mutually exclusive; use --output-format jsonl, json, csv or tsv to carry source metadata"
                    .to_owned(),
            ));
        }
        if self.csv_columns.is_some() && !self.output_format.is_table() {
            return Err(AppError::Usage(
                "--csv-columns needs --output-format csv or tsv".to_owned(),
            ));
        }
        // --with-source adds the source columns itself, in a fixed position in
        // front of the data columns; --csv-columns may name data columns only.
        if self.with_source
            && let Some(columns) = &self.csv_columns
            && let Some(column) = columns
                .0
                .iter()
                .find(|column| column.starts_with("source_"))
        {
            return Err(AppError::Usage(format!(
                "--csv-columns lists `{column}`, but --with-source adds the source columns itself, in front of the data columns; list data columns only"
            )));
        }
        // --key-order orders the keys of each JSON result. A table has
        // --csv-columns for that, and a result wrapped by --with-source has
        // only `value` and `source` as its keys, so the option would do nothing.
        if let Some(order) = &self.key_order {
            if self.output_format.is_table() {
                return Err(AppError::Usage(
                    "--key-order orders the keys of JSON output; for the columns of a table use --csv-columns"
                        .to_owned(),
                ));
            }
            if self.with_source {
                return Err(AppError::Usage(format!(
                    "--key-order and --with-source cannot be combined: --with-source wraps every result as {{value, source}}, so `{}` is not a key of the result",
                    order.0[0]
                )));
            }
        }
        if self
            .paths
            .iter()
            .filter(|path| path.as_str() == "-")
            .count()
            > 1
        {
            return Err(AppError::Usage(
                "stdin (`-`) may be specified at most once".to_owned(),
            ));
        }
        for pattern in &self.exclude {
            glob::Pattern::new(pattern).map_err(|error| {
                AppError::Usage(format!("invalid --exclude glob `{pattern}`: {error}"))
            })?;
        }
        if self.fuzzy.as_deref().is_some_and(str::is_empty) {
            return Err(AppError::Usage(
                "--fuzzy query must not be empty".to_owned(),
            ));
        }
        // An agent that inherits a terminal would otherwise block forever on a
        // pipeline with no explicit input. `-` remains an explicit opt-in.
        if self.stdin_is_terminal && self.paths.is_empty() && self.path_spec.is_none() {
            return Err(AppError::Usage(
                "no input paths and stdin is a terminal; pass a path/glob, pipe data into stdin, or add `-` to read stdin explicitly"
                    .to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum InputFormat {
    #[default]
    Auto,
    Json,
    Jsonl,
    Yaml,
    Toml,
    Xml,
    Html,
    Text,
    Csv,
    Tsv,
}

impl InputFormat {
    /// Stable lowercase name used in `--list` inventory and diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Json => "json",
            Self::Jsonl => "jsonl",
            Self::Yaml => "yaml",
            Self::Toml => "toml",
            Self::Xml => "xml",
            Self::Html => "html",
            Self::Text => "text",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum OutputMode {
    #[default]
    Jsonl,
    Text,
    Json,
    Csv,
    Tsv,
}

impl OutputMode {
    /// Stable lowercase name; table-shape diagnostics report it as `stage`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jsonl => "jsonl",
            Self::Text => "text",
            Self::Json => "json",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
        }
    }

    /// csv and tsv: one row per object.
    pub fn is_table(self) -> bool {
        matches!(self, Self::Csv | Self::Tsv)
    }

    pub fn delimiter(self) -> u8 {
        match self {
            Self::Tsv => b'\t',
            _ => b',',
        }
    }
}

/// A comma-separated list of names, parsed as one argument (--csv-columns,
/// --key-order). A newtype rather than a bare `Vec`, which clap would treat as
/// a repeatable option of single names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameList(pub Vec<String>);

/// The names must be distinct and non-empty.
pub fn parse_name_list(value: &str) -> Result<NameList, String> {
    let mut names: Vec<String> = Vec::new();
    for (index, name) in value.split(',').enumerate() {
        if name.is_empty() {
            return Err(format!(
                "name {} is empty; write a comma-separated list such as id,name",
                index + 1
            ));
        }
        if names.iter().any(|seen| seen == name) {
            return Err(format!("duplicate name `{name}`"));
        }
        names.push(name.to_owned());
    }
    Ok(NameList(names))
}

/// The retired spellings are not arguments of the command any more, so they
/// appear in neither `--help` nor the completion scripts. This turns clap's
/// "unexpected argument" for one of them into a message that names the
/// replacement; every other error gets `None`.
pub fn retired_flag_hint(error: &clap::Error) -> Option<String> {
    if error.kind() != clap::error::ErrorKind::UnknownArgument {
        return None;
    }
    let Some(clap::error::ContextValue::String(token)) =
        error.get(clap::error::ContextKind::InvalidArg)
    else {
        return None;
    };
    let replacement = match token.as_str() {
        "-f" | "--format" => "--input-format <INPUT_FORMAT>",
        "-O" | "--output" => "--output-format <OUTPUT_FORMAT>",
        long if long.starts_with("--format=") => "--input-format <INPUT_FORMAT>",
        long if long.starts_with("--output=") => "--output-format <OUTPUT_FORMAT>",
        _ => return None,
    };
    Some(format!("`{token}` was removed; use `{replacement}`"))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum TextMode {
    #[default]
    Lines,
    Raw,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum Encoding {
    #[default]
    #[value(name = "utf-8")]
    Utf8,
    #[value(name = "utf-16le")]
    Utf16Le,
    #[value(name = "utf-16be")]
    Utf16Be,
    Gbk,
    Gb18030,
    Auto,
}

/// stderr diagnostic encoding. `Text` preserves the historical `ux: ...` lines.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum ErrorFormat {
    #[default]
    Text,
    Json,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    #[value(name = "powershell")]
    PowerShell,
    Elvish,
}

pub fn parse_sort_by(value: &str) -> Option<SortBy> {
    let (capture, numeric) = match value.split_once(':') {
        Some((capture, "num")) => (capture, true),
        Some(_) => return None,
        None => (value, false),
    };
    if capture.is_empty() {
        return None;
    }
    Some(SortBy {
        capture: capture.to_owned(),
        numeric,
    })
}

/// Parsed `--sort-by` spec: compare a named `--path-spec` capture, numerically
/// when `numeric` (falling back to string when both sides are not integers).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SortBy {
    pub capture: String,
    pub numeric: bool,
}

pub fn parse_size(value: &str) -> Result<u64, String> {
    let (digits, multiplier) = if let Some(rest) = value.strip_suffix("KiB") {
        (rest, 1024)
    } else if let Some(rest) = value.strip_suffix("MiB") {
        (rest, 1024 * 1024)
    } else if let Some(rest) = value.strip_suffix("GiB") {
        (rest, 1024 * 1024 * 1024)
    } else {
        (value, 1)
    };
    let number: u64 = digits
        .parse()
        .map_err(|_| format!("invalid size `{value}`; expected N or N + KiB|MiB|GiB"))?;
    number
        .checked_mul(multiplier)
        .ok_or_else(|| format!("size `{value}` overflows u64"))
}

fn parse_namespace(value: &str) -> Result<(String, String), String> {
    let (prefix, uri) = value
        .split_once('=')
        .ok_or_else(|| "expected PREFIX=URI".to_owned())?;
    if prefix.is_empty() || uri.is_empty() {
        return Err("namespace prefix and URI must not be empty".to_owned());
    }
    if prefix.contains(':') {
        return Err("namespace prefix must not contain ':'".to_owned());
    }
    Ok((prefix.to_owned(), uri.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap()
    }

    #[test]
    fn rejects_with_source_in_text_mode_before_reading_input() {
        let cli = parse(&[
            "ux",
            "-e",
            "tostring()",
            "--output-format",
            "text",
            "--with-source",
        ]);
        let error = cli.validate().unwrap_err();
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().contains("mutually exclusive"));
    }

    #[test]
    fn rejects_multiple_stdin_markers() {
        let cli = parse(&["ux", "-e", "tostring()", "-", "-"]);
        assert_eq!(cli.validate().unwrap_err().exit_code(), 2);
    }

    #[test]
    fn rejects_bad_exclude_glob_before_reading_input() {
        let cli = parse(&["ux", "-e", "tostring()", "--exclude", "["]);
        assert_eq!(cli.validate().unwrap_err().exit_code(), 2);
    }

    #[test]
    fn accepts_fuzzy_now_that_discovery_exists() {
        assert!(
            parse(&["ux", "-e", "tostring()", "--fuzzy", "prodconfig", "."])
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size("0"), Ok(0));
        assert_eq!(parse_size("12"), Ok(12));
        assert_eq!(parse_size("2KiB"), Ok(2048));
        assert_eq!(parse_size("3MiB"), Ok(3 * 1024 * 1024));
        assert!(parse_size("1MB").is_err());
    }

    #[test]
    fn accepts_valid_combinations() {
        assert!(
            parse(&["ux", "-e", "tostring()", "--output-format", "text"])
                .validate()
                .is_ok()
        );
        assert!(
            parse(&["ux", "-e", "tostring()", "--with-source"])
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn list_and_completions_do_not_require_a_pipeline() {
        assert!(parse(&["ux", "--list", "."]).pipeline.is_none());
        assert_eq!(
            parse(&["ux", "--completions", "powershell"]).completions,
            Some(CompletionShell::PowerShell)
        );
        assert!(parse(&["ux", "--list", "."]).validate().is_ok());
    }

    #[test]
    fn error_format_defaults_to_text() {
        assert_eq!(
            parse(&["ux", "-e", "tostring()"]).error_format,
            ErrorFormat::Text
        );
        assert_eq!(
            parse(&["ux", "-e", "tostring()", "--error-format", "json"]).error_format,
            ErrorFormat::Json
        );
    }

    #[test]
    fn interactive_stdin_without_paths_is_a_usage_error() {
        let mut cli = parse(&["ux", "-e", "tostring()"]);
        cli.stdin_is_terminal = true;
        assert_eq!(cli.validate().unwrap_err().exit_code(), 2);
    }

    #[test]
    fn explicit_stdin_marker_allows_interactive_input() {
        let mut cli = parse(&["ux", "-e", "tostring()", "-"]);
        cli.stdin_is_terminal = true;
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn no_stdin_rejects_implicit_and_explicit_stdin() {
        assert_eq!(
            parse(&["ux", "-e", "tostring()", "--no-stdin"])
                .validate()
                .unwrap_err()
                .exit_code(),
            2
        );
        assert_eq!(
            parse(&["ux", "-e", "tostring()", "--no-stdin", "-"])
                .validate()
                .unwrap_err()
                .exit_code(),
            2
        );
        assert!(
            parse(&["ux", "-e", "tostring()", "--no-stdin", "a.json"])
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn dry_run_is_an_alias_of_list() {
        let cli = parse(&["ux", "--dry-run", "a.json"]);
        assert!(cli.list);
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn retired_spellings_are_gone_but_point_at_their_replacement() {
        // The old names are not arguments of the command any more, so they
        // show up in neither --help nor the completions. An old script that
        // still uses one is told what to type instead of "unexpected argument".
        for (arguments, replacement) in [
            (
                vec!["ux", "-f", "jsonl", "-e", "tostring()"],
                "--input-format <INPUT_FORMAT>",
            ),
            (
                vec!["ux", "--format", "jsonl", "-e", "tostring()"],
                "--input-format <INPUT_FORMAT>",
            ),
            (
                vec!["ux", "--format=jsonl", "-e", "tostring()"],
                "--input-format <INPUT_FORMAT>",
            ),
            (
                vec!["ux", "-O", "csv", "-e", "tostring()"],
                "--output-format <OUTPUT_FORMAT>",
            ),
            (
                vec!["ux", "--output", "text", "-e", "tostring()"],
                "--output-format <OUTPUT_FORMAT>",
            ),
            (
                vec!["ux", "--output=tsv", "-e", "tostring()"],
                "--output-format <OUTPUT_FORMAT>",
            ),
        ] {
            let error = Cli::try_parse_from(arguments.iter().copied()).unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
            assert_eq!(error.exit_code(), 2);
            let hint = retired_flag_hint(&error)
                .unwrap_or_else(|| panic!("no hint for {arguments:?}: {error}"));
            assert!(hint.contains(replacement), "{arguments:?}: {hint}");
        }

        // Any other unknown argument is left to clap's own message.
        for arguments in [
            vec!["ux", "--nope"],
            vec!["ux", "-o", "text"],
            vec!["ux", "--outptu", "text"],
        ] {
            let error = Cli::try_parse_from(arguments.iter().copied()).unwrap_err();
            assert!(
                retired_flag_hint(&error).is_none(),
                "{arguments:?}: {error}"
            );
        }

        // The command itself no longer knows the old names, short or long.
        let mut command = Cli::command();
        let arguments: Vec<_> = command.get_arguments().collect();
        assert!(
            arguments
                .iter()
                .all(|argument| argument.get_long() != Some("format")
                    && argument.get_long() != Some("output")),
            "a retired long name is still an argument"
        );
        assert!(
            arguments
                .iter()
                .all(|argument| argument.get_short() != Some('f')
                    && argument.get_short() != Some('O')),
            "a retired short name is still an argument"
        );
        let help = command.render_long_help().to_string();
        assert!(help.contains("--input-format <INPUT_FORMAT>"), "{help}");
        assert!(help.contains("--output-format <OUTPUT_FORMAT>"), "{help}");
        assert!(
            !help.contains("--format <") && !help.contains("--output <"),
            "{help}"
        );
    }

    #[test]
    fn new_spellings_parse_and_default() {
        let cli = parse(&["ux", "-e", "tostring()", "a.json"]);
        assert_eq!(cli.input_format, InputFormat::Auto);
        assert_eq!(cli.output_format, OutputMode::Jsonl);
        assert_eq!(cli.csv_columns, None);
        let cli = parse(&[
            "ux",
            "--input-format",
            "tsv",
            "--output-format",
            "csv",
            "--csv-columns",
            "b,a,b2",
            "-e",
            "tostring()",
        ]);
        assert_eq!(cli.input_format, InputFormat::Tsv);
        assert_eq!(cli.output_format, OutputMode::Csv);
        assert_eq!(
            cli.csv_columns,
            Some(NameList(vec![
                "b".to_owned(),
                "a".to_owned(),
                "b2".to_owned()
            ]))
        );
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn csv_columns_are_checked_before_any_input_is_read() {
        for (value, complaint) in [
            ("", "name 1 is empty"),
            ("a,,b", "name 2 is empty"),
            ("a,b,a", "duplicate name `a`"),
        ] {
            let error = parse_name_list(value).unwrap_err();
            assert!(error.contains(complaint), "{value}: {error}");
            let error = Cli::try_parse_from([
                "ux",
                "--output-format",
                "csv",
                "--csv-columns",
                value,
                "-e",
                "tostring()",
            ])
            .unwrap_err();
            assert_eq!(error.exit_code(), 2);
        }
        // The option only makes sense for the table formats.
        for mode in ["jsonl", "json", "text"] {
            let cli = parse(&[
                "ux",
                "--output-format",
                mode,
                "--csv-columns",
                "a",
                "-e",
                "tostring()",
            ]);
            let error = cli.validate().unwrap_err();
            assert_eq!(error.exit_code(), 2, "{mode}: {error}");
            assert!(error.to_string().contains("--csv-columns"), "{error}");
        }
    }

    #[test]
    fn with_source_needs_a_format_that_can_carry_it() {
        // Only text prints a bare value: the JSON formats wrap the value, the
        // table formats put source columns in front of every row.
        let cli = parse(&[
            "ux",
            "--output-format",
            "text",
            "--with-source",
            "-e",
            "tostring()",
        ]);
        let error = cli.validate().unwrap_err();
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().contains("mutually exclusive"), "{error}");

        for mode in ["jsonl", "json", "csv", "tsv"] {
            assert!(
                parse(&[
                    "ux",
                    "--output-format",
                    mode,
                    "--with-source",
                    "-e",
                    "tostring()"
                ])
                .validate()
                .is_ok(),
                "{mode}"
            );
        }
    }

    #[test]
    fn csv_columns_may_not_name_source_columns() {
        // With --with-source the source columns are fixed and come first.
        for column in ["source_path", "source_custom"] {
            let cli = parse(&[
                "ux",
                "--output-format",
                "csv",
                "--with-source",
                "--csv-columns",
                column,
                "-e",
                "tostring()",
            ]);
            let error = cli.validate().unwrap_err();
            assert_eq!(error.exit_code(), 2, "{column}");
            assert!(
                error
                    .to_string()
                    .contains("--with-source adds the source columns"),
                "{error}"
            );
        }
        // Without --with-source such a name is an ordinary data column.
        assert!(
            parse(&[
                "ux",
                "--output-format",
                "csv",
                "--csv-columns",
                "source_id,name",
                "-e",
                "tostring()"
            ])
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn key_order_is_for_json_results_only() {
        let cli = parse(&[
            "ux",
            "--output-format",
            "json",
            "--key-order",
            "id,name",
            "-e",
            "tostring()",
        ]);
        assert_eq!(
            cli.key_order,
            Some(NameList(vec!["id".to_owned(), "name".to_owned()]))
        );
        assert!(cli.validate().is_ok());

        // A table has --csv-columns for its columns.
        for mode in ["csv", "tsv"] {
            let cli = parse(&[
                "ux",
                "--output-format",
                mode,
                "--key-order",
                "id",
                "-e",
                "tostring()",
            ]);
            let error = cli.validate().unwrap_err();
            assert_eq!(error.exit_code(), 2, "{mode}");
            assert!(error.to_string().contains("--csv-columns"), "{error}");
        }

        // A result wrapped by --with-source has only `value` and `source`.
        let cli = parse(&[
            "ux",
            "--with-source",
            "--key-order",
            "id",
            "-e",
            "tostring()",
        ]);
        let error = cli.validate().unwrap_err();
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().contains("--with-source"), "{error}");
    }

    #[test]
    fn list_is_allowed_on_interactive_terminal_without_paths() {
        let mut cli = parse(&["ux", "--list"]);
        cli.stdin_is_terminal = true;
        assert!(cli.validate().is_ok());
    }
}
