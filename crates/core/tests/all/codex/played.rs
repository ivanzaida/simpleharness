use std::mem;

use reqwest::Response;

use super::*;
use crate::server::Client;
use crate::support::program::{Program, Programs};

pub struct Played {
  fake: Fake,
  programs: Programs,
  program: Option<Program>,
  client: Option<Client>,
  calls: u64,
  in_the_sum: u64,
  not_in_the_sum: u64,
  pub holds: Option<u64>,
}

impl Played {
  pub async fn new() -> Self {
    let (fake, programs) = (Fake::new(), Programs::new().await);
    let lost = here(
      "if exist \"%~dp0lost.txt\" (type \"%~dp0lost.txt\" 1>&2 & exit /b 1)\r\n",
      "[ -e \"$here/lost.txt\" ] && { cat \"$here/lost.txt\" >&2; exit 1; }\n",
    );
    fake.script(&(lost.to_owned() + &programs.line_without_input()), 0);
    save(&fake.file("home"), "");
    Self {
      fake,
      programs,
      program: None,
      client: None,
      calls: 0,
      in_the_sum: 0,
      not_in_the_sum: 0,
      holds: None,
    }
  }

  pub fn agent(&self) -> Codex {
    let folder = self.fake.folder.path();
    Codex::new(Some(self.fake.file("home")), folder).with_path(folder)
  }

  pub fn folder(&self) -> &Path {
    self.fake.folder.path()
  }

  pub fn arguments(&self) -> String {
    self.fake.arguments().unwrap()
  }

  pub fn instructions(&self) -> String {
    std::fs::read_to_string(self.fake.given("model_instructions_file")).unwrap()
  }

  pub fn is_lost(&self) {
    let why = format!("Error: thread/resume: thread/resume failed: no rollout found for thread id {CONVERSATION}\n");
    self.fake.put("lost.txt", &why);
  }

  /// What this gives is not taken before [`Self::takes`].
  pub async fn begins(&mut self) -> String {
    self.program = Some(self.programs.next().await);
    self.not_in_the_sum = 0;
    if self.client.is_none() {
      let arguments = self.arguments();
      let from = arguments.find("http://127.0.0.1:").unwrap();
      let to = from + arguments[from..].find("/mcp").unwrap() + 4;
      let environment = std::fs::read_to_string(self.fake.file("environment.txt")).unwrap();
      let access = ToolAccess {
        url: arguments[from..to].into(),
        token: Secret::new(environment[1..].split(']').next().unwrap()),
      };
      self.client = Some(Client::connect(&access, "2025-06-18").await);
    }
    let begins = json!({"type": "thread.started", "thread_id": CONVERSATION});
    self.says(begins).await;
    self.says(json!({"type": "turn.started"})).await;
    let asked = std::fs::read_to_string(self.fake.file("prompt.txt")).unwrap();
    asked.trim().replace("\r\n", "\n")
  }

  pub fn takes(&self, message: &str) {
    self.writes_down(&saved_message(message));
  }

  pub async fn says_text(&mut self, text: &str) {
    let item = json!({"type": "agent_message", "text": text});
    self.says(json!({"type": "item.completed", "item": item})).await;
  }

  pub async fn runs_a_command(&mut self) {
    let item = json!({"id": "item_0", "type": "command_execution", "command": "dir"});
    self.says(json!({"type": "item.started", "item": item})).await;
  }

  /// As 0.164.0 and 0.180.0 do it: what the request has cost is in the sum only when its call has an answer.
  pub async fn tells_of(&mut self, item: &str) {
    self.tells_of_uncounted(item).await;
    self.has_asked();
  }

  pub async fn tells_of_uncounted(&mut self, item: &str) {
    self.writes(json!({"type": "function_call", "name": "hold", "arguments": "{}", "call_id": item}));
    self.tells_of_one_in_a_script(item).await;
  }

