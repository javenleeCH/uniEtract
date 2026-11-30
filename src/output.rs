use std::io::{BufWriter, Write};

use serde_json::{Map, Value as JsonValue};

use crate::cli::OutputMode;
use crate::error::AppError;
use crate::model::{Item, ItemSink, source_json};

#[derive(Clone, Debug, Default)]
pub struct OutputOptions {
    pub compact: bool,
    pub line_buffered: bool,
    pub max_results: u64,
    /// Fixed column list for the table formats (`--csv-columns`). Empty means
    /// the header is taken from the first record.
    pub csv_columns: Vec<String>,
}

pub struct OutputSink<'writer> {
    writer: BufWriter<&'writer mut dyn Write>,
    mode: OutputMode,
    with_source: bool,
    options: OutputOptions,
    aggregate: Vec<JsonValue>,
    /// Header written for a table format; `None` until the first row.
    header: Option<Vec<String>>,
    emitted: u64,
    abandoned: bool,
}

impl<'writer> OutputSink<'writer> {
    pub fn new(
        writer: &'writer mut dyn Write,
        mode: OutputMode,
        with_source: bool,
        options: OutputOptions,
    ) -> Self {
        Self {
            writer: BufWriter::with_capacity(64 * 1024, writer),
            mode,
            with_source,
            options,
            aggregate: Vec::new(),
            header: None,
            emitted: 0,
            abandoned: false,
        }
    }

    pub fn emit(&mut self, item: Item<'_>) -> Result<(), AppError> {
        if self.options.max_results > 0 && self.emitted >= self.options.max_results {
            return Err(AppError::Limit(format!(
                "--max-results ({}) exceeded: refusing to silently truncate output",
                self.options.max_results
            )));
        }
        self.emitted += 1;

        if self.mode.is_table() {
            return self.emit_row(item);
        }

        let value = if self.with_source {
            let mut wrapped = Map::new();
            wrapped.insert("value".to_owned(), item.value.into_json());
            wrapped.insert("source".to_owned(), source_json(&item.origin));
            JsonValue::Object(wrapped)
        } else if self.mode == OutputMode::Text {
            self.writer
                .write_all(item.value.string_value().as_bytes())?;
            self.writer.write_all(b"\n")?;
            return self.flush_if_line_buffered();
        } else {
            item.value.into_json()
        };

        if self.mode == OutputMode::Json {
            self.aggregate.push(value);
            return Ok(());
        }
        write_json_line(&mut self.writer, &value, false)?;
        self.flush_if_line_buffered()
    }

    /// One table row (csv/tsv). Every record must be an object. The header is
    /// `--csv-columns` when given, otherwise the first record's keys; in the
    /// latter case a later key outside the header is an error, because the
    /// table would silently lose a column.
    fn emit_row(&mut self, item: Item<'_>) -> Result<(), AppError> {
        let stage = self.mode.as_str();
        let Item { value, origin } = item;
        let record = match value.into_json() {
            JsonValue::Object(record) => record,
            other => {
                let kind = match other {
                    JsonValue::Array(_) => "an array",
                    JsonValue::String(_) => "a string",
                    JsonValue::Number(_) => "a number",
                    JsonValue::Bool(_) => "a boolean",
                    _ => "null",
                };
                return Err(AppError::output(
                    &origin,
                    stage,
                    format!(
                        "{stage} output needs an object, got {kind}; shape each record with jq({{column: .}})"
                    ),
                ));
            }
        };

        if self.header.is_none() {
            let header: Vec<String> = if self.options.csv_columns.is_empty() {
                // serde_json maps iterate in lexicographic key order, the same
                // order the JSON outputs use.
                record.keys().cloned().collect()
            } else {
                self.options.csv_columns.clone()
            };
            let line = encode_row(header.iter().map(String::as_str), self.mode);
            self.writer.write_all(&line)?;
            self.header = Some(header);
        }
        let header = self.header.as_deref().unwrap();

        let fixed_columns = !self.options.csv_columns.is_empty();
        if !fixed_columns && record.len() != header.len() {
            let outside: Vec<String> = record
                .keys()
                .filter(|key| !header.iter().any(|column| column == key.as_str()))
                .map(|key| format!("`{key}`"))
                .collect();
            if !outside.is_empty() {
                return Err(AppError::output(
                    &origin,
                    stage,
                    format!(
                        "record has a key that is not in the header: {}; give every record the same keys, or list the columns with --csv-columns",
                        outside.join(", ")
                    ),
                ));
            }
        }

        let fields: Vec<String> = header
            .iter()
            .map(|column| field(record.get(column)))
            .collect();
        let line = encode_row(fields.iter().map(String::as_str), self.mode);
        self.writer.write_all(&line)?;
        self.flush_if_line_buffered()
    }

