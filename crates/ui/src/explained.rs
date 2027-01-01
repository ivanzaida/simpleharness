mod kept_clear;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement, Timeout};
use lurq::app::events::MouseEvent;
use lurq::app::theme::MotionDuration;
use lurq::components::{Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::text_style::FontWeight;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{FontFamily, HoverCard, TooltipPart};
use simpleharness_link::visible::written_out;

pub(crate) use self::kept_clear::KeptClear;
use self::kept_clear::OverKeptClear;
use crate::controls::{Scroll, focus, scroll, tip};
use crate::i18n::Words;
use crate::menu::is_same;
use crate::pane::{begin, from_the_left, joined};
use crate::signals::set;
use crate::theme::{Shade, Space, Type};
use crate::words::in_lines;
use crate::{approval, step, woken};

pub(crate) const WIDEST: f32 = 480.0;
const HIGHEST: f32 = 240.0;
const ALL: Dimension = Dimension::Pct(100.0);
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

  pub(crate) fn mount(&self, ctx: &mut Ctx, id: &str, holder: Holder, shown: impl Into<Element>) -> Element {
    let explains = Explains {
      id: id.into(),
      command: in_lines(&self.command).into(),
      said: Some(said(&Words::of(ctx), &self.agent, &self.says)),
      holder,
      only_if_cut: None,
    };
    explains.mount(ctx, shown.into())
  }
}

pub(crate) fn whole(ctx: &mut Ctx, id: &str, command: &str, holder: Holder, shown: Text) -> Element {
  let label = ctx.element_ref();
  let explains = Explains {
    id: id.into(),
    command: command.into(),
    said: None,
    holder,
    only_if_cut: (!command.contains('\n')).then(|| Label(label.clone())),
  };
  explains.mount(ctx, shown.ref_element(label).into())
}

#[derive(Clone, PartialEq)]
pub(crate) enum Holder {
  Asked { name: Arc<str> },
  Told { shown: Arc<str>, is_stop: bool },
  Woke { shown: Arc<str> },
}

impl Holder {
  fn row(&self, id: &str) -> Row {
    match self {
      Self::Asked { name } => approval::holder(id, name),
      Self::Told { shown, is_stop: true } => step::stop(id, shown, step::holder(shown)),
      Self::Told { shown, is_stop: false } => step::holder(shown),
      Self::Woke { shown } => step::stop(id, shown, woken::holder()),
    }
  }
}

#[derive(Clone)]
struct Label(ElementRef);

impl PartialEq for Label {
  fn eq(&self, other: &Self) -> bool {
    is_same(&self.0, &other.0)
  }
}

#[derive(Clone, PartialEq)]
struct Explains {
  id: Arc<str>,
  command: Arc<str>,
  said: Option<Arc<str>>,
  holder: Holder,
  only_if_cut: Option<Label>,
}

impl Explains {
  /// By its key, for the next command in the same place may come without words.
  fn mount(self, ctx: &mut Ctx, shown: Element) -> Element {
    let id = self.id.clone();
    match self.holder {
      Holder::Asked { .. } => {
        // lurq keeps the delay that a timer was made with, and a card that scrolls has another one.
        let key = format!("{id}-{}", scrolls(&self.command));
        ctx.mount_keyed_with::<OverKeptClear>(&key, self, vec![shown])
      }
      Holder::Told { .. } | Holder::Woke { .. } => ctx.mount_keyed_with::<Over>(&id, self, vec![shown]),
    }
  }
}

#[derive(Clone, Copy)]
enum Heard {
  Comes,
  /// By something that has moved or grown under it.
  IsReached,
  Moves,
  Presses,
  Leaves,
}

/// lurq says that the pointer has come also when something has moved or grown under it. Only one that has moved itself is told as
/// a move before that.
fn hears(holds: Row, own: &ElementRef, comes: &Arc<AtomicBool>, hears: impl Fn(Heard) + Send + Sync + 'static) -> Row {
  let hears = Arc::new(hears);
  let moves = {
    let (own, comes, hears) = (own.clone(), comes.clone(), hears.clone());
    move |_: MouseEvent| match own.hovered() {
      true => hears(Heard::Moves),
      false => comes.store(true, Ordering::Relaxed),
    }
  };
  let enters = {
    let (comes, hears) = (comes.clone(), hears.clone());
    move || {
      hears(match comes.swap(false, Ordering::Relaxed) {
        true => Heard::Comes,
        false => Heard::IsReached,
      })
    }
  };
  let presses = hears.clone();
  holds
    .ref_element(own.clone())
    .on_mouse_enter(enters)
    .on_mouse_move(moves)
    .on_mouse_down_passive(move |_: MouseEvent| presses(Heard::Presses))
    .on_mouse_leave(move || hears(Heard::Leaves))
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
  pointer: Signal<Pointer>,
  comes: Arc<AtomicBool>,
  moves_again: Timeout,
}

