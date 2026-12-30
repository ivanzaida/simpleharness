use std::io::BufRead;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;
use serde_json::{Value, json};
use simpleharness_core::agent::{ChatApi, Codex, ToolAccess, Turn, start};
use simpleharness_core::process::leave_no_crash_report;
use simpleharness_core::secret::Secret;
use simpleharness_core::secrets::Secrets;
use simpleharness_core::tasks::{Task, TaskState, Tasks};
use simpleharness_core::tools::commands::shell::Shells;
use simpleharness_core::tools::commands::{ListTasks, RunCommand, SendToTask, StopTask, TaskOutput};
use simpleharness_core::tools::steered::{Steered, Steering};
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::{ToolAnswer, ToolDefinition, Toolbox};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

use crate::claude_code::{Held, tools_of};
use crate::codex::Fake;
use crate::server::Client;
use crate::support::door;
use crate::support::files::native;
use crate::support::model::{Model, Say};
#[cfg(target_os = "macos")]
use crate::support::passes_with;
use crate::support::program::{SLEEPS, USUAL_SHELL, USUAL_SHELL_SHOWN, here, is_running, waits_for};
use crate::support::project::{Project, call, refused, succeeds};
use crate::support::turn;

const LONG: Duration = Duration::from_secs(60);

struct Chat {
  project: Project,
  tasks: Tasks,
}

fn tools(tasks: &Tasks) -> Vec<Arc<dyn Tool>> {
  vec![
    Arc::new(RunCommand::new(tasks.clone(), Shells::find(), Secrets::default())),
    Arc::new(TaskOutput(tasks.clone())),
    Arc::new(SendToTask(tasks.clone())),
    Arc::new(ListTasks(tasks.clone())),
    Arc::new(StopTask(tasks.clone())),
  ]
}

impl Chat {
  fn new() -> Self {
    let tasks = Tasks::new();
    let project = Project::with_tools(tools(&tasks));
    Self { project, tasks }
  }

  fn that_hears(steers: &watch::Sender<Option<Steering>>) -> Self {
    let tasks = Tasks::new();
    let project = Project::that_hears(tools(&tasks), Steered::hearing(steers.subscribe()));
    Self { project, tasks }
  }

  fn inside(folder: &str) -> Self {
    let mut chat = Self::new();
    let log = chat.project.folder.path().join("inside.jsonl");
    std::fs::create_dir_all(chat.project.path(folder)).unwrap();
    chat.project.tools = door(&chat.project.path(folder), &log, tools(&chat.tasks));
    chat
  }

  async fn call(&self, tool: &str, arguments: Value) -> ToolAnswer {
    timeout(LONG, self.project.call(tool, arguments))
      .await
      .expect("an answer")
  }

  async fn usual(&self, command: &str) -> ToolAnswer {
    self.call("run_command", json!({"command": command})).await
  }

  async fn bash(&self, command: &str) -> ToolAnswer {
    self
      .call("run_command", json!({"command": command, "shell": "bash"}))
      .await
  }

  async fn whole(&self, task: u32) -> String {
    let (mut all, mut from) = (String::new(), 0);
    loop {
      let piece = timeout(LONG, self.tasks.output(task, from))
        .await
        .expect("a piece")
        .unwrap();
      assert_eq!(piece.from, from);
      assert!(piece.next <= piece.total);
      all.push_str(&piece.text);
      from = piece.next;
      if piece.over {
        return all;
      }
    }
  }

  async fn background(&self, command: &str, shell: &str) -> u32 {
    let run = json!({"command": command, "shell": shell, "run_in_background": true});
    let said = succeeds(self.call("run_command", run).await);
    let (_, number) = said.split_once("as task ").unwrap();
    number.split_once('.').unwrap().0.parse().unwrap()
  }

  async fn until(&self, task: u32, printed: &str) -> String {
    let mut all = String::new();
    while !all.contains(printed) {
      let read = json!({"task": task, "wait_for": "output"});
      let said = succeeds(self.call("task_output", read).await);
      assert!(said.contains("is running"), "{all}{said}");
      all.push_str(said.split_once("\n\n").map_or("", |(_, printed)| printed));
    }
    all
  }

  async fn settled(&self, task: u32, state: impl Fn(&TaskState) -> bool) -> Task {
    let mut list = self.tasks.watch();
    let find = |list: &Vec<Task>| {
      list
        .iter()
        .find(|known| known.id == task && state(&known.state))
        .cloned()
    };
    let list = timeout(LONG, list.wait_for(|list| find(list).is_some())).await;
    find(&list.expect("it to happen").unwrap()).unwrap()
  }
}

#[track_caller]
fn printed(answer: ToolAnswer, code: i32) -> String {
  assert_eq!(answer.failed, code != 0, "{}", answer.text);
  let start = format!("Exit code {code} after ");
  let text = answer
    .text
    .strip_prefix(&start)
    .unwrap_or_else(|| panic!("{}", answer.text));
  match text.split_once("\n\n") {
    Some((_, printed)) => printed.replace("\r\n", "\n").trim_end().to_owned(),
    None => {
      assert!(text.ends_with(" s. It printed nothing."), "{text}");
      String::new()
    }
  }
}

async fn ends(process: &str) {
  let deadline = Instant::now() + LONG;
  while is_running(process) {
    assert!(Instant::now() < deadline, "{process} is still running");
    sleep(Duration::from_millis(20)).await;
  }
}

const START_ANOTHER: &str = if cfg!(windows) {
  "$p = Start-Process powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 300' -PassThru -NoNewWindow; \
   \"pid $($p.Id).\""
} else {
  "sleep 300 & echo \"pid $!.\""
};

fn number_in(text: &str) -> String {
  text.split_once("pid ").unwrap().1.split_once('.').unwrap().0.to_owned()
}

