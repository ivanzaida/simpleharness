use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::chat::{Begun, Goes, Now, Waiting};
use simpleharness_link::later::Planned;
use simpleharness_link::mail::Party;
use simpleharness_link::messages::Ask;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::waiting::{self as drawn, Message, Missed, OnPress, Press, Sender};

use crate::chat::making::is_made_a_worktree;
use crate::chat::message_box::changing::{changes, removes, sends_now};
use crate::chat::transcript::{self, leads_there};
use crate::desk::Desk;
use crate::known::{Known, OpenChat};
use crate::story::Queued;

const ID: &str = "waiting";

/// Untold messages are counted apart from those that wait, and one row must not be taken for another.
const OF_MAIL: u64 = 1 << 63;

#[derive(Clone, PartialEq)]
pub struct WaitingRowsProps {
  pub chat: OpenChat,
}

pub struct WaitingRows {
  desk: Desk,
  on_press: OnPress,
  on_link: transcript::OnPress,
  can_send_planned: Memo<bool>,
  makes_worktree: Memo<bool>,
}

impl Component for WaitingRows {
  type Props = WaitingRowsProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<WaitingRowsProps>().chat.clone());
    let can_send_planned = {
      let (known, listed) = (desk.known.clone(), chat.listed.clone());
      ctx.memo(move || {
        let (is_away, listed) = (known.is_away(), listed.get());
        !is_away && listed.is_some_and(|listed| listed.chat.now == Now::Idle)
      })
    };
    let makes_worktree = {
      let chat = chat.clone();
      ctx.memo(move || is_made_a_worktree(&chat))
    };
    let on_link = leads_there(desk.clone(), chat.clone(), None);
    let on_press = on_waiting(desk.clone(), chat);
    Self {
      desk,
      on_press,
      on_link,
      can_send_planned,
      makes_worktree,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (chat, words) = (ctx.props::<WaitingRowsProps>().chat.clone(), Words::of(ctx));
    let (waiting, works) = (chat.waiting.get(), chat.answers.get());
    let (asked_back, makes_worktree) = (chat.asked_back.get(), self.makes_worktree.get());
    let takes_messages = chat.takes_messages.get();
    let waiting = waiting.iter().filter(|row| row.goes != Goes::Unread).map(|waiting| {
      let message = message(
        &words,
        &chat,
        waiting,
        works.as_deref().filter(|_| takes_messages),
        makes_worktree,
      );
      match asked_back.contains(&waiting.number) {
        true => asked(message),
        false => message,
      }
    });
    // A runner that has begun anew tells of one that this window holds until it hears that.
    let (planned, held) = (chat.planned.get(), chat.planned_in_box());
    let planned = planned.iter().filter(|planned| !held.contains(&planned.number));
    let can_go_now = self.can_send_planned.get();
    let planned = planned.map(|planned| at_its_time(planned, can_go_now));
    let works = chat.listed.get().is_some_and(|listed| listed.chat.now != Now::Idle);
    let (mail, known) = (chat.mail.get(), &self.desk.known);
    let mail = mail
      .iter()
      .filter_map(|queued| from_another(known, &chat, queued, works));
    drawn::Waiting {
      id: ID.into(),
      messages: mail.chain(waiting).chain(planned).collect(),
      on_press: self.on_press.clone(),
      on_link: self.on_link.clone(),
    }
  }
}

pub fn on_waiting(desk: Desk, chat: OpenChat) -> OnPress {
  Arc::new(move |number, press| match press {
    _ if number & OF_MAIL != 0 => removes_mail(&desk, &chat, number & !OF_MAIL),
    Press::Change => changes(&desk, &chat, number),
    Press::Remove => removes(&desk, &chat, number),
    Press::SendNow => sends_now(&desk, &chat, number),
  })
}

fn removes_mail(desk: &Desk, open: &OpenChat, untold: u64) {
  let Some(chat) = open.number.get_untracked() else {
    return;
  };
  let (known, open) = (desk.known.clone(), open.clone());
  desk.places.to_message_box();
  desk.spawn(async move {
    if let Err(refusal) = known.ask(Ask::RemoveMail { chat, untold }).await {
      open.refused.set(Some(refusal.into()));
    }
  });
}

fn from_another(known: &Known, chat: &OpenChat, queued: &Queued, works: bool) -> Option<Message> {
  let (agent, from) = match &queued.mail.from {
    Party::Chat { chat, title } => {
      let title = known.title_of(*chat).unwrap_or_else(|| title.clone());
      (String::new(), Sender::Chat(title.into()))
    }
    Party::Helper { helper, name } => {
      let agent = agent_of(chat, *helper).unwrap_or_default();
      (agent, Sender::Helper(name.as_str().into()))
    }
    Party::Agent(_) => return None,
  };
  Some(Message {
    number: queued.number | OF_MAIL,
    agent,
    from: Some(from),
    words: queued.mail.text.clone(),
    pictures: 0,
    goes: if works {
      drawn::Goes::AfterStep
    } else {
      drawn::Goes::Now
    },
    can_go_now: false,
  })
}

pub fn agent_of(chat: &OpenChat, helper: u32) -> Option<String> {
  chat.who_helps.with(|who| {
    let own = who.iter().find(|own| own.number == helper)?;
    Some(own.by.agent.clone())
  })
}

fn at_its_time(planned: &Planned, can_go_now: bool) -> Message {
  Message {
    number: planned.number,
    agent: planned.by.agent.clone(),
    words: planned.words.clone(),
    from: None,
    pictures: planned.pictures.len(),
    goes: drawn::Goes::Planned {
      times: planned.times.clone(),
    },
    can_go_now,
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

fn message(words: &Words, chat: &OpenChat, waiting: &Waiting, works: Option<&Begun>, makes_worktree: bool) -> Message {
  let is_for_the_agent_at_work = || works == Some(&waiting.by);
  let (goes, can_go_now) = match &waiting.goes {
    Goes::Now if makes_worktree => (drawn::Goes::OnceItHasAWorktree, false),
    Goes::Now => (drawn::Goes::Now, false),
    Goes::Unread => unreachable!("unread messages stand in the transcript"),
    Goes::AfterStep => (drawn::Goes::AfterStep, false),
    Goes::AfterTurn(agent) => (
      drawn::Goes::AfterTurn { agent: agent.clone() },
      is_for_the_agent_at_work() && waiting.command.is_none() && waiting.script.is_none() && waiting.was_for.is_none(),
    ),
    Goes::NotSent(refusal) => {
      let why = refusal.as_ref().map(|refusal| words.told(&refusal.told));
      let goes = match waiting.was_for {
        Some(was_for) => {
          let was_off = waiting.is_missed.then_some(Missed::ComputerWasOff);
          let why = why.map(Missed::Said).or(was_off);
          drawn::Goes::Missed { was_for, why }
        }
        None => drawn::Goes::NotSent { why },
      };
      (goes, true)
    }
  };
  Message {
    number: waiting.number,
    agent: waiting.by.agent.clone(),
    words: match &waiting.script {
      Some(script) => {
        let name = super::asking::script_name(words, chat, script);
        words
          .t_args(
            "scripts.queued",
            [("name", name.as_ref()), ("text", waiting.words.as_str())],
          )
          .to_string()
      }
      None => waiting.words.clone(),
    },
    from: None,
    pictures: waiting.pictures.len(),
    goes,
    can_go_now,
  }
}
