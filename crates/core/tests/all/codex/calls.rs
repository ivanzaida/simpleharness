//! Which step of a turn of Codex a call is.
//!
//! In the ordinary tests a script stands in for Codex that writes what the test says, when it says it, and the calls are
//! made by the test. In the `live_codex_...` tests the real one makes them.

use std::sync::Mutex;

use futures_util::future::BoxFuture;
use reqwest::Response;
use simpleharness_core::agent::{self, Agent};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::{ToolDefinition, Toolbox};
use simpleharness_core::work::room::Agents;
use simpleharness_link::approval::Decision;
use simpleharness_link::chat::{Question, Reply, What};
use simpleharness_link::turn::{Ended, Helped, HelperNews};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

use super::*;
use crate::room::office::{CLAUDE, CODEX, Cast, Office, Screen, in_time, message, says, until, with};
use crate::server::{Client, read};

/// Tools that answer with the id that the call has. The one called `hold` does so only when it is let go.
#[derive(Default)]
struct Tools {
  /// The ids of all that came.
  came: Mutex<Vec<String>>,
  let_go: Notify,
}

impl Toolbox for Tools {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Vec::new()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    assert_eq!(agent, "Codex");
    self.came.lock().unwrap().push(call.id.clone());
    Box::pin(async move {
      if call.tool == "hold" {
        self.let_go.notified().await;
      }
      ToolAnswer::ok(call.id)
    })
  }
}

/// A turn in which the test is Codex.
struct Puppet {
  /// What is written here, Codex says.
  codex: TcpStream,
  client: Client,
  events: mpsc::Receiver<Event>,
  tools: Arc<Tools>,
  _fake: Fake,
}

impl Puppet {
  async fn new() -> Self {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let fake = Fake::new();
    let home = fake.file("home");
    save(&home, &saved_message("Fix the numbers."));
    let says = format!(
      "powershell -NoProfile -NonInteractive -Command \"[Net.Sockets.TcpClient]::new('127.0.0.1', {port}).GetStream()\
       .CopyTo([Console]::OpenStandardOutput())\"\r\n"
    );
    fake.script(&says, 0);
    let tools = Arc::<Tools>::default();
    let turn = Turn {
      tools: tools.clone(),
      ..turn(fake.folder.path())
    };
    let agent = Codex::new(Some(home), fake.folder.path()).with_path(fake.folder.path());
    let events = start(Arc::new(agent), turn, CancellationToken::new());
    let (codex, _) = in_time(listener.accept()).await.unwrap();

    // It was started with these, and has written them down by now.
    let arguments = fake.arguments().unwrap();
    let from = arguments.find("http://127.0.0.1:").unwrap();
    let to = from + arguments[from..].find("/mcp").unwrap() + 4;
    let environment = std::fs::read_to_string(fake.file("environment.txt")).unwrap();
    let access = ToolAccess {
      url: arguments[from..to].into(),
      token: Secret::new(environment[1..].split(']').next().unwrap()),
    };
    let mut puppet = Self {
      codex,
      client: Client::connect(&access, "2025-06-18").await,
      events,
      tools,
      _fake: fake,
    };
    let begins = json!({"type": "thread.started", "thread_id": CONVERSATION});
    puppet.says(begins).await;
    puppet.says(json!({"type": "turn.started"})).await;
    puppet.hears(|step| *step == session()).await;
    puppet
  }

  async fn says(&mut self, line: Value) {
    let line = format!("{line}\n");
    self.codex.write_all(line.as_bytes()).await.unwrap();
  }

  /// The line about a call that Codex makes.
  async fn begins(&mut self, id: &str, tool: &str, arguments: Value) {
    let item = item(id, tool, arguments, "in_progress");
    self.says(json!({"type": "item.started", "item": item})).await;
  }

  /// The line about one that is over. It has failed, and Codex says so itself.
  async fn refuses(&mut self, id: &str, tool: &str, arguments: Value) {
    let mut item = item(id, tool, arguments, "failed");
    item["error"] = json!({"message": "not now"});
    self.says(json!({"type": "item.completed", "item": item})).await;
  }

  /// All steps up to the first that is wanted.
  async fn hears(&mut self, wanted: impl Fn(&Step) -> bool) -> Vec<Step> {
    let mut steps = Vec::new();
    loop {
      match next(&mut self.events).await {
        Event::Step(step) => {
          let found = wanted(&step);
          steps.push(step);
          if found {
            return steps;
          }
        }
        Event::End(end) => panic!("{end:?} after {steps:?}"),
      }
    }
  }

