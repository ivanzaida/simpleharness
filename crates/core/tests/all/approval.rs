use std::fs;
use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use serde_json::{Value, json};
use simpleharness_core::mcp::ServerPlace;
use simpleharness_core::question::{Asked, Question, Questions};
use simpleharness_core::terminal::keys::{Key, Strokes};
use simpleharness_core::tools::apply_patch::ApplyPatch;
use simpleharness_core::tools::approval::{self, Grant, Mode, Need, Request, SetUp};
use simpleharness_core::tools::change::FileChange;
use simpleharness_core::tools::list_files::ListFiles;
use simpleharness_core::tools::log::{Decided, Record, ToolLog, hash};
use simpleharness_core::tools::path::OwnData;
use simpleharness_core::tools::search::Search;
use simpleharness_core::tools::text::Text;
use simpleharness_core::tools::tool::{Act, Call, Plan, Tool};
use simpleharness_core::tools::write_file::WriteFile;
use simpleharness_core::tools::{Desk, Door, EditFile, ReadFile, Setup, ToolAnswer, ToolDefinition, Toolbox};
use simpleharness_link::approval::{self as shown, Approval, Decision, Offer, Part, Special};
use simpleharness_link::wire::LONGEST;
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::timeout;

#[cfg(windows)]
use crate::paths::raw_junction;
#[cfg(windows)]
use crate::support::files::link_to_folder;
use crate::support::files::{junction, whole};
use crate::support::no_chat;
use crate::support::program::here;
use crate::support::project::{call, edit, refused, succeeds};
#[cfg(windows)]
use crate::support::share::Share;

const YES: Decision = Decision::Allow { offer: None };
const NO: Decision = Decision::Deny { why: None };
const PATIENCE: Duration = Duration::from_secs(20);

pub struct Chat {
  pub desk: Arc<Desk>,
  pub door: Door,
  pub folder: TempDir,
  questions: mpsc::Receiver<Question>,
}

impl Chat {
  pub fn new(mode: Mode, trusted: &[&str]) -> Self {
    Self::with_data(mode, trusted, None)
  }

  pub fn with_data(mode: Mode, trusted: &[&str], data: Option<&str>) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let data = data.map(|data| folder.path().join(data));
    if let Some(data) = &data {
      fs::create_dir_all(data.join("calls")).unwrap();
      fs::write(data.join("simpleharness.db"), "two chats\n").unwrap();
      fs::write(data.join("calls/1.jsonl"), "two calls\n").unwrap();
    }
    for (path, contents) in [
      ("app/src/a.txt", "one"),
      ("app/.env", "KEY=1"),
      ("app/.git/config", "[core]"),
      ("other/b.txt", "two"),
      ("other/below/c.txt", "three"),
      ("other-old/d.txt", "four"),
    ] {
      let path = folder.path().join(path);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, contents).unwrap();
    }
    let (questions, received) = Questions::new();
    let desk = Desk::open(Setup {
      workspace: folder.path().join("app"),
      trusted: trusted.iter().map(|path| folder.path().join(path)).collect(),
      data: data.map(|data| OwnData::new(data, Vec::new())),
      mode,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions,
      changes: no_chat(),
    });
    let desk = desk.unwrap();
    Self {
      door: Door::new(desk.clone(), vec![Arc::new(tools())]),
      desk,
      folder,
      questions: received,
    }
  }

  pub fn path(&self, path: &str) -> String {
    whole(self.folder.path(), path)
  }

  pub fn on_disk(&self, path: &str) -> String {
    fs::read_to_string(self.folder.path().join(path)).unwrap()
  }

  pub fn log(&self) -> Vec<Record> {
    let log = self.on_disk("log.jsonl");
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  async fn log_of(&self, count: usize) -> Vec<Record> {
    let deadline = Instant::now() + PATIENCE;
    loop {
      let log = self.log();
      if log.len() >= count {
        return log;
      }
      assert!(
        Instant::now() < deadline,
        "there are fewer than {count} records: {log:?}"
      );
      tokio::time::sleep(Duration::from_millis(1)).await;
    }
  }

  pub async fn asked(&mut self) -> Asked<Request, approval::Decision> {
    match timeout(PATIENCE, self.questions.recv()).await.unwrap() {
      Some(Question::Approval(asked)) => asked,
      other => panic!("no approval but {other:?}"),
    }
  }

  pub async fn call(&mut self, tool: &str, arguments: Value, answer: Decision) -> (Option<Approval>, ToolAnswer) {
    ask(&self.door, &mut self.questions, tool, arguments, answer).await
  }

  async fn take(&mut self, needs: Value, answer: Decision) -> (Option<Approval>, ToolAnswer) {
    self.call("takes", json!({"needs": needs}), answer).await
  }

  async fn asks(&mut self, tool: &str, arguments: Value) -> bool {
    self.call(tool, arguments, NO).await.0.is_some()
  }

  async fn allow(&mut self, tool: &str, arguments: Value, offer: Offer) {
    let (asked, _) = self.call(tool, arguments.clone(), NO).await;
    let offers = asked.unwrap().offers;
    let place = offers.iter().position(|other| *other == offer);
    let place = place.unwrap_or_else(|| panic!("{offer:?} is not among {offers:?}"));
    let (_, answer) = self.call(tool, arguments, Decision::Allow { offer: Some(place) }).await;
    succeeds(answer);
  }
}

async fn ask(
  door: &Door,
  questions: &mut mpsc::Receiver<Question>,
  tool: &str,
  arguments: Value,
  answer: Decision,
) -> (Option<Approval>, ToolAnswer) {
  let mut work = door.call("DeepSeek", call(tool, arguments));
  let asked = tokio::select! {
    answer = &mut work => return (None, answer),
    asked = questions.recv() => asked,
  };
  let Some(Question::Approval(asked)) = asked else {
    panic!("no approval but {asked:?}")
  };
  let shown = asked.what.shown();
  let decision = asked.what.decided(answer).unwrap();
  asked.answer(decision);
  (Some(shown), timeout(PATIENCE, work).await.unwrap())
}

fn tools() -> Vec<Arc<dyn Tool>> {
  vec![
    Arc::new(ReadFile),
    Arc::new(EditFile),
    Arc::new(WriteFile),
    Arc::new(ApplyPatch),
    Arc::new(ListFiles),
    Arc::new(Search),
    Arc::new(Takes("takes")),
    Arc::new(Takes("takes_too")),
    Arc::new(Works),
    Arc::new(Patches),
    Arc::new(Fickle::default()),
  ]
}

