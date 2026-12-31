use std::sync::Arc;

use serde_json::Value;
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Begun, ChatId, Compacted, Entry, Picture, Reply, What};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::Checked;
use simpleharness_link::helper::{Stage, Stopper, Terms};
use simpleharness_link::later::PlannedBy;
use simpleharness_link::mail::Mail;
use simpleharness_link::tools::Became as ProgramBecame;
use simpleharness_link::turn::{Ended, Helped, HelperNews, Step, SumsUp, ToolAnswer};
use simpleharness_link::woken::Became;

use crate::story::{Asked, CompactsEnd, Unanswered, Woken, woken};

#[derive(Clone)]
pub struct Event {
  pub number: u64,
  pub at: u64,
  pub helper: Option<u32>,
  pub news: News,
}

#[derive(Clone)]
pub enum News {
  Said {
    text: String,
    pictures: Arc<[Picture]>,
    planned_by: Option<PlannedBy>,
    was_planned: bool,
    is_meanwhile: bool,
    command: Option<Command>,
    device: Option<Arc<str>>,
  },
  Woken {
    woken: Option<Woken>,
    mail: Vec<Mail>,
    is_meanwhile: bool,
  },
  Begun(Begun, Option<u64>),
  Handed {
    by: Begun,
    name: String,
    task: String,
    call: String,
    terms: Box<Terms>,
  },
  Read {
    texts: Arc<[Arc<str>]>,
    written_by: Vec<(String, u64)>,
  },
  Stage(Stage),
  StoppedBy(Stopper),
  Text(String),
  Thought(String),
  TakenBack(u64),
  Called(Arc<Called>),
  CameBack {
    id: String,
    back: Back,
  },
  Holds(u64),
  Fits(u64),
  Quiet,
  Runs {
    script: simpleharness_link::scripts::Script,
    file: String,
    text: String,
    called: Option<simpleharness_link::scripts::Called>,
  },
  OfScript {
    run: u64,
    what: Box<simpleharness_link::scripts::ScriptNews>,
    pictures: Arc<[Picture]>,
  },
  SentBy(simpleharness_link::scripts::Script, String),
  Silent(Unanswered),
  SumsUp,
  SummedUp,
  Compacts {
    by: Begun,
    keep: String,
    was_planned: bool,
    alone: bool,
  },
  Compacted(CompactsEnd),
  Checked(Arc<Checked>),
  Ended(Ended),
  Changed {
    call: String,
    files: Arc<[Edited]>,
  },
  Program {
    call: String,
    name: String,
    became: ProgramBecame,
  },
  Asked(Arc<Asked>),
  Answered {
    question: u64,
    reply: Arc<Reply>,
  },
  Withdrawn(u64),
  GoesOnFrom {
    chat: ChatId,
    title: String,
  },
}

pub struct Called {
  pub id: String,
  pub tool: String,
  pub arguments: Arc<Value>,
}

#[derive(Clone)]
pub struct Back {
  pub answer: Arc<ToolAnswer>,
  /// Of all that came back, also when the answer is kept without its text.
  pub bytes: u64,
  pub pictures: Arc<[Picture]>,
}

impl From<Entry> for Event {
  fn from(entry: Entry) -> Self {
    let Entry {
      number,
      at,
      what,
      pictures,
      planned_by,
      was_planned,
      command,
      device,
      ..
    } = entry;
    let said = |text, is_meanwhile| News::Said {
      text,
      pictures: pictures.clone().into(),
      planned_by: planned_by.clone(),
      was_planned,
      is_meanwhile,
      command: command.clone(),
      device: device.as_deref().map(Into::into),
    };
    let (helper, news) = match what {
      What::Said(text) => (None, said(text, false)),
      What::SaidMeanwhile(text) => (None, said(text, true)),
      What::Woken(all) => (None, woken(&all, false)),
      What::WokenMeanwhile(all) => (None, woken(&all, true)),
      What::Begun(by) => (None, News::Begun(by, entry.thinking_since)),
      What::Step(step) => (None, of_step(step, pictures)),
      What::Helped(Helped { helper, what }) => {
        let news = match what {
          HelperNews::Begun {
            by,
            name,
            task,
            call,
            terms,
          } => News::Handed {
            by,
            name,
            task,
            call,
            terms,
          },
          HelperNews::Step(step) => of_step(step, pictures),
          HelperNews::Woken(all) => woken(&all.into_iter().map(Became::from).collect::<Vec<_>>(), true),
          HelperNews::Read(all) => {
            let (texts, written_by): (Vec<Arc<str>>, _) = all
              .into_iter()
              .map(|mail| (mail.text.into(), (mail.written_by, mail.at)))
              .unzip();
            News::Read {
              texts: texts.into(),
              written_by,
            }
          }
          HelperNews::Ended(how) => News::Ended(how),
          HelperNews::Stage(stage) => News::Stage(stage),
          HelperNews::StoppedBy(stopper) => News::StoppedBy(stopper),
        };
        (Some(helper), news)
      }
      What::Changed(changed) => {
        let helper = changed.files.first().and_then(|file| file.who.helper);
        let news = News::Changed {
          call: changed.call,
          files: changed.files.into(),
        };
        (helper, news)
      }
      What::Asked { who, question } => {
        let helper = who.helper;
        let asked = Asked { number, who, question };
        (helper, News::Asked(Arc::new(asked)))
      }
      What::Answered { question, reply } => {
        let reply = Arc::new(reply);
        (None, News::Answered { question, reply })
      }
      What::Withdrawn { question } => (None, News::Withdrawn(question)),
      What::Ended(how) => (None, News::Ended(how)),
      What::Compacts { by, keep, alone } => {
        let compacts = News::Compacts {
          by,
          keep,
          was_planned,
          alone,
        };
        (None, compacts)
      }
      What::Compacted(became) => (None, News::Compacted(ended(became))),
      What::Checked(checked) => (None, News::Checked(Arc::new(checked))),
      What::SentBy { script, text } => (None, News::SentBy(script, text)),
      What::Runs {
        name,
        whose,
        file,
        text,
        called,
      } => {
        let script = simpleharness_link::scripts::Script {
          run: number,
          name,
          whose,
        };
        let news = News::Runs {
          script,
          file,
          text,
          called,
        };
        (None, news)
      }
      What::OfScript { run, what } => {
        let news = News::OfScript {
          run,
          what: Box::new(what),
          pictures: pictures.into(),
        };
        (None, news)
      }
      What::Program(of) => (
        of.helper,
        News::Program {
          call: of.call,
          name: of.name,
          became: of.became,
        },
      ),
      What::GoesOnFrom { chat, title } => (None, News::GoesOnFrom { chat, title }),
    };
    Self {
      number,
      at,
      helper,
      news,
    }
  }
}

