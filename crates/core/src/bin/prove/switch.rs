//! `prove switch <agent> <agent>`: the second one goes on in the chat of the first, and the first after it. Each has to
//! know what the other one was told and what it did.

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
use notice::{Notice, Texts, texts_in};

mod notice;

pub async fn prove(trial: &Trial, first: &Actor, second: &Actor, source: &Source) -> Result<Proof, Trouble> {
  let project = trial.project();
  let notice = Notice::new()?;
  notice.write(&project)?;
  let before = files(&project)?;
  let (mut models, mut written) = (Vec::new(), Vec::new());
  if let Source::Scripted = source {
    for script in notice.scripts(first.who, second.who) {
      written.push(whole::written(&script).into_iter());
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
  // How the project was after each turn, as far as it came.
  let mut texts = Vec::new();
  for (message, place) in messages.iter().zip([0, 1, 0]) {
    window.turn(&accounts[place], message, &mut deny).await?;
    if window.view.ends().last() != Some(&&Ended::Done) {
      break;
    }
    texts.push(texts_in(&project)?);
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
  let texts = <[Texts; 3]>::try_from(texts).ok();
  if let Some(texts) = &texts {
    doubts.extend(notice.doubts(agents, &log, texts));
  }
  if let [one, other] = &models[..] {
    let asked = [requests(one), requests(other)];
    for (agent, asked) in agents.into_iter().zip(&asked) {
      doubts.extend(whole::asked_twice(agent, asked));
    }
    if texts.is_some() {
      let turns = [0, 1, 0].map(|place| (agents[place], written[place].next().unwrap_or_default()));
      doubts.extend(whole::misspoken(&window.view.entries, &turns));
      doubts.extend(notice.untold(agents, [&asked[0], &asked[1]]));
    }
  }
  let [first, second] = agents;
  Ok(Proof {
    claim: format!("{second} went on where {first} was, and then {first} where {second} was, and each knew the rest."),
    doubts,
  })
}