  /// Makes this call, and comes back when it has arrived. Its answer is still to come.
  async fn begin(&self, number: u64, tool: &str, arguments: Value) -> Response {
    self.client.begin(number, tool, arguments).await
  }

  /// Makes this call, and gives the id that the tools have for it.
  async fn call(&self, number: u64, tool: &str, arguments: Value) -> String {
    id_in(self.begin(number, tool, arguments).await).await
  }
}

fn item(id: &str, tool: &str, arguments: Value, status: &str) -> Value {
  json!({
    "id": id, "type": "mcp_tool_call", "server": "harness", "tool": tool, "arguments": arguments, "result": null,
    "error": null, "status": status,
  })
}

async fn id_in(answer: Response) -> String {
  let answer = read(answer).await;
  let id = answer["result"]["content"][0]["text"].as_str();
  id.unwrap_or_else(|| panic!("{answer}")).to_owned()
}

fn is_step(id: &str) -> impl Fn(&Step) -> bool {
  move |step| matches!(step, Step::ToolCall(call) if call.id == id)
}

fn is_result(step: &Step) -> bool {
  matches!(step, Step::ToolResult { .. })
}

#[tokio::test]
async fn codex_call_has_the_id_of_its_step() {
  let mut codex = Puppet::new().await;
  let [one, two] = ["a.txt", "b.txt"].map(|path| json!({"path": path, "limit": 5}));
  codex.begins("item_1", "read_file", one.clone()).await;
  codex.begins("item_2", "read_file", two.clone()).await;
  codex.begins("item_3", "search", one.clone()).await;
  codex.begins("item_4", "list_files", Value::Null).await;
  codex.begins("item_5", "list_tasks", json!({})).await;
  // The numbers of the requests are ids of other steps, which says nothing. Neither does their order.
  assert_eq!(codex.call(1, "list_tasks", json!({})).await, "item_5");
  assert_eq!(codex.call(2, "list_files", json!({})).await, "item_4");
  assert_eq!(codex.call(3, "search", one.clone()).await, "item_3");
  assert_eq!(codex.call(4, "read_file", two).await, "item_2");
  assert_eq!(codex.call(5, "read_file", one.clone()).await, "item_1");

  // The call is here before the line.
  let answer = codex.begin(6, "read_file", one.clone()).await;
  codex.begins("item_6", "read_file", one).await;
  assert_eq!(id_in(answer).await, "item_6");
  let answer = codex.begin(7, "list_files", json!({})).await;
  let mut without = item("item_7", "list_files", Value::Null, "in_progress");
  without.as_object_mut().unwrap().remove("arguments");
  codex.says(json!({"type": "item.started", "item": without})).await;
  assert_eq!(id_in(answer).await, "item_7");
}

#[tokio::test]
async fn codex_calls_that_are_the_same_have_a_step_each() {
  let mut codex = Puppet::new().await;
  let same = json!({"path": "a.txt"});
  codex.begins("item_1", "read_file", same.clone()).await;
  codex.begins("item_2", "read_file", same.clone()).await;
  let (one, two) = tokio::join!(
    codex.call(1, "read_file", same.clone()),
    codex.call(2, "read_file", same.clone())
  );
  assert_eq!(BTreeSet::from([&*one, &*two]), BTreeSet::from(["item_1", "item_2"]));

  // Both are here before their lines.
  let one = codex.begin(3, "read_file", same.clone()).await;
  let two = codex.begin(4, "read_file", same.clone()).await;
  codex.begins("item_3", "read_file", same.clone()).await;
  codex.begins("item_4", "read_file", same).await;
  let (one, two) = tokio::join!(id_in(one), id_in(two));
  assert_eq!(BTreeSet::from([&*one, &*two]), BTreeSet::from(["item_3", "item_4"]));
}

/// What a call brings about can go to the chat at once, on another way than the steps.
#[tokio::test]
async fn codex_call_waits_until_its_step_is_handed_on() {
  let mut codex = Puppet::new().await;
  // As much as there is room for, so that the step has to wait until somebody listens.
  let room = codex.events.max_capacity();
  for _ in 0..room {
    let text = json!({"type": "agent_message", "text": "Well."});
    codex.says(json!({"type": "item.completed", "item": text})).await;
  }
  until(|| codex.events.len() == room).await;
  codex.begins("item_1", "read_file", json!({"path": "a.txt"})).await;
  let answer = codex.begin(1, "read_file", json!({"path": "a.txt"})).await;
  // If it is right, nothing happens in this time, and if it is not, it is long enough to see it.
  sleep(Duration::from_millis(300)).await;
  assert_eq!(codex.tools.came.lock().unwrap().len(), 0);
  codex.hears(is_step("item_1")).await;
  assert_eq!(id_in(answer).await, "item_1");
}

