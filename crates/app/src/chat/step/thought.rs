use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::animation::Transition;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::step::{Opens, State, Thought, step};

use super::ALL;
use crate::chat::transcript::ROW_OF_A_STEP;
use crate::chat::transcript::reading::Reading;
use crate::known::{Fold, OpenChat};
use crate::story::{Key, Line, Thinking, ThoughtEnd, thought_in};

const FOLDS_IN: Duration = Duration::from_millis(160);

#[derive(Default)]
struct Hidden(bool);

/// One for all thoughts of a chat, for a memo hears only what its first run has read.
#[derive(Default)]
struct Changes(u64);

/// Those that were over while one read further up. They fold once one is back at the end.
#[derive(Clone, Default, PartialEq)]
pub struct Held(pub Arc<[Thinking]>);

/// Those that one has opened in a line of their own. They keep it next to a folded line that they go into.
#[derive(Clone, Default, PartialEq)]
pub struct Beside(pub Arc<[u64]>);

#[derive(Clone, Copy, Default, PartialEq)]
struct Folds(Option<f32>);

pub fn hears_changes(chat: &OpenChat) {
  chat.own::<Changes>(Key::Entry(0)).with(|_| ());
}

fn tells_change(chat: &OpenChat) {
  chat
    .own::<Changes>(Key::Entry(0))
    .update(|changes| changes.0 = changes.0.wrapping_add(1));
}

pub fn is_open(chat: &OpenChat, thought: &Thinking) -> bool {
  hears_changes(chat);
  match chat.fold(Key::Entry(thought.first)).get_untracked() {
    Fold::Open => true,
    Fold::Folded => false,
    Fold::AsItBegins => {
      let hidden = chat.own::<Hidden>(Key::Entry(thought.turn));
      thought.end.is_none() && !hidden.with_untracked(|hidden| hidden.0)
    }
  }
}

pub fn held(chat: &OpenChat) -> Signal<Held> {
  chat.own(Key::Entry(0))
}

pub fn beside(chat: &OpenChat) -> Signal<Beside> {
  chat.own(Key::Entry(0))
}

pub fn goes_beside(chat: &OpenChat, thought: u64) {
  let Beside(all) = beside(chat).get_untracked();
  if !all.contains(&thought) {
    beside(chat).set(Beside(all.iter().copied().chain([thought]).collect()));
  }
}

/// Whoever presses the line that they went into has them in there from then on.
pub fn goes_inside(chat: &OpenChat, lines: &[Arc<Line>]) {
  let Beside(all) = beside(chat).get_untracked();
  let is_in = |thought: &&u64| lines.iter().any(|line| thought_in(line, **thought).is_some());
  let left: Arc<[u64]> = all.iter().filter(|thought| !is_in(thought)).copied().collect();
  set(&beside(chat), Beside(left));
}

fn has_words(thought: &Thinking) -> bool {
  !thought.words.trim().is_empty()
}

pub(super) fn toggle(
  chat: &OpenChat,
  thought: &Thinking,
  reading: Option<&Reading>,
  element: &ElementRef,
  nested: bool,
) {
  let was_open = is_open(chat, thought);
  if let Some(reading) = reading {
    match was_open {
      true => reading.folds_thought(thought.first),
      false if nested => reading.opens(element),
      false => reading.opens_thought(element, thought.first),
    }
  }
  turns(chat, thought, was_open);
}

/// The words stand above the line that was pressed, which stays under the pointer.
pub fn toggle_live(chat: &OpenChat, thought: &Thinking, reading: Option<&Reading>, line: &ElementRef) {
  let was_open = is_open(chat, thought);
  if let Some(reading) = reading {
    reading.stays(line);
  }
  chat.own::<Hidden>(Key::Entry(thought.turn)).set(Hidden(was_open));
  turns(chat, thought, was_open);
}

/// Once there are steps, a press on the line at work opens those.
pub fn folds_live(chat: &OpenChat, first: u64, reading: &Reading) {
  let live = chat.thinking.get_untracked().filter(|thought| thought.first == first);
  if let Some(thought) = live.filter(|thought| is_open(chat, thought)) {
    reading.folds_thought(first);
    chat.own::<Hidden>(Key::Entry(thought.turn)).set(Hidden(true));
    turns(chat, &thought, true);
  }
}

fn turns(chat: &OpenChat, thought: &Thinking, was_open: bool) {
  chat
    .fold(Key::Entry(thought.first))
    .set(if was_open { Fold::Folded } else { Fold::Open });
  tells_change(chat);
}

/// Has the words of a thought go gently once it is over, and not at all while one reads further up.
pub fn folds_when_over(ctx: &mut Ctx, chat: &OpenChat, reading: &Reading) {
  let told = Mutex::new(chat.thinking.get_untracked());
  let is_still = {
    let theme = ctx.theme().clone();
    move || theme.reduced_motion()
  };
  let folds = {
    let (chat, reading) = (chat.clone(), reading.clone());
    move |thought: &Thinking| {
      let high = reading.height_of_words(thought.first) - ROW_OF_A_STEP;
      let high = high.min(reading.scrolled().region.height());
      if high > 0.0 && !is_still() {
        set(&chat.own(Key::Entry(thought.first)), Folds(Some(high)));
      }
    }
  };
  let folds = Arc::new(folds);
  {
    let (chat, reading, folds) = (chat.clone(), reading.clone(), folds.clone());
    ctx.watch(&chat.thinking.clone(), move |now| {
      let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
      let before = std::mem::replace(&mut *told, now.clone());
      let is_over = |thought: &Thinking| now.as_ref().is_none_or(|now| now.first != thought.first);
      let Some(before) = before.filter(is_over) else { return };
      if !is_open(&chat, &before) || chat.fold(Key::Entry(before.first)).get_untracked() == Fold::Open {
        return;
      }
      let Some(thought) = chat.lines.with_untracked(|lines| {
        lines
          .iter()
          .rev()
          .find_map(|line| thought_in(line, before.first))
          .cloned()
      }) else {
        return;
      };
      if reading.is_away().get_untracked() {
        held(&chat).update(|held| held.0 = held.0.iter().cloned().chain([thought]).collect());
      } else {
        folds(&thought);
      }
    });
  }
  let chat = chat.clone();
  ctx.watch(&reading.is_away().clone(), move |is_away| {
    let Held(all) = held(&chat).get_untracked();
    if !is_away && !all.is_empty() {
      if let Some(last) = all.last() {
        folds(last);
      }
      held(&chat).set(Held::default());
    }
  });
}

