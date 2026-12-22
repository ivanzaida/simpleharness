//! What asks in which mode, what the person can allow together with it, and for how long that holds.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use serde_json::{Value, json};
use simpleharness_core::question::{Asked, Question, Questions};
use simpleharness_core::tools::approval::{self, Grant, Mode, Need, Request};
use simpleharness_core::tools::change::FileChange;
use simpleharness_core::tools::log::{Decided, Record, ToolLog, hash};
use simpleharness_core::tools::text::Text;
use simpleharness_core::tools::tool::{Act, Call, Plan, Tool};
use simpleharness_core::tools::{Desk, Door, EditFile, ReadFile, Setup, ToolAnswer, ToolDefinition, Toolbox};
use simpleharness_link::approval::{self as shown, Approval, Decision, Offer, Part};
use simpleharness_link::wire::LONGEST;
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::support::no_chat;
use crate::support::project::{call, edit, junction, refused, succeeds};

const YES: Decision = Decision::Allow { offer: None };
const NO: Decision = Decision::Deny { why: None };
const PATIENCE: Duration = Duration::from_secs(20);

/// A chat with somebody there to answer. The project is `app`, and `other` lies beside it.
pub struct Chat {
  pub desk: Arc<Desk>,
  pub door: Door,
  pub folder: TempDir,
  questions: mpsc::Receiver<Question>,
}

