use std::collections::{BTreeMap, HashMap};
use std::future::pending;
use std::time::Duration;

use simpleharness_link::chat::{ChatId, Goes, Listed, Now as Works, Outcome, Question};
use simpleharness_link::messages::{Ask, Messages, News as There, Reply, Shown};
use simpleharness_link::phone::{
  Account, Asked, Asks, Chat, Line, News, Now, Phone, Project, Stands, Talked, Waiting, WhenItGoes,
};
use simpleharness_link::serve::{Untold, Window};
use simpleharness_link::settings::{AgentKind, Settings};
use simpleharness_link::told::Told;
use simpleharness_link::update::Stands as Installs;
use simpleharness_link::window::{Heard, Link};
use simpleharness_link::{agent::Limit, told};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, sleep_until};

use super::lines::{agent, inside, told};
use super::story::Story;
use super::{GivesWay, asks, with_here};

/// Several times a second is as good as at once for whoever reads, and spares the phone.
const PACE: Duration = Duration::from_millis(200);
/// It follows as soon as it is there. One that was cut off before that would keep the runner from ending for an update.
const FOLLOWS_WITHIN: Duration = Duration::from_secs(30);
const AT_ONCE: usize = 60;
const MOST_OF_WAITING: usize = 1_000;
const MOST_OF_OUTPUT: usize = 200_000;

pub(super) enum Wish {
  Follow(Window<Phone>, oneshot::Sender<()>),
  Open {
    chat: ChatId,
    look: u64,
    done: oneshot::Sender<Result<(), Told>>,
  },
  Older {
    look: u64,
    done: oneshot::Sender<()>,
  },
  Close {
    look: u64,
    done: oneshot::Sender<()>,
  },
  Question {
    chat: ChatId,
    question: u64,
    done: oneshot::Sender<Option<Question>>,
  },
  Step {
    chat: ChatId,
    step: u64,
    done: oneshot::Sender<(Option<String>, Vec<String>)>,
  },
  Branches(HashMap<String, Option<String>>),
}

/// Everything that one phone was told, and all that it takes to tell it what has changed.
pub(super) struct Keeps {
  runner: Link<Messages>,
  wishes: mpsc::WeakSender<Wish>,
  wished: mpsc::Receiver<Wish>,
  phone: Option<Window<Phone>>,
  settings: Settings,
  limits: Vec<Limit>,
  branches: HashMap<String, Option<String>>,
  /// `None` until the runner has told of all of them.
  chats: Option<BTreeMap<ChatId, Shown>>,
  /// The one that is open, and all in which something works: only what is said in them tells what they want.
  watched: HashMap<ChatId, Watched>,
  looks: u64,
  open: Option<Open>,
  said: Said,
}

struct Watched {
  look: u64,
  story: Story,
  from_its_beginning: bool,
  asks: HashMap<u64, Asks>,
}

struct Open {
  chat: ChatId,
  look: u64,
  wants: usize,
  /// How many lines stood before those that were told, and these.
  told: Option<(usize, Vec<Line>)>,
  stands: Option<Stands>,
}

#[derive(Default)]
struct Said {
  projects: Option<Vec<Project>>,
  accounts: Option<News>,
  chats: Option<BTreeMap<ChatId, Chat>>,
}

impl Keeps {
  pub fn new(runner: Link<Messages>, wishes: mpsc::WeakSender<Wish>, wished: mpsc::Receiver<Wish>) -> Self {
    Self {
      runner,
      wishes,
      wished,
      phone: None,
      settings: Settings::default(),
      limits: Vec::new(),
      branches: HashMap::new(),
      chats: None,
      watched: HashMap::new(),
      looks: 0,
      open: None,
      said: Said::default(),
    }
  }

