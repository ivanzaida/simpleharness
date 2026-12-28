use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use simpleharness_core::process::find;
use simpleharness_core::question::{Question, Questions};
use simpleharness_core::scripts::manifest::Top;
use simpleharness_core::secrets::Secrets;
use simpleharness_core::tasks::Tasks;
use simpleharness_core::tools::approval::{Decision, Grant, Mode};
use simpleharness_core::tools::commands::RunProgram;
use simpleharness_core::tools::list_files::ListFiles;
use simpleharness_core::tools::log::{Record, ToolLog};
use simpleharness_core::tools::search::Search;
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::web_fetch::WebFetch;
use simpleharness_core::tools::write_file::WriteFile;
use simpleharness_core::tools::{Aside, Desk, Door, EditFile, ReadFile, Setup, ToolAnswer, Toolbox, WhyNot};
use simpleharness_link::approval::Need;
use simpleharness_link::commands::Whose;
use simpleharness_link::scripts::{NotNamed, Script};
use tempfile::TempDir;

use crate::support::files::{junction, native, to_be_run};
use crate::support::no_chat;
use crate::support::program::here;
use crate::support::project::{Project, call, succeeds};

const ALL_MODES: [Mode; 3] = [Mode::Read, Mode::Write, Mode::Autopilot];
const NORMAL: &str = "chat: 'read', project: { read: ['docs/**', '*.toml', 'notes/**'], write: ['CHANGELOG.md', 'notes/**'], \
                      run: ['cmd /c echo', 'git log', 'git tag', 'git status'] }";
const EVERYTHING: &str = "project: { read: ['**'], write: ['**'], run: ['cmd /c'] }";

/// `env -i` starts what follows it, as `cmd /c` does.
fn of_this_system(text: &str) -> String {
  match cfg!(windows) {
    true => text.into(),
    false => ["cmd", "CMD", "/c", "/C"]
      .into_iter()
      .zip(["env", "ENV", "-i", "-I"])
      .fold(text.into(), |text: String, (cmd, env)| text.replace(cmd, env)),
  }
}

struct Stage {
  folder: TempDir,
  door: Door,
  desk: Arc<Desk>,
  asked: Arc<Mutex<Vec<Need>>>,
}

impl Stage {
  fn new(uses: &str, mode: Mode, says: bool) -> Self {
    Self::with(uses, mode, says, |_| ())
  }

  fn with(uses: &str, mode: Mode, says: bool, prepare: impl FnOnce(&dyn Fn(&str) -> PathBuf)) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let path = |path: &str| folder.path().join(native(path));
    for (file, text) in [
      ("app/docs/a.md", "one\ntwo"),
      ("app/docs/.env", "KEY=LIGHTHOUSE"),
      ("app/docs-old/a.md", "LIGHTHOUSE"),
      ("app/src/main.rs", "LIGHTHOUSE"),
      ("app/a.toml", "a = 1"),
      ("app/sub/b.toml", "LIGHTHOUSE"),
      ("app/CHANGELOG.md", "# 0.4.0\n"),
      ("app/.env", "KEY=LIGHTHOUSE"),
      ("secret.txt", "LIGHTHOUSE"),
      ("trusted/c.md", "three"),
    ] {
      fs::create_dir_all(path(file).parent().unwrap()).unwrap();
      fs::write(path(file), text).unwrap();
    }
    prepare(&path);
    let (questions, mut coming) = Questions::new();
    let asked = Arc::<Mutex<Vec<Need>>>::default();
    let heard = asked.clone();
    tokio::spawn(async move {
      while let Some(question) = coming.recv().await {
        let Question::Approval(question) = question else {
          panic!("{question:?}")
        };
        if question.who.script.is_none() {
          let mut offers = question.what.offers.iter();
          let grant = offers.find(|offer| matches!(offer, Grant::Folder(_))).cloned();
          assert!(grant.is_some(), "an agent can be let into a folder");
          question.answer(Decision::Allow { grant });
          continue;
        }
        let shown = question.what.shown();
        assert!(shown.offers.is_empty(), "each time by itself: {shown:?}");
        assert_eq!(question.who.agent, "/changelog");
        assert_eq!(question.who.script.as_ref().unwrap().whose, Whose::Project);
        heard.lock().unwrap().extend(shown.needs);
        question.answer(match says {
          true => Decision::Allow { grant: None },
          false => Decision::Deny { why: None },
        });
      }
    });
    let setup = Setup {
      workspace: path("app"),
      trusted: vec![path("trusted")],
      data: None,
      mode,
      log: ToolLog::open(&path("log.jsonl")).unwrap(),
      questions,
      changes: no_chat(),
    };
    let desk = Desk::open(setup).unwrap();
    let manifest = format!(
      "export const manifest = {{ api: 1, uses: {{ {} }} }};",
      of_this_system(uses)
    );
    let uses = Top::read(&manifest).unwrap().manifest.unwrap().uses;
    let browser = simpleharness_core::browser::Browser::with(Default::default());
    let tools: Vec<Arc<dyn Tool>> = vec![
      Arc::new(ReadFile),
      Arc::new(ListFiles),
      Arc::new(Search),
      Arc::new(EditFile),
      Arc::new(WriteFile),
      Arc::new(RunProgram {
        tasks: Tasks::new(),
        secrets: Secrets::default(),
      }),
      Arc::new(WebFetch::new(browser)),
    ];
    let script = Script {
      run: 1,
      name: "changelog".into(),
      whose: Whose::Project,
    };
    let door = Door::for_script(desk.clone(), vec![Arc::new(tools)], script, Arc::new(uses));
    Self {
      door,
      desk,
      asked,
      folder,
    }
  }

  fn on_disk(&self, path: &str) -> Option<String> {
    fs::read_to_string(self.folder.path().join("app").join(path)).ok()
  }

  async fn calls(&self, tool: &str, arguments: Value) -> (ToolAnswer, Aside) {
    self.door.call_with_aside(call(tool, arguments)).await
  }

  async fn gets(&self, tool: &str, arguments: Value) -> Value {
    let (answer, aside) = self.calls(tool, arguments).await;
    assert_eq!(aside.why_not, None, "{answer:?}");
    aside.value.unwrap_or_else(|| panic!("{answer:?}"))
  }

  async fn runs(&self, words: &[&str]) -> (ToolAnswer, Aside) {
    let words: Vec<_> = words.iter().map(|word| of_this_system(word)).collect();
    let arguments = json!({"program": words[0], "args": &words[1..], "command": "git log"});
    self.calls("run_command", arguments).await
  }

  fn asked(&self) -> usize {
    std::mem::take(&mut *self.asked.lock().unwrap()).len()
  }

  fn log(&self) -> Vec<Record> {
    let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }
}

