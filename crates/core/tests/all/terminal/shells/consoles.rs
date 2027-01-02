use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_core::terminal::live::{Leaves, Live};
use simpleharness_core::terminal::{Shell, StartError, end_left, environment};
use simpleharness_link::terminal::{Input, KEPT_LINES, Look, Running, Runs, Size, View};
use tempfile::TempDir;
use tokio::runtime::Handle;
use tokio::time::sleep;

use super::{PAUSE, started};
use crate::runner::screen::soon;
use crate::runner::stage::Stage;
use crate::terminal::played::{PROMPT, shell};
use crate::terminal::{SIZE, lines};

/// For the shell of the person, and both without a program of their own.
const SAYS_ITS_FOLDER: &str = if cfg!(windows) {
  "\"in $(Split-Path -Leaf $PWD)\"\r"
} else {
  "echo \"in ${PWD##*/}\"\r"
};
const LOOPS: &str = if cfg!(windows) {
  "while ($true) { 'loops' }\r"
} else {
  "while true; do echo loops; done\r"
};

struct Set {
  live: Arc<Live>,
  folder: TempDir,
  stage: Stage,
}

fn nothing_is_left() -> Leaves {
  Arc::new(|left| panic!("{left:?} are left"))
}

async fn live(shell: Option<Shell>, folder: &Path) -> Result<Arc<Live>, StartError> {
  let folder = folder.to_str().unwrap().to_owned();
  let start = move || Live::start(1, shell, &folder, SIZE, nothing_is_left());
  Handle::current().spawn_blocking(start).await.unwrap()
}

impl Set {
  async fn up() -> Self {
    let (stage, folder) = (Stage::new(), tempfile::tempdir().unwrap());
    let live = live(Some(shell(stage.port())), folder.path()).await.unwrap();
    let set = Self { live, folder, stage };
    set.until(|all| all.iter().any(|line| line == PROMPT)).await;
    set
  }

  fn types(&self, keys: &str) {
    self.live.types(Input::Typed(keys.into()));
  }

  async fn view(&self, top: Option<u64>) -> View {
    view(&self.live, top).await
  }

  async fn everything(&self) -> Vec<String> {
    everything(&self.live).await
  }

  async fn until(&self, is_so: impl Fn(&[String]) -> bool) {
    until(&self.live, is_so).await;
  }

  async fn says(&self, line: &str) {
    self.until(|all| all.iter().any(|there| there == line)).await;
  }

  async fn runs(&self, is_so: impl Fn(&Runs) -> bool) {
    soon(self.live.runs().wait_for(is_so)).await.unwrap();
  }
}

async fn view(live: &Live, top: Option<u64>) -> View {
  let look = Look {
    terminal: 1,
    seen: None,
    top,
  };
  soon(live.view(look)).await
}

async fn everything(live: &Live) -> Vec<String> {
  let now = view(live, None).await;
  let mut views = Vec::new();
  let mut top = now.first_kept;
  while top < now.screen {
    let mut above = view(live, Some(top)).await;
    above.rows.truncate((now.screen - top) as usize);
    views.push(above);
    top += u64::from(now.size.rows);
  }
  views.push(now);
  lines(&views)
}

async fn until(live: &Live, is_so: impl Fn(&[String]) -> bool) {
  let waits = async {
    while !is_so(&lines(&[view(live, None).await])) {
      sleep(PAUSE).await;
    }
  };
  if tokio::time::timeout(Duration::from_secs(60), waits).await.is_err() {
    panic!("{:#?}", lines(&[view(live, None).await]));
  }
}

