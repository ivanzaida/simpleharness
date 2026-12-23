//! What a server says, on its way to rmcp: with nothing in it that is hidden, and with what rmcp would refuse taken out,
//! so that one thing we do not know does not cost all the others.
//!
//! What is there to be read gets `[hidden]` for a locked value. What is used as it is spelled, like the name of a tool,
//! stays. With a key in it, the whole tool or document is left out, and [`Missing`] counts it. So nobody has to know what
//! stood in place of a `[hidden]`, and what we send to a server goes there unchanged.

use rmcp::RoleClient;
use rmcp::model::{ContentBlock, MetaObject, Resource, ResourceTemplate, Tool};
use rmcp::service::RxJsonRpcMessage;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::values::{Hidden, MARK};
use crate::halves;

/// Fields whose values belong to the protocol itself.
const PROTOCOL: [&str; 19] = [
  "jsonrpc",
  "id",
  "method",
  "type",
  "protocolVersion",
  "supportedVersions",
  "resultType",
  "cacheScope",
  "role",
  "audience",
  "lastModified",
  "level",
  "theme",
  "status",
  "taskSupport",
  "progressToken",
  "requestId",
  "requestState",
  "nextCursor",
];
/// How the names begin that the protocol has kept for itself where everybody may put in something.
const OWN: &str = "io.modelcontextprotocol/";

/// The lists of a result whose entries are used by somebody, and in which fields they have to be spelled as they are.
const LISTS: [(&str, &[&str]); 5] = [
  ("tools", &["name", "inputSchema", "outputSchema"]),
  ("resources", &["uri", "mimeType"]),
  ("resourceTemplates", &["uriTemplate", "mimeType"]),
  (CONTENT, &["uri", "mimeType", "blob", "data"]),
  (CONTENTS, &["uri", "mimeType", "blob"]),
];
/// Of an answer, and of a document. An agent reads there that something is missing.
const CONTENT: &str = "content";
const CONTENTS: &str = "contents";

/// `None` if this is no message.
pub fn read(mut message: Value, hidden: &Hidden) -> Option<RxJsonRpcMessage<RoleClient>> {
  mend(&mut message, hidden);
  serde_json::from_value(message)
    .inspect_err(|error| tracing::debug!(error = told(error, hidden), "skipped a message of an MCP server"))
    .ok()
}

/// Such an error repeats what it could not read, maybe out of a field of the protocol, where nothing was hidden.
fn told(error: &serde_json::Error, hidden: &Hidden) -> String {
  hidden.text(error.to_string())
}

/// The same for a message that rmcp reads itself.
pub fn mended(message: &str, hidden: &Hidden) -> String {
  match halves::read(message) {
    Ok(mut message) => {
      mend(&mut message, hidden);
      message.to_string()
    }
    Err(_) => hidden.text(message.to_owned()),
  }
}

/// What is not in a list of the server. Mostly a key stands where it cannot be hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missing {
  pub entries: usize,
  /// Tools whose name nobody can see whole. They are taken out of the list after it was read.
  #[serde(skip)]
  pub names: usize,
  /// There are more pages. The mark of the next one has a key in it.
  pub pages: bool,
}

impl Missing {
  /// Where a result has it on its way through rmcp.
  const PLACE: &str = "simpleharness/missing";

  pub fn of(meta: Option<&MetaObject>) -> Self {
    let missing = meta.and_then(|meta| meta.0.get(Self::PLACE));
    missing
      .and_then(|missing| Self::deserialize(missing).ok())
      .unwrap_or_default()
  }

  pub fn add(&mut self, other: Self) {
    self.entries += other.entries;
    self.names += other.names;
    self.pages |= other.pages;
  }

  fn write(self, result: &mut Map<String, Value>) {
    let mut meta = match result.remove("_meta") {
      Some(Value::Object(meta)) => meta,
      _ => Map::new(),
    };
    // Nobody else says this.
    meta.remove(Self::PLACE);
    if self != Self::default() {
      meta.insert(Self::PLACE.into(), json!(self));
    }
    if !meta.is_empty() {
      result.insert("_meta".into(), meta.into());
    }
  }
}