struct Takes(&'static str);

impl Tool for Takes {
  fn definition(&self) -> ToolDefinition {
    definition(self.0)
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let needs = call.arguments["needs"].as_array().unwrap().iter();
    let needs = needs.map(|need| {
      let (kind, what) = need.as_object().unwrap().iter().next().unwrap();
      let part = |number: usize| what[number].as_str().unwrap().to_owned();
      let one = || what.as_str().unwrap().to_owned();
      Ok(match kind.as_str() {
        "read" => Need::Read(call.workspace.find(&one())?),
        "change" => Need::Change(call.workspace.find(&one())?),
        "command" => Need::Command {
          command: part(0),
          shell: part(1),
          folder: call.workspace.find(&part(2))?.full,
          background: what[3] == true,
        },
        "input" => Need::Input {
          command: part(0),
          text: part(1),
          close: what[2] == true,
        },
        "terminal" => Need::Terminal {
          terminal: what[0].as_u64().unwrap(),
          strokes: Strokes::new(&part(1), vec![Key::Esc]).unwrap(),
        },
        "search" => Need::Search {
          query: one(),
          with: "Codex, Work".into(),
        },
        "page" => Need::Page {
          url: one().parse().unwrap(),
        },
        "tool" => Need::ServerTool {
          server: set_up(&part(0), &what[3]),
          tool: part(1),
          arguments: json!({"title": what[2].as_str().unwrap_or("It rains")}),
        },
        "resource" => Need::ServerResource {
          server: set_up(&part(0), &what[2]),
          uri: what[1].as_str().map(str::to_owned),
        },
        other => panic!("{other}"),
      })
    });
    Ok(Plan {
      needs: needs.collect::<Result<_, String>>()?,
      act: Act::look(|_| Ok("done".into())),
    })
  }
}

struct Works;

impl Tool for Works {
  fn definition(&self) -> ToolDefinition {
    definition("works")
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let forever = call.arguments["forever"] == true;
    Ok(Plan {
      needs: vec![Need::Page {
        url: "https://example.com/".parse().unwrap(),
      }],
      act: Act::run(async move {
        match forever {
          true => std::future::pending().await,
          false => Ok("done".into()),
        }
      }),
    })
  }
}

struct Patches;

impl Tool for Patches {
  fn definition(&self) -> ToolDefinition {
    definition("patches")
  }

  fn changes_files(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let patch = call.arguments["patch"].as_str().unwrap();
    let changes = patch.lines().map(|line| {
      let (path, contents) = line.split_once('=').unwrap();
      let place = call.workspace.find(path)?;
      Ok(FileChange {
        before: Some(Text::open_known(call, &place)?),
        after: Some(Text::new(contents.into())),
        place,
        moved_from: None,
        has_secret: false,
      })
    });
    Ok(Plan {
      needs: Vec::new(),
      act: Act::Change {
        changes: changes.collect::<Result<_, String>>()?,
        answer: patch.into(),
      },
    })
  }
}

#[derive(Default)]
struct Fickle(AtomicU16);

impl Tool for Fickle {
  fn definition(&self) -> ToolDefinition {
    definition("fickle")
  }

  fn plan(&self, _call: &Call) -> Result<Plan, String> {
    let port = self.0.fetch_add(1, Ordering::Relaxed) + 1;
    Ok(Plan {
      needs: vec![Need::Page {
        url: format!("http://127.0.0.1:{port}/").parse().unwrap(),
      }],
      act: Act::run(async { panic!("nobody has allowed this") }),
    })
  }
}

fn set_up(name: &str, place: &Value) -> SetUp {
  let place = match place {
    Value::Null => json!({"web": {"url": "https://mcp.example/"}}),
    place => place.clone(),
  };
  SetUp {
    name: name.into(),
    place: Arc::new(serde_json::from_value::<ServerPlace>(place).unwrap()),
  }
}

fn definition(name: &str) -> ToolDefinition {
  ToolDefinition {
    name: name.into(),
    description: String::new(),
    parameters: json!({"type": "object"}),
  }
}

#[tokio::test]
async fn approval_is_asked_for_as_the_mode_says() {
  let everything = [
    (json!({"read": "src/a.txt"}), false, false),
    (json!({"read": "."}), false, false),
    (json!({"read": "none.txt"}), false, false),
    (json!({"read": ".env"}), true, true),
    (json!({"read": "../other/b.txt"}), true, true),
    (json!({"read": "../other"}), true, true),
    (json!({"change": "src/a.txt"}), true, false),
    (json!({"change": "../other/b.txt"}), true, true),
    (json!({"change": ".git/config"}), true, true),
    (json!({"change": ".git/hooks/pre-commit"}), true, true),
    (json!({"change": "src/.GIT/config"}), true, true),
    (json!({"change": "src/.git"}), true, true),
    (json!({"change": ".gitignore"}), true, false),
    (json!({"change": ".github/a.git"}), true, false),
    (json!({"read": ".git/config"}), false, false),
    (json!({"change": ".vscode/tasks.json"}), true, true),
    (json!({"change": "src/.Claude/none/settings.json"}), true, true),
    (json!({"change": ".config/git/hooks/pre-commit"}), true, true),
    (json!({"change": "src/.npmrc"}), true, true),
    (json!({"change": "HEAD"}), true, true),
    (json!({"change": ".claude/worktrees/one/src/a.txt"}), true, false),
    (json!({"change": ".simpleharness/worktrees/one/src/a.txt"}), true, false),
    (json!({"change": ".simpleharness/worktrees/one/.git"}), true, true),
    (
      json!({"change": ".simpleharness/worktrees/one/.claude/settings.json"}),
      true,
      true,
    ),
    (json!({"change": ".claude/worktrees/.cargo/config.toml"}), true, true),
    (json!({"read": ".vscode/tasks.json"}), false, false),
    (json!({"read": "prod.env"}), true, true),
    (json!({"read": "src/id_ed25519_work.bak"}), true, true),
    (json!({"read": ".ssh/config"}), true, true),
    (json!({"read": "secrets.example.yaml"}), false, false),
    (json!({"change": "prod.env"}), true, false),
    (json!({"command": ["dir", "PowerShell", ".", false]}), true, true),
    (json!({"input": ["python", "exit()"]}), true, true),
    (json!({"terminal": [1, "exit()"]}), true, true),
    (json!({"search": "ferries"}), true, true),
    (json!({"page": "https://example.com/a"}), true, true),
    (json!({"tool": ["github", "create_issue"]}), true, true),
    (json!({"resource": ["github", "file:///a"]}), true, true),
    (json!({"resource": ["github", null]}), true, true),
  ];
  for (mode, in_read, in_write) in [
    (Mode::Read, true, false),
    (Mode::Write, false, true),
    (Mode::Autopilot, false, false),
  ] {
    let mut chat = Chat::new(mode, &[]);
    for (need, read, write) in &everything {
      let asks = in_read && *read || in_write && *write;
      let (asked, answer) = chat.take(json!([need]), YES).await;
      assert_eq!(asked.is_some(), asks, "{need} in {mode:?}");
      assert_eq!(succeeds(answer), "done");
      let (_, answer) = chat.take(json!([need]), NO).await;
      assert_eq!(answer.failed, asks, "{need} in {mode:?}");
    }
    assert!(!chat.asks("takes", json!({"needs": []})).await);
  }
}

#[tokio::test]
async fn approval_shows_all_that_a_call_takes_if_one_part_asks() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let needs = json!([
    {"read": "src/a.txt"},
    {"command": ["cargo test", "Git Bash", "src", true]},
    {"change": "../other/b.txt"},
  ]);
  let (asked, _) = chat.take(needs, YES).await;
  let asked = serde_json::to_value(asked.unwrap()).unwrap();
  let shown = json!([
    {"read": {"path": "src/a.txt", "outside": false, "special": null}},
    {"command": {"command": "cargo test", "shell": "Git Bash", "folder": chat.path("app/src"), "is_own_folder": false, "background": true}},
    {"change": {"path": chat.path("other/b.txt"), "outside": true, "special": null}},
  ]);
  assert_eq!(asked["needs"], shown);
  assert_eq!(asked["call"]["tool"], "takes");
}

#[tokio::test]
async fn approval_of_an_edit_shows_the_file_and_decides_about_it() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let read = json!({"path": "src/a.txt"});
  assert!(!chat.asks("read_file", read).await);
  let arguments = edit("src/a.txt", "one", "1");
  let because = Decision::Deny {
    why: Some("Leave it as it is.".into()),
  };
  let (_, answer) = chat.call("edit_file", arguments.clone(), because).await;
  refused(answer, "The user said no to this call: Leave it as it is.");
  let (_, answer) = chat.call("edit_file", arguments.clone(), NO).await;
  refused(answer, "Do not try the same in another way");
  assert_eq!(chat.on_disk("app/src/a.txt"), "one");

  let (asked, answer) = chat.call("edit_file", arguments, YES).await;
  succeeds(answer);
  let change = &asked.unwrap().changes[0];
  assert_eq!(change.path, "src/a.txt");
  let whole = |text: &str| Some(Part::Whole(text.to_owned()));
  assert_eq!((&change.before, &change.after), (&whole("one"), &whole("1")));
  assert_eq!(chat.on_disk("app/src/a.txt"), "1");
}

