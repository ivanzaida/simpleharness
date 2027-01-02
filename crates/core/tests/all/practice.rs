use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use serde_json::Value;
use simpleharness_link::agent::{AccountUsage, Amount, Credits, Unsaid};
use simpleharness_link::approval::{Decision, Mode, Need, Offer, Part};
use simpleharness_link::chat::{
  ChatId, Compacted, Entry, Goes, Message, Now, Question, Reply as Answer, SuggestionStage, What,
};
use simpleharness_link::commands::{Command as Slash, Whose};
use simpleharness_link::goal::{By, Check, Checked, Goal, OfGoal, State, Why};
use simpleharness_link::helper::{OfHelper, WorktreeOfChat};
use simpleharness_link::later::Every;
use simpleharness_link::local::Local;
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply, Until};
use simpleharness_link::pages::{Does, PageNow, Said, Shot};
use simpleharness_link::project::FolderKind;
use simpleharness_link::question::{Choice, Picked, PlanReply, ProposedPlan};
use simpleharness_link::runner::RunnerError;
use simpleharness_link::scripts::{Allows, FaultKind, NotNamed, ScriptEnded, ScriptNews};
use simpleharness_link::server::{Server, ServerPlace, ServerState};
use simpleharness_link::settings::{AgentKind, Change, NewAccount, NewSecret, ServerForm, Settings, Typed, deepseek};
use simpleharness_link::task::TaskState;
use simpleharness_link::turn::{
  Ended, Failure, FailureKind, Helped, HelperNews, Image, Step, SumsUp, ToolAnswer, ToolCall,
};
use simpleharness_link::window::Link;
use simpleharness_link::woken::{Held, OfTask};
use simpleharness_link::worktree::Stand;
use tempfile::TempDir;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use crate::sign_in::browse;
use crate::support::files::quiet;
use crate::support::program::here;
use crate::support::repository::{commit, git};

mod phone;
#[cfg(windows)]
mod programs;

// It belongs to the tests of the runner, which keep it for themselves.
#[path = "runner/screen.rs"]
#[allow(dead_code, clippy::duplicate_mod)]
mod screen;

use screen::{Opened, Screen, is_a_sentence, soon, with};

const PRACTICE: &str = env!("CARGO_BIN_EXE_simpleharness-practice");
const WORDS: [&str; 65] = [
  "terminal",
  "tally",
  "read",
  "edit",
  "cleanup",
  "commit",
  "project",
  "worktree",
  "worktrees",
  "command",
  "long",
  "secret",
  "failing",
  "background",
  "wait",
  "tests",
  "serve",
  "weeks",
  "outside",
  "question",
  "questions",
  "plan",
  "steps",
  "propose",
  "delegate",
  "pair",
  "helpers",
  "crowd",
  "tell",
  "ask",
  "ask-later",
  "doubt",
  "chats",
  "write",
  "talk",
  "hold",
  "release",
  "suggest",
  "work-review",
  "astra",
  "review",
  "later",
  "lookup",
  "reread",
  "page",
  "browser",
  "link",
  "pane",
  "computer",
  "programs",
  "search",
  "server",
  "broken",
  "limit",
  "silent",
  "think",
  "ponder",
  "slow",
  "next",
  "full",
  "fill",
  "much",
  "reach",
  "onward",
  "stuck",
];

struct Practice {
  folder: TempDir,
  runner: Option<Child>,
  environment: Vec<(&'static str, String)>,
}

impl Practice {
  async fn new() -> Self {
    let mut practice = Self {
      folder: tempfile::tempdir().unwrap(),
      runner: None,
      environment: Vec::new(),
    };
    practice.start().await;
    practice
  }

  fn data(&self) -> PathBuf {
    self.folder.path().join("data")
  }

  fn own(&self, name: &str) -> PathBuf {
    self.data().join("practice").join(name)
  }

  async fn start(&mut self) {
    let log = self.data().join("runner.log");
    let _ = fs::remove_file(&log);
    let mut runner = quiet(&mut Command::new(PRACTICE))
      .arg(self.data())
      .envs(self.environment.iter().map(|(name, value)| (name, value)))
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .spawn()
      .unwrap();
    // It writes that once nobody else can be the runner. A window that comes earlier would start another one.
    let begins = async {
      while !fs::read_to_string(&log).is_ok_and(|log| log.contains("the runner begins")) {
        assert_eq!(runner.try_wait().unwrap(), None, "it has ended");
        sleep(Duration::from_millis(20)).await;
      }
    };
    soon(begins).await;
    self.runner = Some(runner);
  }

  fn kill(&mut self) {
    if let Some(mut runner) = self.runner.take() {
      let _ = runner.kill();
      runner.wait().unwrap();
    }
  }

  fn local(&self) -> Local {
    Local::new(PRACTICE, self.data())
  }

  async fn window(&self) -> Screen {
    Screen::following(&self.local()).await
  }

  async fn chat(&self, mode: Option<Mode>) -> Chatting {
    let sample = self.folder.path().join("ferry-times");
    let beside = tempfile::tempdir().unwrap();
    assert!(run(&[&"--project", &sample, &beside.path()]).await.status.success());
    let mut screen = self.window().await;
    let project = screen.add_project(&sample).await;
    let chat = screen.begin(&project, mode).await;
    screen.open(chat).await;
    let work = account(screen.settings.as_ref().unwrap(), "Claude Code", "Work");
    Chatting {
      screen,
      chat,
      project: project.into(),
      account: work,
      turns: 0,
    }
  }
}

impl Drop for Practice {
  fn drop(&mut self) {
    self.kill();
  }
}

async fn run(arguments: &[&dyn AsRef<std::ffi::OsStr>]) -> Output {
  let mut program = Command::new(PRACTICE);
  quiet(&mut program).args(arguments);
  soon(spawn_blocking(move || program.output().unwrap())).await.unwrap()
}

fn account(settings: &Settings, agent: &str, name: &str) -> String {
  let mut accounts = settings.accounts.iter();
  let account = accounts.find(|account| account.agent.name() == agent && account.name == name);
  account
    .unwrap_or_else(|| panic!("no {agent}, {name} in {settings:?}"))
    .id
    .clone()
}

struct Chatting {
  screen: Screen,
  chat: ChatId,
  project: PathBuf,
  account: String,
  turns: usize,
}

impl Chatting {
  fn open(&self) -> &Opened {
    &self.screen.open[&self.chat]
  }

  fn turn_to(&mut self, agent: &str, name: &str) {
    self.account = account(self.screen.settings.as_ref().unwrap(), agent, name);
  }

  async fn say(&mut self, text: &str) {
    self.screen.say(self.chat, &self.account, text).await;
    self.turns += 1;
  }

  async fn pick(&self, command: Slash, text: &str) {
    let say = Ask::Say {
      thinking_since: None,
      chat: self.chat,
      message: Message {
        text: text.into(),
        images: Vec::new(),
        command: Some(command),
        device: None,
      },
      with: with(&self.account),
      place: None,
    };
    self.screen.done(say).await;
  }

  async fn compact(&mut self, text: &str) -> Compacted {
    let chat = self.chat;
    let all = |screen: &Screen| -> Vec<Compacted> {
      let entries = screen.open[&chat].entries.iter();
      let compacted = entries.filter_map(|entry| match &entry.what {
        What::Compacted(compacted) => Some(compacted.clone()),
        _ => None,
      });
      compacted.collect()
    };
    let before = all(&self.screen).len();
    self.pick(Slash::Compact, text).await;
    self.screen.until(|screen| all(screen).len() > before).await;
    all(&self.screen).pop().unwrap()
  }

  async fn plan_shown(&mut self) -> u64 {
    let chat = self.chat;
    let shown = |screen: &Screen| match screen.open[&chat].entries.last() {
      Some(Entry {
        number,
        what: What::Asked {
          question: Question::Plan(_),
          ..
        },
        ..
      }) => Some(*number),
      _ => None,
    };
    self.screen.until(|screen| shown(screen).is_some()).await;
    shown(&self.screen).unwrap()
  }

  async fn say_and_allow(&mut self, text: &str) -> Vec<Need> {
    self.say(text).await;
    self.allow_all().await
  }

  async fn allow_all(&mut self) -> Vec<Need> {
    let (chat, turns) = (self.chat, self.turns);
    let mut needs = Vec::new();
    loop {
      let waits = |screen: &Screen| {
        let open = &screen.open[&chat];
        open.ends().len() >= turns || !open.asked().is_empty()
      };
      self.screen.until(waits).await;
      let Some(&question) = self.open().asked().first() else {
        return needs;
      };
      let (_, asked, _) = self.approval(question);
      needs.extend(asked);
      self.screen.allow(chat, question).await;
      self
        .screen
        .until(|screen| !screen.open[&chat].asked().contains(&question))
        .await;
    }
  }

  fn approval(&self, number: u64) -> (String, Vec<Need>, Vec<Offer>) {
    let entry = self.open().entries.iter().find(|entry| entry.number == number).unwrap();
    let What::Asked {
      who,
      question: Question::Approval(approval),
    } = &entry.what
    else {
      panic!("{entry:?}")
    };
    let who = match &who.helper_of {
      Some(other) => format!("{}, for {other}", who.agent),
      None => who.agent.clone(),
    };
    (who, approval.needs.clone(), approval.offers.clone())
  }

  async fn answer(&self, question: u64, reply: Answer) {
    let chat = self.chat;
    self.screen.done(Ask::Answer { chat, question, reply }).await;
  }

  async fn deny(&self, question: u64) {
    self
      .answer(question, Answer::Decision(Decision::Deny { why: None }))
      .await;
  }

  async fn end(&mut self) -> Ended {
    self.screen.until_ended(self.chat, self.turns).await;
    self.open().ends().pop().unwrap()
  }

  async fn failure(&mut self) -> Failure {
    match self.end().await {
      Ended::Failed(failure) => failure,
      other => panic!("{other:?}"),
    }
  }

  async fn try_again(&mut self) {
    let with = with(&self.account);
    self.screen.done(Ask::TryAgain { chat: self.chat, with }).await;
    self.turns += 1;
  }

  fn since(&self) -> Vec<What> {
    let entries = &self.open().entries;
    let begun = entries.iter().rposition(|entry| matches!(entry.what, What::Begun(_)));
    let since = entries.iter().skip(begun.map_or(0, |begun| begun + 1));
    since.map(|entry| entry.what.clone()).collect()
  }

  fn text(&self) -> String {
    let pieces = self.since().into_iter().filter_map(|what| match what {
      What::Step(Step::Text(piece)) => Some(piece),
      _ => None,
    });
    pieces.collect()
  }

  fn calls(&self) -> Vec<(ToolCall, ToolAnswer)> {
    let mut calls: Vec<(ToolCall, Option<ToolAnswer>)> = Vec::new();
    for what in self.since() {
      match what {
        What::Step(Step::ToolCall(call)) => calls.push((call, None)),
        What::Step(Step::ToolResult { id, answer }) => {
          let call = calls.iter_mut().rfind(|(call, _)| call.id == id).unwrap();
          assert!(call.1.replace(answer).is_none(), "two answers for {id}");
        }
        _ => {}
      }
    }
    let answered = calls.into_iter().map(|(call, answer)| (call, answer.unwrap()));
    answered.collect()
  }

  fn tools(&self) -> Vec<String> {
    self.calls().into_iter().map(|(call, _)| call.tool).collect()
  }

  fn answer_of(&self, tool: &str) -> ToolAnswer {
    let calls = self.calls();
    let call = calls.iter().find(|(call, _)| call.tool == tool);
    call.unwrap_or_else(|| panic!("no {tool} in {calls:?}")).1.clone()
  }