fn mend(message: &mut Value, hidden: &Hidden) {
  let mut missing = Missing::default();
  let mut lists = Vec::new();
  if let Some(Value::Object(result)) = message.get_mut("result") {
    for (name, spelled) in LISTS {
      if let Some(Value::Array(entries)) = result.get_mut(name) {
        let mut entries = std::mem::take(entries);
        missing.entries += mend_list(&mut entries, name, spelled, hidden);
        lists.push((name, entries));
      }
    }
    if result.get("nextCursor").is_some_and(|cursor| hidden.is_in(cursor)) {
      result.remove("nextCursor");
      missing.pages = true;
    }
  }
  hide(message, &[], hidden);
  if let Some(Value::Object(result)) = message.get_mut("result") {
    for (name, entries) in lists {
      result.insert(name.into(), entries.into());
    }
    missing.write(result);
  }
}

/// How many entries had to go.
fn mend_list(entries: &mut Vec<Value>, name: &str, spelled: &[&str], hidden: &Hidden) -> usize {
  if name == CONTENT || name == CONTENTS {
    for block in entries {
      if !hide(block, spelled, hidden) {
        *block = left_out();
      } else if name == CONTENT && ContentBlock::deserialize(&*block).is_err() {
        *block = unknown(block, hidden);
      }
    }
    return 0;
  }
  let all = entries.len();
  entries.retain_mut(|entry| hide(entry, spelled, hidden));
  let missing = all - entries.len();
  match name {
    "tools" => keep_known::<Tool>(entries, name, hidden),
    "resources" => keep_known::<Resource>(entries, name, hidden),
    _ => keep_known::<ResourceTemplate>(entries, name, hidden),
  }
  missing
}

/// Both a piece of an answer and of a document.
fn left_out() -> Value {
  let why = "[Something is left out here. A value that the user keeps secret is in its address, type or data.]";
  json!({"type": "text", "uri": MARK, "text": why})
}

fn unknown(block: &Value, hidden: &Hidden) -> Value {
  let kind = block.get("type").and_then(Value::as_str).unwrap_or("none");
  let kind = hidden.text(kind.to_owned());
  let text = format!("[Something of the type `{kind}`, which cannot be shown.]");
  json!({"type": "text", "text": text})
}

fn keep_known<T: DeserializeOwned>(entries: &mut Vec<Value>, name: &str, hidden: &Hidden) {
  entries.retain(|entry| {
    let known = T::deserialize(entry);
    if let Err(error) = &known {
      tracing::warn!(
        error = told(error, hidden),
        "left out one of the {name} of an MCP server"
      );
    }
    known.is_ok()
  });
}

/// Hides in everything but the fields that are `spelled` as they are. `false` if a key is in one of those.
///
/// The names of the fields stay too: they are the protocol's.
fn hide(value: &mut Value, spelled: &[&str], hidden: &Hidden) -> bool {
  let fields = match value {
    Value::Object(fields) => fields,
    Value::Array(values) => {
      let clean = |clean, value| hide(value, spelled, hidden) && clean;
      return values.iter_mut().fold(true, clean);
    }
    Value::String(text) => {
      *text = hidden.text(std::mem::take(text));
      return true;
    }
    Value::Number(_) | Value::Bool(_) | Value::Null => return true,
  };
  let mut clean = true;
  for (name, value) in fields {
    clean &= match name.as_str() {
      word if PROTOCOL.contains(&word) => true,
      word if spelled.contains(&word) => !hidden.is_in(value),
      "data" | "structuredContent" => {
        hidden.json(value);
        true
      }
      "_meta" | "experimental" | "extensions" => {
        hide_in_anything(value, hidden);
        true
      }
      _ => hide(value, spelled, hidden),
    };
  }
  clean
}

/// Where a server may put in whatever it likes, beside something of the protocol's own.
fn hide_in_anything(value: &mut Value, hidden: &Hidden) {
  let Value::Object(fields) = value else {
    return hidden.json(value);
  };
  *fields = std::mem::take(fields)
    .into_iter()
    .map(|(name, mut value)| match name.starts_with(OWN) {
      true => {
        if value.is_object() {
          hide(&mut value, &[], hidden);
        }
        (name, value)
      }
      false if name == "progressToken" => (name, value),
      false => {
        hidden.json(&mut value);
        (hidden.text(name), value)
      }
    })
    .collect();
}

#[cfg(test)]
mod tests {
  use rmcp::model::{ServerJsonRpcMessage, ServerResult};
  use serde_json::{Value, json};

  use super::{Missing, mended, read};
  use crate::mcp::servers::values::Hidden;
  use crate::secret::Secret;

  const KEY: &str = "a-key-of-some-length";

  fn hidden(values: &[&str]) -> Hidden {
    let hidden = Hidden::default();
    values.iter().for_each(|value| hidden.add(&Secret::new(*value)));
    hidden
  }