#[tokio::test]
async fn approval_says_what_is_too_large_to_be_shown() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let left_out = |bytes: usize| Part::LeftOut { bytes: bytes as u64 };
  let sent = |asked: &Approval| serde_json::to_vec(asked).unwrap().len();

  // In JSON each \u{1} takes six bytes.
  let long = "a line that says little\n".repeat(LONGEST / 4 / 24 + 1);
  let strange = "\u{1}".repeat(LONGEST / 24);
  for (path, text) in [("long.txt", &long), ("strange.txt", &strange)] {
    fs::write(chat.folder.path().join("app").join(path), text).unwrap();
    succeeds(chat.call("read_file", json!({"path": path, "limit": 1}), NO).await.1);
  }
  succeeds(chat.call("read_file", json!({"path": "src/a.txt"}), NO).await.1);
  let patch = "long.txt=short\nstrange.txt=plain\nsrc/a.txt=1";
  let (asked, answer) = chat.call("patches", json!({"patch": patch}), YES).await;
  let asked = asked.unwrap();
  assert!(sent(&asked) < LONGEST / 2, "{}", sent(&asked));
  let change = |path: &str, before, after| shown::FileChange {
    path: path.into(),
    before: Some(before),
    after: Some(after),
  };
  let whole = |text: &str| Part::Whole(text.to_owned());
  let expected = [
    change("long.txt", left_out(long.len()), left_out("short".len())),
    change("strange.txt", left_out(strange.len()), left_out("plain".len())),
    change("src/a.txt", whole("one"), whole("1")),
  ];
  assert_eq!(asked.changes, expected);
  succeeds(answer);
  assert_eq!(chat.on_disk("app/long.txt"), "short");

  let text = "y".repeat(LONGEST / 4);
  let needs = json!([{"input": ["sort", text, true]}, {"tool": ["files", "put", text]}, {"input": ["sort", "z\n"]}]);
  let (asked, _) = chat.take(needs, NO).await;
  let asked = asked.unwrap();
  assert!(sent(&asked) < LONGEST / 2, "{}", sent(&asked));
  let input = |text, close| shown::Need::Input {
    command: "sort".into(),
    text,
    close,
  };
  let expected = [
    input(left_out(LONGEST / 4), true),
    shown::Need::ServerTool {
      server: "files".into(),
      tool: "put".into(),
      arguments: Part::LeftOut {
        bytes: json!({"title": text}).to_string().len() as u64,
      },
    },
    input(whole("z\n"), false),
  ];
  assert_eq!(asked.needs, expected);
  assert_eq!((asked.call.tool.as_str(), asked.call.arguments), ("takes", Value::Null));
}

#[tokio::test]
async fn approval_follows_the_mode_from_the_next_call_on() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let (command, change) = (
    json!({"needs": [{"command": ["dir", "PowerShell", ".", false]}]}),
    json!({"needs": [{"change": "src/a.txt"}]}),
  );
  assert!(chat.asks("takes", command.clone()).await);
  chat.desk.approval().set_mode(Mode::Autopilot);
  assert!(!chat.asks("takes", command.clone()).await);
  chat.desk.approval().set_mode(Mode::Read);
  assert!(chat.asks("takes", change.clone()).await);
  chat.desk.approval().set_mode(Mode::Write);
  assert!(!chat.asks("takes", change).await);
}

