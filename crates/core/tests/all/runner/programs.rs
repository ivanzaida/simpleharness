use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(windows)]
use std::process::Stdio;
use std::time::{Duration, Instant};

use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Message, Now};
use simpleharness_link::later::{Every, First, When};
use simpleharness_link::local::{Local, Pipe, PipeError};
use simpleharness_link::messages::{Ask, Messages};
use simpleharness_link::runner::RunnerError;
#[cfg(windows)]
use simpleharness_link::settings::Notify;
use simpleharness_link::settings::{AgentKind, Change, NewAccount, Typed};
use simpleharness_link::turn::Ended;
use simpleharness_link::window::Link;
use tokio::time::sleep;
use url::Url;

use super::ends::A_MOMENT;
use super::screen::{Screen, soon, with};
use super::stage::Stage;
use super::{project, waits_for, writes};
use crate::support::model::{Model, Say};

pub const RUNNER: &str = env!("CARGO_BIN_EXE_simpleharness-runner");
/// Longer than a runner stays that has nothing to do.
const A_WHILE: Duration = Duration::from_secs(8);

struct Set {
  stage: Stage,
  model: Model,
  screen: Screen,
  account: String,
  project: String,
  beside: tempfile::TempDir,
}

impl Set {
  async fn up(script: impl IntoIterator<Item = Say>) -> Self {
    let (stage, model) = (Stage::new(), Model::start(script).await);
    let beside = tempfile::tempdir().unwrap();
    let screen = Screen::following(&stage.local(0)).await;
    let account = screen.add_account("Main", &model.url).await;
    let project = screen.add_project(&project(beside.path())).await;
    Self {
      stage,
      model,
      screen,
      account,
      project,
      beside,
    }
  }

  fn file(&self, name: &str) -> PathBuf {
    Path::new(&self.project).join(name)
  }
}

#[tokio::test]
async fn runner_shows_two_windows_the_same_and_ends_by_itself() {
  let script = [writes("notes.txt", "PIER-NINE"), Say::text("HARBOUR-WORDS")];
  let set = Set::up(script).await;
  let (stage, project, mut one) = (&set.stage, &set.project, set.screen);
  let mut other = Screen::following(&stage.local(0)).await;
  let account = NewAccount {
    name: "Second".into(),
    agent: AgentKind::Api {
      name: "Scripted".into(),
      address: Url::parse(&set.model.url).unwrap(),
      images: false,
    },
    key: Some(Typed::new("sk-SECRET-KEY")),
    model: Some("scripted".into()),
    effort: None,
  };
  let account = one.change(Change::AddAccount(account)).await.unwrap();
  let chat = one.begin(project, Some(Mode::Read)).await;
  one.open(chat).await;
  other
    .until(|other| other.chats.as_ref().unwrap().contains_key(&chat))
    .await;
  other.open(chat).await;
  one.say(chat, &account, "FERRY-QUESTION").await;
  let question = other.until_asked(chat).await;
  other.until(|other| other.now(chat) == Some(Now::Waiting)).await;
  other.allow(chat, question).await;
  for screen in [&mut one, &mut other] {
    screen.until_ended(chat, 1).await;
    screen.until(|screen| screen.now(chat) == Some(Now::Idle)).await;
    assert_eq!(screen.open[&chat].text(), "HARBOUR-WORDS");
  }
  assert_eq!(one.open[&chat].told(), other.open[&chat].told());
  // When it was last changed can come to one of them a moment later than to the other.
  let changed = |screen: &Screen| screen.shown(chat).chat.changed;
  while changed(&one) != changed(&other) {
    let newest = changed(&one).max(changed(&other));
    for screen in [&mut one, &mut other] {
      screen.until(|screen| changed(screen) >= newest).await;
    }
  }
  assert_eq!(one.chats, other.chats);
  let written = Path::new(project).join("notes.txt");
  assert_eq!(std::fs::read_to_string(written).unwrap(), "PIER-NINE");
  one.say(chat, &account, "FERRY-QUESTION").await;
  one.until_ended(chat, 2).await;
  one.refused(Ask::SignIn(account.clone())).await;
  one.refused(Ask::SignInToServer("HARBOUR-SERVER".into())).await;

  let started = stage.started();
  assert_eq!(started.len(), 1);
  drop((one, other));
  stage.ended(started[0]).await;
  let log = std::fs::read_to_string(stage.folder().join("runner.log")).unwrap();
  let lines: Vec<_> = log.lines().collect();
  assert!(lines[0].contains("the runner begins"), "{log}");
  assert!(lines.last().unwrap().contains("the runner ends"), "{log}");
  assert!(log.contains("SignInToServer"), "{log}");
  let port = Url::parse(&set.model.url).unwrap().port().unwrap().to_string();
  let folder = set.beside.path().file_name().unwrap().to_str().unwrap();
  for secret in [
    "SECRET",
    "FERRY",
    "HARBOUR",
    "PIER",
    "notes",
    "ferry-times",
    "Second",
    "script is over",
    "http",
    &port,
    folder,
    &account,
  ] {
    assert!(!log.contains(secret), "{secret} is in {log}");
  }
}

