use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;
use serde::Deserialize;
use simpleharness_link::chat::ChatId;
use simpleharness_link::phone::{
  Account, Agent, Answer, Answered, Ask, Asked, Asks, Broke, Chat, Inside, Line, Message, Model, News, Now, Phone,
  Project, Reply, Stands, Talked, Waiting, WhenItGoes, With, Worktree,
};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, Window, serve_one};
use simpleharness_link::turn::Image;
use simpleharness_ui::screen::now;
use tokio::task::AbortHandle;

pub const STUDIO: &str = "0123456789abcdef0123456789abcdef";
pub const MINI: &str = "fedcba9876543210fedcba9876543210";

pub const CSV_ROW_MISSING: ChatId = 1;
pub const WINTER_TIMETABLE: ChatId = 2;
pub const SPEED_UP_SEARCH: ChatId = 3;
pub const FEED_BREAKS_OFF: ChatId = 5;
pub const OLD_NOTES: ChatId = 6;
pub const SEARCH_IN_HEADER: ChatId = 8;
pub const PRINT_DEPARTURES: ChatId = 10;
pub const HARBOUR_PAGE: ChatId = 11;

pub fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
  of.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Deserialize)]
struct World {
  accounts: Vec<Account>,
  last: Vec<With>,
  models: BTreeMap<String, Vec<Model>>,
  projects: Vec<Placed>,
  chats: Vec<Known>,
}

#[derive(Clone, Deserialize)]
struct Placed {
  on: Vec<String>,
  project: Project,
}

#[derive(Clone, Deserialize)]
pub struct Known {
  on: String,
  minutes_ago: u64,
  pub chat: Chat,
  pub with: With,
  pub lines: Vec<Line>,
  #[serde(default)]
  pub asks: Vec<Asked>,
  #[serde(default)]
  pub worktrees: Vec<Worktree>,
  /// By the id of the step.
  inside: BTreeMap<String, Inside>,
  #[serde(skip)]
  waiting: Vec<(Waiting, Message)>,
}

/// In the place of the runner of one of the person's computers.
#[derive(Clone)]
pub struct Computer(Arc<Inner>);

struct Inner {
  pub id: &'static str,
  pub name: &'static str,
  has: Mutex<Has>,
  windows: Mutex<Vec<Window<Phone>>>,
  serving: Mutex<Vec<AbortHandle>>,
  asked: Mutex<Vec<Ask>>,
  refuses: Mutex<Option<String>>,
  /// Is told nothing at all as long as it does not answer.
  is_silent: Mutex<bool>,
}

struct Has {
  world: World,
  open: Option<(u64, ChatId)>,
  /// How many of the last lines come first.
  at_first: usize,
  number: u64,
}

impl Computer {
  /// `everything` also has what stands on the other computer.
  pub fn new(id: &'static str, name: &'static str, everything: bool) -> Self {
    let mut world: World = serde_json::from_str(include_str!("world.json")).unwrap();
    let is_here = |on: &str| everything || on == name;
    world.projects.retain(|of| of.on.iter().any(|on| is_here(on)));
    world.chats.retain(|of| is_here(&of.on));
    for known in &mut world.chats {
      known.chat.changed = now() - known.minutes_ago * 60_000;
    }
    // It is back at 16:00.
    for account in &mut world.accounts {
      account.back_at = account.at_limit.then(|| now() + 100 * 60_000);
    }
    for known in &mut world.chats {
      if let Some(Line::Broke {
        broke: Broke::Limit { until, .. },
      }) = known.lines.last_mut()
      {
        *until = Some(now() + 100 * 60_000);
      }
    }
    Self(Arc::new(Inner {
      id,
      name,
      has: Mutex::new(Has {
        world,
        open: None,
        at_first: usize::MAX,
        number: 1000,
      }),
      windows: Mutex::default(),
      serving: Mutex::default(),
      asked: Mutex::default(),
      refuses: Mutex::default(),
      is_silent: Mutex::default(),
    }))
  }

