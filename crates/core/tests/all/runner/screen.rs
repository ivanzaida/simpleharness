use std::collections::{BTreeMap, VecDeque};
use std::io::{Write, stdout};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::{JoinHandle, spawn};
use std::time::{Duration, Instant};

use simpleharness_link::agent::{AccountUsage, Checked, Limit, Standing};
use simpleharness_link::approval::{Decision, Mode};
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{
  ChatId, Entry, Message, Next, Now, Question, Reply as Answer, Suggestion, Waiting, WaitingParts, What,
};
use simpleharness_link::crash::Crash;
use simpleharness_link::goal::Goal;
use simpleharness_link::later::Planned;
use simpleharness_link::mail::{HeldFile, NotRead};
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply, Shown, With};
use simpleharness_link::notice::Notice;
use simpleharness_link::project::Origin;
use simpleharness_link::runner::{Runner, RunnerError};
use simpleharness_link::scripts::{ForWindow, Script};
use simpleharness_link::server::ServerStatus;
use simpleharness_link::settings::{AgentKind, Change, NewAccount, Settings};
use simpleharness_link::task::Task;
use simpleharness_link::terminal::{Said, Terminal};
use simpleharness_link::turn::{Ended, Step};
use simpleharness_link::update::Update;
use simpleharness_link::window::{Heard, Link};
use simpleharness_link::woken::Untold;
use tokio::time::timeout;
use url::Url;

/// Up to three builds run beside the tests.
pub const SOON: Duration = Duration::from_secs(60);

/// Not optimized, one ask with 63 MiB takes 40 seconds on a computer that does nothing else.
pub const FOR_THE_LONGEST: Duration = Duration::from_secs(600);
/// `scripts/dev.py test` stops a program that says nothing for two minutes.
const SAYS_SOMETHING: Duration = Duration::from_secs(45);
const WHOLE_TEST: Duration = Duration::from_secs(3600);

pub async fn soon<T>(what: impl Future<Output = T>) -> T {
  timeout(SOON, what).await.expect("in time")
}

pub struct SaysItWorks {
  is_over: Option<Sender<()>>,
  says: Option<JoinHandle<()>>,
}

impl SaysItWorks {
  /// In a thread of its own, for a runtime also waits for its threads after its last task has ended.
  pub fn begin() -> Self {
    let (is_over, over) = channel::<()>();
    let says = spawn(move || {
      let begun = Instant::now();
      // It ends as well, so that a test that stands still is stopped.
      while begun.elapsed() < WHOLE_TEST && over.recv_timeout(SAYS_SOMETHING) == Err(RecvTimeoutError::Timeout) {
        // Not with `println`, which is kept back until the test is over.
        let _ = writeln!(
          stdout().lock(),
          "A test with the longest message works for {} s",
          begun.elapsed().as_secs()
        );
      }
    });
    Self {
      is_over: Some(is_over),
      says: Some(says),
    }
  }
}

impl Drop for SaysItWorks {
  fn drop(&mut self) {
    self.is_over.take();
    let _ = self.says.take().map(JoinHandle::join);
  }
}

pub struct Screen {
  pub link: Link<Messages>,
  heard: Heard<Messages>,
  pub settings: Option<Settings>,
  pub servers: Option<Vec<ServerStatus>>,
  pub limits: Option<Vec<Limit>>,
  pub usage: Option<Vec<AccountUsage>>,
  pub held: Vec<HeldFile>,
  pub not_read: Vec<NotRead>,
  pub worktrees_changed: usize,
  pub origins: BTreeMap<String, Option<Origin>>,
  pub notices: BTreeMap<ChatId, Option<Notice>>,
  /// Of the last one that came, by its chat.
  pub marks: BTreeMap<ChatId, u64>,
  pub terminals: BTreeMap<ChatId, Terminal>,
  pub terminal_is_possible: bool,
  pub update: Option<Update>,
  pub crash: Option<Box<Crash>>,
  pub chats: Option<BTreeMap<ChatId, Shown>>,
  pub open: BTreeMap<ChatId, Opened>,
  looks: u64,
  pub patience: Duration,
  pub passed_over: usize,
  pub pages: Vec<Url>,
  pub came_back: Vec<(u64, String)>,
  pub in_page: VecDeque<News>,
  pub from_scripts: Vec<(ChatId, Script, ForWindow)>,
}