#[cfg(windows)]
#[tokio::test]
async fn commands_in_powershell_give_output_and_exit_code() {
  let chat = Chat::new();
  let both = "'one'; [Console]::Error.WriteLine('two'); cmd /c 'echo three& echo four 1>&2'; 'five'";
  assert_eq!(printed(chat.usual(both).await, 0), "one\ntwo\nthree\nfour \nfive");
  assert_eq!(printed(chat.usual("$null").await, 0), "");
  assert_eq!(printed(chat.usual("cmd /c exit 3").await, 3), "");
  assert_eq!(printed(chat.usual("cmd /c exit 4 # a comment").await, 4), "");
  assert_eq!(printed(chat.usual("cmd /c exit 5 `").await, 5), "");
  assert_eq!(
    printed(chat.usual("cmd /c 'echo a& exit 6' | Select-Object -Last 1").await, 6),
    "a"
  );
  assert_eq!(
    printed(
      chat
        .usual("cmd /c exit 7; Get-Item none -ErrorAction Ignore; exit 0")
        .await,
      0
    ),
    ""
  );

  let failed = printed(chat.usual("Get-Item none").await, 1);
  assert!(failed.starts_with("Get-Item : "), "{failed}");
  assert!(failed.contains("+ Get-Item none\n"), "{failed}");
  assert!(
    !failed.contains("OutputEncoding") && !failed.contains("LASTEXITCODE"),
    "{failed}"
  );
  let syntax = printed(chat.usual("dir && dir").await, 1);
  assert!(syntax.contains("&&"), "{syntax}");
  let quotes = r#"Write-Output "a ""b"" 'c' \" 'C:\dir\' '"x"' "$(1 + 1)""#;
  assert_eq!(
    printed(chat.usual(quotes).await, 0),
    "a \"b\" 'c' \\\nC:\\dir\\\n\"x\"\n2"
  );
}

/// It goes on for ever if nobody ends it. The first of its lines is empty.
#[cfg(windows)]
const ENDLESS: &str = "ping -t 127.0.0.1";
#[cfg(windows)]
const WARNS_AND_IS_ENDLESS: &str = "cmd /c 'echo a warning 1>&2& for /l %i in (0,0,1) do @rem' 2>&1";

#[cfg(windows)]
#[tokio::test]
async fn commands_in_powershell_may_cut_what_a_program_prints() {
  let chat = Chat::new();
  let cut = format!("{ENDLESS} | Select-Object -First 2");
  let stopped_by_a_warning = format!(
    "$ErrorActionPreference = 'Stop'; try {{ {WARNS_AND_IS_ENDLESS} | Tee-Object build.log }} catch {{ \"caught $_\" }}"
  );
  let forms = [
    "$? ; $LASTEXITCODE".to_owned(),
    format!("$said = {cut}; $?; $LASTEXITCODE; $said.Count"),
    format!("{ENDLESS} | select -first 1; $?; $LASTEXITCODE"),
    format!("{ENDLESS} 2>&1 | Select-Object -Index 1 | Out-Null; $?; $LASTEXITCODE"),
    format!("try {{ throw 'x' }} catch {{ {cut} | Out-Null; $?; $LASTEXITCODE }}"),
    format!("function f {{ {ENDLESS} }}; f | select -first 2 | Out-Null; $?; $LASTEXITCODE"),
    format!("function f {{ {ENDLESS} | where {{ $_ }} }}; f | select -first 2 | Out-Null; $?; $LASTEXITCODE"),
    "cmd /c 'set SIMPLEHARNESS_EXIT' 2>$null; $LASTEXITCODE".to_owned(),
    cut.clone(),
  ];
  let said = printed(chat.usual(&forms.join("\n")).await, 0);
  let (states, last) = said.rsplit_once("\n\n").unwrap();
  assert_eq!(
    states.lines().collect::<Vec<_>>(),
    [
      "True", "0", "True", "0", "2", "", "True", "0", "True", "0", "True", "0", "True", "0", "True", "0", "1"
    ]
  );
  assert!(last.contains("127.0.0.1"), "{said}");

  for (command, code) in [
    (format!("{cut}; exit $LASTEXITCODE"), 0),
    (format!("{cut}; cmd /c 'exit -1'"), -1),
    (format!("{cut}; cmd /c 'exit 3'"), 3),
    (format!("{cut}; Get-Item none"), 1),
    (format!("{cut}; Get-Item none -ErrorAction Ignore"), 1),
    ("cmd /c 'exit -1'".to_owned(), -1),
    ("cmd /c 'echo a& exit -1' | Select-Object -First 2".to_owned(), -1),
    ("cmd /c 'exit -1'; 1..3 | Select-Object -First 1".to_owned(), -1),
    ("try { throw 'x' } catch { cmd /c 'exit -1' }".to_owned(), -1),
    (
      format!("try {{ {ENDLESS} | ForEach-Object {{ throw 'x' }} }} catch {{ }}"),
      -1,
    ),
    (stopped_by_a_warning.clone(), -1),
    (format!("{stopped_by_a_warning}; if ($LASTEXITCODE) {{ exit 9 }}"), 9),
    (
      format!("function f {{ {stopped_by_a_warning} }}; f | select -first 1"),
      -1,
    ),
  ] {
    let answer = chat.usual(&command).await;
    let start = format!("Exit code {code} after ");
    assert!(answer.text.starts_with(&start), "{command}: {}", answer.text);
    assert_eq!(answer.failed, code != 0, "{command}");
  }

  for (command, code) in [(&*cut, 0), ("cmd /c 'exit -1'", -1)] {
    let task = chat.background(command, "powershell").await;
    let over = chat.settled(task, TaskState::is_over).await;
    let is_right = matches!(over.state, TaskState::Ended { code: ended, .. } if ended == code);
    assert!(is_right, "{command}: {over:?}");
  }
}

/// PowerShell holds a table back until it has seen more of it.
#[cfg(windows)]
#[tokio::test]
async fn commands_in_powershell_print_all_of_a_table() {
  let chat = Chat::new();
  let table = "[pscustomobject]@{name = 'first'; size = 1}";
  // PowerShell repeats the command when it says where an error is, so only the row itself counts.
  let has_row = |said: &str| said.lines().any(|line| line.split_whitespace().eq(["first", "1"]));
  for (after, code, more) in [
    ("", 0, ""),
    ("; 'and more'", 0, "and more"),
    ("; cmd /c exit 3", 3, ""),
    ("; Get-Item none", 1, "Get-Item : "),
    (" # and a comment", 0, ""),
  ] {
    let said = printed(chat.usual(&format!("{table}{after}")).await, code);
    assert!(has_row(&said) && said.contains(more), "{after}: {said}");
  }
  // When the command itself ends the shell, PowerShell throws away what it has held back.
  for (end, code) in [
    ("exit 3", 3),
    ("throw 'by hand'", 1),
    ("Get-Item none -ErrorAction Stop", 1),
  ] {
    let said = printed(chat.usual(&format!("{table}; 'and more'; {end}")).await, code);
    assert!(!has_row(&said), "{end}: {said}");
    let shown = format!("{table} | Out-Host; 'and more'; {end}");
    let said = printed(chat.usual(&shown).await, code);
    assert!(has_row(&said) && said.contains("and more"), "{end}: {said}");
  }
  let here = printed(chat.usual("pwd").await, 0);
  assert!(here.contains("\\app"), "{here}");
}

