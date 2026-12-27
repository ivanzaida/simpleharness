use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, StreamEmitter};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{Opens, State, Thought, step};
use simpleharness_ui::theme::Space;

use super::{ALL, StepLineProps};
use crate::chat::transcript::stands;
use crate::known::{Fold, OpenChat};
use crate::story::{Key, Says, Thinking, ThoughtEnd, last_turn_is_over};

#[derive(Default)]
struct Hidden(bool);

fn open(chat: &OpenChat, thought: &Thinking) -> bool {
  match chat.fold(Key::Entry(thought.first)).get() {
    Fold::Open => true,
    Fold::Folded => false,
    Fold::AsItBegins => thought.end.is_none() && !chat.own::<Hidden>(Key::Entry(thought.turn)).with(|hidden| hidden.0),
  }
}

fn toggle(chat: &OpenChat, thought: &Thinking) {
  let was_open = open(chat, thought);
  if thought.end.is_none() {
    chat.own::<Hidden>(Key::Entry(thought.turn)).set(Hidden(was_open));
  }
  chat
    .fold(Key::Entry(thought.first))
    .set(if was_open { Fold::Folded } else { Fold::Open });
}

pub struct LiveThought {
  clock: Clock,
  press: Arc<dyn Fn() + Send + Sync>,
}

impl Component for LiveThought {
  type Props = OpenChat;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = ctx.props::<OpenChat>().clone();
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
    let chat = ctx.props::<OpenChat>().clone();
    let empty = || Column::new().width(ALL);
    let Some(thought) = chat.thinking.get() else {
      if chat.sending.get() && chat.lines.with(|lines| last_turn_is_over(lines)) && !chat.goes_later() {
        let line = step(
          "thinking",
          State::Running {
            since: self.clock.now(),
          },
          &Words::of(ctx).t("step.thinking"),
        )
        .counts(false);
        return stands(None, Space::Sm.px(), line);
      }
      return empty();
    };
    if thought.end.is_none() {
      let clock = self.clock.clone();
      let since = thought.since;
      let immediate = thought.immediate;
      ctx.stream(
        (since, immediate),
        move |(since, immediate), told: StreamEmitter<(), Infallible>| {
          let clock = clock.clone();
          async move {
            for delay in [if immediate { 0 } else { 300 }, 3000] {
              let at = since.saturating_add(delay);
              let left = at.saturating_sub(clock.now());
              if left > 0 {
                clock.after(Duration::from_millis(left)).await;
                told.emit(());
              }
            }
          }
        },
      );
      if !immediate && self.clock.now().saturating_sub(since) < 300 {
        return empty();
      }
    }
    let counts = self.clock.now().saturating_sub(thought.since) >= 3000;
    let line = draw(ctx, &chat, &thought, counts, self.press.clone());
    stands(None, Space::Sm.px(), line).padding_bottom(Space::Sm)
  }
}

pub struct Finished {
  press: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Finished {
  type Props = StepLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let props = ctx.props::<StepLineProps>();
    let fold: Signal<Fold> = props.chat.fold(props.line.key);
    Self {
      press: Arc::new(move || {
        fold.update(|state| *state = if *state == Fold::Open { Fold::Folded } else { Fold::Open });
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let StepLineProps { chat, line, .. } = ctx.props::<StepLineProps>().clone();
    let Says::Thought(thought) = &line.says else {
      return Column::new().into();
    };
    draw(ctx, &chat, thought, true, self.press.clone())
  }
}

fn draw(
  ctx: &mut Ctx,
  chat: &OpenChat,
  thought: &Thinking,
  counts: bool,
  press: Arc<dyn Fn() + Send + Sync>,
) -> Element {
  let words = Words::of(ctx);
  let id = format!("step-{}-thought", thought.first);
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
  if !thought.words.trim().is_empty() {
    let is_open = open(chat, thought);
    line = line.opens(Opens::Below { is_open }, press);
    if is_open {
      line = line.below(Thought {
        id: format!("{id}-words").into(),
        words: thought.words.clone(),
        moving: thought.end.is_none(),
      });
    }
  }
  line.into()
}
