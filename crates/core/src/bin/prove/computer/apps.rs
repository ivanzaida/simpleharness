use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, io, thread};

use serde_json::Value;
use simpleharness_core::hands::{Handle, Program};
use simpleharness_core::process::{Launch, ProcessError, Running};
use simpleharness_core::tools::path::plain;
use tokio::process::Command;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tokio_util::task::AbortOnDropHandle;

use self::notepad::Kept;
use self::windows::Process;
use super::results;

mod notepad;
pub mod windows;

/// The sources of our small apps have it too.
pub const UNSEEN: &str = "SIMPLEHARNESS_UNSEEN";

const PAUSE: Duration = Duration::from_millis(50);
const TO_OPEN: Duration = Duration::from_secs(40);
const TO_CLOSE: Duration = Duration::from_secs(5);
const TO_END: Duration = Duration::from_secs(3);

/// The compiler that every Windows has knows C# only up to version 5.
#[derive(Debug, PartialEq, Eq)]
pub struct Small {
  pub name: &'static str,
  pub source: &'static str,
  pub libraries: &'static [&'static str],
}

#[derive(Debug)]
pub struct App {
  pub name: &'static str,
  pub program: Program,
  begins: Begins,
}

#[derive(Debug)]
enum Begins {
  Built(&'static Small),
  Started(Vec<OsString>),
  Activated(String),
  /// Explorer always runs, so it is only asked for one more window.
  Folder(PathBuf),
}

pub struct InUse {
  pub for_table: String,
  pub advice: String,
}

impl App {
  pub fn small(small: &'static Small, folder: &Path) -> Self {
    Self {
      name: small.name,
      program: file(&folder.join(small.name).with_extension("exe")),
      begins: Begins::Built(small),
    }
  }

  pub fn handbook() -> Self {
    let beside = env::current_exe().unwrap_or_default();
    Self {
      name: "simpleharness-handbook",
      program: file(&beside.with_file_name("simpleharness-handbook.exe")),
      begins: Begins::Started(Vec::new()),
    }
  }

  pub fn code(arguments: Vec<OsString>) -> Self {
    let usual = || Path::new(&env::var_os("ProgramFiles").unwrap_or_default()).join(r"Microsoft VS Code\Code.exe");
    Self {
      name: "Visual Studio Code",
      program: file(&windows::installed("Code.exe").unwrap_or_else(usual)),
      begins: Begins::Started(arguments),
    }
  }

  pub fn notepad(opens: Option<&Path>) -> Self {
    Self::packaged("Notepad", notepad::ID, opens)
  }

  pub fn calculator() -> Self {
    Self::packaged("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", None)
  }

  pub fn paint(opens: &Path) -> Self {
    Self::packaged("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App", Some(opens))
  }

  pub fn explorer(folder: &Path) -> Self {
    Self {
      name: "File Explorer",
      program: file(&explorer()),
      begins: Begins::Folder(folder.into()),
    }
  }

  fn packaged(name: &'static str, id: &str, opens: Option<&Path>) -> Self {
    let arguments = opens.map(|file| format!("\"{}\"", file.display()));
    Self {
      name,
      program: Program::AppId(id.into()),
      begins: Begins::Activated(arguments.unwrap_or_default()),
    }
  }

  /// By its name alone it could be the one of another trial that goes on beside this one.
  pub fn in_a_script(&self) -> Value {
    let (Program::File(program) | Program::AppId(program)) = &self.program;
    program.as_str().into()
  }

  pub fn in_use(&self) -> Option<InUse> {
    let name = self.name;
    if !windows::of(&self.program).is_empty() {
      return Some(InUse {
        for_table: format!("{name} was open."),
        advice: format!("{name} is open, and the agent would see what is in there. Close all its windows."),
      });
    }
    let tabs = match self.is_notepad() {
      true => Kept::now().tabs(),
      false => 0,
    };
    (tabs > 0).then(|| InUse {
      for_table: format!("{name} would have shown tabs from before."),
      advice: format!(
        "{name} brings back its tabs from last time, {tabs} of them, and the agent would see those. Open it and close every \
         tab by itself, not only the window."
      ),
    })
  }

  /// What the person opens in it meanwhile can be a window of the same process, or a tab in the same window.
  pub fn ends_with_all_its_windows(&self) -> bool {
    matches!(self.begins, Begins::Activated(_))
  }

  fn is_notepad(&self) -> bool {
    self.program == Program::AppId(notepad::ID.into())
  }
}

/// As Windows says it of a running program. One that is not built yet is in a folder that is spelled so already.
fn file(path: &Path) -> Program {
  let real = path.canonicalize();
  Program::File(plain(real.as_deref().unwrap_or(path)))
}

fn windows_folder() -> PathBuf {
  env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()).into()
}

