use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::{Element, FocusGroup};
use simpleharness_link::visible::written_out;

use super::{FIRST, OnPress, Press};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::{card, card_heading, folding, row};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldFile {
  pub id: u64,
  /// With its folder where another one has the same name.
  pub name: Arc<str>,
  pub holder: Arc<str>,
}

#[derive(Clone)]
pub struct HeldFiles {
  pub files: Arc<[HeldFile]>,
  pub is_open: Signal<bool>,
  pub on_press: OnPress,
}

impl PartialEq for HeldFiles {
  fn eq(&self, other: &Self) -> bool {
    self.files == other.files && self.is_open.id() == other.is_open.id() && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<HeldFiles> for Element {
  fn from(card: HeldFiles) -> Self {
    Element::component_keyed::<HeldCard>("held", card)
  }
}

struct HeldCard;

impl Component for HeldCard {
  type Props = HeldFiles;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let HeldFiles {
      files,
      is_open,
      on_press,
    } = ctx.props::<HeldFiles>().clone();
    let presses = Keys::of(ctx).presses().clone();
    let rows = files.iter().map(|file| {
      let (key, number) = (format!("held-{}", file.id), file.id);
      let (element, on_press) = (ElementRef::new(), on_press.clone());
      let at = element.clone();
      let opens = presses.once(&key, move || on_press(Press::Held(number), &at));
      row(&written_out(&file.name))
        .symbol("lock")
        .detail(written_out(&file.holder))
        .id(key.as_str())
        .key(key.as_str())
        .ref_element(element)
        .opens()
        .on_click(opens)
        .into()
    });
    let rows = rows.collect();
    let heading = card_heading(&Words::of(ctx).t("details.held_files"));
    let rows = folding(ctx, "more-held", &is_open, FIRST, rows);
    card().child(heading).child(rows.focus_group(FocusGroup::vertical()))
  }
}