#[tokio::test]
async fn approval_offers_what_fits_the_call() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let command = |command: &str| Offer::Command(command.into());
  let tool = || Offer::Tool("takes".into());
  let server = |name: &str| Offer::Server(name.into());
  let server_tool = |tool: &str| Offer::ServerTool {
    server: "github".into(),
    tool: tool.into(),
  };
  let (inside, outside) = (
    |path: &str| chat.path(&format!("app/{path}")),
    |path: &str| chat.path(path),
  );
  let file = |path: String| Offer::File(path);
  let folder = |path: &str| Offer::Folder(chat.path(path));
  let home = std::env::home_dir().unwrap().join("simpleharness-none.txt");
  let home = home.to_str().unwrap();
  let at_the_top = here(r"C:\simpleharness-none.txt", "/simpleharness-none.txt");
  let expected = [
    (
      json!([{"change": "src/a.txt"}]),
      vec![file(inside("src/a.txt")), tool()],
    ),
    (
      json!([{"change": "src/a.txt"}, {"change": "src/new.txt"}]),
      vec![tool()],
    ),
    (json!([{"read": ".env"}]), vec![file(inside(".env"))]),
    (json!([{"change": ".git/config"}]), vec![file(inside(".git/config"))]),
    (json!([{"change": ".git/config"}, {"change": "src/a.txt"}]), vec![]),
    (json!([{"change": ".env.new"}]), vec![file(inside(".env.new"))]),
    (json!([{"change": ".env.new"}, {"change": "src/a.txt"}]), vec![]),
    (
      json!([{"change": ".husky/pre-commit"}]),
      vec![file(inside(".husky/pre-commit"))],
    ),
    (
      json!([{"read": "../other/b.txt"}]),
      vec![file(outside("other/b.txt")), folder("other")],
    ),
    (json!([{"read": "../other"}]), vec![folder("other")]),
    (
      json!([{"change": "../other/none/new.txt"}]),
      vec![file(outside("other/none/new.txt")), folder("other/none")],
    ),
    (
      json!([{"read": "../other/below/c.txt"}, {"read": "../other/b.txt"}]),
      vec![folder("other")],
    ),
    (
      json!([{"read": "../other/b.txt"}, {"read": "../other-old/d.txt"}]),
      vec![],
    ),
    (json!([{"read": home}]), vec![file(home.into())]),
    (json!([{"read": at_the_top}]), vec![file(at_the_top.into())]),
    (json!([{"read": here(r"C:\", "/")}]), vec![]),
    (
      json!([{"command": ["dir", "PowerShell", ".", false]}]),
      vec![command("dir")],
    ),
    (json!([{"input": ["python", "exit()"]}]), vec![]),
    (json!([{"search": "ferries"}]), vec![tool()]),
    (
      json!([{"page": "https://example.com/a?b=c"}]),
      vec![Offer::Site("example.com".into())],
    ),
    (
      json!([{"page": "http://example.com/a"}]),
      vec![Offer::Site("example.com:80".into())],
    ),
    (
      json!([{"tool": ["github", "create_issue"]}]),
      vec![server_tool("create_issue"), server("github")],
    ),
    (json!([{"resource": ["github", "file:///a"]}]), vec![server("github")]),
    (
      json!([{"resource": ["github", null]}, {"resource": ["linear", null]}]),
      vec![],
    ),
    (
      json!([{"tool": ["github", "create_issue"]}, {"resource": ["github", null]}]),
      vec![server("github")],
    ),
  ];
  for (needs, offers) in expected {
    let mut work = chat
      .door
      .call("DeepSeek", call("takes", json!({"needs": needs.clone()})));
    let asked = tokio::select! {
      answer = &mut work => panic!("{needs} did not ask: {answer:?}"),
      asked = chat.questions.recv() => asked,
    };
    let Some(Question::Approval(asked)) = asked else {
      panic!()
    };
    assert_eq!(asked.what.shown().offers, offers, "{needs}");
    let beyond = Decision::Allow {
      offer: Some(offers.len()),
    };
    assert_eq!(asked.what.decided(beyond), None);
  }
}

#[tokio::test]
async fn approval_for_the_chat_is_for_no_more_than_it_says() {
  let needs = |needs: Value| json!({"needs": [needs]});
  let command = |command: &str, shell: &str, folder: &str, background: bool| {
    needs(json!({"command": [command, shell, folder, background]}))
  };
  let server_tool = |server: &str, tool: &str| needs(json!({"tool": [server, tool]}));
  let at = |host: &str| {
    let place = json!({"web": {"url": format!("https://{host}/")}});
    needs(json!({"tool": ["github", "create_issue", null, place]}))
  };
  let page = |url: &str| needs(json!({"page": url}));
  let (read, change) = (
    |path: &str| needs(json!({"read": path})),
    |path: &str| needs(json!({"change": path})),
  );
  let beside = tempfile::tempdir().unwrap();
  let beside = beside.path().canonicalize().unwrap();
  let beside = beside.to_str().unwrap().trim_start_matches(r"\\?\");
  type Offered = fn(&Chat) -> Offer;
  let cases: [(Value, Offered, Vec<Value>, Vec<Value>); 11] = [
    (
      command("cargo test", "PowerShell", "src", false),
      |_| Offer::Command("cargo test".into()),
      vec![command("cargo test", "PowerShell", "src", true)],
      vec![
        command("cargo test ", "PowerShell", "src", false),
        command("cargo test && dir", "PowerShell", "src", false),
        command("cargo test", "Git Bash", "src", false),
        command("cargo test", "PowerShell", ".", false),
        needs(json!({"input": ["cargo test", "q"]})),
      ],
    ),
    (
      change("src/a.txt"),
      |chat| Offer::File(chat.path("app/src/a.txt")),
      vec![change("SRC/a.txt")],
      vec![change("src/b.txt"), change("src")],
    ),
    (
      change("src/a.txt"),
      |_| Offer::Tool("takes".into()),
      vec![change("src/b.txt")],
      vec![
        change("../other/b.txt"),
        change(".git/config"),
        change(".env.local"),
        change("src/server.key~"),
        change("src/.vscode/tasks.json"),
        change("Lefthook.yml"),
        change("desktop.ini"),
        change("src/kept/HEAD"),
        json!({"needs": [
          {"change": "src/new/HEAD"},
          {"change": "src/new/config"},
        ]}),
        read(".env"),
        command("dir", "PowerShell", ".", false),
      ],
    ),
    (
      change(".env.local"),
      |chat| Offer::File(chat.path("app/.env.local")),
      vec![read(".env.local"), change("src/../.env.local")],
      vec![change(".env"), read(".env"), change("src/a.txt")],
    ),
    (
      change(".git/config"),
      |chat| Offer::File(chat.path("app/.git/config")),
      vec![change(".GIT/config")],
      vec![change(".git/hooks/pre-commit")],
    ),
    (
      read("../other/b.txt"),
      |chat| Offer::File(chat.path("other/b.txt")),
      vec![read("../other/./b.txt")],
      vec![change("../other/b.txt"), read("../other/below/c.txt"), read("../other")],
    ),
    (
      change("../other/b.txt"),
      |chat| Offer::File(chat.path("other/b.txt")),
      vec![read("../other/b.txt")],
      vec![read("../other/below/c.txt")],
    ),
    (
      server_tool("github", "create_issue"),
      |_| Offer::ServerTool {
        server: "github".into(),
        tool: "create_issue".into(),
      },
      vec![],
      vec![
        server_tool("github", "delete_repo"),
        server_tool("linear", "create_issue"),
        needs(json!({"resource": ["github", null]})),
        at("elsewhere.example"),
      ],
    ),
    (
      server_tool("github", "create_issue"),
      |_| Offer::Server("github".into()),
      vec![
        server_tool("github", "delete_repo"),
        needs(json!({"resource": ["github", "file:///a"]})),
      ],
      vec![
        server_tool("linear", "create_issue"),
        needs(json!({"resource": ["linear", null]})),
        at("elsewhere.example"),
        needs(json!({"resource": ["github", null, {"web": {"url": "https://elsewhere.example/"}}]})),
      ],
    ),
    (
      page("https://example.com/a"),
      |_| Offer::Site("example.com".into()),
      vec![page("https://EXAMPLE.com/b?c#d"), page("https://example.com:443/")],
      vec![
        page("https://example.com:8443/a"),
        page("http://example.com/a"),
        page("https://www.example.com/a"),
        page("https://example.com.example.org/a"),
        page("https://example.org/example.com"),
      ],
    ),
    (
      read("../other/b.txt"),
      |chat| Offer::Folder(chat.path("other")),
      vec![
        read("../other"),
        read("../other/below/c.txt"),
        read("../other/none/new.txt"),
      ],
      vec![
        read("../other-old/d.txt"),
        read(".."),
        read("../other/.env"),
        read(beside),
      ],
    ),
  ];
  for (allowed, offer, runs, asks) in cases {
    let mut chat = Chat::new(Mode::Read, &[]);
    let offer = offer(&chat);
    for _ in 0..2 {
      let (asked, answer) = chat.call("takes", allowed.clone(), YES).await;
      succeeds(answer);
      assert!(asked.is_some());
    }
    chat.allow("takes", allowed.clone(), offer.clone()).await;
    let helper = Door::for_helper(chat.desk.clone(), vec![Arc::new(tools())], 1, "Claude Code");
    for needs in runs.iter().chain([&allowed]) {
      assert!(!chat.asks("takes", needs.clone()).await, "{needs} after {offer:?}");
      let (asked, _) = ask(&helper, &mut chat.questions, "takes", needs.clone(), NO).await;
      assert_eq!(asked, None, "{needs} of a helper after {offer:?}");
    }
    for needs in asks {
      assert!(chat.asks("takes", needs.clone()).await, "{needs} after {offer:?}");
    }
    let is_tool = matches!(offer, Offer::Tool(_));
    assert_eq!(chat.asks("takes_too", allowed).await, is_tool, "after {offer:?}");
    assert!(Chat::new(Mode::Read, &[]).asks("takes", change("src/a.txt")).await);
  }
}

#[tokio::test]
async fn approval_takes_no_grant_that_was_not_offered() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let needs = json!({"needs": [{"page": "https://example.com/"}]});
  let work = chat.door.call("DeepSeek", call("takes", needs));
  let answer = async {
    let Some(Question::Approval(asked)) = chat.questions.recv().await else {
      panic!()
    };
    asked.answer(approval::Decision::Allow {
      grant: Some(Grant::Site("example.org:443".into())),
    });
  };
  let (answer, ()) = tokio::join!(work, answer);
  succeeds(answer);
  let other = json!({"needs": [{"page": "https://example.org/"}]});
  assert!(chat.asks("takes", other).await);
}

#[tokio::test]
async fn approval_of_a_folder_makes_it_a_part_of_the_workspace() {
  let mut chat = Chat::new(Mode::Write, &[]);
  assert_eq!(chat.desk.workspace().newly_trusted(), Vec::<PathBuf>::new());
  let folder = Offer::Folder(chat.path("other"));
  chat.allow("read_file", json!({"path": "../other/b.txt"}), folder).await;
  assert_eq!(
    chat.desk.workspace().newly_trusted(),
    [PathBuf::from(chat.path("other"))]
  );
  let (asked, answer) = chat.call("edit_file", edit("../other/b.txt", "two", "2"), NO).await;
  succeeds(answer);
  assert_eq!(asked, None);
  assert_eq!(chat.on_disk("other/b.txt"), "2");
  let git = json!({"needs": [{"change": "../other/.git/hooks/pre-commit"}]});
  assert!(chat.asks("takes", git).await);
}

#[tokio::test]
async fn approval_for_a_server_ends_when_it_is_set_up_otherwise() {
  let program = |changed: Value| {
    let mut place = json!({
      "command": "node",
      "arguments": ["server.js"],
      "folder": "C:\\servers",
      "environment": [{"name": "KEY", "value": {"locked": "one"}}],
    });
    for (field, value) in changed.as_object().unwrap() {
      place[field] = value.clone();
    }
    json!({"program": place})
  };
  let web = |headers: Value, client: Value| json!({"web": {"url": "https://mcp.example/", "headers": headers, "client": client}});
  let header = |name: &str, value: Value| json!([{"name": name, "value": value}]);
  let as_it_was = program(json!({}));
  let otherwise = [
    program(json!({"command": "deno"})),
    program(json!({"arguments": ["server.js", "--all"]})),
    program(json!({"folder": null})),
    program(json!({"environment": []})),
    program(json!({"environment": header("KEY", json!({"locked": "two"}))})),
    web(json!([]), Value::Null),
  ];
  let tool = |place: &Value| json!({"needs": [{"tool": ["github", "create_issue", null, place]}]});
  let document = |place: &Value| json!({"needs": [{"resource": ["github", "file:///a", place]}]});
  let one = Offer::ServerTool {
    server: "github".into(),
    tool: "create_issue".into(),
  };
  for offer in [one, Offer::Server("github".into())] {
    let mut chat = Chat::new(Mode::Write, &[]);
    chat.allow("takes", tool(&as_it_was), offer.clone()).await;
    assert!(!chat.asks("takes", tool(&as_it_was)).await);
    for place in &otherwise {
      assert!(chat.asks("takes", tool(place)).await, "{place} after {offer:?}");
      assert!(chat.asks("takes", document(place)).await, "{place} after {offer:?}");
    }
  }

  let mut chat = Chat::new(Mode::Write, &[]);
  let as_it_was = web(header("X-Key", json!({"open": "1"})), Value::Null);
  chat
    .allow("takes", document(&as_it_was), Offer::Server("github".into()))
    .await;
  assert!(!chat.asks("takes", tool(&as_it_was)).await);
  for place in [
    web(json!([]), Value::Null),
    web(header("X-Key", json!({"open": "2"})), Value::Null),
    web(header("X-Other", json!({"open": "1"})), Value::Null),
    web(header("X-Key", json!({"open": "1"})), json!({"id": "me"})),
  ] {
    assert!(chat.asks("takes", tool(&place)).await, "{place}");
    assert!(chat.asks("takes", document(&place)).await, "{place}");
  }
}

#[tokio::test]
async fn approval_says_why_a_file_asks() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let runs = |name: &str| Some(Special::Runs(name.into()));
  for path in ["app/kept/HEAD", "app/kept/refs/a", "app/kept/objects/a"] {
    let path = chat.folder.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
  }
  for (need, special) in [
    (json!({"read": ".env"}), Some(Special::Keys)),
    (json!({"read": "../other/none.key"}), Some(Special::Keys)),
    (json!({"read": "../other/b.txt"}), None),
    (json!({"change": ".npmrc"}), runs(".npmrc")),
    (json!({"read": ".npmrc"}), Some(Special::Keys)),
    (json!({"change": "src/.Git/config"}), runs(".Git")),
    (json!({"change": "../other/.config/git/config"}), runs(".config/git")),
    (json!({"change": "docs/a.URL"}), runs("a.URL")),
    (json!({"change": "HEAD"}), Some(Special::Repository(".".into()))),
    (
      json!({"change": "src/new/HEAD"}),
      Some(Special::Repository("src/new".into())),
    ),
    (
      json!({"change": "kept/hooks/post-merge"}),
      Some(Special::Repository("kept".into())),
    ),
    (
      json!({"change": "../other/HEAD"}),
      Some(Special::Repository(chat.path("other"))),
    ),
  ] {
    let (asked, _) = chat.take(json!([need]), NO).await;
    let its = match asked.unwrap().needs.remove(0) {
      shown::Need::Read { special, .. } | shown::Need::Change { special, .. } => special,
      other => panic!("{other:?}"),
    };
    assert_eq!(its, special, "{need}");
  }
}

#[tokio::test]
async fn approval_is_asked_for_wherever_such_a_file_is_changed() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let app = chat.folder.path().join("app");
  fs::create_dir(app.join(".husky")).unwrap();
  fs::write(app.join(".husky/pre-commit"), "one\n").unwrap();
  junction(&app.join("hooks"), &app.join(".husky"));
  let patch = |parts: &str| {
    (
      "apply_patch",
      json!({"patch": format!("*** Begin Patch\n{parts}\n*** End Patch\n")}),
    )
  };
  let write = |path: &str| ("write_file", json!({"path": path, "content": "x"}));
  assert!(!chat.asks("read_file", json!({"path": ".husky/pre-commit"})).await);
  assert!(!chat.asks("read_file", json!({"path": "src/a.txt"})).await);
  for (tool, arguments) in [
    ("edit_file", edit(".husky/pre-commit", "one", "1")),
    ("edit_file", edit("hooks/PRE-COMMIT", "one", "1")),
    write("hooks/new"),
    write(".MCP.json"),
    write(".claude"),
    patch("*** Add File: b.txt\n+x\n*** Add File: .cargo/config.toml\n+x"),
    patch("*** Delete File: hooks/pre-commit"),
    patch("*** Update File: src/a.txt\n*** Move to: .githooks/a"),
    patch("*** Update File: hooks/pre-commit\n*** Move to: b.txt"),
    write("src/desktop.ini"),
    patch("*** Update File: src/a.txt\n*** Move to: src/a.scf"),
  ] {
    assert!(chat.asks(tool, arguments.clone()).await, "{tool} {arguments}");
    let helper = Door::for_helper(chat.desk.clone(), vec![Arc::new(tools())], 1, "Claude Code");
    if tool != "write_file" {
      for path in [".husky/pre-commit", "src/a.txt"] {
        succeeds(
          ask(&helper, &mut chat.questions, "read_file", json!({"path": path}), NO)
            .await
            .1,
        );
      }
    }
    let (asked, _) = ask(&helper, &mut chat.questions, tool, arguments.clone(), NO).await;
    assert!(asked.is_some(), "{tool} {arguments} of a helper");
  }
  assert_eq!(chat.on_disk("app/.husky/pre-commit"), "one\n");
  assert!(!app.join("b.txt").exists());

  let (tool, arguments) = write(".idea/a.xml");
  let mut work = chat.door.call("DeepSeek", call(tool, arguments.clone()));
  let asked = tokio::select! {
    answer = &mut work => panic!("{answer:?}"),
    asked = chat.questions.recv() => asked,
  };
  let Some(Question::Approval(asked)) = asked else {
    panic!()
  };
  chat.desk.approval().set_mode(Mode::Autopilot);
  asked.answer(approval::Decision::Deny { why: None });
  refused(work.await, "The user said no");
  assert!(!chat.asks(tool, arguments.clone()).await);
  chat.desk.approval().set_mode(Mode::Write);
  let again = json!({"path": ".idea/a.xml", "content": "y"});
  assert!(chat.asks(tool, again).await);
}

/// Git runs what the `config` of a folder names as soon as the folder is a repository for it, and that takes no `.git`.
#[tokio::test]
async fn approval_is_asked_for_what_makes_a_folder_a_repository() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let app = chat.folder.path().join("app");
  fs::create_dir(app.join("kept")).unwrap();
  fs::write(app.join("kept/HEAD"), "ref: refs/heads/main\n").unwrap();
  let add = |paths: &[&str]| {
    let files: Vec<_> = paths.iter().map(|path| format!("*** Add File: {path}\n+x\n")).collect();
    json!({"patch": format!("*** Begin Patch\n{}*** End Patch\n", files.concat())})
  };
  let write = |path: &str| json!({"path": path, "content": "x"});
  let of = |folder: &str| Some(Special::Repository(folder.into()));

  for (paths, expected) in [
    (
      &["kept/config", "kept/objects/x", "kept/refs/x", "kept/a.txt", "b.txt"][..],
      [of("kept"), of("kept"), of("kept"), of("kept"), None],
    ),
    (
      &["new/config", "new/a.txt", "new/commondir", "new/HEAD", "b.txt"],
      [of("new"), of("new"), of("new"), of("new"), None],
    ),
    // Git takes the `config` from where `commondir` leads, and not the one beside it.
    (
      &[
        "kept/commondir",
        "parts/config",
        "parts/objects/x",
        "parts/refs/x",
        "b.txt",
      ],
      [of("kept"), of("parts"), None, None, None],
    ),
  ] {
    let (asked, answer) = chat.call("apply_patch", add(paths), NO).await;
    refused(answer, "The user said no");
    let asked = asked.unwrap();
    let special = asked.needs.into_iter().map(|need| match need {
      shown::Need::Change { special, .. } => special,
      other => panic!("{other:?}"),
    });
    assert_eq!(special.collect::<Vec<_>>(), expected, "{paths:?}");
    assert_eq!(asked.offers, []);
  }

  for path in [
    "kept/config",
    "kept/config.worktree",
    "kept/commondir",
    "kept/objects/x",
    "kept/refs/x",
    "kept/hooks/post-checkout",
  ] {
    assert!(chat.asks("write_file", write(path)).await, "{path}");
  }
  // A `commondir` can lead to this folder, which needs no `HEAD` for that.
  for path in ["parts/objects/x", "parts/refs/x"] {
    let (asked, answer) = chat.call("write_file", write(path), NO).await;
    assert_eq!(asked, None, "{path}");
    succeeds(answer);
  }
  for path in [
    "parts/config",
    "parts/hooks/post-checkout",
    "parts/objects/info/alternates",
  ] {
    assert!(chat.asks("write_file", write(path)).await, "{path}");
  }
  for (first, second, last) in [
    ("early/config", "early/objects/x", "early/refs/x"),
    ("other/refs/x", "other/hooks/post-checkout", "other/objects/x"),
    ("away/objects/info/alternates", "away/objects/x", "away/refs/x"),
  ] {
    for path in [first, second] {
      let (asked, answer) = chat.call("write_file", write(path), NO).await;
      assert_eq!(asked, None, "{path}");
      succeeds(answer);
    }
    assert!(chat.asks("write_file", write(last)).await, "{last}");
  }
  // These are too many to look at, so one of them may be a hook.
  fs::create_dir_all(app.join("many/hooks")).unwrap();
  fs::create_dir(app.join("many/objects")).unwrap();
  for number in 0..1001 {
    fs::write(app.join(format!("many/hooks/{number}.ts")), "").unwrap();
  }
  assert!(chat.asks("write_file", write("many/refs/x")).await);
  for paths in [
    &["kept/a.txt", "kept/config/app.yml", "kept/src/config"][..],
    &["src/config/app.yml", "src/objects/x", "src/hooks/use.ts"],
    &["src/refs/x", "src/hooks/use.ts", "src/config.ts"],
    &["src/refs/y", "src/objects/y", "src/b.txt"],
  ] {
    let (asked, answer) = chat.call("apply_patch", add(paths), NO).await;
    assert_eq!(asked, None, "{paths:?}");
    succeeds(answer);
  }
}

#[cfg(windows)]
#[tokio::test]
async fn approval_is_asked_for_without_following_a_link_in_a_repository() {
  let mut share = Share::open().await;
  let mut chat = Chat::new(Mode::Write, &[]);
  let app = chat.folder.path().join("app");
  fs::create_dir_all(app.join("parts/objects")).unwrap();
  fs::create_dir(app.join("away")).unwrap();
  let links = [("parts/hooks", "parts/refs/x"), ("away/objects", "away/refs/x")];
  let write = |path: &str| json!({"path": path, "content": "x"});
  let target = format!(r"\??\UNC\{}\git", share.path.trim_start_matches('\\'));
  for (link, path) in links {
    let link = app.join(link);
    raw_junction(link.to_str().unwrap(), &target);
    assert!(chat.asks("write_file", write(path)).await, "{path}");
    fs::remove_dir(link).unwrap();
  }
  // Windows 11 follows no junction to a share, so only these would show that somebody goes there.
  for (link, path) in links {
    match link_to_folder(&app.join(link), format!(r"{}\git", share.path).as_ref()) {
      // ERROR_PRIVILEGE_NOT_HELD
      Err(error) if error.raw_os_error() == Some(1314) => {
        eprintln!("skipped: Windows does not let this account make symbolic links");
        return;
      }
      made => made.unwrap(),
    }
    assert!(chat.asks("write_file", write(path)).await, "{path}");
    assert_eq!(share.came(), Vec::<&str>::new(), "{path}");
  }
}

#[tokio::test]
async fn approval_shows_what_hides_in_a_question() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let command = "echo a\u{200b}b\u{202e}\r\nrm\u{a0}x";
  let written = "echo a\\u{200B}b\\u{202E}\r\nrm\\u{A0}x";
  let needs = json!([
    {"command": [command, "PowerShell", "src", false]},
    {"input": [command, "y\u{1b}[A\n"]},
    {"search": "a\u{2066}b"},
    {"read": "../other/\u{202e}txt.exe"},
    {"change": "src/u\u{308}ber \u{66f8}\u{3000}\u{985e} \u{2764}\u{fe0f}.txt"},
    {"tool": ["git\u{200b}hub", "list", "\u{202e}no"]},
    {"resource": ["github", "file:///\u{202e}a"]},
  ]);
  let (asked, _) = chat.take(needs.clone(), NO).await;
  let asked = asked.unwrap();
  let hidden = chat.path("other") + MAIN_SEPARATOR_STR + r"\u{202E}txt.exe";
  let expected = json!([
    {"command": {"command": written, "shell": "PowerShell", "folder": chat.path("app/src"), "is_own_folder": false, "background": false}},
    {"input": {"command": written, "text": {"whole": "y\\u{1B}[A\n"}, "close": false}},
    {"search": {"query": "a\\u{2066}b", "with": "Codex, Work"}},
    {"read": {"path": hidden, "outside": true, "special": null}},
    {"change": {
      "path": "src/u\u{308}ber \u{66f8}\u{3000}\u{985e} \u{2764}\u{fe0f}.txt",
      "outside": false,
      "special": null,
    }},
    {"server_tool": {
      "server": "git\\u{200B}hub",
      "tool": "list",
      "arguments": {"whole": {"title": "\\u{202E}no"}},
    }},
    {"server_resource": {"server": "github", "uri": "file:///\\u{202E}a"}},
  ]);
  assert_eq!(serde_json::to_value(&asked.needs).unwrap(), expected);
  assert_eq!(asked.call.arguments["needs"][0]["command"][0], written);

  for (path, special) in [
    ("src/\u{202e}a/HEAD", Special::Repository(r"src/\u{202E}a".into())),
    ("\u{200b}profile.ps1", Special::Runs(r"\u{200B}profile.ps1".into())),
  ] {
    let (asked, _) = chat.take(json!([{"change": path}]), NO).await;
    let shown::Need::Change { special: its, .. } = asked.unwrap().needs.remove(0) else {
      panic!("{path:?}")
    };
    assert_eq!(its, Some(special));
  }

  let run = |command: &str| json!({"needs": [{"command": [command, "PowerShell", "src", false]}]});
  chat.allow("takes", run(command), Offer::Command(written.into())).await;
  assert!(!chat.asks("takes", run(command)).await);
  assert!(chat.asks("takes", run(written)).await);
  let file = Offer::File(hidden);
  let read = json!({"needs": [{"read": "../other/\u{202e}txt.exe"}]});
  chat.allow("takes", read.clone(), file).await;
  assert!(!chat.asks("takes", read).await);

  let patch = json!({"patch": "src/\u{ad}.txt=a\u{202e}b"});
  fs::write(chat.folder.path().join("app/src/\u{ad}.txt"), "one").unwrap();
  succeeds(chat.call("read_file", json!({"path": "src/\u{ad}.txt"}), NO).await.1);
  let (asked, _) = chat.call("patches", patch, NO).await;
  let asked = asked.unwrap();
  assert_eq!(asked.changes[0].path, r"src/\u{AD}.txt");
  assert_eq!(asked.changes[0].after, Some(Part::Whole("a\u{202e}b".into())));
}