#[derive(Clone, PartialEq)]
pub struct ThoughtPart {
  pub thought: u64,
  pub part: usize,
  pub words: Arc<str>,
  pub nested: bool,
}

impl From<ThoughtPart> for Element {
  fn from(part: ThoughtPart) -> Self {
    Element::component_keyed::<ThoughtPartRow>(part.part.to_string(), part)
  }
}

struct ThoughtPartRow {
  element: ElementRef,
  placed: Option<(Reading, Key, u64)>,
}

impl Component for ThoughtPartRow {
  type Props = ThoughtPart;

  fn create(ctx: &mut Ctx) -> Self {
    let of = ctx.props::<ThoughtPart>().clone();
    let (element, key) = (ElementRef::new(), Key::Thought(of.thought, of.part));
    let placed = ctx.use_context::<Reading>().map(|reading| {
      let number = reading.step(key, &element, of.nested, false, true);
      (reading, key, number)
    });
    Self { element, placed }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<ThoughtPart>();
    let thought = Thought {
      id: format!("step-{}", Key::Thought(of.thought, of.part)).into(),
      words: of.words.clone(),
    };
    Column::new()
      .width(ALL)
      .ref_element(self.element.clone())
      .child(thought)
  }

  fn on_unmounted(&self) {
    if let Some((reading, key, number)) = &self.placed {
      reading.leaves(*key, *number);
    }
  }
}

pub(super) fn draw(
  ctx: &mut Ctx,
  chat: &OpenChat,
  thought: &Thinking,
  with_words: bool,
  press: Arc<dyn Fn() + Send + Sync>,
) -> Element {
  let words = Words::of(ctx);
  let (at, end) = thought.end.unwrap_or((thought.since, ThoughtEnd::Done));
  let time = words.took(at.saturating_sub(thought.since));
  let note = match end {
    ThoughtEnd::Done => time,
    ThoughtEnd::Stopped => words.t_args("step.stopped", [("time", time)]),
    ThoughtEnd::Interrupted => words.t_args("step.interrupted", [("time", time)]),
  };
  let mut line = step(
    format!("step-{}", thought.first),
    State::Done { after: None },
    &words.t("step.thought"),
  )
  .result(Some(note.to_string()));
  if !has_words(thought) {
    return line.into();
  }
  let is_open = is_open(chat, thought);
  line = line.opens(Opens::Below { is_open }, press);
  if is_open && with_words {
    let parts = Thought::parts_of(&thought.words).enumerate().map(|(part, words)| {
      Element::from(ThoughtPart {
        thought: thought.first,
        part,
        words: words.into(),
        nested: true,
      })
    });
    line = line.below(Column::new().width(ALL).with_children(parts));
  }
  let folds = chat.own::<Folds>(Key::Entry(thought.first));
  let Folds(Some(high)) = folds.get() else {
    return line.into();
  };
  let words = Thought::parts_of(&thought.words).last().unwrap_or_default().into();
  let folds = FoldsAwayProps { folds, words, high };
  Column::new()
    .width(ALL)
    .overflow_visible()
    .child(line)
    .child(ctx.mount_keyed::<FoldsAway>("folds", folds))
    .into()
}

#[derive(Clone)]
struct FoldsAwayProps {
  folds: Signal<Folds>,
  words: Arc<str>,
  high: f32,
}

impl PartialEq for FoldsAwayProps {
  fn eq(&self, other: &Self) -> bool {
    self.high == other.high && self.words == other.words
  }
}

struct FoldsAway {
  is_going: Signal<bool>,
  goes: Timeout,
  is_gone: Timeout,
}

impl Component for FoldsAway {
  type Props = FoldsAwayProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (is_going, folds) = (ctx.signal(false), ctx.props::<FoldsAwayProps>().folds.clone());
    let is_gone = ctx.create_timeout(FOLDS_IN, move || set(&folds, Folds(None)));
    let goes = {
      let (is_going, is_gone) = (is_going.clone(), is_gone.clone());
      ctx.create_timeout(Duration::ZERO, move || {
        set(&is_going, true);
        is_gone.start();
      })
    };
    Self {
      is_going,
      goes,
      is_gone,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let FoldsAwayProps { words, high, .. } = ctx.props::<FoldsAwayProps>().clone();
    let id = "folds-away".into();
    Column::new()
      .width(ALL)
      .height(if self.is_going.get() { 0.0 } else { high })
      .transition(Transition::height().duration(FOLDS_IN))
      .justify(Justify::End)
      .clip()
      .pointer_events_none()
      .child(Column::new().width(ALL).flex_shrink(0.0).child(Thought { id, words }))
  }

  fn after_layout(&self) {
    if !self.is_going.get_untracked() && !self.is_gone.is_active() {
      self.goes.start();
    }
  }
}
