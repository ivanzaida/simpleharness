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

  pub fn shown(&self, words: &Words, is_pointed: bool) -> Row {
    let text = self.words.as_ref().and_then(|line| match &line.says {
      // As its bubble shows it.
      Says::You { text, .. } => Some(written_out(text)),
      Says::Text(text) => Some(Cow::Borrowed(&**text)),
      _ => None,
    });
    let begins = text.as_deref().map(begins).unwrap_or_default();
    let (under, label_read_out) = match &self.head.says {
      Says::Agent { by, .. } => {
        let label = [("agent", &*written_out(&by.agent)), ("begins", &begins)];
        (
          under_message::Under::Reply,
          words.t_args("transcript.copy_reply", label),
        )
      }
      _ => {
        let label = words.t_args("transcript.copy_message", [("begins", begins)]);
        (under_message::Under::YourMessage, label)
      }
    };
    let copies = text.map(|text| Act::Copies {
      label_read_out,
      text: text.into(),
    });
    UnderMessage {
      id: self.id().into(),
      under,
      at: self.at,
      acts: copies.into_iter().collect(),
      is_shown: self.stays || is_pointed,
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
