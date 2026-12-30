use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use shipmap_sdk::{SdkError, UpdateOffer, VerifiedArtifact};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tempfile::TempDir;
use tokio::sync::oneshot;

use super::previous::{Package, digest_of};
use super::record::{Ended, LOG, Record};
use super::{FOLDER, Fault, Found, PACKAGES, Source, Updates, system};
use crate::agent::versions::Versions;

pub const ERRANDS: &str = "--errands-of-updates";

const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Serialize, Deserialize)]
enum Errand {
  #[cfg(feature = "testing")]
  From {
    address: String,
    key: String,
    version: String,
  },
  Look,
  Versions,
  Fetch {
    release: String,
    into: PathBuf,
  },
  Install {
    release: String,
    runner: u32,
    window: PathBuf,
  },
}

/// Nothing can take back what the SDK has begun: it registers and asks in one go, and only then says anything. So a program of its
/// own does it, which can be ended at any moment. It is also the one that is still there when the runner has gone.
pub struct Courier {
  child: Stop,
  pipes: Arc<Mutex<Pipes>>,
  /// Behind the child, which is in it until it has ended.
  folder: Option<TempDir>,
}

struct Pipes {
  input: ChildStdin,
  says: mpsc::Receiver<String>,
}

#[derive(Clone)]
pub struct Stop(Arc<Mutex<Option<Child>>>);

impl Stop {
  /// Returns when it is gone, and with it every request that it could still have sent.
  pub fn ends(&self) {
    if let Some(mut child) = locked(&self.0).take() {
      let _ = child.kill();
      let _ = child.wait();
    }
  }

  pub fn has_ended(&self) -> bool {
    locked(&self.0).is_none()
  }
}

impl Drop for Courier {
  fn drop(&mut self) {
    self.child.ends();
  }
}

/// Copying a program takes long, and nobody is to wait for that before a courier can be refused.
pub struct Program {
  file: PathBuf,
  folder: Option<TempDir>,
  data: PathBuf,
  source: Source,
}

impl Program {
  pub fn that_looks(updates: &Updates, data: &Path) -> Result<Self, Fault> {
    Ok(Self {
      file: updates.installer.program()?,
      folder: None,
      data: data.to_owned(),
      source: updates.source.clone(),
    })
  }

  pub fn that_installs(updates: &Updates, data: &Path) -> Result<Self, Fault> {
    let packages = data.join(FOLDER).join(PACKAGES);
    fs::create_dir_all(&packages)?;
    // Another courier may be in the last one still.
    let folder = tempfile::tempdir_in(packages)?;
    Ok(Self {
      file: updates.installer.program_beside(folder.path())?,
      folder: Some(folder),
      data: data.to_owned(),
      source: updates.source.clone(),
    })
  }

  pub fn starts(self) -> Result<Courier, Fault> {
    let beside = self.file.parent().ok_or(Fault::Ours)?;
    let mut command = Command::new(&self.file);
    command
      .arg(ERRANDS)
      .arg(&self.data)
      .current_dir(beside)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::null());
    system::shows_no_window(&mut command);
    let mut child = command.spawn()?;
    let (input, output) = (child.stdin.take(), child.stdout.take());
    let child = Stop(Arc::new(Mutex::new(Some(child))));
    let (Some(input), Some(output)) = (input, output) else {
      child.ends();
      return Err(Fault::Ours);
    };
    let (tell, says) = mpsc::channel();
    thread::spawn(move || {
      for line in BufReader::new(output).lines().map_while(Result::ok) {
        if tell.send(line).is_err() {
          break;
        }
      }
    });
    let courier = Courier {
      child,
      pipes: Arc::new(Mutex::new(Pipes { input, says })),
      folder: self.folder,
    };
    courier.takes(&self.source)?;
    Ok(courier)
  }
}

impl Courier {
  pub fn stop(&self) -> Stop {
    self.child.clone()
  }