  fn read(&self, file: &str) -> String {
    fs::read_to_string(self.project.join(file)).unwrap()
  }
}

fn asks(screen: &Screen, ask: Ask) -> AbortOnDropHandle<Result<Reply, Refusal>> {
  let link = screen.link.clone();
  AbortOnDropHandle::new(tokio::spawn(async move { soon(link.ask(ask)).await.unwrap() }))
}

async fn sign_in(screen: &mut Screen, ask: Ask) -> (Url, AbortOnDropHandle<Result<Reply, Refusal>>) {
  let shown = screen.pages.len();
  let done = asks(screen, ask);
  screen.until(|screen| screen.pages.len() > shown).await;
  let page = screen.pages[shown].clone();
  assert_eq!(page.host_str(), Some("127.0.0.1"), "{page}");
  (page, done)
}

fn state(screen: &Screen, server: &str) -> Option<ServerState> {
  let servers = screen.servers.as_ref()?;
  let server = servers.iter().find(|status| status.name == server)?;
  Some(server.state.clone())
}

async fn models(screen: &Screen, account: &str) -> Vec<String> {
  match screen.ask(Ask::Models(account.into())).await {
    Ok(Reply::Models(models)) => models.into_iter().map(|model| model.id).collect(),
    other => panic!("{other:?}"),
  }
}

async fn plan_of(screen: &Screen, account: &str) -> Option<String> {
  screen.standing(account).await.unwrap().plan
}

#[tokio::test]
async fn practice_begins_with_the_accounts_and_servers_of_the_drawings() {
  let practice = Practice::new().await;
  let mut screen = practice.window().await;
  let settings = screen.settings.clone().unwrap();
  assert!(settings.projects.is_empty());
  let accounts = settings.accounts.iter();
  let accounts: Vec<_> = accounts.map(|account| (account.agent.name(), &*account.name)).collect();
  let expected = [
    ("Claude Code", "Personal"),
    ("Codex", "Work"),
    ("Claude Code", "Work"),
    ("Claude Code", "Northwind client"),
    ("DeepSeek", "Main"),
    ("OpenRouter", "Main"),
  ];
  assert_eq!(accounts, expected);
  let id = |agent, name| account(&settings, agent, name);
  assert_eq!(settings.general.start_with, Some(id("Claude Code", "Work")));
  assert_eq!(settings.general.mode, Mode::Write);
  assert_eq!(
    plan_of(&screen, &id("Claude Code", "Personal")).await.as_deref(),
    Some("Max")
  );
  assert_eq!(
    plan_of(&screen, &id("Claude Code", "Work")).await.as_deref(),
    Some("Team")
  );
  assert_eq!(plan_of(&screen, &id("DeepSeek", "Main")).await, None);
  assert_eq!(plan_of(&screen, &id("OpenRouter", "Main")).await, None);
  let refusal = async |account: String| screen.standing(&account).await.unwrap_err();
  let signed_out = refusal(id("Claude Code", "Northwind client")).await;
  assert_eq!(signed_out.kind, FailureKind::SignedOut);
  assert_eq!(refusal(id("Codex", "Work")).await.kind, FailureKind::NotInstalled);
  for account in settings
    .accounts
    .iter()
    .filter(|account| account.name != "Northwind client")
  {
    if account.agent.name() == "Codex" {
      continue;
    }
    let models = models(&screen, &account.id).await;
    assert!(models.contains(account.model.as_ref().unwrap()), "{account:?}");
    let different: BTreeSet<_> = models.iter().collect();
    assert_eq!(different.len(), models.len());
    assert_eq!(
      models.len() > 300,
      account.agent.name() == "OpenRouter",
      "{}",
      models.len()
    );
  }
  fs::write(practice.own("codex"), "").unwrap();
  assert_eq!(plan_of(&screen, &id("Codex", "Work")).await.as_deref(), Some("Plus"));

  let known = |screen: &Screen| {
    let states = ["GitHub", "Postgres", "Figma"].map(|name| state(screen, name));
    states.iter().flatten().all(|state| *state != ServerState::Connecting)
  };
  screen.until(known).await;
  let Some(ServerState::Ready { tools, left_out }) = state(&screen, "GitHub") else {
    panic!("{:?}", screen.servers)
  };
  assert_eq!((tools.len(), left_out), (18, Vec::new()));
  let Some(ServerState::Failed { why, output, .. }) = state(&screen, "Postgres") else {
    panic!("{:?}", screen.servers)
  };
  assert!(
    why.sentence.contains("exit code 1") && output.contains("connection refused"),
    "{why} {output}"
  );
  assert_eq!(state(&screen, "Figma"), Some(ServerState::NeedsSignIn));
}

#[tokio::test]
async fn practice_says_how_much_is_used_as_in_the_drawings() {
  let practice = Practice::new().await;
  fs::write(practice.own("codex"), "").unwrap();
  let mut screen = practice.window().await;
  let add = |agent: AgentKind, name: &str, key: Option<&str>| {
    let account = NewAccount {
      name: name.into(),
      agent,
      key: key.map(Typed::new),
      model: None,
      effort: None,
    };
    screen.change(Change::AddAccount(account))
  };
  add(deepseek(), "Team", Some("a wrong key")).await;
  let ollama = AgentKind::Api {
    name: "Ollama in the studio".into(),
    address: Url::parse("http://192.168.1.20:11434/v1").unwrap(),
    images: false,
  };
  add(ollama, "Main", None).await;
  screen
    .until(|screen| screen.settings.as_ref().unwrap().accounts.len() == 8)
    .await;
  let settings = screen.settings.clone().unwrap();
  for account in &settings.accounts {
    let account = account.id.clone();
    screen.done(Ask::Usage { account, again: false }).await;
  }
  let is_over = |usage: &AccountUsage| !usage.is_asked;
  screen
    .until(|screen| {
      let usage = screen.usage.as_ref().unwrap();
      usage.len() == 8 && usage.iter().all(is_over)
    })
    .await;

  let usage = screen.usage.unwrap();
  let of = |agent, name| {
    let id = account(&settings, agent, name);
    usage.iter().find(|usage| usage.account == id).unwrap()
  };
  let now = Timestamp::now().as_millisecond() as u64;
  let limits = |agent, name| {
    let quota = &of(agent, name).said.as_ref().unwrap().quota;
    let limits = quota.limits.iter().map(|limit| {
      assert!(limit.resets.unwrap() > now, "{limit:?}");
      (limit.length_in_minutes.unwrap(), limit.model.as_deref(), limit.percent)
    });
    limits.collect::<Vec<_>>()
  };
  let week = 7 * 24 * 60;
  assert_eq!(limits("Claude Code", "Personal"), [(300, None, 100), (week, None, 62)]);
  assert_eq!(
    limits("Claude Code", "Work"),
    [(300, None, 46), (week, None, 71), (week, Some("Fable"), 12)]
  );
  assert_eq!(limits("Codex", "Work"), [(week, None, 61)]);
  let quota = |agent, name| &of(agent, name).said.as_ref().unwrap().quota;
  let extra = quota("Claude Code", "Work").extra.as_ref().unwrap();
  assert_eq!((extra.spent, extra.of), (Amount(3_200_000), Some(Amount(20_000_000))));
  assert_eq!(quota("Codex", "Work").credits, Some(Credits::Left(Amount(587_000_000))));
  let deepseek = &quota("DeepSeek", "Main").money[0];
  assert_eq!(deepseek.left, Amount(8_420_000));
  assert_eq!(deepseek.paid_in.unwrap().0 + deepseek.given.unwrap().0, deepseek.left.0);
  assert_eq!(quota("OpenRouter", "Main").money[0].left, Amount(14_200_000));

  for (agent, name, kind) in [
    ("Claude Code", "Northwind client", FailureKind::SignedOut),
    ("DeepSeek", "Team", FailureKind::KeyRefused),
  ] {
    let Some(Unsaid::Failed(failure)) = &of(agent, name).unsaid else {
      panic!("{name}")
    };
    assert_eq!(failure.kind, kind);
  }
  assert_eq!(of("Ollama in the studio", "Main").unsaid, Some(Unsaid::Never));
}

#[tokio::test]
async fn practice_logs_nothing_of_an_agent_that_is_not_installed_or_signed_out() {
  let practice = Practice::new().await;
  let screen = practice.window().await;
  let settings = screen.settings.as_ref().unwrap();
  for (agent, name, kind) in [
    ("Codex", "Work", FailureKind::NotInstalled),
    ("Claude Code", "Northwind client", FailureKind::SignedOut),
  ] {
    let id = account(settings, agent, name);
    assert_eq!(screen.standing(&id).await.unwrap_err().kind, kind);
    assert_eq!(screen.refused(Ask::Models(id)).await.kind, kind);
  }
  let by_key = account(settings, "DeepSeek", "Main");
  assert_eq!(screen.refused(Ask::SignIn(by_key)).await.kind, FailureKind::Other);
  let log = fs::read_to_string(practice.data().join("runner.log")).unwrap();
  let refused: Vec<_> = log.lines().filter(|line| line.contains("was refused")).collect();
  assert!(refused.len() == 1 && refused[0].contains("ask=SignIn"), "{log}");
}

#[tokio::test]
async fn practice_signs_in_when_its_page_is_opened() {
  let practice = Practice::new().await;
  let mut screen = practice.window().await;
  let northwind = account(screen.settings.as_ref().unwrap(), "Claude Code", "Northwind client");
  let third = NewAccount {
    name: "Third".into(),
    agent: AgentKind::ClaudeCode { own_folder: true },
    key: None,
    model: None,
    effort: None,
  };
  let third = screen.change(Change::AddAccount(third)).await.unwrap();
  assert_eq!(screen.standing(&third).await.unwrap_err().kind, FailureKind::SignedOut);

  let (page, done) = sign_in(&mut screen, Ask::SignIn(northwind.clone())).await;
  browse(Url::parse(&format!("{page}&refuse")).unwrap()).await;
  is_a_sentence(&done.await.unwrap().unwrap_err());
  assert_eq!(
    screen.standing(&northwind).await.unwrap_err().kind,
    FailureKind::SignedOut
  );
  let (page, done) = sign_in(&mut screen, Ask::SignIn(northwind.clone())).await;
  let (status, shown) = browse(page).await;
  assert!(status == 200 && shown.contains("signed in"), "{status} {shown}");
  assert_eq!(done.await.unwrap(), Ok(Reply::Done));
  assert_eq!(plan_of(&screen, &northwind).await.as_deref(), Some("Team"));
  assert_eq!(screen.standing(&third).await.unwrap_err().kind, FailureKind::SignedOut);
  let personal = account(screen.settings.as_ref().unwrap(), "DeepSeek", "Main");
  is_a_sentence(&screen.refused(Ask::SignIn(personal)).await);

  let figma = || "Figma".to_owned();
  let (page, done) = sign_in(&mut screen, Ask::SignInToServer(figma())).await;
  browse(page).await;
  assert_eq!(done.await.unwrap(), Ok(Reply::Done));
  let is_ready =
    |screen: &Screen| matches!(state(screen, "Figma"), Some(ServerState::Ready { tools, .. }) if tools.len() == 3);
  screen.until(is_ready).await;
  screen.done(Ask::SignOutOfServer(figma())).await;
  screen
    .until(|screen| state(screen, "Figma") == Some(ServerState::NeedsSignIn))
    .await;
}

#[tokio::test]
async fn practice_refuses_what_is_called_wrong() {
  let practice = Practice::new().await;
  let screen = practice.window().await;
  let add = async |name: &str, agent: AgentKind, key: Option<&str>| {
    let account = NewAccount {
      name: name.into(),
      agent,
      key: key.map(Typed::new),
      model: None,
      effort: None,
    };
    screen.change(Change::AddAccount(account)).await.unwrap()
  };
  let kind = async |account: &str| screen.standing(account).await.map_err(|refusal| refusal.kind);
  let team = add("Team", deepseek(), Some("a-wrong-key")).await;
  assert_eq!(kind(&team).await, Err(FailureKind::KeyRefused));
  for (key, is_good) in [(Some("another"), true), (None, false), (Some("wrong"), false)] {
    let account = team.clone();
    let key = key.map(Typed::new);
    screen.change(Change::AccountKey { account, key }).await;
    assert_eq!(kind(&team).await.is_ok(), is_good);
  }

  let api = |name: &str, address: &str| AgentKind::Api {
    name: name.into(),
    address: Url::parse(address).unwrap(),
    images: false,
  };
  let studio = add(
    "Main",
    api("Ollama in the studio", "http://192.168.1.20:11434/v1"),
    None,
  )
  .await;
  assert!(kind(&studio).await.is_ok());
  assert_eq!(models(&screen, &studio).await, [""; 0]);
  let nowhere = add("Main", api("Nowhere", "http://wrong.example/v1"), None).await;
  let refusal = screen.standing(&nowhere).await.unwrap_err();
  is_a_sentence(&refusal);
  assert_eq!(refusal.kind, FailureKind::Other);
}

#[tokio::test]
async fn practice_says_what_it_can_do() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for text in ["Hello there", "?"] {
    assert_eq!(chatting.say_and_allow(text).await, []);
    let said = chatting.text();
    for word in WORDS {
      assert!(said.contains(&format!("- `{word}` ")), "{word} is not in {said}");
    }
    assert_eq!(said.matches("\n- `").count(), WORDS.len());
    assert_eq!(chatting.tools(), [""; 0]);
  }
  let since = chatting.since();
  let usage = since.iter().rev().find_map(|what| match what {
    What::Step(Step::Usage(usage)) => Some(usage.clone()),
    _ => None,
  });
  assert_eq!(usage.unwrap().context_window, Some(1_000_000));
  assert!(since.iter().any(|what| matches!(what, What::Step(Step::Context(1..)))));
}

#[tokio::test]
async fn practice_takes_a_message_after_a_step() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let (chat, account) = (chatting.chat, chatting.account.clone());
  let goes = |screen: &Screen| -> Vec<Goes> {
    let rows = screen.open[&chat].waiting.iter().flatten();
    rows.map(|row| row.goes.clone()).collect()
  };
  chatting.say("slow").await;
  chatting
    .screen
    .done(screen::steer(chat, &account, "And quickly."))
    .await;
  chatting.screen.until(|screen| goes(screen) == [Goes::Unread]).await;
  // It writes for half a minute and calls nothing.
  chatting.screen.done(Ask::Stop(chat)).await;
  assert_eq!(chatting.end().await, Ended::Stopped);
  chatting
    .screen
    .until(|screen| goes(screen) == [Goes::NotSent(None)])
    .await;

  chatting.say("plan").await;
  chatting
    .screen
    .done(screen::steer(chat, &account, "Leave out the README."))
    .await;
  assert_eq!(chatting.end().await, Ended::Done);
  let since = chatting.since();
  let said = What::SaidMeanwhile("Leave out the README.".into());
  let at = since.iter().position(|what| *what == said).unwrap();
  assert!(
    matches!(since[at - 2], What::Step(Step::ToolResult { .. })),
    "{:?}",
    since[at - 2]
  );
  let text = chatting.text();
  assert!(text.contains("> Leave out the README.\n"), "{text}");
  assert_eq!(goes(&chatting.screen), [Goes::NotSent(None)]);
}

#[tokio::test]
async fn practice_lets_its_command_go_on_for_a_steered_message_but_not_for_a_queued_one() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  let (chat, account) = (chatting.chat, chatting.account.clone());
  chatting.say("wait").await;
  let runs = |screen: &Screen, background: bool| {
    let tasks = screen.open[&chat].tasks.iter();
    tasks
      .flatten()
      .any(|task| !task.state.is_over() && task.background == background)
  };
  chatting.screen.until(|screen| runs(screen, false)).await;
  chatting.screen.done(screen::say(chat, &account, "read")).await;
  sleep(Duration::from_millis(1500)).await;
  assert!(runs(&chatting.screen, false));

  chatting
    .screen
    .done(screen::steer(chat, &account, "Leave out the README."))
    .await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(runs(&chatting.screen, true));
  let since = chatting.since();
  let said = What::SaidMeanwhile("Leave out the README.".into());
  let at = since.iter().position(|what| *what == said).unwrap();
  let answer = since[..at].iter().rev().find_map(|what| match what {
    What::Step(Step::ToolResult { answer, .. }) => Some(&*answer.text),
    _ => None,
  });
  assert!(answer.unwrap().starts_with("It is still running after "), "{answer:?}");
  assert!(chatting.text().contains("The build goes on"));
}

#[tokio::test]
async fn practice_takes_a_message_only_once_its_question_is_answered() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let (chat, account) = (chatting.chat, chatting.account.clone());
  chatting.screen.done(Ask::Mode { chat, mode: Mode::Read }).await;
  chatting.say("edit").await;
  let question = chatting.screen.until_asked(chat).await;
  chatting
    .screen
    .done(screen::steer(chat, &account, "Leave out the README."))
    .await;
  let waits = |screen: &Screen| {
    let rows = screen.open[&chat].waiting.iter().flatten();
    rows.map(|row| row.goes.clone()).eq([Goes::Unread])
  };
  chatting.screen.until(waits).await;
  assert_eq!(chatting.open().asked(), [question]);
  chatting.deny(question).await;
  assert_eq!(chatting.end().await, Ended::Done);
  let since = chatting.since();
  let at = |is_it: fn(&What) -> bool| since.iter().position(is_it).unwrap();
  let answered = at(|what| matches!(what, What::Answered { .. }));
  let said = at(|what| matches!(what, What::SaidMeanwhile(_)));
  assert!(answered < said, "{since:?}");
  assert!(
    since[answered..said]
      .iter()
      .any(|what| matches!(what, What::Step(Step::ToolResult { .. })))
  );
}

