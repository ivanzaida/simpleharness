use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::changes::Lines;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::pane::{Heading, Pane, Pin, Press, pane};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDE: f32 = 520.0;
const HIGH: f32 = 560.0;

pub struct Frame {
  stands: Signal<Stands>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

#[derive(Clone, Copy)]
struct Stands {
  pin: Pin,
  is_large: bool,
  is_closed: bool,
}

pub struct Title {
  pub id: &'static str,
  pub title: String,
  pub note: String,
  pub lines: Option<Lines>,
}

impl Frame {
  pub fn new(ctx: &mut Ctx, pin: Pin) -> Self {
    let stands = ctx.signal(Stands {
      pin,
      is_large: false,
      is_closed: false,
    });
    let on_press = {
      let stands = stands.clone();
      Arc::new(move |press| {
        stands.update(|stands| match press {
          Press::Pin if stands.pin == Pin::On => stands.pin = Pin::Off,
          Press::Pin => stands.pin = Pin::On,
          Press::Enlarge => stands.is_large = !stands.is_large,
          Press::Close => stands.is_closed = true,
          Press::Add => {}
        });
      })
    };
    Self { stands, on_press }
  }

  pub fn draws(&self, title: Title, fills: impl FnOnce(Pane) -> Pane) -> Element {
    let Stands {
      pin,
      is_large,
      is_closed,
    } = self.stands.get();
    if is_closed {
      let stands = self.stands.clone();
      let opens = quiet("Open it again")
        .id(format!("open-{}", title.id))
        .on_click(move |_| stands.update(|stands| stands.is_closed = false));
      return Row::new().child(opens).into();
    }
    let heading = Heading {
      id: title.id.into(),
      title: title.title,
      note: Some(title.note),
      lines: title.lines,
      adds: None,
      pin,
      is_large,
      on_press: self.on_press.clone(),
    };
    let width = if is_large { ALL } else { Dimension::Px(WIDE) };
    Column::new()
      .width(width)
      .max_width(ALL)
      .height(HIGH)
      .child(fills(pane(heading)))
      .into()
  }
}
