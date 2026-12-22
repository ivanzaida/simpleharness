//! What a model API takes as the description of a tool's arguments.
//!
//! One tool that it does not take costs the whole request, so every chat of the person. These rules are known, and other APIs
//! may have more:
//!
//! - Claude: a name in `properties` matches `^[a-zA-Z0-9_.-]{1,64}$`. At the top there is no `oneOf`, `anyOf` or `allOf`. The
//!   schema is valid by JSON Schema 2020-12.
//! - OpenAI: an array says what its `items` are, also where it has `prefixItems`.
//!
//! Anthropic's documentation (December 2026) has only the rule for the names of tools, `^[a-zA-Z0-9_-]{1,128}$`. The others are
//! from refusals that people report: issues 92648, 4886 and 586 of Claude Code, issue 47576 of Zed, and the thread 1357778 in
//! OpenAI's forum.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

const LONGEST_ARGUMENT: usize = 64;
const TYPES: [&str; 7] = ["array", "boolean", "integer", "null", "number", "object", "string"];

/// The words of the language that hold schemas: one, several, or several with names.
const ONE: [&str; 11] = [
  "items",
  "contains",
  "additionalProperties",
  "propertyNames",
  "unevaluatedItems",
  "unevaluatedProperties",
  "contentSchema",
  "not",
  "if",
  "then",
  "else",
];
const SEVERAL: [&str; 4] = ["prefixItems", "oneOf", "anyOf", "allOf"];
const NAMED: [&str; 5] = [
  "properties",
  "patternProperties",
  "$defs",
  "definitions",
  "dependentSchemas",
];

/// Adds what a server may leave out and an API insists on. It says nothing that was not meant before.
pub fn complete(schema: &mut Map<String, Value>) {
  schema.insert("type".into(), "object".into());
  if !schema.get("properties").is_some_and(Value::is_object) {
    schema.insert("properties".into(), json!({}));
  }
  complete_arrays(schema);
}

/// Items that may be anything. OpenAI takes `{}` for that where a tool is not `strict`, and ours are not: tried on Chat
/// Completions (Zed's issue 47576), on Responses (promptise.com, October 2026) and by Codex (pull request 16886 of oh-my-pi).
/// Of a try beside `prefixItems` nothing is known, so there it is not added.
fn complete_arrays(schema: &mut Map<String, Value>) {
  for (word, value) in schema.iter_mut() {
    let word = word.as_str();
    let schemas: Vec<_> = match value {
      value if ONE.contains(&word) => vec![value],
      Value::Array(schemas) if SEVERAL.contains(&word) => schemas.iter_mut().collect(),
      Value::Object(schemas) if NAMED.contains(&word) => schemas.values_mut().collect(),
      _ => continue,
    };
    schemas
      .into_iter()
      .filter_map(Value::as_object_mut)
      .for_each(complete_arrays);
  }
  let says_nothing = matches!(schema.get("items"), None | Some(Value::Bool(true)));
  if is_array(schema) && says_nothing && !schema.contains_key("prefixItems") {
    schema.insert("items".into(), json!({}));
  }
}

/// Whether a schema that is [`complete`] keeps to all of these rules.
pub fn is_taken(schema: &Map<String, Value>) -> bool {
  let is_plain = !["oneOf", "anyOf", "allOf"]
    .iter()
    .any(|word| schema.contains_key(*word));
  is_plain && is_right(schema)
}

fn is_right(schema: &Map<String, Value>) -> bool {
  let has_items = !is_array(schema) || schema.get("items").is_some_and(Value::is_object);
  has_items && schema.iter().all(|(word, value)| is_right_word(word, value))
}

fn is_schema(value: &Value) -> bool {
  value.is_boolean() || value.as_object().is_some_and(is_right)
}