#[tokio::test]
async fn practice_reads_and_edits() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  assert_eq!(chatting.say_and_allow("Read, please").await, []);
  let calls = chatting.calls();
  assert!(calls.iter().all(|(_, answer)| !answer.failed), "{calls:?}");
  let read: Vec<_> = calls.iter().filter(|(call, _)| call.tool == "read_file").collect();
  assert_eq!(read.len(), 4);
  assert_eq!(read[3].0.arguments["path"], "harbour.png");
  let pictures = chatting.open().entries.iter().map(|entry| entry.pictures.len());
  assert_eq!(pictures.sum::<usize>(), 1);

  let before = chatting.read("src/import/csv.rs");
  assert_eq!(chatting.say_and_allow("edit").await, []);
  let after = chatting.read("src/import/csv.rs");
  assert_eq!(after, before.replace(" && line.ends_with('\\n')", ""));
  assert_ne!(after, before);
  assert!(
    chatting
      .read("tests/csv_rows.rs")
      .contains("keeps_last_row_without_newline")
  );
  for round in 1..=2 {
    assert_eq!(chatting.say_and_allow("edit").await, []);
    assert!(
      chatting
        .read("practice.md")
        .ends_with(&format!("Edited {round} times.\n"))
    );
  }
  assert_eq!(chatting.read("practice.md").matches("- Round").count(), 2);

  let mode = Mode::Read;
  chatting
    .screen
    .done(Ask::Mode {
      chat: chatting.chat,
      mode,
    })
    .await;
  chatting.say("edit").await;
  let question = chatting.screen.until_asked(chatting.chat).await;
  let (_, needs, offers) = chatting.approval(question);
  assert!(matches!(&needs[..], [Need::Change { path, outside: false, .. }] if path == "practice.md"));
  assert!(offers.contains(&Offer::Tool("edit_file".into())), "{offers:?}");
  chatting.deny(question).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(chatting.read("practice.md").ends_with("Edited 2 times.\n"));
  assert!(chatting.text().contains("That did not go"), "{}", chatting.text());
}

#[tokio::test]
async fn practice_runs_commands() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for (word, is_long, failed, printed) in [
    ("command", false, false, "test result: ok. 3 passed; 0 failed;"),
    ("long", true, false, "All routes together: 98 departures"),
    ("failing", false, true, "test result: FAILED. 2 passed; 1 failed;"),
  ] {
    let needs = chatting.say_and_allow(word).await;
    let [
      Need::Command {
        command,
        background: false,
        ..
      },
    ] = &needs[..]
    else {
      panic!("{needs:?}")
    };
    assert_eq!(command.lines().count(), if is_long { 30 } else { 1 });
    let answer = chatting.answer_of("run_command");
    assert!(answer.text.contains(printed), "{answer:?}");
    assert_eq!(answer.failed, failed);
    assert_eq!(answer.text.contains("Exit code 101"), failed, "{answer:?}");
    assert_eq!(chatting.end().await, Ended::Done);
  }
  chatting.say("command").await;
  let question = chatting.screen.until_asked(chatting.chat).await;
  chatting.deny(question).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(chatting.answer_of("run_command").failed);
}

#[tokio::test]
async fn practice_uses_a_secret_and_reads_nothing_of_it() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  chatting.say("secret").await;
  assert_eq!(chatting.end().await, Ended::Done);
  let answer = chatting.answer_of("run_command");
  assert!(
    answer.failed && answer.text.contains("There is no secret"),
    "{answer:?}"
  );
  let add = Change::AddSecret(NewSecret {
    name: "FERRY_API_KEY".into(),
    value: Typed::new("made-up-key"),
    purpose: "timetables of the harbours".into(),
    project: None,
  });
  chatting.screen.ask(Ask::Change(add)).await.unwrap();
  let needs = chatting.say_and_allow("secret").await;
  let [Need::Command { secrets, .. }] = &needs[..] else {
    panic!("{needs:?}")
  };
  assert_eq!(secrets, &["FERRY_API_KEY"]);
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(chatting.answer_of("run_command").text.contains("The key is [hidden]"));
  assert!(chatting.text().contains("I read only: The key is [hidden]"));
}

#[tokio::test]
async fn practice_leaves_a_command_running() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let needs = chatting.say_and_allow("background").await;
  assert!(
    matches!(&needs[..], [Need::Command { background: true, .. }]),
    "{needs:?}"
  );
  assert_eq!(chatting.tools(), ["run_command", "task_output"]);
  let output = chatting.answer_of("task_output").text;
  assert!(output.contains("Listening on") || output.contains("GET"), "{output}");
  let chat = chatting.chat;
  let screen = &mut chatting.screen;
  screen
    .until(|screen| screen.now(chat) == Some(Now::Idle) && screen.commands(chat) == Some(1))
    .await;
  let tasks = |screen: &Screen| screen.open[&chat].tasks.clone().unwrap_or_default();
  let task = tasks(screen)[0].clone();
  assert_eq!(task.state, TaskState::Running);
  screen.done(Ask::StopTask { chat, task: task.id }).await;
  screen
    .until(|screen| matches!(tasks(screen)[0].state, TaskState::Stopped { .. }))
    .await;
}

fn news(what: &What) -> Option<&OfTask> {
  match what {
    What::Woken(all) | What::WokenMeanwhile(all) => all.first()?.task(),
    _ => None,
  }
}

#[tokio::test]
async fn practice_goes_on_when_its_task_is_over_also_without_a_window() {
  let mut practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Write)).await;
  let needs = chatting.say_and_allow("tests").await;
  assert!(
    matches!(&needs[..], [Need::Command { background: true, .. }]),
    "{needs:?}"
  );
  assert!(chatting.text().ends_with("I go on as soon as they are over."));
  // Nobody looks, and nothing works in the runner but the command.
  let chat = chatting.chat;
  drop(chatting.screen);
  sleep(Duration::from_secs(3)).await;
  chatting.screen = practice.window().await;
  chatting.screen.open(chat).await;
  chatting.turns += 1;
  assert_eq!(chatting.end().await, Ended::Done);
  let entries = &chatting.open().entries;
  let of = entries.iter().find_map(|entry| news(&entry.what)).unwrap().clone();
  assert_eq!(of.ended.unwrap().code, 101);
  assert!(of.printed.contains("2 passed; 1 failed"), "{of:?}");
  let said = chatting.text();
  assert!(
    said.contains("> Background task 1, ") && said.contains("One of three tests fails"),
    "{said}"
  );

  chatting.say_and_allow("serve").await;
  chatting.turns += 1;
  assert_eq!(chatting.end().await, Ended::Done);
  let entries = &chatting.open().entries;
  let of = entries.iter().rev().find_map(|entry| news(&entry.what)).unwrap();
  assert_eq!((of.ended, &*of.lines[0]), (None, "Listening on http://localhost:8080"));
  let stop = Ask::StopTask { chat, task: of.task };
  chatting.screen.done(stop).await;
  practice.kill();
}

#[tokio::test]
async fn practice_begins_one_task_after_the_other_until_it_is_stopped() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  chatting.say("weeks").await;
  chatting.turns += 2;
  chatting.end().await;
  let (chat, commands) = (chatting.chat, |screen: &Screen| -> Vec<String> {
    let entries = screen.open.values().flat_map(|open| &open.entries);
    let news = entries.filter_map(|entry| news(&entry.what));
    news.map(|of| of.printed.trim().to_owned()).collect()
  });
  let weeks = commands(&chatting.screen);
  assert_eq!(
    weeks[..2],
    ["Nothing changes in week 24.", "Nothing changes in week 25."]
  );
  chatting.screen.done(Ask::Stop(chat)).await;
  let is_held = |screen: &Screen| {
    let untold = &screen.open[&chat].untold;
    untold
      .first()
      .is_some_and(|untold| untold.held == Some(Held::UntilAWord))
  };
  chatting.screen.until(is_held).await;
  let untold = chatting.open().untold[0].number;
  let turns = chatting.open().ends().len();
  let with = None;
  chatting.screen.done(Ask::TellNow { chat, untold, with }).await;
  chatting
    .screen
    .until(|screen| screen.open[&chat].ends().len() > turns)
    .await;
  assert!(commands(&chatting.screen).len() > weeks.len());
  chatting.screen.done(Ask::StopAll).await;
}

#[tokio::test]
async fn practice_reads_outside_of_the_project() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("outside").await;
  let question = chatting.screen.until_asked(chatting.chat).await;
  let (_, needs, offers) = chatting.approval(question);
  assert!(matches!(&needs[..], [Need::Read { outside: true, .. }]), "{needs:?}");
  let folder = offers
    .iter()
    .position(|offer| matches!(offer, Offer::Folder(folder) if folder.ends_with("outside")));
  let decision = Decision::Allow {
    offer: Some(folder.unwrap()),
  };
  chatting.answer(question, Answer::Decision(decision)).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(chatting.answer_of("read_file").text.contains("Winter timetable"));
  assert_eq!(chatting.say_and_allow("outside").await, []);
}

#[tokio::test]
async fn practice_asks_and_repeats_the_answers() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for (word, count) in [("question", 1), ("questions", 3)] {
    chatting.say(word).await;
    let turn = chatting.turns;
    let chat = chatting.chat;
    let asked = |screen: &Screen| -> Option<(u64, Vec<Choice>)> {
      let entry = screen.open[&chat].entries.last()?;
      match &entry.what {
        What::Asked {
          question: Question::Choices(choices),
          ..
        } => Some((entry.number, choices.clone())),
        _ => None,
      }
    };
    chatting.screen.until(|screen| asked(screen).is_some()).await;
    let (question, choices) = asked(&chatting.screen).unwrap();
    assert_eq!(choices.len(), count);
    assert_eq!(choices.iter().filter(|choice| choice.several).count(), count / 2);
    let picked = choices.iter().map(|choice| Picked {
      labels: choice
        .options
        .iter()
        .skip(1)
        .take(1)
        .map(|option| option.label.clone())
        .collect(),
      words: choice.options.is_empty().then(|| "LIGHTHOUSE-LOG".into()),
    });
    chatting.answer(question, Answer::Picked(picked.collect())).await;
    assert_eq!(chatting.end().await, Ended::Done);
    assert_eq!(chatting.turns, turn);
    let said = chatting.text();
    assert!(said.contains("Skip it and write it down"), "{said}");
    assert_eq!(said.contains("LIGHTHOUSE-LOG"), count == 3, "{said}");
  }
}

#[tokio::test]
async fn practice_works_along_a_plan() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  assert_eq!(chatting.say_and_allow("plan").await, []);
  let calls = chatting.calls();
  assert!(calls.iter().all(|(_, answer)| !answer.failed), "{calls:?}");
  let plans = calls.iter().filter(|(call, _)| call.tool == "update_plan");
  let plans: Vec<Vec<Value>> = plans
    .map(|(call, _)| call.arguments["plan"].as_array().unwrap().clone())
    .collect();
  assert_eq!(plans.len(), 11);
  let headlines = calls.iter().filter(|(call, _)| call.arguments["headline"].is_string());
  assert_eq!(headlines.count(), 11);
  for (done, plan) in plans.iter().enumerate() {
    let count = |status: &str| plan.iter().filter(|step| step["status"] == status).count();
    assert_eq!((plan.len(), count("completed")), (10, done));
    assert_eq!(count("in_progress"), usize::from(done < 10));
  }
}

#[tokio::test]
async fn practice_takes_steps_and_thinks_aloud_between_them() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  assert_eq!(chatting.say_and_allow("steps").await.len(), 3);
  let calls = chatting.calls();
  assert!(calls.iter().all(|(_, answer)| !answer.failed), "{calls:?}");
  assert_eq!(calls.len(), 31);
  let since = chatting.since();
  let is_command = |what: &What| matches!(what, What::Step(Step::ToolCall(call)) if call.tool == "run_command");
  let first = since.iter().position(is_command).unwrap();
  let begins_with = &since[first..];
  let ended = |what: &What| matches!(what, What::Step(Step::ToolResult { .. }));
  let all_at_once = begins_with.iter().take_while(|what| !ended(what));
  assert_eq!(all_at_once.filter(|what| is_command(what)).count(), 3);
  assert!(since.iter().any(|what| matches!(what, What::Step(Step::Thought(_)))));
}

#[tokio::test]
async fn practice_shows_a_plan_until_it_is_approved_and_carries_it_out() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Read)).await;
  let chat = chatting.chat;
  let shown = |screen: &Screen| -> Option<(u64, ProposedPlan)> {
    let entry = screen.open[&chat].entries.last()?;
    match &entry.what {
      What::Asked {
        question: Question::Plan(plan),
        ..
      } => Some((entry.number, plan.clone())),
      _ => None,
    }
  };
  let before = fs::read_to_string(chatting.project.join("src/import/csv.rs")).unwrap();
  chatting.say("propose").await;
  chatting.screen.until(|screen| shown(screen).is_some()).await;
  let (question, _) = shown(&chatting.screen).unwrap();
  chatting.answer(question, Answer::Dropped).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_eq!(chatting.read("src/import/csv.rs"), before, "nobody has said yes");

  chatting.say("propose a fix").await;
  chatting.screen.until(|screen| shown(screen).is_some()).await;
  let (first, plan) = shown(&chatting.screen).unwrap();
  assert!(!plan.plan.contains("LIGHTHOUSE-LOG"));
  let different = "Name the LIGHTHOUSE-LOG.\n\nAnd nothing else.".to_owned();
  chatting
    .answer(first, Answer::Plan(PlanReply::SendBack { different }))
    .await;
  let is_second = |screen: &Screen| shown(screen).is_some_and(|(question, _)| question != first);
  chatting.screen.until(is_second).await;
  let (second, plan) = shown(&chatting.screen).unwrap();
  assert!(
    plan
      .plan
      .ends_with("> Name the LIGHTHOUSE-LOG.\n> \n> And nothing else."),
    "{plan:?}"
  );
  let yes = Answer::Plan(PlanReply::Start { allow_edits: true });
  chatting.answer(second, yes).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_eq!(chatting.open().asked(), [0; 0], "no edit is asked for");
  let tools = chatting.tools();
  assert!(tools.ends_with(&["edit_file".into(), "write_file".into()]), "{tools:?}");
  assert_ne!(chatting.read("src/import/csv.rs"), before);
}