    /// Number of items accepted so far (records for jsonl/text, rows for the
    /// table formats, elements for `--output-format json`). Exposed for the
    /// post-run "zero results" observability warning.
    pub fn emitted(&self) -> u64 {
        self.emitted
    }

    /// Discard a pending `--output-format json` aggregate. A partial array
    /// would look like a complete statistic, so a failed run must never write
    /// one.
    pub fn abandon(&mut self) {
        self.aggregate.clear();
        self.abandoned = true;
    }

    /// Flush already-emitted records without finalizing an aggregate. Used when
    /// a hard limit stops the run: a partial json array must never be written,
    /// but jsonl/text/table records produced so far should stay visible.
    pub fn flush(&mut self) -> Result<(), AppError> {
        self.writer.flush()?;
        Ok(())
    }

    pub fn finish(&mut self) -> Result<(), AppError> {
        if self.mode == OutputMode::Json && !self.abandoned {
            let value = JsonValue::Array(std::mem::take(&mut self.aggregate));
            write_json_line(&mut self.writer, &value, !self.options.compact)?;
        }
        // With --csv-columns the schema is known without any record, so an
        // empty result is still a readable (header-only) table.
        if self.mode.is_table()
            && self.header.is_none()
            && !self.options.csv_columns.is_empty()
            && !self.abandoned
        {
            let line = encode_row(
                self.options.csv_columns.iter().map(String::as_str),
                self.mode,
            );
            self.writer.write_all(&line)?;
        }
        self.writer.flush()?;
        Ok(())
    }

    fn flush_if_line_buffered(&mut self) -> Result<(), AppError> {
        if self.options.line_buffered {
            self.writer.flush()?;
        }
        Ok(())
    }
}

impl ItemSink for OutputSink<'_> {
    fn accept(&mut self, item: Item<'_>) -> Result<(), AppError> {
        self.emit(item)
    }
}

