//! `find_tools`, and calling what it has found.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use simpleharness_core::question::Questions;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::change::Changes;
use simpleharness_core::tools::find_tools::{Finding, meant};
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::tool::{Act, Call, Plan, Shelf, Tool};
use simpleharness_core::tools::{Desk, Door, Setup, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tempfile::TempDir;

use crate::support::project::{call, refused, succeeds};

/// Answers with the call that reached it.
#[derive(Clone)]
struct Echo {
  name: String,
  description: String,
  on_demand: bool,
}

impl Tool for Echo {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: self.name.clone(),
      description: self.description.clone(),
      parameters: json!({"type": "object", "properties": {"of": {"const": self.name}}}),
    }
  }

  fn on_demand(&self) -> bool {
    self.on_demand
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let echo = format!("{} got call {} with {}", self.name, call.id, call.arguments);
    Ok(Plan {
      needs: Vec::new(),
      act: Act::look(move |_| Ok(echo.into())),
    })
  }
}

fn tool(name: &str, description: &str) -> Echo {
  Echo {
    name: name.into(),
    description: description.into(),
    on_demand: true,
  }
}

/// Tools that come and go, like those of a server of the person's.
#[derive(Clone, Default)]
struct Coming(Arc<Mutex<Vec<Echo>>>);

impl Shelf for Coming {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    let tools = self.0.lock().unwrap().clone();
    tools.into_iter().map(|tool| Arc::new(tool) as Arc<dyn Tool>).collect()
  }
}

/// A door as the runner makes it: an everyday tool, tools that come and go, and the shelf that searches both.
struct Chat {
  tools: Door,
  coming: Coming,
  folder: TempDir,
}

impl Chat {
  fn new(tools: Vec<Echo>) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let desk = Desk::open(Setup {
      workspace: folder.path().into(),
      trusted: Vec::new(),
      data: None,
      mode: Mode::Autopilot,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: Questions::new().0,
      changes: Changes::new().0,
    });
    let everyday: Vec<Arc<dyn Tool>> = vec![Arc::new(Echo {
      on_demand: false,
      ..tool("everyday", "Opens a page in the browser and creates an issue.")
    })];
    let coming = Coming(Arc::new(Mutex::new(tools)));
    let mut shelves: Vec<Arc<dyn Shelf>> = vec![Arc::new(everyday), Arc::new(coming.clone())];
    shelves.push(Arc::new(Finding::new(shelves.clone())));
    Self {
      tools: Door::new(desk.unwrap(), shelves),
      coming,
      folder,
    }
  }

  fn offered(&self) -> Vec<String> {
    let offered = self.tools.definitions().into_iter();
    offered.map(|tool| tool.name).collect()
  }

  async fn call(&self, tool: &str, arguments: Value) -> ToolAnswer {
    self.tools.call("tester", call(tool, arguments)).await
  }

  async fn find(&self, query: &str) -> String {
    succeeds(self.call("find_tools", json!({"query": query})).await)
  }

  /// The tool and the arguments of each record, and whether it failed.
  fn log(&self) -> Vec<(String, Value, bool)> {
    let log = std::fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    let records = log
      .lines()
      .map(|line| serde_json::from_str::<simpleharness_core::tools::log::Record>(line).unwrap());
    records
      .map(|record| (record.tool, record.arguments, record.failed))
      .collect()
  }
}

/// The person sees one way of calling a tool like the other, so the log alone can tell them apart.
#[tokio::test]
async fn find_tools_leave_in_the_log_how_a_tool_was_called() {
  let chat = Chat::new(some_tools());
  chat.call("browser", json!({})).await;
  chat.call("call_tool", json!({"name": "browser"})).await;
  chat.call("call_tool", json!({"name": "broswer"})).await;
  // This one means no other tool.
  chat.call("call_tool", json!({})).await;
  let log = std::fs::read_to_string(chat.folder.path().join("log.jsonl")).unwrap();
  let records: Vec<Value> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
  let ways: Vec<_> = records
    .iter()
    .map(|record| (record["tool"].as_str().unwrap(), record.get("through_call_tool")))
    .collect();
  let through = Some(&json!(true));
  assert_eq!(
    ways,
    [
      ("browser", None),
      ("browser", through),
      ("broswer", through),
      ("call_tool", None)
    ]
  );
}

/// The names of the tools that an answer describes, in its order.
fn described(answer: &str) -> Vec<&str> {
  answer.lines().filter_map(|line| line.strip_prefix("## ")).collect()
}

