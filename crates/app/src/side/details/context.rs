use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::details::{Context, Held};

use super::{CardProps, Kept, card_if_any};
use crate::desk::Desk;
use crate::known::{Known, OpenChat, Said};

pub struct ContextOfChat {
  desk: Desk,
  is_open: Signal<bool>,
}

impl Component for ContextOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let kept = Kept::with(&ctx.props::<CardProps>().chat);
    Self {
      desk,
      is_open: kept.shows_all_agents,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<CardProps>().chat.clone();
    card_if_any(self.card(&chat))
  }
}

impl ContextOfChat {
  fn card(&self, chat: &OpenChat) -> Option<Context> {
    let known = &self.desk.known;
    let held = held(known, chat)?;
    let of_chosen = held.of_chosen()?;
    let mut agents = held.agents;
    // The one that worked last comes first in `held`, and the rows would change places while they are read.
    let listed = known.agents();
    agents.sort_by_key(|held| {
      let place = listed.iter().position(|agent| agent.kind.name() == held.agent);
      place.unwrap_or(listed.len())
    });
    Some(Context {
      chosen_agent_holds: of_chosen.holds,
      chosen_agent_fits: of_chosen.fits,
      agents: agents.into(),
      is_open: self.is_open.clone(),
    })
  }
}

pub struct OfChosen {
  pub holds: u64,
  pub fits: u64,
}

pub fn of_chosen(known: &Known, chat: &OpenChat) -> Option<OfChosen> {
  held(known, chat)?.of_chosen()
}

struct AllHeld {
  chosen: String,
  agents: Vec<Held>,
}

impl AllHeld {
  fn of_chosen(&self) -> Option<OfChosen> {
    let own = self.agents.iter().find(|held| held.agent == self.chosen)?;
    Some(OfChosen {
      holds: own.holds,
      fits: own.fits?,
    })
  }
}

fn held(known: &Known, chat: &OpenChat) -> Option<AllHeld> {
  let with = chat.goes_with()?;
  let settings = known.settings().get();
  let account = settings.account(&with.account)?;
  let chosen = account.agent.name();
  let model = with.model.as_deref().or(account.model.as_deref());
  let held = chat.context.get();
  let held = held.iter().map(|held| {
    let last = || {
      held
        .fits
        .or_else(|| listed(known, &held.by.account, held.by.model.as_deref()))
    };
    let fits = if held.by.agent == chosen && held.by.model.as_deref() != model {
      // What the agent has said is about the model that it had.
      listed(known, &account.id, model).or_else(last)
    } else {
      last()
    };
    Held {
      agent: held.by.agent.clone(),
      holds: held.holds,
      fits: fits.filter(|fits| *fits > 0),
    }
  });
  Some(AllHeld {
    agents: held.collect(),
    chosen: chosen.to_owned(),
  })
}

fn listed(known: &Known, account: &str, model: Option<&str>) -> Option<u64> {
  known.settings().get().account(account)?;
  let Said::Is(models) = known.models(account).get() else {
    return None;
  };
  let model = match model {
    Some(id) => models.iter().find(|model| model.id == id),
    // The first one is the default.
    None => models.first(),
  };
  model?.context_window
}
