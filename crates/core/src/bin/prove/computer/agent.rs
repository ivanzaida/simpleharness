use std::path::Path;
use std::time::Duration;

use serde_json::json;
use simpleharness_core::hands::Largest;
use simpleharness_link::agent::Model as Offered;
use simpleharness_link::approval::{Decision, Mode};
use simpleharness_link::chat::{ChatId, Question, Reply as Answer};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::question::{Picked, PlanReply, Who as Asker};
use simpleharness_link::turn::{Ended, FailureKind};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

use super::super::arguments::{Actor, Who};
use super::super::fake;
use super::super::model::{Model, Say};
use super::super::runner::{StandIns, local};
use super::super::trial::Trial;
use super::super::window::{Source, Trouble, Window, unexpected};
use super::measure::{last_answer, tokens, unfinished, was_ended_by_esc};
use super::tasks::{Task, message};
use super::{Terms, Worked, limit, unless};

pub const TO_QUESTIONS: &str = "Yes. Do all that the task says, without asking me again.";
const TO_APPROVALS: &str = "No. Do it in the window that the task names, and in no other way.";

const TO_ASK: Duration = Duration::from_secs(90);
const TO_STOP: Duration = Duration::from_secs(30);
const TO_SETTLE: Duration = Duration::from_secs(15);
const PAUSE: Duration = Duration::from_millis(100);

pub struct Agent<'a> {
  pub actor: &'a Actor,
  pub source: &'a Source,
  pub list: bool,
  pub without_input: bool,
  pub about: About,
}

pub struct About {
  pub version: Option<String>,
  pub model: String,
  /// `None` if it sees no pictures.
  pub sees: Option<Largest>,
}

impl About {
  pub async fn ask(actor: &Actor, source: &Source, over: &CancellationToken) -> Result<Self, Trouble> {
    if let Source::Scripted = source {
      return Ok(Self {
        version: None,
        model: "a scripted one".into(),
        sees: None,
      });
    }
    let trial = Trial::begin()?;
    let asked = unless(over, timeout(TO_ASK, Self::ask_runner(&trial, actor, source))).await;
    if let Err(left) = trial.end().await {
      println!("\n{left}");
    }
    asked?.unwrap_or_else(|_| Err(format!("{} does not say which models it has.", actor.who.name()).into()))
  }

  async fn ask_runner(trial: &Trial, actor: &Actor, source: &Source) -> Result<Self, Trouble> {
    let window = Window::open(&local(&trial.data(), &StandIns::default())?).await?;
    let account = window.hire(&[(actor, None)], source).await?.remove(0);
    // Whoever is signed out hears it here.
    window.ask(Ask::Standing(account.clone())).await?;
    let installed = match window.ask(Ask::Installed(account.clone())).await? {
      Reply::Installed(installed) => installed,
      other => return Err(unexpected(&other)),
    };
    let models = match window.ask(Ask::Models(account)).await? {
      Reply::Models(models) | Reply::DocumentedModels(models) => models,
      other => return Err(unexpected(&other)),
    };
    let model = match &actor.model {
      Some(id) => models.iter().find(|model| model.id == *id),
      None => models.first(),
    };
    Ok(Self {
      version: installed.map(|installed| installed.version),
      model: match (model, &actor.model) {
        (Some(model), _) => name(model),
        (None, Some(id)) => format!("`{id}`"),
        (None, None) => "not known".into(),
      },
      sees: sees(actor.who, model),
    })
  }
}

fn name(model: &Offered) -> String {
  let mut name = model.name.clone();
  if model.id != model.name {
    name += &format!(" (`{}`)", model.id);
  }
  match &model.limited_as {
    Some(now) if !model.name.contains(now) => format!("{name}, now {now}"),
    _ => name,
  }
}

/// `modules/computer-use.md` says under "Pictures" where the sizes are from.
fn sees(who: Who, model: Option<&Offered>) -> Option<Largest> {
  let (side, pixels) = match who {
    Who::Claude => (1920, 1920 * 1080),
    Who::Codex => (1600, 1600 * 900),
    Who::DeepSeek => (1920, 1300 * 1300),
  };
  let is_blind = model.is_some_and(|model| model.sees_pictures == Some(false));
  (!is_blind).then_some(Largest { side, pixels })
}