fn some_tools() -> Vec<Echo> {
  vec![
    tool(
      "tracker__add_comment",
      "Writes a comment below an issue in the tracker.",
    ),
    tool("tracker__createIssue", "Opens something new in the tracker."),
    tool("tracker__list_issues", "Lists what is open in the tracker."),
    tool("browser", "Opens a page, clicks, types and takes screenshots."),
    tool("schedule", "Starts a message later, or again and again."),
  ]
}

#[tokio::test]
async fn find_tools_searches_names_and_descriptions() {
  let chat = Chat::new(some_tools());
  let answer = chat.find("take a Screenshot").await;
  assert_eq!(described(&answer), ["browser"]);
  assert_eq!(
    answer,
    "Call what you need with `call_tool`, by its name and with its arguments.\n\n\
     ## browser\n\n\
     Opens a page, clicks, types and takes screenshots.\n\n\
     Arguments, as a JSON schema: {\"properties\":{\"of\":{\"const\":\"browser\"}},\"type\":\"object\"}\n"
  );

  // The word that is in most of them counts least, and the name counts more than the description.
  let answer = chat.find("create issues in the tracker").await;
  assert_eq!(
    described(&answer),
    ["tracker__createIssue", "tracker__list_issues", "tracker__add_comment"]
  );
  assert_eq!(
    described(&chat.find("comment on an issue").await)[0],
    "tracker__add_comment"
  );
  // Every one of them has an "a" in it.
  for nothing in ["a violin for the orchestra", "", " , "] {
    let answer = chat.find(nothing).await;
    assert!(answer.starts_with("No tool fits that."), "{nothing}: {answer}");
    assert!(answer.contains("`browser`, `schedule`"), "{answer}");
    assert!(!answer.contains("everyday"), "{answer}");
  }
}

#[tokio::test]
async fn find_tools_takes_words_that_say_little_if_there_are_no_others() {
  let mut tools = some_tools();
  tools.push(tool("registry__tools", "Lists what is installed."));
  let chat = Chat::new(tools);
  assert_eq!(described(&chat.find("tools").await), ["registry__tools"]);
  assert_eq!(described(&chat.find("the tool").await)[0], "registry__tools");
  assert_eq!(described(&chat.find("a browser tool").await), ["browser"]);
}

#[tokio::test]
async fn find_tools_gives_the_tools_with_exact_names() {
  let chat = Chat::new(some_tools());
  let describes = |answer: String, names: &[&str]| assert_eq!(described(&answer), names, "{answer}");
  describes(chat.find("tracker__list_issues").await, &["tracker__list_issues"]);
  describes(
    chat.find("`schedule`, Browser schedule").await,
    &["schedule", "browser"],
  );
  let one = json!({"query": "schedule,browser", "max_results": 1});
  describes(succeeds(chat.call("find_tools", one).await), &["schedule", "browser"]);
  // One of them is no name, so these are words.
  describes(chat.find("schedule message").await, &["schedule"]);
}

/// A name can be an ordinary word, and then the search may have meant another tool.
#[tokio::test]
async fn find_tools_names_what_fits_beside_an_exact_name() {
  let mut tools = some_tools();
  tools.push(tool("calendar__create_event", "Schedules a meeting."));
  let chat = Chat::new(tools);
  let answer = chat.find("schedule").await;
  assert_eq!(described(&answer), ["schedule"]);
  assert!(
    answer.contains("[These fit too: `calendar__create_event`. "),
    "{answer}"
  );
  // Neither is named again as one that fits too.
  let answer = chat.find("schedule, calendar__create_event").await;
  assert_eq!(described(&answer), ["schedule", "calendar__create_event"]);
  assert!(
    !answer.contains("fit too: `schedule`") && !answer.contains(", `schedule`"),
    "{answer}"
  );
}

#[tokio::test]
async fn find_tools_finds_the_words_in_a_camel_case_name() {
  let mut tools = some_tools();
  tools.push(tool("simulator", "Runs an app on an iPhone."));
  let chat = Chat::new(tools);
  for query in ["issue", "issues", "Issues"] {
    let answer = chat.find(query).await;
    let mut found = described(&answer);
    found.sort_unstable();
    assert_eq!(
      found,
      ["tracker__add_comment", "tracker__createIssue", "tracker__list_issues"],
      "{query}"
    );
  }
  assert_eq!(described(&chat.find("createIssues").await)[0], "tracker__createIssue");
  // Such a word is still found as a whole.
  for query in ["iphone", "iPhone"] {
    assert_eq!(described(&chat.find(query).await), ["simulator"], "{query}");
  }
}

