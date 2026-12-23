//! What a command prints, followed for as long as somebody looks at it.

use std::sync::Arc;
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Reply};
use tokio_util::task::AbortOnDropHandle;

use crate::desk::Desk;

/// So much is kept, in bytes. Of a command that prints more it is the last part.
const MOST: usize = 4 << 20;

/// Something has gone wrong on the way to the runner: it is asked again after this.
const PAUSE: Duration = Duration::from_secs(1);

/// What has been printed so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printed {
  /// One behind the other, as they came.
  pub pieces: Vec<Arc<str>>,
  /// How many bytes were printed before these and are not here.
  pub before: u64,
  /// Whether the runner has answered at all. Until then it is not known whether nothing was printed.
  pub is_there: bool,
  /// Nothing more will come.
  pub is_over: bool,
  /// The runner has the output of this command no longer, or never had.
  pub is_gone: bool,
}

/// Asks for what a command prints, from its beginning to its end, until this is dropped.
pub struct Following {
  pub printed: Signal<Printed>,
  _asking: AbortOnDropHandle<()>,
}

impl Following {
  /// In `create` of what shows it.
  pub fn begin(desk: &Desk, chat: ChatId, task: u32) -> Self {
    let printed = Signal::new(Printed::default());
    let asking = desk.runtime().spawn(follow(desk.clone(), chat, task, printed.clone()));
    Self {
      printed,
      _asking: AbortOnDropHandle::new(asking),
    }
  }
}

async fn follow(desk: Desk, chat: ChatId, task: u32, to: Signal<Printed>) {
  let mut from = 0;
  loop {
    match desk.known.ask(Ask::Output { chat, task, from }).await {
      Ok(Reply::Output(Some(piece))) => {
        let missed = piece.from.saturating_sub(from);
        from = piece.next;
        to.update(|printed| {
          if missed > 0 {
            printed.before = piece.from;
            printed.pieces.clear();
          }
          if !piece.text.is_empty() {
            printed.pieces.push(piece.text.into());
          }
          printed.is_there = true;
          printed.is_over = piece.over;
          forget_the_first(printed);
        });
        if piece.over {
          return;
        }
        // What comes in small pieces is shown together.
        desk.clock.gather().await;
      }
      Ok(_) => {
        to.update(|printed| {
          printed.is_there = true;
          printed.is_over = true;
          printed.is_gone = true;
        });
        return;
      }
      Err(_) => desk.clock.after(PAUSE).await,
    }
  }
}

fn forget_the_first(printed: &mut Printed) {
  let mut kept: usize = printed.pieces.iter().map(|piece| piece.len()).sum();
  let mut gone = 0;
  while kept > MOST && gone + 1 < printed.pieces.len() {
    kept -= printed.pieces[gone].len();
    printed.before += printed.pieces[gone].len() as u64;
    gone += 1;
  }
  printed.pieces.drain(..gone);
}