#[derive(Clone, Debug, Default)]
pub struct Opened {
  look: u64,
  pub entries: Vec<Entry>,
  /// `None` until it was told of them.
  pub tasks: Option<Vec<Task>>,
  pub files: Option<Vec<Edited>>,
  pub waiting: Option<Vec<Waiting>>,
  parts: WaitingParts,
  pub entered: Vec<(u64, u64)>,
  pub untold: Vec<Untold>,
  pub planned: Vec<Planned>,
  pub goal: Option<Goal>,
  pub suggestion: Option<Suggestion>,
  pub lost: Option<String>,
  /// Where the runner took entries back.
  pub back: Vec<u64>,
}

impl Opened {
  pub fn last(&self) -> u64 {
    self.entries.last().map_or(0, |entry| entry.number)
  }

  fn add(&mut self, entries: Vec<Entry>) {
    for entry in entries {
      assert!(entry.number > self.last(), "{entry:?} came after {}", self.last());
      self.entries.push(entry);
    }
  }

  pub fn told(&self) -> Vec<(u64, What)> {
    let mut told: Vec<(u64, What)> = Vec::new();
    for entry in &self.entries {
      match (told.last_mut(), &entry.what) {
        (Some((number, What::Step(Step::Text(before)))), What::Step(Step::Text(piece))) => {
          before.push_str(piece);
          *number = entry.number;
        }
        _ => told.push((entry.number, entry.what.clone())),
      }
    }
    told
  }

  pub fn ends(&self) -> Vec<Ended> {
    let ends = self.entries.iter().filter_map(|entry| match &entry.what {
      What::Ended(ended) => Some(ended.clone()),
      _ => None,
    });
    ends.collect()
  }

  pub fn text(&self) -> String {
    let pieces = self.entries.iter().filter_map(|entry| match &entry.what {
      What::Step(Step::Text(piece)) => Some(&**piece),
      _ => None,
    });
    pieces.collect()
  }

  pub fn asked(&self) -> Vec<u64> {
    let mut asked = Vec::new();
    for entry in &self.entries {
      match &entry.what {
        What::Asked {
          question: Question::Approval(_),
          ..
        } => asked.push(entry.number),
        What::Answered { question, .. } | What::Withdrawn { question } => asked.retain(|number| number != question),
        _ => {}
      }
    }
    asked
  }
}

impl Screen {
  pub async fn new(runner: &dyn Runner) -> Self {
    let (link, heard) = soon(Link::open(runner)).await.unwrap();
    Self {
      link,
      heard,
      settings: None,
      servers: None,
      limits: None,
      usage: None,
      held: Vec::new(),
      not_read: Vec::new(),
      worktrees_changed: 0,
      origins: BTreeMap::new(),
      notices: BTreeMap::new(),
      marks: BTreeMap::new(),
      terminals: BTreeMap::new(),
      terminal_is_possible: false,
      update: None,
      crash: None,
      chats: None,
      open: BTreeMap::new(),
      looks: 0,
      patience: SOON,
      passed_over: 0,
      pages: Vec::new(),
      came_back: Vec::new(),
      in_page: VecDeque::new(),
      from_scripts: Vec::new(),
    }
  }

  pub async fn following(runner: &dyn Runner) -> Self {
    let mut screen = Self::new(runner).await;
    screen.done(Ask::Follow).await;
    screen.until(|screen| screen.chats.is_some()).await;
    // In this order, so that a chat never shows before its project.
    assert!(screen.settings.is_some() && screen.servers.is_some());
    assert!(screen.limits.is_some() && screen.usage.is_some() && screen.update.is_some());
    screen
  }

  pub async fn back(self, runner: &dyn Runner) -> Self {
    let open = self.open.clone();
    drop(self);
    let mut screen = Self::following(runner).await;
    for (chat, mut opened) in open {
      opened.tasks = None;
      opened.files = None;
      opened.waiting = None;
      screen.look_at(chat, opened).await;
    }
    screen
  }

  pub async fn ask(&self, ask: Ask) -> Result<Reply, Refusal> {
    let answer = timeout(self.patience, self.link.ask(ask)).await;
    answer.expect("in time").unwrap()
  }

  pub async fn done(&self, ask: Ask) {
    assert_eq!(self.ask(ask).await, Ok(Reply::Done));
  }

  pub async fn checked(&self, account: &str) -> Checked {
    match self.ask(Ask::Standing(account.into())).await {
      Ok(Reply::Standing(checked)) => checked,
      other => panic!("{other:?}"),
    }
  }

  pub async fn standing(&self, account: &str) -> Result<Standing, Refusal> {
    self.checked(account).await.standing
  }

