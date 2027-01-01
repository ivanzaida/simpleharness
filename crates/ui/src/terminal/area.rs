use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Interval};
use lurq::app::events::{DragEvent, KeyboardEvent, MouseButtonMask, MouseEvent, PasteEvent, ScrollEvent, TextComposer};
use lurq::components::Column;
use lurq::core::{ElementRef, RectObserver};
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::terminal::Size;

use super::Does;
use super::cursor::{CursorView, TerminalCursor};
use super::hands::Hands;
use super::rows::{Grid, HIGH, RowView, TerminalRow};
use super::screen::Screen;
use crate::i18n::Words;
use crate::theme::{Shade, Space};

const ALL: Dimension = Dimension::Pct(100.0);
const RESTED: Duration = Duration::from_millis(100);
const ONE_MORE_LINE: Duration = Duration::from_millis(50);

#[derive(Clone)]
pub(super) struct Area {
  pub screen: Screen,
  pub element: ElementRef,
  pub works: bool,
  pub is_asked: bool,
  pub is_a_mac: bool,
  pub on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

impl PartialEq for Area {
  fn eq(&self, other: &Self) -> bool {
    (self.works, self.is_asked, self.is_a_mac) == (other.works, other.is_asked, other.is_a_mac)
      && self.screen.is(&other.screen)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

pub(super) struct TerminalArea {
  hands: Arc<Hands>,
  composer: TextComposer,
  goes_on: Interval,
  _watches: RectObserver,
}

impl Component for TerminalArea {
  type Props = Area;

  fn create(ctx: &mut Ctx) -> Self {
    let Area {
      screen,
      element,
      is_a_mac,
      on_press,
      ..
    } = ctx.props::<Area>().clone();
    let grid = Grid::of(ctx);
    let watches = says_what_fits(ctx, &element, grid.cell, on_press.clone());
    let hands = Arc::new(Hands::new(ctx, (screen, element.clone(), grid), is_a_mac, on_press));
    let composer = TextComposer::new(&element, {
      let hands = hands.clone();
      move |event| hands.composes(event)
    });
    let goes_on = ctx.create_interval(ONE_MORE_LINE, {
      let hands = hands.clone();
      move || hands.goes_on()
    });
    Self {
      hands,
      composer,
      goes_on,
      _watches: watches,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Area { works, is_asked, .. } = *ctx.props::<Area>();
    self.hands.works.store(works, Ordering::Relaxed);
    let Hands {
      screen,
      element,
      grid,
      composed,
      ..
    } = &*self.hands;
    let lines = screen.lines().get();
    let rows = lines.iter().enumerate().map(|(place, line)| {
      let row = RowView {
        line: line.clone(),
        grid: grid.clone(),
      };
      Element::component_keyed::<TerminalRow>(format!("{place}"), row)
    });
    let cursor = CursorView {
      screen: screen.clone(),
      element: element.clone(),
      composer: self.composer.clone(),
      composed: composed.clone(),
      grid: grid.clone(),
      is_asked,
    };
    let does = || self.hands.clone();
    let (down, up, leaves, pastes, presses, drags, lets_go, moves, wheels) =
      (does(), does(), does(), does(), does(), does(), does(), does(), does());
    let (goes_on, stands) = (self.goes_on.clone(), self.goes_on.clone());
    let area = Column::new()
      .id("terminal-screen")
      .ref_element(element.clone())
      .focusable(true)
      .composes_into(&self.composer)
      .describe("a11y_role", "textbox")
      .describe("a11y_name", Words::of(ctx).t("terminal.screen"))
      .size(ALL, ALL)
      .clip()
      .cursor(CursorIcon::Text)
      .background(Shade::Panel)
      .padding_horizontal(Space::Lg)
      .padding_vertical(Space::Md)
      .on_key_down(move |event: KeyboardEvent| down.goes_down(&event))
      .on_key_up(move |event: KeyboardEvent| up.comes_up(&event))
      .on_blur(move || leaves.leaves())
      .on_paste(move |event: PasteEvent| pastes.pastes(&event))
      .start_drag_buttons(MouseButtonMask::ANY)
      .on_mouse_down(move |event: MouseEvent| presses.presses(&event))
      .on_drag_move(move |event: DragEvent| match drags.drags(&event) {
        true => goes_on.start(),
        false => goes_on.stop(),
      })
      .on_drag_end(move |event: DragEvent| {
        stands.stop();
        lets_go.lets_go(&event);
      })
      .on_mouse_move(move |event: MouseEvent| moves.moves(&event))
      .on_wheel(move |event: ScrollEvent| wheels.wheels(&event))
      .with_children(rows)
      .child(Element::component_keyed::<TerminalCursor>("cursor", cursor));
    match is_asked {
      // The question lies over it, and lurq would still tell it of the pointer.
      true => area.pointer_events_none(),
      false => area,
    }
  }
}

#[derive(Default)]
struct Fits {
  told: Option<Size>,
  now: Option<Size>,
}

/// While one drags an edge a program would draw its whole screen for each column, so only the last size is said.
fn says_what_fits(
  ctx: &mut Ctx,
  element: &ElementRef,
  cell: f32,
  on_press: Arc<dyn Fn(Does) + Send + Sync>,
) -> RectObserver {
  let fits = Arc::new(Mutex::new(Fits::default()));
  let tells = {
    let fits = fits.clone();
    move || {
      let size = {
        let mut fits = fits.lock().unwrap_or_else(PoisonError::into_inner);
        let is_other = fits.told != fits.now;
        fits.told = fits.now;
        fits.now.filter(|_| is_other)
      };
      if let Some(size) = size {
        on_press(Does::Fits(size));
      }
    }
  };
  let rests = ctx.create_timeout(RESTED, tells.clone());
  element.add_rect_observer_before_paint(move |of| {
    if of.width <= 0.0 || of.height <= 0.0 {
      return;
    }
    let many = |room: f32, of: f32| (room / of).floor().clamp(1.0, f32::from(u16::MAX)) as u16;
    let size = Size {
      columns: many(of.width - 2.0 * Space::Lg.px(), cell),
      rows: many(of.height - 2.0 * Space::Md.px(), HIGH),
    };
    let is_first = {
      let mut fits = fits.lock().unwrap_or_else(PoisonError::into_inner);
      if fits.now.replace(size) == Some(size) {
        return;
      }
      fits.told.is_none()
    };
    match is_first {
      true => tells(),
      false => rests.restart(),
    }
  })
}
