//! `prove delegate <agent> <helper>`: an agent hands on a part of its work, the window crashes meanwhile, and a new one
//! finds everything once.
//!
//! The window that crashes is a program of its own. While no window is there, only the tool log tells what happens.

use std::mem;
use std::pin::pin;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::Value;
use simpleharness_core::tools::log::Record;
use simpleharness_link::approval::Decision;
use simpleharness_link::chat::{ChatId, Entry, Question, Reply, What};
use simpleharness_link::local::{Pipe, PipeError};
use simpleharness_link::question::Who as Asker;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

use super::arguments::{Actor, Who};
use super::model::Model;
use super::runner::{StandIns, local};
use super::show::Printer;
use super::trial::Trial;
use super::verdict::{Evidence, OURS, files};
use super::window::{Source, Trouble, Window};
use super::{Proof, show};
use crash::{Crashing, Orders};
use handed::{Handed, worked};
use leaflet::Leaflet;

mod crash;
mod handed;
pub mod leaflet;
pub mod whole;

/// The first argument, which makes this program the window that crashes.
pub const WINDOW: &str = "window";

/// How often the tool log is read.
const PAUSE: Duration = Duration::from_millis(20);
/// How long nothing may come into the log while no window is there. An agent can wait for an answer that nobody gives.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// How long something may take in which no agent has a part.
const SOON: Duration = Duration::from_secs(30);

pub fn window() -> ExitCode {
  crash::run()
}

/// Nothing that these proofs want done has to be asked about, and a real model works on somebody's computer.
pub fn deny(_: &Asker, question: &Question) -> Reply {
  match question {
    Question::Approval(_) => Reply::Decision(Decision::Deny {
      why: Some("Only files of the project have to be read and written here. Use the tools for that.".into()),
    }),
    Question::Choices(_) => Reply::Dropped,
  }
}

/// All that a scripted model was asked.
pub fn requests(model: &Model) -> Vec<Value> {
  model.asked().into_iter().map(|asked| asked.body).collect()
}

