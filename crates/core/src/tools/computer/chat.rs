use std::fmt::Display;
use std::future::pending;
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::Value;
use simpleharness_link::chat::ChatId;
use tokio::sync::{Mutex, oneshot};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

use super::Computer;
use super::permit::Permit;
use crate::conversation::Programs;
use crate::hands::{Did, End, News, Order, Refused, Run, Way, Work};
use crate::process::{Exit, Running};
use crate::question::Who;
use crate::tools::approval::on_one_line;
use crate::tools::door::Asks;
use crate::tools::tool::{Actions, Answer};
use crate::tools::web_fetch::from_outside;
use crate::work::on_screen::Over as Watched;

/// Windows looks through a program that is new to it before it runs, and a busy computer takes long for that.
const STARTING: Duration = Duration::from_secs(60);
/// An action can be in the middle of a question to an app when the time is over, and lets go of the mouse and keyboard after
/// it. Not every function of the engine can be stopped, so what takes longer than this ends together with its program.
const GRACE: Duration = Duration::from_secs(10);
/// To hear what was still done. Until then the log of the chat stays open, and whoever opens the chat anew gives up on that
/// after 10 seconds. So nothing else is waited for after a stop while there are [`Notes`] and a [`Permit`].
const LAST_WORDS: Duration = Duration::from_secs(4);
/// The person has stopped the agent, and its turn ends with that. If it heard an answer before, it would go on until then.
const TURN_ENDS: Duration = Duration::from_secs(10);
const MOST_TOLD: usize = 20;
/// More than one program gives. An agent can still have those of the one before.
const NUMBERS_OF_ONE: u32 = 10_000_000;
const GIVEN_UP: &str = "The call was given up.";
/// Without their names, for each gives itself its own.
const FROM: &str = "the programs on this PC, with what this tool says about them,";
const SWITCHED_OFF: &str =
  "The user has switched off that agents use the programs of this PC, and that ends the call. Go on without them.";

pub struct Chat {
  computer: Arc<Computer>,
  id: ChatId,
  programs: Programs,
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
  Unseen(String),
  Unwanted(Watched),
  SwitchedOff,
}

struct Played {
  answer: Result<Answer, String>,
  was_stopped_by_the_person: bool,
}

impl From<Result<Answer, String>> for Played {
  fn from(answer: Result<Answer, String>) -> Self {
    Self {
      answer,
      was_stopped_by_the_person: false,
    }
  }
}

impl Chat {
  pub fn new(computer: Arc<Computer>, id: ChatId, programs: Programs) -> Self {
    Self {
      computer,
      id,
      programs,
      hands: Mutex::default(),
      memory: std::sync::Mutex::default(),
      programs_started: AtomicU32::new(0),
    }
  }

  pub(super) fn computer(&self) -> &Computer {
    &self.computer
  }

  /// Once somebody has gone back in the chat: a script can have kept there what nobody has told it now. The numbers of the hands
  /// stay, for each stands for what is near its control.
  pub(crate) fn forget(&self) {
    self.memory().clear();
  }

  /// To drop it stops the script. It runs in a task of its own, so that the hands still get the time to lift what they hold.
  pub(super) async fn play(
    self: Arc<Self>,
    run: Run,
    actions: Actions,
    asks: Asks,
    switched_off: CancellationToken,
  ) -> Result<Answer, String> {
    let stop = CancellationToken::new();
    let _guard = stop.clone().drop_guard();
    let played = tokio::spawn(async move { self.play_until(run, actions, asks, &stop, &switched_off).await }).await;
    let played = played.unwrap_or_else(|error| match error.try_into_panic() {
      Ok(broken) => resume_unwind(broken),
      Err(_) => Played::from(Err(GIVEN_UP.into())),
    });
    if played.was_stopped_by_the_person {
      let _ = timeout(TURN_ENDS, pending::<()>()).await;
    }
    played.answer
  }

