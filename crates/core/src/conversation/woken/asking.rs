use simpleharness_link::chat::{Begun, What};
use simpleharness_link::mail::Mail;
use simpleharness_link::woken::Became;
use tokio::sync::oneshot;

use super::super::helpers::MailOfHelpers;
use super::super::shared::State;
use super::{Slot, is_question};

/// Told once more, an agent has a turn of its own for the question. After that it will not answer.
const MOST_TOLD: u32 = 2;

#[derive(Debug)]
pub(crate) enum Answered {
  Word(Box<Mail>),
  Nobody,
}

pub(crate) struct Asks {
  by: Begun,
  mail: Mail,
  told: u32,
  answer: oneshot::Sender<Answered>,
}

fn is_from(slot: &Slot, helper: u32) -> bool {
  slot.note.of.mail().and_then(|mail| mail.from.helper()) == Some(helper)
}

fn untold_question_of(helper: u32) -> impl Fn(&Slot) -> bool {
  move |slot| slot.given.is_none() && is_from(slot, helper)
}

impl State {
  pub(super) fn questions_are_told(&mut self, all: &[Became]) {
    for helper in all.iter().filter_map(|of| of.mail()?.from.helper()) {
      if let Some(asks) = self.asking.get_mut(&helper) {
        asks.told += 1;
      }
    }
  }

  pub fn asks_no_more(&mut self, helper: u32) {
    self.asking.remove(&helper);
    if !self.news.take(untold_question_of(helper)).is_empty() {
      self.save_queue();
      self.follow();
    }
  }

  /// Those whose question nobody will be told in the time to come.
  pub(in crate::conversation) fn let_go_on_alone(&mut self) {
    let nobody_hears = |slot: &&Slot| {
      let is_untold = slot.given.is_none() && is_question(&slot.note.of);
      is_untold && self.held(slot).is_some()
    };
    let slots = self.news.slots.iter().filter(nobody_hears);
    let helpers: Vec<_> = slots.filter_map(|slot| slot.note.of.mail()?.from.helper()).collect();
    for helper in helpers {
      self.is_alone(helper);
    }
  }

  fn is_alone(&mut self, helper: u32) {
    let asks = self.asking.remove(&helper);
    if !self.news.take(untold_question_of(helper)).is_empty() {
      self.save_queue();
    }
    if let Some(asks) = asks {
      let _ = asks.answer.send(Answered::Nobody);
    }
  }

  pub fn ends_without_an_answer(&mut self, agent: &str) {
    let told = self
      .asking
      .iter()
      .filter(|(_, asks)| asks.told > 0 && asks.by.agent == agent);
    let told: Vec<_> = told
      .map(|(helper, asks)| (*helper, asks.told, asks.by.clone(), asks.mail.clone()))
      .collect();
    for (helper, times, by, mail) in told {
      let waits = self.news.slots.iter().any(|slot| is_from(slot, helper));
      match times {
        _ if waits => {}
        MOST_TOLD.. => self.is_alone(helper),
        _ => self.hears_of(by, mail.into()),
      }
    }
  }
}

impl MailOfHelpers {
  /// `is_awaited` if the agent does nothing but wait for this helper: then the call with which it waits brings it the question.
  pub fn asks(
    &self,
    helper: u32,
    by: Begun,
    mail: Mail,
    is_awaited: bool,
  ) -> Result<oneshot::Receiver<Answered>, String> {
    let chat = self.chat().upgrade().ok_or("This conversation is closed.")?;
    let (answer, answered) = oneshot::channel();
    chat.change(|state| {
      if state.asking.contains_key(&helper) {
        return Err("You have asked already, and wait for that answer.".to_owned());
      }
      let asks = Asks {
        by: by.clone(),
        mail: mail.clone(),
        told: u32::from(is_awaited),
        answer,
      };
      state.asking.insert(helper, asks);
      match is_awaited {
        true => _ = state.append(What::WokenMeanwhile(vec![mail.into()]).into()),
        false => state.hears_of(by, mail.into()),
      }
      Ok(())
    })?;
    Ok(answered)
  }

  /// `false` if its agent has not heard a question of it.
  pub fn answers(&self, helper: u32, mail: &Mail) -> bool {
    let Some(chat) = self.chat().upgrade() else {
      return false;
    };
    chat.change(|state| {
      if state.asking.get(&helper).is_none_or(|asks| asks.told == 0) {
        return false;
      }
      state.news.take(untold_question_of(helper));
      state.save_queue();
      let asks = state.asking.remove(&helper);
      asks.is_some_and(|asks| asks.answer.send(Answered::Word(mail.clone().into())).is_ok())
    })
  }

  pub fn asks_no_more(&self, helper: u32) {
    if let Some(chat) = self.chat().upgrade() {
      chat.change(|state| state.asks_no_more(helper));
    }
  }
}
