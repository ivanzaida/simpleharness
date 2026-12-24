use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::{Column, Row};
use lurq::core::{Memo, Signal};
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::under_message::{self, Act, UnderMessage};

use super::acts::Acts;
use crate::story::{Key, Line, Says};

const BEGINS: usize = 60;

#[derive(Clone, PartialEq)]
pub struct Under {
  pub head: Arc<Line>,
  pub words: Option<Arc<Line>>,
  pub at: u64,
  pub stays: bool,
}

impl Under {
  pub fn id(&self) -> String {
    format!("under-{}", self.head.key)
  }

  pub fn shown(&self, words: &Words, is_pointed: bool, acts: &Acts) -> Row {
    let text = self.words.as_ref().and_then(|line| match &line.says {
      // As its bubble shows it.
      Says::You { text, .. } => Some(written_out(text)),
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
    let (under, acts, is_edited) = match &self.head.says {
      Says::Agent { by, .. } => {
        let agent = written_out(&by.agent);
        let label = || [("agent", &*agent), ("begins", &begins)];
        let forks = has_words.then(|| words.t_args("transcript.new_chat_after_reply", label()));
        let copies = copies(words.t_args("transcript.copy_reply", label()));
        let row = copies.into_iter().chain([acts.fork(words, forks)]);
        (under_message::Under::Reply, row.collect(), false)
      }
      _ => {
        let label = || [("begins", &begins)];
        let forks = has_words.then(|| words.t_args("transcript.new_chat_before_message", label()));
        let edits = has_words.then(|| words.t_args("transcript.edit_message", label()));
        let copies = copies(words.t_args("transcript.copy_message", label()));
        let row = [acts.fork(words, forks), acts.edit(words, edits)];
        (
          under_message::Under::YourMessage,
          row.into_iter().chain(copies).collect(),
          acts.is_edited(),
        )
      }
    };
    UnderMessage {
      id: self.id().into(),
      under,
      at: self.at,
      acts,
      is_shown: self.stays || is_pointed || is_edited,
    }
    .into()
  }
}

fn begins(text: &str) -> String {
  let line = text.trim_start().lines().next().unwrap_or_default().trim_end();
  match line.char_indices().nth(BEGINS) {
    Some((end, _)) => written_out(line[..end].trim_end()).into_owned() + "…",
    None => written_out(line).into_owned(),
  }
}

#[derive(Clone)]
pub struct Pointed {
  head: Signal<Option<Key>>,
  leaves: Timeout,
}

impl Pointed {
  pub fn new(ctx: &mut Ctx) -> Self {
    let head = Signal::new(None);
    let leaves = {
      let head = head.clone();
      ctx.create_timeout(Duration::ZERO, move || set(&head, None))
    };
    Self { head, leaves }
  }

  pub fn is_on(&self, ctx: &mut Ctx, of: Key) -> Memo<bool> {
    let head = self.head.clone();
    ctx.memo(move || head.get() == Some(of))
  }

  /// A line is left before the next one is entered, and both can be of one reply. So what is left is let go of only when no
  /// other line has been entered by the end of the turn.
  pub fn watches(&self, row: Column, of: Key) -> Column {
    let (pointed, leaves) = (self.clone(), self.leaves.clone());
    row
      .on_mouse_enter(move || {
        pointed.leaves.cancel();
        set(&pointed.head, Some(of));
      })
      .on_mouse_leave(move || leaves.restart())
  }
}
