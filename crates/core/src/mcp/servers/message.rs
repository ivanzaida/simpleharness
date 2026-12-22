//! What a server says, on its way to rmcp: with nothing in it that is hidden, and with what rmcp would refuse taken out,
//! so that one thing we do not know does not cost all the others. And what we say to the server, on its way from rmcp:
//! with its own names as it has said them.

use rmcp::RoleClient;
use rmcp::model::{
  ClientRequest, ContentBlock, JsonRpcMessage, PaginatedRequestParams, Resource, ResourceTemplate, Tool,
};
use rmcp::service::{RxJsonRpcMessage, TxJsonRpcMessage};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::values::Hidden;

/// Fields whose values belong to the protocol itself.
const WORDS: [&str; 14] = [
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
  "level",
  "theme",
  "status",
  "taskSupport",
];

/// `None` if this is no message.
pub fn read(mut message: Value, hidden: &Hidden) -> Option<RxJsonRpcMessage<RoleClient>> {
  mend(&mut message, hidden);
  serde_json::from_value(message)
    .inspect_err(|error| tracing::debug!(%error, "skipped a message of an MCP server"))
    .ok()
}

/// The same for a message that rmcp reads itself.
pub fn mended(message: &str, hidden: &Hidden) -> String {
  match serde_json::from_str(message) {
    Ok(mut message) => {
      mend(&mut message, hidden);
      message.to_string()
    }
    Err(_) => hidden.text(message.to_owned()),
  }
}

/// Puts back the names of the server's own that were hidden from everybody else.
pub fn put_back(message: &mut TxJsonRpcMessage<RoleClient>, hidden: &Hidden) {
  let page = |params: &mut Option<PaginatedRequestParams>| {
    if let Some(cursor) = params.as_mut().and_then(|params| params.cursor.as_mut()) {
      *cursor = hidden.real_name(cursor);
    }
  };
  let state = |state: &mut Option<String>| {
    if let Some(state) = state {
      *state = hidden.real_name(state);
    }
  };
  let JsonRpcMessage::Request(request) = message else {
    return;
  };
  match &mut request.request {
    ClientRequest::CallToolRequest(call) => {
      call.params.name = hidden.real_name(&call.params.name).into();
      state(&mut call.params.request_state);
      if let Some(arguments) = &mut call.params.arguments {
        let mut real = Value::from(std::mem::take(arguments));
        hidden.real_arguments(&mut real);
        if let Value::Object(real) = real {
          *arguments = real;
        }
      }
    }
    ClientRequest::ReadResourceRequest(read) => {
      read.params.uri = hidden.real_address(&read.params.uri);
      state(&mut read.params.request_state);
    }
    ClientRequest::ListToolsRequest(list) => page(&mut list.params),
    ClientRequest::ListResourcesRequest(list) => page(&mut list.params),
    ClientRequest::ListResourceTemplatesRequest(list) => page(&mut list.params),
    _ => {}
  }
}

/// The names of the fields are the protocol's and stay, and so do its numbers. A locked value may be an ordinary word like
/// `text`, and without that field nobody could read the message.
fn hide(value: &mut Value, hidden: &Hidden) {
  let fields = match value {
    Value::Object(fields) => fields,
    Value::Array(values) => return values.iter_mut().for_each(|value| hide(value, hidden)),
    Value::String(text) => return *text = hidden.text(std::mem::take(text)),
    Value::Number(_) | Value::Bool(_) | Value::Null => return,
  };
  if fields.keys().any(|name| hidden.has_key(name)) {
    let named = std::mem::take(fields).into_iter();
    *fields = named.map(|(name, value)| (hidden.keys(name), value)).collect();
  }
  let is_binary = matches!(fields.get("type").and_then(Value::as_str), Some("image" | "audio"));
  for (name, value) in fields {
    match (name.as_str(), value) {
      (word, _) if WORDS.contains(&word) => {}
      ("name" | "uri" | "nextCursor" | "requestState", Value::String(name)) => *name = hidden.name(name),
      ("uriTemplate", Value::String(template)) => *template = hidden.template(template),
      ("inputSchema" | "outputSchema", schema) => hidden.schema(schema),
      ("blob", Value::String(data)) => *data = hidden.keys(std::mem::take(data)),
      ("data", Value::String(data)) if is_binary => *data = hidden.keys(std::mem::take(data)),
      // These hold whatever the server likes.
      ("data" | "structuredContent", data) => hidden.json(data),
      (_, value) => hide(value, hidden),
    }
  }
}