impl Component for Over {
  type Props = Explains;

  fn create(ctx: &mut Ctx) -> Self {
    let pointer = ctx.signal(Pointer::Moves);
    let delay = ctx.theme().durations().try_get(MotionDuration::Slower);
    let moves_again = {
      let pointer = pointer.clone();
      ctx.create_timeout(delay.unwrap_or_default(), move || set(&pointer, Pointer::Moves))
    };
    Self {
      own: ElementRef::new(),
      inside: ElementRef::new(),
      pointer,
      comes: Arc::default(),
      moves_again,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let explains = ctx.props::<Explains>().clone();
    let shown = self.hears(explains.holder.row(&explains.id));
    let shown = shown.with_children(ctx.children().to_vec());
    let is_quiet =
      self.pointer.get() != Pointer::Moves && !self.own.focus_visible_within() && !self.inside.focus_visible_within();
    let is_quiet = is_quiet.then_some(false);
    let command = &*explains.command;
    if scrolls(command) {
      let said = explains.said.as_deref();
      let said = said.map(|said| Text::new(said).variant(Type::Caption.wrapped()));
      let inside = card_of(&explains, said, Space::Md, false).ref_element(self.inside.clone());
      return beside(command, inside).force_open(is_quiet).mount(ctx, shown);
    }
    let tip = match &explains.said {
      Some(said) => tip(said)
        .note(command)
        .placement(Placement::TopStart)
        .style(TooltipPart::Label, |style| style.weight(FontWeight::Normal))
        .style(TooltipPart::Note, |style| {
          style.font_family(FontFamily::Mono).foreground(Shade::Text)
        }),
      None => tip(command).mono(true),
    };
    let tip = match &explains.only_if_cut {
      Some(Label(label)) => tip.when_cut(label),
      None => tip,
    };
    tip.max_width(WIDEST).force_open(is_quiet).mount(ctx, shown)
  }
}

impl Over {
  fn hears(&self, holds: Row) -> Row {
    let (pointer, moves_again) = (self.pointer.clone(), self.moves_again.clone());
    hears(holds, &self.own, &self.comes, move |heard| {
      match (heard, pointer.get_untracked()) {
        (Heard::Comes, _) => {
          moves_again.cancel();
          set(&pointer, Pointer::Moves);
        }
        (Heard::IsReached, before) => {
          moves_again.cancel();
          if before == Pointer::Moves {
            pointer.set(Pointer::Rests);
          }
        }
        (Heard::Moves, Pointer::Rests) => pointer.set(Pointer::Moves),
        // A hand is not still as it presses.
        (Heard::Moves, Pointer::Pressed) if !moves_again.is_active() => moves_again.restart(),
        (Heard::Presses, _) => {
          moves_again.cancel();
          set(&pointer, Pointer::Pressed);
        }
        (Heard::Moves | Heard::Leaves, _) => {}
      }
    })
  }
}

fn card_of(explains: &Explains, said: Option<Text>, between: Space, is_kept_clear: bool) -> Column {
  let command = &*explains.command;
  // Where the command is there whole besides, Tab does not stop at it once more.
  let all = all(&explains.id, command, command, true).focusable(!is_kept_clear);
  let all = match is_kept_clear {
    true => all.max_height(ALL),
    false => all,
  };
  let all = Column::new()
    .width(ALL)
    .flex_shrink(1.0)
    .min_height(0.0)
    .max_height(HIGHEST)
    .child(all);
  Column::new()
    .spacing(between)
    .with_children(said.map(|said| said.flex_shrink(0.0)))
    .child(all)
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

pub(crate) fn beside(says: &str, inside: impl Into<Element>) -> HoverCard {
  HoverCard::new()
    .label(says)
    .width(WIDEST)
    .placement(Placement::BottomStart)
    .child(inside)
}