  pub fn id(&self) -> &'static str {
    self.0.id
  }

  pub fn called(&self) -> &'static str {
    self.0.name
  }

  pub fn has_no_chats(&self) {
    lock(&self.0.has).world.chats.clear();
  }

  pub fn has_no_projects(&self) {
    self.has_no_chats();
    lock(&self.0.has).world.projects.clear();
  }

  pub fn shows_at_first(&self, lines: usize) {
    lock(&self.0.has).at_first = lines;
  }

  pub fn is_silent(&self) {
    *lock(&self.0.is_silent) = true;
  }

  pub fn refuses(&self, why: Option<&str>) {
    *lock(&self.0.refuses) = why.map(Into::into);
  }

  /// All that was asked for since the last time and changes something.
  pub fn asked(&self) -> Vec<Ask> {
    std::mem::take(&mut lock(&self.0.asked))
  }

  /// The program there ends, and with it every connection.
  pub fn ends(&self) {
    lock(&self.0.windows).clear();
    lock(&self.0.serving).drain(..).for_each(|serving| serving.abort());
  }

  pub fn chat(&self, chat: ChatId) -> Option<Known> {
    let has = lock(&self.0.has);
    has.world.chats.iter().find(|of| of.chat.id == chat).cloned()
  }

  #[track_caller]
  pub fn last_said(&self, chat: ChatId) -> String {
    let lines = self.chat(chat).unwrap().lines;
    let said = lines.into_iter().rev().find_map(|line| match line {
      Line::You { text, .. } => Some(text),
      _ => None,
    });
    said.unwrap()
  }

  /// Tells of it as the runner would.
  #[track_caller]
  pub fn changes(&self, chat: ChatId, how: impl FnOnce(&mut Known)) {
    let mut has = lock(&self.0.has);
    let known = has.world.chats.iter_mut().find(|of| of.chat.id == chat).unwrap();
    how(known);
    let news = News::Chat(Box::new(known.chat.clone()));
    let open = has.open.filter(|(_, open)| *open == chat);
    let shown = open.map(|(look, _)| has.shown(chat, look));
    drop(has);
    self.tells([news].into_iter().chain(shown.into_iter().flatten()));
  }

  pub fn deletes(&self, chat: ChatId) {
    lock(&self.0.has).world.chats.retain(|of| of.chat.id != chat);
    self.tells([News::Gone { chat }]);
  }

  fn tells(&self, all: impl IntoIterator<Item = News>) {
    for news in all {
      lock(&self.0.windows).retain(|window| window.tell(&news).is_ok());
    }
  }

  fn says(&self, chat: ChatId, message: Message, with: &With) {
    let (number, agent) = {
      let mut has = lock(&self.0.has);
      has.number += 1;
      (has.number, has.agent_of(with))
    };
    self.changes(chat, |known| {
      known.chat.changed = now();
      known.chat.put_away = false;
      if known.chat.now == Now::AtWork || !known.asks.is_empty() {
        let waiting = Waiting {
          number,
          words: message.text.clone(),
          pictures: Vec::new(),
          agent: agent.1,
          goes: WhenItGoes::Later,
        };
        known.waiting.push((waiting, message));
        return;
      }
      known.with = with.clone();
      known.chat.now = Now::AtWork;
      (known.chat.agent, known.chat.agent_name) = agent;
      known.lines.push(Line::You {
        number,
        text: message.text,
        pictures: Vec::new(),
        meanwhile: false,
      });
    });
  }

  fn hears(&self, chat: ChatId, question: u64, answer: Answer) {
    self.changes(chat, |known| {
      let at = known.asks.iter().position(|asked| asked.question == question).unwrap();
      let asked = known.asks.remove(at);
      if let (Asks::Questions { all }, Answer::Picked { all: picked }) = (asked.what, answer) {
        let all = all.into_iter().zip(picked).map(|(asked, picked)| Answered {
          asked: asked.question,
          said: {
            let said: Vec<_> = picked.labels.into_iter().chain(picked.words).collect();
            (!said.is_empty()).then(|| said.join(", "))
          },
        });
        known.lines.push(Line::Answers { all: all.collect() });
      }
      known.chat.now = known.asks.first().map_or(Now::AtWork, |asked| wants(&asked.what));
    });
  }

  fn does(&self, ask: Ask) -> Reply {
    match ask {
      Ask::Say { chat, message, with } => self.says(chat, message, &with),
      Ask::SayInstead {
        chat,
        of,
        message,
        with,
      } => {
        self.changes(chat, |known| {
          let is_it = |line: &Line| matches!(line, Line::You { number, .. } if *number == of);
          let at = known.lines.iter().position(is_it).unwrap();
          known.lines.truncate(at);
        });
        self.says(chat, message, &with);
      }
      Ask::Change { chat, waiting, message } => self.changes(chat, |known| {
        let of = known.waiting.iter_mut().find(|(of, _)| of.number == waiting).unwrap();
        of.0.words.clone_from(&message.text);
        of.1 = message;
      }),
      Ask::Steer { chat, waiting } => self.changes(chat, |known| {
        let of = known.waiting.iter_mut().find(|(of, _)| of.number == waiting).unwrap();
        of.0.goes = WhenItGoes::Unread;
      }),
      Ask::DoNotSend { chat, waiting } => {
        self.changes(chat, |known| known.waiting.retain(|(of, _)| of.number != waiting));
      }
      Ask::Stop { chat } => self.changes(chat, |known| {
        known.asks.clear();
        known.chat.now = Now::Stopped;
        known.lines.push(Line::Broke { broke: Broke::Stopped });
      }),
      Ask::TryAgain { chat, with } => self.changes(chat, |known| {
        known.with = with;
        known.chat.now = Now::AtWork;
      }),
      Ask::Answer { chat, question, answer } => self.hears(chat, question, answer),
      Ask::Mode { chat, mode } => self.changes(chat, |known| known.chat.mode = mode),
      Ask::Rename { chat, title } => self.changes(chat, |known| known.chat.title = title),
      Ask::PutAway { chat, away } => self.changes(chat, |known| known.chat.put_away = away),
      Ask::Delete { chat, .. } => self.deletes(chat),
      Ask::Begin {
        project,
        mode,
        message,
        with,
      } => return self.begins(project, message, with, mode),
      _ => {}
    }
    Reply::Done
  }

  fn begins(&self, project: String, message: Message, with: With, mode: simpleharness_link::approval::Mode) -> Reply {
    let mut has = lock(&self.0.has);
    has.number += 1;
    let id = has.number;
    let (agent, agent_name) = has.agent_of(&with);
    has.world.chats.push(Known {
      on: self.0.name.into(),
      minutes_ago: 0,
      chat: Chat {
        id,
        project,
        title: message.text.chars().take(30).collect(),
        agent,
        agent_name,
        changed: now(),
        now: Now::New,
        plans: None,
        does: None,
        put_away: false,
        mode,
        commands: 0,
      },
      with: with.clone(),
      lines: Vec::new(),
      asks: Vec::new(),
      worktrees: Vec::new(),
      inside: BTreeMap::new(),
      waiting: Vec::new(),
    });
    drop(has);
    self.says(id, message, &with);
    Reply::Begun { chat: id }
  }

  fn looks(&self, window: &Window<Phone>, ask: Ask) -> Reply {
    let mut has = lock(&self.0.has);
    let known = |chat: ChatId, has: &Has| has.world.chats.iter().find(|of| of.chat.id == chat).cloned();
    match ask {
      Ask::Follow => {
        let world = &has.world;
        let news = [
          News::Projects {
            all: world.projects.iter().map(|of| of.project.clone()).collect(),
          },
          News::Accounts {
            all: world.accounts.clone(),
            last: world.last.clone(),
          },
          News::Chats {
            all: world.chats.iter().map(|of| of.chat.clone()).collect(),
          },
        ];
        // It tells the list only after a while.
        let told = if *lock(&self.0.is_silent) { 2 } else { 3 };
        for news in &news[..told] {
          let _ = window.tell(news);
        }
        lock(&self.0.windows).push(window.clone());
      }
      Ask::Open { chat, look } => {
        has.open = Some((look, chat));
        for news in has.shown(chat, look) {
          let _ = window.tell(&news);
        }
      }
      Ask::Older { look } => {
        has.at_first = usize::MAX;
        if let Some((_, chat)) = has.open {
          for news in has.shown(chat, look) {
            let _ = window.tell(&news);
          }
        }
      }
      Ask::Close { look } => drop(has.open.take_if(|(open, _)| *open == look)),
      Ask::Step { chat, step } => {
        let inside = known(chat, &has).and_then(|known| known.inside.get(&step).cloned());
        return Reply::Step(inside.unwrap_or_default());
      }
      Ask::Picture { name, .. } => {
        return Reply::Picture { image: picture(&name) };
      }
      Ask::Whole { chat, waiting } => {
        let known = known(chat, &has).unwrap();
        let message = known.waiting.into_iter().find(|(of, _)| of.number == waiting);
        return Reply::Whole {
          message: message.map(|(_, message)| message),
        };
      }
      Ask::Worktrees { chat } => {
        return Reply::Worktrees {
          all: known(chat, &has).unwrap().worktrees,
        };
      }
      Ask::Models { account } => {
        return Reply::Models {
          all: has.world.models[&account].clone(),
        };
      }
      _ => unreachable!("it changes something"),
    }
    Reply::Done
  }
}