  pub async fn refused(&self, ask: Ask) -> Refusal {
    self.ask(ask).await.unwrap_err()
  }

  pub async fn change(&self, change: Change) -> Option<String> {
    match self.ask(Ask::Change(change)).await {
      Ok(Reply::Changed(name)) => name,
      other => panic!("{other:?}"),
    }
  }

  pub async fn add_account(&self, name: &str, address: &str) -> String {
    let account = NewAccount {
      name: name.into(),
      agent: AgentKind::Api {
        name: "Scripted".into(),
        address: Url::parse(address).unwrap(),
        images: false,
      },
      key: None,
      model: Some("scripted".into()),
      effort: None,
    };
    self.change(Change::AddAccount(account)).await.unwrap()
  }

  pub async fn add_project(&self, folder: &std::path::Path) -> String {
    let folder = folder.to_str().unwrap().to_owned();
    self.change(Change::AddProject(folder)).await.unwrap()
  }

  pub async fn begin(&self, project: &str, mode: Option<Mode>) -> ChatId {
    let project = project.into();
    match self
      .ask(Ask::Begin {
        project,
        mode,
        servers: Default::default(),
      })
      .await
    {
      Ok(Reply::Begun(chat)) => chat,
      other => panic!("{other:?}"),
    }
  }

  pub async fn say(&self, chat: ChatId, account: &str, text: &str) {
    self.done(say(chat, account, text)).await;
  }

  pub async fn open(&mut self, chat: ChatId) -> u64 {
    self.look_at(chat, Opened::default()).await
  }

  pub async fn look_at(&mut self, chat: ChatId, opened: Opened) -> u64 {
    let open = self.turn_to(chat, opened);
    match self.ask(open).await {
      Ok(Reply::Opened(last)) => last,
      other => panic!("{other:?}"),
    }
  }

  pub async fn close(&mut self, chat: ChatId) {
    let close = self.turn_away(chat);
    self.done(close).await;
  }

  pub fn turn_to(&mut self, chat: ChatId, mut opened: Opened) -> Ask {
    self.looks += 1;
    let (after, look) = (opened.last(), self.looks);
    opened.look = look;
    self.open.insert(chat, opened);
    Ask::Open { chat, after, look }
  }

  pub fn turn_away(&mut self, chat: ChatId) -> Ask {
    self.looks += 1;
    let open = self.open.get_mut(&chat).unwrap();
    let look = std::mem::replace(&mut open.look, self.looks);
    Ask::Close { chat, look }
  }

  pub async fn allow(&self, chat: ChatId, question: u64) {
    let reply = Answer::Decision(Decision::Allow { offer: None });
    self.done(Ask::Answer { chat, question, reply }).await;
  }

  pub async fn until(&mut self, is_so: impl Fn(&Self) -> bool) {
    while !is_so(self) {
      // For each of the news, because a busy computer can take minutes for a long turn.
      match timeout(self.patience, self.hear()).await {
        Ok(heard) => heard.unwrap(),
        Err(_) => panic!("{:#?}\n{:#?}", self.chats, self.open),
      }
    }
  }

  pub async fn until_ended(&mut self, chat: ChatId, turns: usize) {
    self.until(|screen| screen.open[&chat].ends().len() >= turns).await;
    assert_eq!(self.open[&chat].ends().len(), turns);
  }

  pub async fn until_asked(&mut self, chat: ChatId) -> u64 {
    self.until(|screen| !screen.open[&chat].asked().is_empty()).await;
    self.open[&chat].asked()[0]
  }

  pub async fn until_lost(&mut self) -> RunnerError {
    let lost = async {
      loop {
        if let Err(error) = self.hear().await {
          return error;
        }
      }
    };
    soon(lost).await
  }