#[tokio::test]
async fn practice_plans_messages_to_itself_and_does_what_they_say() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Write)).await;
  let needs = chatting.say_and_allow("later").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_eq!(chatting.tools(), ["find_tools", "schedule", "schedule", "schedule"]);
  let [Need::Later { message, times: once }, Need::Later { times: again, .. }] = &needs[..] else {
    panic!("{needs:?}")
  };
  assert!(message.starts_with("read "), "{message}");
  assert_eq!((once.every, again.every), (None, Some(Every::Minutes(5))));
  assert_eq!(again.end.as_ref().unwrap().times_left, 3);
  assert!(chatting.text().contains("every 5 minutes"), "{}", chatting.text());

  let chat = chatting.chat;
  let screen = &mut chatting.screen;
  screen.until(|screen| screen.open[&chat].planned.len() == 2).await;
  let planned = screen.open[&chat].planned.clone();
  assert_eq!(planned[0].planned_by.as_deref(), Some("Claude Code"));
  let waiting = planned[0].number;
  screen.done(Ask::SendNow { chat, waiting }).await;
  chatting.turns += 1;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(
    chatting.tools().contains(&"read_file".to_owned()),
    "{:?}",
    chatting.tools()
  );
  assert_eq!(chatting.open().planned.len(), 1);
}

#[tokio::test]
async fn practice_looks_up_what_was_said_in_the_chat() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("What about the csv?").await;
  assert_eq!(chatting.end().await, Ended::Done);
  chatting.say("lookup").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_eq!(chatting.tools(), ["find_tools", "chat_history"], "it has to be found");
  let found = chatting.answer_of("chat_history").text;
  assert!(found.contains("What about the csv?"), "{found}");
  assert!(chatting.text().contains("found 1 place."), "{}", chatting.text());

  chatting.say("full").await;
  assert_eq!(chatting.end().await, Ended::Done);
  chatting.say("reread").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_eq!(
    chatting.tools(),
    ["chat_history"],
    "it is offered once there is a summary"
  );
  let read = chatting.answer_of("chat_history").text;
  assert!(read.starts_with("Messages 1 to 3 of "), "{read}");
}

#[tokio::test]
async fn practice_gives_work_to_another_agent() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("delegate").await;
  let question = chatting.screen.until_asked(chatting.chat).await;
  let (who, needs, _) = chatting.approval(question);
  assert_eq!(who, "DeepSeek, for Claude Code");
  assert!(matches!(&needs[..], [Need::Command { .. }]), "{needs:?}");
  chatting.screen.allow(chatting.chat, question).await;
  assert_eq!(chatting.end().await, Ended::Done);
  let news = chatting.since().into_iter().filter_map(|what| match what {
    What::Helped(helped) => Some(helped.what),
    _ => None,
  });
  let news: Vec<_> = news.collect();
  assert!(
    matches!(&news[0], HelperNews::Begun { name, .. } if name == "tests"),
    "{news:?}"
  );
  assert_eq!(news.last(), Some(&HelperNews::Ended(Ended::Done)));
  assert!(chatting.answer_of("delegate").text.contains("All three tests pass."));
  assert!(chatting.text().ends_with("DeepSeek is done with it: the tests pass."));

  chatting.turn_to("DeepSeek", "Main");
  chatting.say("delegate").await;
  let question = chatting.screen.until_asked(chatting.chat).await;
  assert_eq!(chatting.approval(question).0, "Claude Code, for DeepSeek");
  chatting.deny(question).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(!chatting.answer_of("delegate").failed);
  let said = chatting.text();
  assert!(
    said.contains("Claude Code is done, but I do not know whether the tests pass."),
    "{said}"
  );
  assert!(said.contains("\n> That did not go: The user said no"), "{said}");
  chatting.screen.change(Change::Delegation(false)).await;
  assert_eq!(chatting.say_and_allow("delegate").await, []);
  assert_eq!(chatting.tools(), [""; 0]);
}

fn helped(open: &Opened) -> Vec<Helped> {
  let news = open.entries.iter().filter_map(|entry| match &entry.what {
    What::Helped(helped) => Some(helped.clone()),
    _ => None,
  });
  news.collect()
}

fn end_of(open: &Opened, helper: u32) -> Option<Ended> {
  let news = helped(open).into_iter().rev();
  let mut own = news.filter(|news| news.helper == helper);
  own.find_map(|news| match news.what {
    HelperNews::Ended(ended) => Some(ended),
    _ => None,
  })
}

fn told_of(open: &Opened) -> Vec<OfHelper> {
  let told = open.entries.iter().filter_map(|entry| match &entry.what {
    What::Woken(all) | What::WokenMeanwhile(all) => Some(all),
    _ => None,
  });
  told.flatten().filter_map(|of| of.helper().cloned()).collect()
}

fn assert_helpers_committed_their_own_notes(all: &[WorktreeOfChat]) {
  let notes = |branch: &str| {
    let of = all
      .iter()
      .find(|of| of.look.worktree.branch == branch)
      .unwrap_or_else(|| panic!("no worktree on {branch}"));
    let folder = PathBuf::from(&of.look.worktree.folder);
    let note = git(&folder, &["show", "HEAD:practice.md"]);
    (folder, note)
  };
  let (importer, routes) = (notes("importer"), notes("routes"));
  for (folder, note) in [&importer, &routes] {
    let folder = folder.display().to_string();
    assert!(note.contains(&folder), "{folder}: {note}");
  }
  assert_ne!(importer.1, routes.1, "each helper commits its own notes");
}

#[tokio::test]
async fn practice_makes_a_worktree_beside_the_chat_and_deletes_it_after_a_yes() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  git(&chatting.project, &["init", "--quiet", "--initial-branch=main"]);
  commit(&chatting.project, &[]);
  let asked = chatting.say_and_allow("worktree").await;
  let [Need::DeleteWorktree(look)] = &asked[..] else {
    panic!("{asked:?}")
  };
  let Stand::There(contents) = &look.stand else {
    panic!("{look:?}")
  };
  assert_eq!(contents.uncommitted.first, ["practice.md"]);
  assert!(chatting.text().contains("is deleted"), "{}", chatting.text());
  assert!(!Path::new(&look.worktree.folder).exists());
  assert!(!chatting.project.join("practice.md").exists());
}

#[tokio::test]
async fn practice_makes_two_worktrees_and_deletes_one_and_the_next_time_both() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  git(&chatting.project, &["init", "--quiet", "--initial-branch=main"]);
  commit(&chatting.project, &[]);
  let own = chatting.project.join(".simpleharness/worktrees");
  for is_there in [false, true, false] {
    let asked = chatting.say_and_allow("worktrees").await;
    assert_eq!(asked, [], "nothing is lost with it");
    let added = |what: &What| matches!(what, What::Step(Step::ToolCall(call)) if call.tool == "worktree_add");
    assert_eq!(chatting.since().iter().filter(|what| added(what)).count(), 2);
    let was_refused = chatting
      .text()
      .contains("has made the worktree `practice-own-reader` already");
    assert_eq!(was_refused, is_there, "{}", chatting.text());
    assert!(chatting.text().contains("is deleted"), "{}", chatting.text());
    assert!(!own.join("practice-csv-crate").exists());
    assert_eq!(own.join("practice-own-reader").exists(), !is_there);
  }
}

#[tokio::test]
async fn practice_gives_two_tasks_away_at_once() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  assert_eq!(chatting.say_and_allow("pair").await, []);
  let steps: Vec<_> = chatting
    .since()
    .into_iter()
    .filter_map(|what| match what {
      What::Step(Step::ToolCall(call)) => Some((call.id, true)),
      What::Step(Step::ToolResult { id, .. }) => Some((id, false)),
      _ => None,
    })
    .collect();
  let [(one, true), (two, true), (_, false), (_, false)] = &steps[..] else {
    panic!("{steps:?}")
  };
  assert_ne!(one, two);
  assert!(
    chatting.text().ends_with("2 of 2 are done with it."),
    "{}",
    chatting.text()
  );
}

#[tokio::test]
async fn practice_says_which_of_two_helpers_still_works_when_it_is_steered() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let first = steered_pair(&mut chatting, "import", "times").await;
  assert!(
    first.ends_with("1 of 2 are done with it: `import` is done, `times` still works."),
    "{first}"
  );
  // The end of `times` wakes the agent.
  chatting.turns += 1;
  assert_eq!(chatting.end().await, Ended::Done);
  let second = steered_pair(&mut chatting, "import 2", "times 2").await;
  assert!(
    second.ends_with("1 of 2 are done with it: `import 2` is done, `times 2` still works."),
    "{second}"
  );
}

fn is_over(screen: &Screen, chat: ChatId, name: &str) -> bool {
  let open = &screen.open[&chat];
  let helper = helped(open).into_iter().find_map(|news| match news.what {
    HelperNews::Begun { name: its, .. } if its == name => Some(news.helper),
    _ => None,
  });
  helper.is_some_and(|helper| end_of(open, helper).is_some())
}

async fn steered_pair(chatting: &mut Chatting, first: &str, second: &str) -> String {
  let (chat, account) = (chatting.chat, chatting.account.clone());
  chatting.say("pair").await;
  chatting.screen.until(|screen| is_over(screen, chat, first)).await;
  chatting
    .screen
    .done(screen::steer(chat, &account, "Leave out the README."))
    .await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(!is_over(&chatting.screen, chat, second));
  chatting.text()
}

#[tokio::test]
async fn practice_has_its_work_reviewed_by_one_that_only_reads() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Write)).await;
  let before = chatting.read("src/import/csv.rs");
  assert_eq!(chatting.say_and_allow("review").await, []);
  assert_eq!(chatting.read("src/import/csv.rs"), before);
  let said = chatting.text();
  assert!(said.contains("> That did not go: There is no tool"), "{said}");
  let not_followed = "In the file of its role this does not count here: ";
  assert!(chatting.answer_of("delegate").text.contains(not_followed));
  let news = helped(chatting.open());
  let HelperNews::Begun { terms, .. } = &news[0].what else {
    panic!("{news:?}")
  };
  assert!(terms.read_only && terms.role.as_ref().is_some_and(|role| role.name == "reviewer"));
}

#[tokio::test]
async fn practice_has_a_crowd_of_helpers_that_ends_with_one_stop() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let chat = chatting.chat;
  chatting.say("crowd").await;
  let is_there = |screen: &Screen| {
    let open = &screen.open[&chat];
    let asks = |entry: &Entry| matches!(&entry.what, What::Asked { who, .. } if who.helper == Some(4));
    open.entries.iter().any(asks) && end_of(open, 2).is_some() && end_of(open, 3).is_some()
  };
  chatting.screen.until(is_there).await;
  let Some(Ended::Failed(limit)) = end_of(chatting.open(), 2) else {
    panic!("it meets its limit")
  };
  assert!(matches!(limit.kind, FailureKind::AtLimit { until: Some(_) }));
  chatting.screen.done(Ask::Stop(chat)).await;
  let all_have_ended = |screen: &Screen| (1..=10).all(|helper| end_of(&screen.open[&chat], helper).is_some());
  chatting.screen.until(all_have_ended).await;
  assert_eq!(end_of(chatting.open(), 4), Some(Ended::Stopped));
  chatting
    .screen
    .until(|screen| screen.now(chat) == Some(Now::Idle))
    .await;

  let other = NewAccount {
    name: "Second".into(),
    agent: deepseek(),
    key: Some(Typed::new("a key to practise with")),
    model: Some("deepseek-flash".into()),
    effort: None,
  };
  let account = chatting.screen.change(Change::AddAccount(other)).await.unwrap();
  let go_on = Ask::GoOnHelper {
    chat,
    helper: 2,
    with: Some(with(&account)),
  };
  chatting.screen.done(go_on).await;
  chatting
    .screen
    .until(|screen| end_of(&screen.open[&chat], 2) == Some(Ended::Done))
    .await;
  let of = |open: &Opened| {
    told_of(open)
      .into_iter()
      .rev()
      .find(|of| of.helper == 2 && of.ended == Ended::Done)
  };
  chatting.screen.until(|screen| of(&screen.open[&chat]).is_some()).await;
  let done = of(chatting.open()).unwrap();
  assert_eq!(done.by.account, account);
  assert_eq!(done.account_name.as_deref(), Some("Second"));
  assert!(done.said.contains("This time it went well"), "{}", done.said);
  chatting.screen.done(Ask::StopAll).await;
}

#[tokio::test]
async fn practice_builds_in_worktrees_and_is_told_of_what_was_cut_off() {
  let mut practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  let chat = chatting.chat;
  git(&chatting.project, &["init", "--quiet", "--initial-branch=main"]);
  commit(&chatting.project, &[]);
  chatting.say("helpers").await;
  let both_are_told = |screen: &Screen| {
    let open = &screen.open[&chat];
    let begun = open.entries.iter().filter(|entry| matches!(entry.what, What::Begun(_)));
    let told: BTreeSet<_> = told_of(open).into_iter().map(|of| of.helper).collect();
    told == BTreeSet::from([1, 2]) && begun.count() == open.ends().len()
  };
  chatting.screen.until(both_are_told).await;
  assert_eq!(end_of(chatting.open(), 3), None, "it writes for half a minute");
  practice.kill();
  practice.start().await;

  chatting.screen = chatting.screen.back(&practice.local()).await;
  chatting
    .screen
    .until(|screen| end_of(&screen.open[&chat], 3) == Some(Ended::Interrupted))
    .await;
  let turns = chatting.open().ends().len();
  chatting.turns = turns;
  chatting.say_and_allow("read").await;
  let told = told_of(chatting.open()).pop().unwrap();
  let left = told.left.clone().unwrap();
  assert_eq!((told.helper, &told.ended), (3, &Ended::Interrupted));
  assert_eq!((left.branch.as_deref(), left.commits.count), (Some("docs"), 0));
  let said = chatting.text();
  assert!(
    said.contains("> Helper 3, `docs` (`DeepSeek`, model `deepseek-flash`), was cut off after "),
    "{said}"
  );
  assert!(said.contains("on the branch `docs`, with no commits."), "{said}");

  let Ok(Reply::WorktreesOfChat(all)) = chatting.screen.ask(Ask::WorktreesOfChat(chat)).await else {
    panic!("they are there")
  };
  let commits = all.iter().map(|of| match &of.look.stand {
    Stand::There(contents) => (&*of.look.worktree.branch, contents.commits),
    other => panic!("{other:?}"),
  });
  assert_eq!(
    commits.collect::<Vec<_>>(),
    [("importer", 1), ("routes", 1), ("docs", 0)]
  );
  let names: Vec<_> = all.iter().map(|of| of.name_of_helper.as_deref()).collect();
  assert_eq!(names, [Some("importer"), Some("routes"), Some("docs")]);
  assert_helpers_committed_their_own_notes(&all);
}