#[tokio::test]
async fn codex_call_without_a_line_goes_on_and_holds_up_no_other() {
  let mut codex = Puppet::new().await;
  let unknown = codex.begin(7, "hold", json!({"path": "a.txt"})).await;
  codex.begins("item_1", "hold", json!({"path": "b.txt"})).await;
  codex.begins("item_2", "read_file", json!({"path": "a.txt"})).await;
  // This one has its answer before the other one has begun.
  assert_eq!(codex.call(8, "read_file", json!({"path": "a.txt"})).await, "item_2");
  assert_eq!(*codex.tools.came.lock().unwrap(), ["item_2"]);
  until(|| codex.tools.came.lock().unwrap().len() == 2).await;
  assert_eq!(*codex.tools.came.lock().unwrap(), ["item_2", "7"]);

  // Its line comes at last. It is still not that of the next call, which waits again now that lines come.
  codex.begins("item_3", "hold", json!({"path": "a.txt"})).await;
  codex.hears(is_step("item_3")).await;
  let next = codex.begin(9, "hold", json!({"path": "a.txt"})).await;
  late().await;
  codex.begins("item_4", "hold", json!({"path": "a.txt"})).await;
  codex.hears(is_step("item_4")).await;
  codex.tools.let_go.notify_one();
  assert_eq!(id_in(unknown).await, "7");
  codex.tools.let_go.notify_one();
  assert_eq!(id_in(next).await, "item_4");
}

/// Longer than a call waits that expects nothing, and far shorter than one that does.
async fn late() {
  sleep(Duration::from_millis(200)).await;
}

/// As with a Codex that writes no such lines any more, or writes the arguments in another way.
#[tokio::test]
async fn codex_calls_without_lines_wait_only_once() {
  let mut codex = Puppet::new().await;
  let same = json!({"path": "a.txt"});
  let begun = Instant::now();
  for number in 1..=6 {
    assert_eq!(codex.call(number, "read_file", same.clone()).await, number.to_string());
  }
  // One moment is 2 seconds. The rest is for a computer that is busy.
  assert!(begun.elapsed() < Duration::from_secs(8), "{:?}", begun.elapsed());

  // A line that finds its call shows that waiting is of use.
  codex.begins("item_1", "read_file", same.clone()).await;
  codex.hears(is_step("item_1")).await;
  assert_eq!(codex.call(7, "read_file", same.clone()).await, "item_1");
  let answer = codex.begin(8, "read_file", same.clone()).await;
  late().await;
  codex.begins("item_2", "read_file", same).await;
  assert_eq!(id_in(answer).await, "item_2");
}

/// Codex itself refuses a call, or gives it up, so that it never comes to us.
#[tokio::test]
async fn codex_line_whose_call_is_over_is_not_that_of_a_later_one() {
  let mut codex = Puppet::new().await;
  let same = json!({"path": "a.txt"});
  codex.begins("item_1", "read_file", same.clone()).await;
  codex.refuses("item_1", "read_file", same.clone()).await;
  codex.hears(is_result).await;
  let answer = codex.begin(1, "read_file", same.clone()).await;
  // One that is told only when it is over is none either.
  codex.refuses("item_2", "read_file", same.clone()).await;
  codex.hears(is_result).await;
  codex.begins("item_3", "read_file", same).await;
  assert_eq!(id_in(answer).await, "item_3");
}

#[tokio::test]
async fn codex_call_that_is_given_up_while_it_waits_is_not_run() {
  let mut codex = Puppet::new().await;
  let same = json!({"path": "a.txt"});
  let answer = codex.begin(1, "read_file", same.clone()).await;
  codex
    .client
    .notify("notifications/cancelled", json!({"requestId": 1}))
    .await;
  // Its answer ends then, without being one.
  in_time(answer.text()).await.unwrap();
  // Neither with its line, which goes with the call, nor later.
  codex.begins("item_1", "read_file", same.clone()).await;
  codex.refuses("item_1", "read_file", same.clone()).await;
  codex.hears(is_result).await;
  let answer = codex.begin(2, "read_file", same.clone()).await;
  codex.begins("item_2", "read_file", same).await;
  assert_eq!(id_in(answer).await, "item_2");
  assert_eq!(*codex.tools.came.lock().unwrap(), ["item_2"]);
}

