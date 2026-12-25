use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::later::{Every, First, Times, When};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::send_later::SendLater;
use simpleharness_ui::theme::{Shade, Space};

use crate::pages::Page;
use crate::show::{all, component, note};

pub const PAGE: Page = Page::of("send_later", "Sending later", draw);

const TOMORROW: u64 = 24 * 60 * 60_000;

fn draw(_: &mut Ctx) -> Element {
  let begins = |id, changes_a_series, is_disabled| Begins {
    id,
    changes_a_series,
    is_disabled,
  };
  let tried = |begins: Begins| Element::component_keyed::<Tried>(begins.id, begins);
  let shown = component("send_later::SendLater")
    .on(Shade::Raised)
    .state(
      "Beside the plus, once something is in the box",
      tried(begins("later", false, false)),
    )
    .state(
      "For a planned message, also one with a time that is in no list",
      tried(begins("later-series", true, false)),
    )
    .state("While it cannot be sent", tried(begins("later-disabled", false, true)));
  all([shown])
}

#[derive(Clone, Copy, PartialEq)]
struct Begins {
  id: &'static str,
  changes_a_series: bool,
  is_disabled: bool,
}

struct Tried {
  above: ElementRef,
  handle: Handle,
  said: Signal<String>,
  times: Option<Times>,
  on_send: Arc<dyn Fn(When) + Send + Sync>,
}

impl Component for Tried {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let (begins, now, said) = (*ctx.props::<Begins>(), Clock::of(ctx).now(), ctx.signal(String::new()));
    let on_send = {
      let said: Signal<String> = said.clone();
      Arc::new(move |when: When| {
        let first = match when.first {
          First::InMinutes(minutes) => format!("in {minutes} minutes"),
          First::At(at) => at,
        };
        said.set(match when.every {
          Some(every) => format!("{first}, {every:?}"),
          None => first,
        });
      })
    };
    Self {
      above: ElementRef::new(),
      handle: Handle::new(ctx),
      said,
      times: begins.changes_a_series.then(|| Times {
        next: now + TOMORROW,
        every: Some(Every::Minutes(45)),
        clock: "09:07".to_owned(),
        end: None,
      }),
      on_send,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = *ctx.props::<Begins>();
    let later = SendLater {
      id: begins.id.into(),
      above: self.above.clone(),
      handle: self.handle.clone(),
      times: self.times.clone(),
      is_disabled: begins.is_disabled,
      on_send: self.on_send.clone(),
    };
    let said = self.said.get();
    let line = Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(Element::from(later))
      .with_children((!said.is_empty()).then(|| note(&said)));
    Column::new().ref_element(self.above.clone()).child(line)
  }
}
