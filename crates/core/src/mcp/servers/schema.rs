//! What a model API takes as the description of a tool's arguments.
//!
//! One tool that it does not take costs the whole request, so every chat of the person. The Claude API is the strictest:
//!
//! - A name in `properties` matches `^[a-zA-Z0-9_.-]{1,64}$`.
//! - At the top there is no `oneOf`, `anyOf` or `allOf`.
//! - The schema is valid by JSON Schema 2020-12.
//!
//! Its documentation (December 2026) has only the rule for the names of tools, `^[a-zA-Z0-9_-]{1,128}$`. The others are from
//! its refusals, as people report them for Claude Code: issues 92648, 4886 and 586.

use serde_json::{Map, Value};

const LONGEST_ARGUMENT: usize = 64;
const TYPES: [&str; 7] = ["array", "boolean", "integer", "null", "number", "object", "string"];

/// Whether every model API takes this. `type` and `properties` may be missing at the top, for
/// [`Tool::definition`](crate::tools::tool::Tool::definition) puts them there.
pub fn is_taken(schema: &Map<String, Value>) -> bool {
  schema.iter().all(|(word, value)| match word.as_str() {
    "oneOf" | "anyOf" | "allOf" => false,
    "type" => true,
    "properties" if !value.is_object() => true,
    word => is_right(word, value),
  })
}

fn is_schema(schema: &Value) -> bool {
  match schema {
    Value::Object(words) => words.iter().all(|(word, value)| is_right(word, value)),
    other => other.is_boolean(),
  }
}

/// Whether a word of the language has a value of the right kind. One that the language does not know may have any.
fn is_right(word: &str, value: &Value) -> bool {
  match word {
    "properties" => named(value, is_argument),
    "patternProperties" | "$defs" | "definitions" | "dependentSchemas" => named(value, |_| true),
    "items"
    | "contains"
    | "additionalProperties"
    | "propertyNames"
    | "unevaluatedItems"
    | "unevaluatedProperties"
    | "not"
    | "if"
    | "then"
    | "else" => is_schema(value),
    "prefixItems" | "oneOf" | "anyOf" | "allOf" => each(value, is_schema) && *value != Value::Array(Vec::new()),
    "type" => is_type(value) || each(value, is_type),
    "required" => each(value, Value::is_string),
    "enum" => value.is_array(),
    "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" | "multipleOf" => value.is_number(),
    "minLength" | "maxLength" | "minItems" | "maxItems" | "minContains" | "maxContains" | "minProperties"
    | "maxProperties" => value
      .as_f64()
      .is_some_and(|number| number >= 0.0 && number.fract() == 0.0),
    "uniqueItems" | "deprecated" | "readOnly" | "writeOnly" => value.is_boolean(),
    "title" | "description" | "pattern" | "format" | "$ref" | "$id" | "$schema" | "$anchor" | "$comment" => {
      value.is_string()
    }
    _ => true,
  }
}

fn named(schemas: &Value, is_name: impl Fn(&str) -> bool) -> bool {
  let schemas = schemas.as_object();
  schemas.is_some_and(|schemas| schemas.iter().all(|(name, schema)| is_name(name) && is_schema(schema)))
}

fn each(values: &Value, is_right: impl Fn(&Value) -> bool) -> bool {
  values.as_array().is_some_and(|values| values.iter().all(is_right))
}

fn is_type(value: &Value) -> bool {
  value.as_str().is_some_and(|name| TYPES.contains(&name))
}

fn is_argument(name: &str) -> bool {
  let is_letter = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
  (1..=LONGEST_ARGUMENT).contains(&name.len()) && name.chars().all(is_letter)
}

#[cfg(test)]
mod tests {
  use serde_json::{Value, json};

  use super::is_taken;

  fn taken(schema: Value) -> bool {
    is_taken(schema.as_object().unwrap())
  }

  #[test]
  fn servers_have_arguments_that_all_apis_take() {
    for schema in [
      json!({}),
      json!({"properties": null}),
      json!({"$schema": "http://json-schema.org/draft-07/schema#", "type": "object", "properties": {
        "a.b-c_1": {"type": ["string", "null"], "maxLength": 4000, "pattern": "^\\$"},
        "x".repeat(64): {"items": {"$ref": "#/$defs/$item"}, "minItems": 1.0, "default": ["$x"]},
        // The words of the language are also good names, and names in data are no arguments.
        "properties": {"$comment": "a list", "enum": ["$a", 1], "examples": [{"properties": {"$x": 1}}]},
        "either": {"anyOf": [{"type": "integer", "exclusiveMinimum": 0}, true]},
      }, "required": ["properties"], "$defs": {"$item": {"additionalProperties": false}}, "x-mine": 1}),
    ] {
      assert!(taken(schema.clone()), "{schema}");
    }

    let names = ["$filter", "filter[equals]", "a b", "", "\u{fc}ber", &"x".repeat(65)];
    for name in names {
      let argument = json!({"properties": {name: {}}});
      for schema in [
        argument.clone(),
        json!({"properties": {"a": argument}}),
        json!({"properties": {"a": {"items": argument}}}),
        json!({"properties": {"a": {"oneOf": [{}, argument]}}}),
        json!({"properties": {"properties": argument}}),
        json!({"$defs": {"a": argument}}),
      ] {
        assert!(!taken(schema.clone()), "{schema}");
      }
    }
  }

  #[test]
  fn servers_may_describe_arguments_in_a_way_that_no_api_takes() {
    for word in ["oneOf", "anyOf", "allOf"] {
      assert!(!taken(
        json!({"type": "object", word: [{"required": ["a"]}, {"required": ["b"]}]})
      ));
    }
    for argument in [
      json!("string"),
      json!({"type": "any"}),
      json!({"type": "string", "required": true}),
      json!({"type": "number", "minimum": 0, "exclusiveMinimum": true}),
      json!({"type": "array", "items": [{"type": "string"}, {"type": "string"}]}),
      json!({"anyOf": []}),
      json!({"maxLength": -1}),
      json!({"description": ["a", "b"]}),
    ] {
      let schema = json!({"properties": {"a": argument}});
      assert!(!taken(schema.clone()), "{schema}");
    }
  }
}
