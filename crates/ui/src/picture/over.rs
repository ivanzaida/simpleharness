use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Timeout};
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::components::{Column, Modal, Root, Row};
use lurq::core::{ElementRef, Signal};
use lurq::images::ImageSizeCap;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::visible::written_out;

use super::{ALL, Controls, Got, LARGEST, OpenPicture, Pixels};
use crate::dialogs::{Dialog, Dialogs, Opened};
use crate::keys::{Keys, Stroke};
use crate::motion::before_the_dark;
use crate::signals::set;
use crate::theme::Space;

const ID: &str = "picture-over";

const LATE_AFTER: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Large {
  /// Only a screen reader says it.
  pub label: String,
  pub got: Got,
}

/// `on_shown` hears of each picture that is turned to, and of the first, which place it has in `pictures`. It is made once, in
/// `create`.
pub fn over<D: Dialog>(
  opened: &Opened<D>,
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
  Element::component_keyed::<Over<D>>(opened.number().to_string(), shown)
}

#[derive(Clone)]
struct Shown<D> {
  opened: Opened<D>,
  pictures: Arc<[Large]>,
  first: usize,
  on_shown: Arc<dyn Fn(usize) + Send + Sync>,
}

impl<D> PartialEq for Shown<D> {
  fn eq(&self, other: &Self) -> bool {
    (&self.opened, self.first, &self.pictures) == (&other.opened, other.first, &other.pictures)
      && Arc::ptr_eq(&self.on_shown, &other.on_shown)
  }
}

struct Over<D> {
  keys: Keys,
  dialogs: Dialogs<D>,
  at: Signal<usize>,
  of: Arc<AtomicUsize>,
  pixels: Pixels,
  drawn: Mutex<Option<usize>>,
  is_late: Signal<bool>,
  lateness: Timeout,
  layer: ElementRef,
  focus: FocusHandle,
  on_before: Arc<dyn Fn() + Send + Sync>,
  on_after: Arc<dyn Fn() + Send + Sync>,
  on_beside: Arc<dyn Fn() + Send + Sync>,
  on_close: Arc<dyn Fn() + Send + Sync>,
  shown: Shown<D>,
}

impl<D: Dialog> Component for Over<D> {
  type Props = Shown<D>;

  fn create(ctx: &mut Ctx) -> Self {
    let shown = ctx.props::<Shown<D>>().clone();
    let (at, is_late) = (ctx.signal(shown.first), ctx.signal(false));
    let lateness = ctx.create_timeout(LATE_AFTER, {
      let is_late = is_late.clone();
      move || set(&is_late, true)
    });
    lateness.start();
    let of = Arc::new(AtomicUsize::new(shown.pictures.len()));
    let turns = |by: isize| -> Arc<dyn Fn() + Send + Sync> {
      let (at, of, on_shown) = (at.clone(), of.clone(), shown.on_shown.clone());
      let (is_late, lateness) = (is_late.clone(), lateness.clone());
      Arc::new(move || {
        let next = at.get_untracked().checked_add_signed(by);
        if let Some(next) = next.filter(|next| *next < of.load(Ordering::Relaxed)) {
          set(&is_late, false);
          lateness.restart();
          at.set(next);
          on_shown(next);
        }
      })
    };
    let (on_before, on_after) = (turns(-1), turns(1));
    let dialogs = Dialogs::<D>::of(ctx);
    let layer = ElementRef::new();
    // On an arrow of the bar it would be seen, though nobody has asked for it.
    ctx.focus(&layer);
    let keys = Keys::of(ctx);
    let on_close: Arc<dyn Fn() + Send + Sync> = {
      let (dialogs, opened) = (dialogs.clone(), shown.opened.clone());
      Arc::new(move || dialogs.close(&opened))
    };
    let on_beside = {
      let (control, close) = (keys.presses().control(ID), on_close.clone());
      Arc::new(move || {
        if control.hears() {
          close();
        }
      })
    };
    Self {
      keys,
      dialogs,
      at,
      of,
      pixels: Pixels::new(ctx),
      drawn: Mutex::default(),
      is_late,
      lateness,
      layer,
      focus: ctx.focus_handle(),
      on_before,
      on_after,
      on_beside,
      on_close,
      shown,
    }
  }