#[tokio::test]
async fn practice_helpers_commit_their_own_notes_over_existing_ones() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  let chat = chatting.chat;
  git(&chatting.project, &["init", "--quiet", "--initial-branch=main"]);
  let existing =
    "# Notes\n\nThis file is for practising, and can be removed.\n\n- Round 1: made this file\n\nEdited 1 times.\n";
  fs::write(chatting.project.join("practice.md"), existing).unwrap();
  commit(&chatting.project, &[]);
  chatting.say("helpers").await;
  let both_are_told = |screen: &Screen| {
    let open = &screen.open[&chat];
    let begun = open.entries.iter().filter(|entry| matches!(entry.what, What::Begun(_)));
    let told: BTreeSet<_> = told_of(open).into_iter().map(|of| of.helper).collect();
    told == BTreeSet::from([1, 2]) && begun.count() == open.ends().len()
  };
  chatting.screen.until(both_are_told).await;
  let Ok(Reply::WorktreesOfChat(all)) = chatting.screen.ask(Ask::WorktreesOfChat(chat)).await else {
    panic!("they are there")
  };
  assert_helpers_committed_their_own_notes(&all);
}

#[tokio::test]
async fn practice_asks_before_it_goes_to_the_web() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for word in ["page", "search"] {
    chatting.say(word).await;
    let question = chatting.screen.until_asked(chatting.chat).await;
    let (_, needs, offers) = chatting.approval(question);
    match &needs[..] {
      [Need::Page { url }] => {
        assert_eq!((word, url.host_str()), ("page", Some("ferries.example")));
        assert!(
          matches!(&offers[..], [Offer::Site(site)] if site.contains("ferries.example")),
          "{offers:?}"
        );
      }
      [Need::Search { with, .. }] => assert_eq!((word, with.as_deref()), ("search", Some("Claude Code, Work"))),
      other => panic!("{other:?}"),
    }
    chatting.deny(question).await;
    assert_eq!(chatting.end().await, Ended::Done);
    assert_eq!(chatting.calls().len(), 1);
  }
}

#[tokio::test]
async fn practice_searches_the_web_with_the_account_that_was_chosen() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for (agent, chosen, does_it) in [
    ("Claude Code", "Personal", "Claude Code, Personal"),
    ("Claude Code", "Northwind client", "Claude Code, Work"),
  ] {
    let chosen = account(chatting.screen.settings.as_ref().unwrap(), agent, chosen);
    chatting.screen.change(Change::SearchWith(Some(chosen))).await;
    chatting.say("search").await;
    let question = chatting.screen.until_asked(chatting.chat).await;
    let (_, needs, _) = chatting.approval(question);
    assert!(
      matches!(&needs[..], [Need::Search { with: Some(with), .. }] if with == does_it),
      "{needs:?}"
    );
    chatting.screen.allow(chatting.chat, question).await;
    let is_next = |screen: &Screen| {
      let asked = screen.open[&chatting.chat].asked();
      asked.first().is_some_and(|next| *next != question)
    };
    chatting.screen.until(is_next).await;
    let page = chatting.open().asked()[0];
    chatting.deny(page).await;
    assert_eq!(chatting.end().await, Ended::Done);
    let found = chatting.answer_of("web_search");
    assert!(
      !found.failed && found.text.contains(&format!("from {does_it} and")) && found.text.contains("csv"),
      "{found:?}"
    );
  }
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn practice_reads_its_own_web() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  assert_eq!(chatting.say_and_allow("page").await.len(), 1);
  let page = chatting.answer_of("web_fetch");
  assert!(
    !page.failed && page.text.contains("| B1 | Lighthouse | 10:30 |"),
    "{page:?}"
  );
  assert_eq!(chatting.say_and_allow("search").await.len(), 2);
  let found = chatting.answer_of("web_search");
  assert!(
    !found.failed && found.text.contains("http://formats.example/csv") && found.text.contains("from Claude Code, Work"),
    "{found:?}"
  );
  let page = chatting.answer_of("web_fetch");
  assert!(!page.failed && page.text.contains("The last line"), "{page:?}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn practice_uses_a_page_that_stays_open() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let needs = chatting.say_and_allow("browser").await;
  let [Need::Open { url, script }] = &needs[..] else {
    panic!("{needs:?}")
  };
  assert_eq!(url.as_str(), "http://ferries.example/tickets");
  assert!(
    matches!(script, Part::Whole(script) if script.contains("page.look()")),
    "{script:?}"
  );
  let calls = chatting.calls();
  let [(_, looked), (_, booked)] = &calls[..] else {
    panic!("{calls:?}")
  };
  assert!(looked.text.contains(" text field \"Name\" empty] "), "{looked:?}");
  assert!(
    !booked.failed && booked.text.contains("begins -----\nBooked: B1 for Ada\n\n[Image 1: "),
    "{booked:?}"
  );

  assert_eq!(
    chatting.say_and_allow("browser").await,
    [],
    "the page is at that site still"
  );
  assert!(!chatting.answer_of("browser").failed);

  let mut other = practice.chat(None).await;
  other.say("browser").await;
  let question = other.screen.until_asked(other.chat).await;
  other.deny(question).await;
  assert_eq!(other.end().await, Ended::Done);
  let said = other.text();
  assert!(
    said.contains("That did not go: ") && said.contains("The user said no to this call."),
    "{said}"
  );
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn practice_follows_a_link_to_another_site_and_comes_back() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let needs = chatting.say_and_allow("link").await;
  let opened = needs.iter().map(|need| match need {
    Need::Open { url, .. } => url.as_str(),
    other => panic!("{other:?}"),
  });
  let (tickets, map) = ("http://ferries.example/tickets", "http://island.example/map");
  assert_eq!(opened.collect::<Vec<_>>(), [tickets, map, tickets]);
  let calls = chatting.calls();
  let titles = ["# Map of the island", "# Map of the island", "# Tickets"];
  assert_eq!(calls.len(), titles.len());
  for ((_, answer), title) in calls.iter().zip(titles) {
    assert!(!answer.failed && answer.text.contains(title), "{answer:?}");
  }
}

async fn in_page_news(screen: &mut Screen) -> News {
  screen.until(|screen| !screen.in_page.is_empty()).await;
  screen.in_page.pop_front().unwrap()
}

async fn in_page(screen: &mut Screen) -> (u64, Does) {
  match in_page_news(screen).await {
    News::InPage { call, does, .. } => (call, does),
    other => panic!("{other:?}"),
  }
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn practice_shows_a_page_beside_the_chat_and_asks_for_something_there() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for (done, end) in [(true, "You have a ticket."), (false, "Then I leave it at that.")] {
    chatting.say("pane").await;
    let (call, does) = in_page(&mut chatting.screen).await;
    let Does::Show(url) = does else { panic!("{does:?}") };
    assert_eq!((url.host_str(), url.path()), (Some("127.0.0.1"), "/tickets"));
    let page = PageNow {
      number: 3,
      address: url,
      title: "Tickets".into(),
      let_in: false,
      by_way_of: Vec::new(),
      problems: Vec::new(),
      happened: Vec::new(),
    };
    let says = async |chatting: &Chatting, call, said| {
      let answer = Ok(said);
      chatting.screen.done(Ask::PageSays { call, answer }).await;
    };
    let text = |text: &str| Said::Text {
      page: page.clone(),
      text: text.into(),
    };
    says(&chatting, call, Said::Done(page.clone())).await;
    let (call, does) = in_page(&mut chatting.screen).await;
    assert_eq!(does, Does::Look { of: None });
    says(&chatting, call, text("[7] button \"Book\"")).await;
    let (call, does) = in_page(&mut chatting.screen).await;
    assert!(matches!(does, Does::Click { twice: false, .. }), "{does:?}");
    says(&chatting, call, Said::Done(page.clone())).await;
    let (call, does) = in_page(&mut chatting.screen).await;
    assert_eq!(does, Does::List);
    says(&chatting, call, Said::Pages(vec![page.clone()])).await;
    let (call, does) = in_page(&mut chatting.screen).await;
    assert!(matches!(does, Does::Ask(_)), "{does:?}");
    let for_person = true;
    let until = None;
    let waits = Ask::PageWaits {
      call,
      for_person,
      until,
    };
    chatting.screen.done(waits).await;
    let chat = chatting.chat;
    let asked = |screen: &Screen| {
      let mut entries = screen.open[&chat].entries.iter();
      let is_it =
        |what: &What| matches!(what, What::Asked { question: Question::InPage(asked), .. } if asked.call == call);
      entries.find(|entry| is_it(&entry.what)).map(|entry| entry.number)
    };
    chatting.screen.until(|screen| asked(screen).is_some()).await;
    let question = asked(&chatting.screen).unwrap();
    chatting.answer(question, Answer::InPage { done }).await;
    assert_eq!(in_page_news(&mut chatting.screen).await, News::LeavePage(call));
    if done {
      let (call, _) = in_page(&mut chatting.screen).await;
      says(&chatting, call, text("Booked: A1 for Ada")).await;
      let (call, does) = in_page(&mut chatting.screen).await;
      assert_eq!(does, Does::Picture(Shot::InSight));
      let picture = Said::Picture {
        page: page.clone(),
        picture: Image {
          media_type: "image/png".into(),
          bytes: fs::read(chatting.project.join("harbour.png")).unwrap().into(),
        },
        is_cut: false,
      };
      says(&chatting, call, picture).await;
    }
    assert_eq!(chatting.end().await, Ended::Done);
    assert_eq!(chatting.calls().len(), 3);
    assert!(chatting.text().contains(end), "{}", chatting.text());
  }
}

#[tokio::test]
async fn practice_uses_the_tools_of_a_server() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let is_ready = |screen: &Screen| matches!(state(screen, "GitHub"), Some(ServerState::Ready { .. }));
  chatting.screen.until(is_ready).await;
  let needs = chatting.say_and_allow("server").await;
  let [
    Need::ServerTool { tool: first, .. },
    Need::ServerTool {
      server,
      tool,
      arguments,
    },
  ] = &needs[..]
  else {
    panic!("{needs:?}")
  };
  assert_eq!(
    (&**first, &**server, &**tool),
    ("list_issues", "GitHub", "create_issue")
  );
  let Part::Whole(arguments) = arguments else {
    panic!("{arguments:?}")
  };
  assert!(arguments["body"].as_str().unwrap().lines().count() > 5);
  assert!(
    chatting
      .answer_of("GitHub__create_issue")
      .text
      .contains("Opened #42 in ferry-times")
  );

  let (page, done) = sign_in(&mut chatting.screen, Ask::SignInToServer("Figma".into())).await;
  browse(page).await;
  assert_eq!(done.await.unwrap(), Ok(Reply::Done));
  let is_ready = |screen: &Screen| matches!(state(screen, "Figma"), Some(ServerState::Ready { .. }));
  chatting.screen.until(is_ready).await;
  assert_eq!(chatting.say_and_allow("server").await.len(), 3);
  let switch = Change::SwitchServer {
    server: "GitHub".into(),
    on: false,
  };
  chatting.screen.change(switch).await;
  assert_eq!(chatting.say_and_allow("server").await, []);
  assert_eq!(chatting.end().await, Ended::Done);
}

#[tokio::test]
async fn practice_says_what_was_denied() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let is_ready = |screen: &Screen| matches!(state(screen, "GitHub"), Some(ServerState::Ready { .. }));
  chatting.screen.until(is_ready).await;
  // With this one `read` has to ask too.
  fs::write(chatting.project.join("credentials.json"), "{}").unwrap();
  for (word, otherwise) in [
    ("read", "credentials.json"),
    ("command", "tests pass"),
    ("long", "That is all of them"),
    ("failing", "One test fails"),
    ("background", "The server runs"),
    ("outside", "I could read it"),
    ("delegate", "is done with it"),
    ("page", "four departures"),
    ("search", "The last record"),
    ("server", "#42"),
  ] {
    chatting.say(word).await;
    let question = chatting.screen.until_asked(chatting.chat).await;
    chatting.deny(question).await;
    assert_eq!(chatting.end().await, Ended::Done);
    let said = chatting.text();
    assert!(
      said.contains("That did not go: The user said no to this call."),
      "{word}: {said}"
    );
    assert!(!said.contains(otherwise), "{word}: {said}");
  }
}

#[tokio::test]
async fn practice_suggests_the_next_message_until_the_switch_is_off() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let chat = chatting.chat;
  let stage = move |screen: &Screen| screen.open[&chat].suggestion.clone().map(|suggestion| suggestion.stage);
  let words = move |screen: &Screen| match stage(screen) {
    Some(SuggestionStage::Words(words)) => Some(words),
    _ => None,
  };
  for (word, begins) in [
    ("next", None),
    ("next", Some("think about the ferry")),
    ("hello", Some("read")),
  ] {
    chatting.say(word).await;
    assert_eq!(chatting.end().await, Ended::Done);
    chatting
      .screen
      .until(|screen| stage(screen) == Some(SuggestionStage::Wanted))
      .await;
    let reply = chatting.open().suggestion.as_ref().unwrap().reply;
    chatting.screen.done(Ask::Suggest { chat, reply }).await;
    match begins {
      None => chatting.screen.until(|screen| stage(screen).is_none()).await,
      Some(begins) => {
        chatting.screen.until(|screen| words(screen).is_some()).await;
        assert!(words(&chatting.screen).unwrap().starts_with(begins));
      }
    }
  }
  chatting.screen.change(Change::SuggestNext(false)).await;
  chatting.screen.until(|screen| stage(screen).is_none()).await;
}

#[tokio::test]
async fn practice_suggests_nothing_after_a_secret_of_another_window_until_the_next_reply() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let other = practice.window().await;
  let chat = chatting.chat;
  let stage = move |screen: &Screen| screen.open[&chat].suggestion.clone().map(|suggestion| suggestion.stage);
  for (is_changed, words) in [(false, "hello"), (true, "next"), (false, "next")] {
    chatting.say(words).await;
    assert_eq!(chatting.end().await, Ended::Done);
    chatting
      .screen
      .until(|screen| stage(screen) == Some(SuggestionStage::Wanted))
      .await;
    if is_changed {
      let secret = NewSecret {
        name: "TOKEN".into(),
        value: Typed::new("made-up/Value.4711"),
        purpose: String::new(),
        project: None,
      };
      other.change(Change::AddSecret(secret)).await;
    }
    let reply = chatting.open().suggestion.as_ref().unwrap().reply;
    chatting.screen.done(Ask::Suggest { chat, reply }).await;
    let is_over = |screen: &Screen| !matches!(stage(screen), Some(SuggestionStage::Wanted | SuggestionStage::OnItsWay));
    chatting.screen.until(is_over).await;
    let has_words = matches!(stage(&chatting.screen), Some(SuggestionStage::Words(_)));
    // The first reply gets none anyway.
    assert_eq!(has_words, words == "next" && !is_changed);
  }
}