  async fn play_until(
    &self,
    mut run: Run,
    actions: Actions,
    asks: Asks,
    stop: &CancellationToken,
    switched_off: &CancellationToken,
  ) -> Played {
    let given_up = || Played::from(Err(GIVEN_UP.into()));
    let off = || Played::from(Err(SWITCHED_OFF.into()));
    let mut place = tokio::select! {
      biased;
      () = switched_off.cancelled() => return off(),
      () = stop.cancelled() => return given_up(),
      place = timeout(self.computer.patience, self.hands.lock()) => match place {
        Err(_) => return Played::from(Err(in_use(self.computer.patience))),
        Ok(place) => place,
      }
    };
    let Who { agent, helper, .. } = asks.who();
    let showing = self.computer.on_screen.begins(self.id, *helper, agent).await;
    let permit = Permit::new(
      self.computer.clone(),
      self.programs.clone(),
      showing,
      asks,
      script_of(&run.work),
    );
    let mut notes = Notes {
      actions,
      did: Vec::new(),
    };
    run.memory = self.remembered(&run.who);
    loop {
      let (mut hands, was_kept) = match place.take() {
        Some(hands) => (hands, true),
        None => {
          let started = tokio::select! {
            () = switched_off.cancelled() => return off(),
            () = stop.cancelled() => return given_up(),
            over = permit.showing.over() => {
              return Played {
                answer: Err(ended(over.told(), &notes.did)),
                was_stopped_by_the_person: over == Watched::Stopped,
              };
            }
            started = async { tokio::try_join!(biased; permit.showing.can_be_seen(), self.start()) } => started,
          };
          match started {
            Err(why) => return Played::from(Err(why)),
            Ok(((), hands)) => {
              self.programs_started.fetch_add(1, Ordering::Relaxed);
              (hands, false)
            }
          }
        }
      };
      run.last_number = (self.programs_started.load(Ordering::Relaxed) - 1) * NUMBERS_OF_ONE;
      let over = tokio::select! {
        biased;
        () = switched_off.cancelled() => Some(Over::SwitchedOff),
        () = stop.cancelled() => None,
        over = self.listen(&mut hands, &run, &permit, &mut notes) => Some(over),
      };
      let was_stopped_by_the_person = matches!(over, Some(Over::Unwanted(Watched::Stopped)));
      let why = match over {
        Some(Over::Unseen(why)) => {
          *place = Some(hands);
          return Played::from(Err(why));
        }
        Some(Over::Ended(end)) => {
          *place = Some(hands);
          let was_stopped_by_the_person = end.by_esc;
          let answer = self.answer(run.who, end, &permit);
          if was_stopped_by_the_person {
            permit.showing.ends_by_esc();
          }
          return Played {
            answer,
            was_stopped_by_the_person,
          };
        }
        // They have ended since the last call, so nothing of this one has happened.
        Some(Over::Unheard) if was_kept => {
          if let Some(exit) = stop.run_until_cancelled(hands.0.finish()).await {
            tell_why(&exit);
          }
          continue;
        }
        None => {
          part(hands, notes, permit).await;
          GIVEN_UP.into()
        }
        Some(Over::Unheard | Over::Gone) => gone(&part(hands, notes, permit).await),
        Some(Over::Late) => late(&run, &part(hands, notes, permit).await),
        Some(Over::SwitchedOff) => ended(SWITCHED_OFF, &part(hands, notes, permit).await),
        Some(Over::Unwanted(over)) => ended(over.told(), &part(hands, notes, permit).await),
      };
      return Played {
        answer: Err(why),
        was_stopped_by_the_person,
      };
    }
  }