  /// Until the runner or the phone is gone.
  pub async fn keep(mut self, mut heard: Heard<Messages>, runner: &GivesWay) {
    let mut due = None;
    let mut last = Instant::now() - PACE;
    let mut is_late = std::pin::pin!(sleep(FOLLOWS_WITHIN));
    loop {
      let tells = async move {
        match due {
          Some(due) => sleep_until(due).await,
          None => pending().await,
        }
      };
      tokio::select! {
        news = heard.next() => match news {
          // The runner closes only once nobody is there. The phone comes again by itself.
          Ok(There::Update(update)) if matches!(update.stands, Installs::Installing { .. }) => {
            runner.is_updated();
            return;
          }
          Ok(news) => self.hears(news).await,
          Err(error) => {
            tracing::info!(%error, "a phone loses the runner");
            return;
          }
        },
        Some(wish) = self.wished.recv() => self.does(wish).await,
        () = &mut is_late, if self.phone.is_none() => return,
        () = tells => {
          if self.tells().await.is_err() {
            return;
          }
          (due, last) = (None, Instant::now());
          continue;
        }
      }
      due = due.or(Some(last + PACE));
    }
  }

  async fn hears(&mut self, news: There) {
    match news {
      There::Settings(settings) => {
        let is_new = |folder: &str| !self.branches.contains_key(folder);
        let has_new = settings.projects.iter().any(|project| is_new(&project.folder));
        self.settings = settings;
        if has_new {
          self.looks_for_branches();
        }
      }
      There::Limits(limits) => self.limits = limits,
      There::Chats(all) => {
        let all: BTreeMap<_, _> = all.into_iter().map(|shown| (shown.chat.id, shown)).collect();
        let ids: Vec<ChatId> = all.keys().copied().collect();
        self.chats = Some(all);
        for chat in ids {
          self.watches(chat).await;
        }
      }
      There::Chat(shown) => {
        let id = shown.chat.id;
        self.chats.get_or_insert_default().insert(id, shown);
        self.watches(id).await;
      }
      There::Gone(chat) => {
        if let Some(chats) = &mut self.chats {
          chats.remove(&chat);
        }
        self.watched.remove(&chat);
        self.loses(chat, &told!("phone.chat_gone")).await;
      }
      There::Next { chat, look, next } => {
        if let Some(watched) = self.watched.get_mut(&chat).filter(|watched| watched.look == look) {
          watched.story.hears(next);
        }
      }
      There::Lost { chat, look, why } if self.watched.get(&chat).is_some_and(|watched| watched.look == look) => {
        self.watched.remove(&chat);
        self.loses(chat, &why).await;
      }
      _ => {}
    }
  }

  async fn loses(&mut self, chat: ChatId, why: &Told) {
    if let Some(open) = self.open.take_if(|open| open.chat == chat) {
      let lost = News::Lost {
        look: open.look,
        why: why.sentence.clone(),
      };
      // Whether the phone is still there shows with the next news.
      let _ = self.tell(&lost).await;
    }
  }

  async fn does(&mut self, wish: Wish) {
    match wish {
      Wish::Follow(phone, done) => {
        self.phone = Some(phone);
        self.said = Said::default();
        let _ = self.runner.ask(Ask::Follow).await;
        let _ = done.send(());
      }
      Wish::Open { chat, look, done } => {
        let _ = done.send(self.opens(chat, look).await);
      }
      Wish::Older { look, done } => {
        if let Some(open) = self.open.as_mut().filter(|open| open.look == look) {
          open.wants += AT_ONCE;
        }
        let _ = done.send(());
      }
      Wish::Close { look, done } => {
        if let Some(open) = self.open.take_if(|open| open.look <= look) {
          self.watches(open.chat).await;
        }
        let _ = done.send(());
      }
      Wish::Question { chat, question, done } => {
        let _ = done.send(self.question(chat, question));
      }
      Wish::Step { chat, step, done } => {
        let _ = done.send(self.step(chat, step));
      }
      Wish::Branches(branches) => self.branches.extend(branches),
    }
  }

  async fn opens(&mut self, chat: ChatId, look: u64) -> Result<(), Told> {
    let before = self.open.replace(Open {
      chat,
      look,
      wants: AT_ONCE,
      told: None,
      stands: None,
    });
    if let Some(before) = before.filter(|before| before.chat != chat) {
      self.watches(before.chat).await;
    }
    if self
      .watched
      .get(&chat)
      .is_some_and(|watched| watched.from_its_beginning)
    {
      return Ok(());
    }
    let opened = self.watch(chat, 0).await;
    if opened.is_err() {
      self.open = None;
    }
    opened
  }

