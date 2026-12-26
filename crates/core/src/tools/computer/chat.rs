use std::fmt::Display;
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{Mutex, oneshot};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

use super::refused::always_refused;
use super::{Setup, app};
use crate::hands::{Did, End, News, Order, Run, Way, Wish};
use crate::process::{Exit, Launch, Running};
use crate::question::Who;
use crate::tools::tool::{Actions, Answer};

/// Windows looks through a program that is new to it before it runs, and a busy computer takes long for that.
const STARTING: Duration = Duration::from_secs(60);
/// An action can be in the middle of a question to an app when the time is over, and lets go of the mouse and keyboard after
/// it. Not every function of the engine can be stopped, so what takes longer than this ends together with its program.
const GRACE: Duration = Duration::from_secs(10);
/// To hear what was still done. Until then the log of the chat stays open, and whoever opens the chat anew gives up on that
/// after 10 seconds. So nothing else is waited for after a stop while there are [`Notes`].
const LAST_WORDS: Duration = Duration::from_secs(4);
const MOST_TOLD: usize = 20;
/// More than one program gives. An agent can still have those of the one before.
const NUMBERS_OF_ONE: u32 = 10_000_000;
const GIVEN_UP: &str = "The call was given up.";

pub struct Chat {
  setup: Setup,
  /// One script at a time, also of two agents: there is one mouse, and one would change the windows of the other.
  hands: Mutex<Option<Hands>>,
  /// Not in the hands, for they can break off.
  memory: std::sync::Mutex<Vec<(Who, Value)>>,
  programs_started: AtomicU32,
}

struct Hands(Running);

struct Unread;

struct Notes {
  actions: Actions,
  did: Vec<Did>,
}

enum Over {
  Ended(End),
  Late,
  Gone,
  Unheard,
}

impl Chat {
  pub fn new(setup: Setup) -> Self {
    Self {
      setup,
      hands: Mutex::default(),
      memory: std::sync::Mutex::default(),
      programs_started: AtomicU32::new(0),
    }
  }

  pub fn setup(&self) -> &Setup {
    &self.setup
  }

  /// To drop it stops the script. It runs in a task of its own, so that the hands still get the time to lift what they hold.
  pub async fn play(self: Arc<Self>, run: Run, actions: Actions) -> Result<Answer, String> {
    let stop = CancellationToken::new();
    let _guard = stop.clone().drop_guard();
    let played = tokio::spawn(async move { self.play_until(run, actions, &stop).await }).await;
    played.unwrap_or_else(|error| match error.try_into_panic() {
      Ok(broken) => resume_unwind(broken),
      Err(_) => Err(GIVEN_UP.into()),
    })
  }

  async fn play_until(&self, mut run: Run, actions: Actions, stop: &CancellationToken) -> Result<Answer, String> {
    let given_up = || GIVEN_UP.to_owned();
    let mut place = stop.run_until_cancelled(self.hands.lock()).await.ok_or_else(given_up)?;
    let mut notes = Notes {
      actions,
      did: Vec::new(),
    };
    run.memory = self.remembered(&run.who);
    loop {
      let (mut hands, was_kept) = match place.take() {
        Some(hands) => (hands, true),
        None => {
          let started = stop.run_until_cancelled(self.start()).await;
          let hands = started.ok_or_else(given_up)??;
          self.programs_started.fetch_add(1, Ordering::Relaxed);
          (hands, false)
        }
      };
      run.last_number = (self.programs_started.load(Ordering::Relaxed) - 1) * NUMBERS_OF_ONE;
      let over = stop
        .run_until_cancelled(self.listen(&mut hands, &run, &mut notes))
        .await;
      let why: fn(&Run, &[Did]) -> String = match over {
        None => |_, _| GIVEN_UP.into(),
        Some(Over::Ended(end)) => {
          *place = Some(hands);
          return Ok(self.answer(run.who, end));
        }
        // They have ended since the last call, so nothing of this one has happened.
        Some(Over::Unheard) if was_kept => {
          if let Some(exit) = stop.run_until_cancelled(hands.0.finish()).await {
            tell_why(&exit);
          }
          continue;
        }
        Some(Over::Unheard | Over::Gone) => gone,
        Some(Over::Late) => late,
      };
      return Err(why(&run, &part(hands, notes).await));
    }
  }

