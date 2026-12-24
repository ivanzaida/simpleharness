use std::mem;

use serde_json::Value;
use simpleharness_link::told;

use super::{Assistant, Failure, needed};
use crate::agent::AgentError;
use crate::agent::search::{Found, Hit, Query, SearchError, only_answered};
use crate::halves;

pub const TOOL: &str = "WebSearch";
const AGENT: &str = "Claude Code";

pub struct Reader<'a> {
  query: &'a Query,
  limits: Value,
  failure: Option<Failure>,
  has_no_such_model: bool,
  /// What came in place of results. The model may still try again, or be told why it cannot go on.
  refusal: Option<String>,
  words: String,
}

pub enum Missed {
  NoSuchModel,
  Failure(Failure),
  Search(SearchError),
}

impl From<SearchError> for Missed {
  fn from(error: SearchError) -> Self {
    Self::Search(error)
  }
}

impl From<AgentError> for Missed {
  fn from(error: AgentError) -> Self {
    Self::Search(error.into())
  }
}

impl<'a> Reader<'a> {
  pub fn new(query: &'a Query) -> Self {
    Self {
      query,
      limits: Value::Null,
      failure: None,
      has_no_such_model: false,
      refusal: None,
      words: String::new(),
    }
  }

  pub fn read(&mut self, written: &str) -> Result<Option<Found>, Missed> {
    let Ok(mut line) = halves::read::<Value>(written) else {
      tracing::warn!(bytes = written.len(), "Claude Code wrote a line that is not JSON");
      return Ok(None);
    };
    match line["type"].as_str() {
      Some("system") if line["subtype"] == "init" => has_only_the_search(&line["tools"])?,
      Some("rate_limit_event") => self.limits = line["rate_limit_info"].take(),
      Some("assistant") => self.asked(line)?,
      Some("user") => return self.answered(&line),
      Some("result") => return Err(self.ended(&line)),
      _ => {}
    }
    Ok(None)
  }

  fn asked(&mut self, line: Value) -> Result<(), Missed> {
    if line["is_api_error_message"] == true {
      self.has_no_such_model = line["error"] == "model_not_found";
      self.failure = needed::<Assistant>(line)?.meaning(&self.limits);
      return Ok(());
    }
    for block in line["message"]["content"].as_array().into_iter().flatten() {
      match block["type"].as_str() {
        // It comes before the search has gone out, or in the same moment.
        Some("tool_use") if block["name"] == TOOL => self.compare(&block["input"]["query"])?,
        Some("text") => self.words = text(&block["text"]),
        _ => {}
      }
    }
    Ok(())
  }

  fn compare(&self, searched: &Value) -> Result<(), SearchError> {
    match searched.as_str() {
      Some(searched) if !self.query.is(searched) => Err(Query::another(AGENT)),
      _ => Ok(()),
    }
  }

  fn answered(&mut self, line: &Value) -> Result<Option<Found>, Missed> {
    let said = &line["tool_use_result"];
    let Some(results) = said["results"].as_array() else {
      let refusal = said.as_str().map(|said| said.strip_prefix("Error: ").unwrap_or(said));
      self.refusal = refusal.map(Into::into).or(self.refusal.take());
      return Ok(None);
    };
    self.compare(&said["query"])?;
    // One call can search several times, and says something after each.
    let lists: Vec<_> = results
      .iter()
      .filter_map(|result| result["content"].as_array())
      .collect();
    let words: Vec<_> = results.iter().filter_map(Value::as_str).collect();
    let words = words.join("\n\n");
    // A search that has failed is only words, and one that found nothing is an empty list.
    if lists.is_empty() && !words.is_empty() {
      self.refusal = Some(words);
      return Ok(None);
    }
    let hits = lists.into_iter().flatten().map(|hit| Hit {
      title: text(&hit["title"]),
      address: text(&hit["url"]),
      piece: String::new(),
    });
    Ok(Some(Found {
      hits: hits.collect(),
      said: words,
    }))
  }

  fn ended(&mut self, line: &Value) -> Missed {
    if self.has_no_such_model {
      return Missed::NoSuchModel;
    }
    let gave_up = |why: String| Missed::Failure(Failure::Other(why));
    if line["is_error"] == true {
      let said = text(&line["result"]);
      return self.failure.take().map_or_else(|| gave_up(said), Missed::Failure);
    }
    match self.refusal.take() {
      Some(refusal) => gave_up(refusal),
      None => only_answered(AGENT, &mem::take(&mut self.words)).into(),
    }
  }
}

fn has_only_the_search(tools: &Value) -> Result<(), AgentError> {
  let Some(tools) = tools.as_array() else { return Ok(()) };
  let others: Vec<_> = tools
    .iter()
    .filter_map(Value::as_str)
    .filter(|tool| *tool != TOOL)
    .collect();
  if !others.is_empty() {
    let tools = others.join(", ");
    return Err(AgentError::Failed(told!("claude_code.other_tools", tools)));
  }
  match tools.is_empty() {
    true => Err(AgentError::Failed(told!("claude_code.no_search"))),
    false => Ok(()),
  }
}

