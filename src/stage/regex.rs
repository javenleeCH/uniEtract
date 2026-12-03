use regex::Regex;
use serde_json::{Map, Value as JsonValue};

use crate::error::AppError;
use crate::model::Value;
use crate::types::TypeSet;

pub struct RegexStage {
    regex: Regex,
}

impl RegexStage {
    pub fn compile(source: &str) -> Result<Self, AppError> {
        let regex = Regex::new(source)
            .map_err(|error| AppError::Query(format!("invalid regular expression: {error}")))?;
        Ok(Self { regex })
    }

    /// True when the pattern has at least one capture group. Only then is each
    /// match emitted as a Data object; without one the whole match is Text.
    fn captures(&self) -> bool {
        self.regex.captures_len() > 1
    }

    /// Upper bound on what this stage may produce. Which of the two kinds it is
    /// follows from the pattern alone, so a stage that needs the other kind is
    /// rejected while the pipeline is compiled, before any input is read.
    pub fn output_types(&self) -> TypeSet {
        if self.captures() {
            TypeSet::DATA
        } else {
            TypeSet::TEXT
        }
    }

    pub fn evaluate(&self, value: Value<'_>) -> Result<Vec<Value<'static>>, String> {
        let Value::Text(text) = value else {
            return Err(format!(
                "re accepts text only, got {}; use tostring() for the text form (objects and arrays become compact JSON), or jq(.field) to select a string",
                describe(&value)
            ));
        };
        if !self.captures() {
            return Ok(self
                .regex
                .find_iter(&text)
                .map(|found| Value::Text(found.as_str().to_owned()))
                .collect());
        }

        let mut output = Vec::new();
        for captures in self.regex.captures_iter(&text) {
            let mut object = Map::new();
            for index in 0..self.regex.captures_len() {
                object.insert(index.to_string(), capture_json(captures.get(index)));
            }
            for name in self.regex.capture_names().flatten() {
                object.insert(name.to_owned(), capture_json(captures.name(name)));
            }
            output.push(Value::Data(JsonValue::Object(object)));
        }
        Ok(output)
    }
}

fn capture_json(capture: Option<regex::Match<'_>>) -> JsonValue {
    capture
        .map(|value| JsonValue::String(value.as_str().to_owned()))
        .unwrap_or(JsonValue::Null)
}

/// What a non-text item is, for the diagnostic of a stage that needs text.
/// The wording names the kind the pipeline actually carried, because "use
/// tostring()" means different things for an object and for a number.
fn describe(value: &Value<'_>) -> &'static str {
    match value {
        Value::Data(JsonValue::Object(_)) => "a Data object",
        Value::Data(JsonValue::Array(_)) => "a Data array",
        Value::Data(JsonValue::String(_)) => "a Data string",
        Value::Data(JsonValue::Number(_)) => "a Data number",
        Value::Data(JsonValue::Bool(_)) => "a Data boolean",
        Value::Data(JsonValue::Null) => "Data null",
        Value::Text(_) => "Text",
        Value::Node(_) => "a Node",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn output_type_follows_the_capture_groups() {
        // The kind a match becomes is fixed by the pattern, which is what lets
        // the compiler reject `re(r"(?<x>a)") | re(r"b")` before reading input.
        assert_eq!(
            RegexStage::compile(r"[a-z]+").unwrap().output_types(),
            TypeSet::TEXT
        );
        assert_eq!(
            RegexStage::compile(r"(?<word>[a-z]+)")
                .unwrap()
                .output_types(),
            TypeSet::DATA
        );
    }

    #[test]
    fn names_the_kind_it_refused() {
        let stage = RegexStage::compile(r"a").unwrap();
        let error = stage.evaluate(Value::Data(json!({"0": "a"}))).unwrap_err();
        assert!(error.contains("got a Data object"), "{error}");
        // `tostring()` on an object gives its JSON text, not a matched string;
        // the diagnostic says so instead of leaving that to be discovered.
        assert!(error.contains("compact JSON"), "{error}");
        assert!(error.contains("jq(.field)"), "{error}");
        assert_eq!(describe(&Value::Data(json!(null))), "Data null");
    }

    #[test]
    fn emits_numeric_and_named_captures() {
        let stage = RegexStage::compile(r"(?<word>[a-z]+)(?:-(\d+))?").unwrap();
        let values = stage
            .evaluate(Value::Text("abc-12 xyz".to_owned()))
            .unwrap();
        assert_eq!(
            values,
            vec![
                Value::Data(json!({"0":"abc-12","1":"abc","2":"12","word":"abc"})),
                Value::Data(json!({"0":"xyz","1":"xyz","2":null,"word":"xyz"})),
            ]
        );
    }
}
