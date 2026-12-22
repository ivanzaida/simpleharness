//! What a server says, on its way to rmcp: with nothing in it that is hidden, and with what rmcp would refuse taken out,
//! so that one thing we do not know does not cost all the others.

use rmcp::RoleClient;
use rmcp::model::{ContentBlock, Resource, ResourceTemplate, Tool};
use rmcp::service::RxJsonRpcMessage;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::values::Hidden;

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

fn mend(message: &mut Value, hidden: &Hidden) {
  // The number is ours, and without it nobody finds the question to this answer.
  let number = message.get("id").filter(|id| id.is_number()).cloned();
  hidden.json(message);
  if let Some(number) = number {
    message["id"] = number;
  }
  let Some(result) = message.get_mut("result") else {
    return;
  };
  keep_known::<Tool>(result, "tools");
  keep_known::<Resource>(result, "resources");
  keep_known::<ResourceTemplate>(result, "resourceTemplates");
  for block in list(result, "content") {
    if ContentBlock::deserialize(&*block).is_err() {
      let kind = block.get("type").and_then(Value::as_str).unwrap_or("none");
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
  }
}