  /// Begins or ends it, as the chat needs it now.
  async fn watches(&mut self, chat: ChatId) {
    let is_open = self.open.as_ref().is_some_and(|open| open.chat == chat);
    let shown = self.chats.as_ref().and_then(|chats| chats.get(&chat));
    let is_quiet = shown.is_none_or(|shown| shown.chat.now == Works::Idle);
    match self.watched.get(&chat) {
      Some(watched) if is_quiet && !is_open => {
        let look = watched.look;
        self.watched.remove(&chat);
        let _ = self.runner.ask(Ask::Close { chat, look }).await;
      }
      None if !is_quiet => {
        let after = shown.map_or(0, |shown| begins_behind(&shown.chat));
        if let Err(why) = self.watch(chat, after).await {
          tracing::warn!(%why, "a phone is not told what a chat does");
        }
      }
      _ => {}
    }
  }

  async fn watch(&mut self, chat: ChatId, after: u64) -> Result<(), Told> {
    self.looks += 1;
    let look = self.looks;
    self.watched.insert(
      chat,
      Watched {
        look,
        story: Story::default(),
        from_its_beginning: after == 0,
        asks: HashMap::new(),
      },
    );
    let reply = self.runner.ask(Ask::Open { chat, after, look }).await;
    let why = match reply {
      Ok(Ok(Reply::Opened(last))) => {
        if let Some(watched) = self.watched.get_mut(&chat) {
          watched.story.comes_until(last);
        }
        return Ok(());
      }
      Ok(Ok(_)) => told!("runner.no_answer"),
      Ok(Err(refusal)) => refusal.told,
      Err(error) => error.told(),
    };
    self.watched.remove(&chat);
    Err(why)
  }

  fn question(&self, chat: ChatId, question: u64) -> Option<Question> {
    let story = &self.watched.get(&chat)?.story;
    let told = told(&story.entries, &self.settings);
    let mut open = told.open.iter();
    open.find_map(|(number, _, asked)| (*number == question).then(|| (*asked).clone()))
  }

  fn step(&self, chat: ChatId, step: u64) -> (Option<String>, Vec<String>) {
    let Some(watched) = self.watched.get(&chat) else {
      return (None, Vec::new());
    };
    let (printed, files) = inside(&watched.story.entries, step);
    let printed = printed.map(|printed| {
      let from = printed.ceil_char_boundary(printed.len().saturating_sub(MOST_OF_OUTPUT));
      printed[from..].to_owned()
    });
    (printed, files.into_iter().map(str::to_owned).collect())
  }

  fn looks_for_branches(&self) {
    let (runner, Some(wishes)) = (self.runner.clone(), self.wishes.upgrade()) else {
      return;
    };
    let folders: Vec<String> = self
      .settings
      .projects
      .iter()
      .map(|project| project.folder.clone())
      .collect();
    tokio::spawn(async move {
      let mut branches = HashMap::new();
      for folder in folders {
        let found = runner.ask(Ask::Surroundings(folder.clone())).await;
        let branch = match found {
          Ok(Ok(Reply::Surroundings(found))) => found.branch,
          _ => None,
        };
        branches.insert(folder, branch);
      }
      let _ = wishes.send(Wish::Branches(branches)).await;
    });
  }

  async fn tell(&self, news: &News) -> Result<(), Untold> {
    match &self.phone {
      Some(phone) => match phone.tell_at_its_pace(news).await {
        Err(Untold::NotSent(error)) => {
          tracing::warn!(%error, "a phone is not told something");
          Ok(())
        }
        told => told,
      },
      None => Ok(()),
    }
  }

