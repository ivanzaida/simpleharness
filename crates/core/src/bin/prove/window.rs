use std::collections::BTreeSet;
use std::error::Error;
use std::path::Path;

use serde::{Deserialize, Serialize};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Entry, Message, Next, Question, Reply as Answer, What};
use simpleharness_link::local::Local;
use simpleharness_link::messages::{Ask, Messages, News, Reply, With};
use simpleharness_link::pages::WhyNot;
use simpleharness_link::question::Who as Asker;
use simpleharness_link::server::ServerStatus;
use simpleharness_link::settings::{AgentKind, Change, NewAccount, Settings, Typed, deepseek};
use simpleharness_link::task::Task;
use simpleharness_link::turn::Ended;
use simpleharness_link::window::{Heard, Link};
use url::Url;

use super::arguments::{Actor, Who};
use super::model::Model;
use super::show::Printer;

pub type Trouble = Box<dyn Error + Send + Sync>;

pub type Person<'a> = dyn FnMut(&Asker, &Question) -> Answer + Send + 'a;

#[derive(Clone, Serialize, Deserialize)]
pub enum Source {
  Scripted,
  Real { key: Option<Typed> },
}

pub struct Window {
  link: Link<Messages>,
  heard: Heard<Messages>,
  pub settings: Settings,
  pub servers: Vec<ServerStatus>,
  knows: bool,
  looks: u64,
  pub view: View,
  pub printer: Printer,
}

#[derive(Default)]
pub struct View {
  pub chat: ChatId,
  look: u64,
  pub entries: Vec<Entry>,
  pub tasks: Vec<Task>,
}

impl View {
  pub fn ends(&self) -> Vec<&Ended> {
    let ends = self.entries.iter().filter_map(|entry| match &entry.what {
      What::Ended(ended) => Some(ended),
      _ => None,
    });
    ends.collect()
  }

  fn asked(&self) -> Vec<(u64, Asker, Question)> {
    let mut asked = Vec::new();
    for entry in &self.entries {
      match &entry.what {
        What::Asked { who, question } => asked.push((entry.number, who.clone(), question.clone())),
        What::Answered { question, .. } | What::Withdrawn { question } => {
          asked.retain(|(number, ..)| number != question);
        }
        _ => {}
      }
    }
    asked
  }
}

impl Window {
  pub async fn open(runner: &Local) -> Result<Self, Trouble> {
    let (link, heard) = Link::open(runner).await?;
    let mut window = Self {
      link,
      heard,
      settings: Settings::default(),
      servers: Vec::new(),
      knows: false,
      looks: 0,
      view: View::default(),
      printer: Printer::default(),
    };
    window.ask(Ask::Follow).await?;
    while !window.knows {
      window.hear().await?;
    }
    Ok(window)
  }

  pub async fn ask(&self, ask: Ask) -> Result<Reply, Trouble> {
    self
      .link
      .ask(ask)
      .await?
      .map_err(|refusal| refusal.told.sentence.into())
  }

  pub async fn change(&self, change: Change) -> Result<Option<String>, Trouble> {
    match self.ask(Ask::Change(change)).await? {
      Reply::Changed(name) => Ok(name),
      other => Err(unexpected(&other)),
    }
  }

  pub async fn hire(&self, actors: &[(&Actor, Option<&Model>)], source: &Source) -> Result<Vec<String>, Trouble> {
    let actors = actors
      .iter()
      .map(|(actor, model)| (*actor, model.map(|model| &*model.url)));
    self.hire_at(&actors.collect::<Vec<_>>(), source).await
  }

  /// Takes away all other accounts, so that nobody can hand work to them.
  pub async fn hire_at(&self, actors: &[(&Actor, Option<&str>)], source: &Source) -> Result<Vec<String>, Trouble> {
    let mut hired = Vec::new();
    for (actor, model) in actors {
      hired.push(match actor.who {
        Who::DeepSeek => self.add_api(actor, *model, source).await?,
        Who::Claude | Who::Codex => {
          let mut accounts = self.settings.accounts.iter();
          let account = accounts.find(|account| account.agent.name() == actor.who.name());
          let account = account.ok_or("The runner has no account for this agent.")?.id.clone();
          self
            .change(Change::AccountModel {
              account: account.clone(),
              model: actor.model.clone(),
              effort: None,
            })
            .await?;
          account
        }
      });
    }
    for account in &self.settings.accounts {
      if !hired.contains(&account.id) {
        self.change(Change::RemoveAccount(account.id.clone())).await?;
      }
    }
    Ok(hired)
  }

  async fn add_api(&self, actor: &Actor, model: Option<&str>, source: &Source) -> Result<String, Trouble> {
    let key = match source {
      Source::Real { key } => key.clone(),
      Source::Scripted => Some(Typed::new("scripted")),
    };
    let account = NewAccount {
      name: "The proof".into(),
      agent: match model {
        None => deepseek(),
        Some(address) => AgentKind::Api {
          name: actor.who.name().into(),
          address: Url::parse(address)?,
          images: false,
        },
      },
      key,
      // Our loop knows a default only for DeepSeek's own address.
      model: actor.model.clone().or_else(|| model.map(|_| "scripted".into())),
      effort: None,
    };
    let id = self.change(Change::AddAccount(account)).await?;
    Ok(id.ok_or("The runner has not named the new account.")?)
  }

