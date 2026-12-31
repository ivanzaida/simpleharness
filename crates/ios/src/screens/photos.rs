use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Pager, Row, Stack, ZoomScroll, ZoomScrollProps};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::look::{MARGIN, Size, line};
use crate::made_up::Photo;
use crate::parts::buttons::round_glass;
use crate::parts::{ALL, photo, size_of};
use crate::stubs::Stub;

/// The pictures of a message, and which of them was touched.
#[derive(Clone)]
pub struct Seen(pub Signal<Option<(Vec<Photo>, usize)>>);

impl PartialEq for Seen {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

pub struct Photos {
  at: Signal<usize>,
}

impl Component for Photos {
  type Props = Seen;

  fn create(ctx: &mut Ctx) -> Self {
    let (seen, at) = (ctx.props::<Seen>().0.clone(), Signal::new(0));
    let begins = at.clone();
    ctx.on_effect(move || {
      if let Some((_, first)) = seen.get() {
        begins.set(first);
      }
    });
    Self { at }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let seen = ctx.props::<Seen>().0.clone();
    let Some((all, _)) = seen.get() else {
      return Element::new();
    };
    let words = Words::of(ctx);
    let top = ctx.safe_area().top;
    let count = words.t_args(
      "talk.of_pictures",
      [
        ("number", (self.at.get() + 1).to_string()),
        ("all", all.len().to_string()),
      ],
    );
    let close = round_glass(ctx, "pictures-close", words.t("sheets.close"), "x", move || {
      seen.set(None);
    });
    let share = round_glass(ctx, "picture-share", words.t("talk.share"), "share", || {
      Stub::SharePicture.stands_in();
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
      .child(share);
    let pages = Pager::new(all.len(), move |ctx, number| {
      let width = ctx.window().logical_width();
      let (wide, high) = size_of(all[number]);
      let height = width * high / wide;
      let picture = photo(all[number], width, height);
      ZoomScroll::mount(ctx, ZoomScrollProps::new(width, height).scrollbars(false), picture)
    });
    let pages = pages
      .index(self.at.clone())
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
