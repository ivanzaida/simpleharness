use std::sync::Arc;

use simpleharness_link::chat::{ChatId, Question, Reply};
use simpleharness_link::helper::Stage;
use simpleharness_link::told::Told;
use simpleharness_link::turn::Ended;
use simpleharness_ui::step::State;

use super::words::{one_line, text};
use super::{Call, Handed, Stands};
use crate::place::Pane;
use crate::story::{Did, Message, Outcome, Says, Unread, Waits, Word};

const STOPPED_UNREAD: &str = "helper.stopped_unread";
const FAILED_UNREAD: &str = "helper.failed_unread";
/// The runner says the same words to the helper.
const ALONE: &str = "Nobody can answer you now";
const STOPPED: &str = "You were stopped.";

#[derive(Default)]
pub struct OfMail {
  pub to: Option<Reader>,
  /// The agent that this helper works for.
  pub asks: Option<Arc<str>>,
  pub is_asked: bool,
  pub is_held_back: bool,
  pub is_not_read_yet: bool,
  pub unread: Option<Told>,
}

pub struct Reader {
  helper: u32,
  name: String,
  has_asked: bool,
}

impl Reader {
  pub fn of(helper: &Handed) -> Self {
    Self {
      helper: helper.helper,
      name: helper.name.clone(),
      has_asked: helper.stage == Stage::WaitsForAgent && helper.over.is_none(),
    }
  }
}

impl OfMail {
  pub fn answers(&self) -> bool {
    self.to.as_ref().is_some_and(|to| to.has_asked)
  }
}

impl Call {
  pub fn chat(&self) -> Option<ChatId> {
    self.arguments.get("chat")?.as_u64()
  }

  pub fn waits_for(&self, helper: u32) -> bool {
    let is_handed = self.handed.as_ref().is_some_and(|handed| handed.helper == helper);
    let writes = self.is("send_message") && self.mail.to.as_ref().is_some_and(|to| to.helper == helper);
    self.back.is_none() && (is_handed || writes)
  }

  pub fn reader(&self) -> Word {
    if let Some(to) = &self.mail.to {
      return Word::Link {
        name: one_line(&to.name),
        opens: Pane::Helpers {
          helper: Some(to.helper),
        },
      };
    }
    match self.chat() {
      Some(chat) => Word::Chat {
        chat,
        title: self.title_then(),
      },
      None => Word::Text {
        key: "steps.what.helper",
      },
    }
  }

  fn title_then(&self) -> Option<String> {
    let (_, back) = self.back.as_ref()?;
    let (_, rest) = back.answer.text.strip_prefix("Sent to chat ")?.split_once(", ")?;
    let mut titles = serde_json::Deserializer::from_str(rest).into_iter::<String>();
    titles.next()?.ok()
  }

  fn suggested(&self) -> Option<(u64, &simpleharness_link::mail::SuggestedChat)> {
    let asked = &self.asking.as_ref()?.asked;
    match &asked.question {
      Question::NewChat(suggested) => Some((asked.number, suggested)),
      _ => None,
    }
  }

  pub fn suggests(&self) -> Option<Says> {
    let is_open = self.asking.as_ref().is_some_and(|asking| asking.is_open());
    let (question, suggested) = self.suggested().filter(|_| is_open)?;
    Some(Says::NewChat {
      question,
      suggested: suggested.clone(),
    })
  }

  pub fn started(&self) -> Option<Word> {
    let Some(Reply::NewChat(Some(chat))) = self.asking.as_ref()?.reply.as_deref() else {
      return None;
    };
    let (_, suggested) = self.suggested()?;
    Some(Word::Chat {
      chat: *chat,
      title: Some(suggested.name.clone()),
    })
  }

