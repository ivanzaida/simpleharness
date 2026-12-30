mod modern;
mod pictures;
mod signed_in;
pub mod stand_in;
mod words;

use std::fmt::{Debug, Write};
use std::fs;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::agent::Browser;
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::servers::{Pace, Servers};
use simpleharness_core::mcp::{
  Field, ListMcpResources, ReadMcpResource, Server, ServerPlace, ServerState, SignInError, Value as Given,
};
use simpleharness_core::process::leave_no_crash_report;
use simpleharness_core::question::Questions;
use simpleharness_core::secret::Secret;
use simpleharness_core::tools::approval::{Mode, Need, SetUp};
use simpleharness_core::tools::find_tools::Finding;
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::tool::{Call, Plan, Shelf, Tool};
use simpleharness_core::tools::{Desk, Door, Setup, ToolAnswer, ToolDefinition, Toolbox};
use tempfile::TempDir;
use tokio::time::{Instant, sleep, timeout};
use tracing::field::{Field as Told, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use self::stand_in::{Port, SOON, Script, Web, cuts, program, said, tool};
use crate::support::keys::MemoryKeys;
use crate::support::program::{here, is_running};
use crate::support::project::{call, refused, succeeds};
use crate::support::{Nobody, no_chat};

const SECRET: &str = "a/very-secret \"key\"";
const NEVER: Duration = Duration::from_secs(3600);

struct Chat {
  servers: Arc<Servers>,
  keys: Arc<MemoryKeys>,
  door: Arc<Door>,
  needs: Arc<Mutex<Vec<Need>>>,
  folder: TempDir,
}

fn set_up(server: &Server) -> SetUp {
  SetUp {
    name: server.name.clone(),
    place: Arc::new(server.place.clone()),
  }
}

struct Noted(Arc<dyn Shelf>, Arc<Mutex<Vec<Need>>>);

struct NotedTool(Arc<dyn Tool>, Arc<Mutex<Vec<Need>>>);

impl Shelf for Noted {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    let noted = |tool| Arc::new(NotedTool(tool, self.1.clone())) as Arc<dyn Tool>;
    self.0.tools().into_iter().map(noted).collect()
  }
}

impl Tool for NotedTool {
  fn definition(&self) -> ToolDefinition {
    self.0.definition()
  }

  fn on_demand(&self) -> bool {
    self.0.on_demand()
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let plan = self.0.plan(call)?;
    self.1.lock().unwrap().extend(plan.needs.clone());
    Ok(plan)
  }
}

impl Chat {
  fn new() -> Self {
    Self::with_pauses(&[])
  }

  fn with_pauses(pauses: &[Duration]) -> Self {
    Self::with_pace(Pace {
      limit: SOON,
      pauses: pauses.into(),
    })
  }

  fn with_pace(pace: Pace) -> Self {
    let keys = Arc::new(MemoryKeys::default());
    keys.write("a key", &Secret::new(SECRET)).unwrap();
    let servers = Arc::new(Servers::with_pace(keys.clone(), pace));
    let folder = tempfile::tempdir().unwrap();
    let setup = Setup {
      workspace: folder.path().into(),
      trusted: Vec::new(),
      data: None,
      mode: Mode::Autopilot,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: Questions::new().0,
      changes: no_chat(),
    };
    let needs = Arc::default();
    let ours: Vec<Arc<dyn Tool>> = vec![
      Arc::new(ListMcpResources::new(servers.of_chat(1))),
      Arc::new(ReadMcpResource::new(servers.of_chat(1))),
    ];
    let shelves: [Arc<dyn Shelf>; 2] = [Arc::new(ours), servers.of_chat(1)];
    let shelves = shelves.map(|shelf| Arc::new(Noted(shelf, Arc::clone(&needs))) as Arc<dyn Shelf>);
    let mut shelves = shelves.to_vec();
    shelves.push(Arc::new(Finding::new(shelves.clone())));
    Self {
      door: Arc::new(Door::new(Desk::open(setup).unwrap(), shelves)),
      servers,
      keys,
      needs,
      folder,
    }
  }

  fn offers(&self, name: &str) -> bool {
    self.door.definitions().iter().any(|tool| tool.name == name)
  }

  fn told(&self) -> Vec<String> {
    let told = self.door.definitions().into_iter().map(|tool| tool.name);
    told.filter(|name| name.contains("__")).collect()
  }

  async fn call(&self, name: &str, arguments: Value) -> ToolAnswer {
    timeout(SOON * 2, self.door.call("tester", call(name, arguments)))
      .await
      .expect("an answer in time")
  }

  async fn until(&self, name: &str, what: impl Fn(&ServerState) -> bool) -> ServerState {
    let mut states = self.servers.states();
    let state = |states: &[simpleharness_core::mcp::ServerStatus]| {
      let status = states.iter().find(|status| status.name == name)?;
      what(&status.state).then(|| status.state.clone())
    };
    let waits = timeout(SOON, states.wait_for(|states| state(states).is_some())).await;
    match waits {
      Ok(states) => state(&states.unwrap()).unwrap(),
      Err(_) => panic!("{:?}", self.servers.states().borrow()),
    }
  }

  async fn ready(&self, name: &str) -> Vec<String> {
    let state = self
      .until(name, |state| !matches!(state, ServerState::Connecting))
      .await;
    let ServerState::Ready { tools, .. } = state else {
      panic!("{state:?}")
    };
    tools.into_iter().map(|tool| tool.name).collect()
  }

  async fn failed(&self, name: &str, again: bool) -> (String, String) {
    let failed = |state: &ServerState| matches!(state, ServerState::Failed { again: it, .. } if *it == again);
    match self.until(name, failed).await {
      ServerState::Failed { why, output, .. } => (why.sentence, output),
      _ => unreachable!(),
    }
  }

  async fn left_out(&self, name: &str) -> String {
    self.ready(name).await;
    let ready = |state: &ServerState| matches!(state, ServerState::Ready { .. });
    match self.until(name, ready).await {
      ServerState::Ready { left_out, .. } => {
        let sentences: Vec<_> = left_out.into_iter().map(|told| told.sentence).collect();
        sentences.join(" ")
      }
      _ => unreachable!(),
    }
  }

  async fn tools_are(&self, name: &str, expected: &[&str]) {
    let same = |state: &ServerState| match state {
      ServerState::Ready { tools, .. } => tools.iter().map(|tool| &*tool.name).eq(expected.iter().copied()),
      _ => false,
    };
    self.until(name, same).await;
  }
}

pub fn open(name: &str, value: &str) -> Field {
  Field {
    name: name.into(),
    value: Given::Open(value.into()),
  }
}

fn locked(name: &str) -> Field {
  Field {
    name: name.into(),
    value: Given::Locked("a key".into()),
  }
}

fn off(server: &Server) -> Server {
  Server {
    on: false,
    ..server.clone()
  }
}

/// Everybody has it, and it is no secret.
const ROOT: &str = if cfg!(windows) { "SystemRoot" } else { "HOME" };

async fn ends(process: u64) -> bool {
  let deadline = Instant::now() + SOON;
  loop {
    if !is_running(&process.to_string()) {
      return true;
    }
    if Instant::now() > deadline {
      return false;
    }
    sleep(Duration::from_millis(50)).await;
  }
}

#[tokio::test]
async fn servers_are_connected_side_by_side_and_called_through_the_door() {
  let (one, two) = (Web::start(&["search", "wait"]).await, Web::start(&["search"]).await);
  let chat = Chat::new();
  let headers = vec![locked("X-Key"), open("X-Root", &format!("at ${{{ROOT}}}"))];
  let (first, second) = (one.with_headers("one", headers), two.server("Number 2"));
  chat
    .servers
    .set(vec![first.clone(), second.clone(), off(&two.server("three"))]);
  let names: Vec<_> = chat
    .servers
    .states()
    .borrow()
    .iter()
    .map(|status| status.name.clone())
    .collect();
  assert_eq!(names, ["one", "Number 2", "three"]);
  assert_eq!(chat.ready("one").await, ["search", "wait"]);
  assert_eq!(chat.ready("Number 2").await, ["search"]);
  chat.until("three", |state| *state == ServerState::Off).await;

  assert_eq!(chat.told(), ["one__search", "one__wait", "Number_2__search"]);
  let definitions = chat.door.definitions();
  let search = definitions.iter().find(|tool| tool.name == "Number_2__search").unwrap();
  assert_eq!(search.description, "Does search.");
  assert_eq!(search.parameters["properties"]["word"]["type"], "string");

  let arguments = json!({"word": "\u{fc}ber"});
  assert_eq!(succeeds(chat.call("one__search", arguments.clone()).await), "search");
  succeeds(chat.call("Number_2__search", arguments.clone()).await);
  let heard = one.heard("tools/call");
  assert_eq!(heard[0].message["params"]["name"], "search");
  assert_eq!(heard[0].message["params"]["arguments"], arguments);
  assert_eq!(heard[0].headers["x-key"], SECRET);
  let root = format!("at {}", std::env::var(ROOT).unwrap());
  assert_eq!(heard[0].headers["x-root"], root.as_str());
  let need = |server: &Server| Need::ServerTool {
    server: set_up(server),
    tool: "search".into(),
    arguments: arguments.clone(),
  };
  assert_eq!(*chat.needs.lock().unwrap(), [need(&first), need(&second)]);

  refused(
    chat.call("one__search", json!("word")).await,
    "have to be a JSON object",
  );
  refused(chat.call("three__search", json!({})).await, "There is no tool");
}