/// Whether a word of the language has a value of the right kind. One that the language does not know may have any.
fn is_right_word(word: &str, value: &Value) -> bool {
  match word {
    "properties" => named(value, |name, schema| is_argument(name) && is_schema(schema)),
    word if NAMED.contains(&word) => named(value, |_, schema| is_schema(schema)),
    word if ONE.contains(&word) => is_schema(value),
    word if SEVERAL.contains(&word) => each(value, is_schema) && !is_empty(value),
    "type" => is_type(value) || each(value, is_type) && are_different(value) && !is_empty(value),
    "required" => are_names(value),
    "dependentRequired" => named(value, |_, names| are_names(names)),
    "dependencies" => named(value, |_, value| is_schema(value) || are_names(value)),
    "enum" | "examples" => value.is_array(),
    "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" => value.is_number(),
    "multipleOf" => value.as_f64().is_some_and(|number| number > 0.0),
    "minLength" | "maxLength" | "minItems" | "maxItems" | "minContains" | "maxContains" | "minProperties"
    | "maxProperties" => value
      .as_f64()
      .is_some_and(|number| number >= 0.0 && number.fract() == 0.0),
    "uniqueItems" | "deprecated" | "readOnly" | "writeOnly" => value.is_boolean(),
    "$vocabulary" => named(value, |_, is_needed| is_needed.is_boolean()),
    // An older draft puts an anchor in there.
    "$id" => value
      .as_str()
      .is_some_and(|id| !id.strip_suffix('#').unwrap_or(id).contains('#')),
    "$anchor" | "$dynamicAnchor" => value.as_str().is_some_and(is_anchor),
    "title" | "description" | "pattern" | "format" | "contentEncoding" | "contentMediaType" | "$ref"
    | "$dynamicRef" | "$schema" | "$comment" => value.is_string(),
    _ => true,
  }
}

fn is_array(schema: &Map<String, Value>) -> bool {
  match schema.get("type") {
    Some(Value::Array(types)) => types.iter().any(|name| name == "array"),
    Some(name) => name == "array",
    None => false,
  }
}

fn named(values: &Value, is_right: impl Fn(&str, &Value) -> bool) -> bool {
  let values = values.as_object();
  values.is_some_and(|values| values.iter().all(|(name, value)| is_right(name, value)))
}

fn each(values: &Value, is_right: impl Fn(&Value) -> bool) -> bool {
  values.as_array().is_some_and(|values| values.iter().all(is_right))
}

fn is_empty(values: &Value) -> bool {
  values.as_array().is_some_and(Vec::is_empty)
}

fn is_type(value: &Value) -> bool {
  value.as_str().is_some_and(|name| TYPES.contains(&name))
}

fn are_names(values: &Value) -> bool {
  each(values, Value::is_string) && are_different(values)
}

fn are_different(names: &Value) -> bool {
  let mut known = HashSet::new();
  each_name(names).all(|name| known.insert(name))
}

fn each_name(names: &Value) -> impl Iterator<Item = &str> {
  names.as_array().into_iter().flatten().filter_map(Value::as_str)
}

fn is_anchor(name: &str) -> bool {
  let is_letter = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
  name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(is_letter)
}

fn is_argument(name: &str) -> bool {
  let is_letter = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
  (1..=LONGEST_ARGUMENT).contains(&name.len()) && name.chars().all(is_letter)
}

#[cfg(test)]
mod tests {
  use serde_json::{Map, Value, json};

  use super::{complete, is_taken};

  /// As it is told.
  fn completed(schema: &Value) -> Map<String, Value> {
    let mut schema = schema.as_object().unwrap().clone();
    complete(&mut schema);
    schema
  }

  fn taken(schema: &Value) -> bool {
    is_taken(&completed(schema))
  }

