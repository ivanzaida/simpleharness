use std::env;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use simpleharness_core::conversation::Chats;
use simpleharness_core::hands::Largest;
use simpleharness_core::settings::SettingsStore;
use simpleharness_core::store::Store;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::computer::{self, Computer, Means, Proof, Start};
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::work::on_screen::{Pace, Stopped};
use simpleharness_link::on_screen::{Asks, Order, Said, Who};
use tempfile::TempDir;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{sleep, timeout};

use super::keys::MemoryKeys;

const HELPER: &str = "support::computer::computer_helper_that_draws_nothing";
const FILE: &str = "screen:";
const LOOKS_EVERY: Duration = Duration::from_millis(10);

/// This test program itself, as one of the programs that a runner starts.
pub fn this_test(helper: &str, scene: &str) -> Start {
  let arguments = ["--exact", helper, "--ignored", "--nocapture", scene];
  Start {
    program: env::current_exe().unwrap(),
    arguments: arguments.map(OsString::from).into(),
  }
}

/// Nothing is ever drawn. What it is told stands in a file, and it does what a test writes into another one.
#[derive(Clone)]
pub struct Drawn {
  file: PathBuf,
}

const STARTED: &str = "started";
const CLOSED: &str = "closed";

impl Drawn {
  pub fn in_folder(folder: &Path) -> Self {
    Self {
      file: folder.join("on-screen.txt"),
    }
  }

  pub fn start(&self) -> Start {
    this_test(HELPER, &format!("{FILE}{}", self.file.display()))
  }

  fn wanted(&self) -> PathBuf {
    self.file.with_extension("wanted")
  }

  /// From its next start on: `ready`, `late`, which never gets ready, or `broken`, which ends at once.
  pub fn begins(&self, how: &str) {
    fs::write(self.file.with_extension("begins"), how).unwrap();
  }

  fn wants(&self, what: &str) {
    let mut wanted = OpenOptions::new()
      .create(true)
      .append(true)
      .open(self.wanted())
      .unwrap();
    writeln!(wanted, "{what}").unwrap();
  }

  pub fn breaks_off(&self) {
    self.wants("break off");
  }

  pub fn says_nothing_more(&self) {
    self.wants("silence");
  }

  pub fn is_pressed(&self, who: Who) {
    self.wants(&format!("stop {who}"));
  }

  fn lines(&self) -> Vec<String> {
    let text = fs::read_to_string(&self.file).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
  }

  pub fn starts(&self) -> usize {
    self.lines().iter().filter(|line| *line == STARTED).count()
  }

  /// How often nobody had anything more to tell it.
  pub fn ends(&self) -> usize {
    self.lines().iter().filter(|line| *line == CLOSED).count()
  }

  pub fn all_orders(&self) -> Vec<Order> {
    orders(&self.lines())
  }

  /// Since it was started last.
  pub fn orders(&self) -> Vec<Order> {
    let lines = self.lines();
    let last = lines.iter().rposition(|line| line == STARTED).map_or(0, |at| at + 1);
    orders(&lines[last..])
  }

  pub async fn until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
    let comes = async {
      while !is_so(self) {
        sleep(LOOKS_EVERY).await;
      }
    };
    let comes = timeout(Duration::from_secs(60), comes).await;
    comes.unwrap_or_else(|_| panic!("{what}: {:#?}", self.lines()));
  }

  pub async fn hears(&self, order: &Order) {
    self
      .until(&format!("{order:?}"), |drawn| drawn.orders().contains(order))
      .await;
  }

  fn begun(&self) -> Option<Who> {
    self.all_orders().into_iter().rev().find_map(|order| match order {
      Order::Begins(at_work) => Some(at_work.who),
      _ => None,
    })
  }

  /// Of the last agent that has begun.
  pub fn who(&self) -> Who {
    self.begun().expect("somebody is at work")
  }

  pub fn asks_of(&self, who: Who) -> Vec<Option<Asks>> {
    let asks = self.orders().into_iter().filter_map(|order| match order {
      Order::Asks { who: of, what } if of == who => Some(what),
      _ => None,
    });
    asks.collect()
  }

  /// It can still be on its way when the window knows of it.
  pub async fn who_begins(&self) -> Who {
    self.until("somebody is at work", |drawn| drawn.begun().is_some()).await;
    self.who()
  }
}

