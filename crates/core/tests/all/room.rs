use crate::support::program::here;
use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, join, join_all, pending};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Value, json};
use simpleharness_core::agent::{Agent, Browser, ClaudeCode, Endpoint};
use simpleharness_core::event::{Ended, FailureKind, Step};
use simpleharness_core::helpers::{Helped, HelperNews};
use simpleharness_core::secret::Secret;
use simpleharness_core::server::ToolServer;
use simpleharness_core::settings::{AgentKind, Change, NewAccount, NewSecret, SettingsError, SettingsStore, Typed};
use simpleharness_core::tasks::TaskState;
use simpleharness_core::tools::ToolDefinition;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::work::room::{Agents, OfSettings, Room};
use simpleharness_link::approval::{Decision, Need, Offer};
use simpleharness_link::chat::{Now, Question, Reply, What};
use simpleharness_link::messages::With;
use simpleharness_link::question::{Picked, PlanReply, Who};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::claude_code::{Held, tools_of};
use crate::server::Client;
use crate::support::model::{Model, Say};
use crate::support::project::{edit, refused, succeeds};
use crate::web::Site;
use notes::Notes;
use office::{CLAUDE, CODEX, Cast, Office, Scene, Screen, Stage, in_time, message, says, scene, steers, until, with};

mod back;
mod goal;
mod helpers;
mod later;
mod looking_back;
pub mod notes;
pub mod office;
mod plans;
mod programs;
mod scripts;
mod servers;
mod slash;
mod suggesting;
mod waking;
mod without_secrets;

const PATCH: &str = "*** Begin Patch\n*** Add File: c.txt\n+three\n*** End Patch";
const SKILL: &str = "---\nname: greet\ndescription: How to greet.\n---\nSay hello.";

fn calls(seen: &[What]) -> Vec<String> {
  let steps = seen.iter().filter_map(|what| match what {
    What::Step(step) => Some(step),
    What::Helped(Helped {
      what: HelperNews::Step(step),
      ..
    }) => Some(step),
    _ => None,
  });
  let calls = steps.filter_map(|step| match step {
    Step::ToolCall(call) => Some(call.tool.clone()),
    _ => None,
  });
  calls.collect()
}

fn helped(seen: &[What]) -> Vec<Helped> {
  let news = seen.iter().filter_map(|what| match what {
    What::Helped(helped) => Some(helped.clone()),
    _ => None,
  });
  news.collect()
}

#[tokio::test]
async fn changes_refresh_during_a_turn_after_commands_server_tools_and_background_tasks() {
  let office = Office::new(&[]).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let path = office.path("app/server.txt");
  let files = room.chat().changed_files();
  let play = async move |stage: Stage| {
    for path in ["command.txt", "server.txt", "background.txt"] {
      succeeds(stage.uses("write_file", json!({"path":path, "content":"one\n"})).await);
    }
    let command = here("Remove-Item -LiteralPath command.txt", "rm command.txt");
    succeeds(stage.uses("run_command", json!({"command":command})).await);
    until(|| files.borrow().len() == 2).await;
    succeeds(stage.uses("find_tools", json!({"query":"note 7"})).await);
    fs::remove_file(path).unwrap();
    succeeds(
      stage
        .uses("call_tool", json!({"name":"notes__note_7","arguments":{}}))
        .await,
    );
    until(|| files.borrow().len() == 1).await;
    let command = here(
      "[Console]::In.ReadLine(); Remove-Item -LiteralPath background.txt",
      "read -r line; rm background.txt",
    );
    let run = json!({"command":command, "run_in_background":true, "wake":"never"});
    succeeds(stage.uses("run_command", run).await);
    succeeds(stage.uses("send_to_task", json!({"task":2,"text":"go"})).await);
    until(|| files.borrow().is_empty()).await;
  };
  office.cast.plays(CLAUDE, scene(play));
  screen.say(&room, "Clean up.", CLAUDE).await;
  assert!(room.chat().changed_files().borrow().is_empty());
}

/// Of a browser there is none here: `web_fetch` then reads the page without one, and only `browser` cannot do its work.
#[tokio::test]
async fn room_has_every_tool() {
  let office = Office::new(&[("app/a.txt", "one\n"), ("app/.agents/skills/greet/SKILL.md", SKILL)]).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);

  let site = Site::of(&[("/page", "<h1>Ferry timetable</h1>")]).await;
  let page = site.url("/page");
  office.cast.plays(CODEX, says("helper", "It is a list."));
  office.cast.plays(CODEX, says("helper", "It still is."));
  let (tell, told) = oneshot::channel();
  let play = async move |stage: Stage| {
    let _ = tell.send(stage.offered());
    let command = here(
      "$line = [Console]::In.ReadLine(); \"got $line\"; Start-Sleep 600",
      "read -r line; echo \"got $line\"; sleep 600",
    );
    for (tool, arguments, answer) in [
      ("list_files", json!({}), "a.txt"),
      ("search", json!({"pattern": "o.e"}), "a.txt"),
      ("read_file", json!({"path": "a.txt"}), "one"),
      ("edit_file", edit("a.txt", "one", "two"), ""),
      ("write_file", json!({"path": "b.txt", "content": "b"}), ""),
      ("apply_patch", json!({"patch": PATCH}), ""),
      (
        "run_command",
        json!({"command": command, "run_in_background": true}),
        "task 1",
      ),
      ("send_to_task", json!({"task": 1, "text": "hello"}), "got it"),
      ("task_output", json!({"task": 1, "wait_for": "output"}), "got hello"),
      ("list_tasks", json!({}), "got $line"),
      ("stop_task", json!({"task": 1}), "was stopped"),
      (
        "ask_user",
        json!({"questions": [{"question": "Which one?"}]}),
        "The second.",
      ),
      (
        "present_plan",
        json!({"title": "Look", "plan": "At all."}),
        "approved the plan",
      ),
      (
        "update_plan",
        json!({"plan": [{"step": "Look.", "status": "in_progress"}]}),
        "",
      ),
      ("skill", json!({"skill": "greet"}), "Say hello."),
      ("list_mcp_resources", json!({}), "notes://a"),
      (
        "read_mcp_resource",
        json!({"server": "notes", "uri": "notes://a"}),
        "Buy milk.",
      ),
      (
        "delegate",
        json!({"agent": "Codex", "task": "What is it?"}),
        "It is a list.",
      ),
      ("helpers", json!({}), "- Helper 1, `What is it?`, `Codex`: is done."),
      (
        "send_message",
        json!({"helper": 1, "message": "And now?"}),
        "works in the background",
      ),
      ("list_chats", json!({}), "is this one"),
      (
        "hold_file",
        json!({"files": ["a.txt"], "reason": "I change it."}),
        "holds `a.txt` now",
      ),
      ("find_tools", json!({"query": "note 7"}), "notes__note_7"),
      ("call_tool", json!({"name": "notes__note_7", "arguments": {}}), "note_7"),
      ("web_search", json!({"query": "ferries"}), "ferries for claude-code"),
      ("web_fetch", json!({"url": page}), "Ferry timetable"),
    ] {
      let said = succeeds(stage.uses(tool, arguments).await);
      assert!(said.contains(answer), "{tool}: {said}");
    }
    let script = json!({"code": "show(1);"});
    refused(stage.uses("browser", script).await, "There is no browser");
    for (tool, arguments) in [
      ("terminal_output", json!({})),
      ("send_to_terminal", json!({"text": "x"})),
    ] {
      let why = here("Only the user can open one", "There is no terminal on this system");
      refused(stage.uses(tool, arguments).await, why);
    }
    let winter = json!({"branch_name": "winter"});
    refused(
      stage.uses("worktree_add", winter.clone()).await,
      "No worktree was made: ",
    );
    refused(
      stage.uses("worktree_delete", winter).await,
      "There is no worktree with the branch `winter`",
    );
    let suggests = json!({"name": "Harbour", "brief": "Look at the harbour."});
    refused(
      stage.uses("start_chat", suggests).await,
      "The user does not want this chat",
    );
  };
  office.cast.plays(CLAUDE, scene(play));

  room
    .say(
      message("Use all of them."),
      &with(CLAUDE),
      None,
      &CancellationToken::new(),
    )
    .await
    .unwrap();
  let (number, question) = screen.asked().await;
  assert!(matches!(&question, Question::Choices(choices) if choices[0].question == "Which one?"));
  let picked = Picked {
    words: Some("The second.".into()),
    ..Picked::default()
  };
  room.chat().answer(number, Reply::Picked(vec![picked])).unwrap();
  let (number, question) = screen.asked().await;
  assert!(matches!(&question, Question::Plan(plan) if plan.title == "Look"));
  let start = PlanReply::Start { allow_edits: false };
  room.answer(number, Reply::Plan(start)).await.unwrap();
  let (number, question) = screen.asked().await;
  assert!(matches!(&question, Question::NewChat(suggested) if suggested.name == "Harbour"));
  room.answer(number, Reply::Dropped).await.unwrap();
  screen.done().await;

  let offered = told.await.unwrap();
  let expected = "read_file list_files search edit_file write_file apply_patch run_command task_output send_to_task \
                  list_tasks stop_task web_search web_fetch browser ask_user update_plan skill list_mcp_resources \
                  read_mcp_resource terminal_output send_to_terminal present_plan send_message list_chats start_chat \
                  hold_file worktree_add worktree_delete delegate helpers find_tools call_tool";
  assert_eq!(offered.join(" "), expected);
  // `call_tool` is in there as the tool that was meant. Only those that take their time have a record of their
  // beginning.
  let log = office.log(room.chat().id());
  let mut used: Vec<_> = log
    .iter()
    .filter(|record| !record.begun)
    .map(|record| &*record.tool)
    .collect();
  used.sort_unstable();
  let mut expected: Vec<_> = expected.split(' ').filter(|tool| *tool != "call_tool").collect();
  expected.push("notes__note_7");
  expected.sort_unstable();
  assert_eq!(used, expected);
  assert_eq!(fs::read_to_string(office.path("app/a.txt")).unwrap(), "two\n");
  assert_eq!(fs::read_to_string(office.path("app/c.txt")).unwrap(), "three\n");

  let instructions = &office.cast.given()[0].instructions;
  for part in [
    "`mcp__harness__delegate`, `mcp__harness__helpers`, `mcp__harness__find_tools`, `mcp__harness__call_tool`",
    &*office.project,
    here("Windows 1", "macOS"),
    here("PowerShell", "zsh"),
    "runs at once",
  ] {
    assert!(instructions.contains(part), "{part}\n\n{instructions}");
  }
}