  #[cfg(feature = "testing")]
  fn takes(&self, source: &Source) -> Result<(), Fault> {
    if !source.is_on_this_computer {
      return Ok(());
    }
    let from = Errand::From {
      address: source.address.clone(),
      key: source.key.clone(),
      version: source.version.to_string(),
    };
    locked(&self.pipes).does(&from, None)
  }

  #[cfg(not(feature = "testing"))]
  fn takes(&self, _: &Source) -> Result<(), Fault> {
    Ok(())
  }

  pub async fn looks(&self) -> Result<Option<Found>, Fault> {
    self.does(Errand::Look).await
  }

  pub async fn versions(&self) -> Result<Versions, Fault> {
    self.does(Errand::Versions).await
  }

  pub async fn fetches(&self, found: &Found) -> Result<Package, Fault> {
    let into = self.folder.as_ref().ok_or(Fault::Ours)?.path().to_owned();
    let release = found.release.clone();
    self.does(Errand::Fetch { release, into }).await
  }

  async fn does<T: DeserializeOwned + Send + 'static>(&self, errand: Errand) -> Result<T, Fault> {
    let pipes = self.pipes.clone();
    aside(move || locked(&pipes).does(&errand, None)).await
  }

  /// Blocks. If it fails, nothing is installed any more either.
  pub(super) fn installs(self, release: String, window: PathBuf) -> Result<(), Told> {
    let errand = Errand::Install {
      release,
      runner: std::process::id(),
      window,
    };
    let taken: Result<(), Fault> = locked(&self.pipes).does(&errand, Some(PATIENCE));
    taken.map_err(|fault| told!("update.not_started", why = fault.to_string()))?;
    // Neither ends it now. It takes the end of its input for the end of this program, so that is never closed. Its folder
    // stays as well.
    drop(locked(&self.child.0).take());
    std::mem::forget(self);
    Ok(())
  }
}

impl Pipes {
  fn does<T: DeserializeOwned>(&mut self, errand: &Errand, patience: Option<Duration>) -> Result<T, Fault> {
    let line = serde_json::to_string(errand).map_err(|_| Fault::Ours)?;
    writeln!(self.input, "{line}").map_err(|_| Fault::Ours)?;
    let said = match patience {
      Some(patience) => self.says.recv_timeout(patience).ok(),
      None => self.says.recv().ok(),
    };
    let said = said.ok_or(Fault::Ours)?;
    serde_json::from_str::<Result<T, Fault>>(&said).unwrap_or(Err(Fault::Ours))
  }
}

/// A thread of the runtime would keep the runner from ending for as long as this takes.
pub async fn aside<T: Send + 'static>(work: impl FnOnce() -> Result<T, Fault> + Send + 'static) -> Result<T, Fault> {
  let (tell, told) = oneshot::channel();
  thread::spawn(move || drop(tell.send(work())));
  told.await.unwrap_or(Err(Fault::Ours))
}

struct Errands {
  source: Source,
  data: PathBuf,
  offer: Option<UpdateOffer>,
  package: Option<VerifiedArtifact>,
}

/// `given` is the folder of the data. What it is to do comes line by line, and each gets one line as its answer.
pub fn runs_errands(mut given: impl Iterator<Item = OsString>) -> ExitCode {
  let Some(data) = given.next() else {
    return ExitCode::from(2);
  };
  let mut errands = Errands {
    source: Source::ours(),
    data: data.into(),
    offer: None,
    package: None,
  };
  let mut input = BufReader::new(io::stdin());
  loop {
    let mut line = String::new();
    if !matches!(input.read_line(&mut line), Ok(1..)) {
      return ExitCode::SUCCESS;
    }
    let Ok(errand) = serde_json::from_str(&line) else {
      return ExitCode::FAILURE;
    };
    let said = match errand {
      #[cfg(feature = "testing")]
      Errand::From { address, key, version } => {
        errands.source = Source::of_a_test(&address, &key, &version);
        says(&Ok(()))
      }
      Errand::Look => says(&errands.looks()),
      Errand::Versions => says(&errands.source.versions()),
      Errand::Fetch { release, into } => says(&errands.fetches(&release, &into)),
      Errand::Install {
        release,
        runner,
        window,
      } => match errands.takes_over(&release, runner) {
        Ok((package, runner)) => {
          if says(&Ok(())).is_err() {
            return ExitCode::FAILURE;
          }
          let _ = input.read_to_end(&mut Vec::new());
          return errands.installs(&package, runner, &window);
        }
        Err(fault) => says::<()>(&Err(fault)),
      },
    };
    if said.is_err() {
      return ExitCode::FAILURE;
    }
  }
}