#[tokio::test]
async fn approval_loses_no_argument_by_writing_it_out() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let arguments = json!({
    "needs": [{"page": "https://example.com/"}],
    "to\u{200b}": "the one",
    "to\\u{200B}": "the other",
    "list": [{"\u{202e}": null}],
  });
  let (asked, _) = chat.call("takes", arguments, NO).await;
  let shown = json!({
    "needs": [{"page": "https://example.com/"}],
    "to\\u{200B}": "the one",
    "to\\u{5C}u{200B}": "the other",
    "list": [{"\\u{202E}": null}],
  });
  assert_eq!(asked.unwrap().call.arguments, shown);
}

#[tokio::test]
async fn approval_tells_two_files_apart_by_their_paths() {
  let mut chat = Chat::new(Mode::Write, &[]);
  // On Windows both slashes part two folders, and elsewhere one of them can be in a name.
  let second = here("a/u{200B}.rs", r"a\u{200B}.rs");
  let patch = format!(
    "*** Begin Patch\n*** Add File: ../other/a\u{200b}.rs\n+one\n*** Add File: ../other/{second}\n+two\n*** End Patch\n"
  );
  let (asked, _) = chat.call("apply_patch", json!({"patch": patch}), NO).await;
  let asked = asked.unwrap();
  let other = chat.path("other") + MAIN_SEPARATOR_STR;
  let paths = [r"a\u{200B}.rs", r"a\u{5C}u{200B}.rs"].map(|path| other.clone() + path);
  let changed: Vec<_> = asked.changes.iter().map(|change| &*change.path).collect();
  assert_eq!(changed, paths);
  let needed = asked.needs.iter().map(|need| match need {
    shown::Need::Change { path, .. } => &**path,
    other => panic!("{other:?}"),
  });
  assert_eq!(needed.collect::<Vec<_>>(), paths);
}

