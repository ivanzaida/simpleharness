mod words;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use simpleharness_link::approval::Decision;
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::messages::Ask;
use simpleharness_link::question::Who;
use simpleharness_link::told::Told;
use simpleharness_ui::approval::{self, OnPress, Press, When};
use simpleharness_ui::i18n::Words;

use crate::chat::asking::{asked_by, first};
use crate::desk::Desk;
use crate::known::{Again, OpenChat};
use crate::place::Pane;
use crate::story::{Asked, Key};

#[derive(Clone)]
pub struct ApprovalRowProps {
  pub chat: OpenChat,
  pub asked: Arc<Asked>,
  pub more: usize,
}

impl PartialEq for ApprovalRowProps {
  fn eq(&self, other: &Self) -> bool {
    self.chat == other.chat && self.more == other.more && Arc::ptr_eq(&self.asked, &other.asked)
  }
}

#[derive(Clone, Default)]
struct Answer {
  /// It stays when the runner has taken it: the news that the question is gone can come later.
  press: Option<Press>,
  refused: Option<Told>,
}

fn answer(chat: &OpenChat, question: u64) -> Signal<Answer> {
  chat.own(Key::Entry(question))
}

pub fn is_answered(chat: &OpenChat, question: u64) -> bool {
  answer(chat, question).with_untracked(|answer| answer.press.is_some())
}

pub fn can_be_compared(question: &Question) -> bool {
  matches!(question, Question::Approval(approval) if words::can_be_compared(approval))
}

pub struct ApprovalRow {
  desk: Desk,
  on_press: OnPress,
  on_lost_focus: Arc<dyn Fn(u64) + Send + Sync>,
  of_task: Memo<Option<(Who, String)>>,
}

impl Component for ApprovalRow {
  type Props = ApprovalRowProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<ApprovalRowProps>().chat.clone());
    let on_press = {
      let (desk, chat) = (desk.clone(), chat.clone());
      Arc::new(move |question, press, link: Option<&ElementRef>| pressed(&desk, &chat, question, press, link))
    };
    let of_asker = chat.clone();
    let of_task = {
      let chat = chat.clone();
      ctx.memo(move || {
        let (asked, tasks) = (chat.asked.get(), chat.tasks.get());
        match &first(&asked)?.question {
          Question::Approval(asks) => words::said_of_its_task(asks, &tasks),
          Question::Choices(_)
          | Question::Plan(_)
          | Question::InPage(_)
          | Question::ToRun(_)
          | Question::OfScript(_) => None,
        }
      })
    };
    let on_lost_focus = {
      let places = desk.places.clone();
      Arc::new(move |question| {
        // Of a question that was withdrawn somebody may be about to press a button, and their Enter would send what is written.
        if is_answered(&chat, question) {
          places.to_message_box();
        }
      })
    };
    ctx.on_effect({
      let (desk, chat) = (desk.clone(), of_asker);
      // Until then the row names the folder of the helper as if it were another one.
      move || {
        let helper = first(&chat.asked.get()).and_then(|asked| asked.who.helper);
        let worktree = chat.helpers.with(|helpers| {
          let own = helpers.iter().find(|own| Some(own.number) == helper)?;
          own.worktree
        });
        if let Some(worktree) =
          worktree.filter(|worktree| desk.known.worktree(*worktree).with_untracked(Option::is_none))
        {
          desk.known.looks_at_worktree(worktree, Again::AfterARest);
        }
      }
    });
    Self {
      desk,
      on_press,
      on_lost_focus,
      of_task,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ApprovalRowProps { chat, asked, more } = ctx.props::<ApprovalRowProps>().clone();
    let Question::Approval(asks) = &asked.question else {
      return Element::from(Column::new());
    };
    let Answer { press, refused } = answer(&chat, asked.number).get();
    let has_pane = words::can_be_compared(asks);
    let shown = has_pane.then(|| self.desk.side.shown().get()).flatten();
    let shown = shown.filter(|shown| shown.question == asked.number);
    let pane = Pane::Proposed { question: asked.number };
    let can_be_allowed = match &shown {
      Some(shown) if shown.cut => When::NotYet,
      Some(_) => When::Now,
      None if !has_pane => When::Now,
      None if self.desk.side.shows(&pane) => When::NotYet,
      None => When::OnceSeenAgain,
    };
    let folder = chat.folder_of(&self.desk.known, asked.who.helper);
    let words = Words::of(ctx);
    // The question can come before the command that it is about.
    let of_task = self.of_task.get();
    let said = words::Said::of(asks, &asked.who, of_task.as_ref());
    let row = approval::Approval {
      id: "approval".into(),
      number: asked.number,
      agent: asked.who.agent.clone(),
      asked_by: asked_by(&words, &chat, &asked.who),
      more,
      wants: words::wants(&words, asks, &said, folder.as_deref(), shown.as_ref(), &self.desk.clock).into(),
      offers: words::offers(&words, asks).into(),
      can_be_allowed,
      can_be_answered: !self.desk.known.is_away(),
      answering: press,
      refused: refused.map(|told| words.told(&told).to_string()),
      on_press: self.on_press.clone(),
      on_lost_focus: self.on_lost_focus.clone(),
    };
    row.into()
  }
}

fn pressed(desk: &Desk, chat: &OpenChat, question: u64, press: Press, link: Option<&ElementRef>) {
  let decision = match press {
    Press::Link { .. } => {
      let pane = Pane::Proposed { question };
      return match link {
        Some(link) => desk.side.lead_into(pane, link),
        None => desk.side.open(pane),
      };
    }
    Press::Allow => Decision::Allow { offer: None },
    Press::Offer(at) => Decision::Allow { offer: Some(at) },
    Press::Deny => Decision::Deny { why: None },
  };
  let Some(number) = chat.number.get_untracked() else {
    return;
  };
  let answer = answer(chat, question);
  if answer.with_untracked(|answer| answer.press.is_some()) {
    return;
  }
  answer.set(Answer {
    press: Some(press),
    refused: None,
  });
  let ask = Ask::Answer {
    chat: number,
    question,
    reply: Reply::Decision(decision),
  };
  let known = desk.known.clone();
  desk.spawn(async move {
    if let Err(refusal) = known.ask(ask).await {
      answer.set(Answer {
        press: None,
        refused: Some(refusal.told),
      });
    }
  });
}