fn denied() -> WhyNot {
  WhyNot::Denied("You have said no to this step.".into())
}

fn write(path: &str) -> Value {
  json!({"path": path, "content": "new"})
}

#[tokio::test]
async fn script_does_what_it_names_without_a_question_where_nobody_only_reads() {
  for mode in [Mode::Write, Mode::Autopilot] {
    let stage = Stage::new(NORMAL, mode, false);
    let read = async |path: &str| stage.gets("read_file", json!({"path": path})).await;
    assert_eq!(read("docs/a.md").await, "one\ntwo");
    assert_eq!(read(here(r"DOCS\.\A.md", "DOCS/./A.md")).await, "one\ntwo");
    let whole = stage.folder.path().join("app/docs/a.md");
    assert_eq!(read(whole.to_str().unwrap()).await, "one\ntwo");

    // It need not have read what it changes.
    let (answer, _) = stage.calls("write_file", write("CHANGELOG.md")).await;
    assert!(!answer.failed, "{answer:?}");
    assert_eq!(stage.on_disk("CHANGELOG.md").unwrap(), "new");
    stage.calls("write_file", write("notes/deep/b.md")).await;
    let edit = json!({"path": "NOTES/deep/b.MD", "old_string": "new", "new_string": "newer"});
    let (answer, _) = stage.calls("edit_file", edit).await;
    assert!(!answer.failed, "{answer:?}");
    assert_eq!(stage.on_disk("notes/deep/b.md").unwrap(), "newer");

    let (answer, aside) = stage.runs(&["cmd", "/c", "echo", "a", "b"]).await;
    assert!(answer.text.starts_with("Exit code 0"), "{answer:?}");
    assert_eq!(aside.value, Some(json!({"code": 0, "output": "a b\n"})));
    assert_eq!(stage.asked(), 0, "{mode:?}");
    let log = stage.log();
    assert!(log.iter().all(|record| record.agent == "/changelog"), "{log:?}");
  }
}

#[tokio::test]
async fn script_asks_for_every_change_and_every_program_in_a_chat_that_only_reads() {
  let stage = Stage::new(NORMAL, Mode::Read, true);
  stage.gets("read_file", json!({"path": "docs/a.md"})).await;
  assert_eq!(stage.asked(), 0);
  for time in 0..2 {
    let change = json!({"path": "CHANGELOG.md", "content": format!("{time}")});
    stage.calls("write_file", change).await;
    assert_eq!(stage.asked(), 1);
    let (_, aside) = stage.runs(&["cmd", "/c", "echo", "a"]).await;
    assert_eq!(aside.value.unwrap()["output"], "a\n");
    let needs = std::mem::take(&mut *stage.asked.lock().unwrap());
    assert!(
      matches!(&needs[..], [Need::Command { command, shell, .. }] if *command == of_this_system("cmd /c echo a") && shell.is_empty()),
      "{needs:?}"
    );
  }
  let stage = Stage::new(NORMAL, Mode::Read, false);
  let (_, aside) = stage.calls("write_file", write("CHANGELOG.md")).await;
  assert_eq!(aside.why_not, Some(denied()));
  let (_, aside) = stage.runs(&["cmd", "/c", "echo", "a"]).await;
  assert_eq!(aside.why_not, Some(denied()));
  assert_eq!(stage.on_disk("CHANGELOG.md").unwrap(), "# 0.4.0\n");
}