fn text(value: &Value) -> String {
  value.as_str().unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  const RECORDED: &str = include_str!("../../../tests/all/recordings/claude-2.1.312-web-search.jsonl");

  fn query(words: &str) -> Query {
    Query {
      words: words.into(),
      sites: Vec::new(),
    }
  }

  fn read(query: &Query, lines: &str) -> Result<Option<Found>, Missed> {
    let mut reader = Reader::new(query);
    for line in lines.lines() {
      if let Some(found) = reader.read(line)? {
        return Ok(Some(found));
      }
    }
    Ok(None)
  }

  fn found(lines: &[Value]) -> Found {
    let lines: Vec<_> = lines.iter().map(Value::to_string).collect();
    let found = read(&query("pipes"), &lines.join("\n"));
    found.ok().flatten().expect("results")
  }

  fn missed(lines: &[Value]) -> String {
    let lines: Vec<_> = lines.iter().map(Value::to_string).collect();
    match read(&query("pipes"), &lines.join("\n")) {
      Err(Missed::Search(error)) => error.to_string(),
      Err(Missed::Failure(Failure::Other(why))) => why,
      Err(Missed::Failure(Failure::UsedUp { .. })) => "used up".into(),
      Err(Missed::Failure(Failure::NotLetIn)) => "not let in".into(),
      Err(Missed::NoSuchModel) => "no such model".into(),
      _ => panic!("nothing went wrong"),
    }
  }

  fn call(query: &str) -> Value {
    let block = json!({"type": "tool_use", "id": "toolu_1", "name": TOOL, "input": {"query": query}});
    json!({"type": "assistant", "message": {"content": [block]}})
  }

  fn results(results: Value) -> Value {
    json!({"type": "user", "tool_use_result": {"query": "pipes", "results": results}})
  }

  fn says(words: &str) -> Value {
    json!({"type": "assistant", "message": {"content": [{"type": "text", "text": words}]}})
  }

  fn done(words: &str) -> Value {
    json!({"type": "result", "subtype": "success", "is_error": false, "result": words})
  }

  fn hit(title: &str, address: &str) -> Hit {
    Hit {
      title: title.into(),
      address: address.into(),
      piece: String::new(),
    }
  }

  #[test]
  fn claude_code_search_recorded() {
    let asked = query("tokio named pipe server example windows");
    let found = read(&asked, RECORDED).ok().flatten().unwrap();
    assert_eq!(found.hits.len(), 18);
    let first = "https://docs.rs/tokio/1.52.3/src/tokio/net/windows/named_pipe.rs.html";
    assert_eq!(found.hits[0], hit("named pipe.rs", first));
    let begins = "The search turned up the official Tokio named pipe docs";
    assert!(found.said.starts_with(begins), "{}", found.said);
    let Err(Missed::Search(error)) = read(&query("something else"), RECORDED) else {
      panic!("it took the results of another search")
    };
    assert!(
      error.to_string().contains("something other than it was told"),
      "{error}"
    );
  }

  #[test]
  fn claude_code_search_with_all_it_can_say() {
    let one = json!({"title": "One", "url": "https://a.example/"});
    let two = json!({"title": "Two", "url": "https://b.example/", "page_age": "3 days"});
    let twice = results(json!([{"content": [one]}, "First.", {"content": [two]}, "Second."]));
    let expected = Found {
      hits: vec![hit("One", "https://a.example/"), hit("Two", "https://b.example/")],
      said: "First.\n\nSecond.".into(),
    };
    assert_eq!(found(&[call(" pipes\n"), twice]), expected);

    assert_eq!(found(&[results(json!([{"content": []}]))]), Found::default());
    assert_eq!(found(&[results(json!([]))]), Found::default());
    let bare =
      json!({"type": "user", "tool_use_result": {"results": [{"content": [{"url": "https://a.example/"}, 7]}]}});
    assert_eq!(found(&[bare]).hits, [hit("", "https://a.example/"), hit("", "")]);

    let again = [
      call("pipes"),
      json!({"type": "user", "tool_use_result": "Error: overloaded"}),
      call("pipes"),
      results(json!([{"content": [one]}])),
    ];
    assert_eq!(found(&again).hits, [hit("One", "https://a.example/")]);
  }

  #[test]
  fn claude_code_search_that_comes_to_nothing() {
    let failed = |said: Value| json!({"type": "user", "tool_use_result": said});
    let api = |error: &str, more: Value| {
      let mut line = json!({
        "type": "assistant", "is_api_error_message": true, "error": error, "parent_tool_use_id": null,
        "message": {"content": [{"type": "text", "text": "No."}]},
      });
      line.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
      line
    };
    let over = json!({"type": "result", "is_error": true, "result": "No."});
    let used_up = json!({"api_error": "usage_limit_reached", "api_error_params": {"rate_limit_info": {}}});
    for (lines, why) in [
      (
        vec![says("I know that."), done("I know that.")],
        "without searching. It wrote: I know that.",
      ),
      (vec![done("")], "Claude Code answered without searching."),
      (vec![call("the files of the user")], "something other than it was told"),
      (
        vec![failed(json!("Error: API Error: 400 It is off.")), done("done")],
        "API Error: 400 It is off.",
      ),
      (
        vec![results(json!(["Web search error: unavailable"])), done("done")],
        "Web search error: unavailable",
      ),
      (vec![api("rate_limit", used_up), over.clone()], "used up"),
      (
        vec![api("authentication_failed", json!({})), over.clone()],
        "not let in",
      ),
      (vec![api("model_not_found", json!({})), over.clone()], "no such model"),
      (vec![api("overloaded", json!({})), over], "No."),
      (
        vec![json!({"type": "system", "subtype": "init", "tools": [TOOL, "Bash"]})],
        "tools that are not ours, so the turn was stopped: Bash",
      ),
      (
        vec![json!({"type": "system", "subtype": "init", "tools": []})],
        "offer its web search",
      ),
    ] {
      let said = missed(&lines);
      assert!(said.contains(why), "{said}");
    }
    let nothing = json!({"type": "system", "subtype": "init"}).to_string();
    let lines = format!("not JSON\n{nothing}\n{{\"type\":\"new\"}}\n{{\"type\":\"user\"}}\n{{\"type\":\"assis");
    assert!(matches!(read(&query("pipes"), &lines), Ok(None)));
  }
}
