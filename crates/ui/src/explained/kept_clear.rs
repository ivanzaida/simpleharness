use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::{CollisionStrategy, Ctx, Overlay, Placement, Timeout};
use lurq::app::theme::{MotionDuration, MotionEasing};
use lurq::app::window::WindowHandle;
use lurq::components::{Column, Row, Text, TextOverflow};
use lurq::core::{ElementRef, Signal};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::Element;
use lurq::ui::{FADE_IN, FADE_OUT, HoverCard, HoverCardPart, Length, PartAnimation, TOOLTIP_DELAY};

use super::{ALL, Explains, Heard, WIDEST, card_of, hears, scrolls};
use crate::controls::{edge, scroll};
use crate::motion::at_once;
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height};

const AROUND_A_CARD: f32 = 16.0;
/// With less room all that is said of a command would leave none for the command.
const LOW: f32 = 160.0;

/// What the card of a command inside it never lies over.
#[derive(Clone)]
pub(crate) struct KeptClear {
  window: WindowHandle,
  frame: ElementRef,
}

impl KeptClear {
  /// Only in `create`.
  pub fn provide(ctx: &mut Ctx, window: WindowHandle) -> ElementRef {
    let frame = ElementRef::new();
    ctx.provide(Self {
      window,
      frame: frame.clone(),
    });
    frame
  }

