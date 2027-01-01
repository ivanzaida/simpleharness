use std::collections::HashSet;
use std::fmt::Write;
use std::num::NonZeroUsize;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Shelf, Tool};
use super::{ToolCall, ToolDefinition};
use crate::event::Step;
use crate::prompts;

const FIND: &str = "find_tools";
const CALL: &str = "call_tool";

const RESULTS: usize = 5;
const MOST_RESULTS: usize = 20;
const MOST_BYTES: usize = 64 * 1024;
const MOST_NAMES: usize = 50;

const EMPTY_WORDS: [&str; 24] = [
  "a", "all", "an", "and", "any", "are", "as", "at", "by", "for", "from", "in", "is", "it", "of", "on", "or", "that",
  "the", "to", "tool", "tools", "use", "with",
];

/// The agent's program does not know the tools that were found, so the model calls them through `call_tool`.
pub fn meant(call: ToolCall) -> Result<ToolCall, String> {
  #[derive(Deserialize)]
  #[serde(deny_unknown_fields)]
  struct Meant {
    name: String,
    arguments: Option<Map<String, Value>>,
  }

  if call.tool != CALL {
    return Ok(call);
  }
  let meant: Meant = arguments(&call.arguments)?;
  if meant.name == CALL {
    return Err(not_itself());
  }
  Ok(ToolCall {
    id: call.id,
    tool: meant.name,
    arguments: Value::Object(meant.arguments.unwrap_or_default()),
  })
}

pub(crate) fn targets(call: &ToolCall, name: &str) -> bool {
  call.tool == name || (call.tool == CALL && meant(call.clone()).is_ok_and(|inner| inner.tool == name))
}

pub fn shown(step: Step) -> Step {
  match step {
    Step::ToolCall(call) if call.tool == CALL => Step::ToolCall(meant(call.clone()).unwrap_or(call)),
    step => step,
  }
}

fn not_itself() -> String {
  format!(
    "`{CALL}` cannot call itself. Give the name and the arguments of the tool you want, as `{FIND}` described it."
  )
}

pub struct Finding {
  searched: Vec<Arc<dyn Shelf>>,
  tools: [Arc<dyn Tool>; 2],
}

impl Finding {
  /// `searched` are the other shelves of the same door: what is found there has to be there when it is called.
  pub fn new(searched: Vec<Arc<dyn Shelf>>) -> Self {
    let find = FindTools {
      searched: searched.clone(),
    };
    Self {
      searched,
      tools: [Arc::new(find), Arc::new(CallTool)],
    }
  }
}

impl Shelf for Finding {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    match on_demand(&self.searched).next() {
      Some(_) => self.tools.to_vec(),
      None => Vec::new(),
    }
  }

  /// An agent that was told of it still calls it once the only server with more tools is switched off.
  fn why_not(&self, name: &str) -> Option<String> {
    (name == FIND).then(|| {
      format!(
        "There is no tool `{FIND}` now, for nothing is left to be found: all that can be used in this chat are in your list. Those \
         of a server that the user has switched off cannot be used."
      )
    })
  }
}

fn on_demand(shelves: &[Arc<dyn Shelf>]) -> impl Iterator<Item = Arc<dyn Tool>> {
  let tools = shelves.iter().flat_map(|shelf| shelf.tools());
  tools.filter(|tool| tool.on_demand())
}

fn described(shelves: &[Arc<dyn Shelf>]) -> Vec<ToolDefinition> {
  on_demand(shelves).map(|tool| tool.definition()).collect()
}

pub struct FindTools {
  searched: Vec<Arc<dyn Shelf>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  query: String,
  max_results: Option<NonZeroUsize>,
}

impl Tool for FindTools {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      FIND,
      &prompt!(
        "tools/find_tools",
        call = CALL,
        names = names(&described(&self.searched)),
        results = RESULTS
      ),
      json!({
        "type": "object",
        "properties": {
          "query": {
            "type": "string",
          },
          "max_results": {
            "type": "integer",
            "minimum": 1,
            "maximum": MOST_RESULTS,
          },
        },
        "required": ["query"],
        "additionalProperties": false,
      }),
    )
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { query, max_results } = arguments(call.arguments)?;
    let most = max_results.map_or(RESULTS, NonZeroUsize::get).min(MOST_RESULTS);
    let searched = self.searched.clone();
    Ok(Plan {
      needs: Vec::new(),
      act: Act::look(move |_| {
        let Answer { text, .. } = find(&query, most, described(&searched));
        let off = cannot_be_used(&query, &searched);
        Ok(off.into_iter().chain([text]).collect::<Vec<_>>().join("\n\n").into())
      }),
    })
  }
}

fn cannot_be_used(query: &str, shelves: &[Arc<dyn Shelf>]) -> Vec<String> {
  let tools = shelves.iter().flat_map(|shelf| shelf.tools());
  let there: HashSet<_> = tools.map(|tool| tool.definition().name.to_ascii_lowercase()).collect();
  let mut why = Vec::new();
  for name in in_query(query).filter(|name| !there.contains(&name.to_ascii_lowercase())) {
    let found = shelves.iter().find_map(|shelf| shelf.why_not(name));
    why.extend(found.filter(|found| !why.contains(found)));
  }
  why
}

fn in_query(query: &str) -> impl Iterator<Item = &str> {
  let names = query.split(|char: char| char.is_whitespace() || ",`\"'".contains(char));
  names.filter(|name| !name.is_empty())
}