  pub(super) fn mail_stands(&self, over: Option<&Ended>) -> Option<Stands> {
    if self.is("start_chat") {
      let reply = self.asking.as_ref()?.reply.as_deref()?;
      return Some(Stands {
        result: match reply {
          Reply::NewChat(_) => Vec::new(),
          _ => vec![Outcome::NotNow],
        },
        ..Stands::done(None)
      });
    }
    if self.is("delegate") {
      let handed = self.handed.as_ref().filter(|_| self.mail.is_asked)?;
      let (at, _) = self.back.as_ref()?;
      let result = handed.terms().chain([Outcome::HasQuestion]);
      return Some(Stands {
        result: result.collect(),
        ..Stands::done(Some(at.saturating_sub(handed.since)))
      });
    }
    if !self.is("send_message") {
      return None;
    }
    let outcome = |outcome: Outcome, stands: Stands| {
      Some(Stands {
        result: vec![outcome],
        ..stands
      })
    };
    if let Some(why) = &self.mail.unread {
      return match why.key.as_str() {
        STOPPED_UNREAD => outcome(Outcome::StoppedUnread, Stands::done(None)),
        FAILED_UNREAD => outcome(Outcome::FailedUnread, Stands::failed(None)),
        _ if self.chat().is_none() => outcome(Outcome::FailedUnread, Stands::failed(None)),
        _ => outcome(Outcome::NotDelivered, Stands::failed(None)),
      };
    }
    if self.mail.is_not_read_yet {
      return outcome(Outcome::NotReadYet, Stands::done(None));
    }
    match &self.back {
      Some((_, back)) if self.mail.asks.is_some() => match &*back.answer.text {
        STOPPED => Some(Stands::stopped(None, over)),
        text if back.answer.failed || text.starts_with(ALONE) => outcome(Outcome::WentOnAlone, Stands::done(None)),
        _ => Some(Stands::done(None)),
      },
      Some((_, back)) if back.answer.failed => outcome(Outcome::NotDelivered, Stands::failed(None)),
      Some(_) => Some(Stands::done(None)),
      None if over.is_none() && self.waits_since().is_some() => Some(Stands::done(None)),
      None => None,
    }
  }

  fn waits_since(&self) -> Option<u64> {
    let waits = self.back.is_none() && !self.mail.is_asked && (self.mail.asks.is_some() || self.mail.answers());
    waits.then_some(self.at)
  }

  pub(super) fn message(&self, stands: State) -> Option<Message> {
    let is_question = self.mail.asks.is_some();
    let text = match &*self.tool {
      "send_message" => text(&self.arguments, "message")?,
      "start_chat" => text(&self.arguments, "brief")?,
      _ => return None,
    };
    let refused = self.back.as_ref().filter(|(_, back)| back.answer.failed);
    let refused = refused.filter(|_| self.is("send_message") && !is_question);
    let unread = match &self.mail.unread {
      Some(why) if [STOPPED_UNREAD, FAILED_UNREAD].contains(&why.key.as_str()) => None,
      Some(why) => Some(Unread::Told(why.clone())),
      None => refused.map(|(_, back)| Unread::Said(back.answer.text.as_str().into())),
    };
    // Once the turn is over nobody waits any more, and its step does not count as done then.
    let is_done = matches!(stands, State::Done { .. });
    let since = self.waits_since().filter(|_| is_done && self.is("send_message"));
    let waits = since.map(|since| Waits {
      did: Did::waits_for(match &self.mail.asks {
        Some(agent) => Word::Plain(one_line(agent)),
        None => self.reader(),
      }),
      since,
      opens: self.mail.to.as_ref().filter(|_| !is_question).map(|to| Pane::Helpers {
        helper: Some(to.helper),
      }),
    });
    Some(Message {
      text: text.into(),
      is_question,
      unread,
      waits,
    })
  }
}

/// The first line of the answer is for the person as well, and the rest only for the agent.
pub fn held_by_another(answer: &str) -> Option<&str> {
  let (first, rest) = answer.split_once("\n\n")?;
  let is_it = first.contains(" has held this file since ") && rest.starts_with("That is chat ");
  is_it.then_some(first)
}
