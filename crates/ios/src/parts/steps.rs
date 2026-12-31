use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::theme::Shade;

use super::ALL;
use crate::look::{PRESSED, Size, TOUCH, line, symbol};
use crate::made_up::{Did, Steps};
use crate::screens::step::Looked;

#[derive(Clone)]
pub struct Line {
  pub id: String,
  pub steps: Steps,
  pub is_at_work: bool,
  pub looked: Looked,
}

impl PartialEq for Line {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id
      && self.steps == other.steps
      && self.is_at_work == other.is_at_work
      && self.looked == other.looked
  }
}

pub struct StepsLine {
  is_open: Signal<bool>,
}

impl Component for StepsLine {
  type Props = Line;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_open: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Line {
      id,
      steps,
      is_at_work,
      looked,
    } = ctx.props::<Line>().clone();
    let is_open = self.is_open.get();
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
      .child(line(&steps.says, Size::Subhead, shade).max_lines(1).min_width(0.0))
      .with_children((!steps.after.is_empty()).then(|| line(&steps.after, Size::Subhead, Shade::Soft).flex_shrink(0.0)))
      .child(symbol(mark).size(14.0).color(Shade::Soft))
      .on_click(move |_| turned.set(!is_open));
    let inner = steps.inner.iter().enumerate().filter(|_| is_open);
    let inner = inner.map(|(number, did)| step(&format!("{id}-{number}"), did, &looked));
    let inner = Column::new().width(ALL).with_children(inner);
    Column::new().width(ALL).child(head).child(inner)
  }
}

fn step(id: &str, did: &Did, looked: &Looked) -> Element {
  let is_command = did.output.is_some();
  let leads = is_command || did.change.is_some();
  let (size, shade) = match (is_command, &did.change) {
    (true, _) => (Size::CommandSmall, Shade::Text),
    (_, Some(_)) => (Size::Subhead, Shade::Link),
    _ => (Size::Subhead, Shade::Text),
  };
  let sums = did.change.iter().flat_map(|change| {
    [
      line(&format!("+{}", change.added), Size::Subhead, Shade::Added),
      line(&format!("−{}", change.removed), Size::Subhead, Shade::Removed),
    ]
  });
  let result = did.result.as_ref().map(|result| {
    let shade = if did.failed { Shade::Attention } else { Shade::Soft };
    line(result, Size::Subhead, shade)
  });
  let row = Button::empty()
    .id(id)
    .width(ALL)
    .height(TOUCH)
    .padding_left(16.0)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .justify(Justify::Start)
    .child(line(&did.verb, Size::Subhead, Shade::Soft).flex_shrink(0.0))
    .child(line(&did.what, size, shade).max_lines(1).min_width(0.0))
    .with_children(sums.chain(result).map(|text| text.flex_shrink(0.0)));
  if !leads {
    return row.into();
  }
  let (looked, did) = (looked.clone(), did.clone());
  row
    .active(|style| style.opacity(PRESSED))
    .child(symbol("chevron-right").size(14.0).color(Shade::Soft))
    .on_click(move |_| looked.at(&did))
    .into()
}
