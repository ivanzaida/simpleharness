//! A turn ends exactly once, whatever the agent does.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use simpleharness_core::agent::{Agent, AgentError, Steps, Turn, start};
use simpleharness_core::event::{End, Event, Step};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy)]
enum Does {
  Finish,
  Fail,
  Panic,
  PanicAtOnce,
  /// Hangs, and panics when it is stopped.
  PanicWhenDropped,
  Hang,
  /// Says so much that nothing more fits until somebody listens, and hangs.
  Flood,
}

const ROOM: usize = 64;

/// Says one thing and then does what the test wants. `dropped` ends when its future is gone.
struct Puppet {
  does: Does,
  dropped: std::sync::Mutex<Option<oneshot::Sender<()>>>,
}

impl Agent for Puppet {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    let held = self.dropped.lock().unwrap().take();
    if let Does::PanicAtOnce = self.does {
      panic!("on purpose, before there is a future");
    }
    Box::pin(async move {
      let _held = held;
      steps.send(Step::Text(turn.prompt)).await;
      match self.does {
        Does::Finish => Ok(()),
        Does::Fail => Err(AgentError::Failed("It broke.".into())),
        Does::Panic | Does::PanicAtOnce => panic!("on purpose"),
        Does::Hang => std::future::pending().await,
        Does::PanicWhenDropped => {
          let _bad = PanicsWhenDropped;
          std::future::pending().await
        }
        Does::Flood => loop {
          steps.send(Step::Text("more".into())).await;
        },
      }
    })
  }
}

struct PanicsWhenDropped;

impl Drop for PanicsWhenDropped {
  fn drop(&mut self) {
    panic!("on purpose, while it is dropped");
  }
}

fn begin(does: Does, stop: &CancellationToken) -> (mpsc::Receiver<Event>, oneshot::Receiver<()>) {
  let (held, dropped) = oneshot::channel();
  let agent = Puppet {
    does,
    dropped: std::sync::Mutex::new(Some(held)),
  };
  let turn = Turn {
    prompt: "hello".into(),
    workspace: PathBuf::new(),
    model: None,
  };
  (start(Arc::new(agent), turn, stop.clone()), dropped)
}

async fn next(events: &mut mpsc::Receiver<Event>) -> Option<Event> {
  timeout(Duration::from_secs(10), events.recv())
    .await
    .expect("an event in time")
}

async fn end_of(does: Does) -> End {
  let (mut events, _) = begin(does, &CancellationToken::new());
  assert!(matches!(next(&mut events).await, Some(Event::Step(Step::Text(text))) if text == "hello"));
  let Some(Event::End(end)) = next(&mut events).await else {
    panic!("no end")
  };
  assert!(next(&mut events).await.is_none(), "something came after the end");
  end
}

#[tokio::test]
async fn turn_ends_once_when_the_agent_is_done_fails_or_panics() {
  assert!(matches!(end_of(Does::Finish).await, End::Done));
  assert!(matches!(end_of(Does::Fail).await, End::Failed(AgentError::Failed(text)) if text == "It broke."));
  assert!(matches!(end_of(Does::Panic).await, End::Failed(_)));
  let (mut events, _) = begin(Does::PanicAtOnce, &CancellationToken::new());
  assert!(matches!(next(&mut events).await, Some(Event::End(End::Failed(_)))));
}

#[tokio::test]
async fn turn_ends_as_stopped_after_the_agent_is_gone() {
  let stop = CancellationToken::new();
  let (mut events, dropped) = begin(Does::Flood, &stop);
  let full = async {
    while events.len() < ROOM {
      tokio::task::yield_now().await;
    }
  };
  timeout(Duration::from_secs(10), full)
    .await
    .expect("the agent fills the channel");
  stop.cancel();
  // The end does not fit yet. An agent that were dropped only after sending it would still be there.
  assert!(
    timeout(Duration::from_secs(10), dropped)
      .await
      .expect("the agent is dropped first")
      .is_err()
  );
  for _ in 0..ROOM {
    assert!(matches!(next(&mut events).await, Some(Event::Step(_))));
  }
  assert!(matches!(next(&mut events).await, Some(Event::End(End::Stopped))));
  assert!(next(&mut events).await.is_none());
}

#[tokio::test]
async fn turn_ends_even_if_the_agent_panics_while_it_is_stopped() {
  let stop = CancellationToken::new();
  let (mut events, _) = begin(Does::PanicWhenDropped, &stop);
  next(&mut events).await;
  stop.cancel();
  assert!(matches!(next(&mut events).await, Some(Event::End(_))));
  assert!(next(&mut events).await.is_none());
}

#[tokio::test]
async fn turn_ends_when_nobody_listens() {
  let (mut events, dropped) = begin(Does::Hang, &CancellationToken::new());
  next(&mut events).await;
  drop(events);
  assert!(
    timeout(Duration::from_secs(10), dropped)
      .await
      .expect("the agent is dropped")
      .is_err()
  );
}
