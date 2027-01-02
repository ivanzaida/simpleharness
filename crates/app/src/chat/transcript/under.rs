use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::commands::Command;
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::under_message::{self, Act, HIGH, Shows, UnderMessage};

use super::acts::Acts;
use crate::desk::Desk;
use crate::story::{Key, Line, Says};

pub const ROW_BELOW: f32 = Space::Sm.px() + HIGH;
pub const BETWEEN_BLOCKS: f32 = ROW_BELOW + Space::Sm.px();

const BEGINS: usize = 60;

#[derive(Clone, PartialEq)]
pub struct Under {
  pub head: Arc<Line>,
  pub words: Option<Arc<Line>>,
  pub at: u64,
}

impl Under {
  pub fn message(line: &Arc<Line>) -> Option<Self> {
    let Says::You { text, at, .. } = &line.says else {
      return None;
    };
    Some(Self {
      head: line.clone(),
      words: (!text.is_empty()).then(|| line.clone()),
      at: *at,
    })
  }

  pub fn id(&self) -> String {
    format!("under-{}", self.head.key)
  }
}

pub struct UnderRow {
  acts: Acts,
  is_pointed: Memo<bool>,
  is_drawn: Signal<bool>,
  drawn: Timeout,
  name_here: Option<Arc<str>>,
}

impl Component for UnderRow {
  type Props = Under;

  fn create(ctx: &mut Ctx) -> Self {
    let (head, is_drawn) = (ctx.props::<Under>().head.clone(), Signal::new(false));
    let drawn = {
      let is_drawn = is_drawn.clone();
      ctx.create_timeout(Duration::ZERO, move || set(&is_drawn, true))
    };
    Self {
      acts: Acts::new(ctx, &head),
      is_pointed: Pointed::of(ctx).is_on(ctx, head.key),
      is_drawn,
      drawn,
      name_here: Desk::of(ctx).known.name_here(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (of, words) = (ctx.props::<Under>().clone(), Words::of(ctx));
    let text = of.words.as_ref().and_then(|line| match &line.says {
      // As its bubble shows it.
      Says::You { text, .. } => Some(written_out(text)),
      Says::OwnMessage(own) => Some(written_out(&own.text)),
      Says::Text(text) => Some(Cow::Borrowed(&**text)),
      _ => None,
    });
    let begins = text.as_deref().map(begins).unwrap_or_default();
    let has_words = text.is_some();
    let copies = |label_read_out: Arc<str>| {
      text.map(|text| Act::Copies {
        label_read_out,
        text: text.into(),
      })
    };
    let (under, acts, is_edited) = match &of.head.says {
      Says::Agent { by, .. } => {
        let agent = written_out(&by.agent);
        let label = || [("agent", &*agent), ("begins", &begins)];
        let forks = has_words.then(|| words.t_args("transcript.new_chat_after_reply", label()));
        let copies = copies(words.t_args("transcript.copy_reply", label()));
        let row = copies.into_iter().chain([self.acts.fork(&words, forks)]);
        (under_message::Under::Reply, row.collect(), false)
      }
      Says::OwnMessage(own) => {
        let agent = written_out(&own.by.agent);
        let label = || [("agent", &*agent), ("begins", &begins)];
        // Whoever reads it elsewhere would take it for the word of the person.
        let copies = Act::Copies {
          label_read_out: words.t_args("transcript.copy_own_message", label()),
          text: words.t_args(
            "transcript.own_message_copied",
            [("agent", &*agent), ("words", &*written_out(&own.text))],
          ),
        };
        let begins_a_turn = (!own.is_meanwhile).then(|| {
          let forks = words.t_args("transcript.new_chat_before_own_message", label());
          let goes_back = words.t_args("transcript.go_back_before_own_message", label());
          [
            self.acts.fork(&words, Some(forks)),
            self.acts.go_back(&words, Some(goes_back)),
          ]
        });
        let row = [copies].into_iter().chain(begins_a_turn.into_iter().flatten());
        (under_message::Under::Reply, row.collect(), false)
      }
      Says::You { is_meanwhile: true, .. } => {
        let copies = copies(words.t_args("transcript.copy_message", [("begins", &begins)]));
        let row = copies.into_iter().collect();
        (under_message::Under::YourMessage, row, false)
      }
      _ => {
        let label = || [("begins", &begins)];
        let forks = has_words.then(|| words.t_args("transcript.new_chat_before_message", label()));
        let goes_back = has_words.then(|| words.t_args("transcript.go_back_before", label()));
        let edits = has_words.then(|| words.t_args("transcript.edit_message", label()));
        let copies = copies(words.t_args("transcript.copy_message", label()));
        // The runner lets nobody say another thing instead of a command that ran.
        let is_a_command = matches!(
          &of.head.says,
          Says::You {
            command: Some(Command::Script { .. }),
            ..
          }
        );
        let row = [
          Some(self.acts.fork(&words, forks)),
          Some(self.acts.go_back(&words, goes_back)),
          (!is_a_command).then(|| self.acts.edit(&words, edits)),
        ];
        (
          under_message::Under::YourMessage,
          row.into_iter().flatten().chain(copies).collect(),
          self.acts.is_edited(),
        )
      }
    };
    UnderMessage {
      id: of.id().into(),
      under,
      at: of.at,
      acts,
      sum: match &of.head.says {
        Says::Agent { sum, .. } => *sum,
        _ => None,
      },
      from: match &of.head.says {
        Says::You { device, .. } => device.clone().filter(|device| Some(device) != self.name_here.as_ref()),
        _ => None,
      },
      shows: match (self.is_pointed.get() || is_edited) && self.is_drawn.get() {
        true => Shows::Always,
        false => Shows::WithTheFocus,
      },
    }
  }

  fn after_layout(&self) {
    if !self.is_drawn.get_untracked() {
      self.drawn.start();
    }
  }
}

fn begins(text: &str) -> String {
  let line = text.trim_start().lines().next().unwrap_or_default().trim_end();
  match line.char_indices().nth(BEGINS) {
    Some((end, _)) => written_out(line[..end].trim_end()).into_owned() + "…",
    None => written_out(line).into_owned(),
  }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Part {
  pub of: Key,
  pub line: Option<Key>,
}

#[derive(Clone)]
pub struct Pointed {
  on: Signal<Option<Part>>,
  leaves: Timeout,
}

impl Pointed {
  pub fn new(ctx: &mut Ctx) -> Self {
    let on = Signal::new(None);
    let leaves = {
      let on = on.clone();
      ctx.create_timeout(Duration::ZERO, move || set(&on, None))
    };
    Self { on, leaves }
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    let provided = ctx.use_context::<Self>();
    provided.expect("the lines provide what the pointer is on")
  }

  fn is_on(&self, ctx: &mut Ctx, of: Key) -> Memo<bool> {
    let on = self.on.clone();
    ctx.memo(move || on.get().is_some_and(|part| part.of == of))
  }

  /// A line is left before the next one is entered, and both can be of one reply. So what is left is let go of only when no
  /// other line has been entered by the end of the turn.
  pub fn watches(&self, column: Column, part: Part) -> Column {
    let (pointed, leaves) = (self.clone(), self.leaves.clone());
    column
      .on_mouse_enter(move || {
        pointed.leaves.cancel();
        set(&pointed.on, Some(part));
      })
      .on_mouse_leave(move || leaves.restart())
  }

  /// What is no longer built does not hear that the pointer has left it.
  pub fn is_gone(&self, part: Part) {
    if self.on.get_untracked() == Some(part) {
      self.leaves.restart();
    }
  }
}
