use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical, TextInputController};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::chats::{Names, all_chats, row, rows};
use super::connect::goes_back;
use crate::look::{BAR, MARGIN, Size, TOUCH, symbol, wrapped};
use crate::parts::bar::{over, screen};
use crate::parts::buttons::round_glass;
use crate::parts::{ALL, field};
use crate::phone::Phone;
use crate::says;

pub struct Search {
  query: Signal<String>,
}

impl Component for Search {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      query: Signal::new(String::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let safe = ctx.safe_area();
    let found = Asked {
      phone,
      query: self.query.clone(),
    };
    let found = ctx.mount_keyed::<Found>("found", found);
    let found = Column::new()
      .width(ALL)
      .padding_top(safe.top + BAR + MARGIN)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom.max(safe.keyboard) + MARGIN)
      .child(found);
    let found = ScrollVertical::new(found).id("found").size(ALL, ALL);
    let query = ctx.mount_keyed::<QueryField>("query", Query(self.query.clone()));
    let close = Words::of(ctx).t("chats.close_search");
    let closes = goes_back(ctx);
    let close = round_glass(ctx, "search-close", close, "x", closes);
    let bar = Row::new()
      .width(ALL)
      .spacing(12.0)
      .overflow_visible()
      .child(Row::new().flex(1.0).min_width(0.0).child(query))
      .child(close);
    let bar = over(ctx, Shade::Frame, bar);
    screen(Shade::Frame, found, bar, None)
  }
}

#[derive(Clone)]
struct Query(Signal<String>);

impl PartialEq for Query {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct QueryField {
  field: TextInputController,
}

impl Component for QueryField {
  type Props = Query;

  fn create(ctx: &mut Ctx) -> Self {
    let field = TextInputController::new();
    field.focus(ctx);
    Self { field }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let query = ctx.props::<Query>().0.clone();
    let hint = Words::of(ctx).t("chats.search");
    let field = field(ctx, "query", query, &hint, Size::Body)
      .single_line()
      .controller(self.field.clone())
      .flex(1.0)
      .min_width(0.0);
    Row::new()
      .width(ALL)
      .height(TOUCH)
      .padding_horizontal(14.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .background(Shade::Panel)
      .border_inside(1.0, Shade::Focus)
      .child(symbol("search").size(18.0).color(Shade::Soft))
      .child(field)
  }
}

#[derive(Clone)]
struct Asked {
  phone: Phone,
  query: Signal<String>,
}

impl PartialEq for Asked {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && self.query.id() == other.query.id()
  }
}

struct Found;

impl Component for Found {
  type Props = Asked;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Asked { phone, query } = ctx.props::<Asked>().clone();
    let query = query.get().trim().to_lowercase();
    let words = Words::of(ctx);
    let mut found = all_chats(&phone);
    found.retain(|known| {
      let has = |name: &str| name.to_lowercase().contains(&query);
      match query.is_empty() {
        true => !known.chat.put_away,
        false => has(&known.project) || has(&says::title(&words, &known.chat)),
      }
    });
    if found.is_empty() {
      let nothing = words.t("chats.nothing");
      let nothing = wrapped(&nothing, Size::Body, Shade::Soft)
        .id("nothing-found")
        .width(ALL);
      return Element::from(Row::new().width(ALL).padding(MARGIN).child(nothing));
    }
    let found = found
      .into_iter()
      .map(|known| row(ctx, &phone, known, Names::ProjectAsWords));
    rows(found.collect())
  }
}
