use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::pane::{Edge, Widened};
use simpleharness_ui::theme::{Radius, Shade};

const ALL: Dimension = Dimension::Pct(100.0);
const BEGINS: f32 = 400.0;
const LEAST: f32 = 320.0;
const MOST: f32 = 600.0;

pub struct EdgeToTry {
  width: Signal<f32>,
  on_change: Arc<dyn Fn(Widened) + Send + Sync>,
}

impl EdgeToTry {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for EdgeToTry {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let width = ctx.signal(BEGINS);
    let on_change = {
      let width = width.clone();
      Arc::new(move |widened| match widened {
        Widened::To(wide) => width.set(wide),
        Widened::Back => width.set(BEGINS),
      })
    };
    Self { width, on_change }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let panel = || Column::new().height(ALL).rounded(Radius::Xl).background(Shade::Panel);
    let edge = Edge {
      id: "edge".into(),
      width: self.width.get(),
      least: LEAST,
      most: MOST,
      on_change: self.on_change.clone(),
    };
    Row::new()
      .size(ALL, ALL)
      .child(panel().flex(1.0).min_width(0.0))
      .child(edge)
      .child(panel().id("beside-the-edge").width(self.width.get()).flex_shrink(0.0))
  }
}