impl Has {
  fn agent_of(&self, with: &With) -> (Agent, String) {
    let account = self.world.accounts.iter().find(|of| of.id == with.account).unwrap();
    (account.agent, account.agent_name.clone())
  }

  fn shown(&self, chat: ChatId, look: u64) -> Vec<News> {
    let Some(known) = self.world.chats.iter().find(|of| of.chat.id == chat) else {
      let why = "This chat was deleted.".into();
      return vec![News::Lost { look, why }];
    };
    let before = known.lines.len().saturating_sub(self.at_first);
    let talked = Talked {
      look,
      before,
      keep: 0,
      lines: known.lines[before..].to_vec(),
    };
    let stands = Stands {
      look,
      with: Some(known.with.clone()),
      waiting: known.waiting.iter().map(|(of, _)| of.clone()).collect(),
      asks: known.asks.clone(),
    };
    vec![News::Talk(talked), News::Stands(Box::new(stands))]
  }
}

fn wants(what: &Asks) -> Now {
  match what {
    Asks::Command { .. } => Now::WantsCommand,
    Asks::Change { .. } => Now::WantsChange,
    Asks::Questions { .. } => Now::HasQuestion,
    Asks::Plan { .. } => Now::HasPlan,
    Asks::Other { .. } | Asks::Elsewhere => Now::Wants,
  }
}