  fn on_mounted(&self) {
    (self.shown.on_shown)(self.at.get_untracked());
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { opened, pictures, .. } = ctx.props::<Shown<D>>().clone();
    self.of.store(pictures.len(), Ordering::Relaxed);
    let at = self.at.get();
    let drawn = self.drawn(&pictures, at);
    let picture = drawn.and_then(|at| Some((at, pictures.get(at)?)));
    let picture = picture.map(|(at, Large { label, got })| OpenPicture {
      id: format!("{ID}-{}", at + 1).into(),
      label: label.clone(),
      got: got.clone(),
      on_beside: self.on_beside.clone(),
    });
    let bar = Controls {
      id: ID.into(),
      at: at + 1,
      of: pictures.len(),
      on_before: self.on_before.clone(),
      on_after: self.on_after.clone(),
      on_close: self.on_close.clone(),
    };
    let bar = Row::new()
      .flex_shrink(0.0)
      .on_click(|event: MouseEvent| event.stop_propagation())
      .child(bar);
    let picture = Column::new()
      .width(ALL)
      .flex_full(1.0, 1.0, Some(0.0))
      .min_height(0.0)
      .with_children(picture)
      .child(self.turns_with_the_keys());
    let label = pictures.get(at).map(|picture| written_out(&picture.label));
    let (keys, beside, dismiss) = (self.keys.clone(), self.on_beside.clone(), self.on_close.clone());
    let (focus, layer, is_on_top) = (self.focus.clone(), self.layer.clone(), self.is_on_top());
    let layer = Column::new()
      .id(ID)
      .ref_element(self.layer.clone())
      .size(ALL, ALL)
      .spacing(Space::Md)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Section)
      .padding_bottom(Space::Section)
      .tab_index(-1)
      // An arrow that leads no further loses it, and so does a picture that one has turned away from.
      .on_blur(move || {
        if is_on_top() {
          focus.focus(&layer);
        }
      })
      .describe("a11y_role", "dialog")
      .describe("a11y_name", &*label.unwrap_or_default())
      .on_mouse_down(move |event: MouseEvent| keys.pressed(&event, &[]))
      .on_click(move |_| beside())
      .child(bar)
      .child(picture);
    Modal::new(before_the_dark(layer))
      .open(opened.open().clone())
      .target(Root)
      .takes_focus(true)
      .on_dismiss(move || dismiss())
  }
}

impl<D: Dialog> Over<D> {
  fn is_on_top(&self) -> impl Fn() -> bool + Send + Sync + 'static {
    let (dialogs, opened) = (self.dialogs.clone(), self.shown.opened.clone());
    move || dialogs.all().with_untracked(|all| all.last() == Some(&opened))
  }

  /// The picture before stays until the next is there or late: a glimpse of the waiting place between the two would flicker.
  fn drawn(&self, pictures: &[Large], at: usize) -> Option<usize> {
    let is_there = match pictures.get(at).map(|picture| &picture.got) {
      Some(Got::NotYet) => false,
      Some(Got::There(image)) => !self.pixels.of(image, ImageSizeCap::new(LARGEST, LARGEST)).is_loading(),
      Some(Got::Never) => true,
      None => return None,
    };
    if is_there {
      self.lateness.cancel();
    }
    let mut drawn = self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
    if is_there || self.is_late.get() {
      *drawn = Some(at);
    }
    *drawn
  }

  /// Behind the picture: lurq tells one element after the other of a key, wherever the focus is, and one in its own size scrolls
  /// first.
  fn turns_with_the_keys(&self) -> Row {
    let (keys, is_on_top) = (self.keys.clone(), self.is_on_top());
    let (before, after) = (self.on_before.clone(), self.on_after.clone());
    Row::new().size(0.0, 0.0).on_key_down(move |event: KeyboardEvent| {
      let turns = [("Left", &before), ("Right", &after)];
      let turn = turns.into_iter().find(|(key, _)| Stroke::from(*key).is(&event));
      let Some((_, turn)) = turn.filter(|_| is_on_top()) else {
        return;
      };
      event.stop_propagation();
      event.prevent_default();
      // One that is held may have scrolled the picture to its end.
      if !keys.is_held() {
        turn();
      }
    })
  }
}