fn one_that(role: &'static str) -> impl Fn(&Runs) -> bool {
  move |runs| matches!(runs, Runs::Programs(running) if running.programs == 1 && running.command.ends_with(role))
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_prints_takes_keys_and_is_interrupted() {
  let set = Set::up().await;
  set.types("say Паром 港 🚢\r");
  set.says("Паром 港 🚢").await;
  set.types("run waits\r");
  set.says("waits is here").await;
  set.runs(one_that("waits")).await;
  set.types("\u{3}");
  // A Mac writes `^C` in front of it.
  set
    .until(|all| all.iter().any(|line| line.ends_with("waits ended badly")))
    .await;
  set.runs(|runs| *runs == Runs::Nothing).await;
  set.types("say still here\r");
  set.says("still here").await;
  set.live.types(Input::Pasted("say pasted\n".into()));
  set.says("pasted").await;
  set.types("exit 7\r");
  assert_eq!(soon(set.live.shell_ended()).await, Some(7));
  set.live.ends().await.map_err(|left| left.len()).unwrap();
  set.says(&format!("{PROMPT} exit 7")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_of_ten_sizes_has_each_line_once() {
  let set = Set::up().await;
  set.types("lines 60\r");
  set.says("line 60").await;
  for columns in [70, 9, 45, 97, 120, 33, 80, 52, 110] {
    let size = Size { columns, rows: 24 };
    // Nobody waits for the first one.
    tokio::join!(set.live.resize(Size { columns: 20, rows: 9 }), set.live.resize(size));
    let all = set.everything().await;
    let printed = all.iter().filter(|line| line.starts_with("line "));
    assert!(
      printed.eq(
        (1..=60)
          .map(|number| format!("line {number}"))
          .collect::<Vec<_>>()
          .iter()
      ),
      "{columns}: {all:#?}"
    );
  }
  set.types("size\r");
  set.says("size (110, 24)").await;
  set.live.resize(SIZE).await;
  set.types("size\r");
  set.says("size (80, 24)").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_says_what_runs_and_ends_all_that_works_in_it() {
  let set = Set::up().await;
  set.runs(|runs| *runs == Runs::Nothing).await;
  set.types("beside elsewhere\r");
  let beside = started(&set.stage, 1).await;
  assert_eq!(set.live.looks().await, Runs::Nothing);
  set.types("run launches\r");
  set.says("launches ended well").await;
  // What it has left behind counts in its place.
  set.runs(one_that("waits")).await;
  let Runs::Programs(first) = set.live.looks().await else {
    panic!()
  };
  set.types("start ignores\r");
  set.says("ignores is here").await;
  let Runs::Programs(running) = set.live.looks().await else {
    panic!()
  };
  assert_eq!((running.programs, running.command), (2, first.command));
  assert_eq!(running.since, first.since);

  for _ in 0..2 {
    soon(set.live.ends()).await.map_err(|left| left.len()).unwrap();
  }
  assert_eq!(set.live.looks().await, Runs::Nothing);
  for program in set.stage.started().into_iter().filter(|program| *program != beside) {
    set.stage.ended(program).await;
  }
  assert!(set.stage.works(beside));
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_takes_away_what_an_earlier_one_has_left_and_nothing_else() {
  let set = Set::up().await;
  set.types("start waits\r");
  let program = started(&set.stage, 1).await;
  set.runs(one_that("waits")).await;
  let Runs::Programs(Running { since, .. }) = set.live.looks().await else {
    panic!()
  };
  assert!(end_left(program, since + 1), "another one has its number by now");
  assert!(set.stage.works(program));
  assert!(end_left(program, since));
  set.stage.ended(program).await;
  assert!(end_left(program, since));
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_that_nobody_has_any_more_ends() {
  let Set { live, stage, folder } = Set::up().await;
  drop(live);
  stage.ended(started(&stage, 0).await).await;
  drop(folder);
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_starts_nothing_in_a_folder_that_is_gone() {
  let (stage, folder) = (Stage::new(), tempfile::tempdir().unwrap());
  let gone = live(Some(shell(stage.port())), &folder.path().join("gone")).await;
  assert!(matches!(gone, Err(StartError::FolderGone)));
  let broken = folder.path().join("broken.exe");
  std::fs::write(&broken, "no program").unwrap();
  for (program, names_it_twice) in [(folder.path().join("nobody"), false), (broken, cfg!(windows))] {
    let says = format!("Nobody cannot be started from {}: ", program.display());
    let nobody = Shell {
      program,
      arguments: Vec::new(),
      name: "Nobody".into(),
    };
    let Err(StartError::Failed(why)) = live(Some(nobody), folder.path()).await else {
      panic!()
    };
    let reason = why.sentence.strip_prefix(&says).expect(&why.sentence);
    assert!(!reason.contains("%1"), "{reason}");
    assert_eq!(reason.contains("broken.exe"), names_it_twice, "{reason}");
  }
  assert!(stage.started().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_keeps_up_with_more_than_anybody_reads() {
  let set = Set::up().await;
  set.types("lines 30000\r");
  set.says("line 30000").await;
  let now = set.view(None).await;
  assert_eq!(now.screen - now.first_kept, KEPT_LINES as u64);
  let all = set.everything().await;
  let printed: Vec<_> = all.iter().filter(|line| line.starts_with("line ")).collect();
  let first = 30_001 - printed.len();
  assert!(
    printed
      .iter()
      .zip(first..)
      .all(|(line, number)| **line == format!("line {number}"))
  );
  assert!(set.folder.path().is_dir());
}

#[test]
fn terminal_gives_nothing_of_ours_to_the_shell() {
  let environment = environment();
  let has = |wanted: &str| environment.iter().any(|(name, _)| name.eq_ignore_ascii_case(wanted));
  assert!(has("PATH") && has("COLORTERM"));
  let names = environment
    .iter()
    .map(|(name, _)| name.to_string_lossy().to_uppercase());
  assert!(names.into_iter().all(|name| !name.starts_with("SIMPLEHARNESS_")));
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_starts_the_shell_of_the_person_in_its_folder() {
  let folder = tempfile::tempdir().unwrap();
  let folder = folder.path().join("fer[r]y 'times'");
  std::fs::create_dir(&folder).unwrap();
  let live = live(None, &folder).await.unwrap();
  live.types(Input::Typed(SAYS_ITS_FOLDER.into()));
  until(&live, |all| all.iter().any(|line| line == "in fer[r]y 'times'")).await;
  soon(live.runs().wait_for(|runs| *runs == Runs::Nothing)).await.unwrap();
  // No program of its own, so nobody can know of it.
  live.types(Input::Typed(LOOPS.into()));
  until(&live, |all| all.iter().filter(|line| *line == "loops").count() > 5).await;
  assert_eq!(live.looks().await, Runs::Nothing);
  live.ends().await.map_err(|left| left.len()).unwrap();
}
