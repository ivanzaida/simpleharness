use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::components::{Column, Modal, Root};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::picture::{Controls, Got, OpenPicture};
use simpleharness_ui::theme::{Shade, Space};

use crate::place::{Dialogs, Opened};

const ALL: Dimension = Dimension::Pct(100.0);
const ID: &str = "picture-over";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Large {
  pub label: String,
  pub got: Got,
}

pub fn over(
  opened: &Opened,
  pictures: Arc<[Large]>,
  first: usize,
  on_shown: Arc<dyn Fn(usize) + Send + Sync>,
) -> Element {
  let shown = Shown {
    opened: opened.clone(),
    pictures,
    first,
    on_shown,
  };
  Element::component_keyed::<Over>(opened.number().to_string(), shown)
}

#[derive(Clone)]
struct Shown {
  opened: Opened,
  pictures: Arc<[Large]>,
  first: usize,
  on_shown: Arc<dyn Fn(usize) + Send + Sync>,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    (&self.opened, self.first, &self.pictures) == (&other.opened, other.first, &other.pictures)
      && Arc::ptr_eq(&self.on_shown, &other.on_shown)
  }
}

struct Over {
  at: Signal<usize>,
  layer: ElementRef,
  on_before: Arc<dyn Fn() + Send + Sync>,
  on_after: Arc<dyn Fn() + Send + Sync>,
  on_close: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Over {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let shown = ctx.props::<Shown>().clone();
    let at = ctx.signal(shown.first);
    (shown.on_shown)(shown.first);
    let turns = |by: isize| -> Arc<dyn Fn() + Send + Sync> {
      let (at, shown) = (at.clone(), shown.clone());
      Arc::new(move || {
        let next = at.get_untracked().checked_add_signed(by);
        if let Some(next) = next.filter(|next| *next < shown.pictures.len()) {
          at.set(next);
          (shown.on_shown)(next);
        }
      })
    };
    let dialogs = Dialogs::of(ctx);
    let layer = ElementRef::new();
    // On a button Ctrl+Enter, which is meant for the page, would press it.
    ctx.focus(&layer);
    Self {
      on_before: turns(-1),
      on_after: turns(1),
      on_close: Arc::new(move || dialogs.close(&shown.opened)),
      at,
      layer,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { opened, pictures, .. } = ctx.props::<Shown>().clone();
    let at = self.at.get();
    let bar = Controls {
      id: ID.into(),
      at: at + 1,
      of: pictures.len(),
      on_before: self.on_before.clone(),
      on_after: self.on_after.clone(),
      on_close: self.on_close.clone(),
    };
    let picture = pictures.get(at).map(|Large { label, got }| OpenPicture {
      id: format!("{ID}-{}", at + 1).into(),
      label: label.clone(),
      got: got.clone(),
      on_beside: self.on_close.clone(),
    });
    let (before, after) = (self.on_before.clone(), self.on_after.clone());
    let [beside, dismiss] = [(); 2].map(|()| self.on_close.clone());
    let layer = Column::new()
      .id(ID)
      .ref_element(self.layer.clone())
      .tab_index(-1)
      .size(ALL, ALL)
      .spacing(Space::Md)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Section)
      .padding_bottom(Space::Section)
      .background(Shade::Scrim)
      .describe("a11y_role", "dialog")
      .describe("a11y_name", "Picture")
      .on_key_down(move |event: KeyboardEvent| match event.key.as_str() {
        "ArrowLeft" => before(),
        "ArrowRight" => after(),
        _ => {}
      })
      .on_click(move |_| beside())
      .child(
        Column::new()
          .on_click(|event: MouseEvent| event.stop_propagation())
          .child(bar),
      )
      .child(
        Column::new()
          .width(ALL)
          .flex(1.0)
          .min_height(0.0)
          .with_children(picture),
      );
    Modal::new(layer)
      .open(opened.open().clone())
      .target(Root)
      .takes_focus(true)
      .on_dismiss(move || dismiss())
  }
}