pub struct CallTool;

impl Tool for CallTool {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      CALL,
      &prompt!("tools/call_tool", find = FIND),
      json!({
        "type": "object",
        "properties": {
          "name": {"type": "string"},
          "arguments": {
            "type": "object",
            "properties": {},
            "additionalProperties": true,
          },
        },
        "required": ["name", "arguments"],
        "additionalProperties": false,
      }),
    )
  }

  /// Not reached: the door puts the tool that is [`meant`] in its place first.
  fn plan(&self, _call: &Call) -> Result<Plan, String> {
    Err(not_itself())
  }
}

fn find(query: &str, most: usize, tools: Vec<ToolDefinition>) -> Answer {
  let mut found = named(query, &tools).unwrap_or_default();
  // `schedule` may be a name and also just a word, so what else fits is at least named.
  let most = if found.is_empty() { most } else { found.len() };
  for tool in fitting(query, &tools) {
    if !found.iter().any(|found| found.name == tool.name) {
      found.push(tool);
    }
  }
  if found.is_empty() {
    return format!(
      "No tool fits that. Search with other words, or for one of these by its name: {}.",
      names(&tools)
    )
    .into();
  }

  let mut answer = format!("Call what you need with `{CALL}`, by its name and with its arguments.\n");
  let mut described = 0;
  for tool in found.iter().take(most) {
    let text = format!(
      "\n## {}\n\n{}\n\nArguments, as a JSON schema: {}\n",
      tool.name,
      tool.description.trim(),
      tool.parameters
    );
    if described > 0 && answer.len() + text.len() > MOST_BYTES {
      break;
    }
    answer.push_str(&text);
    described += 1;
  }
  if described < found.len() {
    let more = names(&found[described..]);
    let _ = writeln!(
      answer,
      "\n[These fit too: {more}. Search for one by its name to see its arguments.]"
    );
  }
  answer.into()
}

fn named(query: &str, tools: &[ToolDefinition]) -> Option<Vec<ToolDefinition>> {
  let mut found: Vec<ToolDefinition> = Vec::new();
  for name in in_query(query) {
    let tool = tools.iter().find(|tool| tool.name.eq_ignore_ascii_case(name))?;
    if !found.iter().any(|found| found.name == tool.name) {
      found.push(tool.clone());
    }
  }
  Some(found).filter(|found| !found.is_empty())
}

fn fitting(query: &str, tools: &[ToolDefinition]) -> Vec<ToolDefinition> {
  let says_something = |word: &String| !EMPTY_WORDS.contains(&word.as_str());
  // If the query has nothing but empty words, they count.
  let takes_all = !words(query).iter().any(says_something);
  let words = |text: &str| -> Vec<_> {
    let words = words(text).into_iter();
    words.filter(|word| takes_all || says_something(word)).collect()
  };
  let texts: Vec<_> = tools
    .iter()
    .map(|tool| (words(&tool.name), words(&tool.description)))
    .collect();
  let mut points = vec![0.0; tools.len()];
  for word in words(query) {
    let fits: Vec<_> = texts
      .iter()
      .map(|(name, description)| fit(&word, name, description))
      .collect();
    let many = fits.iter().filter(|&&fit| fit > 0).count().max(1);
    let weight = (1.0 + tools.len() as f64 / many as f64).ln();
    for (points, fit) in points.iter_mut().zip(fits) {
      *points += weight * f64::from(fit);
    }
  }
  let mut found: Vec<_> = points
    .into_iter()
    .zip(tools)
    .filter(|(points, _)| *points > 0.0)
    .collect();
  found.sort_by(|(one, _), (other, _)| other.total_cmp(one));
  found.into_iter().map(|(_, tool)| tool.clone()).collect()
}

/// `createIssue` gives `create` and `issue`, and itself as well, for `iPhone` is one word.
fn words(text: &str) -> Vec<String> {
  let whole = text.split(|char: char| !char.is_alphanumeric());
  let words = whole.flat_map(|word| {
    let parts = parts(word);
    let itself = (parts.len() > 1).then_some(word);
    parts.into_iter().chain(itself)
  });
  words.map(str::to_lowercase).filter(|word| !word.is_empty()).collect()
}

fn parts(word: &str) -> Vec<&str> {
  let mut parts = Vec::new();
  let mut begin = 0;
  let mut after_small = false;
  for (at, char) in word.char_indices() {
    if after_small && char.is_uppercase() {
      parts.push(&word[begin..at]);
      begin = at;
    }
    after_small = char.is_lowercase();
  }
  parts.push(&word[begin..]);
  parts
}

fn fit(word: &str, name: &[String], description: &[String]) -> u8 {
  let begins = |long: &str, short: &str| short.len() >= 3 && long.starts_with(short);
  let is_close = |other: &String| begins(other, word) || begins(word, other);
  if name.iter().any(|other| other == word) {
    4
  } else if name
    .iter()
    .any(|other| is_close(other) || word.len() >= 3 && other.contains(word))
  {
    3
  } else if description.iter().any(|other| other == word) {
    2
  } else {
    u8::from(description.iter().any(is_close))
  }
}

fn names(tools: &[ToolDefinition]) -> String {
  let named = tools.iter().take(MOST_NAMES).map(|tool| format!("`{}`", tool.name));
  let mut names = named.collect::<Vec<_>>().join(", ");
  if tools.len() > MOST_NAMES {
    let _ = write!(names, " and {} more", tools.len() - MOST_NAMES);
  }
  names
}