#[tokio::test]
async fn later_message_keeps_the_runner_which_says_why() {
  let set = Set::up([]).await;
  let (stage, one) = (&set.stage, set.screen);
  let chat = one.begin(&set.project, None).await;
  let plan = Ask::Plan {
    chat,
    message: Message {
      text: "FERRY-QUESTION".into(),
      images: Vec::new(),
      command: None,
      device: None,
    },
    with: with(&set.account),
    when: When {
      first: First::At("2026-12-10T09:00".into()),
      every: None,
    },
  };
  one.done(plan).await;
  drop(one);
  sleep(A_WHILE).await;
  let mut one = Screen::following(&stage.local(0)).await;
  let started = stage.started();
  assert_eq!(started.len(), 1, "it is still the same");
  one.open(chat).await;
  one.until(|one| !one.open[&chat].planned.is_empty()).await;
  let waiting = one.open[&chat].planned[0].number;
  assert!(one.ask(Ask::TakeOut { chat, waiting }).await.is_ok());
  drop(one);
  stage.ended(started[0]).await;
  let log = std::fs::read_to_string(stage.folder().join("runner.log")).unwrap();
  let why =
    "the runner stays without a window stays_for=messages are planned in 1 chats, the next one for 2026-12-10 09:00\n";
  assert_eq!(log.matches(why).count(), 1, "{log}");
  assert!(!log.contains("FERRY"), "{log}");
}

#[tokio::test]
async fn runner_ends_with_its_last_window_after_everything_was_stopped_whatever_is_planned() {
  let set = Set::up([]).await;
  let (stage, one) = (&set.stage, set.screen);
  let other = Screen::following(&stage.local(0)).await;
  let chat = one.begin(&set.project, None).await;
  let plan = || {
    let first = First::InMinutes(60);
    Ask::Plan {
      chat,
      message: Message {
        text: "Look".into(),
        images: Vec::new(),
        command: None,
        device: None,
      },
      with: with(&set.account),
      when: When {
        first,
        every: Some(Every::Day),
      },
    }
  };
  one.done(plan()).await;
  one.done(Ask::StopAll).await;
  drop(one);
  sleep(A_MOMENT).await;
  assert!(
    other.ask(Ask::Remembered).await.is_ok(),
    "it is there for the other one"
  );
  let started = stage.started();
  let left = Instant::now();
  drop(other);
  stage.ended(started[0]).await;
  assert!(left.elapsed() < A_WHILE);

  let mut one = Screen::following(&stage.local(0)).await;
  assert_eq!(stage.started().len(), 2);
  one.open(chat).await;
  one.until(|one| !one.open[&chat].planned.is_empty()).await;
  drop(one);
  sleep(A_WHILE).await;
  let one = Screen::following(&stage.local(0)).await;
  assert_eq!(stage.started().len(), 2, "it stays again for what is planned");
  one.done(Ask::StopAll).await;
}

#[tokio::test]
async fn runner_goes_on_while_nobody_looks() {
  let script = [
    waits_for("go", false),
    writes("notes.txt", "x"),
    Say::text("It is written."),
  ];
  let mut set = Set::up(script).await;
  let chat = set.screen.begin(&set.project, Some(Mode::Write)).await;
  set.screen.open(chat).await;
  set.screen.say(chat, &set.account, "go").await;
  let command = set.screen.until_asked(chat).await;
  let mode = Ask::Mode { chat, mode: Mode::Read };
  set.screen.done(mode).await;
  set.screen.allow(chat, command).await;
  set.screen.until(|screen| screen.open[&chat].asked().is_empty()).await;

  let known = set.screen.open[&chat].clone();
  let go = set.file("go");
  let runner = set.stage.local(0);
  drop(set.screen);
  std::fs::write(go, "").unwrap();
  let asked = async {
    while set.model.asked().len() < 2 {
      sleep(Duration::from_millis(20)).await;
    }
  };
  soon(asked).await;
  sleep(A_WHILE).await;

  let mut screen = Screen::following(&runner).await;
  assert_eq!(set.stage.started().len(), 1);
  assert_eq!(screen.now(chat), Some(Now::Waiting));
  screen.look_at(chat, known).await;
  let question = screen.until_asked(chat).await;
  assert_ne!(question, command);
  screen.allow(chat, question).await;
  screen.until_ended(chat, 1).await;
  assert_eq!(screen.open[&chat].ends(), [Ended::Done]);
  assert_eq!(screen.open[&chat].back, [0; 0]);

  let mut fresh = Screen::following(&runner).await;
  fresh.open(chat).await;
  fresh.until_ended(chat, 1).await;
  assert_eq!(fresh.open[&chat].told(), screen.open[&chat].told());
}

