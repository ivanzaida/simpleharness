use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::task::Task;
use simpleharness_ui::output::Printed;
use simpleharness_ui::signals::until;
use tokio_util::task::AbortOnDropHandle;

use crate::desk::Desk;
use crate::known::connection::{self, No};
use crate::known::{OpenChat, lock};
use crate::side::tasks::shown::Which;

const MOST: usize = 4 << 20;

const PAUSE: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub struct ReadSoFar {
  printed: Signal<Printed>,
  /// In bytes as the runner counts them, for what it covers is shorter or longer here.
  next: Arc<Mutex<u64>>,
}

impl Default for ReadSoFar {
  fn default() -> Self {
    Self {
      printed: Signal::new(Printed::default()),
      next: Arc::default(),
    }
  }
}

impl ReadSoFar {
  pub fn has_something(&self) -> bool {
    self.printed.with_untracked(|printed| {
      let is_whole = printed.is_over && !printed.is_gone;
      !printed.pieces.is_empty() || is_whole
    })
  }
}

pub struct Following {
  pub printed: Signal<Printed>,
  _asking: AbortOnDropHandle<()>,
}

impl Following {
  pub fn begin(desk: &Desk, chat: ChatId, task: u32) -> Self {
    Self::with(desk, chat, Of::Number(task), ReadSoFar::default())
  }

  pub fn goes_on(desk: &Desk, of: &OpenChat, chat: ChatId, which: Which, read: ReadSoFar) -> Self {
    Self::with(desk, chat, Of::Listed(of.clone(), which), read)
  }

  fn with(desk: &Desk, chat: ChatId, of: Of, read: ReadSoFar) -> Self {
    let asking = desk.runtime().spawn(follow(desk.clone(), chat, of, read.clone()));
    Self {
      printed: read.printed,
      _asking: AbortOnDropHandle::new(asking),
    }
  }
}

enum Of {
  Number(u32),
  /// The runner is asked by the number alone, and after a restart that can be another task, whose output would go on with this one.
  Listed(OpenChat, Which),
}

impl Of {
  /// `None` if it is not there any more.
  async fn asks(&self, desk: &Desk, chat: ChatId, from: u64) -> Option<Result<Reply, No>> {
    let (of, which) = match self {
      Self::Number(task) => {
        let ask = Ask::Output {
          chat,
          task: *task,
          from,
        };
        return Some(connection::asking(&desk.known, ask).await);
      }
      Self::Listed(of, which) => (of, *which),
    };
    loop {
      let told_in = of.tasks_told_in.get_untracked();
      if let Some(connection) = told_in.filter(|told_in| connection::number(&desk.known) == Some(*told_in)) {
        let is_it = |task: &Arc<Task>| (task.id, task.begun) == (which.number, which.begun);
        if !of.tasks.with_untracked(|tasks| tasks.iter().any(is_it)) {
          return None;
        }
        let ask = Ask::Output {
          chat,
          task: which.number,
          from,
        };
        if let Some(asked) = connection::asking_in(&desk.known, connection, ask) {
          return Some(asked.await);
        }
      }
      until(&of.tasks_told_in, move |now| now.is_some() && *now != told_in).await;
    }
  }
}

async fn follow(desk: Desk, chat: ChatId, of: Of, ReadSoFar { printed: to, next }: ReadSoFar) {
  while !to.with_untracked(|printed| printed.is_over) {
    let from = *lock(&next);
    match of.asks(&desk, chat, from).await {
      Some(Ok(Reply::Output(Some(piece)))) => {
        {
          let mut next = lock(&next);
          // The one that has followed it before can have had its last answer just now.
          if *next != from {
            continue;
          }
          *next = piece.next;
          let missed = piece.from.saturating_sub(from);
          to.update(|printed| {
            if missed > 0 {
              printed.bytes_before = piece.from;
              printed.bytes_not_kept += missed;
              printed.pieces.clear();
            }
            if !piece.text.is_empty() {
              printed.pieces.push(piece.text.into());
            }
            printed.is_there = true;
            printed.is_over = piece.over;
            forget_the_first(printed);
          });
        }
        if piece.over {
          return;
        }
        desk.clock.gather().await;
      }
      None | Some(Ok(_)) => {
        to.update(|printed| {
          printed.is_there = true;
          printed.is_over = true;
          printed.is_gone = true;
        });
        return;
      }
      Some(Err(_)) => desk.clock.after(PAUSE).await,
    }
  }
}

fn forget_the_first(printed: &mut Printed) {
  let mut kept: usize = printed.pieces.iter().map(|piece| piece.len()).sum();
  let mut gone = 0;
  while kept > MOST && gone + 1 < printed.pieces.len() {
    kept -= printed.pieces[gone].len();
    printed.bytes_before += printed.pieces[gone].len() as u64;
    gone += 1;
  }
  printed.pieces.drain(..gone);
}
