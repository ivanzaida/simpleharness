use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::details;
use simpleharness_ui::signals::set;
use simpleharness_ui::usage::Allowance;

use super::{CardProps, Kept, card_if_any};
use crate::desk::Desk;
use crate::known::{Known, OpenChat, Room, allowances};

pub struct UsageOfChat {
  says: Signal<Option<Says>>,
  is_open: Signal<bool>,
}

#[derive(Clone, PartialEq)]
struct Says {
  agent: String,
  counts: Allowance,
  goes_beyond_the_plan: bool,
  all: Arc<[Allowance]>,
}

impl Component for UsageOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let known = Desk::of(ctx).known.clone();
    let chat = ctx.props::<CardProps>().chat.clone();
    let kept = Kept::with(&chat);
    let says = ctx.signal(None);
    // No memo: which limits count changes with the account, and a memo follows only what its first run has read.
    ctx.on_effect({
      let says = says.clone();
      move || set(&says, of_chosen(&known, &chat))
    });
    Self {
      says,
      is_open: kept.shows_usage,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let on_press = ctx.props::<CardProps>().on_press.clone();
    card_if_any(self.says.get().map(|says| details::Usage {
      agent: says.agent,
      heading: says.counts,
      goes_beyond_the_plan: says.goes_beyond_the_plan,
      allowances: says.all,
      is_open: self.is_open.clone(),
      on_press,
    }))
  }
}

fn of_chosen(known: &Known, chat: &OpenChat) -> Option<Says> {
  let with = chat.goes_with()?;
  let settings = known.settings().get();
  let account = settings.account(&with.account)?;
  let room = known.room(&account.id, known.model_of(&with).as_deref())?;
  let said = known.usage_of(&account.id)?.said?;
  Some(Says {
    agent: account.agent.name().to_owned(),
    goes_beyond_the_plan: matches!(room, Room::BeyondThePlan(_)),
    counts: room.counts()?,
    all: allowances(&said.quota),
  })
}
