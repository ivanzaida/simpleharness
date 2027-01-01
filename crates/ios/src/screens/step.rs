use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::phone::{Ask, Did, Does, Inside as Rest, Reply};
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::live::Here;
use crate::look::{Size, symbol, wrapped};
use crate::parts::ALL;
use crate::parts::card::Card;
use crate::parts::code::{change_card, command_card};
use crate::parts::sheet::{Inside, most, sheet};
use crate::says;

/// The command and what the sheet has around its output.
const AROUND: f32 = 360.0;

/// The step whose sheet is open.
#[derive(Clone)]
pub struct Looked {
  here: Here,
  is_open: Signal<bool>,
  did: Signal<Option<Did>>,
  inside: Signal<Loaded>,
}

#[derive(Clone, PartialEq)]
enum Loaded {
  Loading,
  There(Rest),
  Refused(Told),
}

impl PartialEq for Looked {
  fn eq(&self, other: &Self) -> bool {
    self.did.id() == other.did.id()
  }
}

impl Looked {
  pub fn of(here: &Here) -> Self {
    Self {
      here: here.clone(),
      is_open: Signal::new(false),
      did: Signal::new(None),
      inside: Signal::new(Loaded::Loading),
    }
  }

  pub fn is_open(&self) -> bool {
    self.is_open.get_untracked()
  }

  pub fn at(&self, did: &Did) {
    self.did.set(Some(did.clone()));
    self.inside.set(Loaded::Loading);
    self.is_open.set(true);
    let (own, step) = (self.clone(), did.id.clone());
    self.here.phone.around().spawn(async move {
      let ask = Ask::Step {
        chat: own.here.live.id,
        step: step.clone(),
      };
      let asked = own.here.computer.ask(ask).await;
      let is_another = own
        .did
        .with_untracked(|did| did.as_ref().is_none_or(|did| did.id != step));
      if is_another {
        return;
      }
      own.inside.set(match asked {
        Ok(Reply::Step(inside)) => Loaded::There(inside),
        Ok(_) => Loaded::There(Rest::default()),
        Err(why) => Loaded::Refused(why),
      });
    });
  }
}

pub struct StepSheet;

impl Component for StepSheet {
  type Props = Looked;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Looked {
      is_open, did, inside, ..
    } = ctx.props::<Looked>().clone();
    sheet(ctx, is_open, false, move |ctx| {
      let words = Words::of(ctx);
      let Some(did) = did.get() else {
        return Inside {
          title: words.t("sheets.step_command"),
          back: None,
          parts: Vec::new(),
          last: Element::new(),
        };
      };
      let is_command = did.does == Does::Run;
      let parts = match inside.get() {
        Loaded::Loading => vec![loads()],
        Loaded::There(inside) => {
          let command = is_command.then(|| {
            let output = inside.output.as_deref().unwrap_or_default();
            command_card(&did.what, Some((output, most(ctx, AROUND))))
          });
          let changes = inside.changes.iter().map(|change| change_card(&words, change));
          command.into_iter().chain(changes).collect()
        }
        Loaded::Refused(why) => {
          let card = Card {
            id: "step-refused",
            says: &words.told(&why),
            shade: Shade::Attention,
            is_in_a_sheet: true,
          };
          vec![card.only_says()]
        }
      };
      let parts = match is_command {
        true => parts,
        false => vec![scrolls(ctx, parts)],
      };
      let ended = says::result(&words, &did);
      let ended = ended.map(|ended| wrapped(&ended, Size::Subhead, Shade::Soft).width(ALL));
      Inside {
        title: words.t(if is_command {
          "sheets.step_command"
        } else {
          "sheets.step_change"
        }),
        back: None,
        parts,
        last: Row::new().width(ALL).with_children(ended).into(),
      }
    })
  }
}

fn scrolls(ctx: &Ctx, parts: Vec<Element>) -> Element {
  const HEAD: f32 = 180.0;
  let parts = Column::new().width(ALL).spacing(12.0).with_children(parts);
  ScrollVertical::new(parts)
    .id("step-middle")
    .width(ALL)
    .max_height(most(ctx, HEAD))
    .into()
}

/// While something is on its way from the computer.
pub fn loads() -> Element {
  let turns = symbol("loader-circle").size(20.0).color(Shade::Soft).spin(true);
  Row::new()
    .id("loads")
    .width(ALL)
    .padding_vertical(24.0)
    .justify(Justify::Center)
    .child(turns)
    .into()
}
