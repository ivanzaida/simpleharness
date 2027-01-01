use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::messages::Ask;
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::proposed_plan::{Press, ProposedPlan};

use crate::chat::asking::{is_asked, stays_for_the_next, stays_no_more};
use crate::chat::picture::replies;
use crate::chat::transcript::{OnPress, leads_there};
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::{Asked, Key};

#[derive(Clone)]
pub struct PlanCardProps {
  pub chat: OpenChat,
  pub asked: Arc<Asked>,
  pub waiting_behind: usize,
}

impl PartialEq for PlanCardProps {
  fn eq(&self, other: &Self) -> bool {
    self.chat == other.chat && self.waiting_behind == other.waiting_behind && Arc::ptr_eq(&self.asked, &other.asked)
  }
}

#[derive(Clone, Default)]
struct Answer {
  /// It stays when the runner has taken it: the news that the question is gone can come later.
  press: Option<Press>,
  refused: Option<Told>,
}

struct Different(Signal<String>);

impl Default for Different {
  fn default() -> Self {
    Self(Signal::new(String::new()))
  }
}

pub struct PlanCard {
  desk: Desk,
  asks_before_edits: Memo<bool>,
  asked_before_edits: Mutex<Option<bool>>,
  answer: Signal<Answer>,
  different: Signal<String>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  on_link: OnPress,
  on_lost_focus: Arc<dyn Fn() + Send + Sync>,
}

impl Component for PlanCard {
  type Props = PlanCardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let PlanCardProps { chat, asked, .. } = ctx.props::<PlanCardProps>().clone();
    let key = Key::Entry(asked.number);
    let answer = chat.own::<Answer>(key);
    let different = chat
      .own::<Different>(key)
      .with_untracked(|different| different.0.clone());
    let asks_before_edits = {
      let chat = chat.clone();
      ctx.memo(move || chat.mode() == Mode::Read)
    };
    let on_link = leads_there(desk.clone(), chat.clone(), None);
    ctx.provide(replies(desk.clone(), chat.clone(), None, asked.number, on_link.clone()));
    let on_press = {
      let (desk, answer) = (desk.clone(), answer.clone());
      Arc::new(move |press| pressed(&desk, &chat, asked.number, &answer, press))
    };
    let on_lost_focus = {
      let (places, answer) = (desk.places.clone(), answer.clone());
      Arc::new(move || {
        // Into one that was withdrawn somebody may be writing, and their Enter would send what is in the message box.
        if answer.with_untracked(|answer| answer.press.is_some()) {
          places.to_message_box();
        }
      })
    };
    Self {
      on_link,
      desk,
      asked_before_edits: Mutex::default(),
      asks_before_edits,
      answer,
      different,
      on_press,
      on_lost_focus,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PlanCardProps {
      asked, waiting_behind, ..
    } = ctx.props::<PlanCardProps>().clone();
    let Question::Plan(plan) = &asked.question else {
      return Element::from(Column::new());
    };
    let Answer { press, refused } = self.answer.get();
    let words = Words::of(ctx);
    let (now, mut before) = (
      self.asks_before_edits.get(),
      self.asked_before_edits.lock().unwrap_or_else(PoisonError::into_inner),
    );
    // The answer can change the mode, and the card would lose a button while it is still there.
    let asks_before_edits = before.filter(|_| press.is_some()).unwrap_or(now);
    *before = Some(asks_before_edits);
    let card = ProposedPlan {
      id: "proposed-plan".into(),
      agent: asked.who.agent.clone(),
      title: plan.title.clone(),
      plan: plan.plan.as_str().into(),
      waiting_behind,
      can_allow_edits: asks_before_edits,
      different: self.different.clone(),
      can_be_answered: !self.desk.known.is_away(),
      answering: press,
      refused: refused.map(|told| words.told(&told).to_string()),
      on_press: self.on_press.clone(),
      on_link: self.on_link.clone(),
      on_lost_focus: self.on_lost_focus.clone(),
    };
    card.into()
  }
}

fn pressed(desk: &Desk, open: &OpenChat, question: u64, answer: &Signal<Answer>, press: Press) {
  if answer.with_untracked(|answer| answer.press.is_some()) || !is_asked(open, question) {
    return;
  }
  let Some(chat) = open.number.get_untracked() else {
    return;
  };
  let reply = match &press {
    Press::Answer(reply) => Reply::Plan(reply.clone()),
    Press::Close => Reply::Dropped,
  };
  answer.set(Answer {
    press: Some(press),
    refused: None,
  });
  stays_for_the_next(desk, open, question);
  let (known, answer, open) = (desk.known.clone(), answer.clone(), open.clone());
  desk.spawn(async move {
    if let Err(refusal) = known.ask(Ask::Answer { chat, question, reply }).await {
      stays_no_more(&open);
      answer.set(Answer {
        press: None,
        refused: Some(refusal.told),
      });
    }
  });
}