  async fn start(&self) -> Result<Hands, String> {
    let launch = self.computer.hands.launch().keep_input_open();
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

  async fn listen(&self, hands: &mut Hands, run: &Run, permit: &Permit, notes: &mut Notes) -> Over {
    tokio::select! {
      over = permit.showing.over() => return Over::Unwanted(over),
      ready = permit.showing.can_be_seen() => if let Err(why) = ready {
        return Over::Unseen(why);
      },
    }
    let mut late = Instant::now() + run.limit + GRACE;
    let mut is_there = permit.showing.is_there();
    // Before the script: hands that are kept from an earlier call know only how it was then.
    hands.hear(&Order::Watched(*is_there.borrow_and_update()));
    match timeout_at(late, hands.tell(&Order::Run(Box::new(run.clone())))).await {
      Err(_) => return Over::Late,
      Ok(Err(Unread)) => return Over::Unheard,
      Ok(Ok(())) => {}
    }
    let mut waits: Option<Waits> = None;
    loop {
      tokio::select! {
        biased;
        over = permit.showing.over() => return Over::Unwanted(over),
        // Before an answer that has waited for it.
        Ok(()) = is_there.changed() => hands.hear(&Order::Watched(*is_there.borrow_and_update())),
        answer = answer_to(&mut waits) => {
          // A person may think as long as they like.
          late = Instant::now() + waits.take().map(|waits| waits.left).unwrap_or_default();
          match timeout_at(late, hands.tell(&Order::Answer(answer))).await {
            Err(_) => return Over::Late,
            Ok(Err(Unread)) => return Over::Gone,
            Ok(Ok(())) => {}
          }
        }
        line = hands.0.next_line() => {
          let Ok(Some(line)) = line else { return Over::Gone };
          match News::read(&line) {
            None => tracing::warn!("the hands said something unknown"),
            Some(News::Ready) => {}
            Some(News::Does(act)) => permit.showing.does(act),
            Some(News::Did(did)) => notes.note(did),
            Some(News::PartsUs(parts)) => notes.parts_us(parts),
            Some(News::End(end)) => return Over::Ended(end),
            Some(News::Asks(wish)) => {
              waits = Some(Waits {
                left: late.saturating_duration_since(Instant::now()),
                answer: Box::pin(async move { permit.may(&wish).await }),
              });
            }
          }
        }
        () = sleep_until(late), if waits.is_none() => return Over::Late,
      }
    }
  }

  fn answer(&self, who: Who, end: End, permit: &Permit) -> Result<Answer, String> {
    if let Some(new) = end.memory {
      let mut memory = self.memory();
      memory.retain(|(other, _)| *other != who);
      memory.push((who, new));
    }
    let mut text = from_outside(FROM, &end.text)?;
    if end.failed
      && let Some(decision) = end.refusal
    {
      permit.ended_by(decision);
    }
    for refusal in permit.refusals() {
      text += &format!("\n\n{refusal}");
    }
    Ok(Answer {
      text,
      images: end.pictures,
      failed: end.failed,
      ..Answer::default()
    })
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

struct Waits<'a> {
  left: Duration,
  answer: BoxFuture<'a, Result<(), Refused>>,
}

async fn answer_to(waits: &mut Option<Waits<'_>>) -> Result<(), Refused> {
  match waits {
    Some(waits) => (&mut waits.answer).await,
    None => pending().await,
  }
}

fn script_of(work: &Work) -> String {
  match work {
    Work::Script(code) => code.clone(),
    Work::List(actions) => {
      let lines: Vec<_> = actions.iter().map(Value::to_string).collect();
      lines.join("\n")
    }
  }
}

impl Hands {
  async fn tell(&self, order: &Order) -> Result<(), Unread> {
    let (written, is_written) = oneshot::channel();
    self.0.write(line(order), written);
    is_written.await.map_err(|_| Unread)
  }

  fn hear(&self, order: &Order) {
    self.0.write(line(order), oneshot::channel().0);
  }
}

fn line(order: &Order) -> String {
  serde_json::to_string(order).expect("what we say has only texts for keys") + "\n"
}

impl Notes {
  fn note(&mut self, did: Did) {
    self.actions.note(did.clone());
    self.did.push(did);
  }

  fn parts_us(&mut self, parts: std::collections::BTreeMap<String, u64>) {
    self.actions.note_parts_us(parts);
  }
}

async fn part(Hands(mut running): Hands, mut notes: Notes, permit: Permit) -> Vec<Did> {
  running.close_input();
  let last_words = async {
    while let Ok(Some(line)) = running.next_line().await {
      match News::read(&line) {
        Some(News::Did(did)) => notes.note(did),
        Some(News::PartsUs(parts)) => notes.parts_us(parts),
        _ => {}
      }
    }
  };
  let _ = timeout(LAST_WORDS, last_words).await;
  let Notes { actions, did } = notes;
  drop(actions);
  // Like the notes it keeps the log open.
  let mouse = permit.into_mouse();
  tell_why(&running.finish().await);
  drop(mouse);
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

fn in_use(patience: Duration) -> String {
  let seconds = patience.as_secs();
  format!(
    "Another agent of this chat works in the programs of this PC, and only one of them can at a time. This has waited for \
     {seconds} seconds, and nothing was done. Go on with something else, or try it again later."
  )
}

fn gone(did: &[Did]) -> String {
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
  // What it was in the middle of is told only once it is over.
  format!(
    "{why}. What it had shown is lost. {} One thing more can have been done than is named here. The next call starts the \
     program anew, and it knows no numbers and no points from before: look first.",
    done(did)
  )
}

fn ended(why: &str, did: &[Did]) -> String {
  format!("{why} {}", done(did))
}

fn done(did: &[Did]) -> String {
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
    format!("{what} ({}{real}{unknown})", on_one_line(app))
  });
  let last = last.collect::<Vec<_>>().join(", ");
  match (more, last.is_empty()) {
    (_, true) => "Nothing was done before that.".into(),
    (0, _) => format!("Done before that: {last}."),
    (more, _) => format!("Done before that: {more} others and then {last}."),
  }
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
