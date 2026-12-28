use std::convert::Infallible;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, StreamEmitter};
use lurq::components::Column;
use lurq::core::ElementRef;
use lurq::node::Element;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{Opens, State, Thought, step};
use simpleharness_ui::theme::Space;
use tokio_util::task::AbortOnDropHandle;

use super::ALL;
use crate::chat::transcript::reading::Reading;
use crate::chat::transcript::{BETWEEN_BLOCKS, stands};
use crate::desk::Desk;
use crate::known::{Fold, OpenChat};
use crate::story::{Key, Thinking, ThoughtEnd};

#[derive(Default)]
struct Hidden(bool);

/// One for all thoughts of a chat, for a memo hears only what its first run has read.
#[derive(Default)]
struct Changes(u64);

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

fn has_words(thought: &Thinking) -> bool {
  !thought.words.trim().is_empty()
}

fn shown_at(thought: &Thinking) -> u64 {
  match (thought.end, thought.gap_since) {
    (None, Some(at)) => at.saturating_add(300),
    _ => 0,
  }
}

pub fn live(chat: &OpenChat, clock: &Clock) -> Option<Thinking> {
  hears_changes(chat);
  let thought = chat.thinking.get()?;
  (has_words(&thought) && clock.now() >= shown_at(&thought)).then_some(thought)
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
      false => reading.opens_thought(element, thought.first, thought.end.is_none()),
    }
  }
  if thought.end.is_none() {
    chat.own::<Hidden>(Key::Entry(thought.turn)).set(Hidden(was_open));
  }
  chat
    .fold(Key::Entry(thought.first))
    .set(if was_open { Fold::Folded } else { Fold::Open });
  tells_change(chat);
}

#[derive(Clone, PartialEq)]
pub struct LiveThoughtProps {
  pub chat: OpenChat,
  /// Without words it stands at the end of the chat, in a row that is there anyway.
  pub has_row: bool,
}

/// Has the rows of a thought come after a gap. A row that waits for this itself could be out of view and so not be there.
pub fn waits_for_gaps(ctx: &mut Ctx, desk: &Desk, chat: &OpenChat) {
  let waiting = Mutex::new((0, None));
  let waits = {
    let (desk, chat) = (desk.clone(), chat.clone());
    move |thought: &Option<Thinking>| {
      let shown_at = thought.as_ref().map_or(0, shown_at);
      let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
      if waiting.0 == shown_at {
        return;
      }
      let task = (shown_at > 0).then(|| {
        let left = shown_at.saturating_sub(desk.clock.now());
        let (moment, chat) = (desk.clock.after(Duration::from_millis(left)), chat.clone());
        AbortOnDropHandle::new(desk.runtime().spawn(async move {
          moment.await;
          tells_change(&chat);
        }))
      });
      *waiting = (shown_at, task);
    }
  };
  waits(&chat.thinking.get_untracked());
  ctx.watch(&chat.thinking, waits);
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
      let number = reading.step(key, &element, of.nested, true);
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

pub struct LiveThought {
  clock: Clock,
  element: ElementRef,
  press: Arc<dyn Fn() + Send + Sync>,
}

impl Component for LiveThought {
  type Props = LiveThoughtProps;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = ctx.props::<LiveThoughtProps>().chat.clone();
    let (element, reading) = (ElementRef::new(), ctx.use_context::<Reading>());
    let press = {
      let element = element.clone();
      Arc::new(move || {
        if let Some(thought) = chat.thinking.get_untracked() {
          toggle(&chat, &thought, reading.as_ref(), &element, false);
        }
      })
    };
    Self {
      element,
      clock: Clock::of(ctx),
      press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LiveThoughtProps { chat, has_row } = ctx.props::<LiveThoughtProps>().clone();
    let empty = || Column::new().width(ALL);
    let Some(thought) = chat.thinking.get() else {
      return empty();
    };
    if thought.end.is_none() {
      let clock = self.clock.clone();
      let show_at = shown_at(&thought);
      let count_at = thought.since.saturating_add(3000);
      ctx.stream(
        (show_at, count_at),
        move |(show_at, count_at), told: StreamEmitter<(), Infallible>| {
          let clock = clock.clone();
          async move {
            for at in [show_at, count_at] {
              let left = at.saturating_sub(clock.now());
              if left > 0 {
                clock.after(Duration::from_millis(left)).await;
                told.emit(());
              }
            }
          }
        },
      );
      if self.clock.now() < show_at {
        return empty();
      }
    }
    if has_words(&thought) != has_row {
      return empty();
    }
    let counts = self.clock.now().saturating_sub(thought.since) >= 3000;
    let line = Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(self.element.clone())
      .child(draw(ctx, &chat, &thought, counts, false, self.press.clone()));
    let line = stands(None, Space::Sm.px(), line);
    match has_row {
      true => line,
      false => line.padding_bottom(BETWEEN_BLOCKS),
    }
  }
}

pub(super) fn draw(
  ctx: &mut Ctx,
  chat: &OpenChat,
  thought: &Thinking,
  counts: bool,
  with_words: bool,
  press: Arc<dyn Fn() + Send + Sync>,
) -> Element {
  let words = Words::of(ctx);
  let id = format!("step-{}", thought.first);
  let mut line = match thought.end {
    None => step(&*id, State::Running { since: thought.since }, &words.t("step.thinking")).counts(counts),
    Some((at, end)) => {
      let time = words.took(at.saturating_sub(thought.since));
      let note = match end {
        ThoughtEnd::Done => time,
        ThoughtEnd::Stopped => words.t_args("step.stopped", [("time", time)]),
        ThoughtEnd::Interrupted => words.t_args("step.interrupted", [("time", time)]),
      };
      step(&*id, State::Done { after: None }, &words.t("step.thought")).result(Some(note.to_string()))
    }
  };
  if has_words(thought) {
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
  }
  line.into()
}