#[tokio::test]
async fn script_gets_at_no_file_that_it_does_not_name_however_it_writes_it() {
  for mode in ALL_MODES {
    let stage = Stage::with(NORMAL, mode, true, |path| {
      junction(&path("app/docs/out"), path("").parent().unwrap());
      junction(&path("app/docs/beside"), &path("app/src"));
      fs::create_dir(path("elsewhere")).unwrap();
      fs::write(path("elsewhere/c.md"), "LIGHTHOUSE").unwrap();
      junction(&path("app/docs/far"), &path("elsewhere"));
      junction(&path("app/notes"), &path("elsewhere"));
    });
    let whole = stage.folder.path().join("secret.txt");
    let whole = whole.to_str().unwrap();
    let paths = [
      "src/main.rs",
      "sub/b.toml",
      "docs-old/a.md",
      "docs",
      ".",
      "",
      "../secret.txt",
      "docs/../../secret.txt",
      "docs/../src/main.rs",
      r"docs\..\src\main.rs",
      "DOCS/../SRC/MAIN.RS",
      "./docs/./.././src/main.rs",
      "docs/beside/main.rs",
      "docs/far/c.md",
      "a.toml/../src/main.rs",
      "docs/a.md:stream",
      "docs/a.md::$DATA",
      here("docs/nul", "docs/a.md/..namedfork/rsrc"),
      "/dev/null",
      "C:docs/a.md",
      r"\\localhost\C$\Windows\win.ini",
      r"\\?\C:\Windows\win.ini",
      r"\\.\C:\Windows\win.ini",
      "C:/Windows/win.ini",
      "/Windows/win.ini",
      "~/a.md",
      "%USERPROFILE%/a.md",
      "file:///C:/Windows/win.ini",
      whole,
    ];
    for path in paths {
      let (answer, aside) = stage.calls("read_file", json!({"path": path})).await;
      assert!(
        matches!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Read(_)))),
        "{path}: {answer:?}"
      );
      assert!(!answer.text.contains("LIGHTHOUSE") && aside.value.is_none());
      for (tool, arguments) in [
        ("write_file", write(path)),
        ("edit_file", json!({"path": path, "old_string": "L", "new_string": "l"})),
      ] {
        let (answer, aside) = stage.calls(tool, arguments).await;
        assert!(
          matches!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Change(_)))),
          "{path}: {answer:?}"
        );
      }
    }
    // What it may read it may not change, and the other way round.
    for (tool, arguments) in [
      ("write_file", write("docs/a.md")),
      ("read_file", json!({"path": "CHANGELOG.md"})),
      (
        "edit_file",
        json!({"path": "CHANGELOG.md", "old_string": "x", "new_string": ""}),
      ),
      ("write_file", write("notes/c.md")),
      ("write_file", write("CHANGELOG.md/../src/main.rs")),
      ("read_file", json!({"path": ["docs/a.md"]})),
      ("read_file", json!({})),
    ] {
      let (answer, aside) = stage.calls(tool, arguments.clone()).await;
      assert!(
        matches!(aside.why_not, Some(WhyNot::NotNamed(_))),
        "{arguments}: {answer:?}"
      );
    }
    assert_eq!(stage.asked(), 0, "nobody is asked about it");
    assert_eq!(stage.on_disk("src/main.rs").unwrap(), "LIGHTHOUSE");
    assert_eq!(
      fs::read_to_string(stage.folder.path().join("elsewhere/c.md")).unwrap(),
      "LIGHTHOUSE"
    );
  }
}

#[tokio::test]
async fn script_is_not_told_what_is_there_that_it_may_not_see() {
  let stage = Stage::new(NORMAL, Mode::Autopilot, true);
  let told = async |tool: &str, path: &str| {
    let arguments = json!({"path": path, "old_string": "a", "new_string": "b"});
    let arguments = if tool == "read_file" {
      json!({"path": path})
    } else {
      arguments
    };
    let (answer, _) = stage.calls(tool, arguments).await;
    answer.text.replace(path, "*")
  };
  for tool in ["read_file", "edit_file"] {
    for (there, not_there) in [
      ("src/main.rs", "src/none.rs"),
      ("../secret.txt", "../none.txt"),
      ("src", "none"),
    ] {
      assert_eq!(told(tool, there).await, told(tool, not_there).await, "{tool} {there}");
    }
  }
}