  async fn hear(&mut self) -> Result<(), RunnerError> {
    match self.heard.next().await? {
      News::Settings(settings) => self.settings = Some(settings),
      News::Servers(servers) => self.servers = Some(servers),
      News::Limits(limits) => self.limits = Some(limits),
      News::Usage(usage) => self.usage = Some(usage),
      News::Held(held) => self.held = held,
      News::NotRead(all) => self.not_read = all,
      News::WorktreesChanged => self.worktrees_changed += 1,
      News::Origins(origins) => self.origins = origins,
      News::Notice { chat, notice, mark } => {
        if notice.is_some() {
          self.marks.insert(chat, mark);
        }
        self.notices.insert(chat, notice);
      }
      News::Update(update) => self.update = Some(update),
      News::Storage(_) => {}
      News::Crash(crash) => self.crash = crash,
      News::Terminal { chat, said } => match (chat, said) {
        (Some(chat), Said::Terminal(terminal)) => _ = self.terminals.insert(chat, *terminal),
        (Some(chat), Said::Closed(_)) => _ = self.terminals.remove(&chat),
        (_, said) => self.terminal_is_possible = said == Said::Possible(true),
      },
      News::Chats(chats) => {
        let chats = chats.into_iter().map(|shown| (shown.chat.id, shown)).collect();
        self.chats = Some(chats);
      }
      News::Chat(shown) => {
        let chats = self.chats.as_mut().expect("the list comes first");
        chats.insert(shown.chat.id, shown);
      }
      News::Gone(chat) => _ = self.chats.as_mut().expect("the list comes first").remove(&chat),
      News::Next { chat, look, next } => {
        let Some(open) = still_open(&mut self.open, chat, look) else {
          self.passed_over += 1;
          return Ok(());
        };
        let Some(next) = open.parts.join(next) else {
          return Ok(());
        };
        match next {
          Next::Entries(entries) => {
            assert!(!entries.is_empty());
            open.add(entries);
          }
          Next::Waiting {
            entries,
            waiting,
            untold,
            planned,
            entered,
            goal,
            suggestion,
            ..
          } => {
            open.goal = goal.map(|goal| *goal);
            open.suggestion = suggestion;
            open.entered.extend(entered);
            open.add(entries);
            (open.waiting, open.untold, open.planned) = (Some(waiting), untold, planned);
          }
          Next::Back(to) => {
            open.entries.retain(|entry| entry.number <= to);
            open.back.push(to);
          }
        }
      }
      News::Tasks { chat, look, tasks } => match still_open(&mut self.open, chat, look) {
        Some(open) => open.tasks = Some(tasks),
        None => self.passed_over += 1,
      },
      News::Changes { chat, look, files } => match still_open(&mut self.open, chat, look) {
        Some(open) => open.files = Some(files),
        None => self.passed_over += 1,
      },
      News::Lost { chat, look, why } => {
        if let Some(open) = still_open(&mut self.open, chat, look) {
          open.lost = Some(why.sentence);
        }
      }
      News::SignInAt { page, .. } => self.pages.push(page),
      News::BrowserCameBack { visit, path, .. } => self.came_back.push((visit, path)),
      in_page @ (News::InPage { .. } | News::LeavePage(_)) => self.in_page.push_back(in_page),
      News::FromScript { chat, script, what } => self.from_scripts.push((chat, script, what)),
    }
    Ok(())
  }

  pub fn shown(&self, chat: ChatId) -> &Shown {
    &self.chats.as_ref().unwrap()[&chat]
  }

  pub fn now(&self, chat: ChatId) -> Option<Now> {
    Some(self.chats.as_ref()?.get(&chat)?.chat.now)
  }

  pub fn commands(&self, chat: ChatId) -> Option<u32> {
    Some(self.chats.as_ref()?.get(&chat)?.commands)
  }
}

/// `None` for what was still on the way when the chat was opened again.
fn still_open(open: &mut BTreeMap<ChatId, Opened>, chat: ChatId, look: u64) -> Option<&mut Opened> {
  let open = open.get_mut(&chat).expect("nobody has opened this chat");
  assert!(look <= open.look, "nobody has given this number");
  if look < open.look {
    return None;
  }
  assert_eq!(open.lost, None, "it goes on after it was lost");
  Some(open)
}

pub fn steer(chat: ChatId, account: &str, text: &str) -> Ask {
  Ask::Steer {
    thinking_since: None,
    chat,
    message: Message {
      text: text.into(),
      ..Message::default()
    },
    with: with(account),
    place: None,
  }
}

pub fn say(chat: ChatId, account: &str, text: &str) -> Ask {
  Ask::Say {
    thinking_since: None,
    chat,
    message: Message {
      text: text.into(),
      images: Vec::new(),
      command: None,
      device: None,
    },
    with: with(account),
    place: None,
  }
}

pub fn with(account: &str) -> With {
  With {
    account: account.into(),
    model: None,
    effort: None,
  }
}

#[track_caller]
pub fn is_a_sentence(refusal: &Refusal) {
  let text = &refusal.told.sentence;
  let begins = text.chars().next().is_some_and(|first| !first.is_lowercase());
  assert!(begins && text.ends_with(['.', '!', '?']), "{text}");
}