#[tokio::test]
async fn find_tools_describes_a_few_and_names_the_others() {
  let many = (1..=70).map(|number| tool(&format!("shop__order_{number}"), "Does something with an order."));
  let chat = Chat::new(many.collect());
  let answer = chat.find("order").await;
  assert_eq!(described(&answer).len(), 5);
  assert!(answer.contains("[These fit too: `shop__order_6`, "), "{answer}");
  assert!(answer.contains("`shop__order_55` and 15 more."), "{answer}");

  let most = |most: Value| chat.call("find_tools", json!({"query": "order", "max_results": most}));
  assert_eq!(described(&succeeds(most(json!(2)).await)).len(), 2);
  assert_eq!(described(&succeeds(most(json!(1000)).await)).len(), 20);
  refused(most(json!(0)).await, "`max_results` has to be 1 or more, not 0.");
  refused(
    chat.call("find_tools", json!({"words": "order"})).await,
    "unknown field `words`",
  );
  let find = &chat.tools.definitions()[1];
  assert!(
    find.description.contains("`shop__order_50` and 20 more."),
    "{}",
    find.description
  );

  // Long descriptions end it sooner, but never before the first.
  let long = "ä".repeat(40_000);
  let names = ["one", "two", "three"];
  let long = Chat::new(names.iter().map(|name| tool(name, &format!("order {long}"))).collect());
  let answer = long.find("order").await;
  assert_eq!(described(&answer), ["one"]);
  assert!(answer.ends_with("[These fit too: `two`, `three`. Search for one by its name to see its arguments.]\n"));
}

#[tokio::test]
async fn find_tools_is_offered_while_there_is_something_to_find() {
  let chat = Chat::new(Vec::new());
  assert_eq!(chat.offered(), ["everyday"]);
  refused(
    chat.call("find_tools", json!({"query": "x"})).await,
    "There is no tool `find_tools`",
  );

  chat.coming.0.lock().unwrap().push(tool("browser", "Opens a page."));
  assert_eq!(chat.offered(), ["everyday", "find_tools", "call_tool"]);
  let find = &chat.tools.definitions()[1];
  assert!(find.description.contains("`browser`") && !find.description.contains("everyday"));

  chat.coming.0.lock().unwrap().clear();
  assert_eq!(chat.offered(), ["everyday"]);
}

#[tokio::test]
async fn find_tools_lets_the_found_tool_be_called() {
  let chat = Chat::new(some_tools());
  let given = json!({"name": "browser", "arguments": {"url": "http://localhost", "deep": {"name": [1, null]}}});
  let answer = succeeds(chat.call("call_tool", given.clone()).await);
  assert_eq!(answer, format!("browser got call 1 with {}", given["arguments"]));
  for none in [
    json!({"name": "schedule"}),
    json!({"name": "schedule", "arguments": null}),
  ] {
    assert_eq!(
      succeeds(chat.call("call_tool", none).await),
      "schedule got call 1 with {}"
    );
  }
  let of_browser = ("browser".to_owned(), given["arguments"].clone(), false);
  let of_schedule = ("schedule".to_owned(), json!({}), false);
  assert_eq!(chat.log(), [of_browser, of_schedule.clone(), of_schedule]);

  // The door asks the person about what this gives.
  let through = ToolCall {
    id: "call-7".into(),
    ..call("call_tool", given.clone())
  };
  let itself = ToolCall {
    id: "call-7".into(),
    ..call("browser", given["arguments"].clone())
  };
  assert_eq!(meant(through), Ok(itself.clone()));
  assert_eq!(meant(itself.clone()), Ok(itself));
}

#[tokio::test]
async fn find_tools_says_what_is_wrong_with_a_call_through_call_tool() {
  let chat = Chat::new(some_tools());
  let itself = json!({"name": "call_tool", "arguments": {"name": "browser", "arguments": {}}});
  for (arguments, because) in [
    (
      itself,
      "`call_tool` cannot call itself. Give the name and the arguments of the tool you want",
    ),
    (json!({"arguments": {}}), "missing field `name`"),
    (
      json!({"name": "browser", "url": "http://localhost"}),
      "unknown field `url`",
    ),
    (
      json!({"name": "browser", "arguments": "{\"url\": 1}"}),
      "`arguments` has to be an object, not a string.",
    ),
    (json!("browser"), "The arguments have to be a JSON object"),
  ] {
    refused(chat.call("call_tool", arguments.clone()).await, because);
    assert_eq!(chat.log().last(), Some(&("call_tool".into(), arguments, true)));
  }

  // The log shows what was wanted, and the answer where to look.
  let none = chat
    .call("call_tool", json!({"name": "broswer", "arguments": {}}))
    .await;
  refused(none.clone(), "There is no tool `broswer`");
  refused(none, "`find_tools`");
  assert_eq!(chat.log().last(), Some(&("broswer".into(), json!({}), true)));
}