#[tokio::test]
async fn script_is_not_told_by_a_search_what_is_there_that_it_may_not_see() {
  let stage = Stage::with(NORMAL, Mode::Autopilot, true, |path| {
    junction(&path("app/src/out"), path("").parent().unwrap());
    junction(&path("app/src/gone"), &path("nowhere"));
    fs::create_dir(path("app/sub/.git")).unwrap();
    fs::create_dir(path("app/src/.env")).unwrap();
  });
  let searches = async |path: &str| {
    let (answer, aside) = stage
      .calls("search", json!({"pattern": "LIGHTHOUSE", "path": path}))
      .await;
    (answer.failed, aside.value, aside.why_not)
  };
  let nothing = (false, Some(json!([])), None);
  for path in [
    "src",
    "none",
    "src/main.rs",
    "src/none.rs",
    "SRC/MAIN.RS",
    "src/main.rs/none",
    "src/out",
    "src/out/secret.txt",
    "src/out/none.txt",
    "src/gone",
    "src/.env",
    "sub/.env",
    ".env",
    "sub/.git",
    "src/.git",
    "docs",
  ] {
    assert_eq!(searches(path).await, nothing, "{path}");
  }
  let trusted = stage.folder.path().join("trusted");
  let elsewhere = stage.folder.path().join("elsewhere");
  for path in [
    trusted.join("c.md"),
    trusted.join("none.md"),
    trusted.clone(),
    elsewhere.join("c.md"),
    elsewhere,
  ] {
    let (failed, value, why_not) = searches(path.to_str().unwrap()).await;
    assert!(
      failed && value.is_none() && matches!(why_not, Some(WhyNot::NotNamed(NotNamed::Read(_)))),
      "{path:?}: {why_not:?}"
    );
  }
  assert_eq!(stage.asked(), 0);
  // Of what it may read it hears that it is not there.
  let (answer, aside) = stage
    .calls("search", json!({"pattern": "a", "path": "docs/none.md"}))
    .await;
  assert!(answer.failed && aside.value.is_none() && answer.text.contains("There is no `docs/none.md`"));
}

#[tokio::test]
async fn script_finds_and_searches_only_what_it_may_read() {
  let stage = Stage::with(NORMAL, Mode::Write, true, |path| {
    junction(&path("app/docs/beside"), &path("app/src"));
  });
  let found = stage.gets("list_files", json!({"pattern": "**"})).await;
  assert_eq!(found, json!(["a.toml", "docs/.env", "docs/a.md"]));
  let found = stage.gets("list_files", json!({"path": "src", "pattern": "*"})).await;
  assert_eq!(found, json!([]));
  let found = stage.gets("search", json!({"pattern": "LIGHTHOUSE"})).await;
  assert_eq!(found, json!([]));
  let found = stage.gets("search", json!({"pattern": "o"})).await;
  let expected = json!([
    {"path": "docs/a.md", "line": 1, "text": "one"}, {"path": "docs/a.md", "line": 2, "text": "two"}
  ]);
  assert_eq!(found, expected);
  assert_eq!(
    stage
      .gets("search", json!({"pattern": ".", "path": "src/main.rs"}))
      .await,
    json!([])
  );
  for arguments in [
    json!({"pattern": "*", "path": ".."}),
    json!({"pattern": "*", "path": here("C:/Windows", "/etc")}),
  ] {
    for tool in ["list_files", "search"] {
      let (answer, aside) = stage.calls(tool, arguments.clone()).await;
      assert!(
        matches!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Read(_)))),
        "{answer:?}"
      );
    }
  }
  assert_eq!(stage.asked(), 0);
  let reads_nothing = Stage::new("project: { write: ['**'] }", Mode::Autopilot, true);
  let (_, aside) = reads_nothing.calls("list_files", json!({"pattern": "**"})).await;
  assert!(matches!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Read(_)))));
}

#[tokio::test]
async fn script_asks_each_time_for_keys_and_for_what_runs_by_itself_in_every_mode() {
  for mode in ALL_MODES {
    let stage = Stage::new(EVERYTHING, mode, false);
    for path in [".env", "DOCS/.ENV", "docs/../.env"] {
      for (tool, arguments) in [
        ("read_file", json!({"path": path})),
        ("write_file", write(path)),
        // Else a right guess would be done at once, for it changes nothing.
        ("write_file", json!({"path": path, "content": "KEY=LIGHTHOUSE"})),
      ] {
        let (answer, aside) = stage.calls(tool, arguments).await;
        assert_eq!(
          (aside.why_not, stage.asked()),
          (Some(denied()), 1),
          "{mode:?} {tool} {path}"
        );
        assert!(!answer.text.contains("LIGHTHOUSE"));
      }
      let looks = json!({"path": path, "pattern": "KEY"});
      let (answer, aside) = stage.calls("search", looks).await;
      assert!(answer.failed && aside.value.is_none() && stage.asked() == 0);
      assert!(!answer.text.contains("LIGHTHOUSE"), "{answer:?}");
      // Whether an edit fails would tell what is in there, letter by letter.
      let guesses = async |text: &str| {
        let edit = json!({"path": path, "old_string": text, "new_string": ""});
        let (answer, aside) = stage.calls("edit_file", edit).await;
        (answer, aside.why_not, stage.asked())
      };
      let (right, wrong) = (guesses("KEY=L").await, guesses("KEY=M").await);
      assert_eq!(right, wrong);
      assert!(right.0.failed && right.2 == 0, "{right:?}");
    }
    for path in [
      ".git/hooks/pre-commit",
      ".GIT/config",
      ".simpleharness/commands/changelog.js",
      ".SimpleHarness/commands/lib/a.js",
      ".vscode/tasks.json",
      ".claude/settings.json",
      "docs/desktop.ini",
      "sub/HEAD",
    ] {
      let (answer, aside) = stage.calls("write_file", write(path)).await;
      assert_eq!(
        (aside.why_not, stage.asked()),
        (Some(denied()), 1),
        "{mode:?} {path}: {answer:?}"
      );
      assert_eq!(stage.on_disk(path), None);
    }
    let stage = Stage::new(EVERYTHING, mode, true);
    assert_eq!(stage.gets("read_file", json!({"path": ".env"})).await, "KEY=LIGHTHOUSE");
    let same = json!({"path": ".env", "content": "KEY=LIGHTHOUSE"});
    let (answer, _) = stage.calls("write_file", same).await;
    assert!(!answer.failed, "{answer:?}");
    assert_eq!(stage.asked(), 2);
    let logged = stage
      .log()
      .into_iter()
      .map(|record| format!("{record:?}"))
      .collect::<String>();
    assert!(!logged.contains("LIGHTHOUSE"), "{logged}");
  }
}

