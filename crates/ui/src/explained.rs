use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::{CollisionStrategy, Ctx, Placement, Timeout};
use lurq::app::events::MouseEvent;
use lurq::app::theme::{MotionDuration, MotionEasing};
use lurq::app::window::WindowHandle;
use lurq::components::{Column, Row, Text, TextOverflow};
use lurq::core::{ElementRect, ElementRef, Signal};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::{FontWeight, TextStyle};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{
  FADE_IN, FADE_OUT, FontFamily, HoverCard, HoverCardPart, Length, PartAnimation, TOOLTIP_DELAY, TooltipPart,
};
use simpleharness_link::visible::written_out;

use crate::controls::{Scroll, edge, focus, scroll, tip};
use crate::i18n::Words;
use crate::motion::at_once;
use crate::pane::{begin, from_the_left, joined};
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::in_lines;

pub(crate) const WIDEST: f32 = 480.0;
const HIGHEST: f32 = 240.0;
const ALL: Dimension = Dimension::Pct(100.0);
const AROUND_A_CARD: f32 = 16.0;
/// With less room all that is said of a command would leave none for the command.
const LOW: f32 = 160.0;
/// What is longer than this has to scroll to be seen whole, which a tooltip cannot.
const MOST_IN_TIP: usize = 600;
const MOST_LINES: usize = 12;
/// In letters. With more an agent could push its own command out of sight.
const MOST_SAID: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Explained {
  pub command: String,
  pub agent: String,
  /// It can be wrong, so it is never shown without the command.
  pub says: String,
}

impl Explained {
  pub(crate) fn says_in_one_line(&self) -> String {
    let words = self.says.split_whitespace().collect::<Vec<_>>().join(" ");
    begin(&words, MOST_SAID)
  }

  /// Tab goes on into a command that has to be scrolled, unless `is_there_whole` already.
  pub(crate) fn mount(
    &self,
    ctx: &mut Ctx,
    id: &str,
    is_there_whole: bool,
    holds: impl Fn() -> Row + Send + Sync + 'static,
    shown: impl Into<Element>,
  ) -> Element {
    let explains = Explains {
      id: id.into(),
      command: in_lines(&self.command).into(),
      said: Some(said(&Words::of(ctx), &self.agent, &self.says)),
      is_there_whole,
      holds: Arc::new(holds),
    };
    // By its key, for the next command in the same place may come without words.
    ctx.mount_keyed_with::<Over>(id, explains, vec![shown.into()])
  }
}

pub(crate) fn whole(
  ctx: &mut Ctx,
  id: &str,
  command: &str,
  holds: impl Fn() -> Row + Send + Sync + 'static,
  shown: impl Into<Element>,
) -> Element {
  let explains = Explains {
    id: id.into(),
    command: command.into(),
    said: None,
    is_there_whole: false,
    holds: Arc::new(holds),
  };
  ctx.mount_keyed_with::<Over>(id, explains, vec![shown.into()])
}

#[derive(Clone)]
struct Explains {
  id: Arc<str>,
  command: Arc<str>,
  said: Option<Arc<str>>,
  is_there_whole: bool,
  holds: Arc<dyn Fn() -> Row + Send + Sync>,
}

