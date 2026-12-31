use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Stack};
use lurq::core::ElementRect;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::chat::Opened;
use crate::live::{Shown, works};
use crate::look::MARGIN;
use crate::parts::ALL;
use crate::parts::menu::{Does, WIDTH, panel};
use crate::parts::talk::{Message, said_by};

const APART: f32 = 12.0;
const HIGHEST: f32 = 116.0;

/// The message under a finger that rested on it, and where it stands.
#[derive(Clone, PartialEq)]
pub struct Held {
  pub message: Message,
  pub at: ElementRect,
}

pub struct HeldMessage;

impl Component for HeldMessage {
  type Props = Opened;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opened { here, held, .. } = ctx.props::<Opened>().clone();
    let Some(Held { message, at }) = held.get() else {
      return Element::new();
    };
    let words = Words::of(ctx);
    let window = ctx.window();
    let (copied, closes) = (message.text.clone(), held.clone());
    let copy = Does {
      id: "held-copy",
      symbol: "copy",
      says: &words.t("talk.copy"),
      note: None,
      shade: Shade::Text,
    };
    let copy = copy.does(move || {
      window.copy_to_clipboard(&*copied);
      closes.set(None);
    });
    let is_at_work = works(here.live.now());
    let stop_first = words.t("talk.stop_first");
    let change = message.changes.map(|number| {
      let row = Does {
        id: "held-change",
        symbol: "pencil",
        says: &words.t("talk.change"),
        note: is_at_work.then_some(&*stop_first),
        shade: Shade::Text,
      };
      if is_at_work {
        return row.cannot();
      }
      let (here, closes, of) = (here.clone(), held.clone(), message.clone());
      row.does(move || {
        closes.set(None);
        let pictures = of.pictures.iter().filter_map(|picture| {
          let shown = here.picture(picture).get_untracked();
          match shown {
            Shown::There(shot) => Some(shot),
            Shown::Loading | Shown::Gone => None,
          }
        });
        here.begins_to_change_what_was_read(number, &of.text, pictures.collect());
      })
    });
    let name: Arc<str> = words.t("talk.menu.close");
    let closes = held.clone();
    let scrim = Button::empty()
      .id("held-beside")
      .name(name)
      .size(ALL, ALL)
      .background(Shade::Scrim)
      .on_click(move |_| closes.set(None));
    let (left, window) = match message.is_own {
      true => (at.x + at.width - WIDTH, ctx.window()),
      false => (MARGIN, ctx.window()),
    };
    let lowest = window.logical_height() - window.safe_area.bottom - HIGHEST - APART;
    let below = (at.y + at.height + APART).min(lowest);
    let said = Column::new()
      .absolute_position(at.x, at.y)
      .width(at.width)
      .child(said_by(ctx, &message));
    let menu = Column::new()
      .absolute_position(left, below)
      .overflow_visible()
      .child(panel("held-menu", WIDTH, [copy].into_iter().chain(change)));
    Stack::new().size(ALL, ALL).child(scrim).child(said).child(menu).into()
  }
}