  fn beside(&self) -> Beside {
    let frame = self.frame.bounds();
    let above = frame.y - height::TITLE_BAR;
    let window = self.window.info();
    let below = window.logical_height() - frame.y - frame.height;
    Beside {
      is_above: above > below,
      room: above.max(below).max(0.0),
      widest: WIDEST.min(window.logical_width()),
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Beside {
  is_above: bool,
  room: f32,
  widest: f32,
}

/// A `HoverCard` of lurq stands beside its own element, which may be scrolled far out of what is seen of it. An `Overlay` can
/// stand clear of what holds that.
pub(super) struct OverKeptClear {
  own: ElementRef,
  is_open: Signal<bool>,
  waits_for_a_move: Arc<AtomicBool>,
  comes: Arc<AtomicBool>,
  opening: Timeout,
  closing: Timeout,
  kept_clear: KeptClear,
  beside: Signal<Beside>,
  _watching: Watching,
}

impl Component for OverKeptClear {
  type Props = Explains;

  fn create(ctx: &mut Ctx) -> Self {
    let kept_clear = ctx
      .use_context::<KeptClear>()
      .expect("is mounted only in what is kept clear");
    let (own, is_open, beside) = (ElementRef::new(), ctx.signal(false), ctx.signal(Beside::default()));
    let opens = {
      let (is_open, beside, kept_clear) = (is_open.clone(), beside.clone(), kept_clear.clone());
      move || {
        set(&beside, kept_clear.beside());
        set(&is_open, true);
      }
    };
    let slow = ctx.theme().durations().try_get(MotionDuration::Slow).unwrap_or_default();
    let opening = ctx.create_timeout(TOOLTIP_DELAY, opens.clone());
    let has_focus = own.focus_visible_within_signal();
    let closing = {
      let (own, is_open, has_focus) = (own.clone(), is_open.clone(), has_focus.clone());
      ctx.create_timeout(slow, move || {
        if !own.hovered() && !has_focus.get_untracked() {
          set(&is_open, false);
        }
      })
    };
    ctx.on_effect({
      let (own, is_open) = (own.clone(), is_open.clone());
      move || match has_focus.get() {
        true => opens(),
        false if !own.hovered() => set(&is_open, false),
        false => {}
      }
    });
    let watching = Watching::default();
    watching.watches_only([&kept_clear.frame], {
      let (is_open, beside, kept_clear) = (is_open.clone(), beside.clone(), kept_clear.clone());
      move || {
        if is_open.get_untracked() {
          set(&beside, kept_clear.beside());
        }
      }
    });
    Self {
      own,
      is_open,
      waits_for_a_move: Arc::default(),
      comes: Arc::default(),
      opening,
      closing,
      kept_clear,
      beside,
      _watching: watching,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let explains = ctx.props::<Explains>().clone();
    self.opening.set_duration(match scrolls(&explains.command) {
      true => ctx.theme().durations().try_get(MotionDuration::Slower).unwrap_or_default(),
      false => TOOLTIP_DELAY,
    });
    let mut shown = self.hears(explains.holder.row(&explains.id));
    if let Some(said) = explains.said.clone().filter(|_| !scrolls(&explains.command)) {
      shown = shown.describe("a11y_description", said);
    }
    let (card, placement) = match self.is_open.get() {
      true => self.placed(ctx, &explains),
      false => (Element::new(), Placement::BottomStart),
    };
    let card = Overlay::new(card)
      .anchor(self.own.clone())
      .clear_of(self.kept_clear.frame.clone())
      .placement(placement)
      .collision(CollisionStrategy::Clamp)
      .open(self.is_open.clone())
      .dismiss_on_escape(true);
    shown.with_children(ctx.children().to_vec()).child(card)
  }
}

impl OverKeptClear {
  fn hears(&self, holds: Row) -> Row {
    let (is_open, waits_for_a_move) = (self.is_open.clone(), self.waits_for_a_move.clone());
    let (opening, closing) = (self.opening.clone(), self.closing.clone());
    hears(holds, &self.own, &self.comes, move |heard| {
      let is_open_now = is_open.get_untracked();
      match heard {
        Heard::Comes => {
          waits_for_a_move.store(false, Ordering::Relaxed);
          closing.cancel();
          if !is_open_now {
            opening.restart();
          }
        }
        Heard::IsReached => {
          closing.cancel();
          waits_for_a_move.store(!is_open_now, Ordering::Relaxed);
        }
        Heard::Moves => {
          if waits_for_a_move.swap(false, Ordering::Relaxed) && !is_open_now {
            opening.restart();
          }
        }
        Heard::Presses => {
          opening.cancel();
          waits_for_a_move.store(true, Ordering::Relaxed);
          set(&is_open, false);
        }
        Heard::Leaves => {
          opening.cancel();
          if is_open_now {
            closing.restart();
          }
        }
      }
    })
  }

  fn placed(&self, ctx: &mut Ctx, explains: &Explains) -> (Element, Placement) {
    let Beside { is_above, room, widest } = self.beside.get();
    let placement = match is_above {
      true => Placement::TopStart,
      false => Placement::BottomStart,
    };
    let (gap, is_low) = (Space::Sm.px(), room < LOW);
    let (card, inside, padding) = match scrolls(&explains.command) {
      true => long(explains, widest, is_low),
      false => small(ctx, explains, widest, is_low),
    };
    let highest = (room - 2.0 * (gap + padding)).max(0.0);
    let card = card
      .label(&explains.command)
      .placement(placement)
      .offset(gap)
      .style(HoverCardPart::Panel, |style| style.padding_y(padding))
      .child(
        inside
          .id(format!("card-{}", explains.id))
          .width(ALL)
          .max_height(highest),
      );
    let (comes, goes) = (self.closing.clone(), self.closing.clone());
    let card = Column::new()
      .on_mouse_enter(move || comes.cancel())
      .on_mouse_leave(move || goes.restart())
      .child(card);
    (card.into(), placement)
  }
}

fn long(explains: &Explains, widest: f32, is_low: bool) -> (HoverCard, Column, f32) {
  let (padding, between) = match is_low {
    true => (Space::Sm.px(), Space::Xs),
    false => (AROUND_A_CARD, Space::Md),
  };
  let said = explains.said.as_deref().map(|said| above(said, is_low));
  let inside = card_of(explains, said, between, true);
  (HoverCard::new().width(widest), inside, padding)
}

/// It looks like a tooltip, which can neither scroll nor take the pointer.
fn small(ctx: &mut Ctx, explains: &Explains, widest: f32, is_low: bool) -> (HoverCard, Column, f32) {
  let (command, said) = (&*explains.command, explains.said.as_deref());
  let caption = Type::Caption.wrapped();
  let mono = ctx.theme().typography_style(caption);
  let mono = TextStyle {
    font_family: Type::Code.style().font_family,
    color: ctx.theme().palette_color(Shade::Text),
    ..mono
  };
  let lines = command.lines().map(|line| (line, &mono));
  let said_style = Type::Caption.style();
  let needs = lines
    .chain(said.map(|said| (said, &said_style)))
    .map(|(line, style)| ctx.app_ref().measure_text(line, style).width)
    .fold(0.0, f32::max);
  let bar = if is_low { Space::Md.px() } else { 0.0 };
  let width = (needs.ceil() + 1.0 + 2.0 * Space::Sm.px() + bar).min(widest);
  let texts = Column::new()
    .width(ALL)
    .padding_right(bar)
    .spacing(Space::Xxs)
    .with_children(said.map(|said| above(said, is_low)))
    .child(Text::rich([RichTextSpan::new(command, mono)]));
  let inside = Column::new().child(scroll(texts).focusable(false).max_height(ALL));
  let card = HoverCard::new()
    .style(HoverCardPart::Root, |style| {
      style
        .enter(PartAnimation::new(FADE_IN, at_once(), MotionEasing::Enter))
        .exit(PartAnimation::new(FADE_OUT, at_once(), MotionEasing::Exit))
    })
    .style(HoverCardPart::Panel, |style| {
      style
        .width(Length::Auto)
        .max_width(width)
        .padding_x(Space::Sm)
        .radius(Radius::Md)
        .background(Shade::Raised)
        .shadow(Vec::new())
        .border(edge(Shade::Edge))
    });
  (card, inside, Space::Xs.px())
}

fn above(said: &str, is_low: bool) -> Text {
  let said = Text::new(said).variant(Type::Caption.wrapped());
  match is_low {
    true => said.nowrap().text_overflow(TextOverflow::Elipsis).max_width(ALL),
    false => said,
  }
}