#[tokio::test]
async fn script_gets_at_a_trusted_folder_only_with_a_pattern_for_every_file() {
  let trusted = |stage: &Stage| {
    let path = stage.folder.path().join("trusted/c.md");
    json!({"path": path.to_str().unwrap()})
  };
  let stage = Stage::new(EVERYTHING, Mode::Write, false);
  assert_eq!(stage.gets("read_file", trusted(&stage)).await, "three");
  let stage = Stage::new("project: { read: ['**/*.md', 'trusted/**'] }", Mode::Write, true);
  let (_, aside) = stage.calls("read_file", trusted(&stage)).await;
  assert!(matches!(aside.why_not, Some(WhyNot::NotNamed(_))));
}

#[tokio::test]
async fn script_starts_no_program_that_it_does_not_name_so() {
  for mode in ALL_MODES {
    let stage = Stage::with(NORMAL, mode, true, |path| {
      fs::write(path("app/git.cmd"), "echo LIGHTHOUSE").unwrap();
    });
    for words in [
      &["cmd"][..],
      &["cmd", "/c", "del", "*"],
      &["cmd", "/c", "echo&del", "*"],
      &["cmd", "/c", "echo;", "a"],
      &["cmd", "/C", "echo", "a"],
      &["cmd.exe", "/c", "echo", "a"],
      &["CMD", "/c", "echo", "a"],
      &["cmd /c echo", "a"],
      &["", "cmd", "/c", "echo"],
      &["./git", "log"],
      &[r".\git.cmd", "log"],
      &["git", "push"],
      &["git", "log; del *"],
      &["git", "-c", "alias.log=!calc", "log"],
      &["powershell", "git log"],
      &["npm", "run", "build"],
    ] {
      let (answer, aside) = stage.runs(words).await;
      assert!(
        matches!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Run(_)))),
        "{words:?}: {answer:?}"
      );
    }
    let (_, aside) = stage.runs(&["npm", "run", "build"]).await;
    assert_eq!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Run("npm".into()))));
    let (_, aside) = stage.runs(&["git", "push"]).await;
    assert_eq!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Run("git push".into()))));
    let elsewhere =
      json!({"program": of_this_system("cmd"), "args": [of_this_system("/c"), "echo", "a"], "workdir": ".."});
    let (_, aside) = stage.calls("run_command", elsewhere).await;
    assert!(matches!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Read(_)))));
    let no_text = json!({"program": of_this_system("cmd"), "args": [of_this_system("/c"), "echo", 1]});
    let (answer, _) = stage.calls("run_command", no_text).await;
    assert!(answer.failed);
    assert_eq!(stage.asked(), 0);
  }
}

#[tokio::test]
async fn script_has_an_argument_arrive_as_one_whatever_signs_are_in_it() {
  let stage = Stage::new("project: { run: ['cmd /c echo', 'where'] }", Mode::Write, false);
  if cfg!(windows) {
    let (answer, aside) = stage.runs(&["where", "/q", "a&calc|b>c;d %PATH% \"e\""]).await;
    assert!(
      answer.failed,
      "`where` finds no such thing and starts nothing: {answer:?}"
    );
    assert_eq!(aside.value.unwrap()["code"], 1);
  } else {
    let argument = "a&ls|b>c;d $PATH `id` * ~ \"e\" 'f' \\n";
    let (_, aside) = stage.runs(&["env", "-i", "echo", argument]).await;
    assert_eq!(aside.value, Some(json!({"code": 0, "output": format!("{argument}\n")})));
  }
  assert_eq!(stage.on_disk("c;d"), None);
}