#[tokio::test]
async fn practice_fails_and_goes_on() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.turn_to("Claude Code", "Personal");
  chatting.say("broken").await;
  let failure = chatting.failure().await;
  assert_eq!(failure.kind, FailureKind::Other);
  assert!(failure.told.sentence.contains("Claude Code gave up"), "{failure:?}");
  assert_eq!(chatting.tools(), ["list_files"]);
  chatting.try_again().await;
  assert_eq!(chatting.end().await, Ended::Done);

  chatting.say("limit").await;
  let failure = chatting.failure().await;
  assert!(
    matches!(failure.kind, FailureKind::AtLimit { until: Some(_) }),
    "{failure:?}"
  );
  let personal = chatting.account.clone();
  let is_at_limit = |screen: &Screen| {
    let limits = screen.limits.iter().flatten();
    limits
      .filter(|limit| limit.account == personal && limit.until.is_some())
      .count()
      == 1
  };
  chatting.screen.until(is_at_limit).await;
  chatting.turn_to("Claude Code", "Work");
  chatting.try_again().await;
  assert_eq!(chatting.end().await, Ended::Done);
  let said = chatting.text();
  assert!(
    said.contains("I go on where this was cut off.") && said.contains("> broken"),
    "{said}"
  );
  assert!(is_at_limit(&chatting.screen));
  chatting.turn_to("Claude Code", "Personal");
  chatting.say_and_allow("read").await;
  chatting
    .screen
    .until(|screen| screen.limits.as_ref().is_some_and(Vec::is_empty))
    .await;
}

#[tokio::test]
async fn practice_gets_no_answer() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("silent").await;
  let chat = chatting.chat;
  let waits = |screen: &Screen| {
    let entries = screen.open[&chat].entries.iter();
    let tries = entries.filter_map(|entry| match entry.what {
      What::Step(Step::Retry { attempt, of, at }) => Some((attempt, of, at > entry.at)),
      _ => None,
    });
    tries.collect::<Vec<_>>()
  };
  chatting.screen.until(|screen| waits(screen).len() == 2).await;
  assert_eq!(waits(&chatting.screen), [(2, Some(10), true), (3, Some(10), true)]);
  chatting.screen.done(Ask::Stop(chat)).await;
  assert_eq!(chatting.end().await, Ended::Stopped);
  chatting.try_again().await;
  assert_eq!(chatting.end().await, Ended::Done);
}

#[tokio::test]
async fn practice_thought_words_are_separate_from_the_answer() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for word in ["think", "ponder"] {
    chatting.say(word).await;
    assert_eq!(chatting.end().await, Ended::Done);
    let thoughts: String = chatting
      .since()
      .into_iter()
      .filter_map(|what| match what {
        What::Step(Step::Thought(piece)) => Some(piece),
        _ => None,
      })
      .collect();
    assert_eq!(thoughts.lines().count(), if word == "think" { 8 } else { 0 });
    assert_eq!(chatting.text(), "I would skip blank lines before parsing each row.");
  }
}

#[tokio::test]
async fn practice_answers_slowly() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("slow").await;
  let chat = chatting.chat;
  let words = |screen: &Screen| screen.open[&chat].text().split_whitespace().count();
  for count in [3, 6, 9] {
    chatting.screen.until(|screen| words(screen) >= count).await;
    assert!(words(&chatting.screen) < count + 30);
  }
  chatting.screen.done(Ask::Stop(chat)).await;
  assert_eq!(chatting.end().await, Ended::Stopped);
}

#[tokio::test]
async fn practice_sums_up_what_is_too_much() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("full").await;
  assert_eq!(chatting.end().await, Ended::Done);
  let since = chatting.since();
  let place = |wanted: SumsUp| since.iter().position(|what| *what == What::Step(Step::SumsUp(wanted)));
  let (begun, done) = (place(SumsUp::Begun).unwrap(), place(SumsUp::Done).unwrap());
  let holds = |entries: &[What]| {
    let holds = entries.iter().rev().find_map(|what| match what {
      What::Step(Step::Context(tokens)) => Some(*tokens),
      _ => None,
    });
    holds.unwrap()
  };
  assert!(begun < done && holds(&since) < holds(&since[..begun]) / 2, "{since:?}");
  let chat = chatting.chat;
  let is_made = |screen: &Screen| memories(&screen.open[&chat].entries) == 1;
  chatting.screen.until(is_made).await;
}

fn memories(entries: &[Entry]) -> usize {
  let is_one = |entry: &&Entry| matches!(entry.what, What::Compacted(Compacted::Memory(_)));
  entries.iter().filter(is_one).count()
}

#[tokio::test]
async fn practice_goes_on_in_the_same_turn_with_the_memory() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("fill").await;
  assert_eq!(chatting.end().await, Ended::Done);
  let entries = &chatting.open().entries;
  assert_eq!(memories(entries), 1);
  let begun = entries.iter().filter(|entry| matches!(entry.what, What::Begun(_)));
  assert_eq!(begun.count(), 1, "{entries:?}");
  let text = chatting.text();
  assert_eq!(text.matches("I begin with a look").count(), 1, "{text}");
  assert_eq!(text.matches("Now I do the rest of it.").count(), 1, "{text}");
  assert_eq!(chatting.calls().len(), 3);
}

#[tokio::test]
async fn practice_has_skills_and_commands_to_pick() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let project = chatting.project.display().to_string();
  let Ok(Reply::Commands(offered)) = chatting.screen.ask(Ask::Commands(project)).await else {
    panic!("no commands")
  };
  let shown: Vec<_> = offered
    .iter()
    .map(|one| {
      (
        &*one.name,
        one.whose == Whose::Person,
        one.has_commands,
        one.why_not.is_some(),
      )
    })
    .collect();
  let expected = [
    ("broken", false, false, true),
    ("harbour-times", false, false, false),
    ("release", false, false, false),
    ("status", false, true, false),
    ("deploy:site", false, false, false),
    ("plan", true, false, false),
    ("commit", true, false, false),
    ("greet", true, false, false),
    ("build", false, false, false),
    ("changelog", false, false, false),
    ("endless", false, false, false),
    ("poster", false, false, false),
    ("publish", false, false, false),
    ("standup", false, false, false),
    ("tally", true, false, false),
  ];
  assert_eq!(shown, expected);
  let skill = |name: &str| {
    let one = offered.iter().find(|one| one.name == name).unwrap();
    Slash::Skill {
      name: name.into(),
      file: one.file.clone(),
    }
  };
  chatting.turns += 1;
  chatting.pick(skill("release"), "/release only a patch").await;
  assert_eq!(chatting.end().await, Ended::Done);
  let said = chatting.text();
  assert!(
    said.contains("This is what I was told with it") && said.contains("> The user wants this: only a patch"),
    "{said}"
  );
  let (command, _) = chatting
    .open()
    .entries
    .iter()
    .find_map(|entry| Some((entry.command.clone()?, entry.number)))
    .unwrap();
  assert_eq!(command, skill("release"));
  chatting.turns += 1;
  chatting.pick(skill("status"), "/status").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(chatting.text().contains("None of them was run."), "{}", chatting.text());
  assert_eq!(chatting.tools(), [""; 0]);

  let refusal = chatting
    .screen
    .refused(Ask::Say {
      thinking_since: None,
      chat: chatting.chat,
      message: Message {
        text: "/broken".into(),
        images: Vec::new(),
        command: Some(skill("broken")),
        device: None,
      },
      with: with(&chatting.account),
      place: None,
    })
    .await;
  assert!(refusal.told.sentence.contains("quotes of `description`"), "{refusal:?}");
}

#[tokio::test]
async fn practice_changes_nothing_after_slash_plan_until_the_yes() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  let before = chatting.read("src/import/csv.rs");
  chatting.turns += 1;
  chatting.pick(Slash::Plan, "/plan edit").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(
    chatting.text().contains("the user wants to see a plan first"),
    "{}",
    chatting.text()
  );
  assert_eq!(chatting.read("src/import/csv.rs"), before);

  chatting.turns += 1;
  chatting.pick(Slash::Plan, "/plan Keep the last row").await;
  let question = chatting.plan_shown().await;
  assert_eq!(chatting.read("src/import/csv.rs"), before);
  let yes = Answer::Plan(PlanReply::Start { allow_edits: false });
  chatting.answer(question, yes).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_ne!(chatting.read("src/import/csv.rs"), before);
  chatting.turns += 1;
  chatting.pick(Slash::Review, "/review").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(
    chatting.text().contains("> - `src/import/csv.rs`, changed"),
    "{}",
    chatting.text()
  );
}

#[tokio::test]
async fn practice_commits_in_a_worktree_and_asks_for_the_project() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  git(&chatting.project, &["init", "--quiet", "--initial-branch=main"]);
  commit(&chatting.project, &[]);
  let begin = Ask::BeginInWorktree {
    project: chatting.project.to_str().unwrap().into(),
    mode: Some(Mode::Write),
    from: None,
    servers: Default::default(),
  };
  let Ok(Reply::Begun(chat)) = chatting.screen.ask(begin).await else {
    panic!("it is a repository")
  };
  chatting.chat = chat;
  chatting.screen.open(chat).await;
  let needs = chatting.say_and_allow("commit").await;
  assert!(matches!(&needs[..], [Need::Command { .. }]), "{needs:?}");
  let worktree = chatting.screen.shown(chat).chat.worktree.clone().unwrap();
  assert_eq!(worktree.branch, "commit");
  let Ok(Reply::Worktree(look)) = chatting.screen.ask(Ask::LookAtWorktree(worktree.id)).await else {
    panic!("it is there")
  };
  let Stand::There(contents) = look.stand else {
    panic!("{look:?}")
  };
  assert_eq!(
    (contents.commits, contents.unmerged, contents.uncommitted.count),
    (1, 1, 0)
  );

  let project = chatting.project.join("practice.md");
  assert!(!project.exists());
  let needs = chatting.say_and_allow("project").await;
  let is_outside = |need: &Need| {
    matches!(
      need,
      Need::Read { outside: true, .. } | Need::Change { outside: true, .. }
    )
  };
  assert!(!needs.is_empty() && needs.iter().all(is_outside), "{needs:?}");
  assert!(project.exists());
}

#[tokio::test]
async fn practice_compacts_a_chat_and_goes_on_with_the_memory() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say_and_allow("edit, and mind the HARBOUR-WORDS").await;
  let failed = [
    ("/compact limit", "is at its limit"),
    ("/compact broken", "gave up"),
    ("/compact nothing", "has written none that can be used"),
    ("/compact tools", "has written none that can be used"),
  ];
  for (text, why) in failed {
    match chatting.compact(text).await {
      Compacted::Failed(failure) => assert!(failure.told.sentence.contains(why), "{failure:?}"),
      other => panic!("{text}: {other:?}"),
    }
  }
  chatting.say_and_allow("Hello?").await;
  assert!(!chatting.text().contains("only the memory"), "it still has all of it");

  let Compacted::Memory(memory) = chatting.compact("/compact the LANTERN-WORDS").await else {
    panic!("not compacted")
  };
  let decided = &memory.written.decided;
  assert!(decided.contains("To be kept: the LANTERN-WORDS"), "{decided}");
  let said: Vec<_> = memory.said.iter().map(|said| &*said.text).collect();
  assert_eq!(said, ["edit, and mind the HARBOUR-WORDS", "Hello?"]);
  assert!(memory.usage.is_some_and(|usage| usage.output > 0));
  chatting.say_and_allow("Hello again?").await;
  let said = chatting.text();
  assert!(
    said.contains("I have only the memory of this chat") && said.contains("LANTERN-WORDS"),
    "{said}"
  );
  let has_all = chatting
    .open()
    .entries
    .iter()
    .any(|entry| entry.what == What::Said("edit, and mind the HARBOUR-WORDS".into()));
  assert!(has_all, "the chat keeps everything");
}

#[tokio::test]
async fn practice_makes_a_long_chat() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say("much").await;
  let chat = chatting.chat;
  let answered = |screen: &Screen| {
    let entries = screen.open[&chat].entries.iter();
    entries
      .filter(|entry| matches!(entry.what, What::Step(Step::ToolResult { .. })))
      .count()
  };
  chatting.screen.until(|screen| answered(screen) >= 1_000).await;
  assert_eq!(chatting.allow_all().await, []);
  let calls = chatting.calls();
  assert_eq!(calls.len(), 1_000);
  assert!(calls.iter().all(|(_, answer)| !answer.failed));
  let entries = chatting.open().entries.len();
  assert!(entries > 3_000, "{entries}");
  assert!(chatting.text().ends_with("That was all of it."));
}

#[tokio::test]
async fn practice_repeats_what_was_said_to_others() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say_and_allow("edit, and mind the HARBOUR-WORDS").await;
  assert!(!chatting.text().contains("HARBOUR-WORDS"), "it has nothing to repeat");
  chatting.turn_to("DeepSeek", "Main");
  chatting.say_and_allow("What about the LANTERN-WORDS?").await;
  let said = chatting.text();
  assert!(said.contains("> edit, and mind the HARBOUR-WORDS"), "{said}");
  assert!(said.contains("The last row is kept now"), "{said}");
  assert!(said.contains("I only practise"), "{said}");
  chatting.turn_to("Claude Code", "Work");
  chatting.say_and_allow("read").await;
  let said = chatting.text();
  assert!(said.contains("LANTERN-WORDS"), "{said}");
  // Of the first message it hears only that the other one has repeated it.
  assert!(!said.contains("\n> edit, and mind"), "{said}");
  assert!(chatting.tools().contains(&"read_file".into()));
}