fn says<T: Serialize>(answer: &Result<T, Fault>) -> io::Result<()> {
  let line = serde_json::to_string(answer)?;
  let mut output = io::stdout().lock();
  writeln!(output, "{line}")?;
  output.flush()
}

impl Errands {
  fn looks(&mut self) -> Result<Option<Found>, Fault> {
    self.offer = self.source.look(&self.data)?;
    Ok(self.offer.as_ref().map(|offer| Found::of(offer, self.source.version())))
  }

  fn fetches(&mut self, release: &str, into: &Path) -> Result<Package, Fault> {
    let offer = self.offer.as_ref().filter(|offer| offer.release_id() == release);
    let package = self.source.fetch(&self.data, offer.ok_or(Fault::Ours)?, into)?;
    let (file, digest) = (package.path().to_owned(), digest_of(package.path())?);
    // The SDK does not give the digest that was signed. Checked after ours was taken, that is the same one.
    package.reverify().map_err(SdkError::from)?;
    self.package = Some(package);
    Ok(Package { file, digest })
  }

  fn takes_over(&mut self, release: &str, runner: u32) -> Result<(VerifiedArtifact, system::Running), Fault> {
    let package = self.package.take().filter(|package| package.release_id() == release);
    let package = package.ok_or(Fault::Ours)?;
    // While it is there, nobody else can have its number.
    let runner = system::running(runner)?;
    // Without it the SDK only does not know how this ends, and nobody is told of that.
    let _ = self.source.client(&self.data.join(FOLDER))?.begin_install(&package);
    Ok((package, runner))
  }

  fn installs(&self, package: &VerifiedArtifact, runner: system::Running, window: &Path) -> ExitCode {
    let folder = self.data.join(FOLDER);
    // The end of its input comes a moment earlier, and the installer changes nothing while one of our programs runs.
    let how = match runner.ends_within(PATIENCE) {
      true => self.installer(package, &folder, window),
      false => Ended::NotBegun(told!("update.still_runs", programs = "simpleharness-runner")),
    };
    // Whoever installs it opens the window as well.
    if matches!(how, Ended::Well) {
      return ExitCode::SUCCESS;
    }
    // If it cannot be written, the window still says that nothing was installed.
    let _ = Record::ended(&folder, &how);
    match system::opens(window) {
      Ok(()) => ExitCode::SUCCESS,
      Err(_) => ExitCode::FAILURE,
    }
  }

  fn installer(&self, package: &VerifiedArtifact, folder: &Path, window: &Path) -> Ended {
    #[cfg(feature = "testing")]
    // A test that names a whole app of a Mac has it replaced in earnest.
    if self.source.is_on_this_computer && window.extension().is_none() {
      let installs = || {
        package.reverify().map_err(|error| error.to_string())?;
        fs::copy(package.path(), folder.join("installed")).map_err(|error| error.to_string())
      };
      return match installs() {
        Ok(_) => Ended::Well,
        Err(why) => Ended::NotBegun(told!("update.not_started", why)),
      };
    }
    system::installs(package, &folder.join(LOG), window)
  }
}

pub(super) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