  async fn start(&self) -> Result<Hands, String> {
    let Setup { program, arguments, .. } = &self.setup;
    let folder = program.parent().unwrap_or(program);
    let launch = Launch::new(program.clone(), folder)
      .args(arguments.iter().cloned())
      .keep_input_open();
    let mut running = launch.start().map_err(not_started)?;
    let ready = async {
      while let Ok(Some(line)) = running.next_line().await {
        if News::read(&line) == Some(News::Ready) {
          return true;
        }
      }
      false
    };
    match timeout(STARTING, ready).await {
      Ok(true) => Ok(Hands(running)),
      Ok(false) => {
        tell_why(&running.finish().await);
        Err(not_started("simpleharness-hands ended before it had started"))
      }
      Err(_) => {
        let seconds = STARTING.as_secs();
        Err(not_started(format!(
          "simpleharness-hands did not start within {seconds} seconds"
        )))
      }
    }
  }

  async fn listen(&self, hands: &mut Hands, run: &Run, notes: &mut Notes) -> Over {
    let mut late = Instant::now() + run.limit + GRACE;
    match timeout_at(late, hands.tell(&Order::Run(Box::new(run.clone())))).await {
      Err(_) => return Over::Late,
      Ok(Err(Unread)) => return Over::Unheard,
      Ok(Ok(())) => {}
    }
    loop {
      let line = match timeout_at(late, hands.0.next_line()).await {
        Err(_) => return Over::Late,
        Ok(Ok(Some(line))) => line,
        Ok(_) => return Over::Gone,
      };
      match News::read(&line) {
        None => tracing::warn!("the hands said something unknown"),
        Some(News::Ready | News::Does(_)) => {}
        Some(News::Did(did)) => notes.note(did),
        Some(News::End(end)) => return Over::Ended(end),
        Some(News::Asks(wish)) => {
          // A person may think as long as they like.
          let left = late.saturating_duration_since(Instant::now());
          let answer = tokio::select! {
            biased;
            () = hands.gone() => return Over::Gone,
            answer = self.may(&run.who, &wish) => answer,
          };
          late = Instant::now() + left;
          match timeout_at(late, hands.tell(&Order::Answer(answer))).await {
            Err(_) => return Over::Late,
            Ok(Err(Unread)) => return Over::Gone,
            Ok(Ok(())) => {}
          }
        }
      }
    }
  }

  async fn may(&self, who: &Who, wish: &Wish) -> Result<(), String> {
    let app = app(wish).clone();
    let refused = spawn_blocking(move || always_refused(&app)).await;
    match refused {
      Ok(None) => self.setup.allow.may(who, wish).await,
      Ok(Some(why)) => Err(why),
      Err(_) => Err("What kind of app this is could not be found out, so it cannot be used.".into()),
    }
  }

  fn answer(&self, who: Who, end: End) -> Answer {
    if let Some(new) = end.memory {
      let mut memory = self.memory();
      memory.retain(|(other, _)| *other != who);
      memory.push((who, new));
    }
    Answer {
      text: end.text,
      images: end.pictures,
      failed: end.failed,
      ..Answer::default()
    }
  }

  fn remembered(&self, who: &Who) -> Value {
    let memory = self.memory();
    let own = memory.iter().find(|(other, _)| other == who);
    own.map(|(_, memory)| memory.clone()).unwrap_or_default()
  }

