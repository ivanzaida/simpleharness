use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::chat::{Begun, Goes, Waiting};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::waiting::{self as drawn, Message, OnPress, Press};

use crate::chat::message_box::changing::{changes, removes, sends_now};
use crate::desk::Desk;
use crate::known::OpenChat;

const ID: &str = "waiting";

#[derive(Clone, PartialEq)]
pub struct WaitingRowsProps {
  pub chat: OpenChat,
}

pub struct WaitingRows {
  on_press: OnPress,
}

impl Component for WaitingRows {
  type Props = WaitingRowsProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<WaitingRowsProps>().chat.clone());
    let on_press = Arc::new(move |number, press| match press {
      Press::Change => changes(&desk, &chat, number),
      Press::Remove => removes(&desk, &chat, number),
      Press::SendNow => sends_now(&desk, &chat, number),
    });
    Self { on_press }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (chat, words) = (ctx.props::<WaitingRowsProps>().chat.clone(), Words::of(ctx));
    let (waiting, works) = (chat.waiting.get(), chat.answers.get());
    let asked_back = chat.asked_back.get();
    let messages = waiting.iter().map(|waiting| {
      let message = message(&words, waiting, works.as_deref());
      match asked_back.contains(&waiting.number) {
        true => asked(message),
        false => message,
      }
    });
    drawn::Waiting {
      id: ID.into(),
      messages: messages.collect(),
      on_press: self.on_press.clone(),
    }
  }
}

fn asked(message: Message) -> Message {
  let agent = message.agent.clone();
  Message {
    goes: drawn::Goes::Asked { agent },
    can_go_now: false,
    ..message
  }
}

fn message(words: &Words, waiting: &Waiting, works: Option<&Begun>) -> Message {
  // It is for the agent at work, and yet behind one for another.
  let is_behind = || works == Some(&waiting.by);
  let (goes, can_go_now) = match &waiting.goes {
    Goes::Now => (drawn::Goes::Now, false),
    Goes::AfterStep => (drawn::Goes::AfterStep, false),
    Goes::AfterTurn(agent) => (drawn::Goes::AfterTurn { agent: agent.clone() }, is_behind()),
    Goes::NotSent(refusal) => {
      let why = refusal.as_ref().map(|refusal| words.told(&refusal.told));
      (drawn::Goes::NotSent { why }, true)
    }
  };
  Message {
    number: waiting.number,
    agent: waiting.by.agent.clone(),
    words: waiting.words.clone(),
    pictures: waiting.pictures.len(),
    goes,
    can_go_now,
  }
}