#[tokio::test]
async fn room_keeps_no_secret_of_a_command_and_of_no_file_that_has_one() {
  let value = "made-up/Value.4711";
  let office = Office::new(&[("app/a.txt", "name: a\n")]).await;
  let secret = Change::AddSecret(NewSecret {
    name: "TOKEN".into(),
    value: Typed::new(value),
    purpose: String::new(),
    project: None,
  });
  office.parts.settings.change(secret).await.unwrap();
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let command = here(
    "\"got $env:TOKEN\"; Add-Content a.txt \"key: $env:TOKEN\" -Encoding ascii",
    "echo \"got $TOKEN\"; echo \"key: $TOKEN\" >> a.txt",
  );
  let play = async move |stage: Stage| {
    let run = json!({"command": command, "secrets": ["TOKEN"]});
    assert!(succeeds(stage.uses("run_command", run).await).contains("got [hidden]"));
    assert!(succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await).contains("key: [hidden]"));
    succeeds(stage.uses("edit_file", edit("a.txt", "name: a", "name: b")).await);
  };
  office.cast.plays(CLAUDE, scene(play));
  room
    .say(message("Use it."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let (number, question) = screen.asked().await;
  assert!(!format!("{question:?}").contains(value));
  let yes = Decision::Allow { offer: Some(0) };
  room.answer(number, Reply::Decision(yes)).await.unwrap();
  let seen = screen.done().await;
  assert!(!format!("{seen:?}").contains(value));
  assert!(fs::read_to_string(office.path("app/a.txt")).unwrap().contains(value));
  room.chat().all_saved().await;
  is_kept_only_in(&office, value, &["a.txt"]);
}

#[tokio::test]
async fn room_runs_a_call_with_a_secret_in_it_and_keeps_the_call_without() {
  let value = "made-up/Value.4711";
  let office = Office::new(&[]).await;
  let secret = Change::AddSecret(NewSecret {
    name: "TOKEN".into(),
    value: Typed::new(value),
    purpose: String::new(),
    project: None,
  });
  office.parts.settings.change(secret).await.unwrap();
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let repeats = |file: &str| {
    json!({
      "command": format!("echo '{value}' > {file}"),
      "description": format!("Writes {value} into a file"),
    })
  };
  let (own, its, found) = (repeats("own.txt"), repeats("its.txt"), repeats("found.txt"));
  let helps = async move |stage: Stage| {
    succeeds(stage.uses("run_command", its).await);
  };
  office.cast.plays(CODEX, scene(helps));
  let play = async move |stage: Stage| {
    let uses = json!({"command": "echo a", "secrets": ["TOKEN"]});
    succeeds(stage.uses("run_command", uses).await);
    succeeds(stage.uses("run_command", own).await);
    let through = json!({"name": "run_command", "arguments": found});
    succeeds(stage.uses("call_tool", through).await);
    let order = json!({"agent": "Codex", "name": "repeats", "task": "Repeat it."});
    succeeds(stage.uses("delegate", order).await);
  };
  office.cast.plays(CLAUDE, scene(play));
  let given_up = CancellationToken::new();
  room
    .say(message("Use it."), &with(CLAUDE), None, &given_up)
    .await
    .unwrap();
  let (number, _) = screen.asked().await;
  let yes = Decision::Allow { offer: Some(0) };
  room.answer(number, Reply::Decision(yes)).await.unwrap();
  let seen = format!("{:?}", screen.done().await);
  assert!(!seen.contains(value), "{seen}");
  assert_eq!(seen.matches("Writes [hidden] into a file").count(), 3, "{seen}");
  let files = ["own.txt", "its.txt", "found.txt"];
  for file in files {
    let bytes = fs::read(office.path(&format!("app/{file}"))).unwrap();
    let written: Vec<_> = bytes.into_iter().filter(|byte| *byte != 0).collect();
    assert!(String::from_utf8_lossy(&written).contains(value), "{file}");
  }
  room.chat().all_saved().await;
  is_kept_only_in(&office, value, &files);
}

fn is_kept_only_in(office: &Office, value: &str, files: &[&str]) {
  let mut looked_at = 0;
  let mut folders = vec![office.path("")];
  while let Some(folder) = folders.pop() {
    for entry in fs::read_dir(folder).unwrap() {
      let entry = entry.unwrap();
      if entry.file_type().unwrap().is_dir() {
        folders.push(entry.path());
      } else if !files.iter().any(|file| entry.file_name() == **file) {
        looked_at += 1;
        let bytes = fs::read(entry.path()).unwrap_or_default();
        let has = bytes.windows(value.len()).any(|part| part == value.as_bytes());
        assert!(!has, "{}", entry.path().display());
      }
    }
  }
  assert!(looked_at > 1);
}

#[tokio::test]
async fn room_says_which_argument_of_a_tool_is_wrong() {
  let office = Office::new(&[]).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let room = office.room(Mode::Autopilot).await;
  let play = async |stage: Stage| {
    let tools = stage.turn.tools.definitions();
    assert_eq!(tools.len(), 32);
    for tool in tools {
      let unknown = stage.uses(&tool.name, json!({"made_up": 1})).await;
      refused(unknown, "The arguments are wrong: unknown field `made_up`, ");
      for (name, about) in tool.parameters["properties"].as_object().into_iter().flatten() {
        let (kind, wrong) = match about["type"].as_str().unwrap() {
          "string" => ("a string, not a list.", json!([])),
          "integer" => (", not a string.", json!("1")),
          "boolean" => ("`true` or `false`, not 1.", json!(1)),
          "array" => ("a list, not an object.", json!({})),
          "object" => ("an object, not a string.", json!("{}")),
          other => panic!("{other}"),
        };
        let answer = stage.uses(&tool.name, json!({name: wrong})).await;
        assert!(answer.text.contains(kind), "{}", answer.text);
        refused(answer, &format!("The arguments are wrong: `{name}` has to be "));
      }
    }
  };
  office.cast.plays(CLAUDE, scene(play));
  Screen::of(&room).say(&room, "Use them wrongly.", CLAUDE).await;
}

const RULES: &str = "Look with `search`, then with `read_file`.";
const SEARCHING: &str = "- searching: How to `search`, and when to `run_command`.";

fn others_words() -> [(&'static str, &'static str); 2] {
  let skill = "---\nname: searching\ndescription: How to `search`, and when to `run_command`.\n---\nLook.";
  [
    ("app/AGENTS.md", RULES),
    ("app/.agents/skills/searching/SKILL.md", skill),
  ]
}

#[tokio::test]
async fn room_names_the_tools_as_each_agent_calls_them() {
  let office = Office::new(&others_words()).await;
  let room = office.room(Mode::Autopilot).await;
  office.cast.plays(CLAUDE, says("helper", "Yes."));
  let gives = async |stage: Stage| {
    let task = json!({"agent": "Claude Code", "task": "Is it so?"});
    succeeds(stage.uses("delegate", task).await);
  };
  office.cast.plays(CODEX, scene(gives));
  Screen::of(&room).say(&room, "Look.", CODEX).await;

  let given = office.cast.given();
  let [codex, claude] = [0, 1].map(|at| given[at].instructions.replace(RULES, "<rules>"));
  assert!(codex.contains("<rules>") && claude.contains("<rules>"), "{claude}");
  assert!(
    codex.contains("- Find the place with `search`") && codex.contains("`delegate`"),
    "{codex}"
  );
  assert!(!codex.contains("mcp__"), "{codex}");
  assert!(
    claude.contains("- Find the place with `mcp__harness__search`"),
    "{claude}"
  );
  for short in ["`search`", "`read_file`", "delegate"] {
    assert!(!claude.contains(short), "{short}\n\n{claude}");
  }
}

struct Real<F> {
  claude: F,
  cast: Cast,
}

impl<F: Fn() -> ClaudeCode + Send + Sync + 'static> Agents for Real<F> {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    if account != CLAUDE {
      return self.cast.agent(settings, account, browser);
    }
    let claude = (self.claude)();
    Box::pin(async { Ok(Arc::new(claude) as Arc<dyn Agent>) })
  }
}