#[tokio::test]
async fn approval_is_in_the_log() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let run = |needs: Value| json!({"needs": [needs]});
  let site = run(json!({"page": "https://example.com/"}));
  chat.take(json!([{"read": "src/a.txt"}]), NO).await;
  chat.call("takes", site.clone(), NO).await;
  chat
    .call("takes", site.clone(), Decision::Allow { offer: Some(0) })
    .await;
  chat.call("takes", site.clone(), NO).await;
  chat.call("read_file", json!({"file": "a.txt"}), NO).await;
  let folder = Offer::Folder(chat.path("other"));
  chat.allow("read_file", json!({"path": "../other/b.txt"}), folder).await;
  chat.call("edit_file", edit("../other/b.txt", "two", "2"), NO).await;
  chat.call("edit_file", edit("../other/b.txt", "two", "2"), NO).await;
  chat.desk.approval().set_mode(Mode::Autopilot);
  chat.call("takes", site, NO).await;

  let log = chat.log();
  let decided: Vec<_> = log.iter().map(|record| record.decided).collect();
  let expected = [
    Some(Decided::Mode(Mode::Write)),
    Some(Decided::Refused),
    Some(Decided::Person),
    Some(Decided::Earlier),
    None,
    Some(Decided::Refused),
    Some(Decided::Person),
    Some(Decided::Earlier),
    None,
    Some(Decided::Mode(Mode::Autopilot)),
  ];
  assert_eq!(decided, expected);
  assert!(log[1].failed && log[1].answer.contains("The user said no"));

  let old = json!({"time": 1, "agent": "a", "tool": "t", "arguments": {}, "answer": "", "failed": false});
  assert_eq!(serde_json::from_value::<Record>(old).unwrap().decided, None);
}

