use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use simpleharness_link::chat::{ChatId, Entry, Listed, Message, Next, Now, Outcome, Question, What};
use simpleharness_link::local::Local;
use simpleharness_link::messages::{Ask, Messages, News, Reply, With};
use simpleharness_link::runner::{Runner as _, Way};
use simpleharness_link::settings::Settings;
use simpleharness_link::turn::{Ended, Step};
use simpleharness_link::window::{Heard, Link};

use crate::Any;

const LONGEST: usize = 4_000;

/// What a phone is shown of a chat, in the order in which it stands there.
#[derive(Clone, PartialEq, Serialize)]
pub struct Shown {
  pub kind: &'static str,
  pub text: String,
  pub at: u64,
}

#[derive(Serialize)]
pub struct Overview<'a> {
  id: ChatId,
  title: &'a str,
  project: &'a str,
  agent: Option<&'a str>,
  now: Now,
  ended: Option<Outcome>,
  changed: u64,
}

pub struct Runner {
  local: Here,
  open: Option<(Link<Messages>, Heard<Messages>)>,
  chats: BTreeMap<ChatId, Listed>,
  /// The chats come last of all that a runner says at first.
  is_known: bool,
  settings: Settings,
  watched: Option<Watched>,
  look: u64,
}

struct Watched {
  chat: ChatId,
  look: u64,
  /// Counts up whenever something that was shown is taken away.
  version: u64,
  entries: Vec<Entry>,
}

/// The runner of this computer, which starts when somebody needs it.
#[derive(Clone)]
pub struct Here(Arc<Local>);

impl Here {
  pub async fn reaches(&self) -> Any<Way> {
    Ok(self.0.reach().await?)
  }
}

pub enum Happened {
  Chats,
  Chat,
  Nothing,
}

impl Runner {
  pub fn new(program: PathBuf, data: PathBuf) -> Self {
    Self {
      local: Here(Arc::new(Local::new(program, data))),
      open: None,
      chats: BTreeMap::new(),
      is_known: false,
      settings: Settings::default(),
      watched: None,
      look: 0,
    }
  }

  pub fn local(&self) -> Here {
    self.local.clone()
  }

  pub fn is_known(&self) -> bool {
    self.is_known
  }

  pub async fn starts(&mut self) -> Any<()> {
    if self.open.is_none() {
      let began = std::time::Instant::now();
      let (link, heard) = Link::<Messages>::open(&*self.local.0).await?;
      println!("the runner is reached in {} ms", began.elapsed().as_millis());
      self.open = Some((link.clone(), heard));
      ask(&link, Ask::Follow).await?;
      if let Some(chat) = self.watched.take() {
        self.watches(chat.chat).await?;
      }
    }
    Ok(())
  }

  fn link(&self) -> Any<Link<Messages>> {
    Ok(self.open.as_ref().ok_or("the runner is not there")?.0.clone())
  }

  /// Can be dropped and called again.
  pub async fn next(&mut self) -> Any<Happened> {
    let Some((_, heard)) = &mut self.open else {
      return std::future::pending().await;
    };
    match heard.next().await {
      Ok(news) => Ok(self.hears(news)),
      Err(error) => {
        self.open = None;
        self.is_known = false;
        Err(error.into())
      }
    }
  }

  fn hears(&mut self, news: News) -> Happened {
    match news {
      News::Settings(settings) => self.settings = settings,
      News::Chats(all) => {
        self.chats = all.into_iter().map(|shown| (shown.chat.id, shown.chat)).collect();
        self.is_known = true;
        return Happened::Chats;
      }
      News::Chat(shown) => {
        self.chats.insert(shown.chat.id, shown.chat);
        return Happened::Chats;
      }
      News::Gone(chat) => {
        self.chats.remove(&chat);
        return Happened::Chats;
      }
      News::Next { chat, look, next } => {
        if let Some(watched) = self.watched.as_mut().filter(|watched| watched.chat == chat && watched.look == look) {
          watched.takes(next);
          return Happened::Chat;
        }
      }
      _ => {}
    }
    Happened::Nothing
  }

