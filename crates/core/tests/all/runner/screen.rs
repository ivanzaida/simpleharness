//! A window without its pictures: it asks, and puts together what the runner tells it.

use std::collections::BTreeMap;
use std::time::Duration;

use simpleharness_link::agent::Limit;
use simpleharness_link::approval::{Decision, Mode};
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{ChatId, Entry, Message, Next, Now, Question, Reply as Answer, What};
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply, Shown, With};
use simpleharness_link::runner::{Runner, RunnerError};
use simpleharness_link::server::ServerStatus;
use simpleharness_link::settings::{AgentKind, Change, NewAccount, Settings};
use simpleharness_link::task::Task;
use simpleharness_link::turn::{Ended, Step};
use simpleharness_link::window::{Heard, Link};
use tokio::time::timeout;
use url::Url;

/// How long anything may take that does not have to wait. Up to three builds run beside the tests.
const SOON: Duration = Duration::from_secs(60);

pub async fn soon<T>(what: impl Future<Output = T>) -> T {
  timeout(SOON, what).await.expect("in time")
}

pub struct Screen {
  pub link: Link<Messages>,
  heard: Heard<Messages>,
  pub settings: Option<Settings>,
  pub servers: Option<Vec<ServerStatus>>,
  pub limits: Option<Vec<Limit>>,
  pub chats: Option<BTreeMap<ChatId, Shown>>,
  pub open: BTreeMap<ChatId, Opened>,
  /// How often it has opened a chat, which numbers each time.
  looks: u64,
  /// How much of what it was told belonged to an earlier opening.
  pub passed_over: usize,
  /// What it was to open in the browser.
  pub pages: Vec<Url>,
}

/// What a window knows of a chat. It keeps that when the connection is lost.
#[derive(Clone, Debug, Default)]
pub struct Opened {
  look: u64,
  pub entries: Vec<Entry>,
  /// `None` until it was told of them.
  pub tasks: Option<Vec<Task>>,
  /// The changed files, `None` as well until it was told of them.
  pub files: Option<Vec<Edited>>,
  pub lost: Option<String>,
  /// Where the runner took entries back.
  pub back: Vec<u64>,
}

impl Opened {
  pub fn last(&self) -> u64 {
    self.entries.last().map_or(0, |entry| entry.number)
  }

  /// The entries, with the pieces of a text put together: they come as they were said or as they were saved.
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

  /// How its turns ended, in order.
  pub fn ends(&self) -> Vec<Ended> {
    let ends = self.entries.iter().filter_map(|entry| match &entry.what {
      What::Ended(ended) => Some(ended.clone()),
      _ => None,
    });
    ends.collect()
  }

  /// All that the agent has said, without what the tools gave.
  pub fn text(&self) -> String {
    let pieces = self.entries.iter().filter_map(|entry| match &entry.what {
      What::Step(Step::Text(piece)) => Some(&**piece),
      _ => None,
    });
    pieces.collect()
  }

