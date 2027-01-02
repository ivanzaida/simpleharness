use std::sync::Arc;

use simpleharness_link::chat::{ChatId, Question, Reply};
use simpleharness_link::helper::Stage;
use simpleharness_link::told::Told;
use simpleharness_link::turn::Ended;
use simpleharness_ui::step::State;

use super::words::{one_line, text};
use super::{Call, Handed, Stands};
use crate::place::Pane;
use crate::story::{Did, Fate, Outcome, Says, Unread, Waits, Word, Wrote};

const STOPPED_UNREAD: &str = "helper.stopped_unread";
const FAILED_UNREAD: &str = "helper.failed_unread";
/// The runner says the same words to the helper.
const ALONE: &str = "Nobody can answer you now";
const STOPPED: &str = "You were stopped.";
const CALL_STOPPED: &str = "The call was stopped before it was over.";
const CHAT_WAS_STOPPED: &str = "That chat was stopped before the message was there.";

#[derive(Default)]
pub struct OfMail {
  pub to: Option<Reader>,
  pub asks: Option<Arc<str>>,
  pub is_asked: bool,
  pub is_held_back: bool,
  pub is_not_read_yet: bool,
  pub is_read: bool,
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

  pub fn helper(&self) -> Option<u32> {
    self.arguments.get("helper")?.as_u64()?.try_into().ok()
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

  pub(super) fn mail_stands(&self) -> Option<Stands> {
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
    None
  }

  pub(super) fn wrote(&self, over: Option<&Ended>) -> Option<Wrote> {
    let text = text(&self.arguments, "message").filter(|_| self.is("send_message"))?;
    let fate = self.fate(over.filter(|_| self.back.is_none()));
    let waits = matches!(fate, None | Some(Fate::NotReadYet)) && over.is_none();
    Some(Wrote {
      to: match &self.mail.asks {
        Some(agent) => Word::Plain(one_line(agent)),
        None => self.reader(),
      },
      text: text.into(),
      waits: self.awaits().filter(|_| waits),
      fate,
    })
  }

  fn fate(&self, over: Option<&Ended>) -> Option<Fate> {
    let was_never_sent = self.back.as_ref().is_none_or(|(_, back)| back.answer.failed);
    if self.permit.is_denied {
      return Some(Fate::Denied);
    }
    if was_never_sent && (self.permit.is_withdrawn || !self.permit.open().is_empty()) {
      return Some(ended(over));
    }
    if let Some(why) = &self.mail.unread {
      return Some(match why.key.as_str() {
        STOPPED_UNREAD => Fate::StoppedUnread,
        FAILED_UNREAD => Fate::FailedUnread,
        _ => Fate::NotDelivered {
          why: Unread::Told(why.clone()),
          after_stop: why.sentence == CHAT_WAS_STOPPED,
        },
      });
    }
    if self.mail.is_not_read_yet {
      return Some(Fate::NotReadYet);
    }
    // The call can go on after that until the helper is done, and fail with it.
    if self.mail.is_read {
      return None;
    }
    let is_question = self.mail.asks.is_some();
    let Some((_, back)) = &self.back else {
      return match over? {
        Ended::Stopped | Ended::Done if is_question => Some(Fate::StoppedUnanswered),
        how => Some(ended(Some(how))),
      };
    };
    let answer = &*back.answer.text;
    let is_stopped = [STOPPED, CALL_STOPPED].contains(&answer);
    match is_question {
      true if is_stopped => Some(Fate::StoppedUnanswered),
      true => (back.answer.failed || answer.starts_with(ALONE)).then_some(Fate::WentOnAlone),
      false if !back.answer.failed => None,
      false if is_stopped => Some(Fate::Stopped),
      false => Some(Fate::NotDelivered {
        // What comes below the first lines only the agent can use.
        why: Unread::Said(answer.split("\n\n").next().unwrap_or_default().into()),
        after_stop: answer == CHAT_WAS_STOPPED,
      }),
    }
  }

  fn awaits(&self) -> Option<Waits> {
    let is_question = self.mail.asks.is_some();
    let waits = self.back.is_none() && !self.mail.is_asked && (is_question || self.mail.answers());
    waits.then(|| Waits {
      did: Did::waits_for(match &self.mail.asks {
        Some(agent) => Word::Plain(one_line(agent)),
        None => self.reader(),
      }),
      state: State::Running { since: self.at },
      opens: self.mail.to.as_ref().filter(|_| !is_question).map(|to| Pane::Helpers {
        helper: Some(to.helper),
      }),
    })
  }

  pub(super) fn brief(&self) -> Option<Arc<str>> {
    text(&self.arguments, "brief")
      .filter(|_| self.is("start_chat"))
      .map(Arc::from)
  }
}

fn ended(over: Option<&Ended>) -> Fate {
  match over {
    None | Some(Ended::Stopped | Ended::Done) => Fate::Stopped,
    Some(Ended::Interrupted | Ended::Failed(_)) => Fate::BrokeOff,
  }
}

/// The first line of the answer is for the person as well, and the rest only for the agent.
pub fn held_by_another(answer: &str) -> Option<&str> {
  let (first, rest) = answer.split_once("\n\n")?;
  let is_it = first.contains(" has held this file since ") && rest.starts_with("That is chat ");
  is_it.then_some(first)
}