fn orders(lines: &[String]) -> Vec<Order> {
  let lines = lines.iter().filter(|line| ![STARTED, CLOSED].contains(&&***line));
  lines.map(|line| Order::read(line.as_bytes()).unwrap()).collect()
}

#[test]
#[ignore = "started by other tests"]
fn computer_helper_that_draws_nothing() {
  let Some(file) = env::args().find_map(|argument| argument.strip_prefix(FILE).map(PathBuf::from)) else {
    return;
  };
  // What the test program itself has printed by now is on a line without an end.
  println!();
  let drawn = Drawn { file };
  let note = |line: &str| {
    let mut file = OpenOptions::new().create(true).append(true).open(&drawn.file).unwrap();
    writeln!(file, "{line}").unwrap();
  };
  let begins = fs::read_to_string(drawn.file.with_extension("begins")).unwrap_or_default();
  let _ = fs::remove_file(drawn.wanted());
  note(STARTED);
  if begins == "broken" {
    exit(3);
  }
  let is_silent = Arc::new(AtomicBool::new(begins == "late"));
  let says = {
    let is_silent = is_silent.clone();
    move |said: Said| {
      if !is_silent.load(Ordering::Relaxed) {
        let mut output = io::stdout().lock();
        output.write_all(said.line().as_bytes()).unwrap();
        output.flush().unwrap();
      }
    }
  };
  let wanted = drawn.wanted();
  thread::spawn(move || {
    if begins == "slow" {
      thread::sleep(Duration::from_millis(1500));
    }
    says(Said::Ready);
    let mut done = 0;
    loop {
      let all = fs::read_to_string(&wanted).unwrap_or_default();
      for line in all.lines().skip(done).filter(|_| all.ends_with('\n')) {
        done += 1;
        match line.split_once(' ') {
          Some(("break", _)) => exit(3),
          Some((_, who)) => says(Said::Stop {
            who: who.parse().unwrap(),
          }),
          None => is_silent.store(true, Ordering::Relaxed),
        }
      }
      says(Said::Alive);
      thread::sleep(LOOKS_EVERY);
    }
  });
  for line in io::stdin().lock().lines() {
    note(&line.unwrap());
  }
  note(CLOSED);
  exit(0);
}

/// The tool of one chat, without a room around it.
pub struct Bench {
  pub drawn: Drawn,
  pub stopped: UnboundedReceiver<Stopped>,
  pub settings: Arc<SettingsStore>,
  computer: Arc<Computer>,
  chat: Arc<computer::Chat>,
  _folder: TempDir,
}

impl Bench {
  pub async fn new(hands: Start, proof: Proof) -> Self {
    Self::with_pace(hands, proof, Pace::default()).await
  }

  pub async fn with_pace(hands: Start, proof: Proof, pace: Pace) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let settings = SettingsStore::open(store.clone(), Arc::<MemoryKeys>::default(), folder.path());
    let settings = Arc::new(settings.await.unwrap());
    let chats = Arc::new(Chats::open(store).await.unwrap());
    let drawn = Drawn::in_folder(folder.path());
    let means = Means {
      simulated_apps: hands.program == env::current_exe().unwrap(),
      hands,
      screen: drawn.start(),
      pace,
      proof: Some(proof),
      ..Means::default()
    };
    let chat = chats.begin("app", Mode::Write).await.unwrap();
    let (computer, stopped) = Computer::new(means, chats, settings.clone());
    Self {
      drawn,
      stopped,
      settings,
      chat: Arc::new(computer::Chat::new(computer.clone(), chat.id(), chat.programs())),
      computer,
      _folder: folder,
    }
  }

  pub fn tool(&self, sees: Option<Largest>) -> Arc<dyn Tool> {
    self.chat.tool(sees, self.chat.access()).unwrap()
  }

  pub async fn close(&self) {
    self.computer.close().await;
  }
}

/// What stands between the two lines of an answer.
#[track_caller]
pub fn inside(answer: &str) -> &str {
  let (before, rest) = answer
    .split_once(" begins -----\n")
    .unwrap_or_else(|| panic!("{answer}"));
  assert!(before.contains("and not from the user"), "{answer}");
  rest.rsplit_once("\n----- ").unwrap().0
}
