use std::collections::HashMap;

use saphyr_parser::{Event, Parser, ScalarStyle, Tag};
use serde_json::{Map, Value as Json};

/// In bytes, for all files together: a few lines with aliases of aliases could fill the memory.
pub(super) const ROOM: usize = 32 * 1024 * 1024;
const NODE: usize = 64;
/// What is nested deeper would take the whole stack when it is dropped.
const DEEPEST: usize = 100;
const VARIABLE: &str = "process.env.";

enum Open {
  List(Vec<Json>),
  Pairs(Map<String, Json>, Option<String>),
}

struct Level {
  anchor: usize,
  size: usize,
  open: Open,
}

fn takes(room: &mut usize, size: usize) -> Option<()> {
  *room = room.checked_sub(size)?;
  Some(())
}

/// The first document, with each plain value as the text that stands there. `!!js process.env.NAME` becomes `${NAME}`, and any
/// other expression of JavaScript an object, for nobody runs it.
pub(super) fn read(text: &str, room: &mut usize) -> Option<Json> {
  let (mut levels, mut named) = (Vec::<Level>::new(), HashMap::<usize, (Json, usize)>::new());
  let mut parser = Parser::new_from_str(text);
  while let Some(event) = parser.next_event() {
    let (anchor, size, value) = match event.ok()?.0 {
      Event::Scalar(text, style, anchor, tag) => {
        let size = NODE + text.len();
        takes(room, size)?;
        (anchor, size, scalar(&text, style, tag.as_deref()))
      }
      Event::Alias(anchor) => {
        let (value, size) = named.get(&anchor)?;
        takes(room, *size)?;
        (0, *size, value.clone())
      }
      Event::SequenceStart(anchor, _) => {
        levels.push(Level::new(anchor, Open::List(Vec::new()), levels.len(), room)?);
        continue;
      }
      Event::MappingStart(anchor, _) => {
        levels.push(Level::new(anchor, Open::Pairs(Map::new(), None), levels.len(), room)?);
        continue;
      }
      Event::SequenceEnd | Event::MappingEnd => {
        let Level { anchor, size, open } = levels.pop()?;
        match open {
          Open::List(list) => (anchor, size, Json::Array(list)),
          Open::Pairs(pairs, _) => (anchor, size, Json::Object(pairs)),
        }
      }
      // Of an empty file.
      Event::StreamEnd | Event::DocumentEnd => return Some(Json::Null),
      Event::Nothing | Event::StreamStart | Event::DocumentStart(_) => continue,
    };
    if anchor > 0 {
      takes(room, size)?;
      named.insert(anchor, (value.clone(), size));
    }
    let Some(level) = levels.last_mut() else {
      return Some(value);
    };
    level.size += size;
    match &mut level.open {
      Open::List(list) => list.push(value),
      Open::Pairs(pairs, name) => match name.take() {
        Some(name) => drop(pairs.insert(name, value)),
        None => *name = Some(value.as_str()?.to_owned()),
      },
    }
  }
  Some(Json::Null)
}

impl Level {
  fn new(anchor: usize, open: Open, deep: usize, room: &mut usize) -> Option<Self> {
    takes(room, NODE)?;
    (deep < DEEPEST).then_some(Self {
      anchor,
      size: NODE,
      open,
    })
  }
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

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  fn read(text: &str) -> Option<Json> {
    super::read(text, &mut ROOM.clone())
  }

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

  #[test]
  fn yaml_does_not_fill_the_memory_with_one_long_text() {
    let long = "x".repeat(1024 * 1024);
    let many = |aliases: usize| format!("a: &a {long}\nb: [{}]\n", vec!["*a"; aliases].join(", "));
    assert!(read(&many(10)).is_some());
    assert_eq!(read(&many(40)), None);
    let mut room = ROOM;
    let of_one: Vec<bool> = (0..4).map(|_| super::read(&many(10), &mut room).is_some()).collect();
    assert_eq!(of_one, [true, true, false, false], "all files share the room");
  }

  #[test]
  fn yaml_is_not_read_deeper_than_the_stack_goes() {
    let nested = |deep: usize| format!("{}x", "- ".repeat(deep));
    assert!(read(&nested(50)).is_some());
    assert_eq!(read(&nested(100_000)), None);
  }
}