pub fn picture(name: &str) -> Option<Image> {
  let bytes: &[u8] = match name {
    "page" => include_bytes!("page.jpg"),
    "printed" => include_bytes!("printed.jpg"),
    _ => return None,
  };
  Some(Image {
    media_type: "image/jpeg".into(),
    bytes: bytes.into(),
  })
}

impl Service for Computer {
  type Talk = Phone;

  fn answer<'a>(&'a self, window: &'a Window<Phone>, ask: Ask) -> BoxFuture<'a, Result<Reply, String>> {
    Box::pin(async move {
      let only_looks = matches!(
        ask,
        Ask::Follow
          | Ask::Open { .. }
          | Ask::Older { .. }
          | Ask::Close { .. }
          | Ask::Step { .. }
          | Ask::Picture { .. }
          | Ask::Whole { .. }
          | Ask::Worktrees { .. }
          | Ask::Models { .. }
      );
      if only_looks {
        return Ok(self.looks(window, ask));
      }
      lock(&self.0.asked).push(ask.clone());
      if let Some(why) = lock(&self.0.refuses).clone() {
        return Err(why);
      }
      Ok(self.does(ask))
    })
  }

  fn works(&self) -> bool {
    false
  }
}

impl Runner for Computer {
  fn name(&self) -> &str {
    self.0.name
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      let (window, program) = tokio::io::duplex(1 << 16);
      let serving = tokio::spawn(serve_one(way(program), Arc::new(self.clone())));
      lock(&self.0.serving).push(serving.abort_handle());
      Ok(way(window))
    })
  }
}

fn way(end: tokio::io::DuplexStream) -> Way {
  let (incoming, outgoing) = tokio::io::split(end);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}