  async fn tells(&mut self) -> Result<(), Untold> {
    if self.phone.is_none() || self.chats.is_none() {
      return Ok(());
    }
    let projects = self.projects();
    if self.said.projects.as_ref() != Some(&projects) {
      self.tell(&News::Projects { all: projects.clone() }).await?;
      self.said.projects = Some(projects);
    }
    let accounts = self.accounts();
    if self.said.accounts.as_ref() != Some(&accounts) {
      self.tell(&accounts).await?;
      self.said.accounts = Some(accounts);
    }
    self.tells_chats().await?;
    self.tells_talk().await
  }

  async fn tells_chats(&mut self) -> Result<(), Untold> {
    let chats = self.chats.iter().flatten();
    let chats: BTreeMap<ChatId, Chat> = chats.map(|(id, shown)| (*id, self.chat(shown))).collect();
    match self.said.chats.take() {
      None => {
        let all = chats.values().cloned().collect();
        self.tell(&News::Chats { all }).await?;
      }
      Some(before) => {
        for chat in before.keys().filter(|chat| !chats.contains_key(chat)) {
          self.tell(&News::Gone { chat: *chat }).await?;
        }
        for (id, chat) in &chats {
          if before.get(id) != Some(chat) {
            self.tell(&News::Chat(Box::new(chat.clone()))).await?;
          }
        }
      }
    }
    self.said.chats = Some(chats);
    Ok(())
  }

  async fn tells_talk(&mut self) -> Result<(), Untold> {
    let Some(mut open) = self.open.take() else {
      return Ok(());
    };
    let told = self.tells_of(&mut open).await;
    self.open = Some(open);
    told
  }

  async fn tells_of(&mut self, open: &mut Open) -> Result<(), Untold> {
    let watched = self
      .watched
      .get_mut(&open.chat)
      .filter(|watched| watched.story.is_here());
    let Some(Watched { story, asks, .. }) = watched else {
      return Ok(());
    };
    let told = told(&story.entries, &self.settings);
    asks.retain(|number, _| told.open.iter().any(|(open, ..)| open == number));
    for (number, _, question) in &told.open {
      if !asks.contains_key(number) {
        let question = (*question).clone();
        let shown = tokio::task::spawn_blocking(move || asks::asks(&question)).await;
        asks.insert(*number, shown.unwrap_or(Asks::Elsewhere));
      }
    }
    let project = self.chats.iter().flatten().find(|(id, _)| **id == open.chat);
    let begins = project.map(|(_, shown)| self.settings.beginning(&shown.chat.project));
    let with = told.by.clone().or_else(|| begins.and_then(|begins| with_of(&begins)));
    let stands = Stands {
      look: open.look,
      with,
      waiting: story.waiting.iter().map(waits).collect(),
      asks: told
        .open
        .iter()
        .map(|(number, who, _)| Asked {
          question: *number,
          who: who.agent.clone(),
          what: asks.get(number).cloned().unwrap_or(Asks::Elsewhere),
        })
        .collect(),
    };
    let mut lines = told.lines;
    let before = lines.len().saturating_sub(open.wants);
    let lines = lines.split_off(before);
    let talked = talked(open, before, &lines);
    if let Some(talked) = talked {
      self.tell(&News::Talk(talked)).await?;
    }
    open.told = Some((before, lines));
    if open.stands.as_ref() != Some(&stands) {
      self.tell(&News::Stands(Box::new(stands.clone()))).await?;
      open.stands = Some(stands);
    }
    Ok(())
  }

  fn projects(&self) -> Vec<Project> {
    let projects = self.settings.projects.iter().map(|project| {
      let begins = self.settings.beginning(&project.folder);
      Project {
        id: project.folder.clone(),
        name: project.name().to_owned(),
        branch: self.branches.get(&project.folder).cloned().flatten(),
        mode: begins.mode,
        begins_with: with_of(&begins),
      }
    });
    projects.collect()
  }