impl Chat {
  /// With `read_file`, `edit_file` and [`Takes`]. The trusted folders begin beside the project.
  pub fn new(mode: Mode, trusted: &[&str]) -> Self {
    let folder = tempfile::tempdir().unwrap();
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

  /// The path as it is on the disk and as people write it.
  pub fn path(&self, path: &str) -> String {
    let real = self.folder.path().canonicalize().unwrap().join(path);
    real.to_str().unwrap().trim_start_matches(r"\\?\").replace('/', "\\")
  }

  pub fn on_disk(&self, path: &str) -> String {
    fs::read_to_string(self.folder.path().join(path)).unwrap()
  }

  pub fn log(&self) -> Vec<Record> {
    let log = self.on_disk("log.jsonl");
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  /// The log, once it has so many records.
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

  /// The question that waits, or comes soon.
  pub async fn asked(&mut self) -> Asked<Request, approval::Decision> {
    match timeout(PATIENCE, self.questions.recv()).await.unwrap() {
      Some(Question::Approval(asked)) => asked,
      other => panic!("no approval but {other:?}"),
    }
  }

  /// Calls a tool. If that asks, this is the answer, and what was asked comes back as a window gets it.
  pub async fn call(&mut self, tool: &str, arguments: Value, answer: Decision) -> (Option<Approval>, ToolAnswer) {
    ask(&self.door, &mut self.questions, tool, arguments, answer).await
  }

  /// The same with [`Takes`].
  async fn take(&mut self, needs: Value, answer: Decision) -> (Option<Approval>, ToolAnswer) {
    self.call("takes", json!({"needs": needs}), answer).await
  }

  /// Whether this would ask. Nothing is allowed by it.
  async fn asks(&mut self, tool: &str, arguments: Value) -> bool {
    self.call(tool, arguments, NO).await.0.is_some()
  }

  /// Takes the offer that is this one.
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
    Arc::new(Takes("takes")),
    Arc::new(Takes("takes_too")),
    Arc::new(Works),
    Arc::new(Patches),
    Arc::new(Fickle::default()),
  ]
}

/// Needs whatever its arguments say, and does nothing.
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
        "search" => Need::Search { query: one() },
        "page" => Need::Page {
          url: one().parse().unwrap(),
        },
        "tool" => Need::ServerTool {
          server: part(0),
          tool: part(1),
          arguments: json!({"title": what[2].as_str().unwrap_or("It rains")}),
        },
        "resource" => Need::ServerResource {
          server: part(0),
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

/// Reads a page for as long as its arguments say: for a moment, or until it is stopped.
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

/// Changes the files of a `patch`, as `path=new contents` in each line, and tells the model all of it.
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

/// Wants something else each time it is asked what it would do.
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

fn definition(name: &str) -> ToolDefinition {
  ToolDefinition {
    name: name.into(),
    description: String::new(),
    parameters: json!({"type": "object"}),
  }
}

// --- The modes ---

/// The table of `docs/tools/approval.md`.
#[tokio::test]
async fn approval_is_asked_for_as_the_mode_says() {
  let everything = [
    // What it takes, and whether it asks in "Workspace read" and in "Workspace write".
    (json!({"read": "src/a.txt"}), false, false),
    (json!({"read": "."}), false, false),
    (json!({"read": "none.txt"}), false, false),
    (json!({"read": ".env"}), true, true),
    (json!({"read": "../other/b.txt"}), true, true),
    (json!({"read": "../other"}), true, true),
    (json!({"change": "src/a.txt"}), true, false),
    (json!({"change": "../other/b.txt"}), true, true),
    // What git runs, whether it is there already or not.
    (json!({"change": ".git/config"}), true, true),
    (json!({"change": ".git/hooks/pre-commit"}), true, true),
    (json!({"change": "src/.GIT/config"}), true, true),
    (json!({"change": "src/.git"}), true, true),
    (json!({"change": ".gitignore"}), true, false),
    (json!({"change": ".github/a.git"}), true, false),
    (json!({"read": ".git/config"}), false, false),
    (json!({"command": ["dir", "PowerShell", ".", false]}), true, true),
    (json!({"input": ["python", "exit()"]}), true, true),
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
    // It takes nothing of the person's.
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
    {"read": {"path": "src/a.txt", "outside": false}},
    {"command": {"command": "cargo test", "shell": "Git Bash", "folder": chat.path("app/src"), "background": true}},
    {"change": {"path": chat.path("other/b.txt"), "outside": true}},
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

/// A message has an end, and one that is too long would never reach a window.
#[tokio::test]
async fn approval_says_what_is_too_large_to_be_shown() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let left_out = |bytes: usize| Part::LeftOut { bytes: bytes as u64 };
  let sent = |asked: &Approval| serde_json::to_vec(asked).unwrap().len();

  // The second is shorter, but each of its characters takes six bytes on the way.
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
  // One side alone would look as if nothing else was there. What is small is shown all the same.
  let expected = [
    change("long.txt", left_out(long.len()), left_out("short".len())),
    change("strange.txt", left_out(strange.len()), left_out("plain".len())),
    change("src/a.txt", whole("one"), whole("1")),
  ];
  assert_eq!(asked.changes, expected);
  succeeds(answer);
  assert_eq!(chat.on_disk("app/long.txt"), "short");

  // What is typed, and what goes to a server.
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

// --- What else can be allowed ---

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
  // Its folder is the person's own, and that is too much. Nobody opens it.
  let home = std::env::home_dir().unwrap().join("simpleharness-none.txt");
  let home = home.to_str().unwrap();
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
    (
      json!([{"read": "../other/b.txt"}]),
      vec![file(outside("other/b.txt")), folder("other")],
    ),
    (json!([{"read": "../other"}]), vec![folder("other")]),
    (
      json!([{"change": "../other/none/new.txt"}]),
      vec![file(outside("other/none/new.txt")), folder("other/none")],
    ),
    // One folder for all of it, or none.
    (
      json!([{"read": "../other/below/c.txt"}, {"read": "../other/b.txt"}]),
      vec![folder("other")],
    ),
    (
      json!([{"read": "../other/b.txt"}, {"read": "../other-old/d.txt"}]),
      vec![],
    ),
    (json!([{"read": home}]), vec![file(home.into())]),
    (
      json!([{"read": r"C:\simpleharness-none.txt"}]),
      vec![file(r"C:\simpleharness-none.txt".into())],
    ),
    (json!([{"read": r"C:\"}]), vec![]),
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
    // Only what was offered can be taken.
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
  let page = |url: &str| needs(json!({"page": url}));
  let (read, change) = (
    |path: &str| needs(json!({"read": path})),
    |path: &str| needs(json!({"change": path})),
  );
  let beside = tempfile::tempdir().unwrap();
  let beside = beside.path().canonicalize().unwrap();
  let beside = beside.to_str().unwrap().trim_start_matches(r"\\?\");
  type Offered = fn(&Chat) -> Offer;
  let cases: [(Value, Offered, Vec<Value>, Vec<Value>); 10] = [
    // What is allowed, by which offer, what runs then, and what still asks.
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
        read(".env"),
        command("dir", "PowerShell", ".", false),
      ],
    ),
    (
      change(".git/config"),
      |chat| Offer::File(chat.path("app/.git/config")),
      vec![change(".GIT/config")],
      vec![change(".git/hooks/pre-commit")],
    ),
    // To read a file is not to change it, also not one that would run inside the project.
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
    // To allow it once is to allow it once.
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
    // Another chat knows nothing of it.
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

/// Whoever keeps the project's settings can add it there.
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
  // Like the project, also in this.
  let git = json!({"needs": [{"change": "../other/.git/hooks/pre-commit"}]});
  assert!(chat.asks("takes", git).await);
}

// --- The log ---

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
  // With a folder that was trusted in this chat, which is no more than another earlier yes.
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
    // It is not in the file any more, so nothing came up to be decided.
    None,
    Some(Decided::Mode(Mode::Autopilot)),
  ];
  assert_eq!(decided, expected);
  assert!(log[1].failed && log[1].answer.contains("The user said no"));

  // A record from before anybody was asked.
  let old = json!({"time": 1, "agent": "a", "tool": "t", "arguments": {}, "answer": "", "failed": false});
  assert_eq!(serde_json::from_value::<Record>(old).unwrap().decided, None);
}

/// Before it begins and however it ends.
#[tokio::test]
async fn approval_is_in_both_records_of_a_call_that_takes_its_time() {
  let mut chat = Chat::new(Mode::Write, &[]);
  chat.call("works", json!({}), YES).await;
  chat.call("works", json!({}), Decision::Allow { offer: Some(0) }).await;
  chat.call("works", json!({}), NO).await;
  // Stopped in the middle.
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

/// The log is a text file that anybody can read who sees the disk.
#[tokio::test]
async fn approval_log_holds_no_keys() {
  let mut chat = Chat::new(Mode::Write, &[]);
  chat.desk.approval().set_mode(Mode::Autopilot);
  junction(Path::new(&chat.path("app/link")), Path::new(&chat.path("app")));
  fs::write(chat.path("app/.env"), "KEY=secret-0").unwrap();
  fs::write(chat.path("app/src/server.pem"), "secret-0").unwrap();
  let read = |path: &str| json!({"path": path, "offset": 1});
  let patch = |patch: &str| json!({"patch": patch});

  // Refused before the tool has said which file it is.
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
  // Done.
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
  // Asked about, and refused by the person or because the file has changed.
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
  // Nothing is missing from the others.
  assert_eq!(log[7].answer, "1\tone\n");
}

/// An agent can repeat a refused call as often as it likes.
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

  // Nor by the length of a name.
  let name = format!("{}.pem", "x".repeat(100_000));
  chat.call("read_file", json!({"file": name}), NO).await;
  assert!(chat.on_disk("log.jsonl").len() < log.len() + 4096);
}

// --- While a question waits ---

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
  // Reading goes on, and the second change does not ask yet.
  for _ in 0..20 {
    succeeds(door.call("DeepSeek", call("read_file", read.clone())).await);
  }
  assert!(chat.questions.try_recv().is_err());
  let before = |asked: &Asked<Request, approval::Decision>| asked.what.shown().changes[0].before.clone();
  assert_eq!(before(&first), Some(Part::Whole("one".into())));
  first.answer(approval::Decision::Allow { grant: None });
  // It sees what the first one did.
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
  // Too late.
  asked.answer(approval::Decision::Allow { grant: None });

  // The next change does not wait for the one that was given up.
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
  // Somebody saves the file while the question waits.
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

  // Or a folder on the way becomes a link.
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