#[tokio::test]
async fn runner_that_was_killed_says_so_and_goes_on() {
  let script = [writes("notes.txt", "x"), Say::text("Once more."), Say::text("And on.")];
  let mut set = Set::up(script).await;
  let chat = set.screen.begin(&set.project, Some(Mode::Read)).await;
  set.screen.open(chat).await;
  set.screen.say(chat, &set.account, "go").await;
  set.screen.until_asked(chat).await;
  set.stage.kill(set.stage.started()[0]);
  let lost = set.screen.until_lost().await;
  assert!(matches!(lost, RunnerError::Lost { .. }), "{lost}");

  let mut screen = set.screen.back(&set.stage.local(0)).await;
  assert_eq!(set.stage.started().len(), 2);
  screen.until_ended(chat, 1).await;
  assert_eq!(screen.open[&chat].ends(), [Ended::Interrupted]);
  assert!(screen.open[&chat].asked().is_empty(), "nobody waits for it any more");
  assert_eq!(screen.now(chat), Some(Now::Idle));
  assert_eq!(screen.shown(chat).chat.mode, Mode::Read);

  let again = Ask::TryAgain {
    chat,
    with: with(&set.account),
  };
  screen.done(again).await;
  screen.until_ended(chat, 2).await;
  screen.say(chat, &set.account, "go on").await;
  screen.until_ended(chat, 3).await;
  assert_eq!(
    screen.open[&chat].ends(),
    [Ended::Interrupted, Ended::Done, Ended::Done]
  );
  assert_eq!(screen.open[&chat].text(), "Once more.And on.");
  let mut fresh = Screen::following(&set.stage.local(0)).await;
  fresh.open(chat).await;
  fresh.until_ended(chat, 3).await;
  assert_eq!(fresh.open[&chat].told(), screen.open[&chat].told());
}

#[tokio::test]
async fn runner_works_in_ten_chats_at_the_same_time() {
  // Each waits for its own answer before the model says a second thing to any of them.
  let calls = (0..10).map(|number| writes(&format!("{number}.txt"), "x"));
  let script: Vec<_> = calls.chain((0..10).map(|_| Say::text("Done."))).collect();
  let mut set = Set::up(script).await;
  let mut chats: Vec<ChatId> = Vec::new();
  for _ in 0..10 {
    let chat = set.screen.begin(&set.project, Some(Mode::Read)).await;
    set.screen.open(chat).await;
    chats.push(chat);
  }
  let says = chats.iter().map(|chat| set.screen.say(*chat, &set.account, "go"));
  futures_util::future::join_all(says).await;
  let all_wait = |screen: &Screen| chats.iter().all(|chat| screen.now(*chat) == Some(Now::Waiting));
  set.screen.until(all_wait).await;
  for chat in &chats {
    let question = set.screen.until_asked(*chat).await;
    set.screen.allow(*chat, question).await;
  }
  for chat in &chats {
    set.screen.until_ended(*chat, 1).await;
    assert_eq!(set.screen.open[chat].ends(), [Ended::Done]);
    assert_eq!(set.screen.open[chat].text(), "Done.");
  }
  let written = (0..10).filter(|number| set.file(&format!("{number}.txt")).exists());
  assert_eq!(written.count(), 10);
}

async fn claim(folder: &Path) -> Pipe {
  loop {
    match Pipe::claim(folder).await {
      Ok(pipe) => return pipe,
      Err(PipeError::Taken { .. }) => sleep(Duration::from_millis(50)).await,
      Err(error) => panic!("{error}"),
    }
  }
}

