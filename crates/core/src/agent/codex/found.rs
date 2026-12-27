use serde_json::Value;
use simpleharness_link::told;

use crate::agent::AgentError;
use crate::agent::search::{Found, Hit, Query, SearchError, only_answered};
use crate::halves;

const AGENT: &str = "Codex";

const OTHERS: [&str; 6] = [
  "command_execution",
  "file_change",
  "collab_tool_call",
  "mcp_tool_call",
  "sub_agent_activity",
  "hook_prompt",
];

pub struct Reader<'a> {
  query: &'a Query,
  has_searched: bool,
  words: String,
  pub trouble: Option<String>,
}

pub enum Said {
  Nothing,
  Found(Found),
  Failed(String),
}

impl<'a> Reader<'a> {
  pub fn new(query: &'a Query) -> Self {
    Self {
      query,
      has_searched: false,
      words: String::new(),
      trouble: None,
    }
  }

  /// Codex 0.164.0 writes `id` twice into the item of a search, and only a [`Value`] takes that.
  pub fn read(&mut self, line: &str) -> Result<Said, SearchError> {
    let Ok(line) = halves::read::<Value>(line) else {
      tracing::debug!(length = line.len(), "skipped a line of Codex that is not an event");
      return Ok(Said::Nothing);
    };
    let item = &line["item"];
    match (line["type"].as_str(), item["type"].as_str()) {
      (_, Some(tool)) if OTHERS.contains(&tool) => {
        return Err(AgentError::Failed(told!("codex.other_tool", tool)).into());
      }
      (Some("item.completed"), Some("web_search")) => return self.searched(item),
      (Some("item.completed"), Some("agent_message")) => self.words = text(&item["text"]),
      (Some("turn.failed"), _) => {
        let message = text(&line["error"]["message"]);
        super::check_network(&message)?;
        return Ok(Said::Failed(message));
      }
      (Some("error"), _) => {
        if let Some(message) = line["message"].as_str() {
          super::check_network(message)?;
          self.trouble = Some(message.into());
        }
      }
      (Some("turn.completed"), _) => {
        return Err(match self.has_searched {
          true => AgentError::Failed(told!("codex.no_results")).into(),
          false => only_answered(AGENT, &self.words),
        });
      }
      _ => {}
    }
    Ok(Said::Nothing)
  }

  /// Its tool can do more than search: look at a page, or ask for the weather.
  fn searched(&mut self, item: &Value) -> Result<Said, SearchError> {
    let action = &item["action"];
    let did_something_else = action["type"].as_str().is_some_and(|did| did != "search");
    let several = action["queries"].as_array().into_iter().flatten();
    let mut searched = several.chain([&action["query"]]).filter_map(Value::as_str);
    if did_something_else || searched.any(|searched| !self.query.is(searched)) {
      return Err(Query::another(AGENT));
    }
    self.has_searched = true;
    let Some(results) = item["results"].as_array() else {
      return Ok(Said::Nothing);
    };
    let hits = results.iter().map(|hit| Hit {
      title: text(&hit["title"]),
      address: text(&hit["url"]),
      piece: text(&hit["snippet"]),
    });
    Ok(Said::Found(Found {
      hits: hits.collect(),
      said: String::new(),
    }))
  }
}

fn text(value: &Value) -> String {
  value.as_str().unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  const RECORDED: &str = include_str!("../../../tests/all/recordings/codex-0.164.0-web-search.jsonl");

  fn read(words: &str, lines: &str) -> Result<Said, SearchError> {
    let query = Query {
      words: words.into(),
      sites: Vec::new(),
    };
    let mut reader = Reader::new(&query);
    for line in lines.lines() {
      match reader.read(line)? {
        Said::Nothing => {}
        said => return Ok(said),
      }
    }
    Ok(Said::Nothing)
  }

  fn found(words: &str, lines: &str) -> Found {
    match read(words, lines) {
      Ok(Said::Found(found)) => found,
      Err(error) => panic!("{error}"),
      _ => panic!("nothing was found"),
    }
  }

  fn searched(more: Value) -> String {
    let mut item = json!({"type": "web_search", "query": "pipes", "action": {"type": "search", "query": "pipes"}});
    item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    json!({"type": "item.completed", "item": item}).to_string()
  }

  #[test]
  fn codex_search_recorded() {
    let found = found("tokio named pipe server example windows", RECORDED);
    assert_eq!(found.hits.len(), 17);
    let first = &found.hits[0];
    assert_eq!(first.title, "NamedPipeServer in tokio::net::windows::named_pipe - Rust");
    assert!(first.address.starts_with("https://docs.rs/tokio/latest/"), "{first:?}");
    assert!(first.piece.starts_with("Accepting client connections"), "{first:?}");
    assert_eq!(found.said, "");
    let another = read("something else", RECORDED).err().unwrap();
    assert!(
      another.to_string().contains("something other than it was told"),
      "{another}"
    );
  }

  #[test]
  fn codex_search_as_the_program_writes_it() {
    let twice = r#"{"type":"item.completed","item":{"id":"item_0","type":"web_search","id":"exec-1","query":"pipes",
      "action":{"type":"search","query":"pipes"},"results":[{"url":"https://a.example/"}]}}"#;
    let hits = found("pipes", &twice.replace('\n', "")).hits;
    assert_eq!((hits.len(), hits[0].address.as_str()), (1, "https://a.example/"));
    let newer = twice.replacen(r#""id":"exec-1""#, r#""call_id":"exec-1""#, 1);
    assert_eq!(found("pipes", &newer.replace('\n', "")).hits, hits);
    assert_eq!(found("pipes", &searched(json!({"results": []}))), Found::default());
    let bare = searched(json!({"action": null, "query": null, "results": []}));
    assert_eq!(found("pipes", &bare), Found::default());
  }

  #[test]
  fn codex_search_that_comes_to_nothing() {
    let message = |text: &str| json!({"type": "item.completed", "item": {"type": "agent_message", "text": text}});
    let done = json!({"type": "turn.completed"});
    let several = json!({"action": {"type": "search", "queries": ["pipes", "the files"]}, "results": []});
    let page = json!({"action": {"type": "open_page", "url": "https://a.example/"}, "results": []});
    let command = json!({"type": "item.started", "item": {"type": "command_execution"}});
    let helper = json!({"type": "item.completed", "item": {"type": "sub_agent_activity", "kind": "interacted"}});
    for (lines, why) in [
      (
        format!("{}\n{done}", message("I know that.")),
        "without searching. It wrote: I know that.",
      ),
      (done.to_string(), "Codex answered without searching."),
      (searched(several), "something other than it was told"),
      (searched(page), "something other than it was told"),
      (format!("{}\n{done}", searched(json!({}))), "did not say what it found"),
      (command.to_string(), "`command_execution`"),
      (helper.to_string(), "`sub_agent_activity`"),
    ] {
      let error = read("pipes", &lines).err().unwrap().to_string();
      assert!(error.contains(why), "{error}");
    }
    let failed = json!({"type": "turn.failed", "error": {"message": "No."}}).to_string();
    assert!(matches!(read("pipes", &failed), Ok(Said::Failed(why)) if why == "No."));
    let others =
      "not JSON\n{\"type\":\"new\"}\n{\"type\":\"item.started\",\"item\":{\"type\":\"web_search\"}}\n{\"type\":\"it";
    assert!(matches!(read("pipes", others), Ok(Said::Nothing)));
  }
}