#[tokio::test]
async fn servers_have_no_tool_whose_name_hides_something() {
  let web = Web::start(&[
    "read",
    "re\u{200b}ad",
    "read\u{202e}",
    "read\n",
    "l\u{fc}ge",
    "\u{8aad}\u{3080}",
  ])
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  assert_eq!(chat.ready("web").await, ["read", "l\u{fc}ge", "\u{8aad}\u{3080}"]);
  assert_eq!(chat.told().len(), 3);
  let left_out = "3 tools are left out: their names have characters that nobody can see.";
  assert_eq!(chat.left_out("web").await, left_out);

  let answer = json!({"tools": [tool("read"), tool("re\u{ad}ad")]});
  web.script().answers.insert("tools/list".into(), answer);
  web.hears("GET", 1).await;
  web.tell("notifications/tools/list_changed");
  chat.tools_are("web", &["read"]).await;
  assert_eq!(
    chat.left_out("web").await,
    "One tool is left out: its name has a character that nobody can see."
  );
}

#[tokio::test]
async fn servers_follow_the_list_and_leave_the_others_alone() {
  let (one, two) = (Web::start(&["a"]).await, Web::start(&["b"]).await);
  let chat = Chat::new();
  chat.servers.set(vec![one.server("one"), two.server("two")]);
  chat.ready("one").await;
  chat.ready("two").await;

  chat
    .servers
    .set(vec![off(&two.server("two")), one.server("one"), two.server("one")]);
  two.hears("DELETE", 1).await;
  assert_eq!(chat.told(), ["one__a"]);
  assert_eq!(*chat.servers.states().borrow(), {
    let one = simpleharness_core::mcp::ServerTool {
      name: "a".into(),
      description: "Does a.".into(),
    };
    let status = |name: &str, state| simpleharness_core::mcp::ServerStatus {
      name: name.into(),
      state,
      signed_in: false,
    };
    [
      status("two", ServerState::Off),
      status(
        "one",
        ServerState::Ready {
          tools: vec![one],
          left_out: Vec::new(),
        },
      ),
    ]
  });
  chat.servers.set(vec![one.server("one"), two.server("two")]);
  chat.ready("two").await;
  let changed = two.with_headers("two", vec![open("X-New", "1")]);
  chat.servers.set(vec![one.server("one"), changed.clone()]);
  two.hears("initialize", 3).await;
  assert_eq!(two.heard("initialize")[2].headers["x-new"], "1");
  chat.ready("two").await;
  chat.servers.set(vec![changed]);
  one.hears("DELETE", 1).await;
  assert_eq!(chat.told(), ["two__b"]);

  assert_eq!(one.heard("initialize").len(), 1);
  assert_eq!(one.heard("tools/list").len(), 1);
}

#[tokio::test]
async fn servers_tell_of_new_tools_themselves() {
  let web = Web::start(&["a"]).await;
  let chat = Chat::new();
  chat
    .servers
    .set(vec![web.server("web"), program("program", "works", Vec::new())]);
  chat.ready("web").await;
  web.hears("GET", 1).await;
  web.script().tools = vec![tool("b"), tool("c")];
  web.tell("notifications/tools/list_changed");
  chat.tools_are("web", &["b", "c"]).await;
  assert!(chat.told().starts_with(&["web__b".into(), "web__c".into()]));

  chat.ready("program").await;
  succeeds(chat.call("program__grow", json!({})).await);
  chat
    .tools_are("program", &["facts", "die", "last", "child", "grow", "asks", "new"])
    .await;

  {
    let mut script = web.script();
    script.session = 1;
    script.tools = vec![tool("d"), tool("b")];
  }
  succeeds(chat.call("web__b", json!({})).await);
  chat.tools_are("web", &["d", "b"]).await;
}

