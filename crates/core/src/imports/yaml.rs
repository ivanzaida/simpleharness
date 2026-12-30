use std::collections::HashMap;

use saphyr_parser::{Event, Parser, ScalarStyle, Tag};
use serde_json::{Map, Value as Json};

/// A few lines with aliases of aliases could fill the memory.
const MOST_NODES: usize = 200_000;
const VARIABLE: &str = "process.env.";

enum Open {
  List(usize, Vec<Json>),
  Pairs(usize, Map<String, Json>, Option<String>),
}

/// The first document, with each plain value as the text that stands there. `!!js process.env.NAME` becomes `${NAME}`, and any
/// other expression of JavaScript an object, for nobody runs it.
pub(super) fn read(text: &str) -> Option<Json> {
  let (mut open, mut named, mut nodes) = (Vec::<Open>::new(), HashMap::<usize, Json>::new(), 0);
  let mut parser = Parser::new_from_str(text);
  while let Some(event) = parser.next_event() {
    let (anchor, value) = match event.ok()?.0 {
      Event::Scalar(text, style, anchor, tag) => (anchor, scalar(&text, style, tag.as_deref())),
      Event::Alias(anchor) => (0, named.get(&anchor)?.clone()),
      Event::SequenceStart(anchor, _) => {
        open.push(Open::List(anchor, Vec::new()));
        continue;
      }
      Event::MappingStart(anchor, _) => {
        open.push(Open::Pairs(anchor, Map::new(), None));
        continue;
      }
      Event::SequenceEnd | Event::MappingEnd => match open.pop()? {
        Open::List(anchor, list) => (anchor, Json::Array(list)),
        Open::Pairs(anchor, pairs, _) => (anchor, Json::Object(pairs)),
      },
      // Of an empty file.
      Event::StreamEnd | Event::DocumentEnd => return Some(Json::Null),
      Event::Nothing | Event::StreamStart | Event::DocumentStart(_) => continue,
    };
    nodes += size(&value);
    if nodes > MOST_NODES {
      return None;
    }
    if anchor > 0 {
      named.insert(anchor, value.clone());
    }
    match open.last_mut() {
      None => return Some(value),
      Some(Open::List(_, list)) => list.push(value),
      Some(Open::Pairs(_, pairs, name)) => match name.take() {
        Some(name) => drop(pairs.insert(name, value)),
        None => *name = Some(value.as_str()?.to_owned()),
      },
    }
  }
  Some(Json::Null)
}

fn scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> Json {
  let own = tag.filter(|tag| !tag.is_yaml_core_schema() || tag.suffix == "js");
  if own.is_some() {
    let name = text.trim().strip_prefix(VARIABLE);
    let is_name =
      |name: &&str| !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
    return match name.filter(is_name) {
      Some(name) => format!("${{{name}}}").into(),
      None => Map::from_iter([("expression".to_owned(), Json::Null)]).into(),
    };
  }
  match (style, text) {
    (ScalarStyle::Plain, "" | "~" | "null" | "Null" | "NULL") => Json::Null,
    _ => text.into(),
  }
}

fn size(value: &Json) -> usize {
  match value {
    Json::Array(list) => 1 + list.iter().map(size).sum::<usize>(),
    Json::Object(pairs) => 1 + pairs.values().map(size).sum::<usize>(),
    _ => 1,
  }
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn yaml_is_read_as_it_is_written() {
    let text = "
- id: a
  key: !!js process.env.KEY
  run: !!js run()
  port: 0123
  no: ~
  text: 'null'
  list: &list [x, \"y z\"]
  again: *list
  long: |
    one
    two
";
    let expected = json!([{
      "id": "a",
      "key": "${KEY}",
      "run": {"expression": null},
      "port": "0123",
      "no": null,
      "text": "null",
      "list": ["x", "y z"],
      "again": ["x", "y z"],
      "long": "one\ntwo\n",
    }]);
    assert_eq!(read(text), Some(expected));
    assert_eq!(read(""), Some(Json::Null));
    assert_eq!(read("# Nothing yet.\n"), Some(Json::Null));
    assert_eq!(read("a: [1, 2"), None);
  }

  #[test]
  fn yaml_does_not_fill_the_memory_with_aliases() {
    let mut text = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
    for step in 1..12 {
      let last = vec![format!("*a{}", step - 1); 10].join(", ");
      text += &format!("a{step}: &a{step} [{last}]\n");
    }
    assert_eq!(read(&text), None);
  }
}
