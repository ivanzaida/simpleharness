use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use simpleharness_link::approval::FarReaching;
use simpleharness_link::on_screen::Act;
use simpleharness_link::tools::{Became, OfProgram};
use tokio::task::spawn_blocking;

use super::mouse::Held;
use super::refused::{always_refused, far_reaching};
use super::{Computer, app};
use crate::conversation::Programs;
use crate::hands::{App, Wish};
use crate::tools::approval::{Need, name_of};
use crate::tools::door::Asks;
use crate::work::on_screen::Showing;

/// Of one call: what it was allowed, and the mouse for as long as it has it.
pub struct Permit {
  pub showing: Showing,
  computer: Arc<Computer>,
  programs: Programs,
  asks: Asks,
  script: String,
  /// The person is asked for nothing twice in a call, also not after a no.
  answers: Mutex<Vec<(Asked, Result<(), String>)>>,
  told: Mutex<Vec<(String, Became)>>,
  mouse: Mutex<Option<Held>>,
  gave_the_mouse_back: AtomicBool,
}

#[derive(Clone, PartialEq)]
enum Asked {
  App(App),
  MouseAndKeyboard,
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Permit {
  pub fn new(computer: Arc<Computer>, programs: Programs, showing: Showing, asks: Asks, script: String) -> Self {
    Self {
      showing,
      computer,
      programs,
      asks,
      script,
      answers: Mutex::default(),
      told: Mutex::default(),
      mouse: Mutex::default(),
      gave_the_mouse_back: AtomicBool::new(false),
    }
  }

  /// It can take as long as a person takes. The refusal is for the model.
  pub async fn may(&self, wish: &Wish) -> Result<(), String> {
    let app = app(wish);
    self.may_use(app).await?;
    if let Wish::MouseAndKeyboard(_) = wish {
      self.may_have_the_mouse(wish).await?;
    }
    // Last of all, for it can have broken off while somebody was asked or waited for.
    self.showing.can_be_seen().await?;
    self.becomes(app, Became::Used);
    Ok(())
  }

  /// Nobody else may have it before the hands have ended.
  pub fn into_mouse(self) -> Option<Held> {
    self.mouse.into_inner().unwrap_or_else(PoisonError::into_inner)
  }

  /// What the person has said meanwhile, for no program can say that in their place.
  pub fn refusals(&self) -> Vec<String> {
    let answers = locked(&self.answers);
    answers.iter().filter_map(|(_, answer)| answer.clone().err()).collect()
  }

  async fn may_use(&self, app: &App) -> Result<(), String> {
    let asked = Asked::App(app.clone());
    if let Some(answer) = self.answered(&asked) {
      return answer;
    }
    let looked_at = app.clone();
    let kind = spawn_blocking(move || (always_refused(&looked_at), far_reaching(&looked_at))).await;
    let far_reaching = match kind {
      Ok((None, far_reaching)) => far_reaching,
      Ok((Some(why), _)) => {
        self.becomes(app, Became::NeverAllowed);
        return Err(why);
      }
      Err(_) => return Err("What kind of app this is could not be found out, so it cannot be used.".into()),
    };
    let answer = self.ask_for(&Wish::App(app.clone()), far_reaching).await;
    if answer.is_err() {
      self.becomes(app, Became::Denied);
    }
    self.keep(asked, answer)
  }

  async fn may_have_the_mouse(&self, wish: &Wish) -> Result<(), String> {
    let asked = Asked::MouseAndKeyboard;
    match self.answered(&asked) {
      Some(answer) => answer?,
      None => {
        let answer = self.ask_for(wish, None).await;
        self.keep(asked, answer)?;
      }
    }
    if locked(&self.mouse).is_some() {
      return Ok(());
    }
    let agent = &self.asks.who().agent;
    let waits_for = |other: &str| self.showing.waits_for_the_mouse(other);
    match self.computer.mouse.take(self.computer.patience, agent, waits_for).await {
      Ok(held) => {
        *locked(&self.mouse) = Some(held);
        // The hands say it only once in a call.
        if self.gave_the_mouse_back.swap(false, Ordering::Relaxed) {
          self.showing.does(Act::HasTheMouse(true));
        }
        Ok(())
      }
      Err(why) => {
        // Nothing else would say that it waits no longer.
        self.showing.does(Act::Rests);
        Err(why)
      }
    }
  }

  async fn ask_for(&self, wish: &Wish, far_reaching: Option<FarReaching>) -> Result<(), String> {
    if let Some(proof) = &self.computer.proof {
      return proof.allow.may(self.asks.who(), wish).await;
    }
    let script = self.script.clone();
    let need = match wish {
      Wish::App(app) => Need::App {
        app: app.clone(),
        far_reaching,
        script,
      },
      Wish::MouseAndKeyboard(_) => Need::MouseAndKeyboard { script },
    };
    self.asks.allow_and_tell(need, || self.gives_the_mouse_back()).await
  }

  /// A person can take hours to answer, and others could not use it all that time. The hands ask for it again before they do.
  fn gives_the_mouse_back(&self) {
    if locked(&self.mouse).take().is_some() {
      self.gave_the_mouse_back.store(true, Ordering::Relaxed);
      self.showing.does(Act::HasTheMouse(false));
    }
  }

  fn answered(&self, asked: &Asked) -> Option<Result<(), String>> {
    let answers = locked(&self.answers);
    let known = answers.iter().find(|(known, _)| known == asked);
    known.map(|(_, answer)| answer.clone())
  }

  fn keep(&self, asked: Asked, answer: Result<(), String>) -> Result<(), String> {
    locked(&self.answers).push((asked, answer.clone()));
    answer
  }

  fn becomes(&self, app: &App, became: Became) {
    let name = name_of(app);
    let mut told = locked(&self.told);
    let new = (name.clone(), became);
    if told.contains(&new) {
      return;
    }
    told.push(new);
    self.programs.tell(OfProgram {
      call: self.asks.call().into(),
      helper: self.asks.who().helper,
      name,
      became,
    });
  }
}
