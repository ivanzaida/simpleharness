use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sha2::{Digest, Sha256};
use simpleharness_link::approval::FarReaching;
use simpleharness_link::on_screen::Act;
use simpleharness_link::tools::{Became, OfProgram};
use tokio::task::spawn_blocking;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::mouse::Held;
use super::refused::{always_refused, far_reaching};
use super::{Computer, app};
use crate::conversation::Programs;
use crate::hands::look::signature;
use crate::hands::{App, Program, Wish};
use crate::tools::approval::{Need, name_of};
use crate::tools::door::Asks;
use crate::tools::path::plain;
use crate::work::on_screen::Showing;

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
  // Deny writes and replacement from the last check through launch and use.
  files: Mutex<Vec<File>>,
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

struct Checked {
  file: Option<File>,
  digest: Option<[u8; 32]>,
  warning: Option<FarReaching>,
}

const CHANGED: &str = "The program changed or could not be verified. Open it again to ask for the current program.";

async fn check(app: &App, simulated: bool) -> Result<Checked, String> {
  let app = app.clone();
  spawn_blocking(move || {
    let mut file = None;
    let mut digest = None;
    if !simulated && let Program::File(name) = &app.program {
      let path = Path::new(name);
      let mut opened = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|_| CHANGED)?;
      let real = path.canonicalize().map_err(|_| CHANGED)?;
      if plain(&real) != plain(path) || signature::of_file(path) != app.signer {
        return Err(CHANGED.into());
      }
      let mut hash = Sha256::new();
      let mut bytes = [0; 16 * 1024];
      loop {
        let count = opened.read(&mut bytes).map_err(|_| CHANGED)?;
        if count == 0 {
          break;
        }
        hash.update(&bytes[..count]);
      }
      digest = Some(hash.finalize().into());
      file = Some(opened);
    }
    if let Some(why) = always_refused(&app) {
      return Err(why);
    }
    Ok(Checked {
      file,
      digest,
      warning: far_reaching(&app),
    })
  })
  .await
  .map_err(|_| CHANGED)?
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
      files: Mutex::default(),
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
    let simulated = self.computer.simulated_apps;
    let refused = || self.becomes(app, Became::NeverAllowed);
    let Checked { digest, warning, file } = check(app, simulated).await.inspect_err(|_| refused())?;
    drop(file);
    let answer = self.ask_for(&Wish::App(app.clone()), warning, digest).await;
    if answer.is_err() {
      self.becomes(app, Became::Denied);
      return self.keep(asked, answer);
    }
    if digest.is_some() {
      let now = check(app, simulated).await.inspect_err(|_| refused())?;
      if now.digest != digest || now.warning != warning {
        refused();
        return self.keep(asked, Err(CHANGED.into()));
      }
      locked(&self.files).extend(now.file);
    }
    self.keep(asked, Ok(()))
  }

  async fn may_have_the_mouse(&self, wish: &Wish) -> Result<(), String> {
    let asked = Asked::MouseAndKeyboard;
    match self.answered(&asked) {
      Some(answer) => answer?,
      None => {
        let answer = self.ask_for(wish, None, None).await;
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

  async fn ask_for(
    &self,
    wish: &Wish,
    far_reaching: Option<FarReaching>,
    digest: Option<[u8; 32]>,
  ) -> Result<(), String> {
    if let Some(proof) = &self.computer.proof {
      return proof.allow.may(self.asks.who(), wish).await;
    }
    let script = self.script.clone();
    let need = match wish {
      Wish::App(app) => Need::App {
        app: app.clone(),
        far_reaching,
        digest,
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