  pub async fn tells_of_one_in_a_script(&mut self, item: &str) {
    self.calls += 1;
    self.tells("item.started", item, Value::Null).await;
  }

  pub fn begins_a_script(&mut self) {
    self.writes(json!({"type": "custom_tool_call", "name": "exec", "input": "", "call_id": "script"}));
    self.has_asked();
  }

  pub fn waits_for_the_script(&mut self, call: &str) {
    let arguments = json!({"cell_id": "1"}).to_string();
    self.writes(json!({"type": "function_call", "name": "wait", "arguments": arguments, "call_id": call}));
    self.has_asked();
  }

  pub fn has_asked(&mut self) {
    self.not_in_the_sum += 1;
    let line = json!({"type": "token_usage_record", "payload": {"usage": self.last_request()}});
    self.writes_down(&format!("{line}\n"));
  }

  fn last_request(&self) -> Value {
    let mut last = tokens(1);
    if let Some(holds) = self.holds {
      last["total_tokens"] = holds.into();
    }
    last
  }

  fn adds_up(&mut self) {
    self.in_the_sum += mem::take(&mut self.not_in_the_sum);
    let info = json!({
      "total_token_usage": tokens(self.in_the_sum), "last_token_usage": self.last_request(),
      "model_context_window": 1000,
    });
    let line = json!({"type": "event_msg", "payload": {"type": "token_count", "info": info}});
    self.writes_down(&format!("{line}\n"));
  }

  pub async fn makes(&self) -> Response {
    let client = self.client.as_ref().unwrap();
    client.begin(self.calls, "hold", json!({})).await
  }

  pub async fn has_answer(&mut self, item: &str) {
    self.writes_down_what_came_of(item);
    self.answers(item, "held".into());
    self.tells_what_came_of(item).await;
  }

  pub async fn tells_what_came_of(&mut self, item: &str) {
    let result = json!({"content": [{"type": "text", "text": "held"}], "structured_content": null});
    self.tells("item.completed", item, result).await;
  }

  pub fn writes_down_what_came_of(&self, item: &str) {
    let item = json!({"type": "McpToolCall", "id": item, "server": "harness", "tool": "hold"});
    self.writes_down(&format!(
      "{}\n",
      json!({"type": "event_msg", "payload": {"type": "item_completed", "item": item}})
    ));
  }

  pub fn answers(&mut self, call: &str, output: Value) {
    self.writes(json!({"type": "function_call_output", "call_id": call, "output": output}));
    self.adds_up();
  }

  pub async fn is_done(&mut self) {
    self.has_asked();
    self.adds_up();
    let usage = tokens(self.in_the_sum);
    self.says(json!({"type": "turn.completed", "usage": usage})).await;
    self.dies();
  }

  pub fn dies(&mut self) {
    self.program = None;
  }

  pub async fn is_over(&mut self) {
    assert_eq!(self.program.as_mut().unwrap().hears().await, None);
  }

  async fn tells(&mut self, what: &str, item: &str, result: Value) {
    let item = json!({
      "id": item, "type": "mcp_tool_call", "server": "harness", "tool": "hold", "arguments": {}, "result": result,
      "error": null, "status": if result.is_null() { "in_progress" } else { "completed" },
    });
    self.says(json!({"type": what, "item": item})).await;
  }

  async fn says(&mut self, line: Value) {
    self.program.as_mut().unwrap().says(line).await;
  }

  fn writes(&self, payload: Value) {
    self.writes_down(&format!("{}\n", json!({"type": "response_item", "payload": payload})));
  }

  fn writes_down(&self, line: &str) {
    save(&self.fake.file("home"), line);
  }
}

fn tokens(requests: u64) -> Value {
  let (input, cached, output) = (10 * requests, 4 * requests, 5 * requests);
  json!({
    "input_tokens": input, "cached_input_tokens": cached, "output_tokens": output, "total_tokens": input + output,
  })
}