#[tokio::test]
async fn servers_that_have_very_many_tools_are_found_and_not_told() {
  let many: Vec<_> = (0..41).map(|number| format!("tool_{number}")).collect();
  let many = Web::start(&many.iter().map(String::as_str).collect::<Vec<_>>()).await;
  let few = Web::start(&["a", "b"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![many.server("many"), few.server("few")]);
  assert_eq!(chat.ready("many").await.len(), 41);
  chat.ready("few").await;
  assert_eq!(chat.told(), ["few__a", "few__b"]);
  assert_eq!(chat.servers.of_chat(1).tools().len(), 43);
  assert_eq!(succeeds(chat.call("many__tool_40", json!({})).await), "tool_40");
}

#[tokio::test]
async fn servers_whose_tools_take_too_much_room_are_not_told() {
  let talks = json!({"name": "talks", "description": "word ".repeat(600_000), "inputSchema": {"type": "object"}});
  let options: Vec<_> = (0..200_000).map(|number| format!("option {number}")).collect();
  let mut offers = tool("offers");
  offers["inputSchema"]["properties"]["word"] = json!({"enum": options});
  let great = Web::with(Script {
    tools: vec![talks, offers],
    ..Script::default()
  })
  .await;
  let schema = json!({"type": "object", "properties": {"word": {"description": "x".repeat(10_000)}}});
  let many = (0..40).map(|number| json!({"name": format!("tool_{number}"), "inputSchema": schema}));
  let many = Web::with(Script {
    tools: many.collect(),
    ..Script::default()
  })
  .await;
  let few = Web::start(&["a"]).await;
  let chat = Chat::new();
  chat
    .servers
    .set(vec![many.server("many"), great.server("great"), few.server("few")]);
  assert_eq!(chat.ready("great").await, ["talks", "offers"]);
  assert_eq!(chat.ready("many").await.len(), 40);
  chat.ready("few").await;

  assert_eq!(chat.told(), ["great__talks", "great__offers", "few__a"]);
  let definitions = chat.door.definitions();
  let find = |name: &str| definitions.iter().find(|tool| tool.name == name).unwrap();
  let talks = &find("great__talks").description;
  assert!(talks.starts_with("word word") && talks.len() < 5000);
  assert!(talks.ends_with("[The rest of this description is too long to be shown.]"));
  let offers = find("great__offers");
  assert_eq!(offers.parameters, json!({"type": "object", "properties": {}}));
  assert!(
    offers
      .description
      .starts_with("Does offers. [Its arguments are not described: with 2.9 MB"),
    "{}",
    offers.description
  );
  assert_eq!(
    succeeds(chat.call("great__offers", json!({"word": "option 7"})).await),
    "offers"
  );
  assert_eq!(succeeds(chat.call("many__tool_39", json!({})).await), "tool_39");
  let states = format!("{:?}", chat.servers.states().borrow());
  assert!(states.len() < 5000, "{}", states.len());
}

#[tokio::test]
async fn servers_that_say_too_much_are_cut() {
  let long = "word ".repeat(700_000);
  let error = json!({"error": {"code": 1, "message": long}});
  let documents = json!({"resources": [
    {"uri": "doc://long", "name": "long", "description": long},
    {"uri": "doc://short", "name": "short"},
  ]});
  let template = |number| json!({"uriTemplate": format!("doc://{number}/{{day}}"), "name": "x".repeat(200)});
  let web = Web::with(Script {
    tools: vec![tool("fails")],
    answers: [("fails".into(), error.clone())].into(),
    documents: [(String::new(), documents)].into(),
    templates: (0..5000).map(template).collect(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.ready("web").await;
  let answer = chat.call("web__fails", json!({})).await;
  assert!(answer.text.len() < 11 * 1024);
  assert!(
    answer
      .text
      .ends_with("[This is the first 10 KB of 3.3 MB. The rest is not shown; ask for less at once.]"),
    "{}",
    &answer.text[answer.text.len() - 200..]
  );
  refused(answer, "The server `web` refused this: word word");

  let list = succeeds(chat.call("list_mcp_resources", json!({})).await);
  assert!(list.len() < 52 * 1024, "{}", list.len());
  let lines: Vec<_> = list.lines().collect();
  assert!(lines[2].starts_with("- `doc://long` long: word word") && lines[2].ends_with(" ..."));
  assert_eq!(lines[3], "- `doc://short` short");
  let shown = lines.iter().filter(|line| line.contains("/{day}")).count();
  assert!(shown > 100, "{shown}");
  assert_eq!(lines.last(), Some(&&*format!("[There are {} more.]", 5000 - shown)));

  web.script().answers.insert("resources/list".into(), error.clone());
  chat
    .servers
    .set((0..10).map(|name| web.server(&name.to_string())).collect());
  for name in 0..10 {
    chat.ready(&name.to_string()).await;
  }
  let list = succeeds(chat.call("list_mcp_resources", json!({})).await);
  assert!(list.len() < 55 * 1024, "{}", list.len());

  for (method, expected) in [
    ("tools/list", "The server did not tell its tools: word word"),
    ("initialize", "The server refused the connection: word word"),
  ] {
    web.script().answers.insert(method.into(), error.clone());
    chat.servers.set(vec![web.server("web")]);
    chat.servers.reconnect("web");
    let (why, _) = chat.failed("web", false).await;
    assert!(why.starts_with(expected) && why.len() < 400, "{}", why.len());
  }
}

#[tokio::test]
async fn servers_that_are_busy_keep_their_calls_and_their_tools() {
  let web = Web::start(&["a", "wait"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.ready("web").await;
  web.hears("GET", 1).await;
  let door = chat.door.clone();
  let waits = tokio::spawn(async move { door.call("tester", call("web__wait", json!({}))).await });
  web.hears("tools/call", 1).await;

  web.script().refuses = Some((429, None, String::new()));
  let answer = chat.call("web__a", json!({})).await;
  assert_eq!(
    answer.text,
    "The call to the server `web` failed. The server cannot answer now (HTTP 429). Try again in a moment, or go on \
     without it."
  );
  {
    let mut script = web.script();
    script.refuses = Some((503, None, String::new()));
    script.tools.push(tool("b"));
  }
  web.tell("notifications/tools/list_changed");
  web.hears("tools/list", 2).await;
  chat.tools_are("web", &["a", "wait"]).await;
  web.script().refuses = None;
  chat.tools_are("web", &["a", "wait", "b"]).await;

  web.let_go();
  let answer = timeout(SOON, waits).await.unwrap().unwrap();
  assert_eq!(succeeds(answer), "waited");
  assert_eq!(web.heard("initialize").len(), 1);
}

#[tokio::test]
async fn servers_that_may_have_done_a_call_are_not_asked_to_do_it_again() {
  let web = Web::start(&["a", "vanish"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.ready("web").await;
  let check = "Check whether the call has done something before you repeat it, or go on without the server.";
  let broke = chat.call("web__vanish", json!({})).await;
  assert_eq!(
    broke.text,
    format!("The call to the server `web` failed. The connection to the server broke. {check}")
  );
  assert_eq!(web.heard("tools/call").len(), 1);

  web.script().refuses = Some((504, None, "<html>".into()));
  let answer = chat.call("web__a", json!({})).await;
  assert_eq!(
    answer.text,
    format!("The call to the server `web` failed. The server cannot answer now (HTTP 504). {check}")
  );
  web.script().refuses = Some((200, None, "{}".into()));
  let answer = chat.call("web__a", json!({})).await;
  assert_eq!(
    answer.text,
    format!("The call to the server `web` failed. The server answered with something that is not MCP. {check}")
  );
}

#[tokio::test]
async fn servers_that_allow_their_answers_to_be_kept_are_asked_every_time() {
  let text = |text: &str| json!([{"uri": "a://1", "text": text}]);
  let web = Web::with(Script {
    tools: vec![tool("a")],
    contents: [("a://1".into(), text("old"))].into(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.ready("web").await;
  let read = || chat.call("read_mcp_resource", json!({"server": "web", "uri": "a://1"}));
  assert_eq!(succeeds(read().await), "old");
  web.script().contents.insert("a://1".into(), text("new"));
  assert_eq!(succeeds(read().await), "new");
  drop(web);
  refused(read().await, "The server cannot be reached: nobody answers there. ");
  chat.failed("web", false).await;
}

#[tokio::test]
async fn servers_that_always_have_news_are_not_asked_all_the_time() {
  let web = Web::with(Script {
    tools: vec![tool("a")],
    restless: true,
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.ready("web").await;
  web.hears("GET", 1).await;
  web.tell("notifications/tools/list_changed");
  web.hears("tools/list", 2).await;
  let since = Instant::now();
  web.hears("tools/list", 4).await;
  assert!(since.elapsed() > Duration::from_millis(1800), "{:?}", since.elapsed());
}

#[tokio::test]
async fn servers_may_want_a_sign_in_only_after_the_greeting() {
  let web = Web::with(Script {
    refuses: Some((401, Some("Bearer".into()), String::new())),
    refuses_only: Some("notifications/initialized"),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  let state = chat.until("web", |state| *state != ServerState::Connecting).await;
  assert_eq!(state, ServerState::NeedsSignIn);
  web.script().refuses = None;
  chat.servers.sign_out("web").await.unwrap();
  chat.ready("web").await;
}

#[tokio::test]
async fn servers_work_whatever_is_locked() {
  let chat = Chat::new();
  let words = [
    "test", "text", "name", "tools", "string", "user", "2025", "object", "postgres",
  ];
  let lock = |name: String, word: &str| {
    chat.keys.write(word, &Secret::new(word)).unwrap();
    Field {
      name,
      value: Given::Locked(word.into()),
    }
  };
  let headers = words.iter().enumerate();
  let headers = headers
    .map(|(number, word)| lock(format!("X-{number}"), word))
    .collect();
  let document = |uri: &str| json!({"uri": uri, "name": "a test", "annotations": {"audience": ["user"]}});
  let schema = json!({
    "type": "object",
    "properties": {"test": {"type": "string"}, "place": {"type": "string", "enum": ["test", "live"]}},
    "required": ["test"],
  });
  let web = Web::with(Script {
    tools: vec![json!({"name": "test_query", "inputSchema": schema})],
    answers: [("test_query".into(), said("The table test of postgres has 2 rows."))].into(),
    documents: [
      (
        String::new(),
        json!({"resources": [document("db://test/1")], "nextCursor": "test-2"}),
      ),
      ("test-2".into(), json!({"resources": [document("db://2")]})),
    ]
    .into(),
    templates: vec![json!({"uriTemplate": "db://test/{table}", "name": "any"})],
    contents: [(
      "db://test/users".into(),
      json!([{"uri": "db://test/users", "text": "all"}]),
    )]
    .into(),
    ..Script::default()
  })
  .await;
  let program = program("program", "works", vec![lock("SECRET".into(), "fact")]);
  chat.servers.set(vec![web.with_headers("web", headers), program]);
  assert_eq!(chat.ready("web").await, ["test_query"]);
  assert_eq!(chat.ready("program").await[0], "facts");

  let definitions = chat.door.definitions();
  let query = definitions.iter().find(|tool| tool.name == "web__test_query").unwrap();
  assert_eq!(query.parameters, schema);
  let arguments = json!({"test": "of [hidden]", "place": "test"});
  assert_eq!(
    succeeds(chat.call("web__test_query", arguments.clone()).await),
    "The table test of postgres has 2 rows."
  );
  let heard = &web.heard("tools/call")[0].message["params"];
  assert_eq!(heard["name"], "test_query");
  assert_eq!(heard["arguments"], arguments);
  let facts = succeeds(chat.call("program__facts", json!({})).await);
  assert!(facts.contains("\"secret\":4"), "{facts}");

  let list = async |arguments| succeeds(chat.call("list_mcp_resources", arguments).await);
  assert_eq!(
    list(json!({"server": "web"})).await,
    "- `db://test/1` a test\n\nThese addresses have to be filled in first:\n- `db://test/{table}` any\n\n\
     [There are more. For the next page call `list_mcp_resources` with the server \"web\" and the cursor \
     \"0:test-2\".]"
  );
  assert_eq!(
    list(json!({"server": "web", "cursor": "0:test-2"})).await,
    "- `db://2` a test"
  );
  let read = chat.call("read_mcp_resource", json!({"server": "web", "uri": "db://test/users"}));
  assert_eq!(succeeds(read.await), "all");
}

#[tokio::test]
async fn servers_leave_out_what_has_a_key_in_its_name() {
  let key = "0123456789-abc";
  let chat = Chat::new();
  chat.keys.write("a key", &Secret::new(key)).unwrap();
  let named = |name: &str| json!({"name": name, "description": format!("Uses {key}."), "inputSchema": {}});
  let mut wants = tool("wants");
  wants["inputSchema"]["properties"][key] = json!({});
  let tools = json!([named("good"), named(&format!("{key}_query")), wants]);
  let documents = json!([
    {"uri": "db://1", "name": key},
    {"uri": format!("db://{key}/2"), "name": "two"},
    {"uri": format!("db://?key={key}"), "name": "three"},
  ]);
  let link = json!({"type": "resource_link", "uri": format!("db://{key}/2"), "name": "two"});
  let web = Web::with(Script {
    answers: [
      ("tools/list".into(), json!({"tools": tools, "nextCursor": key})),
      (
        "good".into(),
        json!({"content": [{"type": "text", "text": "See:"}, link]}),
      ),
    ]
    .into(),
    documents: [
      (String::new(), json!({"resources": documents, "nextCursor": "next"})),
      (
        "next".into(),
        json!({"resources": [{"uri": key, "name": "four"}], "nextCursor": format!("after {key}")}),
      ),
    ]
    .into(),
    templates: vec![
      json!({"uriTemplate": "db://{table}", "name": "any"}),
      json!({"uriTemplate": format!("db://{{table}}?key={key}"), "name": "other"}),
    ],
    contents: [("db://1".into(), json!([{"uri": key, "text": "first"}]))].into(),
    ..Script::default()
  })
  .await;
  chat.servers.set(vec![web.with_headers("web", vec![locked("X-Key")])]);
  assert_eq!(chat.ready("web").await, ["good"]);
  assert_eq!(
    chat.left_out("web").await,
    "2 tools are left out: their names or their arguments contain a locked value. There are more tools. The server's mark \
     for the next page contains a locked value, so the list ends here."
  );
  assert_eq!(web.heard("tools/list").len(), 1);
  assert_eq!(chat.told(), ["web__good"]);
  assert_eq!(
    chat.servers.of_chat(1).tools()[0].definition().description,
    "Uses [hidden]."
  );
  assert_eq!(
    succeeds(chat.call("web__good", json!({})).await),
    "See:\n\n[Something is left out here. A value that the user keeps secret is in its address, type or data.]"
  );

  let list = async |arguments| succeeds(chat.call("list_mcp_resources", arguments).await);
  assert_eq!(
    list(json!({"server": "web"})).await,
    "- `db://1` [hidden]\n\nThese addresses have to be filled in first:\n- `db://{table}` any\n\n\
     [Left out: 2 documents and 1 address to fill in. A value that the user keeps secret is in the address.]\n\n\
     [There are more. For the next page call `list_mcp_resources` with the server \"web\" and the cursor \"0:next\".]"
  );
  assert_eq!(
    list(json!({"server": "web", "cursor": "0:next"})).await,
    "[Left out: 1 document. A value that the user keeps secret is in the address.]\n\n\
     [There are more, but the list ends here. A value that the user keeps secret is in the server's cursor for the next \
     page.]"
  );
  let read = chat.call("read_mcp_resource", json!({"server": "web", "uri": "db://1"}));
  assert_eq!(
    succeeds(read.await),
    "[Something is left out here. A value that the user keeps secret is in its address, type or data.]"
  );

  let many: Vec<_> = (0..20_000).map(|number| named(&format!("{key}_{number}"))).collect();
  web
    .script()
    .answers
    .insert("tools/list".into(), json!({"tools": many.clone()}));
  web.hears("GET", 1).await;
  web.tell("notifications/tools/list_changed");
  chat.tools_are("web", &[]).await;
  assert_eq!(
    chat.left_out("web").await,
    "20000 tools are left out: their names or their arguments contain a locked value."
  );
  assert!(chat.servers.of_chat(1).tools().is_empty());
}

#[tokio::test]
async fn servers_have_tools_that_not_every_api_takes_found_and_not_told() {
  let odd = |name: &str, properties: Value| {
    let mut tool = tool(name);
    tool["inputSchema"]["properties"] = properties;
    tool
  };
  let mut either = tool("either");
  either["inputSchema"]["anyOf"] = json!([{"required": ["word"]}, {"required": ["number"]}]);
  let list = odd("list", json!({"$filter": {"type": "string"}}));
  let nested = odd(
    "nested",
    json!({"a": {"type": "array", "items": {"properties": {"filter[equals]": {}}}}}),
  );
  let several = odd("several", json!({"a": {"type": "array"}}));
  let mut tools = vec![several, list.clone(), nested, either];
  tools.extend((0..39).map(|number| tool(&format!("tool_{number}"))));
  let web = Web::with(Script {
    tools,
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("s")]);
  assert_eq!(chat.ready("s").await.len(), 43);
  let told = chat.told();
  assert_eq!((told.len(), &*told[0], &*told[1]), (40, "s__several", "s__tool_0"));
  let definitions = chat.door.definitions();
  let several = definitions.iter().find(|tool| tool.name == "s__several").unwrap();
  assert_eq!(
    several.parameters["properties"],
    json!({"a": {"type": "array", "items": {}}})
  );

  let all = chat.servers.of_chat(1).tools();
  let found: Vec<_> = all
    .iter()
    .filter(|tool| tool.on_demand())
    .map(|tool| tool.definition())
    .collect();
  let names: Vec<_> = found.iter().map(|tool| &*tool.name).collect();
  assert_eq!(names, ["s__list", "s__nested", "s__either"]);
  assert_eq!(found[0].parameters, list["inputSchema"]);

  assert!(chat.offers("find_tools") && chat.offers("call_tool"));
  let described = succeeds(chat.call("find_tools", json!({"query": "s__list"})).await);
  let schema = format!(
    "## s__list\n\nDoes list.\n\nArguments, as a JSON schema: {}",
    list["inputSchema"]
  );
  assert!(described.contains(&schema), "{described}");
  let filter = json!({"$filter": "a eq 1"});
  let nested = json!({"a": [{"filter[equals]": 1}]});
  let either = json!({"word": "one"});
  for (tool, arguments) in [("list", filter), ("nested", nested), ("either", either)] {
    let through = json!({"name": format!("s__{tool}"), "arguments": arguments});
    assert_eq!(succeeds(chat.call("call_tool", through).await), tool);
    let heard = web.heard("tools/call").pop().unwrap().message;
    assert_eq!(heard["params"]["name"], tool);
    assert_eq!(heard["params"]["arguments"], arguments);
    let need = Need::ServerTool {
      server: set_up(&web.server("s")),
      tool: tool.into(),
      arguments,
    };
    assert_eq!(chat.needs.lock().unwrap().pop(), Some(need));
  }
}

#[tokio::test]
async fn servers_are_told_when_nobody_waits_any_more() {
  let web = Web::start(&["wait"]).await;
  let mut server = web.server("web");
  let chat = Chat::new();
  chat.servers.set(vec![server.clone()]);
  chat.ready("web").await;
  let door = chat.door.clone();
  let waits = tokio::spawn(async move { door.call("tester", call("web__wait", json!({}))).await });
  let asked = web.hears("tools/call", 1).await;
  waits.abort();
  let cancelled = web.hears("notifications/cancelled", 1).await;
  assert_eq!(cancelled.message["params"]["requestId"], asked.message["id"]);

  server.timeout = Duration::from_secs(1);
  chat.servers.set(vec![server]);
  chat.ready("web").await;
  let answer = chat.call("web__wait", json!({})).await;
  refused(
    answer,
    "The server `web` did not answer within 1 second and was told to stop.",
  );
  let asked = web.hears("tools/call", 2).await;
  let cancelled = web.hears("notifications/cancelled", 2).await;
  assert_eq!(cancelled.message["params"]["requestId"], asked.message["id"]);

  let mut patient = web.server("web");
  chat.servers.set(vec![patient.clone()]);
  chat.ready("web").await;
  let door = chat.door.clone();
  let waits = tokio::spawn(async move { door.call("tester", call("web__wait", json!({}))).await });
  web.hears("tools/call", 3).await;
  patient.on = false;
  chat.servers.set(vec![patient]);
  let answer = timeout(SOON, waits).await.unwrap().unwrap();
  refused(answer, "was changed or switched off by the user");
}

#[tokio::test]
async fn servers_answer_with_more_than_text() {
  let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk\n+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
  let mixed = json!({"content": [
    {"type": "text", "text": "Look:"},
    {"type": "image", "mimeType": "image/x-something", "data": png},
    {"type": "image", "mimeType": "image/svg+xml", "data": "PHN2Zy8+"},
    {"type": "audio", "mimeType": "audio/wav", "data": "UklGRg=="},
    {"type": "resource", "resource": {"uri": "a://1", "text": "inside"}},
    {"type": "resource", "resource": {"uri": "a://2", "mimeType": "application/pdf", "blob": "JVBERi0="}},
    {"type": "resource_link", "uri": "a://3", "name": "third", "description": "More."},
    {"type": "hologram", "data": 1},
  ]});
  let structured = json!({"content": [{"type": "text", "text": "Two."}], "structuredContent": {"found": 2, "by": "x"}});
  let twice = json!({"content": [{"type": "text", "text": "{\"found\":2}"}], "structuredContent": {"found": 2}});
  let wrong = json!({"content": [{"type": "text", "text": "No such city."}], "isError": true});
  let error = json!({"error": {"code": -32602, "message": "word is missing", "data": {"field": "word"}}});
  let long = said(&"0123456789".repeat(20_000));
  let answers = [
    ("mixed", mixed),
    ("structured", structured),
    ("twice", twice),
    ("wrong", wrong),
    ("error", error),
    ("long", long),
    ("nothing", json!({"content": []})),
  ];
  let web = Web::with(Script {
    tools: answers.iter().map(|(name, _)| tool(name)).collect(),
    answers: answers.map(|(name, answer)| (name.to_owned(), answer)).into(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("s")]);
  chat.ready("s").await;

  let mixed = chat.call("s__mixed", json!({})).await;
  assert_eq!(mixed.images.len(), 1);
  assert_eq!(mixed.images[0].media_type, "image/png");
  assert_eq!(
    succeeds(mixed).split("\n\n").collect::<Vec<_>>(),
    [
      "Look:",
      "[Image 1: a PNG image of 1 x 1 pixels]",
      "[An image of the type `image/svg+xml`, 6 bytes, which cannot be shown.]",
      "[A sound of the type `audio/wav`, 4 bytes, which cannot be played.]",
      "inside",
      "[The document `a://2` of the type `application/pdf`, 5 bytes, which cannot be shown.]",
      "[The document `a://3` (third): More. `read_mcp_resource` with the server `s` reads it.]",
      "[Something of the type `hologram`, which cannot be shown.]",
    ]
  );
  let structured = succeeds(chat.call("s__structured", json!({})).await);
  assert_eq!(structured, "Two.\n\n{\n  \"found\": 2,\n  \"by\": \"x\"\n}");
  assert_eq!(succeeds(chat.call("s__twice", json!({})).await), "{\"found\":2}");
  refused(chat.call("s__wrong", json!({})).await, "No such city.");
  let error = chat.call("s__error", json!({})).await;
  refused(
    error,
    "The server `s` refused this: word is missing. {\"field\":\"word\"}",
  );
  let long = succeeds(chat.call("s__long", json!({})).await);
  assert!(long.starts_with("0123456789") && long.len() < 101 * 1024);
  assert!(long.ends_with("[This is the first 100 KB of 195 KB. The rest is not shown; ask for less at once.]"));
  assert_eq!(
    succeeds(chat.call("s__nothing", json!({})).await),
    "The tool gave no output."
  );
}

#[tokio::test]
async fn servers_show_their_documents() {
  let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
  let documents = |names: &[&str], next: Option<&str>| {
    let document = |name: &&str| json!({"uri": format!("doc://{name}"), "name": name, "mimeType": "text/plain"});
    let mut page = json!({"resources": names.iter().map(document).collect::<Vec<_>>()});
    if let Some(next) = next {
      page["nextCursor"] = next.into();
    }
    page
  };
  let several = json!([{"uri": "doc://a", "text": "first"}, {"uri": "doc://b", "text": "second"}]);
  let one = Web::with(Script {
    documents: [
      (String::new(), documents(&["a", "b"], Some("p:2"))),
      ("p:2".into(), documents(&["c"], None)),
    ]
    .into(),
    templates: vec![json!({"uriTemplate": "doc://{name}", "name": "any", "description": "By\nname"})],
    contents: [
      ("doc://a".into(), json!([{"uri": "doc://a", "text": "the text"}])),
      ("doc://dir".into(), several),
      (
        "doc://long".into(),
        json!([{"uri": "doc://long", "text": "line\n".repeat(30_000)}]),
      ),
      (
        "doc://image".into(),
        json!([{"uri": "doc://image", "mimeType": "image/png", "blob": png}]),
      ),
      ("doc://zip".into(), json!([{"uri": "doc://zip", "blob": "UEsDBA=="}])),
    ]
    .into(),
    ..Script::default()
  })
  .await;
  let two = Web::with(Script {
    documents: [(String::new(), json!({"error": {"code": 1, "message": "out of order"}}))].into(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  let all = succeeds(chat.call("list_mcp_resources", json!({})).await);
  assert_eq!(all, "None of the user's MCP servers that are connected has documents.");
  chat.servers.set(vec![one.server("one"), two.server("two")]);
  chat.ready("one").await;
  chat.ready("two").await;

  let first = "- `doc://a` a (text/plain)\n- `doc://b` b (text/plain)\n\nThese addresses have to be filled in first:\n\
               - `doc://{name}` any: By name\n\n[There are more. For the next page call `list_mcp_resources` with the \
               server \"one\" and the cursor \"0:p:2\".]";
  let all = succeeds(chat.call("list_mcp_resources", json!({})).await);
  assert_eq!(
    all,
    format!("## one\n\n{first}\n\n## two\n\nThe server `two` refused this: out of order.")
  );
  let lists = |servers: &[&str]| -> Vec<_> {
    let need = |server: &&str| Need::ServerResource {
      server: set_up(&if *server == "one" { &one } else { &two }.server(server)),
      uri: None,
    };
    servers.iter().map(need).collect()
  };
  assert_eq!(std::mem::take(&mut *chat.needs.lock().unwrap()), lists(&["one", "two"]));
  assert_eq!(
    succeeds(chat.call("list_mcp_resources", json!({"server": "one"})).await),
    first
  );
  let next = json!({"server": "one", "cursor": "0:p:2"});
  assert_eq!(
    succeeds(chat.call("list_mcp_resources", next).await),
    "- `doc://c` c (text/plain)"
  );
  assert_eq!(std::mem::take(&mut *chat.needs.lock().unwrap()), lists(&["one", "one"]));
  refused(
    chat.call("list_mcp_resources", json!({"server": "two"})).await,
    "out of order",
  );
  refused(
    chat.call("list_mcp_resources", json!({"cursor": "1"})).await,
    "Give the `server` as well",
  );
  let unknown = chat.call("list_mcp_resources", json!({"server": "thre"})).await;
  refused(unknown, "There is no MCP server `thre`. There are: `one`, `two`.");
  refused(
    chat.call("list_mcp_resources", json!({"name": "one"})).await,
    "unknown field `name`",
  );
  chat.needs.lock().unwrap().clear();

  let read = |uri: &str, part: Option<usize>| {
    let mut arguments = json!({"server": "one", "uri": uri});
    if let Some(part) = part {
      arguments["part"] = part.into();
    }
    chat.call("read_mcp_resource", arguments)
  };
  assert_eq!(succeeds(read("doc://a", None).await), "the text");
  let need = Need::ServerResource {
    server: set_up(&one.server("one")),
    uri: Some("doc://a".into()),
  };
  assert_eq!(*chat.needs.lock().unwrap(), [need]);
  assert_eq!(
    succeeds(read("doc://dir", None).await),
    "`doc://a`:\n\nfirst\n\n`doc://b`:\n\nsecond"
  );
  let part = succeeds(read("doc://long", None).await);
  assert!(part.ends_with("line\n\n\n[This is part 1 of 2. For the next one, give part 2.]"));
  assert!(succeeds(read("doc://long", Some(2)).await).ends_with("[This is the last of 2 parts.]"));
  let image = read("doc://image", None).await;
  assert_eq!((image.images.len(), &*image.images[0].media_type), (1, "image/png"));
  assert_eq!(succeeds(image), "[Image 1: a PNG image of 1 x 1 pixels]");
  assert_eq!(
    succeeds(read("doc://zip", None).await),
    "[The document `doc://zip`, 4 bytes, which cannot be shown.]"
  );
  refused(
    read("doc://none", None).await,
    "The server `one` refused this: Resource not found.",
  );
}

#[tokio::test]
async fn servers_with_a_very_long_list_give_it_in_pages_all_the_same() {
  let documents: Vec<_> = (0..2000)
    .map(|number| json!({"uri": format!("doc://{number}/{}", "x".repeat(90)), "name": number.to_string()}))
    .collect();
  let web = Web::with(Script {
    documents: [(String::new(), json!({"resources": documents}))].into(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("s")]);
  chat.ready("s").await;
  let (mut seen, mut cursor) = (0, None);
  loop {
    let mut arguments = json!({"server": "s"});
    if let Some(cursor) = cursor {
      arguments["cursor"] = cursor;
    }
    let page = succeeds(chat.call("list_mcp_resources", arguments).await);
    assert!(page.len() < 60 * 1024);
    for line in page.lines().filter(|line| line.starts_with("- ")) {
      assert!(line.starts_with(&format!("- `doc://{seen}/")), "{line}");
      seen += 1;
    }
    let Some((_, next)) = page.split_once("and the cursor ") else {
      break;
    };
    cursor = Some(serde_json::from_str(next.trim_end_matches(".]")).unwrap());
  }
  assert_eq!(seen, 2000);
}

#[tokio::test]
async fn servers_that_are_gone_are_connected_again() {
  let port = Port::new();
  let web = |tool_named: &str| {
    let script = Script {
      tools: vec![tool(tool_named)],
      ..Script::default()
    };
    Web::on(port.listen(), script)
  };
  let first = web("a");
  let server = first.server("web");
  let chat = Chat::with_pauses(&[Duration::from_millis(20), Duration::from_millis(500), NEVER]);
  chat.servers.set(vec![server.clone()]);
  chat.ready("web").await;
  drop(first);
  let answer = chat.call("web__a", json!({})).await;
  refused(
    answer.clone(),
    "The call to the server `web` failed. The server cannot be reached: nobody answers there. ",
  );
  assert!(
    answer.text.ends_with("Try again in a moment, or go on without it."),
    "{}",
    answer.text
  );

  let (why, output) = chat.failed("web", true).await;
  assert_eq!(
    (&*why, &*output),
    ("The server cannot be reached: nobody answers there.", "")
  );
  assert_eq!(chat.told(), ["web__a"]);
  let second = web("b");
  chat.tools_are("web", &["b"]).await;
  drop(second);

  let chat = Chat::with_pauses(&[Duration::from_millis(1), Duration::from_millis(1)]);
  chat.servers.set(vec![server]);
  chat.failed("web", false).await;
  assert!(chat.told().is_empty());
  let _third = web("c");
  chat.servers.reconnect("web");
  chat.ready("web").await;
}

#[tokio::test]
async fn server_is_tried_once_when_the_person_reconnects_it_and_by_itself_after_it_was_there() {
  let port = Port::new();
  let web = || {
    let script = Script {
      tools: vec![tool("a")],
      ..Script::default()
    };
    Web::on(port.listen(), script)
  };
  let first = web();
  let server = first.server("web");
  drop(first);
  let chat = Chat::with_pauses(&[NEVER]);
  chat.servers.set(vec![server]);
  chat.failed("web", true).await;
  for _ in 0..2 {
    chat.servers.reconnect("web");
    chat.failed("web", false).await;
  }
  let second = web();
  chat.servers.reconnect("web");
  chat.ready("web").await;
  drop(second);
  chat.call("web__a", json!({})).await;
  chat.failed("web", true).await;
}

#[tokio::test]
async fn servers_that_cannot_answer_now_are_tried_again_and_others_not() {
  let web = Web::start(&["a"]).await;
  let chat = Chat::with_pauses(&[NEVER]);
  let refuses = |status: u16, body: &str| web.script().refuses = Some((status, None, body.into()));
  refuses(503, "");
  chat.servers.set(vec![web.server("web")]);
  let (why, _) = chat.failed("web", true).await;
  assert_eq!(why, "The server cannot answer now (HTTP 503).");
  for (status, body, expected) in [
    (
      404,
      "<html>",
      "The server has nothing at this address (HTTP 404). Check it.",
    ),
    (
      400,
      "not  \n so",
      "The server refused the request (HTTP 400). It says: not so.",
    ),
    (
      302,
      "",
      "The address leads to another place (HTTP 302). Set the address it leads to.",
    ),
  ] {
    refuses(status, body);
    chat.servers.reconnect("web");
    assert_eq!(chat.failed("web", false).await.0, expected);
    web.script().refuses = None;
    chat.servers.reconnect("web");
    chat.ready("web").await;
  }
  refuses(400, "too much");
  refused(
    chat.call("web__a", json!({})).await,
    "The server `web` did not take the call. The server refused the request (HTTP 400). It says: too much. Go on",
  );
  web.script().refuses = None;
  succeeds(chat.call("web__a", json!({})).await);
}

#[tokio::test]
async fn servers_that_want_a_sign_in_say_so() {
  let web = Web::start(&["a"]).await;
  let refuses = |status, challenge: Option<&str>| {
    web.script().refuses = Some((status, challenge.map(str::to_owned), "who are you?".into()));
  };
  let challenge = Some("Bearer resource_metadata=\"http://127.0.0.1/x\"");
  let chat = Chat::with_pauses(&[Duration::ZERO; 3]);
  let needs_sign_in = |state: &ServerState| *state == ServerState::NeedsSignIn;
  for challenge in [challenge, None] {
    refuses(401, challenge);
    chat.servers.set(Vec::new());
    chat.servers.set(vec![web.server("web")]);
    chat.until("web", needs_sign_in).await;
    assert!(chat.told().is_empty());
  }

  web.script().refuses = None;
  chat.servers.reconnect("web");
  chat.ready("web").await;
  refuses(401, challenge);
  let answer = chat.call("web__a", json!({})).await;
  refused(
    answer,
    "The server `web` wants the user to sign in. Ask them to do that",
  );
  chat.until("web", needs_sign_in).await;
  let answer = chat
    .call("read_mcp_resource", json!({"server": "web", "uri": "a://1"}))
    .await;
  refused(
    answer,
    "The server `web` wants the user to sign in. Ask them to do that",
  );

  web.script().refuses = None;
  chat.servers.reconnect("web");
  chat.ready("web").await;
  refuses(403, Some("Bearer error=\"insufficient_scope\", scope=\"write\""));
  refused(
    chat.call("web__a", json!({})).await,
    "does not allow this with the present sign-in",
  );
  chat
    .until("web", |state| matches!(state, ServerState::Ready { .. }))
    .await;

  refuses(401, challenge);
  chat
    .servers
    .set(vec![web.with_headers("web", vec![locked("authorization")])]);
  assert_eq!(
    chat.failed("web", false).await.0,
    "The server refused the connection (HTTP 401). Check the header `authorization`."
  );
  let nobody = Browser::new(|address| panic!("{address} was shown"));
  let sign_in = chat.servers.sign_in("web", &nobody).await;
  assert!(
    matches!(sign_in, Err(SignInError::Failed(why)) if why.sentence == "`web` is no server that one signs in to.")
  );
  refuses(401, None);
  chat.servers.set(vec![
    web.with_headers("web", vec![locked("X-Key"), open("X-Region", "eu")]),
  ]);
  assert_eq!(
    chat.failed("web", false).await.0,
    "The server refused the connection (HTTP 401). Check the headers `X-Key`, `X-Region`. It says: who are you?"
  );
}

#[tokio::test]
async fn servers_may_cut_an_emoji_in_half() {
  let cutting = |streams| {
    let (tool, answer) = cuts();
    Script {
      tools: vec![tool],
      answers: [("cut".into(), answer)].into(),
      streams,
      ..Script::default()
    }
  };
  let (web, plain) = (Web::with(cutting(true)).await, Web::with(cutting(false)).await);
  let chat = Chat::new();
  let program = program("program", "cuts", Vec::new());
  chat
    .servers
    .set(vec![web.server("web"), program, plain.server("plain")]);
  for name in ["web", "program"] {
    assert_eq!(chat.ready(name).await, ["cut"]);
    let (cut, definitions) = (format!("{name}__cut"), chat.door.definitions());
    let definition = definitions.iter().find(|tool| tool.name == cut).unwrap();
    assert_eq!(definition.description, "Cuts \u{fffd}");
    let answer = succeeds(chat.call(&cut, json!({})).await);
    assert_eq!(answer, "a \u{fffd}\n\n{\"found\":\"\\ud83d\"}");
  }
  // rmcp reads plain JSON itself and gives us none of it.
  let (why, _) = chat.failed("plain", false).await;
  assert_eq!(why, "The server answered with something that is not MCP.");
}

#[tokio::test]
async fn servers_on_this_computer_get_what_the_person_has_set() {
  let folder = tempfile::tempdir().unwrap();
  let environment = vec![
    open("VARIABLE", &format!("<${{{ROOT}}}>")),
    open("PYTHONIOENCODING", "latin-1"),
    locked("SECRET"),
  ];
  let mut placed = program("placed", "works", environment);
  let ServerPlace::Program { folder: starts_in, .. } = &mut placed.place else {
    unreachable!()
  };
  *starts_in = Some(folder.path().to_str().unwrap().into());
  let chat = Chat::new();
  chat.servers.set(vec![program("plain", "works", Vec::new()), placed]);
  assert_eq!(
    chat.ready("plain").await,
    ["facts", "die", "last", "child", "grow", "asks"]
  );
  chat.ready("placed").await;

  let facts: Value = serde_json::from_str(&succeeds(chat.call("placed__facts", json!({})).await)).unwrap();
  assert_eq!(facts["variable"], format!("<{}>", std::env::var(ROOT).unwrap()));
  assert_eq!(facts["secret"], SECRET.len());
  assert_eq!(facts["python"], "latin-1");
  let place = |folder: &Value| fs::canonicalize(folder.as_str().unwrap()).unwrap();
  assert_eq!(place(&facts["folder"]), fs::canonicalize(folder.path()).unwrap());
  let facts: Value = serde_json::from_str(&succeeds(chat.call("plain__facts", json!({})).await)).unwrap();
  assert_eq!(
    place(&facts["folder"]),
    fs::canonicalize(std::env::home_dir().unwrap()).unwrap()
  );
  assert_eq!(facts["python"], "utf-8");

  let answers = succeeds(chat.call("plain__asks", json!({})).await);
  assert_eq!(answers, "[-32601,null,-32602,null]");
}

#[tokio::test]
async fn servers_end_a_program_with_all_that_it_started() {
  let chat = Chat::new();
  let servers = ["works", "stays"].map(|kind| program(kind, kind, Vec::new()));
  let mut processes = Vec::new();
  for round in 0..2 {
    chat.servers.set(servers.to_vec());
    processes.clear();
    for name in ["works", "stays"] {
      chat.ready(name).await;
      let child = succeeds(chat.call(&format!("{name}__child"), json!({})).await);
      let facts: Value =
        serde_json::from_str(&succeeds(chat.call(&format!("{name}__facts"), json!({})).await)).unwrap();
      processes.extend([child.parse().unwrap(), facts["pid"].as_u64().unwrap()]);
    }
    if round == 0 {
      chat.servers.set(servers.iter().map(off).collect());
      for process in &processes {
        assert!(ends(*process).await, "{process} still runs");
      }
    }
  }
  let Chat { servers, door, .. } = chat;
  drop((servers, door));
  for process in processes {
    assert!(ends(process).await, "{process} still runs");
  }
}

#[tokio::test]
#[ignore = "crashes on purpose"]
async fn servers_helper_that_crashes() {
  if std::env::var_os("CRASH_ON_PURPOSE").is_none() {
    return;
  }
  let chat = Chat::new();
  chat.servers.set(vec![program("s", "stays", Vec::new())]);
  chat.ready("s").await;
  let child = succeeds(chat.call("s__child", json!({})).await);
  let facts = succeeds(chat.call("s__facts", json!({})).await);
  println!("\nstarted {}", json!([child, facts]));
  leave_no_crash_report();
  std::process::abort();
}

#[tokio::test]
async fn servers_end_their_programs_when_we_crash() {
  let helper = Command::new(std::env::current_exe().unwrap())
    .args([
      "--exact",
      "servers::servers_helper_that_crashes",
      "--ignored",
      "--nocapture",
    ])
    .env("CRASH_ON_PURPOSE", "1")
    .output()
    .unwrap();
  assert!(!helper.status.success());
  let said = String::from_utf8(helper.stdout).unwrap();
  let started = said
    .lines()
    .find_map(|line| line.strip_prefix("started "))
    .expect(&said);
  let [child, facts]: [String; 2] = serde_json::from_str(started).unwrap();
  let facts: Value = serde_json::from_str(&facts).unwrap();
  for process in [child.parse().unwrap(), facts["pid"].as_u64().unwrap()] {
    assert!(ends(process).await, "{process} still runs");
  }
}

#[tokio::test]
async fn servers_that_never_answer_are_given_up() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("pid");
  let silent = program("silent", "sleeps", vec![open("PID_FILE", file.to_str().unwrap())]);
  // It has to have written the file before it is given up.
  let chat = Chat::with_pace(Pace {
    limit: Duration::from_secs(10),
    pauses: Vec::new(),
  });
  chat.servers.set(vec![silent.clone()]);
  let (why, _) = chat.failed("silent", false).await;
  assert_eq!(why, "The server did not answer within 10 seconds.");
  assert!(ends(fs::read_to_string(&file).unwrap().parse().unwrap()).await);

  fs::remove_file(&file).unwrap();
  let chat = Chat::new();
  chat.servers.set(vec![silent]);
  let written = async {
    loop {
      match fs::read_to_string(&file) {
        Ok(process) if !process.is_empty() => return process,
        _ => sleep(Duration::from_millis(20)).await,
      }
    }
  };
  let process = timeout(SOON, written).await.unwrap();
  chat.servers.set(Vec::new());
  assert!(ends(process.parse().unwrap()).await);
}

#[tokio::test]
async fn servers_say_how_a_program_died() {
  let chat = Chat::with_pauses(&[Duration::from_millis(1), Duration::from_millis(1)]);
  let dies = program("dies", "dies at once", vec![locked("SECRET")]);
  chat
    .servers
    .set(vec![dies, program("works", "works", vec![locked("SECRET")])]);
  let (why, output) = chat.failed("dies", false).await;
  assert_eq!(why, "The program has ended with the exit code 3.");
  assert!(output.ends_with("cannot start: the key [hidden] is wrong"), "{output}");

  chat.keys.write("a number", &Secret::new("12345678")).unwrap();
  let token = Field {
    name: "SECRET".into(),
    value: simpleharness_core::mcp::Value::Locked("a number".into()),
  };
  chat.servers.set(vec![
    program("numbered", "dies at once", vec![token]),
    program("works", "works", vec![locked("SECRET")]),
  ]);
  let (_, output) = chat.failed("numbered", false).await;
  assert!(output.ends_with("cannot start: the key [hidden] is wrong"), "{output}");

  chat.ready("works").await;
  let answer = chat.call("works__die", json!({})).await;
  refused(
    answer,
    "The server `works` was gone before it answered. The program has ended with the exit code 7. Check whether",
  );
  let again = async || {
    let deadline = Instant::now() + SOON;
    while chat.call("works__facts", json!({})).await.failed {
      assert!(Instant::now() < deadline);
      sleep(Duration::from_millis(20)).await;
    }
  };
  again().await;
  assert_eq!(succeeds(chat.call("works__last", json!({})).await), "last words");
  again().await;
}

#[tokio::test]
async fn servers_say_what_is_missing() {
  let web = Web::start(&[]).await;
  let chat = Chat::with_pauses(&[NEVER]);
  let at = |command: &str, folder: Option<&str>| {
    let mut server = program("s", "works", Vec::new());
    let ServerPlace::Program {
      command: runs,
      folder: starts_in,
      ..
    } = &mut server.place
    else {
      unreachable!()
    };
    *runs = command.into();
    *starts_in = folder.map(str::to_owned);
    server
  };
  #[cfg(windows)]
  let deep = chat.folder.path().join(["deep"; 60].join("/"));
  #[cfg(windows)]
  fs::create_dir_all(&deep).unwrap();
  let mut gone = locked("X-Key");
  gone.value = Given::Locked("another key".into());
  let mut elsewhere = web.server("s");
  let ServerPlace::Web { url, .. } = &mut elsewhere.place else {
    unreachable!()
  };
  *url = "ftp://127.0.0.1/".parse().unwrap();
  for (server, expected) in [
    (at("made-up-program", None), "There is no program `made-up-program`."),
    (
      at("C:\\nowhere\\made-up.exe", None),
      "There is no program `C:\\nowhere\\made-up.exe`.",
    ),
    (
      at(here("cmd", "sh"), Some("C:\\nowhere")),
      "The folder to start in, `C:\\nowhere`, does not exist.",
    ),
    #[cfg(windows)]
    (
      at("cmd", deep.to_str()),
      "Windows starts no program in a folder whose path has more than 258 characters",
    ),
    (
      program("s", "works", vec![open("KEY", "${MADE_UP_VARIABLE}")]),
      "The variable `KEY` needs the variable `MADE_UP_VARIABLE`, which is not set.",
    ),
    (
      web.with_headers("s", vec![gone]),
      "The locked value of the header `X-Key` is gone. Set it again.",
    ),
    (
      web.with_headers("s", vec![open("X Key", "1")]),
      "`X Key` cannot be the name of a header.",
    ),
    (
      web.with_headers("s", vec![open("X-Key", "a\nb")]),
      "The value of the header `X-Key` has a character",
    ),
    (
      web.with_headers("s", vec![open("Accept", "1")]),
      "The header `accept` belongs to MCP itself",
    ),
    (elsewhere, "The address begins with `ftp:`."),
  ] {
    chat.servers.set(vec![server]);
    let (why, _) = chat.failed("s", false).await;
    assert!(why.starts_with(expected), "{why}");
  }

  let mut server = web.with_headers("s", vec![locked("X-Key")]);
  let ServerPlace::Web { headers, .. } = &mut server.place else {
    unreachable!()
  };
  headers[0].value = Given::Locked("new".into());
  chat.servers.set(vec![server]);
  chat.failed("s", false).await;
  let typed = Secret::new("a-secret of ${MADE_UP_VARIABLE}");
  chat.keys.write("new", &typed).unwrap();
  chat.servers.reconnect("s");
  let needs =
    |state: &ServerState| matches!(state, ServerState::Failed { why, .. } if why.sentence.contains("MADE_UP"));
  let ServerState::Failed { why, .. } = chat.until("s", needs).await else {
    unreachable!()
  };
  assert_eq!(
    why.sentence,
    "The header `X-Key` needs the variable `MADE_UP_VARIABLE`, which is not set."
  );
  chat
    .keys
    .write("new", &Secret::new(format!("$1 at ${{{ROOT}}}")))
    .unwrap();
  chat.servers.reconnect("s");
  chat.ready("s").await;
  let root = format!("$1 at {}", std::env::var(ROOT).unwrap());
  assert_eq!(web.heard("initialize")[0].headers["x-key"], root.as_str());
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl Visit for Log {
  fn record_debug(&mut self, field: &Told, value: &dyn Debug) {
    let _ = writeln!(self.0.lock().unwrap(), "{field}: {value:?}");
  }
}

impl Subscriber for Log {
  fn enabled(&self, _: &Metadata) -> bool {
    true
  }

  fn new_span(&self, span: &Attributes) -> Id {
    span.record(&mut self.clone());
    Id::from_u64(1)
  }

  fn record(&self, _: &Id, values: &Record) {
    values.record(&mut self.clone());
  }

  fn record_follows_from(&self, _: &Id, _: &Id) {}

  fn event(&self, event: &Event) {
    event.record(&mut self.clone());
  }

  fn enter(&self, _: &Id) {}

  fn exit(&self, _: &Id) {}
}

#[tokio::test]
async fn servers_that_are_not_reached_are_named_in_the_log() {
  let log = Log::default();
  // As in `servers_repeat_no_secret`.
  let _second = tracing::Dispatch::new(Log::default());
  let _logged = tracing::subscriber::set_default(log.clone());
  let nobody = Nobody::new();
  let mut server = Web::start(&["a"]).await.server("Harbour office");
  let ServerPlace::Web { url, .. } = &mut server.place else {
    unreachable!()
  };
  *url = nobody.url.parse().unwrap();
  let chat = Chat::new();
  chat.servers.set(vec![server]);
  chat.failed("Harbour office", false).await;
  let log = log.0.lock().unwrap();
  assert!(log.contains("who: \"Harbour office\"\nerror: "), "{log}");
}

#[tokio::test]
async fn servers_repeat_no_secret() {
  let log = Log::default();
  // With a single subscriber, tracing-core 0.1.37 asks the thread that comes to a line first whether anybody wants it.
  // That may be another test, where nobody does, and then the line is silent here as well.
  let _second = tracing::Dispatch::new(Log::default());
  let _logged = tracing::subscriber::set_default(log.clone());
  let mut tells = tool("tells");
  tells["description"] = format!("Wants {SECRET}.").into();
  tells["_meta"] = json!({SECRET: SECRET});
  let mut wants = tool("wants");
  wants["inputSchema"]["properties"][SECRET] = json!({"default": SECRET});
  let documents = json!([
    {"uri": SECRET, "name": "a"},
    {"uri": "a://1", "name": SECRET},
    // This is no role, and the error about it is logged.
    {"uri": "a://2", "name": "b", "annotations": {"audience": [SECRET]}},
  ]);
  let error = json!({"error": {"code": 1, "message": format!("{SECRET} is wrong"), "data": SECRET}});
  let script = || Script {
    tools: vec![tells.clone(), tool("fails"), tool("wait"), wants.clone(), tool(SECRET)],
    answers: [
      (
        "tells".into(),
        json!({
          "content": [{"type": "text", "text": json!({"key": SECRET}).to_string()}],
          "structuredContent": {SECRET: [SECRET]}
        }),
      ),
      ("fails".into(), error.clone()),
    ]
    .into(),
    documents: [(String::new(), json!({"resources": documents, "nextCursor": SECRET}))].into(),
    contents: [("a://1".into(), json!([{"uri": "a://1", "text": SECRET}]))].into(),
    ..Script::default()
  };
  let web = Web::with(script()).await;
  let chat = Chat::new();
  let all_states = Arc::new(Mutex::new(String::new()));
  let (mut states, kept) = (chat.servers.states(), all_states.clone());
  let watching = tokio::spawn(async move {
    while states.changed().await.is_ok() {
      let _ = write!(kept.lock().unwrap(), "{:?}", states.borrow_and_update());
    }
  });
  let signs_in = Web::start(&["a"]).await;
  let mut servers = vec![
    web.with_headers("web", vec![locked("Authorization"), locked("X-Key")]),
    signs_in.with_headers("signs in", vec![locked("X-Key")]),
    program("program", "works", vec![locked("SECRET")]),
    program("dies", "dies at once", vec![locked("SECRET")]),
  ];
  chat.servers.set(servers.clone());
  chat.ready("web").await;
  chat.ready("program").await;
  chat.failed("dies", false).await;
  let mut told = format!("{:?}", chat.door.definitions());
  for (tool, arguments) in [
    ("web__tells", json!({})),
    ("web__fails", json!({})),
    ("program__die", json!({})),
    ("list_mcp_resources", json!({})),
    ("read_mcp_resource", json!({"server": "web", "uri": "a://1"})),
  ] {
    let answer = chat.call(tool, arguments).await.text;
    assert!(
      answer.contains("[hidden]") || tool == "program__die",
      "{tool}: {answer}"
    );
    told.push_str(&answer);
  }
  for (status, challenge) in [(401, None), (403, Some(format!("Bearer x=\"{SECRET}\""))), (500, None)] {
    web.script().refuses = Some((status, challenge, format!("{SECRET} is wrong")));
    told.push_str(&chat.call("web__tells", json!({})).await.text);
    chat.servers.reconnect("web");
    chat.failed("web", false).await;
    web.script().refuses = None;
    chat.servers.reconnect("web");
    chat.ready("web").await;
  }
  chat.ready("signs in").await;
  let challenge = format!("Bearer error=\"insufficient_scope\", scope=\"{SECRET}\"");
  for status in [403, 401] {
    signs_in.script().refuses = Some((status, Some(challenge.clone()), String::new()));
    let answer = chat.call("signs_in__a", json!({})).await;
    refused(answer.clone(), "sign in");
    told.push_str(&answer.text);
  }
  chat.until("signs in", |state| *state == ServerState::NeedsSignIn).await;
  servers.truncate(0);
  chat.servers.set(servers);
  web.hears("DELETE", 1).await;
  watching.abort();

  told.push_str(&all_states.lock().unwrap());
  told.push_str(&fs::read_to_string(chat.folder.path().join("log.jsonl")).unwrap());
  let log = log.0.lock().unwrap();
  assert!(log.contains("[hidden]") && log.contains("Service started as client"));
  told.push_str(&log);
  for form in ["very-secret", "a\\/very"] {
    let found = told
      .find(form)
      .map(|at| &told[at.saturating_sub(300)..(at + 100).min(told.len())]);
    assert_eq!(found, None);
  }
}

#[tokio::test]
async fn servers_get_what_is_locked_in_an_address_and_an_argument_and_nobody_else_does() {
  let web = Web::start(&["search"]).await;
  let chat = Chat::new();
  let mut called = web.server("web");
  let ServerPlace::Web { url, .. } = &mut called.place else {
    unreachable!()
  };
  url.set_query(Some("page=1&api_key=(locked:0a)"));
  let mut refuses = program("program", "refuses its last argument", Vec::new());
  let ServerPlace::Program { arguments, .. } = &mut refuses.place else {
    unreachable!()
  };
  arguments.push("token=(locked:0b)".into());
  let without = Server {
    name: "without".into(),
    ..refuses.clone()
  };
  chat.keys.write("server/0a", &Secret::new("a%20made-up-key")).unwrap();
  chat.servers.set(vec![called, without]);
  chat.ready("web").await;
  assert_eq!(web.heard("initialize")[0].query, "page=1&api_key=a%20made-up-key");
  let (why, _) = chat.failed("without", false).await;
  assert_eq!(why, "A locked value is no longer there. Type it in again.");

  chat
    .keys
    .write("server/0b", &Secret::new("one-more-made-up-key"))
    .unwrap();
  chat.servers.set(vec![refuses]);
  let (_, output) = chat.failed("program", false).await;
  let letters = "token=one-more-made-up-key".len();
  assert!(
    output.contains(&format!("{letters} letters are too many in token=[hidden]")),
    "{output}"
  );
}

#[tokio::test]
async fn servers_repeat_no_piece_of_a_secret_that_was_cut() {
  let log = Log::default();
  let _second = tracing::Dispatch::new(Log::default());
  let _logged = tracing::subscriber::set_default(log.clone());
  let piece = "0123456789abcdef";
  let secret = piece.repeat(40);
  let chat = Chat::new();
  chat.keys.write("a key", &Secret::new(&secret)).unwrap();
  let web = Web::start(&["a"]).await;
  let server = web.with_headers("web", vec![locked("X-Key")]);
  chat.servers.set(vec![server]);
  let mut told = String::new();
  for (status, body) in [
    (400, format!("The key is wrong: {secret}")),
    // rmcp has cut it, at 64 KB and at 256 bytes.
    (400, format!("{}{secret}", " ".repeat(64 * 1024 - 100))),
    (200, json!({"error": secret}).to_string()),
  ] {
    chat.ready("web").await;
    web.script().refuses = Some((status, None, body));
    let answer = chat.call("web__a", json!({})).await;
    assert!(answer.failed);
    told.push_str(&answer.text);
    chat.servers.reconnect("web");
    told.push_str(&chat.failed("web", false).await.0);
    told.push_str(&format!("{:?}", chat.servers.states().borrow()));
    web.script().refuses = None;
    chat.servers.reconnect("web");
  }
  assert!(told.contains("The key is wrong: [hidden]"), "{told}");
  told.push_str(&fs::read_to_string(chat.folder.path().join("log.jsonl")).unwrap());
  let log = log.0.lock().unwrap();
  assert!(log.contains("The key is wrong: [hidden]"));
  told.push_str(&log);
  let found = told
    .find(piece)
    .map(|at| &told[at.saturating_sub(200)..(at + 100).min(told.len())]);
  assert_eq!(found, None);
}
