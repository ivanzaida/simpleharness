//! `prove switch <agent> <agent>`: the second one goes on in the chat of the first, and the first after it. Each has to
//! know what the other one was told and what it did.

use std::fs;

use simpleharness_link::approval::Mode;
use simpleharness_link::turn::Ended;

use super::arguments::Actor;
use super::delegate::{deny, requests, whole};
use super::model::Model;
use super::runner::{StandIns, local};
use super::trial::Trial;
use super::verdict::{Evidence, OURS, files};
use super::window::{Source, Trouble, Window};
use super::{Proof, show};
use notice::{NOTICE, Notice, TIMETABLE};

mod notice;

pub async fn prove(trial: &Trial, first: &Actor, second: &Actor, source: &Source) -> Result<Proof, Trouble> {
  let project = trial.project();
  let notice = Notice::new()?;
  notice.write(&project)?;
  let before = files(&project)?;
  let mut models = Vec::new();
  if let Source::Scripted = source {
    for script in notice.scripts(first.who, second.who) {
      models.push(Model::start(script).await);
    }
  }
  let mut instead = StandIns::default();
  for (actor, model) in [first, second].into_iter().zip(&models) {
    instead.put(actor.who, model);
  }

  let mut window = Window::open(&local(&trial.data(), &instead)?).await?;
  let accounts = window
    .hire(&[(first, models.first()), (second, models.get(1))], source)
    .await?;
  let chat = window.begin(&project, Mode::Write).await?;
  let agents = [first, second].map(|actor| actor.who.name());
  let messages = notice.messages();
  // Without the file it is empty.
  let now = |file: &str| fs::read_to_string(project.join(file)).unwrap_or_default();
  // How the notice was after each turn, as far as it came.
  let mut notices = Vec::new();
  for (message, place) in messages.iter().zip([0, 1, 0]) {
    window.turn(&accounts[place], message, &mut deny).await?;
    if window.view.ends().last() != Some(&&Ended::Done) {
      break;
    }
    notices.push(now(NOTICE));
  }

  let log = trial.log(chat)?;
  show::log(&log);
  let after = files(&project)?;
  let said = messages
    .iter()
    .zip([0, 1, 0])
    .map(|(message, place)| (&**message, agents[place]));
  let seen = Evidence {
    entries: &window.view.entries,
    log: &log,
    before: &before,
    after: &after,
    ours: &OURS,
  };
  let mut doubts = whole::doubts(&seen, &said.collect::<Vec<_>>()[..window.view.ends().len()]);
  if let [_, then, last] = &notices[..] {
    let table = now(TIMETABLE);
    doubts.extend(notice.doubts(agents, &log, &table, [then, last]));
  }
  if let [one, other] = &models[..] {
    let asked = [requests(one), requests(other)];
    for (agent, asked) in agents.into_iter().zip(&asked) {
      doubts.extend(whole::asked_twice(agent, asked));
    }
    if notices.len() == messages.len() {
      doubts.extend(notice.untold(agents, [&asked[0], &asked[1]]));
    }
  }
  let [first, second] = agents;
  Ok(Proof {
    claim: format!("{second} went on where {first} was, and then {first} where {second} was, and each knew the rest."),
    doubts,
  })
}
