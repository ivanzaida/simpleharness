use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::look::{Size, wrapped};
use crate::made_up::Did;
use crate::parts::ALL;
use crate::parts::code::{change_card, command_card};
use crate::parts::sheet::{Inside, most, sheet};

/// The command and what the sheet has around its output.
const AROUND: f32 = 360.0;

/// The step whose sheet is open.
#[derive(Clone)]
pub struct Looked {
  is_open: Signal<bool>,
  did: Signal<Option<Did>>,
}

impl PartialEq for Looked {
  fn eq(&self, other: &Self) -> bool {
    self.did.id() == other.did.id()
  }
}

impl Default for Looked {
  fn default() -> Self {
    Self {
      is_open: Signal::new(false),
      did: Signal::new(None),
    }
  }
}

impl Looked {
  pub fn at(&self, did: &Did) {
    self.did.set(Some(did.clone()));
    self.is_open.set(true);
  }
}

pub struct StepSheet;

impl Component for StepSheet {
  type Props = Looked;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Looked { is_open, did } = ctx.props::<Looked>().clone();
    sheet(ctx, is_open, false, move |ctx| {
      let words = Words::of(ctx);
      let did = did.get();
      let (title, card) = match &did {
        Some(Did {
          change: Some(change), ..
        }) => (words.t("sheets.step_change"), change_card(change)),
        Some(did) => {
          let output = did.output.as_deref().unwrap_or_default();
          let output = (output, most(ctx, AROUND));
          (words.t("sheets.step_command"), command_card(&did.what, Some(output)))
        }
        None => (words.t("sheets.step_command"), Element::new()),
      };
      let ended = did.map(|did| did.ended).filter(|ended| !ended.is_empty());
      let ended = ended.map(|ended| wrapped(&ended, Size::Subhead, Shade::Soft).width(ALL));
      Inside {
        title,
        back: None,
        parts: vec![card],
        last: Row::new().width(ALL).with_children(ended).into(),
      }
    })
  }
}