/// In the words of others a tool can stand without what it needs in front.
fn have_whole_names(told: &str, tools: &[ToolDefinition]) {
  assert_eq!(tools.len(), 32);
  let named_whole = "`mcp__harness__read_file`, not `read_file`";
  // What is found on demand is not in Claude Code's own list, so nothing stands in front of it, and our door would not
  // know it by a whole name.
  let on_demand = "Only a tool that `mcp__harness__find_tools` finds has nothing in front of its name, wherever you \
                   read it: give that name to `mcp__harness__call_tool` as it is.";
  for part in [RULES, named_whole, on_demand] {
    assert!(told.contains(part), "{part} is missing: {told}");
  }
  let mut texts = vec![told.replace(RULES, "").replace(named_whole, "")];
  for tool in tools {
    // Claude Code cuts what is longer, without a word.
    let length = tool.description.chars().count();
    assert!(length <= 4096, "{}: {length}", tool.name);
    if tool.name == "skill" {
      assert!(tool.description.ends_with(SEARCHING), "{}", tool.description);
    }
    texts.push(format!(
      "{}: {} {}",
      tool.name,
      tool.description.replace(SEARCHING, ""),
      tool.parameters
    ));
  }
  for text in &texts {
    for tool in tools {
      assert!(!text.contains(&format!("`{}`", tool.name)), "`{}` in {text}", tool.name);
    }
  }
  let says = |tool: &str, part: &str| {
    let found = tools.iter().find(|one| one.name == tool).unwrap();
    let all = format!("{} {}", found.description, found.parameters);
    assert!(all.contains(part), "{part} is missing: {all}");
  };
  says("run_command", "`mcp__harness__task_output` reads what they print.");
  says(
    "run_command",
    "Rename, move or delete text files with `mcp__harness__apply_patch`",
  );
  says(
    "apply_patch",
    "rename or move (`*** Move to`) and delete (`*** Delete File`)",
  );
  for tool in ["apply_patch", "run_command"] {
    says(tool, "Remove-Item, del, rm");
  }
  says("call_tool", "that `mcp__harness__find_tools` has given you");
  // Such a tool is not offered. It is called by this name, through the other one.
  says("find_tools", "with `mcp__harness__call_tool`");
  says(
    "find_tools",
    "What there is: `schedule`, `chat_history`, `notes__note_1`, ",
  );
}

