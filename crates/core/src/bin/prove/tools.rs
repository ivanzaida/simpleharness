//! `prove <agent>`: one agent uses every tool.

use std::fs;

use simpleharness_core::tools::path::plain;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::Reply;
use simpleharness_link::server::ServerState;
use simpleharness_link::settings::Change;
use simpleharness_link::turn::Ended;

use super::arguments::Actor;
use super::model::Model;
use super::runner::{StandIns, local};
use super::trial::Trial;
use super::verdict::{Evidence, OURS, doubts, files, foreign};
use super::window::{Source, Trouble, Window};
use super::{Proof, fake, sample, show};
use person::Person;
use site::Site;
use task::{ALSO_OFFERED, COUNT_OFFERED, SERVER, SHELF_FOUND, Task, Words};

mod person;
mod site;
mod task;
mod verdict;

/// With `google` the search asks Google, which mostly tells nothing about the agent: it does not want programs. The
/// browser and the tool are the real ones in any case.
pub async fn prove(trial: &Trial, agent: &Actor, google: bool, source: &Source) -> Result<Proof, Trouble> {
  let project = trial.project();
  let words = Words::new()?;
  let site = Site::open(&words).await?;
  let task = Task {
    words,
    notice: site.notice(),
    agent: agent.who.name(),
  };
  task.write(&project)?;
  let before = files(&project)?;
  let mut instead = StandIns::default();
  if !google {
    instead.engine = Some(site.engine());
  }
  let model = match source {
    Source::Scripted => Some(Model::start(task.script(agent.who)).await),
    Source::Real { .. } => None,
  };
  if let Some(model) = &model {
    instead.put(agent.who, model);
  }

  let mut window = Window::open(&local(&trial.data(), &instead)?).await?;
  let accounts = window.hire(&[(agent, model.as_ref())], source).await?;
  window.change(Change::AddServer(site.server())).await?;
  connect(&mut window).await?;
  let chat = window.begin(&project, Mode::Write).await?;
  let person = Person {
    task: &task,
    folder: plain(&project.canonicalize()?),
  };
  let mut answers = |who: &_, question: &_| person.answer(who, question);
  window.turn(&accounts[0], &task.message(), &mut answers).await?;

  let log = trial.log(chat)?;
  show::log(&log);
  let after = files(&project)?;
  let signs = task.signs();
  let offered: Vec<&str> = OURS.into_iter().chain(ALSO_OFFERED).collect();
  // The chat has the tool that was found under its own name.
  let ours: Vec<&str> = ALSO_OFFERED
    .into_iter()
    .chain(signs.iter().map(|sign| sign.tool))
    .collect();
  let mut doubts = doubts(&Evidence {
    entries: &window.view.entries,
    log: &log,
    before: &before,
    after: &after,
    ours: &ours,
  });
  let done = doubts.is_empty();
  // An agent that did not come to its end has not used all of them, and why it did not is what counts then.
  let ended = matches!(window.view.ends().last(), Some(Ended::Done));
  if ended {
    let text = |path: &str| fs::read_to_string(project.join(path)).ok();
    doubts.extend(verdict::doubts(&task, &window.view.entries, &log, text));
    doubts.extend(sample::doubts(&after));
  }
  if let Some(model) = model {
    let asked = model.asked();
    let seen = |asked: &[_]| fake::offered(agent.who, &offered, asked);
    let (first, all) = (seen(asked.get(..1).unwrap_or_default()), seen(&asked));
    println!("\n--- tools {} was offered\n{}", task.agent, all.names.join(", "));
    doubts.extend(foreign(task.agent, &all, done));
    doubts.extend(verdict::late(task.agent, &first, &all));
    if ended {
      doubts.extend(verdict::untold(&task, &fake::told(agent.who, &asked)));
    }
  }
  Ok(Proof {
    claim: format!(
      "{} itself used all {} built-in tools, `{COUNT_OFFERED}` and `find_tools` by their names, and through `call_tool` \
       `{SHELF_FOUND}`, which it had to find. What each of them gave stands where it should.",
      task.agent,
      OURS.len()
    ),
    doubts,
  })
}

/// Waits until the tools of the server are there. An agent that began before would not be told of them.
async fn connect(window: &mut Window) -> Result<(), Trouble> {
  let state = |window: &Window| {
    let mut servers = window.servers.iter();
    servers
      .find(|server| server.name == SERVER)
      .map(|server| server.state.clone())
  };
  let settled = |window: &Window| !matches!(state(window), None | Some(ServerState::Connecting));
  // Nobody works yet, so nobody asks.
  window.until(&mut |_, _| Reply::Dropped, settled).await?;
  match state(window) {
    Some(ServerState::Ready { left_out: None, .. }) => Ok(()),
    other => Err(format!("The runner did not connect the MCP server of this proof: {other:?}.").into()),
  }
}