fn explorer() -> PathBuf {
  windows_folder().join("explorer.exe")
}

/// A drop ends only the programs that this one has started itself, so it has to be closed.
pub struct Opened {
  open: Vec<Open>,
  only_unseen: bool,
  trial: PathBuf,
}

#[derive(Debug, Default)]
pub struct Closed {
  pub still_open: Vec<&'static str>,
  pub tabs: Option<io::Result<PathBuf>>,
}

struct Open {
  name: &'static str,
  program: Program,
  window: Option<Handle>,
  child: Option<AbortOnDropHandle<()>>,
  process: Option<Process>,
  that_show: Option<ThatShow>,
  kept: Option<Kept>,
}

/// It blocks for as long as the app does.
type ThatShow = fn(&Path) -> Vec<Handle>;

impl Open {
  /// What was opened meanwhile can be the agent's or the person's.
  fn windows(&self, with_its_folders: &[Handle]) -> Vec<Handle> {
    let mut windows = windows::of(&self.program);
    windows.retain(|window| {
      self.window == Some(*window)
        || with_its_folders.contains(window)
        || self.process.as_ref().is_some_and(|process| process.has(*window))
    });
    windows
  }

  async fn closes(&self, trial: &Path) -> bool {
    let until = Instant::now() + TO_CLOSE;
    let mut asked: Vec<Handle> = Vec::new();
    let mut close = |windows: &[Handle]| {
      for window in windows {
        if !asked.contains(window) {
          asked.push(*window);
          windows::close(*window);
        }
      }
    };
    loop {
      close(&self.windows(&[]));
      let with_its_folders = match self.that_show {
        Some(that_show) => ask(that_show, trial, until).await.unwrap_or_default(),
        None => Vec::new(),
      };
      let open = self.windows(&with_its_folders);
      if open.is_empty() || Instant::now() > until {
        return open.is_empty();
      }
      close(&open);
      sleep(PAUSE).await;
    }
  }
}

/// On a thread that nobody waits for: one of tokio's would hold up the end of the program as well.
async fn ask(that_show: ThatShow, folder: &Path, until: Instant) -> Option<Vec<Handle>> {
  let (sender, answer) = oneshot::channel();
  let folder = folder.to_owned();
  thread::spawn(move || sender.send(that_show(&folder)));
  timeout_at(until, answer).await.ok()?.ok()
}

impl Opened {
  pub fn new(only_unseen: bool, trial: PathBuf) -> Self {
    Self {
      open: Vec::new(),
      only_unseen,
      trial,
    }
  }

  /// Nothing of the app is open before, or its windows could not be told from those of the person.
  pub async fn open(&mut self, app: &App) -> Result<Handle, String> {
    let failed = |why: &dyn std::fmt::Display| format!("{} did not start: {why}", app.name);
    if self.only_unseen && !matches!(app.begins, Begins::Built(_)) {
      return Err(failed(&"it would be seen."));
    }
    let mut open = Open {
      name: app.name,
      program: app.program.clone(),
      window: None,
      child: None,
      process: None,
      that_show: matches!(app.begins, Begins::Folder(_)).then_some(windows::that_show),
      kept: app.is_notepad().then(Kept::now),
    };
    match (&app.begins, &app.program) {
      (Begins::Built(small), Program::File(program)) => {
        let program = Path::new(program);
        build(small, program).await.map_err(|why| failed(&why))?;
        let launch = launch(program).hide_env(UNSEEN);
        let launch = if self.only_unseen {
          launch.env(UNSEEN, "1")
        } else {
          launch
        };
        open.child = Some(start(launch).map_err(|why| failed(&why))?);
      }
      (Begins::Started(arguments), Program::File(program)) => {
        // Whoever starts this from a terminal of VS Code has some of its variables, and with them it would not open a window.
        let launch = launch(Path::new(program)).args(arguments);
        let launch = launch
          .hide_env("VSCODE_")
          .hide_env("ELECTRON_")
          .hide_env("SIMPLEHARNESS_");
        open.child = Some(start(launch).map_err(|why| failed(&why))?);
      }
      (Begins::Activated(arguments), Program::AppId(id)) => {
        open.process = windows::activate(id, arguments).map_err(|why| failed(&why.message()))?;
      }
      (Begins::Folder(folder), _) => {
        let asked = Command::new(explorer()).arg(folder).spawn();
        asked.map_err(|why| failed(&why))?;
      }
      (begins, program) => unreachable!("{program:?} does not begin by {begins:?}"),
    }
    let place = self.open.len();
    self.open.push(open);
    let until = Instant::now() + TO_OPEN;
    loop {
      if let Some(window) = windows::of(&app.program).first() {
        self.open[place].window = Some(*window);
        return Ok(*window);
      }
      if Instant::now() > until {
        return Err(failed(&format!("no window after {} seconds.", TO_OPEN.as_secs())));
      }
      sleep(PAUSE).await;
    }
  }