/// It renders with each render of what holds it anyway, for it has children.
impl PartialEq for Explains {
  fn eq(&self, _: &Self) -> bool {
    false
  }
}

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

  fn beside(&self, command: ElementRect) -> Beside {
    let frame = self.frame.bounds();
    let end = frame.y + frame.height;
    let above = frame.y - height::TITLE_BAR;
    let window = self.window.info();
    let below = window.logical_height() - end;
    let is_above = above > below;
    Beside {
      is_above,
      room: above.max(below).max(0.0),
      widest: WIDEST.min(window.logical_width()),
      away: match is_above {
        true => command.y - frame.y,
        false => end - command.y - command.height,
      },
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Beside {
  is_above: bool,
  room: f32,
  widest: f32,
  /// Below zero for a command that is scrolled past the edge.
  away: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pointer {
  Moves,
  Rests,
  Pressed,
}

struct Over {
  own: ElementRef,
  inside: ElementRef,
  high_inside: Signal<f32>,
  pointer: Signal<Pointer>,
  comes: Arc<AtomicBool>,
  moves_again: Timeout,
  kept_clear: Option<KeptClear>,
  beside: Signal<Beside>,
  measures: Arc<dyn Fn() + Send + Sync>,
  _watching: Watching,
}

impl Component for Over {
  type Props = Explains;

  fn create(ctx: &mut Ctx) -> Self {
    let (own, pointer) = (ElementRef::new(), ctx.signal(Pointer::Moves));
    let delay = ctx.theme().durations().try_get(MotionDuration::Slower);
    let delay = delay.unwrap_or_default();
    let moves_again = {
      let pointer = pointer.clone();
      ctx.create_timeout(delay, move || set(&pointer, Pointer::Moves))
    };
    let (kept_clear, beside) = (ctx.use_context::<KeptClear>(), ctx.signal(Beside::default()));
    let measures: Arc<dyn Fn() + Send + Sync> = {
      let (own, kept_clear, beside) = (own.clone(), kept_clear.clone(), beside.clone());
      Arc::new(move || {
        if let Some(kept_clear) = &kept_clear {
          set(&beside, kept_clear.beside(own.bounds()));
        }
      })
    };
    let watching = Watching::default();
    if let Some(kept_clear) = &kept_clear {
      let has_focus = own.focus_visible_within_signal();
      ctx.on_effect({
        let (measures, has_focus) = (measures.clone(), has_focus.clone());
        move || {
          if has_focus.get() {
            measures();
          }
        }
      });
      watching.watches_only([&own, &kept_clear.frame], {
        let (own, measures) = (own.clone(), measures.clone());
        move || {
          if own.hovered() || has_focus.get_untracked() {
            measures();
          }
        }
      });
    }
    let (inside, high_inside) = (ElementRef::new(), ctx.signal(0.0));
    inside.observe_rect_before_paint({
      let high_inside = high_inside.clone();
      move |inside| set(&high_inside, inside.height)
    });
    Self {
      own,
      inside,
      high_inside,
      pointer,
      comes: Arc::default(),
      moves_again,
      kept_clear,
      beside,
      measures,
      _watching: watching,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Explains {
      id,
      command,
      said,
      is_there_whole,
      holds,
    } = ctx.props::<Explains>().clone();
    let shown = self.hears(holds()).with_children(ctx.children().to_vec());
    let is_quiet =
      self.pointer.get() != Pointer::Moves && !self.own.focus_visible_within() && !self.inside.focus_visible_within();
    let is_quiet = is_quiet.then_some(false);
    let has_to_scroll = scrolls(&command);
    if !has_to_scroll && self.kept_clear.is_none() {
      return tip(said.as_deref().unwrap_or_default())
        .note(&command)
        .placement(Placement::TopStart)
        .max_width(WIDEST)
        .force_open(is_quiet)
        .style(TooltipPart::Label, |style| style.weight(FontWeight::Normal))
        .style(TooltipPart::Note, |style| {
          style.font_family(FontFamily::Mono).foreground(Shade::Text)
        })
        .mount(ctx, shown);
    }
    let card = match has_to_scroll {
      true => self.card(&id, &command, said.as_deref(), !is_there_whole),
      false => self
        .small(ctx, &id, &command, said.as_deref())
        .open_delay(TOOLTIP_DELAY),
    };
    let shown = match said.filter(|_| !has_to_scroll) {
      Some(said) => shown.describe("a11y_description", said),
      None => shown,
    };
    card.force_open(is_quiet).mount(ctx, shown)
  }
}

impl Over {
  /// lurq says that the pointer has come also when something has moved or grown under it. Only one that has moved itself is
  /// told as a move before that.
  fn hears(&self, holds: Row) -> Row {
    let moves = {
      let (own, comes) = (self.own.clone(), self.comes.clone());
      let (pointer, moves_again) = (self.pointer.clone(), self.moves_again.clone());
      move |_: MouseEvent| {
        if !own.hovered() {
          comes.store(true, Ordering::Relaxed);
          return;
        }
        match pointer.get_untracked() {
          Pointer::Moves => {}
          Pointer::Rests => pointer.set(Pointer::Moves),
          // A hand is not still as it presses.
          Pointer::Pressed if !moves_again.is_active() => moves_again.restart(),
          Pointer::Pressed => {}
        }
      }
    };
    let enters = {
      let (pointer, comes) = (self.pointer.clone(), self.comes.clone());
      let (moves_again, measures) = (self.moves_again.clone(), self.measures.clone());
      move || {
        moves_again.cancel();
        measures();
        if comes.swap(false, Ordering::Relaxed) {
          set(&pointer, Pointer::Moves);
        } else if pointer.get_untracked() == Pointer::Moves {
          pointer.set(Pointer::Rests);
        }
      }
    };
    let presses = {
      let (pointer, moves_again) = (self.pointer.clone(), self.moves_again.clone());
      move |_: MouseEvent| {
        moves_again.cancel();
        set(&pointer, Pointer::Pressed);
      }
    };
    holds
      .ref_element(self.own.clone())
      .on_mouse_enter(enters)
      .on_mouse_move(moves)
      .on_mouse_down_passive(presses)
  }

  fn card(&self, id: &str, command: &str, said: Option<&str>, focusable: bool) -> HoverCard {
    let is_low = self.is_low();
    let (padding, between) = match is_low {
      true => (Space::Sm.px(), Space::Xs),
      false => (AROUND_A_CARD, Space::Md),
    };
    let said = said.map(|said| above(said, is_low).flex_shrink(0.0));
    let all = all(id, command, command, true).focusable(focusable);
    let all = match self.kept_clear {
      Some(_) => all.max_height(ALL),
      None => all,
    };
    let all = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .min_height(0.0)
      .max_height(HIGHEST)
      .child(all);
    let inside = Column::new().spacing(between).with_children(said).child(all);
    self.placed(id, command, inside, padding)
  }

  fn is_low(&self) -> bool {
    self.kept_clear.is_some() && self.beside.get().room < LOW
  }

  /// It looks like a tooltip, which can neither scroll nor stand clear of something.
  fn small(&self, ctx: &mut Ctx, id: &str, command: &str, said: Option<&str>) -> HoverCard {
    let caption = Type::Caption.wrapped();
    let mono = ctx.theme().typography_style(caption);
    let mono = TextStyle {
      font_family: Type::Code.style().font_family,
      color: ctx.theme().palette_color(Shade::Text),
      ..mono
    };
    let lines = command.lines().map(|line| (line, &mono));
    let said_style = Type::Caption.style();
    let widest = lines
      .chain(said.map(|said| (said, &said_style)))
      .map(|(line, style)| ctx.app_ref().measure_text(line, style).width)
      .fold(0.0, f32::max);
    let is_low = self.is_low();
    let bar = if is_low { Space::Md.px() } else { 0.0 };
    let width = (widest.ceil() + 1.0 + 2.0 * Space::Sm.px() + bar).min(self.beside.get().widest);
    let command_in_mono = Text::rich([RichTextSpan::new(command, mono)]);
    let texts = Column::new()
      .width(ALL)
      .padding_right(bar)
      .spacing(Space::Xxs)
      .with_children(said.map(|said| above(said, is_low)))
      .child(command_in_mono);
    let inside = Column::new().child(scroll(texts).focusable(false).max_height(ALL));
    self
      .placed(id, command, inside, Space::Xs.px())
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
      })
  }

  fn placed(&self, id: &str, command: &str, inside: Column, padding: f32) -> HoverCard {
    let card = HoverCard::new().label(command).width(WIDEST);
    let inside = inside
      .id(format!("card-{id}"))
      .width(ALL)
      .ref_element(self.inside.clone());
    if self.kept_clear.is_none() {
      return card.placement(Placement::BottomStart).child(inside);
    }
    let Beside {
      is_above,
      room,
      widest,
      away,
    } = self.beside.get();
    let gap = Space::Sm.px();
    let is_scrolled = away < 0.0;
    let highest = (room - 2.0 * (gap + padding)).max(0.0);
    let card = card
      .placement(match is_above {
        true => Placement::TopStart,
        false => Placement::BottomStart,
      })
      .collision(CollisionStrategy::Clamp)
      .offset(away.max(0.0) + gap)
      // Else what lies between the two could not be pressed.
      .pass_through(is_scrolled || away > gap)
      .width(widest)
      .style(HoverCardPart::Panel, |style| style.padding_y(padding))
      .child(inside.max_height(highest));
    if !is_scrolled {
      return card;
    }
    // lurq places it by the whole command, which can end far away from what is seen of that, and takes its middle for that of
    // what it is about, and so the wrong side. So it takes all the room, and says on both sides what is free.
    let free = (room - self.high_inside.get() - 2.0 * padding - gap).max(gap);
    let (above, below) = if is_above { (free, gap) } else { (gap, free) };
    card.style(HoverCardPart::Root, |style| {
      style.padding_top(above).padding_bottom(below)
    })
  }
}

fn above(said: &str, is_low: bool) -> Text {
  let said = Text::new(said).variant(Type::Caption.wrapped());
  match is_low {
    true => said.nowrap().text_overflow(TextOverflow::Elipsis).max_width(ALL),
    false => said,
  }
}

pub(crate) fn said(words: &Words, agent: &str, says: &str) -> Arc<str> {
  let (agent, says) = (written_out(agent), begin(&joined(says), MOST_SAID));
  let said = words.t_args("words.agent_says", [("agent", &*agent), ("words", &*says)]);
  from_the_left(said.to_string()).into()
}

pub(crate) fn scrolls(says: &str) -> bool {
  says.chars().count() > MOST_IN_TIP || says.lines().count() > MOST_LINES
}

pub(crate) fn all(id: &str, name: &str, says: &str, is_code: bool) -> Scroll {
  let of = if is_code { Type::Code } else { Type::Label };
  let all = Text::new(says).variant(of.wrapped()).selectable(true);
  let all = all.id(format!("whole-{id}-says"));
  let ring_around_the_text = focus().offset(Space::Xs.px());
  // The bar lies over what it scrolls.
  scroll(
    Column::new()
      .width(Dimension::Pct(100.0))
      .padding_right(Space::Md)
      .child(all),
  )
  .id(format!("whole-{id}"))
  .label(name)
  .max_height(HIGHEST)
  .with_other_focus_ring(ring_around_the_text)
}

pub(crate) fn card(says: &str, all: Scroll) -> HoverCard {
  HoverCard::new()
    .label(says)
    .width(WIDEST)
    .placement(Placement::BottomStart)
    .child(all)
}
