use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sha2::{Digest, Sha256};
use simpleharness_link::approval::FarReaching;
use simpleharness_link::on_screen::Act;
use simpleharness_link::tools::{Became, OfProgram, Refusal};
use tokio::task::spawn_blocking;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::mouse::Held;
use super::refused::{always_refused, far_reaching};
use super::{Computer, app};
use crate::conversation::Programs;
use crate::hands::look::{at_original_path, signature};
use crate::hands::{App, Program, Refused, Wish};
use crate::tools::approval::{Need, NotAllowed, name_of};
use crate::tools::door::Asks;
use crate::work::on_screen::Showing;

// Program decisions are numbered from one in the order reported during this call.
const INPUT: u32 = 0;

pub struct Permit {
  pub showing: Showing,
  computer: Arc<Computer>,
  programs: Programs,
  asks: Asks,
  script: String,
  /// The person is asked for nothing twice in a call, also not after a no.
  answers: Mutex<Vec<(Asked, Result<(), Refused>)>>,
  told: Mutex<Vec<(String, Became)>>,
  mouse: Mutex<Option<Held>>,
  // Deny writes and replacement from the last check through launch and use.
  files: Mutex<Vec<File>>,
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
      if !at_original_path(path) || signature::of_file(path) != app.signer {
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
    }
  }

  /// It can take as long as a person takes. The refusal is for the model.
  pub async fn may(&self, wish: &Wish) -> Result<(), Refused> {
    // The hands restore the pointer and disarm Esc before asking, even for an already approved app.
    if matches!(wish, Wish::App(_)) {
      locked(&self.mouse).take();
    }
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
    answers
      .iter()
      .filter_map(|(_, answer)| answer.as_ref().err())
      .filter(|error| error.decision.is_some())
      .map(|error| error.why.clone())
      .collect()
  }

  async fn may_use(&self, app: &App) -> Result<(), Refused> {
    let asked = Asked::App(app.clone());
    if let Some(answer) = self.answered(&asked) {
      return answer;
    }
    let simulated = self.computer.simulated_apps;
    let refused = |why| Refused {
      why,
      decision: Some(self.becomes(app, Became::NeverAllowed)),
    };
    let Checked { digest, warning, file } = check(app, simulated).await.map_err(refused)?;
    drop(file);
    if let Err(error) = self.ask_for(&Wish::App(app.clone()), warning, digest).await {
      return self.keep(asked, Err(error));
    }
    if digest.is_some() {
      let now = check(app, simulated).await.map_err(refused)?;
      if now.digest != digest || now.warning != warning {
        return self.keep(asked, Err(refused(CHANGED.into())));
      }
      locked(&self.files).extend(now.file);
    }
    self.keep(asked, Ok(()))
  }

  async fn may_have_the_mouse(&self, wish: &Wish) -> Result<(), Refused> {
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
        Ok(())
      }
      Err(why) => {
        // Nothing else would say that it waits no longer.
        self.showing.does(Act::Rests);
        Err(why.into())
      }
    }
  }

  async fn ask_for(
    &self,
    wish: &Wish,
    far_reaching: Option<FarReaching>,
    digest: Option<[u8; 32]>,
  ) -> Result<(), Refused> {
    let answer = if let Some(proof) = &self.computer.proof {
      proof.allow.may(self.asks.who(), wish).await.map_err(NotAllowed::Denied)
    } else {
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
      self.asks.permission(need).await.map(drop)
    };
    answer.map_err(|error| {
      let decision = match (wish, &error) {
        (_, NotAllowed::Failed(_)) => None,
        (Wish::App(app), NotAllowed::Denied(_)) => Some(self.becomes(app, Became::Denied)),
        (Wish::App(app), NotAllowed::Rule(_)) => Some(self.becomes(app, Became::NeverAllowed)),
        (Wish::MouseAndKeyboard(_), _) => Some(INPUT),
      };
      Refused {
        why: error.to_string(),
        decision,
      }
    })
  }

  fn answered(&self, asked: &Asked) -> Option<Result<(), Refused>> {
    let answers = locked(&self.answers);
    let known = answers.iter().find(|(known, _)| known == asked);
    known.map(|(_, answer)| answer.clone())
  }

  fn keep(&self, asked: Asked, answer: Result<(), Refused>) -> Result<(), Refused> {
    locked(&self.answers).push((asked, answer.clone()));
    answer
  }

  fn becomes(&self, app: &App, became: Became) -> u32 {
    let name = name_of(app, self.asks.hidden());
    let mut told = locked(&self.told);
    let new = (name.clone(), became);
    if let Some(index) = told.iter().position(|known| known == &new) {
      return index as u32 + 1;
    }
    told.push(new);
    self.tell(name, became);
    told.len() as u32
  }

  pub fn ended_by(&self, decision: u32) {
    let (name, refusal) = match decision {
      INPUT => (String::new(), Refusal::MouseAndKeyboard),
      number => match locked(&self.told).get(number as usize - 1) {
        Some((name, Became::Denied)) => (name.clone(), Refusal::User),
        Some((name, Became::NeverAllowed)) => (name.clone(), Refusal::Rule),
        _ => return,
      },
    };
    self.tell(name, Became::EndedBy(refusal));
  }

  fn tell(&self, name: String, became: Became) {
    self.programs.tell(OfProgram {
      call: self.asks.call().into(),
      helper: self.asks.who().helper,
      name,
      became,
    });
  }
}