  fn accounts(&self) -> News {
    let all = self.settings.accounts.iter().map(|account| {
      let mut limits = self.limits.iter();
      let limit = limits.find(|limit| limit.account == account.id && limit.model.is_none());
      Account {
        id: account.id.clone(),
        name: account.name.clone(),
        agent: agent(account.agent.name()),
        agent_name: account.agent.name().to_owned(),
        signed_out: matches!(account.agent, AgentKind::Api { .. }) && account.key.is_none(),
        at_limit: limit.is_some(),
        back_at: limit.and_then(|limit| limit.until),
      }
    });
    let projects = self
      .settings
      .projects
      .iter()
      .filter_map(|project| project.last.as_ref());
    let used = self.settings.general.last.iter().chain(projects);
    let mut last: Vec<_> = Vec::new();
    for with in used.map(with_here) {
      if self.settings.account(&with.account).is_some() && !last.contains(&with) {
        last.push(with);
      }
    }
    News::Accounts {
      all: all.collect(),
      last,
    }
  }

  fn chat(&self, shown: &Shown) -> Chat {
    let listed = &shown.chat;
    let watched = self.watched.get(&listed.id).filter(|watched| watched.story.is_here());
    let told = watched.map(|watched| told(&watched.story.entries, &self.settings));
    let at_work = listed.now != Works::Idle;
    let asked = told.as_ref().and_then(|told| told.open.first());
    let name = listed.agent_at_work.as_ref().or(listed.last_agent.as_ref());
    let agent_name = name.cloned().unwrap_or_default();
    Chat {
      id: listed.id,
      project: listed.project.clone(),
      title: listed.title.clone(),
      agent: agent(&agent_name),
      agent_name,
      changed: listed.changed,
      now: match (listed.now, asked, listed.ended) {
        (_, Some((_, _, question)), _) if at_work => asks::now(question),
        (Works::Waiting, None, _) if told.is_none() => Now::Wants,
        (Works::Working | Works::Waiting, ..) => Now::AtWork,
        (Works::Idle, _, Some(Outcome::Done)) => Now::Done,
        (Works::Idle, _, Some(Outcome::Failed)) => Now::Failed,
        (Works::Idle, _, Some(Outcome::Stopped | Outcome::Interrupted)) => Now::Stopped,
        (Works::Idle, _, None) => Now::New,
      },
      plans: told.as_ref().and_then(|told| told.plans.clone()),
      does: told.and_then(|told| told.does),
      put_away: listed.put_away,
      mode: listed.mode,
      commands: shown.commands,
    }
  }
}

fn with_of(begins: &simpleharness_link::settings::Beginning) -> Option<simpleharness_link::phone::With> {
  let account = begins.account?;
  Some(match begins.last {
    Some(last) => with_here(last),
    None => simpleharness_link::phone::With {
      account: account.id.clone(),
      model: account.model.clone(),
      effort: account.effort.clone(),
    },
  })
}

/// A question of a helper can be from a turn that is over.
fn begins_behind(chat: &Listed) -> u64 {
  let first = chat.still_open.iter().copied().chain([chat.over_before]).min();
  first.unwrap_or(0).saturating_sub(1)
}

fn talked(open: &Open, before: usize, lines: &[Line]) -> Option<Talked> {
  let keep = match &open.told {
    // Older ones were asked for, or somebody has gone back.
    Some((was_before, told)) if before >= *was_before => {
      let gone = before - was_before;
      let told = told.get(gone..).unwrap_or_default();
      let same = told.iter().zip(lines).take_while(|(told, line)| told == line).count();
      if same == lines.len() && same == told.len() {
        return None;
      }
      same
    }
    _ => 0,
  };
  Some(Talked {
    look: open.look,
    before,
    keep,
    lines: lines[keep..].to_vec(),
  })
}

fn waits(waiting: &simpleharness_link::chat::Waiting) -> Waiting {
  Waiting {
    number: waiting.number,
    words: waiting.words.chars().take(MOST_OF_WAITING).collect(),
    pictures: waiting.pictures.clone(),
    agent: waiting.by.agent.clone(),
    goes: match waiting.goes {
      Goes::Now => WhenItGoes::Now,
      Goes::Unread => WhenItGoes::Unread,
      Goes::AfterStep | Goes::AfterTurn(_) | Goes::NotSent(_) => WhenItGoes::Later,
    },
  }
}