/// PowerShell 5.1 takes what a program writes to a stderr that is redirected for a failure of the command.
#[cfg(windows)]
#[tokio::test]
async fn commands_in_powershell_may_redirect_errors() {
  let chat = Chat::new();
  let program = |code: i32| format!("cmd /c 'echo out& echo warning 1>&2& exit {code}'");
  for redirected in [
    "2>&1",
    "2>&1 | Out-String",
    "2>&1 | Select-Object -Last 5",
    "2>$null",
    "*> file.txt",
  ] {
    for code in [0, 3] {
      let answer = chat.usual(&format!("{} {redirected}", program(code))).await;
      let start = format!("Exit code {code} after ");
      assert!(answer.text.starts_with(&start), "{redirected}: {}", answer.text);
      assert_eq!(answer.failed, code != 0, "{redirected}");
    }
    let after = format!("{} {redirected}; Get-Item none", program(0));
    let failed = printed(chat.usual(&after).await, 1);
    assert!(failed.contains("Get-Item : "), "{redirected}: {failed}");
  }
  // The exit code 0 of the program before is not that of the command.
  printed(chat.usual("cmd /c exit 0; Get-Item none").await, 1);
  printed(chat.usual("no-such-program 2>&1").await, 1);
  let strict = "Set-StrictMode -Version Latest; 'x'";
  assert_eq!(printed(chat.usual(strict).await, 0), "x");
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_in_zsh_give_output_and_exit_code() {
  let chat = Chat::new();
  assert_eq!(
    printed(chat.usual("echo one; echo two >&2 && echo three # a comment").await, 0),
    "one\ntwo\nthree"
  );
  assert_eq!(printed(chat.usual("exit 3").await, 3), "");
  assert_eq!(printed(chat.usual("-x").await, 127), "zsh:1: command not found: -x");
  let failed = printed(chat.usual("true\nno-such-program").await, 127);
  assert_eq!(failed, "zsh:2: command not found: no-such-program");
  let quotes = r#"printf '%s\n' "a \"b\" 'c'" 'C:\dir\' '*' "$((1 + 1))"; cat <<'END'
"in" \"here\"
END"#;
  let read = printed(chat.usual(quotes).await, 0);
  assert_eq!(read, "a \"b\" 'c'\nC:\\dir\\\n*\n2\n\"in\" \\\"here\\\"");
  // As in the other shells, where zsh by itself would run nothing.
  let as_it_is = "echo --include=*.none HEAD^ ===";
  assert_eq!(printed(chat.usual(as_it_is).await, 0), "--include=*.none HEAD^ ===");
}

/// They can have the shell ask something, or give a command another meaning.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_in_zsh_do_not_read_the_settings_of_the_person() {
  const HOME: &str = "SIMPLEHARNESS_HOME_WITH_SETTINGS";
  if std::env::var_os(HOME).is_none() {
    let home = tempfile::tempdir().unwrap();
    for file in [".zshenv", ".zshrc", ".zprofile"] {
      std::fs::write(home.path().join(file), "echo from the settings").unwrap();
    }
    let test = "commands::commands_in_zsh_do_not_read_the_settings_of_the_person";
    return passes_with(test, HOME, home.path().to_str().unwrap()).await;
  }
  let chat = Chat::new();
  let run = "ZDOTDIR=$SIMPLEHARNESS_HOME_WITH_SETTINGS zsh -c 'echo a'; echo b";
  assert_eq!(printed(chat.usual(run).await, 0), "from the settings\na\nb");
}

#[tokio::test]
async fn commands_in_git_bash_give_output_and_exit_code() {
  let chat = Chat::new();
  assert_eq!(
    printed(chat.bash("echo one; echo two >&2 && echo three").await, 0),
    "one\ntwo\nthree"
  );
  assert_eq!(printed(chat.bash("exit 3").await, 3), "");
  let quotes = r#"printf '%s\n' "a \"b\" 'c'" 'C:\dir\' "\\\\x" '*' '$HOME' "$((1 + 1))"; cat <<'END'
"in" \"here\"
END"#;
  let read = printed(chat.bash(quotes).await, 0);
  assert_eq!(read, "a \"b\" 'c'\nC:\\dir\\\n\\\\x\n*\n$HOME\n2\n\"in\" \\\"here\\\"");
  let failed = printed(chat.bash("true\nno-such-program").await, 127);
  assert!(
    failed.contains(here(
      "line 2: no-such-program: command not found",
      "line 1: no-such-program: command not found"
    )),
    "{failed}"
  );
  assert_eq!(printed(chat.bash("env | grep -c ^SIMPLEHARNESS_COMMAND").await, 1), "0");
  // Not the `bash.exe` of Windows, which starts Linux.
  let system = if cfg!(windows) { "_NT" } else { "Darwin" };
  assert!(printed(chat.bash("uname -s").await, 0).contains(system));
}

#[tokio::test]
async fn commands_speak_utf8_in_both_shells() {
  let chat = Chat::new();
  let said = "äöüß € 😀";
  let powershell =
    format!("'{said}'; cmd /c echo {said}; '{said}' | findstr /R .; [Console]::Error.WriteLine('{said}')");
  let others = format!("echo {said}; echo {said} | cat; echo {said} >&2");
  let zsh = format!("{others}; echo '{said}' | sed 's/€/€/'");
  let usual = here(&powershell, &zsh);
  assert_eq!(printed(chat.usual(usual).await, 0), [said; 4].join("\n"));
  // `cmd` writes in the encoding of the console.
  let bash = format!("{others}; {} echo {said}", here("cmd //c", ""));
  assert_eq!(printed(chat.bash(&bash).await, 0), [said; 4].join("\n"));
  let letters = here("'äö€'.Length", "x='äö€'; echo ${#x}");
  assert_eq!(printed(chat.usual(letters).await, 0), "3");
}

