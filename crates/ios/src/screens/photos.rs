use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Pager, Row, Stack, ZoomScroll, ZoomScrollProps};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::chat::Picture;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::live::{Here, Shown};
use crate::look::{MARGIN, NOT_NOW, Size, line, symbol};
use crate::parts::buttons::round_glass;
use crate::parts::{ALL, photo};

/// The pictures of a message, and which of them is looked at.
#[derive(Clone)]
pub struct Seen {
  here: Here,
  all: Signal<Option<Arc<[Picture]>>>,
  at: Signal<usize>,
}

impl PartialEq for Seen {
  fn eq(&self, other: &Self) -> bool {
    self.all.id() == other.all.id()
  }
}

impl Seen {
  pub fn of(here: &Here) -> Self {
    Self {
      here: here.clone(),
      all: Signal::new(None),
      at: Signal::new(0),
    }
  }

  pub fn shows(&self, all: Arc<[Picture]>, at: usize) {
    self.at.set(at);
    self.all.set(Some(all));
  }
}

pub struct Photos;

impl Component for Photos {
  type Props = Seen;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let seen = ctx.props::<Seen>().clone();
    let Some(all) = seen.all.get() else {
      return Element::new();
    };
    let words = Words::of(ctx);
    let top = ctx.safe_area().top;
    let at = seen.at.get().min(all.len() - 1);
    let count = words.t_args(
      "talk.of_pictures",
      [("number", (at + 1).to_string()), ("all", all.len().to_string())],
    );
    let closes = seen.all.clone();
    let close = round_glass(ctx, "pictures-close", words.t("sheets.close"), "x", move || {
      closes.set(None);
    });
    let shot = match seen.here.picture(&all[at]).get() {
      Shown::There(shot) => Some(shot),
      Shown::Loading | Shown::Gone => None,
    };
    let opacity = if shot.is_some() { 1.0 } else { NOT_NOW };
    let system = seen.here.phone.around().system.clone();
    let share = round_glass(ctx, "picture-share", words.t("talk.share"), "share", move || {
      if let Some(shot) = &shot {
        system.shares(&shot.image);
      }
    });
    let bar = Row::new()
      .width(ALL)
      .padding_top(top + 4.0)
      .padding_horizontal(MARGIN)
      .align_items(Alignment::Center)
      .justify(Justify::SpaceBetween)
      .overflow_visible()
      .child(close)
      .child(line(&count, Size::BodyStrong, Shade::Text))
      .child(Row::new().overflow_visible().opacity(opacity).child(share));
    let here = seen.here.clone();
    let pages = Pager::new(all.len(), move |ctx, number| {
      let page = Page {
        here: here.clone(),
        of: all[number].clone(),
      };
      ctx.mount_keyed::<PictureAlone>(&all[number].name, page)
    });
    let pages = pages
      .index(seen.at.clone())
      .horizontal()
      .id("pictures")
      .width(ALL)
      .height(ALL)
      .mount(ctx);
    Stack::new()
      .size(ALL, ALL)
      .background(Shade::Frame)
      .child(pages)
      .child(Column::new().width(ALL).overflow_visible().child(bar))
      .into()
  }
}

#[derive(Clone, PartialEq)]
struct Page {
  here: Here,
  of: Picture,
}

struct PictureAlone(Signal<Shown>);

impl Component for PictureAlone {
  type Props = Page;

  fn create(ctx: &mut Ctx) -> Self {
    let Page { here, of } = ctx.props::<Page>();
    Self(here.picture(of))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let mark = |mark| {
      let mark = symbol(mark).size(32.0).color(Shade::Soft);
      Column::new()
        .size(ALL, ALL)
        .align_items(Alignment::Center)
        .justify(Justify::Center)
        .child(mark.spin(matches!(self.0.get_untracked(), Shown::Loading)))
        .into()
    };
    match self.0.get() {
      Shown::Loading => mark("loader-circle"),
      Shown::Gone => mark("image-off"),
      Shown::There(shot) => {
        let window = ctx.window();
        let (most_wide, most_high) = (window.logical_width(), window.logical_height());
        let scale = (most_wide / shot.wide).min(most_high / shot.high);
        let (width, height) = (shot.wide * scale, shot.high * scale);
        let props = ZoomScrollProps::new(width, height).scrollbars(false);
        ZoomScroll::mount(ctx, props, photo(&shot, width, height))
      }
    }
  }
}
