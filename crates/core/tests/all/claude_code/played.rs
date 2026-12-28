use reqwest::Response;

use super::*;
use crate::support::program::{Program, Programs};

pub struct Played {
  folder: TempDir,
  programs: Programs,
  pub program: Option<Program>,
  client: Option<Client>,
  requests: u64,
  /// In tokens, as each of its messages says it.
  pub holds: Option<u64>,
}

impl Played {
  pub async fn new() -> Self {
    let programs = Programs::new().await;
    let commands = here(
      "copy \"%~dp9*\" \"%~dp0\" >nul\n>\"%~dp0token\" echo %HARNESS_TOKEN%\n",
      "cp \"$given\"/* \"$here\"\necho \"$HARNESS_TOKEN\" >\"$here/token\"\n",
    );
    let [talks, stays] = [programs.line(), programs.line_without_input()];
    let ends = here(
      "if not exist \"%~dp0stays\" exit /b 0",
      "[ -e \"$here/stays\" ] || exit 0",
    );
    Self {
      folder: fake(&format!("{commands}{}\n{ends}\n{}", talks.trim_end(), stays.trim_end())),
      programs,
      program: None,
      client: None,
      requests: 1,
      holds: None,
    }
  }

  pub fn agent(&self) -> ClaudeCode {
    ClaudeCode::new(None, self.folder.path()).with_path(self.folder.path())
  }

  pub fn folder(&self) -> &Path {
    self.folder.path()
  }

  pub async fn begins(&mut self) -> Value {
    self.program = Some(self.programs.next().await);
    let mut message = self.hears().await.unwrap();
    let begins = json!({
      "type": "system", "subtype": "init", "session_id": SESSION, "model": "a-model",
      "tools": ["mcp__harness__hold"], "mcp_servers": [{"name": "harness", "status": "connected"}],
    });
    self.says(begins).await;
    message["uuid"] = "of its own".into();
    self.takes(&message).await;

    let read = |file: &str| std::fs::read_to_string(self.folder.path().join(file)).unwrap();
    let servers: Value = serde_json::from_str(&read("mcp.json")).unwrap();
    let access = ToolAccess {
      url: servers["mcpServers"]["harness"]["url"].as_str().unwrap().into(),
      token: Secret::new(read("token").trim()),
    };
    self.client = Some(Client::connect(&access, "2025-11-25").await);
    message
  }

  pub async fn says(&mut self, line: Value) {
    self.program.as_mut().unwrap().says(line).await;
  }

  pub async fn hears(&mut self) -> Option<Value> {
    self.program.as_mut().unwrap().hears().await
  }

  pub async fn takes(&mut self, message: &Value) {
    let mut again = message.clone();
    again["isReplay"] = true.into();
    self.says(again).await;
  }

  async fn says_block(&mut self, block: Value) {
    let mut message = json!({"model": "a-model", "content": [block]});
    if let Some(holds) = self.holds {
      message["usage"] = json!({"input_tokens": holds});
    }
    let line = json!({"type": "assistant", "message": message, "parent_tool_use_id": null});
    self.says(line).await;
  }

  pub async fn says_text(&mut self, text: &str) {
    self.says_block(json!({"type": "text", "text": text})).await;
  }

  pub async fn tells_of(&mut self, call: &str) {
    let block = json!({"type": "tool_use", "id": call, "name": "mcp__harness__hold", "input": {}});
    self.says_block(block).await;
  }

  pub async fn makes(&mut self, call: &str) -> Response {
    self.requests += 1;
    let of_step = json!({"claudecode/toolUseId": call});
    let call = json!({"name": "hold", "arguments": {}, "_meta": of_step});
    let client = self.client.as_ref().unwrap();
    client.post(self.requests, "tools/call", call).await
  }

  pub async fn has_answer(&mut self, call: &str) {
    self.has_answer_marked(call, false).await;
  }

  pub async fn has_answer_marked(&mut self, call: &str, is_error: bool) {
    let mut block = json!({"type": "tool_result", "tool_use_id": call, "content": [{"type": "text", "text": "held"}]});
    if is_error {
      block["is_error"] = true.into();
    }
    let line = json!({"type": "user", "message": {"role": "user", "content": [block]}});
    self.says(line).await;
  }

  /// All that it has said is in its pipe after this.
  pub async fn falls_silent(&mut self) {
    std::fs::write(self.folder.path().join("stays"), "").unwrap();
    self.program = None;
    self.program = Some(self.programs.next().await);
  }

  pub async fn is_done(&mut self) {
    let line = json!({"type": "result", "subtype": "success", "is_error": false, "result": ""});
    self.says(line).await;
  }
}

pub fn words(message: &Value) -> &str {
  message["message"]["content"][0]["text"].as_str().unwrap().trim()
}