  pub fn overview(&self) -> Vec<Overview<'_>> {
    let mut all: Vec<_> = self.chats.values().filter(|chat| !chat.put_away).collect();
    all.sort_by_key(|chat| std::cmp::Reverse((chat.now == Now::Waiting, chat.now == Now::Working, chat.changed)));
    all
      .into_iter()
      .take(50)
      .map(|chat| Overview {
        id: chat.id,
        title: &chat.title,
        project: chat.project.rsplit(['\\', '/']).next().unwrap_or(&chat.project),
        agent: chat.agent_at_work.as_deref(),
        now: chat.now,
        ended: chat.ended,
        changed: chat.changed,
      })
      .collect()
  }

  /// The whole chat is read here, for a runner gives it only from its beginning.
  pub async fn watches(&mut self, chat: ChatId) -> Any<()> {
    if self.watched.as_ref().is_some_and(|watched| watched.chat == chat) {
      return Ok(());
    }
    let link = self.link()?;
    if let Some(Watched { chat, look, .. }) = self.watched.take() {
      ask(&link, Ask::Close { chat, look }).await?;
    }
    self.look += 1;
    let look = self.look;
    self.watched = Some(Watched {
      chat,
      look,
      version: 0,
      entries: Vec::new(),
    });
    let Reply::Opened(last) = ask(&link, Ask::Open { chat, after: 0, look }).await? else {
      return Err("the runner does not open the chat".into());
    };
    while self.watched.as_ref().is_some_and(|watched| watched.last() < last) {
      self.next().await?;
    }
    Ok(())
  }

  pub fn watched(&self) -> Option<(ChatId, u64, Vec<Shown>)> {
    let watched = self.watched.as_ref()?;
    let shown = watched.entries.iter().filter_map(shows).collect();
    Some((watched.chat, watched.version, shown))
  }

  pub async fn says(&mut self, words: &str) -> Any<ChatId> {
    let link = self.link()?;
    let project = self.settings.projects.first().ok_or("there is no project")?.folder.clone();
    let account = self.settings.accounts.first().ok_or("there is no account")?.id.clone();
    let begin = Ask::Begin {
      project,
      mode: None,
      servers: Default::default(),
    };
    let Reply::Begun(chat) = ask(&link, begin).await? else {
      return Err("no chat began".into());
    };
    let message = Message {
      text: words.into(),
      ..Message::default()
    };
    let with = With {
      account,
      model: None,
      effort: None,
    };
    ask(
      &link,
      Ask::Say {
        thinking_since: None,
        chat,
        message,
        with,
        place: None,
      },
    )
    .await?;
    Ok(chat)
  }
}

async fn ask(link: &Link<Messages>, ask: Ask) -> Any<Reply> {
  Ok(link.ask(ask).await?.map_err(|refusal| format!("{:?}", refusal.told))?)
}

impl Watched {
  fn last(&self) -> u64 {
    self.entries.last().map_or(0, |entry| entry.number)
  }

  fn takes(&mut self, next: Next) {
    match next {
      Next::Entries(entries) | Next::Waiting { entries, .. } => {
        for entry in entries {
          let joined = self.entries.last_mut().is_some_and(|last| last.join_piece(&entry));
          if !joined {
            self.entries.push(entry);
          }
        }
      }
      Next::Back(number) => {
        self.entries.retain(|entry| entry.number <= number);
        self.version += 1;
      }
    }
  }
}

fn shows(entry: &Entry) -> Option<Shown> {
  let (kind, text) = match &entry.what {
    What::Said(text) | What::SaidMeanwhile(text) | What::SentBy { text, .. } => ("said", text.clone()),
    What::Step(Step::Text(text)) => ("text", text.clone()),
    What::Step(Step::ToolCall(call)) => ("step", call.tool.clone()),
    What::Step(Step::ToolResult { answer, .. }) if answer.failed => ("failed", first_line(&answer.text)),
    What::Asked { question, .. } => ("asks", asks(question)),
    What::Answered { .. } => ("answered", String::new()),
    What::Withdrawn { .. } => ("answered", String::new()),
    What::Ended(Ended::Done) => ("ended", "done".into()),
    What::Ended(Ended::Stopped) => ("ended", "stopped".into()),
    What::Ended(Ended::Failed(_) | Ended::Interrupted) => ("ended", "failed".into()),
    _ => return None,
  };
  let text = match text.char_indices().nth(LONGEST) {
    Some((at, _)) => format!("{}…", &text[..at]),
    None => text,
  };
  (!text.trim().is_empty() || kind == "answered").then_some(Shown { kind, text, at: entry.at })
}

fn asks(question: &Question) -> String {
  match question {
    Question::Approval(approval) => format!("wants to use {}", approval.call.tool),
    Question::Choices(_) => "asks a question".into(),
    Question::Plan(_) => "shows a plan".into(),
    _ => "waits for you".into(),
  }
}

fn first_line(text: &str) -> String {
  text.lines().next().unwrap_or_default().to_owned()
}