  pub async fn close(&mut self) -> Closed {
    let mut closed = Closed::default();
    for mut open in self.open.drain(..) {
      // It asks whether to save, or it hangs. One that has closed gets a moment to write down what it keeps.
      let patience = if open.closes(&self.trial).await {
        TO_END
      } else {
        Duration::ZERO
      };
      if let Some(process) = &open.process {
        let until = Instant::now() + patience;
        while !process.has_ended() && Instant::now() < until {
          sleep(PAUSE).await;
        }
        process.end();
      }
      if let Some(mut child) = open.child.take()
        && timeout(patience, &mut child).await.is_err()
      {
        child.abort();
        let _ = child.await;
      }
      let until = Instant::now() + TO_CLOSE;
      while !windows::of(&open.program).is_empty() && Instant::now() < until {
        sleep(PAUSE).await;
      }
      if !windows::of(&open.program).is_empty() {
        closed.still_open.push(open.name);
      } else if let Some(kept) = &open.kept {
        let now = Kept::now();
        if !kept.has_all_of(&now) {
          let folder = results::make("notepad", "", |path| fs::create_dir(path));
          closed.tabs = Some(folder.and_then(|(folder, ())| kept.move_what_is_new(&now, &folder).map(|()| folder)));
        }
      }
    }
    closed
  }
}

fn launch(program: &Path) -> Launch {
  Launch::new(program.into(), program.parent().unwrap_or(program))
}

fn start(launch: Launch) -> Result<AbortOnDropHandle<()>, ProcessError> {
  let running = launch.start()?;
  Ok(AbortOnDropHandle::new(tokio::spawn(listen(running))))
}

/// A program whose output nobody reads stands still once the pipe is full.
async fn listen(mut running: Running) {
  while let Ok(Some(_)) = running.next_line().await {}
}

async fn build(small: &Small, program: &Path) -> Result<(), String> {
  let compiler = windows_folder().join(r"Microsoft.NET\Framework64\v4.0.30319");
  let source = program.with_extension("cs");
  let written = |error: io::Error| format!("its source could not be written: {error}");
  fs::write(&source, small.source).map_err(written)?;
  let named = |name: &str, path: &Path| {
    let mut argument = OsString::from(name);
    argument.push(path);
    argument
  };
  let mut running = Launch::new(compiler.join("csc.exe"), &compiler)
    .args(["/nologo", "/target:winexe"])
    .arg(named("/out:", program))
    .arg(named("/lib:", &compiler.join("WPF")))
    .args(small.libraries.iter().map(|library| format!("/r:{library}")))
    .arg(&source)
    .start()
    .map_err(|error| error.to_string())?;
  let mut said = Vec::new();
  while let Some(line) = running.next_line().await.map_err(|error| error.to_string())? {
    said.push(line);
  }
  let exit = running.finish().await;
  fs::remove_file(&source).map_err(written)?;
  match exit.code {
    Some(0) => Ok(()),
    _ => Err(format!("it could not be built: {}", said.join(" "))),
  }
}

#[cfg(test)]
mod tests {
  use super::super::tasks::ALL;
  use super::*;

  fn file_of(app: &App) -> &Path {
    match &app.program {
      Program::File(file) => Path::new(file),
      Program::AppId(id) => panic!("{id}"),
    }
  }

  #[tokio::test]
  async fn prove_computer_knows_which_app_is_in_use_and_closes_what_it_has_opened() {
    let trial = tempfile::tempdir().unwrap();
    let place = PathBuf::from(plain(&trial.path().canonicalize().unwrap()));
    let mut apps = Vec::new();
    let mut opened = Opened::new(true, place.clone());
    let mut windows = Vec::new();
    // The form and the list, the only ones that can stand where nobody sees them.
    for (task, name) in [(ALL[5], "form"), (ALL[6], "list")] {
      let place = place.join(name);
      fs::create_dir(&place).unwrap();
      task.prepare(&place).unwrap();
      let app = task.apps(&place).remove(0);
      assert!(app.in_use().is_none());
      windows.push(opened.open(&app).await.unwrap());
      let used = app.in_use().unwrap();
      assert_eq!(used.for_table, format!("{} was open.", app.name));
      assert!(!file_of(&app).with_extension("cs").exists());
      apps.push(app);
    }
    windows::cover(windows[0], windows[1]).unwrap();
    let [front, behind] = [windows[0], windows[1]].map(windows::place);
    assert!(
      front.left < behind.left && front.top < behind.top,
      "{front:?} {behind:?}"
    );
    assert!(
      front.right > behind.right && front.bottom > behind.bottom,
      "{front:?} {behind:?}"
    );

    let closed = opened.close().await;
    assert_eq!(closed.still_open, [""; 0]);
    assert!(closed.tabs.is_none());
    for app in apps {
      assert!(app.in_use().is_none());
      // Nothing holds it any more.
      fs::remove_file(file_of(&app)).unwrap();
    }
    trial.close().unwrap();
  }