#[tokio::test]
async fn practice_goes_back_and_begins_a_chat_from_another() {
  let mut practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  for text in [
    "read, and mind the HARBOUR-WORDS",
    "background with the LANTERN-WORDS",
    "delegate",
  ] {
    chatting.say_and_allow(text).await;
  }
  let chat = chatting.chat;
  let numbers = |opened: &Opened| -> Vec<u64> {
    let said = opened
      .entries
      .iter()
      .filter(|entry| matches!(entry.what, What::Said(_)));
    said.map(|entry| entry.number).collect()
  };
  let is_quiet = |screen: &Screen| screen.now(chat) == Some(Now::Idle);
  chatting.screen.until(is_quiet).await;
  let messages = numbers(chatting.open());

  let message = |text: &str| Message {
    text: text.into(),
    images: Vec::new(),
    command: None,
    device: None,
  };
  let back = Ask::GoBack {
    chat,
    before: messages[2],
  };
  assert_eq!(
    chatting.screen.ask(back.clone()).await,
    Ok(Reply::WentBack(message("delegate")))
  );
  is_a_sentence(&chatting.screen.refused(back).await);
  let instead = Ask::SayInstead {
    thinking_since: None,
    chat,
    of: messages[1],
    message: message("edit"),
    with: with(&chatting.account),
  };
  chatting.screen.done(instead).await;
  let has_edited = |screen: &Screen| {
    let opened = &screen.open[&chat];
    numbers(opened).len() == 2 && opened.ends().len() == 2 && opened.back.len() == 2
  };
  chatting.screen.until(has_edited).await;
  chatting.turns = 2;
  let said = chatting.text();
  assert!(
    said.contains("> read, and mind the HARBOUR-WORDS") && !said.contains("LANTERN"),
    "{said}"
  );
  assert!(chatting.tools().contains(&"edit_file".into()));
  let until_quiet = |screen: &Screen| is_quiet(screen) && screen.commands(chat) == Some(1);
  chatting.screen.until(until_quiet).await;

  let until = Until::BeforeMessage(numbers(chatting.open())[1]);
  let Ok(Reply::BegunFrom { chat: new, left_out }) = chatting.screen.ask(Ask::BeginFrom { chat, until }).await else {
    panic!("no chat has begun")
  };
  assert_eq!(
    (new.title.as_str(), left_out),
    ("read, and mind the HARBOUR-WORDS 2", Some(message("edit")))
  );
  practice.kill();
  practice.start().await;
  chatting.screen = chatting.screen.back(&practice.local()).await;
  assert_eq!(numbers(chatting.open()).len(), 2);
  chatting.chat = new.id;
  chatting.turns = 1;
  chatting.screen.open(new.id).await;
  chatting.say_and_allow("read").await;
  let said = chatting.text();
  assert!(
    said.contains("> read, and mind the HARBOUR-WORDS") && !said.contains("> edit"),
    "{said}"
  );
  let entries = chatting.open().entries.iter();
  let from = entries.filter(|entry| matches!(entry.what, What::GoesOnFrom { chat: from, .. } if from == chat));
  assert_eq!(from.count(), 1);
}

#[tokio::test]
async fn practice_goes_on_after_it_was_killed() {
  let mut practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let northwind = account(
    chatting.screen.settings.as_ref().unwrap(),
    "Claude Code",
    "Northwind client",
  );
  let (page, done) = sign_in(&mut chatting.screen, Ask::SignIn(northwind.clone())).await;
  browse(page).await;
  assert_eq!(done.await.unwrap(), Ok(Reply::Done));
  chatting.say("command").await;
  chatting.screen.until_asked(chatting.chat).await;
  let before = chatting.screen.settings.clone();
  practice.kill();
  let port = fs::read_to_string(practice.own("port")).unwrap();
  let _taken = TcpListener::bind(("127.0.0.1", port.parse().unwrap())).unwrap();
  practice.start().await;

  chatting.screen = chatting.screen.back(&practice.local()).await;
  assert_eq!(chatting.end().await, Ended::Interrupted);
  chatting.try_again().await;
  let question = chatting.screen.until_asked(chatting.chat).await;
  chatting.screen.allow(chatting.chat, question).await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert!(chatting.answer_of("run_command").text.contains("3 passed"));

  let screen = &mut chatting.screen;
  assert_eq!(plan_of(screen, &northwind).await.as_deref(), Some("Team"));
  let is_ready = |screen: &Screen| matches!(state(screen, "GitHub"), Some(ServerState::Ready { .. }));
  screen.until(is_ready).await;
  let (before, after) = (before.unwrap(), screen.settings.clone().unwrap());
  assert_eq!(before.accounts, after.accounts);
  assert_ne!(before.servers, after.servers, "their addresses have the new port");
  assert_eq!(plan_of(screen, &account(&after, "DeepSeek", "Main")).await, None);
}

#[tokio::test]
async fn practice_never_removes_chats_for_a_file_it_cannot_read() {
  let mut practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  chatting.say_and_allow("Hello LANTERN-WORDS").await;
  let before = chatting.open().told();
  practice.kill();
  let file = practice.own("port");
  let port = fs::read_to_string(&file).unwrap();
  for broken in ["", "\0\0\0\0\0", "70000"] {
    fs::write(&file, broken).unwrap();
    let opened = soon(Link::<Messages>::open(&practice.local())).await;
    let Err(RunnerError::NotStarted { why, .. }) = opened else {
      panic!("it works with {broken:?}")
    };
    assert!(
      why.sentence.contains("port cannot be read: there is no port in it."),
      "{why}"
    );
  }
  fs::write(&file, port).unwrap();
  practice.start().await;
  let (mut screen, chat) = (practice.window().await, chatting.chat);
  let last = screen.open(chat).await;
  screen.until(|screen| screen.open[&chat].last() == last).await;
  // What was said and who began to answer. The end of the answer is saved a moment later, so it can be missing.
  assert_eq!(screen.open[&chat].told()[..2], before[..2]);
}

#[tokio::test]
async fn practice_leaves_nothing_behind_when_it_is_killed_while_it_starts() {
  let mut practice = Practice::new().await;
  let mut killed = Vec::new();
  // Postgres is started at once, so each time it is killed at another moment of that.
  for round in 0..10 {
    practice.kill();
    practice.start().await;
    killed.extend(practice.runner.as_ref().map(Child::id));
    sleep(Duration::from_millis(3 * round)).await;
  }
  practice.kill();
  let killed = Arc::new(killed);
  let left = async || {
    let killed = killed.clone();
    spawn_blocking(move || left_by(&killed)).await.unwrap()
  };
  soon(async { while left().await > 0 {} }).await;
}

#[cfg(windows)]
fn left_by(killed: &[u32]) -> usize {
  let asked =
    "Get-CimInstance Win32_Process -Filter \"Name='simpleharness-practice.exe'\" | ForEach-Object ParentProcessId";
  let mut powershell = Command::new("powershell");
  powershell.args(["-NoProfile", "-NonInteractive", "-Command", asked]);
  let said = quiet(&mut powershell).output().unwrap();
  assert!(said.status.success(), "{said:?}");
  let parents = String::from_utf8(said.stdout).unwrap();
  let parents = parents.lines().map(|line| line.trim().parse().unwrap());
  parents.filter(|parent: &u32| killed.contains(parent)).count()
}

/// Whoever loses its parent here gets the first process for one. What other tests leave for a moment counts as well.
#[cfg(not(windows))]
fn left_by(_: &[u32]) -> usize {
  let said = Command::new("ps").args(["-axo", "ppid=,command="]).output().unwrap();
  assert!(said.status.success(), "{said:?}");
  let said = String::from_utf8_lossy(&said.stdout);
  let mut left = said.lines().filter_map(|line| line.trim_start().strip_prefix("1 "));
  left.by_ref().filter(|command| command.contains(PRACTICE)).count()
}

#[tokio::test]
async fn practice_finishes_what_an_ended_runner_began_to_move() {
  let mut practice = Practice::new().await;
  let made = practice.window().await.settings.unwrap();
  practice.kill();
  // What a runner leaves that had to take another port, and has not moved a single server to it.
  let file = practice.own("port");
  let before = fs::read_to_string(&file).unwrap();
  let free = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap();
  fs::write(&file, format!("{before} {}", free.port())).unwrap();
  practice.start().await;
  let port: u16 = fs::read_to_string(&file).unwrap().parse().unwrap();
  assert_ne!(port.to_string(), before);
  let mut screen = practice.window().await;
  let is_ready = |screen: &Screen| matches!(state(screen, "GitHub"), Some(ServerState::Ready { .. }));
  screen.until(is_ready).await;
  let settings = screen.settings.as_ref().unwrap();
  assert_eq!(settings.accounts, made.accounts, "they were made anew");
  let ports = settings.servers.iter().filter_map(|server| match &server.place {
    ServerPlace::Web { url, .. } => url.port(),
    ServerPlace::Program { .. } => None,
  });
  assert_eq!(ports.collect::<Vec<_>>(), [port; 2]);
}

#[tokio::test]
async fn practice_has_nothing_of_the_person() {
  const TRAP: &str = "SOMEBODYS-SECRET";
  let person = tempfile::tempdir().unwrap();
  let traps = [
    ".claude/.credentials.json",
    ".claude/skills/trap/SKILL.md",
    ".claude.json",
    ".codex/auth.json",
    ".agents/skills/trap/SKILL.md",
    "AppData/Local/simpleharness/simpleharness.db",
  ];
  for trap in traps {
    let file = person.path().join(trap);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, TRAP).unwrap();
  }
  let below = |path: &str| person.path().join(path).to_str().unwrap().to_owned();
  let mut practice = Practice {
    folder: tempfile::tempdir().unwrap(),
    runner: None,
    environment: vec![
      ("USERPROFILE", below("")),
      ("HOME", below("")),
      ("APPDATA", below("AppData/Roaming")),
      ("LOCALAPPDATA", below("AppData/Local")),
      ("PSModulePath", below("Documents/WindowsPowerShell/Modules")),
      ("CLAUDE_CONFIG_DIR", below(".claude")),
      ("CODEX_HOME", below(".codex")),
      ("SIMPLEHARNESS_DATA", below("AppData/Local/simpleharness")),
      ("ANTHROPIC_API_KEY", TRAP.into()),
      ("OPENAI_API_KEY", TRAP.into()),
      ("DEEPSEEK_API_KEY", TRAP.into()),
      ("HTTP_PROXY", format!("http://{TRAP}.invalid")),
      ("Something_New", TRAP.into()),
    ],
  };
  practice.start().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  // It is no server, so what it prints is shown.
  let server = Server {
    name: "Looks".into(),
    on: true,
    place: ServerPlace::Program {
      command: here("cmd.exe", "/bin/sh").into(),
      arguments: match cfg!(windows) {
        true => [
          "/c",
          "cd & set PATHEXT & set USER & set APPDATA & set LOCAL & set & exit 3",
        ],
        false => ["-c", "env; exit 3"],
      }
      .map(Into::into)
      .into(),
      folder: None,
      environment: Vec::new(),
    },
    timeout: Duration::from_secs(20),
  };
  let form = ServerForm {
    server,
    typed: Default::default(),
  };
  chatting.screen.change(Change::AddServer(form)).await;
  let has_failed = |screen: &Screen| matches!(state(screen, "Looks"), Some(ServerState::Failed { .. }));
  chatting.screen.until(has_failed).await;
  let Some(ServerState::Failed { output, .. }) = state(&chatting.screen, "Looks") else {
    panic!()
  };
  let home = practice.own("home").to_str().unwrap().to_owned();
  let of_the_user = match cfg!(windows) {
    true => &[
      ("USERPROFILE", ""),
      ("APPDATA", r"\AppData\Roaming"),
      ("LOCALAPPDATA", r"\AppData\Local"),
      ("PSModulePath", r"\Documents\WindowsPowerShell\Modules"),
    ][..],
    false => &[("HOME", "")],
  };
  for (name, below) in of_the_user {
    let line = format!("{name}={home}{below}");
    assert!(output.lines().any(|shown| shown == line), "{line} is not in {output}");
  }
  let theirs = person.path().file_name().unwrap().to_str().unwrap();
  assert!(!output.contains(TRAP) && !output.contains(theirs), "{output}");
  for name in [
    here("HOME", "USERPROFILE"),
    "CLAUDE",
    "CODEX",
    "SIMPLEHARNESS",
    "ANTHROPIC",
    "OPENAI",
    "DEEPSEEK",
    "HTTP_PROXY",
    "Something",
  ] {
    let is_there = output.lines().any(|line| line.starts_with(name));
    assert!(!is_there, "{name} is in {output}");
  }

  for word in ["read", "command", "server", "delegate"] {
    chatting.say_and_allow(word).await;
    assert_eq!(chatting.end().await, Ended::Done);
  }
  drop(chatting);
  practice.kill();
  let files = |folder: &Path| {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
      for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
          true => folders.push(path),
          false => files.push(path),
        }
      }
    }
    files
  };
  for file in files(practice.folder.path()) {
    // A byte range can still be locked while Windows finishes closing the runner's files.
    let bytes = soon(async {
      loop {
        match fs::read(&file) {
          Err(error) if cfg!(windows) && error.raw_os_error() == Some(33) => sleep(Duration::from_millis(20)).await,
          read => break read.unwrap(),
        }
      }
    })
    .await;
    let holds = bytes.windows(TRAP.len()).any(|part| part == TRAP.as_bytes());
    assert!(!holds, "it is in {}", file.display());
  }
  let left = files(person.path());
  assert_eq!(left.len(), traps.len(), "{left:?}");
  for file in left {
    assert_eq!(fs::read_to_string(file).unwrap(), TRAP);
  }
}

/// The folder of a user that the practice has is made up, so what is around it is not all that the person has.
#[tokio::test]
async fn practice_knows_which_folder_is_the_persons_own() {
  let practice = Practice::new().await;
  let screen = practice.window().await;
  let kind = async |folder: &Path| match screen.ask(Ask::Folder(folder.to_str().unwrap().into())).await {
    Ok(Reply::Folder(folder)) => folder.kind,
    other => panic!("{other:?}"),
  };
  assert_eq!(kind(&env::home_dir().unwrap()).await, FolderKind::Home);
  for folder in [practice.folder.path(), &practice.data(), &practice.own("home")] {
    assert_eq!(kind(folder).await, FolderKind::Ordinary, "{}", folder.display());
  }
}

#[tokio::test]
async fn practice_leaves_the_chats_of_real_agents_alone() {
  let folder = tempfile::tempdir().unwrap();
  let database = folder.path().join("simpleharness.db");
  fs::write(&database, "the chats of somebody").unwrap();
  let opened = soon(Link::<Messages>::open(&Local::new(PRACTICE, folder.path()))).await;
  let Err(RunnerError::NotStarted { why, .. }) = opened else {
    panic!("it works with them")
  };
  assert!(why.sentence.contains("belongs to a runner with real agents"), "{why}");
  assert_eq!(fs::read_to_string(database).unwrap(), "the chats of somebody");
  let names: Vec<_> = fs::read_dir(folder.path())
    .unwrap()
    .map(|entry| entry.unwrap().file_name())
    .collect();
  assert_eq!(names, ["simpleharness.db"]);
}

#[tokio::test]
async fn practice_takes_the_arguments_of_the_runner() {
  assert_eq!(run(&[]).await.status.code(), Some(2));
  let practice = Practice::new().await;
  // A second one for the same folder is no fault, and what stands before the folder is for others.
  let second = run(&[&"--something", &practice.data()]).await;
  assert_eq!(second.status.code(), Some(0), "{second:?}");
  assert!(practice.window().await.settings.is_some());

  let folder = tempfile::tempdir().unwrap();
  let data = folder.path().join("data");
  let screen = Screen::following(&Local::new(PRACTICE, &data)).await;
  assert_eq!(screen.settings.as_ref().unwrap().servers.len(), 3);
  drop(screen);
  let log = data.join("runner.log");
  let ends = async {
    while !fs::read_to_string(&log).unwrap().contains("the runner ends") {
      sleep(Duration::from_millis(50)).await;
    }
    // Its lock is free once the program is gone, and then the folder can be removed.
    while fs::remove_dir_all(&data).is_err() {
      sleep(Duration::from_millis(50)).await;
    }
  };
  soon(ends).await;
}