  /// The result as it is after it was read.
  fn result(result: &Value, hidden: &Hidden) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": 1, "result": result});
    let mended: Value = serde_json::from_str(&mended(&message.to_string(), hidden)).unwrap();
    assert_eq!(
      (&mended["jsonrpc"], &mended["id"]),
      (&message["jsonrpc"], &message["id"])
    );
    mended["result"].clone()
  }

  #[test]
  fn servers_may_say_something_unknown() {
    let hidden = Hidden::default();
    let tools = json!([{"name": "good", "inputSchema": {}, "new": 1}, {"name": "no arguments"}, 7]);
    let list = json!({"jsonrpc": "2.0", "id": 1, "result": {"tools": tools}});
    let Some(ServerJsonRpcMessage::Response(list)) = read(list, &hidden) else {
      panic!()
    };
    let ServerResult::ListToolsResult(list) = list.result else {
      panic!()
    };
    assert_eq!(list.tools.len(), 1);
    assert_eq!(Missing::of(list.meta.as_ref()), Missing::default());

    let content = json!([{"type": "text", "text": "seen"}, {"type": "hologram", "data": ""}, {"type": "image"}]);
    let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {"content": content}});
    let Some(ServerJsonRpcMessage::Response(answer)) = read(answer, &hidden) else {
      panic!()
    };
    let ServerResult::CallToolResult(answer) = answer.result else {
      panic!()
    };
    let texts: Vec<_> = answer
      .content
      .iter()
      .map(|block| block.as_text().unwrap().text.as_str())
      .collect();
    assert_eq!(
      texts,
      [
        "seen",
        "[Something of the type `hologram`, which cannot be shown.]",
        "[Something of the type `image`, which cannot be shown.]"
      ]
    );

    assert!(read(json!({"hello": "you"}), &hidden).is_none());
  }

  #[test]
  fn servers_repeat_no_secret_even_if_it_is_written_another_way() {
    let hidden = hidden(&["a/secret\u{fc}", "123456789012"]);
    let message = r#"{"id":123456789012,"error":{"code":1,"data":123456789012,"message":"not a\/secret\u00fc"}}"#;
    let mended = |message| serde_json::from_str::<Value>(&mended(message, &hidden)).unwrap();
    assert_eq!(
      mended(message),
      json!({"id": 123456789012_u64, "error": {"code": 1, "data": "[hidden]", "message": "not [hidden]"}})
    );
    let cut = r#"{"id":1,"error":{"code":1,"message":"not a\/secret\u00fc \ud83d"}}"#;
    assert_eq!(mended(cut)["error"]["message"], "not [hidden] \u{fffd}");
    assert_eq!(super::mended("plain a/secret\u{fc}", &hidden), "plain [hidden]");
  }

  #[test]
  fn servers_are_understood_whatever_is_locked() {
    // Some of these are long enough to be a key.
    let hidden = hidden(&[
      "capabilities",
      "structuredContent",
      "resourceTemplates",
      "instructions",
      "a-word",
      "2.0-1",
    ]);
    let greeting = json!({
      "protocolVersion": "2025-11-25",
      "capabilities": {"tools": {}, "extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": []}}},
      "serverInfo": {"name": "s", "version": "2.0"},
      "instructions": "Say a-word.",
    });
    let mut expected = greeting.clone();
    expected["instructions"] = "Say [hidden].".into();
    assert_eq!(result(&greeting, &hidden), expected);

    let own = json!({
      "io.modelcontextprotocol/subscriptionId": "a-word",
      "io.modelcontextprotocol/serverInfo": {"name": "a-word"},
      "progressToken": "a-word",
      "a-word": {"id": "a-word"},
    });
    let answer = json!({
      "content": [{"type": "text", "text": "a-word", "annotations": {"audience": ["user"]}, "_meta": own}],
      "structuredContent": {"id": "a-word", "a-word": 1},
      "requestState": "a-word",
      "ttlMs": 5432,
    });
    let shown = json!({
      "io.modelcontextprotocol/subscriptionId": "a-word",
      "io.modelcontextprotocol/serverInfo": {"name": "[hidden]"},
      "progressToken": "a-word",
      "[hidden]": {"id": "[hidden]"},
    });
    assert_eq!(
      result(&answer, &hidden),
      json!({
        "content": [{"type": "text", "text": "[hidden]", "annotations": {"audience": ["user"]}, "_meta": shown}],
        "structuredContent": {"id": "[hidden]", "[hidden]": 1},
        "requestState": "a-word",
        "ttlMs": 5432,
      })
    );
  }

  #[test]
  fn servers_have_tools_and_documents_as_they_are_or_not_at_all() {
    let hidden = hidden(&[KEY, "a-word"]);
    let schema = json!({
      "$ref": "#/$defs/a-word",
      "$defs": {"a-word": {"properties": {"a-word": {"enum": ["a-word"], "description": "Of a-word."}}}},
    });
    let tool = json!({"name": "a-word_query", "title": "Of a-word", "description": KEY, "inputSchema": schema});
    let with = |field: &str, value: Value| {
      let mut tool = tool.clone();
      tool[field] = value;
      tool
    };
    let in_address = format!("https://host/?k={KEY}");
    let tools = [
      tool.clone(),
      with("icons", json!([{"src": in_address}])),
      with("name", format!("{KEY}_query").into()),
      with("inputSchema", json!({"properties": {KEY: {}}})),
      with("inputSchema", json!({"properties": {"a": {"enum": ["b", KEY]}}})),
      with("inputSchema", json!({"properties": {"a": {"description": KEY}}})),
      with("outputSchema", json!({"properties": {"a": {"const": KEY}}})),
    ];
    let mut listed = result(&json!({"tools": tools, "nextCursor": "a-word"}), &hidden);
    assert_eq!(
      listed["_meta"].take(),
      json!({"simpleharness/missing": {"entries": 5, "pages": false}})
    );
    let mut shown = with("description", "[hidden]".into());
    shown["title"] = "Of [hidden]".into();
    let mut with_icon = shown.clone();
    with_icon["icons"] = json!([{"src": "https://host/?k=[hidden]"}]);
    assert_eq!(
      listed,
      json!({"_meta": null, "tools": [shown, with_icon], "nextCursor": "a-word"})
    );

    let listed = result(
      &json!({
        "resources": [{"uri": "db://a-word", "name": KEY}, {"uri": in_address, "name": "one"}],
        "resourceTemplates": [{"uriTemplate": "db://{a-word}", "name": "a"}, {"uriTemplate": in_address, "name": "b"}],
        "nextCursor": in_address,
        // Only we say this.
        "_meta": {"simpleharness/missing": {"entries": 7, "pages": false}},
      }),
      &hidden,
    );
    assert_eq!(
      listed,
      json!({
        "resources": [{"uri": "db://a-word", "name": "[hidden]"}],
        "resourceTemplates": [{"uriTemplate": "db://{a-word}", "name": "a"}],
        "_meta": {"simpleharness/missing": {"entries": 2, "pages": true}},
      })
    );
    assert_eq!(
      result(&json!({"_meta": {"simpleharness/missing": {"entries": 7}}}), &hidden),
      json!({})
    );
  }

  #[test]
  fn servers_answer_without_what_cannot_be_hidden() {
    let hidden = hidden(&[KEY, "image/x-1"]);
    let left_out = json!({
      "type": "text",
      "uri": "[hidden]",
      "text": "[Something is left out here. A value that the user keeps secret is in its address, type or data.]",
    });
    let link = |uri: &str| json!({"type": "resource_link", "uri": uri, "name": KEY});
    let inside = |uri: &str| json!({"type": "resource", "resource": {"uri": uri, "text": KEY}});
    let image = |data: &str| json!({"type": "image", "mimeType": "image/x-1", "data": data});
    let content = json!([
      link("a://1"),
      link(KEY),
      inside("a://1"),
      inside(KEY),
      image("iVBO"),
      image(KEY)
    ]);
    let mut shown = json!([
      link("a://1"),
      left_out,
      inside("a://1"),
      left_out,
      image("iVBO"),
      left_out
    ]);
    shown[0]["name"] = "[hidden]".into();
    shown[2]["resource"]["text"] = "[hidden]".into();
    assert_eq!(result(&json!({"content": content}), &hidden), json!({"content": shown}));

    let contents = json!([
      {"uri": "a://1", "mimeType": "image/x-1", "text": KEY},
      {"uri": KEY, "text": "a"},
      {"uri": "a://2", "blob": KEY},
      {"uri": "a://3", "mimeType": KEY, "text": "a"},
    ]);
    let shown = json!([
      {"uri": "a://1", "mimeType": "image/x-1", "text": "[hidden]"},
      left_out,
      left_out,
      left_out,
    ]);
    assert_eq!(
      result(&json!({"contents": contents}), &hidden),
      json!({"contents": shown})
    );
  }
}