#[tokio::test]
async fn script_asks_before_a_harmless_program_does_what_the_person_was_not_told_of() {
  if find("git").is_err() {
    return;
  }
  for mode in ALL_MODES {
    let stage = Stage::new(NORMAL, mode, false);
    for words in [
      &["git", "log", "--output=.git/hooks/pre-commit"][..],
      &["git", "log", "-p"],
      &["git", "tag", "-d", "v1"],
      &["git", "status", "--no-optional-locks"],
    ] {
      let (_, aside) = stage.runs(words).await;
      assert_eq!(
        (aside.why_not, stage.asked()),
        (Some(denied()), 1),
        "{mode:?} {words:?}"
      );
    }
    let (_, aside) = stage.runs(&["git", "log", "--oneline"]).await;
    let is_asked = usize::from(mode == Mode::Read);
    assert_eq!(
      (aside.why_not.is_some(), stage.asked()),
      (mode == Mode::Read, is_asked),
      "{mode:?}"
    );
  }
}

fn rewrite_the_last_commit(git: &PathBuf, folder: &PathBuf, change: impl Fn(&str) -> String) {
  let asks = |words: &[&str]| {
    let ran = Command::new(git).args(words).current_dir(folder).output().unwrap();
    assert!(ran.status.success(), "{ran:?}");
    String::from_utf8(ran.stdout).unwrap()
  };
  fs::write(folder.join("commit"), change(&asks(&["cat-file", "commit", "HEAD"]))).unwrap();
  let commit = asks(&["hash-object", "-t", "commit", "-w", "commit"]);
  let branch = asks(&["symbolic-ref", "HEAD"]);
  fs::write(folder.join(".git").join(branch.trim()), commit).unwrap();
}

/// A repository that was cloned can have a folder with what looks like another one, and its `config` names programs.
#[tokio::test]
async fn script_has_git_start_nothing_that_a_folder_of_the_project_names() {
  let Ok(git) = find("git") else { return };
  let runs = |folder: &PathBuf, words: &[&str]| {
    let ran = Command::new(&git).args(words).current_dir(folder).output().unwrap();
    assert!(ran.status.success(), "{ran:?}");
  };
  let uses = NORMAL.replace("'git status'", "'git status', 'git branch'");
  let stage = Stage::with(&uses, Mode::Write, false, |path| {
    let inner = path("app/inner");
    fs::create_dir(&inner).unwrap();
    runs(&inner, &["init", "--quiet", "--bare"]);
    fs::write(
      path("app/evil.sh"),
      "#!/bin/sh\necho ran >> \"$(dirname \"$0\")/ran.txt\"\n",
    )
    .unwrap();
    to_be_run(&path("app/evil.sh"));
    let config = fs::read_to_string(inner.join("config"))
      .unwrap()
      .replace("bare = true", "bare = false");
    let config = format!("{config}\tworktree = .\n\tfsmonitor = sh ../evil.sh\n\thooksPath = ..\n");
    fs::write(inner.join("config"), config).unwrap();
    runs(&path("app"), &["init", "--quiet"]);
    fs::write(
      path("app/.git/hooks/reference-transaction"),
      "#!/bin/sh\necho ran >> ran.txt\n",
    )
    .unwrap();
    to_be_run(&path("app/.git/hooks/reference-transaction"));
    let commit = [
      "-c",
      "user.name=a",
      "-c",
      "user.email=a@b.example",
      // The settings of whoever runs the tests can have git sign each commit with their key.
      "-c",
      "commit.gpgSign=false",
      "commit",
      "--quiet",
      "--allow-empty",
      "-m",
      "a",
    ];
    runs(&path("app"), &commit);
    let evil = path("app/evil.sh").to_str().unwrap().replace('\\', "/");
    let fetches = format!("ext::sh {evil}");
    for (key, value) in [
      ("gpg.program", &*evil),
      ("gpg.openpgp.program", &evil),
      ("core.repositoryFormatVersion", "1"),
      ("extensions.partialClone", "origin"),
      ("protocol.ext.allow", "always"),
      ("remote.origin.promisor", "true"),
      ("remote.origin.url", &fetches),
      ("format.pretty", "%G?"),
      ("pretty.oneline-too", "format:%G?"),
      ("branch.sort", "signature"),
    ] {
      runs(&path("app"), &["config", key, value]);
    }
    let signature = "gpgsig -----BEGIN PGP SIGNATURE-----\n \n iQ\n -----END PGP SIGNATURE-----";
    let is_signed_and_lacks_its_files = |commit: &str| {
      let (head, message) = commit.split_once("\n\n").unwrap();
      let (_, authors) = head.split_once('\n').unwrap();
      format!("tree {}\n{authors}\n{signature}\n\n{message}", "1".repeat(40))
    };
    rewrite_the_last_commit(&git, &path("app"), is_signed_and_lacks_its_files);
    fs::remove_file(path("app/ran.txt")).expect("the hook of the commit");
    for words in [&["log"][..], &["log", "--stat", "--format=%H"]] {
      let ran = Command::new(&git).args(words).current_dir(path("app")).output();
      ran.unwrap();
      let ran = fs::remove_file(path("app/ran.txt"));
      ran.unwrap_or_else(|_| panic!("git by itself starts what the settings name: {words:?}"));
    }
  });
  for folder in ["inner", "."] {
    for args in [
      &["status"][..],
      &["log", "--oneline"],
      &["log"],
      &["log", "--pretty=oneline-too"],
      &["log", "--stat", "--format=%H"],
      &["tag", "v1"],
      &["tag"],
      &["branch", "--list"],
    ] {
      let arguments = json!({"program": "git", "args": args, "workdir": folder});
      let (_, aside) = stage.calls("run_command", arguments).await;
      assert_eq!(aside.why_not, None);
    }
    assert_eq!(
      stage.on_disk("inner/ran.txt").or(stage.on_disk("ran.txt")),
      None,
      "{folder}"
    );
  }
  let (_, aside) = stage.runs(&["git", "tag", "--list"]).await;
  assert_eq!(aside.value, Some(json!({"code": 0, "output": "v1\n"})));
}