/// How long it took is known only together with its beginning.
fn ended(became: Compacted) -> CompactsEnd {
  match became {
    Compacted::Memory(memory) => CompactsEnd::Memory {
      memory: Arc::from(memory),
      after: 0,
    },
    Compacted::Done { .. } => CompactsEnd::ForItself { after: 0 },
    Compacted::Failed(failure) => CompactsEnd::Failed(failure),
    Compacted::Stopped => CompactsEnd::Stopped,
    Compacted::Interrupted => CompactsEnd::Interrupted,
  }
}

fn woken(all: &[Became], is_meanwhile: bool) -> News {
  News::Woken {
    woken: woken::told(all),
    mail: all.iter().filter_map(Became::mail).cloned().collect(),
    is_meanwhile,
  }
}

pub(super) fn of_step(step: Step, pictures: Vec<Picture>) -> News {
  match step {
    Step::Text(text) => News::Text(text),
    Step::Thought(text) => News::Thought(text),
    Step::TakenBack(bytes) => News::TakenBack(bytes),
    Step::ToolCall(call) => News::Called(Arc::new(Called {
      id: call.id,
      tool: call.tool,
      arguments: Arc::new(call.arguments),
    })),
    Step::ToolResult { id, answer } => {
      let back = Back {
        bytes: answer.text.len() as u64,
        answer: Arc::new(answer),
        pictures: pictures.into(),
      };
      News::CameBack { id, back }
    }
    Step::Context(holds) => News::Holds(holds),
    Step::Usage(usage) => usage.context_window.map_or(News::Quiet, News::Fits),
    Step::Session(_) => News::Quiet,
    Step::Retry { attempt, of, at } => News::Silent(Unanswered { attempt, of, at }),
    Step::SumsUp(SumsUp::Begun) => News::SumsUp,
    Step::SumsUp(SumsUp::Done) => News::SummedUp,
    Step::SumsUp(SumsUp::CameToNothing) => News::Quiet,
  }
}

impl Event {
  pub fn first(&self) -> u64 {
    match &self.news {
      News::Text(text) | News::Thought(text) => (self.number + 1).saturating_sub(text.len() as u64),
      _ => self.number,
    }
  }

  pub fn bytes(&self) -> u64 {
    match &self.news {
      News::Said { text, .. } | News::Text(text) => text.len() as u64,
      News::Called(called) => called.arguments.to_string().len() as u64,
      News::CameBack { back, .. } => back.bytes,
      _ => 0,
    }
  }

  pub fn behind(mut self, number: u64) -> Option<Self> {
    let known = (number + 1).saturating_sub(self.first());
    if self.number <= number {
      return None;
    }
    if let News::Text(text) | News::Thought(text) = &mut self.news {
      let known = usize::try_from(known).unwrap_or(usize::MAX);
      text.drain(..text.ceil_char_boundary(known));
    }
    Some(self)
  }

  pub fn up_to(mut self, number: u64) -> Option<Self> {
    if self.number <= number {
      return Some(self);
    }
    let first = self.first();
    let left = usize::try_from((number + 1).saturating_sub(first)).unwrap_or(usize::MAX);
    let (News::Text(text) | News::Thought(text)) = &mut self.news else {
      return None;
    };
    text.truncate(text.floor_char_boundary(left));
    if text.is_empty() {
      return None;
    }
    self.number = first + text.len() as u64 - 1;
    Some(self)
  }
}