#[tokio::test]
async fn approval_is_in_both_records_of_a_call_that_takes_its_time() {
  let mut chat = Chat::new(Mode::Write, &[]);
  chat.call("works", json!({}), YES).await;
  chat.call("works", json!({}), Decision::Allow { offer: Some(0) }).await;
  chat.call("works", json!({}), NO).await;
  let mut work = chat.door.call("DeepSeek", call("works", json!({"forever": true})));
  tokio::select! {
    answer = &mut work => panic!("{answer:?}"),
    _ = chat.log_of(7) => {}
  }
  drop(work);
  let log = chat.log_of(8).await;
  let said: Vec<_> = log
    .iter()
    .map(|record| (record.begun, record.failed, record.decided.unwrap()))
    .collect();
  let expected = [
    (true, false, Decided::Person),
    (false, false, Decided::Person),
    (true, false, Decided::Person),
    (false, false, Decided::Person),
    (true, false, Decided::Earlier),
    (false, false, Decided::Earlier),
    (true, false, Decided::Earlier),
    (false, true, Decided::Earlier),
  ];
  assert_eq!(said, expected);
}

#[tokio::test]
async fn approval_log_holds_no_keys() {
  let mut chat = Chat::new(Mode::Write, &[]);
  chat.desk.approval().set_mode(Mode::Autopilot);
  junction(Path::new(&chat.path("app/link")), Path::new(&chat.path("app")));
  fs::write(chat.path("app/.env"), "KEY=secret-0").unwrap();
  fs::write(chat.path("app/src/server.pem"), "secret-0").unwrap();
  let read = |path: &str| json!({"path": path, "offset": 1});
  let patch = |patch: &str| json!({"patch": patch});

  chat.call("edit_file", edit(".env", "secret-0", "secret-1"), YES).await;
  chat
    .call("write_file", json!({"path": ".env", "content": "secret-2"}), YES)
    .await;
  chat
    .call("patches", patch("src/a.txt=2\nsrc/server.pem=secret-3"), YES)
    .await;
  chat
    .call(
      "edit_file",
      json!("{\"path\": \".env\", \"new_string\": \"secret-4"),
      YES,
    )
    .await;
  chat
    .call("edit_file", edit("link/.ENV", "secret-5", "secret-6"), YES)
    .await;
  for path in ["link/.env", "src/server.pem", "src/a.txt"] {
    succeeds(chat.call("read_file", read(path), YES).await.1);
  }
  let answer = chat
    .call("edit_file", edit(".env", "secret-0", "secret-7"), YES)
    .await
    .1;
  succeeds(answer);
  let answer = chat
    .call("patches", patch("src/a.txt=2\nsrc/server.pem=secret-8"), YES)
    .await
    .1;
  assert!(succeeds(answer).contains("secret-8"), "the model is told as before");
  chat.desk.approval().set_mode(Mode::Read);
  chat.call("read_file", read(".env"), NO).await;
  let arguments = edit(".env", "secret-7", "secret-9");
  chat.call("edit_file", arguments.clone(), NO).await;
  let door = Door::new(chat.desk.clone(), vec![Arc::new(tools())]);
  let mut work = door.call("DeepSeek", call("read_file", read(".env")));
  let asked = tokio::select! {
    answer = &mut work => panic!("{answer:?}"),
    asked = chat.asked() => asked,
  };
  asked.answer(approval::Decision::Allow { grant: None });
  succeeds(work.await);
  let mut work = door.call("DeepSeek", call("edit_file", arguments));
  let asked = tokio::select! {
    answer = &mut work => panic!("{answer:?}"),
    asked = chat.asked() => asked,
  };
  fs::write(chat.path("app/.env"), "KEY=secret-10").unwrap();
  asked.answer(approval::Decision::Allow { grant: None });
  refused(work.await, "has changed since");

  let all = chat.on_disk("log.jsonl");
  assert!(!all.contains("secret"), "{all}");
  let log = chat.log();
  assert_eq!(log.len(), 14);
  let note = "[Left out, as it may hold keys from `.env`.]";
  assert_eq!(log[5].arguments, json!({"path": "link/.env", "offset": 1}));
  assert_eq!((log[5].answer.as_str(), log[5].failed), (note, false));
  assert_eq!(log[8].arguments, edit(".env", "[Left out]", "[Left out]"));
  assert_eq!(log[8].answer, note);
  let changed = &log[8].changes[0];
  assert_eq!(changed.path, ".env");
  assert_eq!(changed.before, Some(hash(b"KEY=secret-0")));
  assert_eq!(changed.after, Some(hash(b"KEY=secret-7")));
  assert_eq!(log[9].arguments, json!({"patch": "[Left out]"}));
  assert_eq!(log[9].answer, "[Left out, as it may hold keys from `src/server.pem`.]");
  assert_eq!(log[9].changes.len(), 2);
  assert_eq!(log[7].answer, "1\tone\n");
}

#[tokio::test]
async fn approval_log_holds_no_keys_of_a_write_that_changes_nothing() {
  let mut chat = Chat::new(Mode::Autopilot, &[]);
  let secret = "KEY=secret-0";
  fs::write(chat.path("app/.env"), secret).unwrap();
  chat.call("read_file", json!({"path": ".env"}), YES).await;
  let (_, answer) = chat
    .call("write_file", json!({"path": ".env", "content": secret}), YES)
    .await;
  assert_eq!(
    succeeds(answer),
    "`.env` already has exactly this text. Nothing was changed."
  );
  let all = chat.on_disk("log.jsonl");
  assert!(!all.contains("secret"), "{all}");
  let log = chat.log();
  assert_eq!(log.len(), 2);
  assert_eq!(log[0].arguments, json!({"path": ".env"}));
  assert_eq!(log[0].answer, "[Left out, as it may hold keys from `.env`.]");
  assert_eq!(log[1].arguments, json!({"path": ".env", "content": "[Left out]"}));
  assert_eq!(log[1].answer, "[Left out, as it may hold keys from `.env`.]");
}

#[tokio::test]
async fn approval_log_holds_no_keys_of_a_patch_that_changes_nothing() {
  let mut chat = Chat::new(Mode::Autopilot, &[]);
  let secret = "KEY=secret-0\n";
  fs::write(chat.path("app/.env"), secret).unwrap();
  fs::write(chat.path("app/src/a.txt"), "one\ntwo\n").unwrap();
  succeeds(chat.call("read_file", json!({"path": ".env"}), YES).await.1);
  succeeds(chat.call("read_file", json!({"path": "src/a.txt"}), YES).await.1);
  let add = "*** Begin Patch\n*** Add File: .env\n+KEY=secret-0\n*** End Patch";
  let (_, answer) = chat.call("apply_patch", json!({"patch": add}), YES).await;
  assert_eq!(
    succeeds(answer),
    "`.env` already is as the patch wants it, and stays as it was."
  );
  let update = "*** Begin Patch\n*** Update File: .env\n@@\n-KEY=secret-0\n+KEY=secret-0\n*** End Patch";
  let (_, answer) = chat.call("apply_patch", json!({"patch": update}), YES).await;
  assert_eq!(
    succeeds(answer),
    "`.env` already is as the patch wants it, and stays as it was."
  );
  let mixed = "*** Begin Patch\n*** Update File: .env\n@@\n-KEY=secret-0\n+KEY=secret-0\n*** Update File: \
               src/a.txt\n@@\n-one\n+ONE\n two\n*** End Patch";
  let (_, answer) = chat.call("apply_patch", json!({"patch": mixed}), YES).await;
  assert!(succeeds(answer).contains("Changed `src/a.txt` on line 1."));
  let real = "*** Begin Patch\n*** Update File: .env\n@@\n-KEY=secret-0\n+KEY=secret-1\n*** End Patch";
  let (_, answer) = chat.call("apply_patch", json!({"patch": real}), YES).await;
  succeeds(answer);
  let all = chat.on_disk("log.jsonl");
  assert!(!all.contains("secret"), "{all}");
  let log = chat.log();
  assert_eq!(log.len(), 6);
  let note = "[Left out, as it may hold keys from `.env`.]";
  assert_eq!(log[0].arguments, json!({"path": ".env"}));
  assert_eq!(log[0].answer, note);
  assert_eq!(log[1].arguments, json!({"path": "src/a.txt"}));
  for record in &log[2..] {
    assert_eq!(record.arguments, json!({"patch": "[Left out]"}));
    assert_eq!(record.answer, note);
  }
}