/// One cell: strings as they are, numbers and booleans as printed, `null` and
/// missing keys empty, arrays and objects as compact JSON text.
fn field(value: Option<&JsonValue>) -> String {
    match value {
        None | Some(JsonValue::Null) => String::new(),
        Some(JsonValue::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// RFC 4180 record: fields containing the delimiter, a quote, CR or LF are
/// quoted with doubled quotes; the terminator is always a single LF.
fn encode_row<'a>(fields: impl Iterator<Item = &'a str>, mode: OutputMode) -> Vec<u8> {
    let delimiter = mode.delimiter();
    let mut line = Vec::new();
    for (index, field) in fields.enumerate() {
        if index > 0 {
            line.push(delimiter);
        }
        if field
            .bytes()
            .any(|byte| byte == delimiter || byte == b'"' || byte == b'\r' || byte == b'\n')
        {
            line.push(b'"');
            for byte in field.bytes() {
                if byte == b'"' {
                    line.push(b'"');
                }
                line.push(byte);
            }
            line.push(b'"');
        } else {
            line.extend_from_slice(field.as_bytes());
        }
    }
    line.push(b'\n');
    line
}

fn write_json_line(
    writer: &mut dyn Write,
    value: &JsonValue,
    pretty: bool,
) -> Result<(), AppError> {
    let encoded = if pretty {
        serde_json::to_vec_pretty(value)
    } else {
        serde_json::to_vec(value)
    }
    .map_err(|error| AppError::Runtime(format!("cannot serialize output: {error}")))?;
    writer.write_all(&encoded)?;
    // Output newlines are always LF, independent of the platform.
    writer.write_all(b"\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Origin, Value};
    use serde_json::json;

    fn run(mode: OutputMode, columns: &[&str], records: &[JsonValue]) -> (Vec<u8>, bool) {
        let mut bytes = Vec::new();
        let mut sink = OutputSink::new(
            &mut bytes,
            mode,
            false,
            OutputOptions {
                csv_columns: columns.iter().map(|column| (*column).to_owned()).collect(),
                ..OutputOptions::default()
            },
        );
        let clean = records.iter().all(|record| {
            sink.emit(Item::new(Value::Data(record.clone()), Origin::new(None, 1)))
                .is_ok()
        });
        sink.finish().unwrap();
        drop(sink);
        (bytes, clean)
    }

    #[test]
    fn writes_source_wrapped_json_lines() {
        let mut bytes = Vec::new();
        let mut sink = OutputSink::new(
            &mut bytes,
            OutputMode::Jsonl,
            true,
            OutputOptions::default(),
        );
        sink.emit(Item::new(
            Value::Data(json!({"id": 7})),
            Origin::new(None, 2),
        ))
        .unwrap();
        sink.finish().unwrap();
        drop(sink);
        let output: JsonValue = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(output["value"], json!({"id": 7}));
        assert_eq!(output["source"]["record"], json!(2));
    }

    #[test]
    fn json_mode_is_pretty_by_default_and_compact_on_request() {
        let mut pretty = Vec::new();
        let mut sink = OutputSink::new(
            &mut pretty,
            OutputMode::Json,
            false,
            OutputOptions::default(),
        );
        sink.emit(Item::new(Value::Data(json!(1)), Origin::default()))
            .unwrap();
        sink.finish().unwrap();
        drop(sink);
        assert!(String::from_utf8(pretty).unwrap().contains("\n  1\n"));

        let mut compact = Vec::new();
        let mut sink = OutputSink::new(
            &mut compact,
            OutputMode::Json,
            false,
            OutputOptions {
                compact: true,
                ..OutputOptions::default()
            },
        );
        sink.emit(Item::new(Value::Data(json!(1)), Origin::default()))
            .unwrap();
        sink.finish().unwrap();
        drop(sink);
        assert_eq!(compact, b"[1]\n");
    }

    #[test]
    fn max_results_errors_instead_of_truncating() {
        let mut bytes = Vec::new();
        let mut sink = OutputSink::new(
            &mut bytes,
            OutputMode::Jsonl,
            false,
            OutputOptions {
                max_results: 1,
                ..OutputOptions::default()
            },
        );
        sink.emit(Item::new(Value::Data(json!(1)), Origin::default()))
            .unwrap();
        let error = sink
            .emit(Item::new(Value::Data(json!(2)), Origin::default()))
            .unwrap_err();
        assert!(error.is_limit());
        assert_eq!(error.exit_code(), 1);
    }

    #[test]
    fn abandon_discards_partial_json_aggregate() {
        let mut bytes = Vec::new();
        let mut sink = OutputSink::new(
            &mut bytes,
            OutputMode::Json,
            false,
            OutputOptions::default(),
        );
        sink.emit(Item::new(Value::Data(json!(1)), Origin::default()))
            .unwrap();
        sink.abandon();
        sink.finish().unwrap();
        drop(sink);
        assert!(
            bytes.is_empty(),
            "a failed run must not emit a partial array"
        );
    }

    #[test]
    fn output_uses_lf_only() {
        let mut bytes = Vec::new();
        let mut sink = OutputSink::new(
            &mut bytes,
            OutputMode::Text,
            false,
            OutputOptions::default(),
        );
        sink.emit(Item::new(
            Value::Text("a\r\nb".to_owned()),
            Origin::default(),
        ))
        .unwrap();
        sink.finish().unwrap();
        drop(sink);
        // The content keeps its CR, but the record terminator is a single LF.
        assert_eq!(bytes, b"a\r\nb\n");
    }

    #[test]
    fn csv_header_comes_from_the_first_record_in_key_order() {
        let (bytes, clean) = run(
            OutputMode::Csv,
            &[],
            &[
                json!({"b": 1, "a": "x"}),
                json!({"a": true, "b": null}),
                json!({"b": "with, comma and \"quote\"", "a": ""}),
            ],
        );
        assert!(clean);
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "a,b\nx,1\ntrue,\n,\"with, comma and \"\"quote\"\"\"\n"
        );
    }

    #[test]
    fn csv_cells_follow_the_stated_rules() {
        let record = serde_json::from_str(
            r#"{"text":"plain","big":123456789012345678901234567890,"float":1.5,"yes":true,"nothing":null,"list":[1,"a,b"],"object":{"k":"v"},"line":"a\nb"}"#,
        )
        .unwrap();
        let (bytes, clean) = run(OutputMode::Csv, &[], &[record]);
        assert!(clean);
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            concat!(
                "big,float,line,list,nothing,object,text,yes\n",
                "123456789012345678901234567890,1.5,\"a\nb\",",
                "\"[1,\"\"a,b\"\"]\",,\"{\"\"k\"\":\"\"v\"\"}\",plain,true\n"
            )
        );
    }

    #[test]
    fn header_cells_are_quoted_like_any_other() {
        let (bytes, clean) = run(OutputMode::Csv, &[], &[json!({"a,b": 1, "say \"hi\"": 2})]);
        assert!(clean);
        assert_eq!(bytes, b"\"a,b\",\"say \"\"hi\"\"\"\n1,2\n");
    }

    #[test]
    fn tsv_uses_a_tab_and_quotes_only_when_needed() {
        let (bytes, clean) = run(
            OutputMode::Tsv,
            &[],
            &[json!({"a": "x,y", "b": "tab\there", "c": "plain"})],
        );
        assert!(clean);
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "a\tb\tc\nx,y\t\"tab\there\"\tplain\n"
        );
    }

    #[test]
    fn a_key_outside_the_header_stops_the_run() {
        let mut bytes = Vec::new();
        let mut sink =
            OutputSink::new(&mut bytes, OutputMode::Csv, false, OutputOptions::default());
        sink.emit(Item::new(
            Value::Data(json!({"a": 1})),
            Origin::new(None, 1),
        ))
        .unwrap();
        let error = sink
            .emit(Item::new(
                Value::Data(json!({"a": 1, "z": 2})),
                Origin::new(None, 2),
            ))
            .unwrap_err();
        assert!(error.is_fatal());
        assert_eq!(error.code().as_str(), "eval");
        assert!(error.to_string().contains("stage `csv`"), "{error}");
        assert!(error.to_string().contains("`z`"), "{error}");
        assert!(error.to_string().contains("--csv-columns"), "{error}");
        // The header and the good row are already out; nothing after them.
        drop(sink);
        assert_eq!(bytes, b"a\n1\n");
    }

    #[test]
    fn a_missing_key_leaves_the_cell_empty() {
        let (bytes, clean) = run(
            OutputMode::Csv,
            &[],
            &[json!({"a": 1, "b": 2}), json!({"a": 3}), json!({"b": 4})],
        );
        assert!(clean);
        assert_eq!(bytes, b"a,b\n1,2\n3,\n,4\n");
    }

    #[test]
    fn csv_columns_fix_order_and_projection() {
        let (bytes, clean) = run(
            OutputMode::Csv,
            &["b", "a"],
            &[
                json!({"a": 1, "b": 2, "c": 3}),
                json!({"c": 9}),
                json!({"b": "x,y", "a,b": "quoted header"}),
            ],
        );
        assert!(clean);
        assert_eq!(bytes, b"b,a\n2,1\n,\n\"x,y\",\n");
    }

    #[test]
    fn csv_columns_alone_give_a_header_only_table() {
        let (bytes, clean) = run(OutputMode::Csv, &["id", "name"], &[]);
        assert!(clean);
        assert_eq!(bytes, b"id,name\n");

        // Without --csv-columns there is nothing to derive a header from.
        let (bytes, clean) = run(OutputMode::Csv, &[], &[]);
        assert!(clean);
        assert!(bytes.is_empty());
    }

    #[test]
    fn only_objects_become_rows() {
        for (value, kind) in [
            (json!([1, 2]), "an array"),
            (json!("text"), "a string"),
            (json!(7), "a number"),
            (json!(true), "a boolean"),
            (json!(null), "null"),
        ] {
            let (bytes, clean) = run(OutputMode::Csv, &[], &[value]);
            assert!(!clean, "{kind} must not become a row");
            assert!(bytes.is_empty(), "{kind}: no header without a valid row");
        }
    }

    #[test]
    fn a_text_value_is_not_an_object_either() {
        let mut bytes = Vec::new();
        let mut sink =
            OutputSink::new(&mut bytes, OutputMode::Csv, false, OutputOptions::default());
        let error = sink
            .emit(Item::new(Value::Text("abc".to_owned()), Origin::default()))
            .unwrap_err();
        assert!(error.is_fatal());
        assert!(error.to_string().contains("got a string"), "{error}");
        drop(sink);
        assert!(bytes.is_empty());
    }
}
