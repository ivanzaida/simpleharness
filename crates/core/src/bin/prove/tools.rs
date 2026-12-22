//! `prove <agent>`: one agent uses every tool.

use serde_json::json;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::question::Who as Asker;

use super::arguments::{Actor, Who};
use super::model::{Model, Say};
use super::runner::{StandIns, local};
use super::sample::{BROKEN, RIGHT_LINES, WRONG_LINE};
use super::trial::Trial;
use super::verdict::{Evidence, OURS, doubts, files, foreign};
use super::window::{Source, Trouble, Window};
use super::{Proof, fake, sample, show};

/// Reads the broken file, corrects it and says so.
fn script(who: Who) -> Vec<Say> {
  let edit = json!({"path": BROKEN, "old_string": WRONG_LINE, "new_string": RIGHT_LINES[0]});
  let says = [
    fake::call(who, "read_file", json!({"path": BROKEN})),
    fake::call(who, "edit_file", edit),
    Say::text("The separator was a semicolon, and the data has commas."),
  ];
  fake::look(who).into_iter().chain(says).collect()
}

/// Nothing in this task has to be asked for.
fn no(_: &Asker, _: &Question) -> Reply {
  Reply::Dropped
}

pub async fn prove(trial: &Trial, agent: &Actor, source: &Source) -> Result<Proof, Trouble> {
  let project = trial.project();
  sample::write(&project)?;
  let before = files(&project)?;
  let model = match source {
    Source::Scripted => Some(Model::start(script(agent.who)).await),
    Source::Real { .. } => None,
  };
  let mut instead = StandIns::default();
  if let Some(model) = &model {
    instead.put(agent.who, model);
  }

  let mut window = Window::open(&local(&trial.data(), &instead)?).await?;
  let accounts = window.hire(&[(agent, model.as_ref())], source).await?;
  let chat = window.begin(&project, Mode::Write).await?;
  window.turn(&accounts[0], sample::PROMPT, &mut no).await?;

  let log = trial.log(chat)?;
  show::log(&log);
  let after = files(&project)?;
  let mut doubts = doubts(&Evidence {
    entries: &window.view.entries,
    log: &log,
    before: &before,
    after: &after,
    ours: &OURS,
  });
  let done = doubts.is_empty();
  doubts.extend(sample::doubts(&after).filter(|_| done));
  if let Some(model) = model {
    let offered = fake::offered(agent.who, &OURS, &model.asked());
    println!(
      "\n--- tools {} was offered\n{}",
      agent.who.name(),
      offered.names.join(", ")
    );
    doubts.extend(foreign(agent.who.name(), &offered, done));
  }
  Ok(Proof {
    claim: format!(
      "{} repaired the sample, and the tool log explains every change.",
      agent.who.name()
    ),
    doubts,
  })
}