#[tokio::test]
async fn approval_log_holds_no_keys_when_a_patch_with_a_noop_section_is_refused() {
  let mut chat = Chat::new(Mode::Autopilot, &[]);
  let secret = "KEY=secret-0\n";
  fs::write(chat.path("app/.env"), secret).unwrap();
  fs::write(chat.path("app/src/a.txt"), "one\ntwo\n").unwrap();
  succeeds(chat.call("read_file", json!({"path": ".env"}), NO).await.1);
  succeeds(chat.call("read_file", json!({"path": "src/a.txt"}), NO).await.1);
  chat.desk.approval().set_mode(Mode::Read);
  let mixed = "*** Begin Patch\n*** Update File: .env\n@@\n-KEY=secret-0\n+KEY=secret-0\n*** Update File: \
               src/a.txt\n@@\n-one\n+ONE\n two\n*** End Patch";
  let (asked, answer) = chat.call("apply_patch", json!({"patch": mixed}), NO).await;
  let asked = asked.unwrap();
  assert!(
    matches!(&asked.needs[..], [shown::Need::Change { path, .. }] if &**path == "src/a.txt"),
    "{:?}",
    asked.needs
  );
  refused(answer, "The user said no");
  assert_eq!(chat.on_disk("app/.env"), secret);
  assert_eq!(chat.on_disk("app/src/a.txt"), "one\ntwo\n");
  let all = chat.on_disk("log.jsonl");
  assert!(!all.contains("secret"), "{all}");
  let log = chat.log();
  assert_eq!(log.len(), 3);
  assert_eq!(log[2].arguments, json!({"patch": "[Left out]"}));
  assert_eq!(log[2].answer, "[Left out, as it may hold keys from `.env`.]");
  assert_eq!(log[2].decided, Some(Decided::Refused));
}

#[tokio::test]
async fn approval_log_knows_a_file_with_keys_by_its_folder() {
  let mut chat = Chat::new(Mode::Autopilot, &[]);
  fs::create_dir(chat.path("app/.ssh")).unwrap();
  fs::write(chat.path("app/.ssh/config"), "secret-0").unwrap();
  let broken = json!("{\"path\": \".ssh/config\", \"new_string\": \"secret-1");
  chat.call("edit_file", broken, NO).await;
  let patch = json!({"patch": "src/a.txt=2\n.ssh/config=secret-2"});
  chat.call("patches", patch, NO).await;
  let answer = chat.call("read_file", json!({"path": ".ssh/config"}), NO).await.1;
  assert!(succeeds(answer).contains("secret-0"));
  assert!(!chat.on_disk("log.jsonl").contains("secret"));
  let answers: Vec<_> = chat.log().into_iter().map(|record| record.answer).collect();
  assert_eq!(answers, ["[Left out, as it may hold keys from `.ssh/config`.]"; 3]);
}

#[tokio::test]
async fn approval_log_does_not_grow_by_the_files_that_a_refused_call_names() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let fields = (0..5000).map(|number| (format!("a{number}"), format!(".env.{number:04}").into()));
  let arguments = Value::Object(fields.collect());
  let given = arguments.to_string().len();
  let (_, answer) = chat.call("read_file", arguments, NO).await;
  assert!(answer.failed);
  let log = chat.on_disk("log.jsonl");
  assert!(log.len() < given * 2, "{} bytes from {given}", log.len());
  let files = "`.env.0000`, `.env.0001`, `.env.0002` and 4997 more";
  assert_eq!(
    chat.log()[0].answer,
    format!("[Left out, as it may hold keys from {files}.]")
  );

  let name = format!("{}.pem", "x".repeat(100_000));
  chat.call("read_file", json!({"file": name}), NO).await;
  assert!(chat.on_disk("log.jsonl").len() < log.len() + 4096);
}

#[tokio::test]
async fn approval_that_waits_holds_up_other_changes_but_no_reading() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let read = json!({"path": "src/a.txt"});
  succeeds(chat.call("read_file", read.clone(), NO).await.1);
  let door = Arc::new(Door::new(chat.desk.clone(), vec![Arc::new(tools())]));
  succeeds(door.call("DeepSeek", call("read_file", read.clone())).await);
  let edits = [("one", "two"), ("two", "three")].map(|(old, new)| {
    let door = door.clone();
    let arguments = edit("src/a.txt", old, new);
    tokio::spawn(async move { door.call("DeepSeek", call("edit_file", arguments)).await })
  });
  let first = chat.asked().await;
  for _ in 0..20 {
    succeeds(door.call("DeepSeek", call("read_file", read.clone())).await);
  }
  assert!(chat.questions.try_recv().is_err());
  let before = |asked: &Asked<Request, approval::Decision>| asked.what.shown().changes[0].before.clone();
  assert_eq!(before(&first), Some(Part::Whole("one".into())));
  first.answer(approval::Decision::Allow { grant: None });
  let second = chat.asked().await;
  assert_eq!(before(&second), Some(Part::Whole("two".into())));
  second.answer(approval::Decision::Allow { grant: None });
  for edit in edits {
    succeeds(edit.await.unwrap());
  }
  assert_eq!(chat.on_disk("app/src/a.txt"), "three");
}

#[tokio::test]
async fn approval_is_withdrawn_when_the_turn_is_stopped() {
  let mut chat = Chat::new(Mode::Read, &[]);
  succeeds(chat.call("read_file", json!({"path": "src/a.txt"}), NO).await.1);
  let door = Door::new(chat.desk.clone(), vec![Arc::new(tools())]);
  succeeds(
    door
      .call("DeepSeek", call("read_file", json!({"path": "src/a.txt"})))
      .await,
  );
  let mut work = door.call("DeepSeek", call("edit_file", edit("src/a.txt", "one", "1")));
  let mut asked = tokio::select! {
    answer = &mut work => panic!("{answer:?}"),
    asked = chat.asked() => asked,
  };
  assert!(asked.withdrawn().now_or_never().is_none());
  drop(work);
  timeout(PATIENCE, asked.withdrawn()).await.unwrap();
  asked.answer(approval::Decision::Allow { grant: None });

  let (asked, answer) = chat.call("edit_file", edit("src/a.txt", "one", "2"), YES).await;
  assert!(asked.is_some());
  succeeds(answer);
  assert_eq!(chat.on_disk("app/src/a.txt"), "2");
  assert_eq!(chat.log().len(), 3, "a call that never ran is not in the log");
}

#[tokio::test]
async fn approval_is_only_for_what_was_shown() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let (asked, answer) = chat.call("fickle", json!({}), YES).await;
  assert!(asked.is_some());
  refused(
    answer,
    "has changed while the user was asked about it. Nothing was done",
  );
  let log = chat.log();
  assert!(log.len() == 1 && log[0].failed, "{log:?}");

  succeeds(chat.call("read_file", json!({"path": "src/a.txt"}), NO).await.1);
  let arguments = edit("src/a.txt", "one", "1");
  let door = Door::new(chat.desk.clone(), vec![Arc::new(tools())]);
  succeeds(
    door
      .call("DeepSeek", call("read_file", json!({"path": "src/a.txt"})))
      .await,
  );
  let work = tokio::spawn(async move { door.call("DeepSeek", call("edit_file", arguments)).await });
  let asked = chat.asked().await;
  fs::write(chat.folder.path().join("app/src/a.txt"), "one, saved by a person").unwrap();
  asked.answer(approval::Decision::Allow { grant: None });
  refused(work.await.unwrap(), "has changed since you read it");
  assert_eq!(chat.on_disk("app/src/a.txt"), "one, saved by a person");

  let door = Door::new(chat.desk.clone(), vec![Arc::new(tools())]);
  let arguments = json!({"needs": [{"change": "src/a.txt"}]});
  let work = tokio::spawn(async move { door.call("DeepSeek", call("takes", arguments)).await });
  let asked = chat.asked().await;
  let src = chat.path("app/src");
  fs::rename(&src, chat.path("moved")).unwrap();
  junction(Path::new(&src), Path::new(&chat.path("other")));
  asked.answer(approval::Decision::Allow { grant: None });
  refused(work.await.unwrap(), "has changed while the user was asked");
}