#[tokio::test]
async fn room_tells_claude_code_the_whole_names_of_all_tools() {
  let held = Arc::new(Held::new());
  let (program, cast) = (held.clone(), Cast::default());
  let agents = Real {
    claude: move || program.agent(),
    cast: cast.clone(),
  };
  let office = Office::with(Arc::new(agents), cast, &others_words()).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  room
    .say(message("Look."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let (told, client) = held.given().await;
  let tools = tools_of(&client).await;
  let found = client.call(3, "find_tools", json!({"query": "note 7"})).await;
  let found = found["result"]["content"][0]["text"].as_str().unwrap();
  assert!(found.contains("\n## notes__note_7\n"), "{found}");
  let through = json!({"name": "notes__note_7", "arguments": {}});
  let answer = client.call(4, "call_tool", through).await;
  assert_eq!(answer["result"]["content"][0]["text"], "note_7");
  held.goes_on();
  screen.done().await;
  have_whole_names(&told, &tools);
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_tells_its_model_the_whole_names_of_all_tools() {
  let model = Model::start([
    Say::call("mcp__harness__search", json!({"pattern": "o.e"})),
    Say::text("One."),
  ])
  .await;
  let home = tempfile::tempdir().unwrap();
  let (folder, url) = (home.path().to_owned(), model.url.clone());
  let claude = move || {
    ClaudeCode::new(Some(folder.join("account")), &folder).with_endpoint(Endpoint {
      url: url.clone(),
      key: Secret::new("made-up"),
    })
  };
  let cast = Cast::default();
  let agents = Real {
    claude,
    cast: cast.clone(),
  };
  let files = [&others_words()[..], &[("app/a.txt", "one\n")]].concat();
  let office = Office::with(Arc::new(agents), cast, &files).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let room = office.room(Mode::Autopilot).await;
  let seen = Screen::of(&room).say(&room, "Look.", CLAUDE).await;
  assert_eq!(calls(&seen), ["search"]);

  let asked = model.asked();
  assert_eq!(asked.len(), 2);
  for request in &asked {
    let list = |field: &str| request.body[field].as_array().unwrap().iter();
    let told: Vec<_> = list("system").filter_map(|part| part["text"].as_str()).collect();
    let tools = list("tools").map(|tool| ToolDefinition {
      name: tool["name"]
        .as_str()
        .unwrap()
        .trim_start_matches("mcp__harness__")
        .into(),
      description: tool["description"].as_str().unwrap().into(),
      parameters: tool["input_schema"].clone(),
    });
    have_whole_names(&told.join("\n"), &tools.collect::<Vec<_>>());
  }
}

async fn calls_a_note(stage: &Stage) {
  let arguments = json!({"name": "notes__note_7", "arguments": {}});
  succeeds(stage.uses("call_tool", arguments).await);
  refused(
    stage.uses("call_tool", json!({"name": "call_tool"})).await,
    "cannot call itself",
  );
}

#[tokio::test]
async fn room_shows_the_tool_that_is_meant() {
  let office = Office::new(&[]).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let room = office.room(Mode::Autopilot).await;
  office
    .cast
    .plays(CODEX, scene(async |stage: Stage| calls_a_note(&stage).await));
  let play = async |stage: Stage| {
    calls_a_note(&stage).await;
    let task = json!({"agent": "Codex", "task": "Call it too."});
    succeeds(stage.uses("delegate", task).await);
  };
  office.cast.plays(CLAUDE, scene(play));
  let seen = Screen::of(&room).say(&room, "Call it.", CLAUDE).await;
  let once = ["notes__note_7", "call_tool"];
  assert_eq!(calls(&seen), [&once[..], &["delegate"], &once].concat());
}

#[tokio::test]
async fn room_gives_work_to_a_helper_that_goes_on_in_a_new_room() {
  let office = Office::new(&[("app/a.txt", "one"), ("app/AGENTS.md", "Never use tabs.")]).await;
  office
    .cast
    .lists(CODEX, vec![helpers::model("large", "Large", &["low"])]);
  office
    .change(Change::AccountModel {
      account: CODEX.into(),
      model: Some("large".into()),
      effort: Some("low".into()),
    })
    .await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);

  let helps = async |stage: Stage| {
    stage.step(Step::Session("h1".into())).await;
    assert!(
      !stage.offered().contains(&"delegate".to_owned()),
      "{:?}",
      stage.offered()
    );
    let again = json!({"agent": "Claude Code", "task": "You do it."});
    refused(stage.uses("delegate", again).await, "There is no tool `delegate`");
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    let command = json!({"command": "echo done"});
    succeeds(stage.uses("run_command", command).await);
    stage.step(Step::Text("It says one.".into())).await;
  };
  office.cast.plays(CODEX, scene(helps));
  let gives = async |stage: Stage| {
    let task = json!({"agent": "Codex", "name": "a.txt", "task": "Read a.txt."});
    let said = succeeds(stage.uses("delegate", task).await);
    assert!(said.contains("Helper 1") && said.contains("It says one."), "{said}");
  };
  office.cast.plays(CLAUDE, scene(gives));
  room
    .say(
      message("What does it say?"),
      &with(CLAUDE),
      None,
      &CancellationToken::new(),
    )
    .await
    .unwrap();
  let asked = screen.until(|what| matches!(what, What::Asked { .. })).await;
  let Some((number, What::Asked { who, .. })) = asked.last().cloned() else {
    panic!("{asked:?}")
  };
  let codex = Who {
    agent: "Codex".into(),
    helper_of: Some("Claude Code".into()),
    helper: Some(1),
    script: None,
  };
  assert_eq!(who, codex);
  let yes = Reply::Decision(simpleharness_link::approval::Decision::Allow { offer: None });
  room.chat().answer(number, yes).unwrap();
  let mut seen: Vec<_> = asked.into_iter().map(|(_, what)| what).collect();
  seen.extend(screen.done().await);
  let news = helped(&seen);
  assert!(news.iter().all(|news| news.helper == 1));
  let HelperNews::Begun { by, name, task, .. } = &news[0].what else {
    panic!("{:?}", news[0])
  };
  assert_eq!((name.as_str(), task.as_str()), ("a.txt", "Read a.txt."));
  assert_eq!((by.agent.as_str(), by.account.as_str()), ("Codex", CODEX));
  assert_eq!(
    (by.model.as_deref(), by.effort.as_deref()),
    (Some("large"), Some("low"))
  );
  assert_eq!(news.last().unwrap().what, HelperNews::Ended(Ended::Done));

  let given = office.cast.last();
  assert_eq!((given.account.as_str(), given.prompt.as_str()), (CODEX, "Read a.txt."));
  assert_eq!(
    (given.model.as_deref(), given.effort.as_deref()),
    (Some("large"), Some("low"))
  );
  for part in ["You are a helper", "Never use tabs.", "`run_command`"] {
    assert!(given.instructions.contains(part), "{part}\n\n{}", given.instructions);
  }
  assert!(!given.instructions.contains("`delegate`"), "{}", given.instructions);
  let log = office.log(room.chat().id());
  let reads = log.iter().find(|record| record.tool == "read_file").unwrap();
  assert_eq!(reads.helper_of.as_deref(), Some("Claude Code"));
  assert_eq!(
    (reads.model.as_deref(), reads.effort.as_deref()),
    (Some("large"), Some("low"))
  );

  until(|| !room.works()).await;
  let chat = room.chat().id();
  let helpers = Arc::downgrade(room.helpers());
  drop(room);
  assert!(helpers.upgrade().is_none());
  let log = office.path(&format!("logs/{chat}.jsonl"));
  until(|| ToolLog::open(&log).is_ok()).await;

  let room = office.open(chat).await;
  office.cast.plays(CODEX, says("h1", "Still one."));
  office.cast.plays(CODEX, says("h2", "One."));
  let goes_on = async |stage: Stage| {
    let task = json!({"agent": "Codex", "task": "Look again.", "helper": 1});
    let said = succeeds(stage.uses("delegate", task).await);
    assert!(said.contains("Still one."), "{said}");
    let task = json!({"agent": "Codex", "task": "Read a.txt."});
    let said = succeeds(stage.uses("delegate", task).await);
    assert!(said.contains("Helper 2"), "{said}");
  };
  office.cast.plays(CLAUDE, scene(goes_on));
  screen.say(&room, "And now?", CLAUDE).await;
  let given = office.cast.given();
  let [.., first, second] = &given[..] else { panic!() };
  assert_eq!(
    (first.prompt.as_str(), first.session.as_deref()),
    ("Look again.", Some("h1"))
  );
  assert_eq!(second.session, None);
}

fn gate() -> (oneshot::Sender<()>, impl Future<Output = ()> + Send) {
  let (open, opened) = oneshot::channel();
  (open, async move { opened.await.unwrap() })
}

#[tokio::test]
async fn room_takes_what_is_set_with_the_next_turn() {
  let office = Office::new(&[("app/a.txt", "one"), ("other/b.txt", "two")]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  let has = |stage: &Stage, tool: &str| stage.offered().iter().any(|name| name == tool);

  let (go, going) = gate();
  let works = async move |stage: Stage| {
    going.await;
    // It was told of it when it began.
    assert!(has(&stage, "delegate"));
    refused(
      stage.uses("skill", json!({"skill": "greet"})).await,
      "There is no skill",
    );
  };
  office.cast.plays(CLAUDE, scene(works));
  room
    .say(message("Begin."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  assert!(room.works());
  office
    .change(Change::AccountModel {
      account: CLAUDE.into(),
      model: Some("large".into()),
      effort: Some("low".into()),
    })
    .await;
  office.change(Change::Delegation(false)).await;
  office
    .change(Change::Trust {
      project: office.project.clone(),
      folder: office.shown("other"),
    })
    .await;
  fs::write(office.path("app/AGENTS.md"), "Never use tabs.").unwrap();
  fs::create_dir_all(office.path("home/.agents/skills/greet")).unwrap();
  fs::write(office.path("home/.agents/skills/greet/SKILL.md"), SKILL).unwrap();
  room
    .say(message("Hurry."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let waits = screen.waiting().await;
  assert_eq!(waits[0].by.model.as_deref(), Some("large"));
  room.chat().take_out(waits[0].number, pending()).await.unwrap().unwrap();
  let too_early = room
    .try_again(&with(CLAUDE), &CancellationToken::new())
    .await
    .unwrap_err();
  assert_eq!(too_early.kind, FailureKind::Other);
  assert_eq!(
    too_early.told.sentence,
    "An agent is still working in this chat. Stop it or wait until it is done."
  );
  go.send(()).unwrap();
  screen.done().await;
  let given = office.cast.last();
  assert_eq!((given.model, given.effort), (None, None));
  assert!(given.instructions.contains("`mcp__harness__delegate`"));

  let works = async move |stage: Stage| {
    assert!(!has(&stage, "delegate"));
    refused(
      stage.uses("delegate", json!({"agent": "Codex", "task": "Look."})).await,
      "There is no tool",
    );
    succeeds(stage.uses("skill", json!({"skill": "greet"})).await);
    // It would ask, and nobody answers.
    succeeds(stage.uses("read_file", json!({"path": "../other/b.txt"})).await);
  };
  office.cast.plays(CLAUDE, scene(works));
  screen.say(&room, "Go on.", CLAUDE).await;
  let given = office.cast.last();
  assert_eq!(
    (given.model.as_deref(), given.effort.as_deref()),
    (Some("large"), Some("low"))
  );
  for part in ["Never use tabs.", &office.shown("other")] {
    assert!(given.instructions.contains(part), "{part}\n\n{}", given.instructions);
  }
  assert!(!given.instructions.contains("delegate"));

  office.cast.plays(CLAUDE, says("s", "Yes."));
  let other = With {
    model: Some("small".into()),
    ..with(CLAUDE)
  };
  room
    .say(message("Quick."), &other, None, &CancellationToken::new())
    .await
    .unwrap();
  screen.done().await;
  let given = office.cast.last();
  assert_eq!((given.model.as_deref(), given.effort), (Some("small"), None));
}

#[tokio::test]
async fn room_keeps_folders_that_are_trusted_in_the_chat() {
  let office = Office::new(&[("other/b.txt", "two"), ("third/c.txt", "three")]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  let is_folder = |offer: &Offer| matches!(offer, Offer::Folder(_));
  let reads = |path: &'static str| {
    scene(async move |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path": path})).await);
    })
  };

  office.cast.plays(CODEX, reads("../third/c.txt"));
  let (go, going) = gate();
  let play = async move |stage: Stage| {
    succeeds(stage.uses("read_file", json!({"path": "../other/b.txt"})).await);
    let task = json!({"agent": "Codex", "task": "Read the third."});
    succeeds(stage.uses("delegate", task).await);
    going.await;
  };
  office.cast.plays(CLAUDE, scene(play));
  let mut settings = office.parts.settings.follow();
  room
    .say(message("Read them."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  screen.allow(is_folder).await;
  screen.allow(is_folder).await;
  let both = [office.shown("other"), office.shown("third")];
  let saved = settings.wait_for(|settings| settings.project(&office.project).unwrap().trusted == both);
  drop(in_time(saved).await.unwrap());
  go.send(()).unwrap();
  screen.done().await;

  let another = office.room(Mode::Write).await;
  office.cast.plays(CLAUDE, reads("../other/b.txt"));
  Screen::of(&another).say(&another, "Read it.", CLAUDE).await;

  let gone = Change::Distrust {
    project: office.project.clone(),
    folder: office.shown("other"),
  };
  office.change(gone).await;
  let play = async move |stage: Stage| {
    succeeds(stage.uses("read_file", json!({"path": "../third/c.txt"})).await);
    refused(
      stage.uses("read_file", json!({"path": "../other/b.txt"})).await,
      "The user said no",
    );
  };
  office.cast.plays(CLAUDE, scene(play));
  room
    .say(message("Once more."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let (number, approval) = screen.approval().await;
  assert!(matches!(&approval.needs[..], [Need::Read { path, outside: true, .. }] if path.ends_with("b.txt")));
  room.chat().answer(number, Reply::Dropped).unwrap();
  screen.done().await;
  assert_eq!(office.set().trusted, [office.shown("third")]);
}

struct Leaves(mpsc::UnboundedSender<&'static str>);

impl Drop for Leaves {
  fn drop(&mut self) {
    let _ = self.0.send("left");
  }
}

struct Busy {
  office: Office,
  room: Arc<Room>,
  screen: Screen,
  notes: Notes,
  agents: mpsc::UnboundedReceiver<&'static str>,
  /// The program ends with it.
  program: tokio::net::TcpStream,
}

impl Busy {
  async fn new() -> Self {
    let office = Office::new(&[]).await;
    let mut notes = Notes::start().await;
    office.connects(notes.server()).await;
    let room = office.room(Mode::Autopilot).await;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let (tell, mut agents) = mpsc::unbounded_channel();
    let helper = tell.clone();
    let helps = async move |stage: Stage| {
      stage.step(Step::Session("h1".into())).await;
      let _leaves = Leaves(helper.clone());
      helper.send("helps").unwrap();
      pending::<()>().await;
    };
    office.cast.plays(CODEX, scene(helps));
    let play = async move |stage: Stage| {
      let _leaves = Leaves(tell);
      let command = here(
        &format!("$c = [Net.Sockets.TcpClient]::new('127.0.0.1', {port}); Start-Sleep 600"),
        &format!("sleep 600 | nc 127.0.0.1 {port}"),
      )
      .to_owned();
      let command = json!({"command": command, "run_in_background": true});
      succeeds(stage.uses("run_command", command).await);
      let task = json!({"agent": "Codex", "task": "Wait."});
      let waits = json!({"name": "notes__wait", "arguments": {}});
      join(stage.uses("delegate", task), stage.uses("call_tool", waits)).await;
    };
    office.cast.plays(CLAUDE, scene(play));
    room
      .say(message("Do much."), &with(CLAUDE), None, &CancellationToken::new())
      .await
      .unwrap();
    assert_eq!(in_time(agents.recv()).await, Some("helps"));
    assert_eq!(in_time(notes.news.recv()).await, Some("waits"));
    let (program, _) = in_time(listener.accept()).await.unwrap();
    assert!(room.works());
    Self {
      office,
      screen: Screen::of(&room),
      room,
      notes,
      agents,
      program,
    }
  }

  async fn is_over(&mut self) {
    assert_eq!(in_time(self.agents.recv()).await, Some("left"));
    assert_eq!(in_time(self.agents.recv()).await, Some("left"));
    assert_eq!(in_time(self.notes.news.recv()).await, Some("left"));
    // Windows says that the connection was reset, or that it is over.
    assert!(matches!(in_time(self.program.read(&mut [0])).await, Ok(0) | Err(_)));
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn room_that_is_dropped_ends_all_that_runs_in_it() {
  let mut busy = Busy::new().await;
  let chat = busy.room.chat().id();
  let helpers = Arc::downgrade(busy.room.helpers());
  // Somebody still looks at the commands. That does not keep them.
  let tasks = busy.room.tasks().clone();
  let Busy { office, room, .. } = &mut busy;
  let (parts, dropped) = (
    office.parts.clone(),
    std::mem::replace(room, office.room(Mode::Read).await),
  );
  drop(dropped);
  busy.is_over().await;
  let ended = |what: &What| matches!(what, What::Ended(_));
  let seen = busy.screen.until(ended).await;
  assert_eq!(seen.last().unwrap().1, What::Ended(Ended::Stopped));
  drop(tasks);

  let room = in_time(Room::open(parts, chat, &CancellationToken::new()))
    .await
    .unwrap();
  assert!(helpers.upgrade().is_none());
  assert!(!room.chat().is_answering() && !room.works());
  busy.office.cast.plays(CLAUDE, says("s", "Here I am."));
  let again = room.try_again(&with(CLAUDE), &CancellationToken::new()).await;
  again.unwrap();
  busy.screen.done().await;
}

/// Claude Code and Codex reach the tools over a server of ours, and are killed when their turn is stopped.
#[tokio::test(flavor = "multi_thread")]
async fn room_can_be_made_anew_after_a_program_was_killed() {
  let office = Office::new(&[("app/a.txt", "one")]).await;
  let room = office.room(Mode::Write).await;
  let chat = room.chat().id();
  let (tell, told) = oneshot::channel();
  let play = async |stage: Stage| {
    let server = ToolServer::start(stage.turn.tools.clone(), "Claude Code")
      .await
      .unwrap();
    let client = Client::connect(server.access(), "2025-11-25").await;
    let read = client.call(2, "read_file", json!({"path": "a.txt"})).await;
    tell.send(read).unwrap();
    pending::<()>().await;
  };
  office.cast.plays(CLAUDE, scene(play));
  room
    .say(message("Read it."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let read = in_time(told).await.unwrap();
  assert!(read.to_string().contains("one"), "{read}");
  room.chat().stop().await;
  drop(room);
  let begun = Instant::now();
  let room = office.open(chat).await;
  assert!(begun.elapsed() < Duration::from_secs(5), "{:?}", begun.elapsed());

  drop(room);
  office.parts.chats.delete(chat).await.unwrap();
  let log = office.path(&format!("logs/{chat}.jsonl"));
  until(|| fs::remove_file(&log).is_ok()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn room_stops_everything_and_can_be_used_again() {
  let mut busy = Busy::new().await;
  in_time(busy.room.stop_all()).await;
  assert!(!busy.room.works());
  let tasks = busy.room.tasks().watch().borrow().clone();
  assert!(matches!(tasks[0].state, TaskState::Stopped { .. }), "{tasks:?}");
  let now = busy.office.parts.chats.listed(busy.room.chat().id()).await.unwrap().now;
  assert_eq!(now, Now::Idle);
  busy.is_over().await;

  busy.office.cast.plays(CLAUDE, says("s", "Here I am."));
  busy
    .room
    .say(message("Hello?"), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  busy.screen.until(|what| *what == What::Ended(Ended::Done)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn room_asks_the_agent_whether_it_keeps_its_last_words() {
  let office = Office::new(&[]).await;
  let half = Step::Text("The first half".into());
  let told = "<cut-off>\n[Claude Code]\nThe first half\n</cut-off>\n\nThis is the user's new message to you:\n\nGo on.";
  for (account, told) in [(CLAUDE, told), (CODEX, "Go on.")] {
    let room = office.room(Mode::Write).await;
    let mut screen = Screen::of(&room);
    let says_half = half.clone();
    let play = async |stage: Stage| {
      stage.step(Step::Session("s".into())).await;
      stage.step(says_half).await;
      pending::<()>().await;
    };
    office.cast.plays(account, scene(play));
    room
      .say(message("Tell me."), &with(account), None, &CancellationToken::new())
      .await
      .unwrap();
    screen.until(|what| *what == What::Step(half.clone())).await;
    room.chat().stop().await;
    screen.until(|what| *what == What::Ended(Ended::Stopped)).await;
    office.cast.plays(account, says("s", "The other half."));
    screen.say(&room, "Go on.", account).await;
    let prompt = office.cast.last().prompt;
    assert!(prompt.ends_with(told), "{prompt}");
    assert_eq!(prompt == told, account == CODEX, "{prompt}");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn room_opened_anew_tells_a_helper_where_it_was_cut_off() {
  let office = Office::new(&[]).await;
  let gives = |order: Value| scene(async move |stage: Stage| _ = stage.uses("delegate", order).await);
  let helps = async |stage: Stage| {
    for step in [
      Step::Session("h1".into()),
      Step::Context(10),
      Step::Text("It is known.".into()),
      Step::Context(20),
      Step::Text("I write it.".into()),
    ] {
      stage.step(step).await;
    }
    succeeds(stage.uses("write_file", json!({"path": "b.txt", "content": "b"})).await);
    for step in [
      Step::Text("Gone".into()),
      Step::TakenBack(4),
      Step::Text("The first half".into()),
    ] {
      stage.step(step).await;
    }
    pending::<()>().await;
  };
  office.cast.plays(CLAUDE, scene(helps));
  office
    .cast
    .plays(CODEX, gives(json!({"agent": "Claude Code", "task": "Write it."})));
  let room = office.room(Mode::Write).await;
  let chat = room.chat().id();
  let mut screen = Screen::of(&room);
  room
    .say(message("Go."), &with(CODEX), None, &CancellationToken::new())
    .await
    .unwrap();
  let half = HelperNews::Step(Step::Text("The first half".into()));
  screen
    .until(|what| matches!(what, What::Helped(helped) if helped.what == half))
    .await;
  in_time(room.helpers().stop(1)).await;
  screen.done().await;
  until(|| !room.works()).await;
  drop((room, screen));

  let cut_off = "Your last answer was cut off before it was finished. Here is the last that you had said and done in it, in \
                 case it is missing in your own conversation.\n\n<cut-off>\n[Claude Code]\nI write it.\n\
                 - write_file: b.txt\nThe first half\n</cut-off>\n\nThis is your new task:\n\nGo on.";
  let log = office.path(&format!("logs/{chat}.jsonl"));
  for (turns, task, told) in [(1, "Go on.", cut_off), (2, "Is that all?", "Is that all?")] {
    until(|| ToolLog::open(&log).is_ok()).await;
    let room = office.open(chat).await;
    office.cast.plays(CLAUDE, says("h1", "All of it."));
    let order = json!({"agent": "Claude Code", "task": task, "helper": 1});
    office.cast.plays(CODEX, gives(order));
    let mut screen = Screen::of(&room);
    for _ in 0..turns {
      screen.done().await;
    }
    screen.say(&room, "And now?", CODEX).await;
    let given = office.cast.last();
    assert_eq!((given.account.as_str(), given.session.as_deref()), (CLAUDE, Some("h1")));
    assert_eq!(given.prompt, told);
    until(|| !room.works()).await;
  }
}

struct Lingers(std::sync::mpsc::Receiver<()>);

impl Drop for Lingers {
  fn drop(&mut self) {
    let _ = self.0.recv();
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn room_that_has_stopped_everything_has_saved_the_end_of_its_helper() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let (tell, told) = oneshot::channel();
  let (let_go, held) = std::sync::mpsc::channel();
  let helps = async move |_: Stage| {
    let _lingers = Lingers(held);
    tell.send(()).unwrap();
    pending::<()>().await;
  };
  office.cast.plays(CODEX, scene(helps));
  let play = async |stage: Stage| {
    let task = json!({"agent": "Codex", "task": "Wait."});
    stage.uses("delegate", task).await;
  };
  office.cast.plays(CLAUDE, scene(play));
  room
    .say(message("Go."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  in_time(told).await.unwrap();

  let stops = room.clone();
  let mut stopped = tokio::spawn(async move { stops.stop_all().await });
  let mut database = office.database();
  let ended = |database: &Connection| -> bool {
    let find = "SELECT ended IS NOT NULL FROM chats";
    database.query_row(find, [], |row| row.get(0)).unwrap()
  };
  until(|| ended(&database)).await;
  let blocked = database.transaction_with_behavior(TransactionBehavior::Immediate);
  let_go.send(()).unwrap();
  let end = |what: &What| matches!(what, What::Helped(helped) if matches!(helped.what, HelperNews::Ended(_)));
  screen.until(end).await;
  let early = timeout(Duration::from_millis(200), &mut stopped).await;
  assert!(early.is_err(), "the end of the helper is not saved");
  blocked.unwrap().rollback().unwrap();
  in_time(stopped).await.unwrap();
  assert!(!room.works());
}

fn waits(session: Option<&'static str>) -> Scene {
  scene(async move |stage: Stage| {
    if let Some(session) = session {
      stage.step(Step::Session(session.into())).await;
    }
    pending().await
  })
}

#[tokio::test(flavor = "multi_thread")]
async fn room_says_a_message_again_only_if_the_agent_may_not_have_it() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let after = async |text: &str, account: &str, scene: Scene| {
    office.cast.plays(account, scene);
    let turns = office.cast.given().len();
    room
      .say(message(text), &with(account), None, &CancellationToken::new())
      .await
      .unwrap();
    until(|| office.cast.given().len() > turns).await;
    let mut screen = Screen::of(&room);
    screen.until(|what| *what == What::Said(text.into())).await;
    screen
  };
  let stopped = async |text: &str, account: &str, session: Option<&'static str>| {
    let mut screen = after(text, account, waits(session)).await;
    if session.is_some() {
      screen.until(|what| matches!(what, What::Step(Step::Session(_)))).await;
    }
    in_time(room.chat().stop()).await;
    screen.until(|what| *what == What::Ended(Ended::Stopped)).await;
  };
  let answered = async |text: &str, account: &str| {
    after(text, account, says("s", "Yes.")).await.done().await;
    office.cast.last()
  };

  stopped("Fix ut.", CLAUDE, Some("s")).await;
  let given = answered("Fix it.", CLAUDE).await;
  assert_eq!(
    (given.prompt.as_str(), given.session.as_deref()),
    ("Fix it.", Some("s"))
  );
  stopped("Again.", CLAUDE, Some("s")).await;
  assert_eq!(answered("And again.", CLAUDE).await.prompt, "And again.");

  // Nobody can know whether it has this one.
  stopped("Mend ut.", CLAUDE, None).await;
  let given = answered("Mend it.", CLAUDE).await;
  assert_eq!(given.session.as_deref(), Some("s"));
  let told = "Your last turn ended before you had said or done anything, and nobody has worked in this chat since. Here is \
              what the user had written, in case it did not arrive.\n\n<chat>\n[User]\nMend ut.\n\n[Claude Code]\n(was \
              stopped by the user)\n</chat>\n\nThis is the user's new message to you:\n\nMend it.";
  assert_eq!(given.prompt, told);
  assert_eq!(answered("Thanks.", CLAUDE).await.prompt, "Thanks.");

  stopped("Try ut.", CLAUDE, None).await;
  stopped("You try it.", CODEX, None).await;
  let given = answered("Try it.", CLAUDE).await;
  assert!(
    given.prompt.starts_with("Since you were last asked, others"),
    "{}",
    given.prompt
  );
  for text in ["Try ut.", "You try it."] {
    assert_eq!(given.prompt.matches(text).count(), 1, "{}", given.prompt);
  }
}

fn told(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "Reading in the workspace runs by itself",
    Mode::Write => "Reading and changing files in the workspace runs by itself",
    Mode::Autopilot => "Whatever you call runs at once",
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn room_saves_the_mode_that_counts() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Read).await;
  let chat = room.chat().id();
  let mut screen = Screen::of(&room);
  for last in [Mode::Write, Mode::Autopilot, Mode::Read] {
    let modes = [Mode::Autopilot, Mode::Read, Mode::Autopilot, last];
    for set in join_all(modes.map(|mode| room.set_mode(mode))).await {
      set.unwrap();
    }
    office.cast.plays(CLAUDE, says("s", "Yes."));
    screen.say(&room, "Which mode?", CLAUDE).await;
    let saved = office.parts.chats.mode(chat).await.unwrap();
    let instructions = office.cast.last().instructions;
    assert!(instructions.contains(told(saved)), "{saved:?}\n\n{instructions}");
  }

  room.set_mode(Mode::Read).await.unwrap();
  let mut asks = Box::pin(room.set_mode(Mode::Autopilot));
  assert!(futures_util::poll!(&mut asks).is_pending());
  drop(asks);
  let is_told = async {
    loop {
      office.cast.plays(CLAUDE, says("s", "Yes."));
      screen.say(&room, "And now?", CLAUDE).await;
      if office.cast.last().instructions.contains(told(Mode::Autopilot)) {
        break;
      }
    }
  };
  in_time(is_told).await;
  assert_eq!(office.parts.chats.mode(chat).await.unwrap(), Mode::Autopilot);

  room.set_mode(Mode::Read).await.unwrap();
  let (go, going) = gate();
  let runs = async move |stage: Stage| {
    going.await;
    succeeds(stage.uses("run_command", json!({"command": "echo done"})).await);
  };
  office.cast.plays(CLAUDE, scene(runs));
  room
    .say(message("Run it."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  room.set_mode(Mode::Autopilot).await.unwrap();
  go.send(()).unwrap();
  screen.done().await;
}

/// The windows show a mode once it is saved. Here that waits until the test lets go of the database.
#[tokio::test]
async fn room_never_does_more_than_the_mode_that_is_shown() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let chat = room.chat().id();
  let mut screen = Screen::of(&room);
  let database = office.database();
  for (shown, next) in [(Mode::Autopilot, Mode::Read), (Mode::Read, Mode::Autopilot)] {
    let (go, going) = gate();
    let (tell, told) = oneshot::channel();
    let writes = async move |stage: Stage| {
      tell.send(()).unwrap();
      going.await;
      let file = json!({"path": "a.txt", "content": "a"});
      refused(stage.uses("write_file", file).await, "The user said no");
    };
    office.cast.plays(CLAUDE, scene(writes));
    room
      .say(message("Write it."), &with(CLAUDE), None, &CancellationToken::new())
      .await
      .unwrap();
    in_time(told).await.unwrap();
    database.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut set = Box::pin(room.set_mode(next));
    assert!(futures_util::poll!(&mut set).is_pending());
    // Everything here runs on one thread, each in its turn. So the agent goes on after the mode is on its way.
    go.send(()).unwrap();
    let (number, _) = screen.approval().await;
    assert_eq!(office.parts.chats.mode(chat).await.unwrap(), shown);
    database.execute_batch("ROLLBACK").unwrap();
    in_time(set).await.unwrap();
    assert_eq!(office.parts.chats.mode(chat).await.unwrap(), next);
    room.chat().answer(number, Reply::Dropped).unwrap();
    screen.done().await;
  }

  let full = "CREATE TRIGGER full BEFORE UPDATE OF mode ON chats BEGIN SELECT RAISE(ABORT, 'the disk is full'); END";
  for (kept, wanted) in [(Mode::Autopilot, Mode::Read), (Mode::Write, Mode::Autopilot)] {
    room.set_mode(kept).await.unwrap();
    database.execute_batch(full).unwrap();
    room.set_mode(wanted).await.unwrap_err();
    database.execute_batch("DROP TRIGGER full").unwrap();
    office.cast.plays(CLAUDE, says("s", "Yes."));
    screen.say(&room, "Which mode?", CLAUDE).await;
    let instructions = office.cast.last().instructions;
    assert!(instructions.contains(told(kept)), "{kept:?}\n\n{instructions}");
    assert_eq!(office.parts.chats.mode(chat).await.unwrap(), kept);
  }
}

#[tokio::test]
async fn room_says_why_it_cannot_be_opened_or_begin() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let chat = room.chat().id();
  let nothing = room
    .try_again(&with(CLAUDE), &CancellationToken::new())
    .await
    .unwrap_err();
  assert_eq!(
    nothing.told.sentence,
    "Nobody has said anything in this chat yet, so there is nothing to try again."
  );
  let nobody = room
    .say(message("Hello."), &with("nobody"), None, &CancellationToken::new())
    .await
    .unwrap_err();
  assert_eq!(
    nobody.told.sentence,
    "This account is no longer there. Take another one."
  );

  fs::rename(office.path("app"), office.path("moved")).unwrap();
  let gone = room
    .say(message("Hello."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap_err();
  assert!(gone.told.sentence.contains("no longer there") && gone.told.sentence.contains(&office.project));
  assert!(!room.works());
  drop(room);
  let given_up = CancellationToken::new();
  assert_eq!(
    Room::open(office.parts.clone(), chat, &given_up).await.err(),
    Some(gone)
  );
  fs::rename(office.path("moved"), office.path("app")).unwrap();
  let room = office.open(chat).await;
  drop(room);

  office.parts.chats.delete(chat).await.unwrap();
  let gone = Room::open(office.parts.clone(), chat, &given_up).await.err().unwrap();
  assert_eq!(
    (gone.kind, &*gone.told.sentence),
    (FailureKind::Other, "This chat is no longer there.")
  );
}

#[tokio::test]
async fn room_works_with_the_account_as_it_is_set() {
  let model = Model::start(["One.", "Two."].map(Say::text)).await;
  let office = Office::with(Arc::new(OfSettings), Cast::default(), &[]).await;
  let account = NewAccount {
    name: "Main".into(),
    agent: AgentKind::Api {
      name: "Local".into(),
      address: model.url.parse().unwrap(),
      images: false,
    },
    key: Some(Typed::new("first-key")),
    model: Some("small".into()),
    effort: None,
  };
  let account = office.parts.settings.change(Change::AddAccount(account)).await;
  let account = account.unwrap().unwrap();
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);

  screen.say(&room, "Hello.", &account).await;
  let (new_key, new_model) = (Some(Typed::new("second-key")), Some("large".to_owned()));
  office
    .change(Change::AccountKey {
      account: account.clone(),
      key: new_key,
    })
    .await;
  office
    .change(Change::AccountModel {
      account: account.clone(),
      model: new_model,
      effort: None,
    })
    .await;
  let seen = screen.say(&room, "Again.", &account).await;
  assert!(seen.contains(&What::Step(Step::Text("Two.".into()))), "{seen:?}");

  let asked = model.asked();
  let used = |at: usize| {
    let key = asked[at].headers["authorization"].to_str().unwrap();
    (key.to_owned(), asked[at].body["model"].as_str().unwrap().to_owned())
  };
  assert_eq!(asked.len(), 2);
  assert_eq!(used(0), ("Bearer first-key".into(), "small".into()));
  assert_eq!(used(1), ("Bearer second-key".into(), "large".into()));
  let tools = asked[0].body["tools"].as_array().unwrap();
  let delegate = tools
    .iter()
    .find(|tool| tool["function"]["name"] == "delegate")
    .unwrap();
  assert_eq!(
    delegate["function"]["parameters"]["properties"]["agent"]["enum"],
    json!(["Claude Code", "Codex", "Local"])
  );

  for key in office.keys.names() {
    use simpleharness_core::keys::Keys;
    office.keys.remove(&key).unwrap();
  }
  let refusal = room
    .say(message("Once more."), &with(&account), None, &CancellationToken::new())
    .await
    .unwrap_err();
  assert_eq!(refusal.kind, FailureKind::KeyRefused);
  assert_eq!(
    refusal.told.sentence,
    "The key of Local, Main, is no longer there or is damaged. Type it in again."
  );
}

#[tokio::test]
async fn room_searches_the_web_with_the_account_of_whoever_asks() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  let searches = || {
    scene(async |stage: Stage| {
      stage.step(Step::Session("a session".into())).await;
      let answer = stage.uses("web_search", json!({"query": "ferries"})).await;
      stage.step(Step::Text(succeeds(answer))).await;
    })
  };
  let mut asked = async |room: &Room, plays: Vec<(&str, Scene)>, account: &str, name: &str| {
    for (account, scene) in plays {
      office.cast.plays(account, scene);
    }
    room
      .say(message("Go."), &with(account), None, &CancellationToken::new())
      .await
      .unwrap();
    let (number, approval) = screen.approval().await;
    let expected = Need::Search {
      query: "ferries".into(),
      with: Some(name.into()),
    };
    assert_eq!(approval.needs, [expected]);
    let yes = Decision::Allow { offer: None };
    room.chat().answer(number, Reply::Decision(yes)).unwrap();
    format!("{:?}", screen.done().await)
  };
  let hands_on = scene(async |stage: Stage| {
    let task = json!({"agent": "Claude Code", "task": "Search."});
    succeeds(stage.uses("delegate", task).await);
  });
  for (plays, account, name, does_it) in [
    (vec![(CLAUDE, searches())], CLAUDE, "Claude Code, Main", CLAUDE),
    (vec![(CODEX, searches())], CODEX, "Codex, Main", CODEX),
    (
      vec![(CODEX, hands_on), (CLAUDE, searches())],
      CODEX,
      "Claude Code, Main",
      CLAUDE,
    ),
  ] {
    let seen = asked(&room, plays, account, name).await;
    assert!(seen.contains(&format!("ferries for {does_it}")), "{seen}");
  }
}