impl Agent<'_> {
  pub async fn work(&self, task: &dyn Task, trial: &Trial, folder: &Path) -> Result<Worked, Trouble> {
    let who = self.actor.who;
    let model = match self.source {
      Source::Scripted => {
        let code = task
          .script(folder)
          .ok_or("Nobody has written a script for this task.")?;
        // It does all of the task in one call, and that is more than a call usually has time for.
        let seconds = limit().as_secs().max(1);
        let arguments = json!({"code": code, "description": task.name(), "timeout": seconds});
        let says = [fake::call(who, "computer", arguments), Say::text("It is done.")];
        Some(Model::start(says).await)
      }
      Source::Real { .. } => None,
    };
    let mut instead = StandIns::default();
    if let Some(model) = &model {
      instead.put(who, model);
    }
    instead.computer = Some(Terms {
      apps: task.apps(folder).into_iter().map(|app| app.program).collect(),
      list: self.list,
      sees: self.about.sees,
      without_input: self.without_input,
    });

    let mut window = Window::open(&local(&trial.data(), &instead)?).await?;
    let account = window
      .hire(&[(self.actor, model.as_ref())], self.source)
      .await?
      .remove(0);
    let chat = window.begin(&trial.project(), Mode::Read).await?;
    let began = Instant::now();
    window.say(&account, &message(task, folder)).await?;
    let is_over = |window: &Window| !window.view.ends().is_empty();
    let is_stopped = |window: &Window| was_ended_by_esc(&window.view.entries);
    let mut person = person;
    let in_time = window.until(&mut person, |window| is_over(window) || is_stopped(window));
    let is_late = match timeout(limit(), in_time).await {
      Ok(heard) => heard.map(|()| false)?,
      Err(_) => true,
    };
    let took = began.elapsed();
    if !is_over(&window) {
      // It can have ended meanwhile, and then there is nothing to stop.
      if let Err(why) = window.ask(Ask::Stop(chat)).await {
        window.printer.note(&why.to_string());
      }
      if let Ok(heard) = timeout(TO_STOP, window.until(&mut person, is_over)).await {
        heard?;
      }
    }
    settle(trial, chat).await;

    let failure = window.view.ends().into_iter().find_map(|ended| match ended {
      Ended::Failed(failure) => Some(failure.kind.clone()),
      _ => None,
    });
    Ok(Worked {
      took,
      is_late,
      answer: last_answer(&window.view.entries),
      chat: Some(chat),
      tokens: tokens(&window.view.entries),
      why_all_is_over: match failure {
        _ if is_stopped(&window) => Some("Esc was pressed."),
        Some(FailureKind::NotInstalled) => Some("The agent is not installed."),
        Some(FailureKind::SignedOut) => Some("The agent is signed out."),
        Some(FailureKind::KeyRefused) => Some("The key was refused."),
        Some(FailureKind::AtLimit { .. }) => Some("The account is at its limit."),
        _ => None,
      },
      failed: failure.is_some(),
    })
  }
}

fn person(_: &Asker, question: &Question) -> Answer {
  match question {
    Question::Approval(_) => Answer::Decision(Decision::Deny {
      why: Some(TO_APPROVALS.into()),
    }),
    Question::Choices(choices) => {
      let answer = Picked {
        labels: Vec::new(),
        words: Some(TO_QUESTIONS.into()),
      };
      Answer::Picked(vec![answer; choices.len()])
    }
    Question::Plan(_) => Answer::Plan(PlanReply::Start { allow_edits: false }),
    Question::InPage(_) => Answer::InPage { done: false },
    Question::ToRun(_) | Question::OfScript(_) | Question::GoesOn(_) | Question::NewChat(_) => Answer::Dropped,
  }
}

/// The record of a call that was stopped, with all that it did, comes some seconds later. The runner could end before that.
async fn settle(trial: &Trial, chat: ChatId) {
  let until = Instant::now() + TO_SETTLE;
  while Instant::now() < until && !trial.log(chat).is_ok_and(|log| unfinished(&log).is_empty()) {
    sleep(PAUSE).await;
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn offered(id: &str, name: &str, limited_as: Option<&str>, sees_pictures: Option<bool>) -> Offered {
    Offered {
      id: id.into(),
      name: name.into(),
      efforts: Vec::new(),
      context_window: None,
      limited_as: limited_as.map(Into::into),
      sees_pictures,
    }
  }

  #[test]
  fn prove_computer_names_the_model_that_an_agent_takes_by_itself() {
    let default = offered("default", "Default (recommended)", Some("Opus"), None);
    assert_eq!(name(&default), "Default (recommended) (`default`), now Opus");
    assert_eq!(name(&offered("opus", "Opus", Some("Opus"), None)), "Opus (`opus`)");
    assert_eq!(name(&offered("gpt-6", "gpt-6", None, None)), "gpt-6");
  }

  #[test]
  fn prove_computer_gives_no_pictures_to_a_model_that_sees_none() {
    let blind = offered("deepseek-v4-pro", "DeepSeek V4 Pro", None, Some(false));
    assert_eq!(sees(Who::DeepSeek, Some(&blind)), None);
    for who in [Who::Claude, Who::Codex, Who::DeepSeek] {
      let largest = sees(who, None).unwrap();
      assert!(largest.pixels <= largest.side * largest.side);
    }
  }
}