/// The scripted models, and what they wait for.
struct Scripted {
  agent: Model,
  helper: Model,
  /// The first window is gone.
  alone: CancellationToken,
  /// The next one is there and sees the chat.
  looked_at: CancellationToken,
  /// What stands in the chat by the scripts of the agent and of the helper.
  written: Vec<(&'static str, Vec<whole::Act>)>,
}

impl Scripted {
  async fn begin(leaflet: &Leaflet, agent: Who, helper: Who) -> Self {
    let (alone, looked_at) = (CancellationToken::new(), CancellationToken::new());
    let does_agent = leaflet.agent_script(agent, helper, &looked_at);
    let does_helper = leaflet.helper_script(helper, &alone);
    let written = [(agent, &does_agent), (helper, &does_helper)]
      .into_iter()
      .flat_map(|(who, script)| {
        let turns = whole::written(script).into_iter();
        turns.map(move |turn| (who.name(), turn))
      });
    Self {
      written: written.collect(),
      agent: Model::start(does_agent).await,
      helper: Model::start(does_helper).await,
      alone,
      looked_at,
    }
  }
}

/// With `late` the next window comes only when the runner has ended by itself, for all was done.
pub async fn prove(
  trial: &Trial,
  agent: &Actor,
  helper: &Actor,
  late: bool,
  source: &Source,
) -> Result<Proof, Trouble> {
  let project = trial.project();
  let leaflet = Leaflet::new()?;
  leaflet.write(&project)?;
  let before = files(&project)?;
  let scripted = match source {
    Source::Scripted => Some(Scripted::begin(&leaflet, agent.who, helper.who).await),
    Source::Real { .. } => None,
  };
  let mut instead = StandIns::default();
  let mut agents = vec![(agent.clone(), None), (helper.clone(), None)];
  if let Some(scripted) = &scripted {
    for ((actor, address), model) in agents.iter_mut().zip([&scripted.agent, &scripted.helper]) {
      instead.put(actor.who, model);
      *address = Some(model.url.clone());
    }
    if late {
      scripted.looked_at.cancel(); // nobody looks before all is done
    }
  }
  let message = Leaflet::message(helper.who);
  let orders = Orders {
    data: trial.data(),
    instead: instead.clone(),
    agents,
    source: source.clone(),
    project: project.clone(),
    message: message.clone(),
  };

  let Crash { chat, heard, is_over } = crash_in_the_middle(trial, &orders).await?;
  let from = log_now(trial, chat).await?.len();
  let mut printer = Printer::default();
  printer.note("The window has crashed. Nobody looks now.");
  if let Some(scripted) = &scripted {
    scripted.alone.cancel();
  }
  let has_ended = !is_over && alone(trial, chat, from, late).await?;
  let to = log_now(trial, chat).await?.len();
  let there = if has_ended { "ended by itself" } else { "is still there" };
  printer.note(&format!(
    "The tool log has {} lines more, and the runner {there}. A new window looks at the chat.",
    to - from
  ));

  let mut window = Window::open(&local(&trial.data(), &instead)?).await?;
  window.look_at(chat).await?;
  let sees = |window: &Window| !window.view.entries.is_empty();
  window.until(&mut deny, sees).await?;
  if let Some(scripted) = &scripted {
    scripted.looked_at.cancel();
  }
  let is_done = |window: &Window| !window.view.ends().is_empty();
  window.until(&mut deny, is_done).await?;
  let entries = mem::take(&mut window.view.entries);
  look_again(&mut window, chat, &entries).await?;

  let log = trial.log(chat)?;
  show::log(&log);
  let after = files(&project)?;
  let (agent, helper) = (agent.who.name(), helper.who.name());
  let handed = Handed {
    agent,
    helper,
    message: &message,
    seen: Evidence {
      entries: &entries,
      log: &log,
      before: &before,
      after: &after,
      ours: &OURS,
    },
    heard: &heard,
    again: &window.view.entries,
    alone: [from, to],
  };
  let mut doubts = handed.doubts();
  if doubts.is_empty() {
    doubts = leaflet.doubts(agent, helper, &log, &project);
  }
  if late && !has_ended {
    doubts.push("The runner did not end by itself, so the next window did not come late.".into());
  }
  if let Some(scripted) = &scripted {
    doubts.extend(whole::misspoken(&entries, &scripted.written));
    let asked = requests(&scripted.agent);
    doubts.extend(whole::asked_twice(agent, &asked));
    doubts.extend(whole::asked_twice(helper, &requests(&scripted.helper)));
    if doubts.is_empty() && !leaflet.is_told(&asked) {
      doubts.push(format!("The model of {agent} was not told what {helper} has found."));
    }
  }
  let when = match has_ended {
    true => "after the runner had ended by itself",
    false => "while the runner was still there",
  };
  Ok(Proof {
    claim: format!(
      "{helper} did a part of the work of {agent}, both went on without a window, and the next one, which came {when}, \
       found everything once."
    ),
    doubts,
  })
}

/// What is left of the first window.
struct Crash {
  chat: ChatId,
  heard: Vec<Entry>,
  /// The turn was over before the helper had done anything.
  is_over: bool,
}

/// Starts the first window, prints what it hears, and ends it as soon as the helper has done something.
async fn crash_in_the_middle(trial: &Trial, orders: &Orders) -> Result<Crash, Trouble> {
  let (mut window, chat) = Crashing::start(orders).await?;
  let (mut printer, mut heard) = (Printer::default(), Vec::new());
  let has_helped = async {
    let helped = |record: &Record| record.helper_of.is_some() && !record.begun;
    // Its last line can be cut off.
    while !trial.log(chat).is_ok_and(|log| log.iter().any(helped)) {
      sleep(PAUSE).await;
    }
  };
  let mut has_helped = pin!(has_helped);
  let is_over = loop {
    let entry = tokio::select! {
      entry = window.hear() => entry?,
      () = &mut has_helped => break false,
    };
    printer.entry(&entry);
    let is_over = matches!(entry.what, What::Ended(_));
    heard.push(entry);
    if is_over {
      break true;
    }
  };
  let last = window.crash().await?;
  last.iter().for_each(|entry| printer.entry(entry));
  heard.extend(last);
  Ok(Crash { chat, heard, is_over })
}

/// Waits until both have done something behind this place in the log, or with `late` until the runner has ended. Gives
/// whether it has. If nothing comes for a long time, the verdict says who has done nothing.
async fn alone(trial: &Trial, chat: ChatId, from: usize, late: bool) -> Result<bool, Trouble> {
  let mut runner_ends = pin!(runner_ends(trial));
  let mut last = (from, Instant::now());
  while last.1.elapsed() < PATIENCE {
    tokio::select! {
      ended = &mut runner_ends => return ended.map(|()| true),
      () = sleep(PAUSE) => {}
    }
    let log = log_now(trial, chat).await?;
    if !late && worked(log.get(from..).unwrap_or_default()) == [true, true] {
      break;
    }
    if log.len() > last.0 {
      last = (log.len(), Instant::now());
    }
  }
  Ok(false)
}

/// Whoever has the place of the runner knows that no other one is there. It is free again after this.
async fn runner_ends(trial: &Trial) -> Result<(), Trouble> {
  loop {
    match Pipe::claim(&trial.data()).await {
      Ok(_place) => return Ok(()),
      Err(PipeError::Taken { .. }) => {}
      Err(error) => return Err(error.into()),
    }
  }
}

/// The tool log while the agents write into it: for a moment, its last line can be cut off.
async fn log_now(trial: &Trial, chat: ChatId) -> Result<Vec<Record>, Trouble> {
  let give_up = Instant::now() + SOON;
  loop {
    match trial.log(chat) {
      Err(_) if Instant::now() < give_up => sleep(PAUSE).await,
      log => return Ok(log?),
    }
  }
}

/// Shows the chat from its beginning once more, up to where it was at the first look. If something is missing, the
/// verdict says what.
async fn look_again(window: &mut Window, chat: ChatId, first: &[Entry]) -> Result<(), Trouble> {
  window.printer.quiet = true;
  window.look_at(chat).await?;
  let last = first.last().map_or(0, |entry| entry.number);
  let is_there = |window: &Window| window.view.entries.last().is_some_and(|entry| entry.number >= last);
  let look = timeout(SOON, window.until(&mut deny, is_there)).await;
  look.unwrap_or(Ok(()))
}