  #[test]
  fn servers_have_arguments_that_the_apis_take() {
    for schema in [
      json!({}),
      json!({"properties": null}),
      json!({"$schema": "http://json-schema.org/draft-07/schema#", "$id": "a://b#", "type": "object", "properties": {
        "a.b-c_1": {"type": ["string", "null"], "maxLength": 4000, "pattern": "^\\$", "multipleOf": 0.5},
        "x".repeat(64): {"items": {"$ref": "#/$defs/$item"}, "minItems": 1.0, "default": ["$x"]},
        // The words of the language are also good names, and names in data are no arguments.
        "properties": {"$comment": "a list", "enum": ["$a", 1], "examples": [{"properties": {"$x": 1}}]},
        "either": {"anyOf": [{"type": "integer", "exclusiveMinimum": 0}, true]},
        "pair": {"type": "array", "prefixItems": [{"type": "string"}], "items": {"type": "number"}},
      }, "required": ["properties", "pair"], "dependentRequired": {"pair": ["either"]}, "x-mine": 1,
        "dependencies": {"pair": ["either"], "either": {"required": ["pair"]}},
        "$defs": {"$item": {"additionalProperties": false, "$anchor": "_a"}}}),
    ] {
      assert!(taken(&schema), "{schema}");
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
        assert!(!taken(&schema), "{schema}");
      }
    }
  }

  #[test]
  fn servers_may_describe_arguments_in_a_way_that_an_api_refuses() {
    for word in ["oneOf", "anyOf", "allOf"] {
      let either = json!({"type": "object", word: [{"required": ["a"]}, {"required": ["b"]}]});
      assert!(!taken(&either));
    }
    for argument in [
      json!("string"),
      json!({"type": "any"}),
      json!({"type": []}),
      json!({"type": ["string", "string"]}),
      json!({"type": "string", "required": true}),
      json!({"required": ["a", "b", "a"]}),
      json!({"dependentRequired": {"a": "b"}}),
      json!({"dependentRequired": {"a": ["b", "b"]}}),
      json!({"dependencies": {"a": "b"}}),
      json!({"type": "number", "minimum": 0, "exclusiveMinimum": true}),
      json!({"multipleOf": 0}),
      json!({"type": "array", "items": [{"type": "string"}, {"type": "string"}]}),
      json!({"anyOf": []}),
      json!({"maxLength": -1}),
      json!({"maxLength": 1.5}),
      json!({"description": ["a", "b"]}),
      json!({"examples": "a"}),
      json!({"contentSchema": "a"}),
      json!({"contentMediaType": 1}),
      json!({"$id": "#a"}),
      json!({"$anchor": "#a"}),
      json!({"$vocabulary": {"a://b": 1}}),
      // An array of which OpenAI wants to know more, and to add it is to say something else, or was never tried.
      json!({"type": "array", "prefixItems": [{"type": "string"}]}),
      json!({"type": ["null", "array"], "items": false}),
    ] {
      for schema in [
        json!({"properties": {"a": argument}}),
        json!({"properties": {"a": {"anyOf": [{"type": "null"}, {"not": argument}]}}}),
      ] {
        assert!(!taken(&schema), "{schema}");
      }
    }
  }

  #[test]
  fn servers_may_leave_out_what_the_items_of_an_array_are() {
    let schema = |list: Value, either: Value| {
      json!({"type": "object", "properties": {
        "list": list,
        "either": {"anyOf": [{"type": "string"}, either]},
        "nested": {"type": "array", "items": list},
        "kept": {"type": "array", "items": {"type": "string"}, "default": {"type": "array"}},
        "type": {"type": "string", "enum": ["array"]},
      }, "$defs": {"a": {"additionalProperties": list}}})
    };
    let told = completed(&schema(
      json!({"type": "array"}),
      json!({"type": ["array", "null"], "items": true}),
    ));
    let expected = schema(
      json!({"type": "array", "items": {}}),
      json!({"type": ["array", "null"], "items": {}}),
    );
    assert_eq!(Value::from(told.clone()), expected);
    assert!(is_taken(&told));
    // Without it, it would be refused at any depth.
    for place in [
      "/properties/list",
      "/properties/either/anyOf/1",
      "/properties/nested/items",
      "/$defs/a/additionalProperties",
    ] {
      let mut without = expected.clone();
      without
        .pointer_mut(place)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("items");
      assert!(!is_taken(without.as_object().unwrap()), "{place}");
    }
  }
}
