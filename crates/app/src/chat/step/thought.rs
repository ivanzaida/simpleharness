use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, StreamEmitter};
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{Opens, State, Thought, parts_of_thought, step};
use simpleharness_ui::theme::Space;

use super::ALL;
use crate::chat::transcript::{BETWEEN_BLOCKS, stands};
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

/// The thought that still comes, once it has words and so rows of its own.
pub fn live(chat: &OpenChat, clock: &Clock) -> Option<Thinking> {
  hears_changes(chat);
  let thought = chat.thinking.get()?;
  (has_words(&thought) && clock.now() >= shown_at(&thought)).then_some(thought)
}

pub(super) fn toggle(chat: &OpenChat, thought: &Thinking) {
  let was_open = is_open(chat, thought);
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

pub struct LiveThought {
  clock: Clock,
  press: Arc<dyn Fn() + Send + Sync>,
}

impl Component for LiveThought {
  type Props = LiveThoughtProps;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = ctx.props::<LiveThoughtProps>().chat.clone();
    let press = Arc::new(move || {
      if let Some(thought) = chat.thinking.get_untracked() {
        toggle(&chat, &thought);
      }
    });
    Self {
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
      let (clock, of) = (self.clock.clone(), chat.clone());
      let show_at = shown_at(&thought);
      let count_at = thought.since.saturating_add(3000);
      ctx.stream(
        (show_at, count_at),
        move |(show_at, count_at), told: StreamEmitter<(), Infallible>| {
          let (clock, of) = (clock.clone(), of.clone());
          async move {
            for at in [show_at, count_at] {
              let left = at.saturating_sub(clock.now());
              if left > 0 {
                clock.after(Duration::from_millis(left)).await;
                told.emit(());
                if at == show_at {
                  tells_change(&of);
                }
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
    let line = stands(
      None,
      Space::Sm.px(),
      draw(ctx, &chat, &thought, counts, false, self.press.clone()),
    );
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
      let parts = parts_of_thought(&thought.words).enumerate().map(|(part, words)| {
        Element::from(Thought {
          id: id_of_part(thought.first, part),
          words: words.into(),
        })
      });
      line = line.below(Column::new().width(ALL).with_children(parts));
    }
  }
  line.into()
}

pub fn id_of_part(thought: u64, part: usize) -> Arc<str> {
  format!("step-{}", Key::Thought(thought, part)).into()
}