fn mend(message: &mut Value, hidden: &Hidden) {
  hide(message, hidden);
  let Some(result) = message.get_mut("result") else {
    return;
  };
  keep_known::<Tool>(result, "tools");
  keep_known::<Resource>(result, "resources");
  keep_known::<ResourceTemplate>(result, "resourceTemplates");
  for block in list(result, "content") {
    if ContentBlock::deserialize(&*block).is_err() {
      let kind = block.get("type").and_then(Value::as_str).unwrap_or("none");
      let kind = hidden.text(kind.to_owned());
      let text = format!("[Something of the type `{kind}`, which cannot be shown.]");
      *block = json!({"type": "text", "text": text});
    }
  }
}

fn keep_known<T: DeserializeOwned>(result: &mut Value, name: &str) {
  if let Some(Value::Array(entries)) = result.get_mut(name) {
    entries.retain(|entry| {
      let known = T::deserialize(entry);
      if let Err(error) = &known {
        tracing::warn!(%error, "left out one of the {name} of an MCP server");
      }
      known.is_ok()
    });
  }
}

fn list<'a>(result: &'a mut Value, name: &str) -> &'a mut [Value] {
  match result.get_mut(name) {
    Some(Value::Array(entries)) => entries,
    _ => &mut [],
  }
}

#[cfg(test)]
mod tests {
  use rmcp::model::{ServerJsonRpcMessage, ServerResult};
  use serde_json::json;

  use super::{mended, read};
  use crate::mcp::servers::values::Hidden;
  use crate::secret::Secret;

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
    let hidden = Hidden::default();
    hidden.add(&Secret::new("a/secret\u{fc}"));
    hidden.add(&Secret::new("1234"));
    let message = r#"{"id":1234,"error":{"code":1,"data":1234,"message":"not a\/secret\u00fc"}}"#;
    let mended = |message| serde_json::from_str::<serde_json::Value>(&mended(message, &hidden)).unwrap();
    assert_eq!(
      mended(message),
      json!({"id": 1234, "error": {"code": 1, "data": "[hidden]", "message": "not [hidden]"}})
    );
    assert_eq!(super::mended("plain a/secret\u{fc}", &hidden), "plain [hidden]");
    hidden.add(&Secret::new("a-key-of-some-length"));
    assert_eq!(
      mended(r#"{"result":{"_meta":{"x-a-key-of-some-length":{"1234":1234}}}}"#),
      json!({"result": {"_meta": {"x-[hidden]": {"1234": 1234}}}})
    );
  }

  #[test]
  fn servers_are_understood_whatever_is_locked() {
    let hidden = Hidden::default();
    for word in [
      "text", "name", "content", "result", "tools", "user", "true", "2025", "5432", "iVBO",
    ] {
      hidden.add(&Secret::new(word));
    }
    let answer = json!({"jsonrpc": "2.0", "id": 5432, "result": {
      "content": [
        {"type": "text", "text": "the text", "annotations": {"audience": ["user"]}},
        {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="},
        {"type": "text of a name"},
      ],
      "structuredContent": {"name": 5432},
      "ttlMs": 5432,
    }});
    let answer = serde_json::from_str::<serde_json::Value>(&mended(&answer.to_string(), &hidden)).unwrap();
    assert_eq!(
      answer["result"],
      json!({
        "content": [
          {"type": "text", "text": "the [hidden]", "annotations": {"audience": ["user"]}},
          {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="},
          {"type": "text", "text": "[Something of the type `[hidden] of a [hidden]`, which cannot be shown.]"},
        ],
        "structuredContent": {"[hidden]": "[hidden]"},
        "ttlMs": 5432,
      })
    );
    let greeting = json!({"id": 1, "result": {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}}});
    assert_eq!(mended(&greeting.to_string(), &hidden), greeting.to_string());
  }
}
