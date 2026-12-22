//! Tools that are not told to the model with every request: how it finds them, and how it calls them.

use std::fmt::Write;
use std::num::NonZeroUsize;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Shelf, Tool};
use super::{ToolCall, ToolDefinition};
use crate::event::Step;

const FIND: &str = "find_tools";
const CALL: &str = "call_tool";

/// How many tools one search describes, unless it asks for another number.
const RESULTS: usize = 5;
const MOST_RESULTS: usize = 20;
/// One answer describes no further tool once it is this long.
const MOST_BYTES: usize = 64 * 1024;
/// How many tools are named where they are not described.
const MOST_NAMES: usize = 50;

/// Words that say nothing about a tool.
const EMPTY_WORDS: [&str; 24] = [
  "a", "all", "an", "and", "any", "are", "as", "at", "by", "for", "from", "in", "is", "it", "of", "on", "or", "that",
  "the", "to", "tool", "tools", "use", "with",
];

/// The call that is meant. A tool that `find_tools` has found is not among those the agent's program knows, so the model
/// calls it through another one. What is asked about and logged is the tool itself.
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

/// The step as the person sees it: a call through `call_tool` is one of the tool that is meant.
pub fn shown(step: Step) -> Step {
  match step {
    // One that means nothing stays as it is, for its answer says what is wrong with it.
    Step::ToolCall(call) if call.tool == CALL => Step::ToolCall(meant(call.clone()).unwrap_or(call)),
    step => step,
  }
}

fn not_itself() -> String {
  format!(
    "`{CALL}` cannot call itself. Give the name and the arguments of the tool you want, as `{FIND}` described it."
  )
}

/// `find_tools` and `call_tool`, as one more shelf of a door. It is empty while there is nothing to find.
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
}

fn on_demand(shelves: &[Arc<dyn Shelf>]) -> impl Iterator<Item = Arc<dyn Tool>> {
  let tools = shelves.iter().flat_map(|shelf| shelf.tools());
  tools.filter(|tool| tool.on_demand())
}

fn described(shelves: &[Arc<dyn Shelf>]) -> Vec<ToolDefinition> {
  on_demand(shelves).map(|tool| tool.definition()).collect()
}

/// `find_tools`. A door gets it from [`Finding`].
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
    ToolDefinition {
      name: FIND.into(),
      description: format!(
        "Finds tools that are not in your list, and answers with the description and the arguments of those that fit \
         best. You call them with `{CALL}`. Look here before you say that something cannot be done. What there is: {}.",
        names(&described(&self.searched))
      ),
      parameters: json!({
        "type": "object",
        "properties": {
          "query": {
            "type": "string",
            "description": "What the tool should do, in a few words: \"create issue\". Or the exact names of tools, with \
                            commas between them.",
          },
          "max_results": {
            "type": "integer",
            "minimum": 1,
            "maximum": MOST_RESULTS,
            "description": format!("How many tools to describe, {RESULTS} if you leave it out."),
          },
        },
        "required": ["query"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { query, max_results } = arguments(call.arguments)?;
    let most = max_results.map_or(RESULTS, NonZeroUsize::get).min(MOST_RESULTS);
    let searched = self.searched.clone();
    Ok(Plan {
      needs: Vec::new(),
      act: Act::look(move |_| Ok(find(&query, most, described(&searched)))),
    })
  }
}

/// `call_tool`. A door gets it from [`Finding`].
pub struct CallTool;

impl Tool for CallTool {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: CALL.into(),
      description: format!(
        "Calls a tool that is not in your list, with the name and the arguments that `{FIND}` has given you. It answers \
         as if you had called that tool itself."
      ),
      parameters: json!({
        "type": "object",
        "properties": {
          "name": {"type": "string", "description": "The name of the tool."},
          "arguments": {
            "type": "object",
            "properties": {},
            "additionalProperties": true,
            "description": "The arguments of that tool, as an object.",
          },
        },
        "required": ["name", "arguments"],
        "additionalProperties": false,
      }),
    }
  }

  /// Not reached: the door has put the tool that is [`meant`] in its place before it looks for it.
  fn plan(&self, _call: &Call) -> Result<Plan, String> {
    Err(not_itself())
  }
}

/// The answer of `find_tools`.
fn find(query: &str, most: usize, tools: Vec<ToolDefinition>) -> Answer {
  let mut found = named(query, &tools).unwrap_or_default();
  // Whoever gives names wants all of them, and no other one described. Still, `schedule` may be a name and also just a
  // word, so what else fits is at least named.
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
    // The first is given whole however long it is. Were it not on demand, every request would carry it.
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

/// The tools with these exact names, if the query is nothing but names.
fn named(query: &str, tools: &[ToolDefinition]) -> Option<Vec<ToolDefinition>> {
  let names = query.split(|char: char| char.is_whitespace() || ",`\"'".contains(char));
  let mut found: Vec<ToolDefinition> = Vec::new();
  for name in names.filter(|name| !name.is_empty()) {
    let tool = tools.iter().find(|tool| tool.name.eq_ignore_ascii_case(name))?;
    if !found.iter().any(|found| found.name == tool.name) {
      found.push(tool.clone());
    }
  }
  Some(found).filter(|found| !found.is_empty())
}

/// The tools that have some of the words, the best first.
fn fitting(query: &str, tools: &[ToolDefinition]) -> Vec<ToolDefinition> {
  let says_something = |word: &String| !EMPTY_WORDS.contains(&word.as_str());
  // With nothing else to go by, a tool that is called `list_tools` is what they ask for.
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
    // A word that every tool of a server has says little.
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

/// In lower case. `createIssue` gives `create` and `issue`, and itself as well, for `iPhone` is one word.
fn words(text: &str) -> Vec<String> {
  let whole = text.split(|char: char| !char.is_alphanumeric());
  let words = whole.flat_map(|word| {
    let parts = parts(word);
    let itself = (parts.len() > 1).then_some(word);
    parts.into_iter().chain(itself)
  });
  words.map(str::to_lowercase).filter(|word| !word.is_empty()).collect()
}

/// Cut where a small letter is followed by a capital one.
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

/// How well one word fits a tool, from 0 to 4. `issues` fits `issue` as well, and `issue` fits `createIssue`.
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

/// `browser`, `worktree` and 12 more
fn names(tools: &[ToolDefinition]) -> String {
  let named = tools.iter().take(MOST_NAMES).map(|tool| format!("`{}`", tool.name));
  let mut names = named.collect::<Vec<_>>().join(", ");
  if tools.len() > MOST_NAMES {
    let _ = write!(names, " and {} more", tools.len() - MOST_NAMES);
  }
  names
}
