use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Button, Column, Popup, Row, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Shade};

use super::buttons::round_plain;
use super::menu::{Does, WIDTH, panel};
use super::{ALL, photo};
use crate::around::Around;
use crate::live::{Draft, Shot};
use crate::look::{NOT_NOW, Size, TOUCH, symbol, wrapped};
use crate::system::From;

const SMALL: f32 = 64.0;
const CROSS: f32 = 24.0;
/// The computer takes no more in one message.
const MOST: usize = 20;

#[derive(Clone)]
pub struct To {
  pub around: Around,
  pub draft: Draft,
  pub can_be_sent: bool,
}

impl PartialEq for To {
  fn eq(&self, other: &Self) -> bool {
    self.draft.pictures.id() == other.draft.pictures.id() && self.can_be_sent == other.can_be_sent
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
    let To {
      around,
      draft,
      can_be_sent,
    } = ctx.props::<To>().clone();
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
      ("attach-library", "images", words.t("talk.from.library"), From::Library),
      ("attach-camera", "camera", words.t("talk.from.camera"), From::Camera),
      ("attach-file", "folder", words.t("talk.from.file"), From::File),
    ];
    let window = ctx.window();
    let rows = from.map(|(id, symbol, says, from)| {
      let (is_open, draft, around, window) = (self.is_open.clone(), draft.clone(), around.clone(), window.clone());
      let row = Does {
        id,
        symbol,
        says: &says,
        note: None,
        shade: Shade::Text,
      };
      row.does(move || {
        is_open.set(false);
        set(&draft.has_unread, false);
        let (chosen, draft) = (around.system.pictures(&window, from), draft.clone());
        around.spawn(async move { takes(&draft, chosen.await) });
      })
    });
    let menu = Popup::new(self.plus.clone(), panel("attach-menu", WIDTH, rows))
      .open_signal(self.is_open.clone())
      .placement(Placement::TopStart)
      .offset(-4.0, -6.0);
    Row::new().child(plus).child(menu)
  }
}

fn takes(draft: &Draft, chosen: Result<Vec<simpleharness_link::turn::Image>, ()>) {
  let chosen = chosen.unwrap_or_else(|()| {
    set(&draft.has_unread, true);
    Vec::new()
  });
  let shots: Vec<Shot> = chosen
    .into_iter()
    .filter_map(|image| {
      let shot = Shot::of(image);
      if shot.is_none() {
        set(&draft.has_unread, true);
      }
      shot
    })
    .collect();
  if !shots.is_empty() {
    draft.pictures.update(|pictures| {
      pictures.extend(shots);
      pictures.truncate(MOST);
    });
  }
}

pub fn attached(words: &Words, draft: &Draft) -> Option<Element> {
  let all = draft.pictures.get();
  let unread = draft.has_unread.get().then(|| {
    wrapped(&words.t("talk.picture_unread"), Size::Footnote, Shade::Attention)
      .id("picture-unread")
      .width(ALL)
  });
  if all.is_empty() && unread.is_none() {
    return None;
  }
  let each = all.iter().enumerate().map(|(number, of)| {
    let pictures = draft.pictures.clone();
    let cross = Row::new()
      .size(CROSS, CROSS)
      .rounded(Radius::Full)
      .background(Shade::Panel)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(symbol("x").size(14.0).color(Shade::Text));
    let away = of.clone();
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
          if let Some(at) = pictures.iter().position(|shot| *shot == away) {
            pictures.remove(at);
          }
        });
      });
    let picture = Row::new()
      .size(SMALL, SMALL)
      .rounded(12.0)
      .clip()
      .child(photo(of, SMALL, SMALL));
    Stack::new()
      .size(SMALL, SMALL)
      .overflow_visible()
      .child(picture)
      .child(away)
  });
  let row = Row::new()
    .width(ALL)
    .wrap()
    .spacing(8.0)
    .overflow_visible()
    .with_children(each);
  let both = Column::new()
    .key("pictures")
    .width(ALL)
    .padding_top(8.0)
    .padding_horizontal(8.0)
    .spacing(8.0)
    .overflow_visible()
    .child(row)
    .with_children(unread);
  Some(both.into())
}