  pub async fn begin(&mut self, project: &Path, mode: Mode) -> Result<ChatId, Trouble> {
    let project = project.to_string_lossy().into_owned();
    let project = self.change(Change::AddProject(project)).await?;
    let project = project.ok_or("The runner has not named the project.")?;
    let mode = Some(mode);
    match self
      .ask(Ask::Begin {
        project,
        mode,
        servers: Default::default(),
      })
      .await?
    {
      Reply::Begun(chat) => self.look_at(chat).await.map(|()| chat),
      other => Err(unexpected(&other)),
    }
  }

  pub async fn look_at(&mut self, chat: ChatId) -> Result<(), Trouble> {
    self.looks += 1;
    let look = self.looks;
    self.view = View {
      chat,
      look,
      ..View::default()
    };
    self.ask(Ask::Open { chat, after: 0, look }).await.map(drop)
  }

  pub async fn turn(&mut self, account: &str, text: &str, person: &mut Person<'_>) -> Result<(), Trouble> {
    let ends = self.view.ends().len();
    self.say(account, text).await?;
    self.until(person, |window| window.view.ends().len() > ends).await
  }

  pub async fn say(&self, account: &str, text: &str) -> Result<(), Trouble> {
    let ask = Ask::Say {
      thinking_since: None,
      chat: self.view.chat,
      message: Message {
        text: text.into(),
        images: Vec::new(),
        command: None,
        device: None,
      },
      with: With {
        account: account.into(),
        model: None,
        effort: None,
      },
      place: None,
    };
    self.ask(ask).await.map(drop)
  }

  pub async fn until(&mut self, person: &mut Person<'_>, is_so: impl Fn(&Self) -> bool) -> Result<(), Trouble> {
    let mut answered = BTreeSet::new();
    loop {
      for (question, who, asked) in self.view.asked() {
        if !answered.insert(question) {
          continue;
        }
        let ask = Ask::Answer {
          chat: self.view.chat,
          question,
          reply: person(&who, &asked),
        };
        // The agent can have ended, or somebody else have answered, and this window has not heard of it yet.
        if let Err(why) = self.ask(ask).await {
          self.printer.note(&why.to_string());
        }
      }
      if is_so(self) {
        return Ok(());
      }
      self.hear().await?;
    }
  }

  async fn hear(&mut self) -> Result<(), Trouble> {
    match self.heard.next().await? {
      News::Settings(settings) => self.settings = settings,
      News::Servers(servers) => self.servers = servers,
      // It comes behind the settings and the servers.
      News::Chats(_) => self.knows = true,
      News::Chat(_)
      | News::Gone(_)
      | News::Held(_)
      | News::NotRead(_)
      | News::WorktreesChanged
      | News::Origins(_)
      | News::Limits(_)
      | News::Usage(_)
      | News::Update(_)
      | News::Storage(_)
      | News::Crash(_)
      | News::Terminal { .. }
      | News::Notice { .. }
      | News::Changes { .. } => {}
      News::InPage { call, .. } => {
        let answer = Err(WhyNot::NoPages);
        self.ask(Ask::PageSays { call, answer }).await?;
      }
      News::LeavePage(_) | News::FromScript { .. } | News::BrowserCameBack { .. } => {}
      News::SignInAt { page, .. } => {
        return Err(format!("Somebody was to sign in at {page}, and nobody is here.").into());
      }
      News::Next { chat, look, next } if self.shows(chat, look) => self.take(next)?,
      News::Tasks { chat, look, tasks } if self.shows(chat, look) => self.view.tasks = tasks,
      News::Lost { chat, look, why } if self.shows(chat, look) => return Err(why.sentence.into()),
      // It was still on the way when another chat was opened, or the same one again.
      News::Next { .. } | News::Tasks { .. } | News::Lost { .. } => {}
    }
    Ok(())
  }

  fn shows(&self, chat: ChatId, look: u64) -> bool {
    self.view.chat == chat && self.view.look == look
  }

  fn take(&mut self, next: Next) -> Result<(), Trouble> {
    let entries = &mut self.view.entries;
    match next {
      Next::Entries(new) | Next::Waiting { entries: new, .. } => {
        for entry in new {
          let last = entries.last().map_or(0, |last| last.number);
          if entry.number <= last {
            return Err(format!("The runner told entry {} after entry {last}.", entry.number).into());
          }
          self.printer.entry(&entry);
          entries.push(entry);
        }
      }
      Next::Back(to) => {
        entries.retain(|entry| entry.number <= to);
        self
          .printer
          .note("What came last is taken back: the runner had not saved it.");
      }
    }
    Ok(())
  }
}

pub fn unexpected(reply: &Reply) -> Trouble {
  format!("The runner gave a reply to something else: {reply:?}.").into()
}
