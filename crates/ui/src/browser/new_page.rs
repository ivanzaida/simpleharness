use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::node::Element;

use super::ALL;
use crate::controls::scroll;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::in_one_line;
use crate::rows::{Entry, cut, row};
use crate::theme::{Shade, Space, Type, height};

const WIDEST_COMMAND: f32 = 240.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
  pub address: Arc<str>,
  pub command: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Before {
  pub address: Arc<str>,
  /// As it is said, "yesterday".
  pub when: Arc<str>,
}

/// What stands below the address of a page that goes nowhere yet. It fills its place, and scrolls where that is too low.
#[derive(Clone)]
pub struct NewPage {
  pub running: Arc<[Running]>,
  pub before: Arc<[Before]>,
  /// Whether it has to be said what agents see.
  pub has_agents: bool,
  /// Is given the address. Made once, in `create`.
  pub on_press: Arc<dyn Fn(Arc<str>) + Send + Sync>,
}

impl PartialEq for NewPage {
  fn eq(&self, other: &Self) -> bool {
    (&self.running, &self.before, self.has_agents) == (&other.running, &other.before, other.has_agents)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<NewPage> for Element {
  fn from(page: NewPage) -> Self {
    Element::component_keyed::<Drawn>("browser-new", page)
  }
}

struct Drawn;

impl Component for Drawn {
  type Props = NewPage;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let page = ctx.props::<NewPage>().clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let opens = |entry: Entry, id: String, address: &Arc<str>| {
      let (on_press, address) = (page.on_press.clone(), address.clone());
      let presses = keys.presses().once(&id, move || on_press(address.clone()));
      Element::from(entry.id(id).on_click(presses))
    };
    let running = page.running.iter().map(|Running { address, command }| {
      let command = Row::new()
        .max_width(WIDEST_COMMAND)
        .child(cut(&in_one_line(command), Type::Label).color(Shade::Soft));
      let entry = row(&in_one_line(address))
        .symbol("square-terminal")
        .note_drawn(command.into());
      opens(entry, format!("browser-running-{address}"), address)
    });
    let before = page.before.iter().map(|Before { address, when }| {
      let entry = row(&in_one_line(address)).symbol("globe").note(&**when);
      opens(entry, format!("browser-before-{address}"), address)
    });
    let part = |heading: &str, rows: Vec<Element>| {
      let heading = Text::new(heading).variant(Type::Label).color(Shade::Soft).nowrap();
      let heading = Row::new()
        .height(height::ROW)
        .padding_horizontal(Space::Sm)
        .align_items(Alignment::Center)
        .child(heading);
      Column::new()
        .width(ALL)
        .spacing(Space::Xxs)
        .child(heading)
        .with_children(rows)
    };
    let running: Vec<_> = running.collect();
    let before: Vec<_> = before.collect();
    let running = (!running.is_empty()).then(|| part(&words.t("browser.new.running"), running));
    let before = (!before.is_empty()).then(|| part(&words.t("browser.new.before"), before));
    let says = words.t(match page.has_agents {
      true => "browser.new.sign_ins_and_agents",
      false => "browser.new.sign_ins",
    });
    let says = Text::new(&says).variant(Type::Label.wrapped()).color(Shade::Soft);
    let all = Column::new()
      .width(ALL)
      .padding(Space::Sm)
      .spacing(Space::Lg)
      .with_children(running)
      .with_children(before)
      .child(Column::new().width(ALL).padding(Space::Sm).child(says));
    scroll(all).id("browser-new").height(ALL)
  }
}