  fn memory(&self) -> MutexGuard<'_, Vec<(Who, Value)>> {
    self.memory.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Hands {
  async fn tell(&self, order: &Order) -> Result<(), Unread> {
    let line = serde_json::to_string(order).expect("what we say has only texts for keys") + "\n";
    let (written, is_written) = oneshot::channel();
    self.0.write(line, written);
    is_written.await.map_err(|_| Unread)
  }

  /// While they wait for an answer they say nothing.
  async fn gone(&mut self) {
    while let Ok(Some(_)) = self.0.next_line().await {}
  }
}

impl Notes {
  fn note(&mut self, did: Did) {
    self.actions.note(did.clone());
    self.did.push(did);
  }
}

async fn part(Hands(mut running): Hands, mut notes: Notes) -> Vec<Did> {
  running.close_input();
  let last_words = async {
    while let Ok(Some(line)) = running.next_line().await {
      if let Some(News::Did(did)) = News::read(&line) {
        notes.note(did);
      }
    }
  };
  let _ = timeout(LAST_WORDS, last_words).await;
  let Notes { actions, did } = notes;
  drop(actions);
  tell_why(&running.finish().await);
  did
}

fn tell_why(exit: &Exit) {
  if exit.code != Some(0) {
    tracing::warn!(code = exit.code, errors = exit.errors, "the hands broke off");
  }
}

fn not_started(error: impl Display) -> String {
  format!("The apps on this PC cannot be used: {error}. Tell the user, and go on without them.")
}

fn gone(_: &Run, did: &[Did]) -> String {
  broken_off(
    "The program that works in the apps broke off in the middle of this",
    did,
  )
}

fn late(run: &Run, did: &[Did]) -> String {
  let (limit, grace) = (run.limit.as_secs(), GRACE.as_secs());
  broken_off(
    &format!(
      "This was not over {grace} seconds after its time of {limit} seconds, so the program that works in the apps was ended"
    ),
    did,
  )
}

fn broken_off(why: &str, did: &[Did]) -> String {
  let more = did.len().saturating_sub(MOST_TOLD);
  let last = did[more..].iter().map(|Did { app, what, done }| {
    let real = done.is_some_and(|done| done.way == Way::Real);
    let unknown = done.is_some_and(|done| !done.arrived);
    let real = if real {
      ", with the mouse and keyboard of the user"
    } else {
      ""
    };
    let unknown = if unknown {
      ", not known whether it has arrived"
    } else {
      ""
    };
    format!("{what} ({app}{real}{unknown})")
  });
  let last = last.collect::<Vec<_>>().join(", ");
  let did = match (more, last.is_empty()) {
    (_, true) => "Nothing was done before that.".into(),
    (0, _) => format!("Done before that: {last}."),
    (more, _) => format!("Done before that: {more} others and then {last}."),
  };
  // What it was in the middle of is told only once it is over.
  format!(
    "{why}. What it had shown is lost. {did} One thing more can have been done than is named here. The next call starts the \
     program anew, and it knows no numbers and no points from before: look first."
  )
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::hands::Done;
  use crate::hands::patience::LONGEST_ANSWER;

  #[test]
  fn computer_leaves_the_hands_the_time_that_an_app_may_take_for_an_answer() {
    assert!(GRACE > LONGEST_ANSWER + LAST_WORDS);
  }

  #[test]
  fn computer_names_what_went_out_before_its_program_broke_off() {
    let did = |what: &str, done: Option<(Way, bool)>| Did {
      app: "Notes".into(),
      what: what.into(),
      done: done.map(|(way, arrived)| Done { way, arrived }),
    };
    let told = broken_off(
      "It broke off",
      &[
        did("start", None),
        did("press 2", Some((Way::Control, true))),
        did("click 3", Some((Way::Real, false))),
      ],
    );
    let done = "Done before that: start (Notes), press 2 (Notes), click 3 (Notes, with the mouse and keyboard of the user, \
                not known whether it has arrived). One thing more can have been done than is named here.";
    assert!(told.contains(done), "{told}");
  }
}