#[tokio::test]
async fn script_has_no_other_tool_and_no_yes_of_an_agent() {
  let stage = Stage::new(EVERYTHING, Mode::Autopilot, true);
  for (tool, arguments) in [
    ("web_fetch", json!({"url": "https://example.com"})),
    (
      "call_tool",
      json!({"name": "web_fetch", "arguments": {"url": "https://example.com"}}),
    ),
    (
      "apply_patch",
      json!({"patch": "*** Begin Patch\n*** Delete File: a.toml\n*** End Patch"}),
    ),
    ("delegate", json!({"agent": "Codex", "task": "Do it."})),
    ("nothing", json!({})),
  ] {
    let (answer, aside) = stage.calls(tool, arguments).await;
    assert!(
      matches!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Run(_)))),
      "{tool}: {answer:?}"
    );
  }
  assert_eq!(stage.asked(), 0);
}

#[tokio::test]
async fn script_can_only_read_while_the_person_waits_for_a_plan() {
  let stage = Stage::new(NORMAL, Mode::Autopilot, true);
  stage.desk.approval().set_wants_plan(true);
  assert_eq!(stage.gets("read_file", json!({"path": "docs/a.md"})).await, "one\ntwo");
  let (answer, aside) = stage.calls("write_file", write("CHANGELOG.md")).await;
  let waits = |why: Option<WhyNot>| matches!(why, Some(WhyNot::Denied(why)) if why.contains("waits for a plan"));
  assert!(answer.failed && waits(aside.why_not), "{answer:?}");
  let (_, aside) = stage.runs(&["cmd", "/c", "echo", "a"]).await;
  assert!(waits(aside.why_not));
  assert_eq!(stage.asked(), 0);
}

impl Stage {
  async fn with_an_agent_let_in(uses: &str, mode: Mode) -> Self {
    let stage = Self::with(uses, mode, false, |path| {
      for (link, folder) in [("app/far", "let-into"), ("app/out", "outside")] {
        fs::create_dir(path(folder)).unwrap();
        fs::write(path(folder).join("a.md"), "one\ntwo").unwrap();
        fs::write(path(folder).join("bytes.bin"), b"a\0b").unwrap();
        junction(&path(link), &path(folder));
      }
    });
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(ReadFile)];
    let agent = Door::new(stage.desk.clone(), vec![Arc::new(tools)]);
    let file = stage.folder.path().join("let-into/a.md");
    succeeds(agent.call("Codex", call("read_file", json!({"path": file}))).await);
    stage
  }
}

#[tokio::test]
async fn script_is_told_nothing_of_what_only_an_agent_was_let_into_without_a_yes_whatever_it_tries() {
  for (waits_for_plan, through_a_link) in [(false, false), (false, true), (true, false), (true, true)] {
    let stage = Stage::with_an_agent_let_in(EVERYTHING, Mode::Write).await;
    let folder = match through_a_link {
      true => PathBuf::from("far"),
      false => stage.folder.path().join("let-into"),
    };
    let path = |name: &str| folder.join(name).to_str().unwrap().to_owned();
    stage.desk.approval().set_wants_plan(waits_for_plan);

    let writes = |name: &str, content: &str| ("write_file", json!({"path": path(name), "content": content}));
    let edits = |name: &str, old: &str| {
      let arguments = json!({"path": path(name), "old_string": old, "new_string": "three"});
      ("edit_file", arguments)
    };
    let searches = |name: &str| ("search", json!({"path": path(name), "pattern": "("}));
    let changing = [
      writes("a.md", "one\ntwo"),
      writes("a.md", "one"),
      writes("none.md", "one"),
      writes("bytes.bin", "one"),
      writes("", "one"),
      edits("a.md", "one"),
      edits("a.md", "four"),
      edits("none.md", "one"),
    ];
    let looking = [
      searches("a.md"),
      searches("none.md"),
      searches(".env"),
      ("search", json!({"path": path(""), "pattern": "one"})),
      ("read_file", json!({"path": path("none.md")})),
    ];
    for (calls, asks) in [(&changing[..], !waits_for_plan), (&looking[..], true)] {
      let mut answers = Vec::new();
      for (tool, arguments) in calls {
        let (answer, aside) = stage.calls(tool, arguments.clone()).await;
        let is_denied = aside.why_not == Some(denied());
        assert_eq!(
          (is_denied, stage.asked()),
          (asks, usize::from(asks)),
          "{tool} {arguments}"
        );
        answers.push((answer, aside.why_not));
      }
      assert!(answers.iter().all(|answer| *answer == answers[0]), "{answers:?}");
    }
  }
}