  #[tokio::test]
  async fn prove_computer_closes_what_it_has_opened_although_explorer_does_not_answer() {
    const HANGS: Duration = Duration::from_secs(60);
    let trial = tempfile::tempdir().unwrap();
    let place = PathBuf::from(plain(&trial.path().canonicalize().unwrap()));
    let form = ALL[5];
    form.prepare(&place).unwrap();
    let app = form.apps(&place).remove(0);
    let mut opened = Opened::new(true, place);
    opened.open(&app).await.unwrap();
    opened.open[0].that_show = Some(|_| {
      thread::sleep(HANGS);
      Vec::new()
    });
    let began = Instant::now();
    assert_eq!(opened.close().await.still_open, [""; 0]);
    assert!(began.elapsed() < HANGS / 2, "{:?}", began.elapsed());
    assert!(app.in_use().is_none());
  }

  #[tokio::test]
  async fn prove_computer_says_of_an_app_that_it_did_not_start() {
    let folder = tempfile::tempdir().unwrap();
    let missing = App {
      name: "An app",
      program: file(&folder.path().join("an app.exe")),
      begins: Begins::Started(Vec::new()),
    };
    let why = Opened::new(false, folder.path().into())
      .open(&missing)
      .await
      .unwrap_err();
    assert!(why.starts_with("An app did not start: "), "{why}");
    let mut unseen = Opened::new(true, folder.path().into());
    let why = unseen.open(&App::calculator()).await.unwrap_err();
    assert!(why.contains("it would be seen"), "{why}");

    static BROKEN: Small = Small {
      name: "Broken",
      source: "class Broken { static void Main() { nothing } }",
      libraries: &[],
    };
    let why = unseen.open(&App::small(&BROKEN, folder.path())).await.unwrap_err();
    assert!(why.contains("could not be built") && why.contains("error CS"), "{why}");
  }

  #[tokio::test]
  #[ignore = "takes the focus of whoever sits there"]
  async fn live_prove_computer_opens_and_closes_the_apps_of_all_tasks() {
    for task in ALL {
      let folder = tempfile::tempdir().unwrap();
      let place = PathBuf::from(plain(&folder.path().canonicalize().unwrap()));
      task.prepare(&place).unwrap();
      let mut opened = Opened::new(false, place.clone());
      let mut windows = Vec::new();
      for app in task.apps(&place) {
        assert!(app.in_use().is_none(), "{} is in use", app.name);
        windows.push(opened.open(&app).await.unwrap());
        assert!(app.in_use().is_some(), "{}", app.name);
      }
      if task.covers_the_first() {
        windows::cover(windows[1], windows[0]).unwrap();
      }
      let closed = opened.close().await;
      assert_eq!(closed.still_open, [""; 0], "{}", task.name());
      if let Some(tabs) = closed.tabs {
        fs::remove_dir_all(tabs.unwrap()).unwrap();
      }
      for app in task.apps(&place) {
        assert!(app.in_use().is_none(), "{} is still in use", app.name);
      }
    }
  }

  async fn one_more_of_explorer(folder: &Path) -> Handle {
    let program = Program::File(file_of(&App::explorer(folder)).to_string_lossy().into());
    let before = windows::of(&program);
    Command::new(explorer()).arg(folder).spawn().unwrap();
    let opens = async {
      loop {
        let now = windows::of(&program);
        if let Some(new) = now.into_iter().find(|window| !before.contains(window)) {
          return new;
        }
        sleep(PAUSE).await;
      }
    };
    timeout(TO_OPEN, opens).await.unwrap()
  }

  #[tokio::test]
  #[ignore = "takes the focus of whoever sits there"]
  async fn live_prove_computer_closes_each_window_of_explorer_that_shows_a_folder_of_the_task() {
    let folder = tempfile::tempdir().unwrap();
    let place = PathBuf::from(plain(&folder.path().canonicalize().unwrap()));
    let explorer = ALL[4];
    explorer.prepare(&place).unwrap();
    let app = explorer.apps(&place).remove(0);
    assert!(app.in_use().is_none(), "{} is in use", app.name);
    let mut opened = Opened::new(false, place.clone());
    opened.open(&app).await.unwrap();
    one_more_of_explorer(&place).await;
    let of_the_person = one_more_of_explorer(&windows_folder()).await;

    assert_eq!(opened.close().await.still_open, [app.name]);
    assert_eq!(windows::of(&app.program), [of_the_person]);
    windows::close(of_the_person);
  }
}