// --- The real Codex ---

/// Codex is the installed one, with an empty folder and a scripted model. All others follow the cast.
struct Real {
  home: TempDir,
  model: Model,
  cast: Cast,
}

impl Agents for Real {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    if account != CODEX {
      return self.cast.agent(settings, account, browser);
    }
    let endpoint = Endpoint {
      url: self.model.url.clone(),
      key: Secret::new("made-up"),
    };
    let codex = Codex::new(Some(self.home.path().into()), self.home.path()).with_endpoint(endpoint);
    Box::pin(async { Ok(Arc::new(codex) as Arc<dyn Agent>) })
  }
}

fn runs(word: &str) -> Value {
  json!({"command": format!("Write-Output {word}")})
}

/// Calls made directly, and then several at once from a script, two of them the same.
#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_question_command_and_helper_name_their_step() {
  let [first, second] =
    ["Say something.", "Say something else."].map(|task| json!({"agent": "Claude Code", "task": task}));
  let code = format!(
    "const [run, ask] = [tools.mcp__harness__run_command, tools.mcp__harness__delegate];
     const all = await Promise.all([run({}), ask({second}), run({}), run({})]);
     all.forEach(one => text(one.content[0].text));",
    runs("two"),
    runs("same"),
    runs("same")
  );
  let script = [
    Say::call("mcp__harness__run_command", runs("one")),
    Say::call("mcp__harness__delegate", first.clone()),
    Say::Code(code),
    Say::text("Done."),
  ];
  let cast = Cast::default();
  cast.plays(CLAUDE, says("first", "Something."));
  cast.plays(CLAUDE, says("second", "Something else."));
  let agents = Real {
    home: tempfile::tempdir().unwrap(),
    model: Model::start(script).await,
    cast: cast.clone(),
  };
  let office = Office::with(Arc::new(agents), cast, &[]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  room
    .say(message("Do it."), &with(CODEX), &CancellationToken::new())
    .await
    .unwrap();

  let mut seen: Vec<What> = Vec::new();
  while !matches!(seen.last(), Some(What::Ended(_))) {
    let more = screen
      .until(|what| matches!(what, What::Asked { .. } | What::Ended(_)))
      .await;
    for (number, what) in more {
      if let What::Asked { .. } = &what {
        let yes = Reply::Decision(Decision::Allow { offer: None });
        room.chat().answer(number, yes).unwrap();
      }
      seen.push(what);
    }
  }
  assert_eq!(seen.last(), Some(&What::Ended(Ended::Done)), "{seen:#?}");

  // The step with this id, which has to be there before the one that names it.
  let step = |id: &str, before: usize| {
    let mut steps = seen[..before].iter().filter_map(|what| match what {
      What::Step(Step::ToolCall(call)) if call.id == id => Some(call.clone()),
      _ => None,
    });
    steps.next().unwrap_or_else(|| panic!("no step {id} in {seen:#?}"))
  };
  let (mut asked, mut handed_on) = (BTreeSet::new(), Vec::new());
  for (place, what) in seen.iter().enumerate() {
    match what {
      What::Asked {
        question: Question::Approval(approval),
        ..
      } => {
        assert_eq!(step(&approval.call.id, place), approval.call);
        asked.insert(approval.call.id.clone());
      }
      What::Helped(Helped {
        helper,
        what: HelperNews::Begun { call, .. },
      }) => {
        handed_on.push(step(call, place).arguments);
        // Its end stands before the answer of this call.
        let behind = &seen[place..];
        let what = HelperNews::Ended(Ended::Done);
        let ends = What::Helped(Helped { helper: *helper, what });
        let ends = behind.iter().position(|what| *what == ends);
        let answer = |what: &What| matches!(what, What::Step(Step::ToolResult { id, .. }) if id == call);
        let answered = behind.iter().position(answer);
        assert!(
          ends.is_some() && ends < answered,
          "{ends:?} {answered:?} in {behind:#?}"
        );
      }
      _ => {}
    }
  }
  assert_eq!((asked.len(), handed_on), (4, vec![first, second]), "{seen:#?}");
  let tasks = room.tasks().watch().borrow().clone();
  for task in &tasks {
    let call = step(&task.call, seen.len());
    assert_eq!(call.arguments["command"], task.command);
  }
  let named: BTreeSet<_> = tasks.into_iter().map(|task| task.call).collect();
  assert_eq!(named, asked);
}