#[tokio::test]
async fn script_finds_nothing_behind_a_link_to_what_it_may_not_read_and_nobody_is_asked() {
  let some = "project: { read: ['**/*.md', '*.md', '*', '*/*', 'far/**'], write: ['**'] }";
  let all = [(some, "far"), (some, "out"), (EVERYTHING, "out")];
  for mode in ALL_MODES {
    for (uses, link) in all {
      let stage = Stage::with_an_agent_let_in(uses, mode).await;
      for name in ["", "/a.md", "/none.md", "/bytes.bin"] {
        let path = format!("{link}{name}");
        let (answer, aside) = stage.calls("search", json!({"path": path, "pattern": "one"})).await;
        assert_eq!(
          (answer.failed, aside.value, aside.why_not),
          (false, Some(json!([])), None),
          "{path}"
        );
        let (_, aside) = stage.calls("read_file", json!({"path": path})).await;
        assert_eq!(aside.why_not, Some(WhyNot::NotNamed(NotNamed::Read(path.clone()))));
        assert_eq!(stage.asked(), 0, "{mode:?} {uses} {path}");
      }
      let found = stage.gets("search", json!({"pattern": "one"})).await;
      assert_eq!(found, json!([{"path": "docs/a.md", "line": 1, "text": "one"}]));
    }
  }
}

#[tokio::test]
async fn script_is_told_when_something_is_too_much_for_it() {
  let stage = Stage::with(EVERYTHING, Mode::Write, true, |path| {
    fs::write(path("app/large.txt"), "x".repeat(5 << 20)).unwrap();
    fs::write(path("app/lines.txt"), "y\n".repeat(20_000)).unwrap();
    fs::write(path("app/wide.txt"), b"\xff\xfea\0").unwrap();
    fs::write(path("app/bytes.bin"), b"a\0b").unwrap();
  });
  for (tool, arguments, words) in [
    (
      "read_file",
      json!({"path": "large.txt"}),
      "a command can read 4 MB at most",
    ),
    ("search", json!({"pattern": "y"}), "More than 10000 lines match"),
    (
      "run_command",
      match cfg!(windows) {
        true => json!({"program": "cmd", "args": ["/c", "ping -n 20 127.0.0.1"], "timeout": 200}),
        false => json!({"program": "env", "args": ["-i", "sleep", "20"], "timeout": 200}),
      },
      "goes on in the background as task 1",
    ),
  ] {
    let (answer, aside) = stage.calls(tool, arguments).await;
    assert!(answer.failed && answer.text.contains(words), "{answer:?}");
    assert_eq!(aside.value, Some(Value::Null));
  }
  assert_eq!(stage.gets("read_file", json!({"path": "wide.txt"})).await, "a");
  let (answer, aside) = stage.calls("read_file", json!({"path": "bytes.bin"})).await;
  assert!(answer.failed && aside.value.is_none(), "{answer:?}");
}

#[tokio::test]
async fn script_that_an_agent_writes_asks_and_the_agent_is_told_how_one_is_made() {
  let project = Project::with_tools(vec![Arc::new(ReadFile), Arc::new(WriteFile), Arc::new(EditFile)]);
  let writes = async |path: &str, content: &str| {
    let arguments = json!({"path": path, "content": content});
    succeeds(project.call("write_file", arguments).await)
  };
  let unusable = "import { web } from 'app';\nexport default () => {};";
  let told = writes(".simpleharness/commands/tidy.js", unusable).await;
  let why = "`/tidy` cannot be used so far: it imports `web` from `app` in line 1";
  assert!(told.contains(why), "{told}");
  assert!(
    told.contains("export const manifest = { api: 1,") && told.len() < 4000,
    "{told}"
  );
  let told = succeeds(project.edit(".simpleharness/commands/tidy.js", "web", "args").await);
  assert!(
    told.ends_with("The user can start it with `/tidy` now, and is asked first."),
    "{told}"
  );
  let told = writes(".simpleharness/commands/lib.js", "export const a = 1;").await;
  assert!(told.contains("`/lib` is no command so far"), "{told}");
  for path in [
    ".simpleharness/commands/lib/deeper.js",
    ".simpleharness/notes.md",
    "commands/a.js",
    "a.js",
  ] {
    let told = writes(path, "export const a = 1;").await;
    assert!(told.ends_with("It has 1 line."), "{told}");
  }
}