/// The real program works with the person's own keys, and touches none as long as nothing is set.
#[tokio::test]
async fn runner_program_begins_with_an_empty_folder_and_ends() {
  let beside = tempfile::tempdir().unwrap();
  let folder = beside.path().join("data");
  let screen = Screen::following(&Local::new(RUNNER, &folder)).await;
  let settings = screen.settings.as_ref().unwrap();
  assert!(settings.projects.is_empty() && settings.servers.is_empty());
  assert_eq!(screen.servers, Some(Vec::new()));
  assert_eq!(screen.chats, Some(Default::default()));
  drop(screen);
  let pipe = soon(claim(&folder)).await;
  assert!(folder.join("simpleharness.db").exists() && folder.join("runner.log").exists());

  let other = beside.path().join("other");
  let taken = soon(claim(&other)).await;
  let run = |arguments: Vec<PathBuf>| async move {
    let mut runner = Command::new(RUNNER);
    runner.args(arguments);
    soon(tokio::task::spawn_blocking(move || runner.output().unwrap()))
      .await
      .unwrap()
  };
  assert_eq!(run(vec![other.clone()]).await.status.code(), Some(0));
  assert!(!other.join("simpleharness.db").exists());
  drop((pipe, taken));

  let without = run(Vec::new()).await;
  assert_eq!(without.status.code(), Some(2));
  assert!(!without.stderr.is_empty());
}

/// Only a release has none of its own that its commands could share, so only there a missing flag would show.
#[cfg(windows)]
#[tokio::test]
async fn runner_program_opens_no_console_for_a_command() {
  const LOOK: &str = r#"$kernel = Add-Type -PassThru -Namespace Look -Name Kernel -MemberDefinition '[DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();'
"The window of the console is $($kernel::GetConsoleWindow())."
"#;
  let call = |shell: &str| {
    let command = "powershell -NoProfile -ExecutionPolicy Bypass -File look.ps1";
    Say::call("run_command", serde_json::json!({"command": command, "shell": shell}))
  };
  let shells = ["powershell", "bash"];
  let model = Model::start(shells.map(call).into_iter().chain([Say::text("Done.")])).await;
  let beside = tempfile::tempdir().unwrap();
  let (folder, home) = (beside.path().join("data"), beside.path().join("home"));
  std::fs::create_dir(&home).unwrap();
  let project = project(beside.path());
  std::fs::write(project.join("look.ps1"), LOOK).unwrap();

  let mut runner = Command::new(RUNNER)
    .arg(&folder)
    // Not the instructions and sign-ins of the person.
    .envs(["USERPROFILE", "APPDATA", "LOCALAPPDATA"].map(|name| (name, &home)))
    // `Add-Type` stops at a folder in it that is not there.
    .env_remove("LIB")
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
  // It has the pipe by then. A second one would have the folders of the person.
  soon(async {
    while !folder.join("runner.log").exists() {
      sleep(Duration::from_millis(20)).await;
    }
  })
  .await;
  let mut screen = Screen::following(&Local::new("no-second-runner", &folder)).await;
  screen.change(Change::Notify(Notify::Never)).await;
  let account = screen.add_account("Main", &model.url).await;
  let added = screen.add_project(&project).await;
  let chat = screen.begin(&added, Some(Mode::Read)).await;
  screen.open(chat).await;
  screen.say(chat, &account, "go").await;
  for _ in shells {
    let question = screen.until_asked(chat).await;
    screen.allow(chat, question).await;
    screen.until(|screen| screen.open[&chat].asked().is_empty()).await;
  }
  screen.until_ended(chat, 1).await;
  let told = format!("{:?}", screen.open[&chat].told());
  assert_eq!(told.matches("The window of the console is 0.").count(), 2, "{told}");
  drop(screen);
  let ended = tokio::task::spawn_blocking(move || runner.wait().unwrap());
  assert!(soon(ended).await.unwrap().success());
}

#[tokio::test]
async fn runner_program_says_why_it_cannot_begin() {
  let beside = tempfile::tempdir().unwrap();
  let folder = beside.path().join("data");
  std::fs::create_dir(&folder).unwrap();
  std::fs::write(folder.join("simpleharness.db"), "this is no database".repeat(100)).unwrap();
  let Err(error) = soon(Link::<Messages>::open(&Local::new(RUNNER, &folder))).await else {
    panic!("it works with that")
  };
  let RunnerError::NotStarted { why, .. } = &error else {
    panic!("{error}")
  };
  assert!(
    why.sentence.contains("simpleharness.db") && why.sentence.ends_with('.'),
    "{why}"
  );
  drop(soon(claim(&folder)).await);
  let log = std::fs::read_to_string(folder.join("runner.log")).unwrap();
  assert!(log.contains("the runner cannot work"), "{log}");
  let name = beside.path().file_name().unwrap().to_str().unwrap();
  assert!(!log.contains(name), "{log}");
}
