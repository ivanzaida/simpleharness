use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;

use super::{FIRST, OnPress, Press};
use crate::browser::Who;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::in_one_line;
use crate::rows::{card, card_heading, cut, folding, row};
use crate::theme::{Shade, Type};

const WIDEST_SITE: f32 = 142.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
  pub number: u64,
  /// `None` for one that goes nowhere yet.
  pub name: Option<Arc<str>>,
  pub site: Arc<str>,
  pub who: Who,
}

#[derive(Clone)]
pub struct Browser {
  pub pages: Arc<[Page]>,
  pub is_open: Signal<bool>,
  pub on_press: OnPress,
}

impl PartialEq for Browser {
  fn eq(&self, other: &Self) -> bool {
    self.pages == other.pages && self.is_open.id() == other.is_open.id() && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Browser> for Element {
  fn from(card: Browser) -> Self {
    Element::component_keyed::<BrowserCard>("browser", card)
  }
}

struct BrowserCard {
  heading: ElementRef,
}

impl Component for BrowserCard {
  type Props = Browser;

  fn create(_: &mut Ctx) -> Self {
    Self {
      heading: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Browser {
      pages,
      is_open,
      on_press,
    } = ctx.props::<Browser>().clone();
    let rows = pages.iter().map(|page| {
      let row = RowProps {
        page: page.clone(),
        on_press: on_press.clone(),
      };
      Element::component_keyed::<PageRow>(page.number.to_string(), row)
    });
    let rows = rows.collect();
    let at = self.heading.clone();
    let opens = Keys::of(ctx)
      .presses()
      .once("browser", move || on_press(Press::Browser, &at));
    let heading = card_heading(&Words::of(ctx).t("browser.title"))
      .id("browser")
      .ref_element(self.heading.clone())
      .opens()
      .on_click(opens);
    card()
      .child(heading)
      .child(folding(ctx, "more-browser", &is_open, FIRST, rows))
  }
}

#[derive(Clone)]
struct RowProps {
  page: Page,
  on_press: OnPress,
}

impl PartialEq for RowProps {
  fn eq(&self, other: &Self) -> bool {
    self.page == other.page && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct PageRow {
  row: ElementRef,
}

impl Component for PageRow {
  type Props = RowProps;

  fn create(_: &mut Ctx) -> Self {
    Self { row: ElementRef::new() }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RowProps { page, on_press } = ctx.props::<RowProps>().clone();
    let Page {
      number,
      name,
      site,
      who,
    } = page;
    let name = match name {
      Some(name) => in_one_line(&name).into(),
      None => Words::of(ctx).t("browser.new_page"),
    };
    let id = format!("page-{number}");
    let at = self.row.clone();
    let opens = Keys::of(ctx)
      .presses()
      .once(&id, move || on_press(Press::Page(number), &at));
    let site = Row::new()
      .max_width(WIDEST_SITE)
      .child(cut(&in_one_line(&site), Type::Label).color(Shade::Soft));
    row(&name)
      .id(id)
      .symbol(who.symbol())
      .note_drawn(site.into())
      .with_one_gap_before_its_note()
      .ref_element(self.row.clone())
      .on_click(opens)
  }
}
