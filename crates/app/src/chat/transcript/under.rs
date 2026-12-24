use std::sync::Arc;
use std::time::Duration;

use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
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

  pub fn shown(&self, words: &Words, is_pointed: bool) -> Element {
    let text = self.words.as_ref().and_then(|line| match &line.says {
      Says::You { text, .. } | Says::Text(text) => Some(written_out(text)),
      _ => None,
    });
    let begins = text.as_deref().map(begins).unwrap_or_default();
    let (under, says) = match &self.head.says {
      Says::Agent { by, .. } => {
        let says = [("agent", &*written_out(&by.agent)), ("begins", &begins)];
        (under_message::Under::Reply, words.t_args("transcript.copy_reply", says))
      }
      _ => {
        let says = words.t_args("transcript.copy_message", [("begins", begins)]);
        (under_message::Under::YourMessage, says)
      }
    };
    let copies = text.map(|text| Act::Copies {
      says,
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
    Some((end, _)) => format!("{}…", line[..end].trim_end()),
    None => line.to_owned(),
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
