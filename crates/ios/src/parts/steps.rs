use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::phone::{Became, Did, Does};
use simpleharness_ui::i18n::{Part, Words};
use simpleharness_ui::theme::Shade;

use super::ALL;
use super::code::counts;
use crate::look::{PRESSED, Size, TOUCH, line, short_line, symbol};
use crate::says;
use crate::screens::step::Looked;

#[derive(Clone, PartialEq)]
pub struct Steps {
  pub id: String,
  pub all: Vec<Did>,
  /// The last of them goes on.
  pub works: bool,
  /// When this was so, if the computer can't be reached now.
  pub as_of: Option<Arc<str>>,
  pub looked: Looked,
}

pub struct StepsLine {
  is_open: Signal<bool>,
}

impl Component for StepsLine {
  type Props = Steps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_open: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Steps {
      id,
      all,
      works,
      as_of,
      looked,
    } = ctx.props::<Steps>().clone();
    let words = Words::of(ctx);
    let is_open = self.is_open.get();
    let (says, after) = match all.last().filter(|_| works) {
      Some(last) => (says::step(&words, last), None),
      None => (says::steps(&words, &all), after(&words, &all)),
    };
    let says = match &as_of {
      Some(time) if works => words.t_args("steps.as_of", [("says", &*says), ("time", &**time)]),
      _ => says,
    };
    let is_at_work = works && as_of.is_none();
    let turns = is_at_work.then(|| symbol("loader-circle").size(16.0).color(Shade::Text).spin(true));
    let shade = if is_at_work || is_open {
      Shade::Text
    } else {
      Shade::Soft
    };
    let mark = if is_open { "chevron-down" } else { "chevron-right" };
    let turned = self.is_open.clone();
    let head = Button::empty()
      .id(&*id)
      .width(ALL)
      .height(TOUCH)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .justify(Justify::Start)
      .active(|style| style.opacity(PRESSED))
      .with_children(turns)
      .child(short_line(&says, Size::Subhead, shade))
      .with_children(after.map(|after| line(&after, Size::Subhead, Shade::Soft).flex_shrink(0.0)))
      .child(symbol(mark).size(14.0).color(Shade::Soft))
      .on_click(move |_| turned.set(!is_open));
    let inner = all.iter().enumerate().filter(|_| is_open);
    let inner = inner.map(|(number, did)| step(&words, &format!("{id}-{number}"), did, &looked));
    let inner = Column::new().width(ALL).with_children(inner);
    Column::new().width(ALL).child(head).child(inner)
  }
}

/// Of a single one what came of it, and of several how many went wrong.
fn after(words: &Words, all: &[Did]) -> Option<Arc<str>> {
  if let [only] = all {
    return says::result(words, only);
  }
  let failed = all.iter().filter(|did| did.became == Became::Failed).count();
  (failed > 0).then(|| words.t_count("steps.failed_of_them", failed))
}

fn step(words: &Words, id: &str, did: &Did, looked: &Looked) -> Element {
  let (size, shade) = match (did.does, did.opens) {
    (Does::Run, _) => (Size::CommandSmall, Shade::Text),
    (_, true) => (Size::Subhead, Shade::Link),
    (_, false) => (Size::Subhead, Shade::Text),
  };
  let described = did.described.as_deref();
  let described = described.map(|says| short_line(&says.replace('\n', " "), Size::Subhead, Shade::Text));
  let is_described = described.is_some();
  let parts = says::parts(words, did).into_iter().filter(|_| !is_described);
  let parts = parts.filter_map(|part| match part {
    Part::Text(text) => {
      let text = text.trim();
      (!text.is_empty()).then(|| line(text, Size::Subhead, Shade::Soft).flex_shrink(0.0))
    }
    Part::Place(_) => Some(short_line(&did.what.replace('\n', " "), size, shade)),
  });
  let sums = did.lines.into_iter().flat_map(counts);
  let result = says::result(words, did).map(|result| {
    let shade = if did.became == Became::Failed {
      Shade::Attention
    } else {
      Shade::Soft
    };
    line(&result, Size::Subhead, shade).flex_shrink(0.0)
  });
  let row = Button::empty()
    .id(id)
    .width(ALL)
    .height(TOUCH)
    .padding_left(16.0)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .justify(Justify::Start)
    .with_children(described.into_iter().chain(parts))
    .with_children(sums.chain(result));
  if !did.opens {
    return row.into();
  }
  let (looked, did) = (looked.clone(), did.clone());
  row
    .active(|style| style.opacity(PRESSED))
    .child(symbol("chevron-right").size(14.0).color(Shade::Soft))
    .on_click(move |_| looked.at(&did))
    .into()
}