#[tokio::test]
async fn commands_run_where_they_are_told() {
  let chat = Chat::new();
  let run = json!({"command": here("(Get-Location).Path", "pwd"), "workdir": "src", "description": "Says where it is"});
  let folder = printed(chat.call("run_command", run).await, 0);
  assert!(
    folder.ends_with(&native("/app/src")) && !folder.starts_with(r"\\?\"),
    "{folder}"
  );
  assert!(printed(chat.bash("pwd").await, 0).ends_with("/app"));
  let nowhere = json!({"command": "dir", "workdir": "none"});
  refused(chat.call("run_command", nowhere).await, "There is no folder `none`");
  let deep = ["deep"; 60].join("/");
  std::fs::create_dir_all(chat.project.path(&deep)).unwrap();
  for shell in [USUAL_SHELL, "bash"] {
    let run = json!({"command": "echo here", "workdir": deep, "shell": shell});
    let said = chat.call("run_command", run).await;
    match cfg!(windows) {
      true => refused(said, "has more than 258 characters"),
      false => assert_eq!(printed(said, 0), "here"),
    }
  }

  refused(chat.usual(" \n").await, "`command` is empty");
  refused(
    chat
      .usual(&"x".repeat(if cfg!(windows) { 32_001 } else { 250_001 }))
      .await,
    "Write it into a file with `write_file`",
  );
  let long = "x".repeat(31_000);
  let long = here(&format!("'{long}'.Length"), &format!("x='{long}'; echo ${{#x}}")).to_owned();
  assert_eq!(printed(chat.usual(&long).await, 0), "31000");
  let long = format!("x='{}'; echo ${{#x}}", "\\\"ä".repeat(7_000));
  assert_eq!(printed(chat.bash(&long).await, 0), "21000");
  refused(
    chat.call("run_command", json!({"command": "dir", "cwd": "src"})).await,
    "unknown field `cwd`",
  );
}

/// PowerShell 5.1 takes the folder that it is started in for a pattern, and `[slug]` is how Next.js names a folder.
#[tokio::test]
async fn commands_run_in_folders_with_brackets() {
  for (folder, fits) in [("blog/[slug]", Some("blog/s")), ("[client] shop", None)] {
    for is_the_project in [false, true] {
      let chat = if is_the_project {
        Chat::inside(folder)
      } else {
        Chat::new()
      };
      for made in [Some(folder), fits].into_iter().flatten() {
        std::fs::create_dir_all(chat.project.path(made)).unwrap();
      }
      let page = chat.project.path(folder).join("page.txt");
      std::fs::write(&page, "the page").unwrap();
      let command = here(
        "(Get-Location).Path; cmd /c cd; Get-Content page.txt; 'made here' > made.txt",
        "pwd; sh -c pwd; cat page.txt; echo; echo made here > made.txt",
      );
      let mut run = json!({"command": command});
      if !is_the_project {
        run["workdir"] = folder.into();
      }
      let said = printed(chat.call("run_command", run).await, 0);
      let lines: Vec<_> = said.lines().collect();
      let [shell, program, "the page"] = lines[..] else {
        panic!("{folder}: {said}");
      };
      let end = native(&format!("/app/{folder}"));
      assert!(shell.ends_with(&end), "{said}");
      assert_eq!(program, shell);
      assert!(page.with_file_name("made.txt").is_file(), "{folder}");
    }
  }
}

#[test]
fn commands_are_offered_with_the_shells_that_are_there() {
  let offered = |shells| {
    RunCommand::new(Tasks::new(), shells, Secrets::default())
      .definition()
      .parameters["properties"]["shell"]
      .clone()
  };
  let mut shells = Shells::find();
  assert_eq!(offered(shells.clone())["enum"], json!([USUAL_SHELL, "bash"]));
  shells.bash = None;
  let offered = offered(shells);
  assert_eq!(offered["enum"], json!([USUAL_SHELL]));
  assert!(!offered["description"].as_str().unwrap().contains("Bash"));
}

fn asks_for_words(tools: &[ToolDefinition]) {
  let run = tools.iter().find(|tool| tool.name == "run_command").unwrap();
  let asked = run.parameters["properties"]["description"]["description"]
    .as_str()
    .unwrap();
  for part in [
    "five to ten words",
    "language that the user writes in",
    "does not read commands",
    "Runs a command",
  ] {
    assert!(asked.contains(part), "{part}: {asked}");
  }
  assert_eq!(run.parameters["required"], json!(["command"]));
}

#[tokio::test]
async fn commands_ask_claude_code_for_words_that_a_person_reads() {
  let (chat, held) = (Chat::new(), Held::new());
  let turn = Turn {
    tools: Arc::new(chat.project.tools),
    ..turn("Run it.", chat.project.folder.path())
  };
  let mut events = start(Arc::new(held.agent()), turn, CancellationToken::new());
  let (_, client) = held.given().await;
  asks_for_words(&tools_of(&client).await);
  held.goes_on();
  while timeout(LONG, events.recv()).await.unwrap().is_some() {}
}

#[tokio::test]
async fn commands_ask_codex_for_words_that_a_person_reads() {
  let (chat, fake) = (Chat::new(), Fake::new());
  fake.script(&waits_for("done"), 0);
  let agent = Codex::new(Some(fake.folder.path().into()), fake.folder.path()).with_path(fake.folder.path());
  let turn = Turn {
    tools: Arc::new(chat.project.tools),
    ..turn("Run it.", chat.project.folder.path())
  };
  let mut events = start(Arc::new(agent), turn, CancellationToken::new());
  let environment = fake.file("environment.txt");
  let told = async {
    loop {
      match std::fs::read_to_string(&environment) {
        Ok(told) if told.ends_with('\n') => return told,
        _ => sleep(Duration::from_millis(20)).await,
      }
    }
  };
  let environment = timeout(LONG, told).await.unwrap();
  let token = environment[1..].split(']').next().unwrap();
  let arguments = fake.arguments().unwrap();
  let url = &arguments[arguments.find("http://127.0.0.1:").unwrap()..];
  let access = ToolAccess {
    url: url[..url.find("/mcp").unwrap() + "/mcp".len()].into(),
    token: Secret::new(token),
  };
  asks_for_words(&tools_of(&Client::connect(&access, "2025-11-25").await).await);
  fake.put("done", "");
  while timeout(LONG, events.recv()).await.unwrap().is_some() {}
}

#[tokio::test]
async fn commands_ask_a_chat_api_for_words_that_a_person_reads() {
  let chat = Chat::new();
  let model = Model::start([Say::text("Done.")]).await;
  let turn = Turn {
    tools: Arc::new(chat.project.tools),
    model: Some("some-model".into()),
    ..turn("Run it.", chat.project.folder.path())
  };
  let api = ChatApi::new("DeepSeek", &model.url, Secret::new("made-up"));
  let mut events = start(Arc::new(api), turn, CancellationToken::new());
  while timeout(LONG, events.recv()).await.unwrap().is_some() {}
  let asked = model.asked();
  let tools = asked[0].body["tools"].as_array().unwrap().iter();
  let tools = tools.map(|tool| ToolDefinition {
    name: tool["function"]["name"].as_str().unwrap().into(),
    description: tool["function"]["description"].as_str().unwrap().into(),
    parameters: tool["function"]["parameters"].clone(),
  });
  asks_for_words(&tools.collect::<Vec<_>>());
}

#[cfg(windows)]
#[tokio::test]
async fn commands_need_git_bash_for_bash() {
  let shells = Shells {
    bash: None,
    ..Shells::find()
  };
  let project = Project::with_tools(vec![Arc::new(RunCommand::new(
    Tasks::new(),
    shells,
    Secrets::default(),
  ))]);
  let run = project.call("run_command", json!({"command": "ls", "shell": "bash"}));
  refused(
    run.await,
    "Git Bash is not installed on this PC. Write the command for PowerShell.",
  );
}

#[tokio::test]
async fn commands_that_ask_do_not_hang() {
  let chat = Chat::new();
  if cfg!(windows) {
    let read = printed(chat.usual("Read-Host 'Your name'").await, 1);
    assert!(read.contains("Read-Host"), "{read}");
    let input = printed(chat.usual("cmd /c 'set /p x=name?'; cmd /c pause; 'on'").await, 0);
    assert!(input.contains("name?") && input.ends_with("on"), "{input}");
  } else {
    let input = printed(chat.usual("read 'x?name? '; vared -p more? x; echo on").await, 0);
    assert!(input.ends_with("on"), "{input}");
  }
  assert_eq!(printed(chat.bash("read name; echo \"[$name]\"").await, 0), "[]");

  // The person's own settings may sign with a key that asks.
  let git = "export LC_ALL=C.UTF-8 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_AUTHOR_NAME=a \
             GIT_AUTHOR_EMAIL=a@a GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@a";
  let commit = format!("{git}; git init -q; echo a > a; git add a; git commit");
  let commit = printed(chat.bash(&commit).await, 1);
  assert!(
    commit.contains("Aborting commit due to empty commit message"),
    "{commit}"
  );
  let log = printed(
    chat
      .bash(&format!("{git}; git commit -qm one; git --paginate log --oneline"))
      .await,
    0,
  );
  assert!(log.ends_with(" one"), "{log}");
  let rebase = format!(
    "{git}; echo b > a; git commit -qam two; git -c sequence.editor='touch opened; false' rebase -i HEAD~1; echo $?"
  );
  let rebase = printed(chat.bash(&rebase).await, 0);
  assert!(rebase.ends_with("\n0") || rebase == "0", "{rebase}");
  assert!(!chat.project.path("opened").exists());
  let password = "printf 'protocol=https\\nhost=example.invalid\\n\\n' | git -c credential.helper= credential fill";
  let password = printed(chat.bash(&format!("{git}; {password}")).await, 128);
  assert!(password.contains("terminal prompts disabled"), "{password}");

  // `ssh` asks at the console, which nobody sees.
  let keygen = Path::new(here(
    r"C:\Windows\System32\OpenSSH\ssh-keygen.exe",
    "/usr/bin/ssh-keygen",
  ));
  if keygen.is_file() && std::env::var_os("SSH_ASKPASS").is_none() {
    let make = format!(
      "{1} '{0}' -q -t ed25519 -N secret -f key; {1} '{0}' -y -f key",
      keygen.display(),
      here("&", "")
    );
    let answer = chat.usual(&make).await;
    assert!(
      answer.failed && answer.text.contains("incorrect passphrase"),
      "{}",
      answer.text
    );
  }
}

#[tokio::test]
async fn commands_that_take_long_go_on_in_the_background() {
  let chat = Chat::new();
  let slow = "echo one; until [ -e go ]; do sleep 0.1; done; echo two; exit 3";
  let run = chat.call(
    "run_command",
    json!({"command": slow, "shell": "bash", "timeout": 6000}),
  );
  let said = succeeds(run.await);
  assert!(said.starts_with("It is still running after "), "{said}");
  assert!(
    said.contains("in the background as task 1.") && said.ends_with("\n\none\r\n") || said.ends_with("\n\none\n"),
    "{said}"
  );

  let read = |arguments| chat.call("task_output", arguments);
  let nothing = succeeds(read(json!({"task": 1, "wait_for": "output", "timeout": 100})).await);
  assert!(nothing.starts_with("Task 1 is running, for ") && nothing.ends_with(" so far. It has printed nothing new."));
  let typed = chat.call("send_to_task", json!({"task": 1, "text": "x"})).await;
  refused(typed, "was not started with `run_in_background`");

  let end = read(json!({"task": 1, "wait_for": "end"}));
  let go = async {
    sleep(Duration::from_millis(300)).await;
    std::fs::write(chat.project.path("go"), "").unwrap();
  };
  let (end, ()) = tokio::join!(end, go);
  let end = succeeds(end);
  assert!(
    end.starts_with("Task 1 ended with exit code 3 after ") && end.ends_with("\n\ntwo\n"),
    "{end}"
  );
  let after = succeeds(read(json!({"task": 1, "wait_for": "output"})).await);
  assert!(after.ends_with("It has printed nothing new."), "{after}");
  refused(
    chat.call("send_to_task", json!({"task": 1, "text": "x"})).await,
    "can be typed into it any more",
  );

  let other = chat
    .project
    .tools
    .call("another", call("task_output", json!({"task": 1})))
    .await;
  assert!(succeeds(other).ends_with("\n\none\ntwo\n"));

  for wait_for in [json!(null), json!("output"), json!("end")] {
    let again = read(json!({"task": 1, "from_start": true, "wait_for": wait_for}));
    assert!(succeeds(again.await).ends_with("\n\none\ntwo\n"));
  }
  let on = succeeds(read(json!({"task": 1})).await);
  assert!(on.ends_with("It has printed nothing new."), "{on}");
}

#[tokio::test]
async fn commands_and_whoever_waits_for_one_are_let_go_together_when_the_person_steers() {
  let steers = watch::Sender::new(None);
  let chat = Chat::that_hears(&steers);
  let server = chat.background("echo ready; sleep 300", "bash").await;
  chat.until(server, "ready").await;
  let slow = "echo one | tee printed.txt; until [ -e go ]; do sleep 0.1; done; echo two | tee -a printed.txt; exit 3";
  let begins = async {
    let task = chat.settled(2, |_| true).await;
    let mut printed = String::new();
    while !printed.contains("one") {
      printed += &chat.tasks.output(task.id, printed.len() as u64).await.unwrap().text;
    }
    steers.send_replace(Some(Steering::of(1)));
    Instant::now()
  };
  let (ran, output, end, since) = tokio::join!(
    chat.bash(slow),
    chat.call("task_output", json!({"task": server, "wait_for": "output"})),
    chat.call("task_output", json!({"task": server, "wait_for": "end"})),
    begins,
  );
  assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
  let ran = succeeds(ran);
  assert!(ran.starts_with("It is still running after "), "{ran}");
  assert!(ran.contains(" goes on in the background as task 2."), "{ran}");
  assert!(
    ran.contains("the user has written to you") && ran.contains("do not start it again"),
    "{ran}"
  );
  assert_eq!(ran.split_once("\n\n").unwrap().1.trim_end(), "one");
  for waited in [output, end] {
    let said = succeeds(waited);
    assert!(said.starts_with("Task 1 is running, for "), "{said}");
    assert!(
      said.contains("You were let go before that because the user has written to you"),
      "{said}"
    );
  }
  assert!(chat.settled(2, |state| !state.is_over()).await.background);

  // The message still waits, and what is over soon is worth that much.
  assert_eq!(printed(chat.bash("echo quick").await, 0), "quick");
  std::fs::write(chat.project.path("go"), "").unwrap();
  let over = chat.settled(2, TaskState::is_over).await;
  assert!(matches!(over.state, TaskState::Ended { code: 3, .. }), "{over:?}");
  assert_eq!(chat.whole(2).await.replace("\r\n", "\n"), "one\ntwo\n");
  assert_eq!(chat.project.on_disk("printed.txt"), "one\ntwo\n");
}

#[tokio::test]
async fn commands_that_leave_something_running_are_waited_for() {
  let chat = Chat::new();
  let leaves = "until [ -e go ]; do sleep 0.1; done; sleep 300 & exit 4";
  let (first, second) = (
    chat.background(leaves, "bash").await,
    chat.background(leaves, "bash").await,
  );
  let wait = |task: u32, wait_for: &str| {
    chat.call(
      "task_output",
      json!({"task": task, "wait_for": wait_for, "timeout": 600_000}),
    )
  };
  let go = async {
    sleep(Duration::from_millis(300)).await;
    std::fs::write(chat.project.path("go"), "").unwrap();
  };
  let (end, output, ()) = tokio::join!(wait(first, "end"), wait(second, "output"), go);
  for said in [end, output] {
    let said = succeeds(said);
    assert!(
      said.contains("ended with exit code 4, and something that it started is still running"),
      "{said}"
    );
  }

  let stop = async {
    sleep(Duration::from_millis(300)).await;
    chat.tasks.stop(first).await.unwrap();
  };
  let (end, ()) = tokio::join!(wait(first, "end"), stop);
  assert!(succeeds(end).starts_with("Task 1 was stopped after "));
}

#[tokio::test]
async fn commands_that_ended_before_are_not_waited_for() {
  let chat = Chat::new();
  let look = async |task: u32, more: Value| {
    let mut read = json!({"task": task, "timeout": 600_000});
    read.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    succeeds(chat.call("task_output", read).await)
  };
  let ended = "ended with exit code 4, and something that it started is still running";
  let is_left = |state: &TaskState| matches!(state, TaskState::LeftRunning { .. });
  let waits = async |task: u32, wait_for: &str| {
    let started = Instant::now();
    let said = look(task, json!({"wait_for": wait_for, "timeout": 300})).await;
    assert!(said.contains(ended) && said.ends_with("nothing new."), "{said}");
    assert!(
      started.elapsed() >= Duration::from_millis(300),
      "{:?}",
      started.elapsed()
    );
  };

  let never_asked = chat.background("sleep 300 & exit 4", "bash").await;
  chat.settled(never_asked, is_left).await;
  let said = look(never_asked, json!({"wait_for": "end"})).await;
  assert!(said.contains(ended), "{said}");
  waits(never_asked, "end").await;
  waits(never_asked, "output").await;
  let said = look(never_asked, json!({"wait_for": "end", "from_start": true})).await;
  assert!(said.contains(ended), "{said}");

  for (wait_for, go) in [("end", "go1"), ("output", "go2")] {
    let leaves = format!("echo one; until [ -e {go} ]; do sleep 0.1; done; sleep 300 & exit 4");
    let task = chat.background(&leaves, "bash").await;
    chat.until(task, "one").await;
    let early = look(task, json!({"wait_for": wait_for, "timeout": 100})).await;
    assert!(early.contains("is running"), "{early}");
    std::fs::write(chat.project.path(go), "").unwrap();
    chat.settled(task, is_left).await;
    let said = look(task, json!({"wait_for": wait_for})).await;
    assert!(said.contains(ended) && said.ends_with("nothing new."), "{said}");
  }

  let said = chat.bash("sleep 300 & exit 4").await;
  refused(said, "Something that the command started is still running");
  waits(4, "end").await;
}

#[tokio::test]
async fn commands_in_the_background_are_listed_and_stopped() {
  let chat = Chat::new();
  assert!(succeeds(chat.call("list_tasks", json!({})).await).contains("no background tasks"));
  refused(
    chat.call("stop_task", json!({"task": 1})).await,
    "no background task 1. None runs",
  );
  chat.usual("echo x").await;
  refused(
    chat.call("task_output", json!({"task": 1})).await,
    "no background task 1.",
  );

  let server = json!({
    "command": format!("{START_ANOTHER}\n{SLEEPS}"),
    "description": "Starts the server",
    "run_in_background": true,
    "workdir": "src",
  });
  let started = Instant::now();
  assert!(succeeds(chat.call("run_command", server).await).starts_with("It runs in the background, as task 2."));
  assert!(started.elapsed() < Duration::from_secs(10));
  let another = number_in(&chat.until(2, "pid ").await);
  assert!(is_running(&another));
  refused(
    chat.call("stop_task", json!({"task": 7})).await,
    "no background task 7. Those that run are 2.",
  );

  let listed = succeeds(chat.call("list_tasks", json!({})).await);
  assert!(
    listed.starts_with("- Task 2 is running, for ") && !listed.contains("Task 1"),
    "{listed}"
  );
  assert!(
    listed.contains(&format!("` ... (Starts the server). {USUAL_SHELL_SHOWN} in `"))
      && listed.contains(&native("/app/src`, started by tester."))
  );

  let stopped = succeeds(chat.call("stop_task", json!({"task": 2})).await);
  assert!(stopped.starts_with("Task 2 was stopped after "), "{stopped}");
  ends(&another).await;
  let again = succeeds(chat.call("stop_task", json!({"task": 2})).await);
  assert!(again.starts_with("Nothing to do: task 2 was stopped"), "{again}");
  assert!(succeeds(chat.call("list_tasks", json!({})).await).starts_with("- Task 2 was stopped after "));
}

#[tokio::test]
async fn commands_leave_what_they_started_in_the_background() {
  let chat = Chat::new();
  let said = succeeds(chat.usual(&format!("{START_ANOTHER}; echo done")).await);
  assert!(
    said.starts_with("Exit code 0 after ") && said.contains(" s. Something that the command started is still running"),
    "{said}"
  );
  assert!(
    said.contains("in the background as task 1.") && said.contains("done"),
    "{said}"
  );
  let another = number_in(&said);
  assert!(is_running(&another));
  assert!(matches!(
    chat.tasks.get(1).unwrap().state,
    TaskState::LeftRunning { code: 0, .. }
  ));
  let listed = succeeds(chat.call("list_tasks", json!({})).await);
  assert!(
    listed.contains("ended with exit code 0, and something that it started is still running"),
    "{listed}"
  );
  assert!(matches!(
    chat.tasks.stop(1).await.unwrap().state,
    TaskState::Stopped { .. }
  ));
  ends(&another).await;

  let said = chat
    .bash("(until [ -e go ]; do sleep 0.1; done; echo later) & exit 9")
    .await;
  assert!(said.text.starts_with("Exit code 9 after "), "{}", said.text);
  refused(said, "Something that the command started is still running");
  std::fs::write(chat.project.path("go"), "").unwrap();
  let over = chat.settled(2, TaskState::is_over).await;
  assert!(matches!(over.state, TaskState::Ended { code: 9, .. }) && over.background);
  assert!(succeeds(chat.call("task_output", json!({"task": 2})).await).ends_with("\n\nlater\n"));
}

#[tokio::test]
async fn commands_in_front_end_with_the_turn() {
  let chat = Chat::new();
  let server = chat
    .background(&format!("{START_ANOTHER}; {SLEEPS}"), USUAL_SHELL)
    .await;
  let server = number_in(&chat.until(server, "pid ").await);

  let command = format!("{START_ANOTHER}; {SLEEPS}");
  let front = chat.usual(&command);
  let mut printed = String::new();
  tokio::select! {
    said = front => panic!("{}", said.text),
    () = async {
      while !printed.contains('.') {
        let known = chat.settled(2, |state| *state == TaskState::Running).await;
        assert!(!known.background);
        let piece = chat.tasks.output(2, printed.len() as u64).await.unwrap();
        printed.push_str(&piece.text);
      }
    } => {}
  }
  let another = number_in(&printed);
  ends(&another).await;
  assert!(matches!(
    chat.settled(2, TaskState::is_over).await.state,
    TaskState::Stopped { .. }
  ));
  assert!(is_running(&server));
  assert!(
    chat
      .project
      .log()
      .iter()
      .any(|record| record.answer.contains("stopped before it was over"))
  );

  let Chat { project, tasks } = chat;
  let follower = tasks.watch();
  drop((project, tasks));
  ends(&server).await;
  drop(follower);
}

#[tokio::test]
async fn commands_in_front_can_be_stopped_by_the_person() {
  let chat = Chat::new();
  let stop = async {
    chat.settled(1, |state| *state == TaskState::Running).await;
    timeout(LONG, chat.tasks.stop(1)).await.unwrap().unwrap()
  };
  let (said, stopped) = tokio::join!(chat.bash("echo one; sleep 300"), stop);
  assert!(matches!(stopped.state, TaskState::Stopped { .. }) && !stopped.background);
  refused(said, "The user stopped it after ");
  assert!(chat.tasks.stop(7).await.is_err());
}

#[tokio::test]
async fn commands_can_be_typed_into() {
  let chat = Chat::new();
  let said = "äöüß € 😀";
  let ask = here(
    "$a = Read-Host 'first'; $b = Read-Host 'second'; \"[$a][$b]\"; cmd /v:on /c 'set /p x=third& echo [!x!]'",
    "read 'a?first'; read 'b?second'; echo \"[$a][$b]\"; sh -c 'read x; echo \"[$x]\"'",
  );
  let task = chat.background(ask, USUAL_SHELL).await;
  let send = |task: u32, text: &str, enter: bool| {
    let send = json!({"task": task, "text": text, "enter": enter});
    async { succeeds(chat.call("send_to_task", send).await) }
  };
  assert_eq!(
    send(task, said, true).await,
    "Task 1 got it. `task_output` reads what it answers."
  );
  send(task, "half", false).await;
  send(task, " and half", true).await;
  chat.until(task, &format!("[{said}][half and half]")).await;
  send(task, said, true).await;
  let end = chat.call("task_output", json!({"task": task, "wait_for": "end"})).await;
  assert!(succeeds(end).contains(&format!("[{said}]")));

  let task = chat
    .background(
      "while read line; do echo \"[$line]\"; [ \"$line\" = end ] && exit 5; done",
      "bash",
    )
    .await;
  send(task, said, true).await;
  chat.until(task, &format!("[{said}]")).await;
  send(task, "", true).await;
  refused(
    chat
      .call("send_to_task", json!({"task": task, "text": "", "enter": false}))
      .await,
    "nothing to type",
  );
  send(task, "end", true).await;
  let end = succeeds(chat.call("task_output", json!({"task": task, "wait_for": "end"})).await);
  assert!(end.contains("exit code 5") && end.ends_with("[]\n[end]\n"), "{end}");

  let deaf = chat.background(SLEEPS, USUAL_SHELL).await;
  let text = "x".repeat(200_000);
  let typed = (0..20).map(|_| chat.call("send_to_task", json!({"task": deaf, "text": text})));
  let (refused, waiting): (Vec<_>, Vec<_>) = join_all(typed).await.into_iter().partition(|said| said.failed);
  assert!((1..=4).contains(&refused.len()), "{}", refused.len());
  assert!(
    refused
      .iter()
      .all(|said| said.text.contains("Nothing was typed into task 3"))
  );
  assert!(waiting.iter().all(|said| said.text.contains("has not read it so far")));
}

#[tokio::test]
async fn commands_get_an_end_of_their_input() {
  let chat = Chat::new();
  let send = async |arguments: Value| chat.call("send_to_task", arguments).await;
  let end = async |task: u32| {
    let read = json!({"task": task, "wait_for": "end"});
    succeeds(chat.call("task_output", read).await)
  };

  let task = chat.background("sort; echo done", "bash").await;
  succeeds(send(json!({"task": task, "text": "two"})).await);
  let closed = succeeds(send(json!({"task": task, "text": "one", "close_input": true})).await);
  assert!(closed.contains("Its input is closed now."), "{closed}");
  let sorted = end(task).await;
  assert!(
    sorted.contains("exit code 0") && sorted.ends_with("\n\none\ntwo\ndone\n"),
    "{sorted}"
  );

  let numbers = here("cmd /c 'findstr /N .*'; 'done'", "grep -n '.*'; echo done");
  let task = chat.background(numbers, USUAL_SHELL).await;
  succeeds(send(json!({"task": task, "text": "one"})).await);
  succeeds(send(json!({"task": task, "close_input": true})).await);
  let found = end(task).await.replace("\r\n", "\n");
  assert!(found.ends_with("\n\n1:one\ndone\n"), "{found}");

  let task = chat.background("cat; echo read; sleep 300", "bash").await;
  refused(send(json!({"task": task})).await, "nothing to type");
  succeeds(send(json!({"task": task, "close_input": true})).await);
  chat.until(task, "read").await;
  refused(send(json!({"task": task, "text": "x"})).await, "its input is closed");
}

#[tokio::test]
async fn commands_print_more_than_a_model_reads() {
  let chat = Chat::new();
  let many = "for ((n = 1; n <= 200000; n++)); do echo \"zeile $n ä\"; done";
  let answer = chat.bash(many).await;
  assert!(answer.text.len() < 40_000, "{} bytes", answer.text.len());
  let told = printed(answer, 0);
  assert!(told.starts_with("zeile 1 ä\nzeile 2 ä\n") && told.ends_with("\nzeile 200000 ä"));
  assert!(told.contains("MB are left out here. If you need them, let the command print less"));
  let whole: String = (1..=200_000).map(|number| format!("zeile {number} ä\n")).collect();
  assert_eq!(chat.whole(1).await, whole);

  let task = chat
    .background("for ((n = 1; n <= 30000; n++)); do echo \"zeile $n ä\"; done", "bash")
    .await;
  let follow = async |mut from: u64, pause: Duration| {
    let mut text = String::new();
    loop {
      let piece = chat.tasks.output(task, from).await.unwrap();
      text.push_str(&piece.text);
      from = piece.next;
      if piece.over {
        break text;
      }
      sleep(pause).await;
    }
  };
  let (all, rest) = tokio::join!(follow(0, Duration::from_millis(30)), follow(11, Duration::ZERO));
  let whole: String = (1..=30_000).map(|number| format!("zeile {number} ä\n")).collect();
  assert!(all == whole && rest == whole[11..]);
  assert!(chat.tasks.output(99, 0).await.is_none());
}

#[tokio::test]
async fn commands_are_told_without_colours_and_shown_with_them() {
  let chat = Chat::new();
  let colours = r"printf '\033[1;31mred\033[0m\r\n10%%\r100%%\n'";
  assert_eq!(printed(chat.bash(colours).await, 0), "red\n100%");
  assert_eq!(chat.whole(1).await, "\u{1b}[1;31mred\u{1b}[0m\r\n10%\r100%\n");
}

#[tokio::test]
#[ignore = "crashes on purpose"]
async fn commands_helper_that_crashes() {
  if std::env::var_os("CRASH_ON_PURPOSE").is_none() {
    return;
  }
  let chat = Chat::new();
  let task = chat
    .background(&format!("{START_ANOTHER}; {SLEEPS}"), USUAL_SHELL)
    .await;
  let running = number_in(&chat.until(task, "pid ").await);
  let left = number_in(&succeeds(chat.usual(START_ANOTHER).await));
  println!("\nprocesses {running} {left}");
  leave_no_crash_report();
  std::process::abort();
}

#[tokio::test]
async fn commands_end_with_us_when_we_crash() {
  let mut helper = Command::new(std::env::current_exe().unwrap())
    .args([
      "--exact",
      "commands::commands_helper_that_crashes",
      "--ignored",
      "--nocapture",
    ])
    .env("CRASH_ON_PURPOSE", "1")
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .spawn()
    .unwrap();
  let said = std::io::BufReader::new(helper.stdout.take().unwrap());
  let running = said
    .lines()
    .map_while(Result::ok)
    .find_map(|line| Some(line.strip_prefix("processes ")?.to_owned()));
  assert!(!helper.wait().unwrap().success());
  let running = running.expect("what the helper left running");
  for process in running.split(' ') {
    ends(process).await;
  }
}