  /// The questions that nobody has answered yet.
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
      chats: None,
      open: BTreeMap::new(),
      looks: 0,
      passed_over: 0,
      pages: Vec::new(),
    }
  }

  /// One that follows, and knows how everything is.
  pub async fn following(runner: &dyn Runner) -> Self {
    let mut screen = Self::new(runner).await;
    screen.done(Ask::Follow).await;
    screen.until(|screen| screen.chats.is_some()).await;
    // In this order, so that a chat never shows before its project.
    assert!(screen.settings.is_some() && screen.servers.is_some() && screen.limits.is_some());
    screen
  }

  /// The same window after its connection was lost: it still has the chats that were open.
  pub async fn back(self, runner: &dyn Runner) -> Self {
    let open = self.open.clone();
    drop(self);
    let mut screen = Self::following(runner).await;
    for (chat, mut opened) in open {
      opened.tasks = None;
      opened.files = None;
      screen.look_at(chat, opened).await;
    }
    screen
  }

  pub async fn ask(&self, ask: Ask) -> Result<Reply, Refusal> {
    soon(self.link.ask(ask)).await.unwrap()
  }

  pub async fn done(&self, ask: Ask) {
    assert_eq!(self.ask(ask).await, Ok(Reply::Done));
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

  /// Sets up an account at this address, whose model is scripted, and gives its id.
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

  /// Gives the folder as the runner spells it.
  pub async fn add_project(&self, folder: &std::path::Path) -> String {
    let folder = folder.to_str().unwrap().to_owned();
    self.change(Change::AddProject(folder)).await.unwrap()
  }

  pub async fn begin(&self, project: &str, mode: Option<Mode>) -> ChatId {
    let project = project.into();
    match self.ask(Ask::Begin { project, mode }).await {
      Ok(Reply::Begun(chat)) => chat,
      other => panic!("{other:?}"),
    }
  }

  pub async fn say(&self, chat: ChatId, account: &str, text: &str) {
    self.done(say(chat, account, text)).await;
  }

  /// Gives the number of the last entry that is there.
  pub async fn open(&mut self, chat: ChatId) -> u64 {
    self.look_at(chat, Opened::default()).await
  }

  /// Opens a chat behind what the window has of it.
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

  /// Shows a chat behind what the window has of it, and gives what it asks for that.
  pub fn turn_to(&mut self, chat: ChatId, mut opened: Opened) -> Ask {
    self.looks += 1;
    let (after, look) = (opened.last(), self.looks);
    opened.look = look;
    self.open.insert(chat, opened);
    Ask::Open { chat, after, look }
  }

  /// Shows a chat no longer. Whatever still comes of it is passed over. It keeps what it knows.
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

  /// Takes news until it is so.
  pub async fn until(&mut self, is_so: impl Fn(&Self) -> bool) {
    let waits = async {
      while !is_so(self) {
        self.hear().await.unwrap();
      }
    };
    let in_time = timeout(SOON, waits).await.is_ok();
    assert!(in_time, "{:#?}\n{:#?}", self.chats, self.open);
  }

  /// Until as many turns of an open chat are over.
  pub async fn until_ended(&mut self, chat: ChatId, turns: usize) {
    self.until(|screen| screen.open[&chat].ends().len() >= turns).await;
    assert_eq!(self.open[&chat].ends().len(), turns);
  }

  /// Waits for the first question that is open in an open chat.
  pub async fn until_asked(&mut self, chat: ChatId) -> u64 {
    self.until(|screen| !screen.open[&chat].asked().is_empty()).await;
    self.open[&chat].asked()[0]
  }

  /// Until the connection is lost, and why.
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

  /// Takes the next of the news, and checks that it goes with those before it.
  async fn hear(&mut self) -> Result<(), RunnerError> {
    match self.heard.next().await? {
      News::Settings(settings) => self.settings = Some(settings),
      News::Servers(servers) => self.servers = Some(servers),
      News::Limits(limits) => self.limits = Some(limits),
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
        match next {
          Next::Entries(entries) => {
            assert!(!entries.is_empty());
            for entry in entries {
              assert!(entry.number > open.last(), "{entry:?} came after {}", open.last());
              open.entries.push(entry);
            }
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
          open.lost = Some(why);
        }
      }
      News::Show(page) => self.pages.push(page),
    }
    Ok(())
  }

  pub fn shown(&self, chat: ChatId) -> &Shown {
    &self.chats.as_ref().unwrap()[&chat]
  }

  /// `None` until the chat is in the list, like the next one.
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

pub fn say(chat: ChatId, account: &str, text: &str) -> Ask {
  Ask::Say {
    chat,
    message: Message {
      text: text.into(),
      images: Vec::new(),
    },
    with: with(account),
  }
}

pub fn with(account: &str) -> With {
  With {
    account: account.into(),
    model: None,
    effort: None,
  }
}

/// Whole, and for a person.
#[track_caller]
pub fn is_a_sentence(refusal: &Refusal) {
  let text = &refusal.sentence;
  let begins = text.chars().next().is_some_and(|first| !first.is_lowercase());
  assert!(begins && text.ends_with(['.', '!', '?']), "{text}");
}
