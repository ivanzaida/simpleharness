use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Button, Popup, Row, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::buttons::round_plain;
use super::menu::{Does, WIDTH, panel};
use super::{ALL, photo};
use crate::look::{NOT_NOW, TOUCH, symbol};
use crate::made_up::Photo;
use crate::stubs::Stub;

const SMALL: f32 = 64.0;
const CROSS: f32 = 24.0;

#[derive(Clone)]
pub struct To {
  pub pictures: Signal<Vec<Photo>>,
  pub can_be_sent: bool,
}

impl PartialEq for To {
  fn eq(&self, other: &Self) -> bool {
    self.pictures.id() == other.pictures.id() && self.can_be_sent == other.can_be_sent
  }
}

pub struct Attach {
  is_open: Signal<bool>,
  plus: ElementRef,
}

impl Component for Attach {
  type Props = To;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      is_open: Signal::new(false),
      plus: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let To { pictures, can_be_sent } = ctx.props::<To>().clone();
    let words = Words::of(ctx);
    let opens = self.is_open.clone();
    let plus = round_plain("attach", words.t("talk.attach"), "plus", 22.0, Shade::Text, move || {
      if can_be_sent {
        opens.set(true);
      }
    });
    let plus = plus
      .ref_element(self.plus.clone())
      .opacity(if can_be_sent { 1.0 } else { NOT_NOW });
    let from = [
      ("attach-library", "images", words.t("talk.from.library"), Photo::Printed),
      ("attach-camera", "camera", words.t("talk.from.camera"), Photo::Printed),
      ("attach-file", "folder", words.t("talk.from.file"), Photo::Page),
    ];
    let rows = from.map(|(id, symbol, says, of)| {
      let (is_open, pictures) = (self.is_open.clone(), pictures.clone());
      let row = Does {
        id,
        symbol,
        says: &says,
        note: None,
        shade: Shade::Text,
      };
      row.does(move || {
        Stub::Attach.stands_in();
        is_open.set(false);
        pictures.update(|pictures| pictures.push(of));
      })
    });
    let menu = Popup::new(self.plus.clone(), panel("attach-menu", WIDTH, rows))
      .open_signal(self.is_open.clone())
      .placement(Placement::TopStart)
      .offset(-4.0, -6.0);
    Row::new().child(plus).child(menu)
  }
}

pub fn attached(words: &Words, pictures: &Signal<Vec<Photo>>) -> Option<Element> {
  let all = pictures.get();
  if all.is_empty() {
    return None;
  }
  let each = all.iter().enumerate().map(|(number, of)| {
    let pictures = pictures.clone();
    let cross = Row::new()
      .size(CROSS, CROSS)
      .rounded(Radius::Full)
      .background(Shade::Panel)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(symbol("x").size(14.0).color(Shade::Text));
    // The cross is small, and what takes the touch is not.
    let away = Button::empty()
      .id(format!("picture-away-{number}"))
      .name(words.t("talk.picture"))
      .absolute_position(SMALL - TOUCH + 6.0, -6.0)
      .size(TOUCH, TOUCH)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(cross)
      .on_click(move |_| {
        pictures.update(|pictures| {
          pictures.remove(number);
        });
      });
    let picture = Row::new()
      .size(SMALL, SMALL)
      .rounded(12.0)
      .clip()
      .child(photo(*of, SMALL, SMALL));
    Stack::new()
      .size(SMALL, SMALL)
      .overflow_visible()
      .child(picture)
      .child(away)
  });
  let row = Row::new()
    .key("pictures")
    .width(ALL)
    .padding_top(8.0)
    .padding_horizontal(8.0)
    .spacing(8.0)
    .overflow_visible()
    .with_children(each);
  Some(row.into())
}
