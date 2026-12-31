use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Stack, Video};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextAlign;
use lurq::node::color::Color;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;
use tokio_util::task::AbortOnDropHandle;

use super::connect::{SIDE, goes_back};
use crate::look::{MARGIN, SHEET, Size, WHITE, wrapped};
use crate::parts::ALL;
use crate::parts::buttons::round_glass;
use crate::phone::{Connection, relay_of};
use crate::system::Eye;

const FINDER: f32 = 270.0;
const FROM_THE_TOP: f32 = 210.0;

type Open = Signal<Option<Arc<dyn Eye>>>;

pub struct Scan {
  is_of_another: Signal<bool>,
  eye: Open,
  is_lit: Signal<bool>,
  /// Whoever has left meanwhile needs no camera.
  _opens: AbortOnDropHandle<()>,
}

impl Component for Scan {
  type Props = Connection;

  fn create(ctx: &mut Ctx) -> Self {
    let (connection, navigator) = (ctx.props::<Connection>().clone(), ctx.navigator());
    let is_of_another = ctx.signal(false);
    let eye: Open = Signal::new(None);
    let around = connection.around.clone();
    // It is told again and again as long as the camera sees it.
    let is_found = AtomicBool::new(false);
    let found = {
      let (is_of_another, navigator) = (is_of_another.clone(), navigator.clone());
      move |text: &str| {
        if relay_of(text).is_none() {
          set(&is_of_another, true);
        } else if !is_found.swap(true, Ordering::Relaxed) {
          connection.takes_scanned(text);
          if let Some(navigator) = &navigator {
            navigator.replace("/connecting");
          }
        }
      }
    };
    let opens = around.system.opens_the_eye(Box::new(found));
    let shown = eye.clone();
    let opens = around.runtime.spawn(async move {
      match opens.await {
        Ok(opened) => shown.set(Some(opened)),
        Err(_) => {
          if let Some(navigator) = navigator {
            navigator.replace("/no-camera");
          }
        }
      }
    });
    Self {
      is_of_another,
      eye,
      is_lit: Signal::new(false),
      _opens: AbortOnDropHandle::new(opens),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let top = ctx.safe_area().top;
    let closes = goes_back(ctx);
    let close = round_glass(ctx, "scan-close", words.t("sheets.close"), "x", closes);
    let (eye, is_lit) = (self.eye.clone(), self.is_lit.clone());
    let torch = round_glass(ctx, "torch", words.t("connect.torch"), "flashlight", move || {
      if let Some(eye) = eye.get_untracked() {
        let on = !is_lit.get_untracked();
        eye.lights(on);
        is_lit.set(on);
      }
    });
    let bar = Row::new()
      .width(ALL)
      .padding_top(top + 4.0)
      .padding_horizontal(MARGIN)
      .justify(Justify::SpaceBetween)
      .overflow_visible()
      .child(close)
      .child(torch);
    let finder = Column::new()
      .id("finder")
      .size(FINDER, FINDER)
      .rounded(SHEET - 2.0)
      .border_inside(3.0, WHITE);
    let says = match self.is_of_another.get() {
      true => words.t("connect.of_another_program"),
      false => words.t("connect.hold"),
    };
    let says = wrapped(&says, Size::Body, Shade::Text)
      .color(WHITE)
      .width(ALL)
      .text_align(TextAlign::Center);
    let middle = Column::new()
      .size(ALL, ALL)
      .padding_top(top + FROM_THE_TOP)
      .padding_horizontal(SIDE)
      .spacing(40.0)
      .align_items(Alignment::Center)
      .hit_test(HitTestBehavior::ContentOnly)
      .child(finder)
      .child(says);
    Stack::new()
      .size(ALL, ALL)
      .background(Color::from_hex("#161615"))
      .child(ctx.mount::<Seen>(Sees(self.eye.clone())))
      .child(middle)
      .child(bar)
  }
}

#[derive(Clone)]
struct Sees(Open);

impl PartialEq for Sees {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct Seen;

impl Component for Seen {
  type Props = Sees;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let picture = ctx
      .props::<Sees>()
      .0
      .with(|eye| eye.as_ref().and_then(|eye| eye.sees()));
    let picture = picture.map(|picture| Video::new(picture).cover().size(ALL, ALL));
    Column::new().size(ALL, ALL).with_children(picture)
  }
}
