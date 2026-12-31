use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::theme::ShadowStyle;
use lurq::components::{Button, Column, Popup, Row, ScrollVertical};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::theme::Shade;

use super::rows::ListRow;
use super::{ALL, divider};
use crate::look::{GROUP, MARGIN, PRESSED, Size, TOUCH, line, symbol, wrapped};

pub const WIDTH: f32 = 250.0;
const WITH_A_NOTE: f32 = 56.0;
const BESIDE: f32 = 12.0;
const APART: f32 = 4.0;
const HIGHEST: f32 = 420.0;

pub fn panel(id: &str, width: f32, rows: impl IntoIterator<Item = Element>) -> Element {
  let rows = Column::new().width(ALL).padding_vertical(8.0).with_children(rows);
  Column::new()
    .id(id)
    .width(width)
    .rounded(GROUP)
    .background(Shade::Raised)
    .border_inside(1.0, Shade::Line)
    .box_shadow(ShadowStyle::Md)
    .child(ScrollVertical::new(rows).width(ALL).max_height(HIGHEST))
    .into()
}

pub struct Does<'a> {
  pub id: &'a str,
  pub symbol: &'static str,
  pub says: &'a str,
  pub note: Option<&'a str>,
  pub shade: Shade,
}

impl Does<'_> {
  pub fn does(self, on_click: impl Fn() + Send + Sync + 'static) -> Element {
    self
      .begins()
      .active(|style| style.opacity(PRESSED))
      .on_click(move |_| on_click())
      .into()
  }

  pub fn cannot(mut self) -> Element {
    self.shade = Shade::Soft;
    self.begins().into()
  }

  fn begins(&self) -> Button {
    let note = self
      .note
      .map(|note| line(note, Size::Footnote, Shade::Soft).max_lines(1));
    let height = if note.is_some() { WITH_A_NOTE } else { TOUCH };
    let both = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .child(line(self.says, Size::Body, self.shade).max_lines(1))
      .with_children(note);
    Button::empty()
      .id(self.id)
      .width(ALL)
      .height(height)
      .padding_horizontal(MARGIN)
      .spacing(BESIDE)
      .align_items(Alignment::Center)
      .justify(Justify::Start)
      .child(symbol(self.symbol).size(20.0).color(Shade::Soft))
      .child(both)
  }
}

pub fn line_between() -> Element {
  Column::new()
    .width(ALL)
    .padding_vertical(4.0)
    .child(divider(Shade::Edge, MARGIN, MARGIN))
    .into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
  pub says: Arc<str>,
  pub note: Option<Arc<str>>,
}

impl Offer {
  pub fn plain(says: impl Into<Arc<str>>) -> Self {
    Self {
      says: says.into(),
      note: None,
    }
  }

  pub fn with(says: impl Into<Arc<str>>, note: impl Into<Arc<str>>) -> Self {
    Self {
      says: says.into(),
      note: Some(note.into()),
    }
  }
}

/// A row with few choices, which hang below it in a menu.
#[derive(Clone)]
pub struct Choosing {
  pub id: &'static str,
  pub symbol: &'static str,
  pub says: Arc<str>,
  pub value: Arc<str>,
  pub is_wrong: bool,
  pub width: f32,
  pub offers: Vec<Offer>,
  pub chosen: Option<usize>,
  pub picks: Arc<dyn Fn(usize) + Send + Sync>,
}

impl PartialEq for Choosing {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id
      && self.says == other.says
      && self.value == other.value
      && self.is_wrong == other.is_wrong
      && self.offers == other.offers
      && self.chosen == other.chosen
      && Arc::ptr_eq(&self.picks, &other.picks)
  }
}

pub struct ChoosingRow {
  is_open: Signal<bool>,
  row: ElementRef,
}

impl Component for ChoosingRow {
  type Props = Choosing;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      is_open: Signal::new(false),
      row: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<Choosing>().clone();
    let opens = self.is_open.clone();
    let row = ListRow {
      id: of.id,
      symbol: Some(of.symbol),
      says: &of.says,
      value: Some(&of.value),
      ends_with: Some("chevrons-up-down"),
      shade: Shade::Text,
    };
    let row = row
      .button(if of.is_wrong { Shade::Attention } else { Shade::Soft })
      .ref_element(self.row.clone())
      .on_click(move |_| opens.set(true));
    let rows = of.offers.iter().enumerate().map(|(number, offer)| {
      let (is_open, picks) = (self.is_open.clone(), of.picks.clone());
      let is_chosen = of.chosen == Some(number);
      let tick = is_chosen.then(|| symbol("check").size(20.0).color(Shade::Text));
      let tick = Row::new().size(20.0, 20.0).with_children(tick);
      let note = offer
        .note
        .as_ref()
        .map(|note| wrapped(note, Size::Footnote, Shade::Soft).width(ALL));
      let both = Column::new()
        .flex(1.0)
        .min_width(0.0)
        .spacing(2.0)
        .child(line(&offer.says, Size::Body, Shade::Text).max_lines(1))
        .with_children(note);
      Button::empty()
        .id(format!("{}-{number}", of.id))
        .width(ALL)
        .padding_vertical(11.0)
        .padding_horizontal(MARGIN)
        .spacing(BESIDE)
        .align_items(Alignment::Start)
        .active(|style| style.opacity(PRESSED))
        .child(tick)
        .child(both)
        .on_click(move |_| {
          is_open.set(false);
          picks(number);
        })
        .into()
    });
    let menu = panel(&format!("{}-menu", of.id), of.width, rows.collect::<Vec<_>>());
    let menu = Popup::new(self.row.clone(), menu)
      .open_signal(self.is_open.clone())
      .placement(Placement::BottomEnd)
      .offset(0.0, APART);
    Row::new().width(ALL).child(row).child(menu)
  }
}