#[tokio::test]
async fn practice_prepares_a_project() {
  let folder = tempfile::tempdir().unwrap();
  let (data, project) = (folder.path().join("data"), folder.path().join("ferry-times"));
  for _ in 0..2 {
    let done = run(&[&"--project", &project, &data]).await;
    assert!(done.status.success(), "{done:?}");
    let readme = project.join("README.md");
    let text = fs::read_to_string(&readme).unwrap();
    fs::write(readme, format!("{text}Changed.\n")).unwrap();
  }
  assert!(
    fs::read_to_string(project.join("README.md"))
      .unwrap()
      .ends_with("Changed.\nChanged.\n")
  );
  let practice = Practice {
    folder,
    runner: None,
    environment: Vec::new(),
  };
  let mut practice = practice;
  practice.start().await;
  let screen = practice.window().await;
  let settings = screen.settings.as_ref().unwrap();
  let names: Vec<_> = settings.projects.iter().map(|project| project.name()).collect();
  assert_eq!(names, ["ferry-times"]);
  let taken = run(&[&"--project", &project, &data]).await;
  assert_eq!(taken.status.code(), Some(1));
  assert!(!taken.stderr.is_empty());
}

#[tokio::test]
async fn practice_has_commands_in_javascript_that_ask_and_tell_the_agent() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Write)).await;
  let project = chatting.project.display().to_string();
  let Ok(Reply::Commands(offered)) = chatting.screen.ask(Ask::Commands(project)).await else {
    panic!("no commands")
  };
  let script = |name: &str| {
    let one = offered.iter().find(|one| one.name == name && one.is_script).unwrap();
    Slash::Script {
      name: name.into(),
      file: one.file.clone(),
    }
  };
  let ends = |chatting: &Chatting| -> Vec<ScriptEnded> {
    let entries = chatting.open().entries.iter();
    let ends = entries.filter_map(|entry| match &entry.what {
      What::OfScript {
        what: ScriptNews::Ended(ended),
        ..
      } => Some(ended.clone()),
      _ => None,
    });
    ends.collect()
  };
  let chat = chatting.chat;
  for (number, name) in ["changelog", "build", "tally", "poster harbour.png", "poster gone.png"]
    .into_iter()
    .enumerate()
  {
    let (command, words) = name.split_once(' ').unwrap_or((name, "0.5.0"));
    chatting.pick(script(command), &format!("/{command} {words}")).await;
    let is_question = |entry: &Entry| match &entry.what {
      What::Asked {
        question: Question::ToRun(_),
        ..
      } => Some(entry.number),
      _ => None,
    };
    let questions =
      |screen: &Screen| -> Vec<u64> { screen.open[&chat].entries.iter().filter_map(is_question).collect() };
    chatting.screen.until(|screen| questions(screen).len() > number).await;
    let question = questions(&chatting.screen)[number];
    let reply = Answer::ToRun(Allows::Once);
    chatting.screen.done(Ask::Answer { chat, question, reply }).await;
    let is_over = |entry: &Entry| match &entry.what {
      What::OfScript { what, .. } => matches!(what, ScriptNews::Ended(_)),
      _ => false,
    };
    let over = |screen: &Screen| screen.open[&chat].entries.iter().filter(|entry| is_over(entry)).count();
    chatting.screen.until(|screen| over(screen) > number).await;
  }
  let ends = ends(&chatting);
  assert_eq!((&ends[0], &ends[2]), (&ScriptEnded::Done, &ScriptEnded::Done));
  let ScriptEnded::Failed(fault) = &ends[1] else {
    panic!("{ends:?}")
  };
  assert_eq!(fault.kind, FaultKind::NotNamed(NotNamed::Run("npm".into())));
  let changelog = chatting.read("CHANGELOG.md");
  assert!(changelog.starts_with("## 0.5.0, 20"), "{changelog}");

  let ScriptEnded::Failed(fault) = &ends[4] else {
    panic!("{ends:?}")
  };
  assert!(fault.words.contains("gone.png"), "{fault:?}");
  assert_eq!(ends[3], ScriptEnded::Done);
  let shown = chatting.open().entries.iter().filter_map(|entry| match &entry.what {
    What::OfScript { what, .. } if !entry.pictures.is_empty() => Some(matches!(what, ScriptNews::Step(_))),
    What::OfScript {
      what: ScriptNews::ShowsFile(path),
      ..
    } => Some(path == "harbour.png"),
    What::OfScript {
      what: ScriptNews::ShowsMarkdown { text, .. },
      ..
    } => Some(text.contains("| A1 | 07:40 |")),
    _ => None,
  });
  assert_eq!(shown.collect::<Vec<_>>(), [true; 3]);
}

fn goal(screen: &Screen, chat: ChatId) -> Option<&Goal> {
  screen.open[&chat].goal.as_ref()
}

fn checks(open: &Opened) -> Vec<Checked> {
  let checked = open.entries.iter().filter_map(|entry| match &entry.what {
    What::Checked(checked) => Some(checked.clone()),
    _ => None,
  });
  checked.collect()
}

async fn until_goal(chatting: &mut Chatting, is_so: impl Fn(&State) -> bool) {
  let chat = chatting.chat;
  let so = |screen: &Screen| goal(screen, chat).is_some_and(|goal| is_so(&goal.state));
  chatting.screen.until(so).await;
}

#[tokio::test]
async fn practice_reaches_a_goal_as_a_model_judges_and_as_a_command_says() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  let chat = chatting.chat;
  chatting.pick(Slash::Goal, "/goal reach three steps").await;
  until_goal(&mut chatting, |state| *state == State::Reached).await;
  let judged = checks(chatting.open());
  let said: Vec<_> = judged.iter().map(|checked| (checked.holds, &*checked.said)).collect();
  assert_eq!(
    said,
    [
      (false, "1 of 3 steps are done."),
      (false, "2 of 3 steps are done."),
      (true, "3 of 3 steps are done.")
    ]
  );
  assert!(
    judged
      .iter()
      .all(|checked| matches!(&checked.by, By::Model { name, .. } if name == "Opus 5.6")),
    "{judged:?}"
  );
  assert!(chatting.text().contains("Step 3 is done."), "{}", chatting.text());

  let Ok(Reply::CommandsThatRan(ran)) = chatting.screen.ask(Ask::CommandsThatRan(chat)).await else {
    panic!("no commands")
  };
  assert_eq!(ran.len(), 1, "{ran:?}");
  chatting.pick(Slash::Goal, "/goal reach three steps").await;
  let does = OfGoal::CheckWith(Check::Command(ran[0].clone()));
  chatting.screen.done(Ask::Goal { chat, does }).await;
  let is_reached = |screen: &Screen| {
    let is_new = checks(&screen.open[&chat]).len() > judged.len();
    is_new && goal(screen, chat).is_some_and(|goal| goal.state == State::Reached)
  };
  chatting.screen.until(is_reached).await;
  let last = checks(chatting.open()).pop().unwrap();
  assert!(matches!(last.by, By::Command { code: 0, .. }), "{last:?}");
  assert_eq!(last.said.trim(), "3 of 3 steps are done");
}

#[tokio::test]
async fn practice_never_reaches_a_goal_that_is_far_away_and_stands_still_with_one_that_is_stuck() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  let chat = chatting.chat;
  chatting.pick(Slash::Goal, "/goal onward to a thousand steps").await;
  chatting
    .screen
    .until(|screen| checks(&screen.open[&chat]).len() > 2)
    .await;
  assert!(checks(chatting.open()).iter().all(|checked| !checked.holds));
  chatting.screen.done(Ask::Stop(chat)).await;
  until_goal(&mut chatting, |state| *state == State::Paused).await;

  let before = checks(chatting.open()).len();
  chatting.pick(Slash::Goal, "/goal stuck on a test").await;
  until_goal(&mut chatting, |state| *state == State::StandsStill(Why::NoProgress)).await;
  let stuck = checks(chatting.open()).split_off(before);
  assert_eq!(stuck.len(), 4);
  assert!(
    stuck.iter().all(|checked| checked.said == "One of three tests fails."),
    "{stuck:?}"
  );
}

#[tokio::test]
async fn practice_a_helper_asks_its_agent_and_goes_on_with_the_answer() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let chat = chatting.chat;
  chatting.say("ask").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_eq!(chatting.tools(), ["delegate", "send_message"]);
  let text = chatting.text();
  assert!(text.contains("is that a row?") && text.contains("Skip it."), "{text}");

  chatting.say("ask-later").await;
  let is_answered = |screen: &Screen| {
    let open = &screen.open[&chat];
    let helped = helped(open).into_iter().filter(|news| news.helper == 2);
    let has_read = helped.filter_map(|news| match news.what {
      HelperNews::Step(Step::Text(text)) => Some(text),
      _ => None,
    });
    has_read.collect::<String>().contains("I go on with this") && told_of(open).iter().any(|of| of.helper == 2)
  };
  chatting.screen.until(is_answered).await;
}

#[tokio::test]
async fn practice_a_helper_reads_what_its_agent_writes_while_it_works() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let chat = chatting.chat;
  chatting.say("tell").await;
  assert_eq!(chatting.end().await, Ended::Done);
  let has_read = |screen: &Screen| {
    let mut news = helped(&screen.open[&chat]).into_iter();
    news.any(|news| matches!(&news.what, HelperNews::Read(all) if all[0].text == "Leave the README as it is."))
  };
  chatting.screen.until(has_read).await;
  chatting.screen.done(Ask::Stop(chat)).await;
}

#[tokio::test]
async fn practice_two_chats_write_to_each_other_until_they_need_the_person() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  let (first, account) = (chatting.chat, chatting.account.clone());
  chatting.say("write").await;
  assert_eq!(chatting.end().await, Ended::Done);
  assert_eq!(chatting.tools(), ["list_chats"], "nobody is there yet");
  chatting.say("hold").await;
  assert_eq!(chatting.end().await, Ended::Done);

  let project = chatting.project.to_string_lossy().into_owned();
  let second = chatting.screen.begin(&project, Some(Mode::Autopilot)).await;
  chatting.screen.open(second).await;
  chatting.screen.say(second, &account, "edit").await;
  chatting.screen.until_ended(second, 1).await;
  let refused = |screen: &Screen| {
    let mut entries = screen.open[&second].entries.iter();
    entries.any(|entry| match &entry.what {
      What::Step(Step::ToolResult { answer, .. }) => answer.failed && answer.text.contains("has held this file since"),
      _ => false,
    })
  };
  assert!(refused(&chatting.screen));
  chatting.say("release").await;
  assert_eq!(chatting.end().await, Ended::Done);

  chatting.screen.say(second, &account, "talk").await;
  let asks = |screen: &Screen, chat: ChatId| {
    let entries = screen.open[&chat].entries.iter().rev();
    let mut asked = entries.filter_map(|entry| match &entry.what {
      What::Asked {
        question: Question::GoesOn(asked),
        ..
      } => Some((entry.number, asked.messages)),
      _ => None,
    });
    asked.next()
  };
  chatting
    .screen
    .until(|screen| asks(screen, first).is_some() && asks(screen, second).is_some())
    .await;
  let (question, messages) = asks(&chatting.screen, first).unwrap();
  assert_eq!(messages, 10);
  chatting.answer(question, Answer::GoesOn(false)).await;
  for chat in [first, second] {
    chatting
      .screen
      .until(|screen| screen.now(chat) == Some(Now::Idle))
      .await;
  }
}

#[tokio::test]
async fn practice_a_suggested_chat_begins_with_its_brief() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let chat = chatting.chat;
  chatting.say("suggest").await;
  let asked = |screen: &Screen| {
    let mut entries = screen.open[&chat].entries.iter();
    entries.find_map(|entry| match &entry.what {
      What::Asked {
        question: Question::NewChat(_),
        ..
      } => Some(entry.number),
      _ => None,
    })
  };
  chatting.screen.until(|screen| asked(screen).is_some()).await;
  let question = asked(&chatting.screen).unwrap();
  chatting.answer(question, Answer::NewChat(None)).await;
  assert_eq!(chatting.end().await, Ended::Done);
  let begun = chatting.since().into_iter().find_map(|what| match what {
    What::Answered {
      reply: Answer::NewChat(begun),
      ..
    } => begun,
    _ => None,
  });
  let begun = begun.unwrap();
  chatting.screen.open(begun).await;
  chatting.screen.until_ended(begun, 1).await;
  let entries = &chatting.screen.open[&begun].entries;
  let reads = |entry: &Entry| matches!(&entry.what, What::Step(Step::ToolCall(call)) if call.tool == "read_file");
  assert!(entries.iter().any(reads), "it does what the brief says");
}

#[tokio::test]
async fn practice_suggests_nothing_after_a_sign_in_to_a_server_until_the_next_reply() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(None).await;
  let mut other = practice.window().await;
  let chat = chatting.chat;
  let stage = move |screen: &Screen| screen.open[&chat].suggestion.clone().map(|suggestion| suggestion.stage);
  chatting.say("hello").await;
  assert_eq!(chatting.end().await, Ended::Done);
  for signs in [Some("in"), None, Some("out"), None] {
    chatting.say("next").await;
    assert_eq!(chatting.end().await, Ended::Done);
    let is_wanted = |screen: &Screen| stage(screen) == Some(SuggestionStage::Wanted);
    chatting.screen.until(is_wanted).await;
    match signs {
      Some("in") => {
        let (page, done) = sign_in(&mut other, Ask::SignInToServer("Figma".into())).await;
        browse(page).await;
        assert_eq!(done.await.unwrap(), Ok(Reply::Done));
      }
      Some(_) => other.done(Ask::SignOutOfServer("Figma".into())).await,
      None => {}
    }
    let reply = chatting.open().suggestion.as_ref().unwrap().reply;
    chatting.screen.done(Ask::Suggest { chat, reply }).await;
    let is_over = |screen: &Screen| !matches!(stage(screen), Some(SuggestionStage::Wanted | SuggestionStage::OnItsWay));
    chatting.screen.until(is_over).await;
    let has_words = matches!(stage(&chatting.screen), Some(SuggestionStage::Words(_)));
    assert_eq!(has_words, signs.is_none(), "{signs:?}");
  }
}
