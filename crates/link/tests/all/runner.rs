//! A runner that starts, is left, is found again and ends.

mod service;
mod stage;

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::{BoxFuture, join_all};
use service::{Ask, Counter, MEGABYTE, News, Reply, Small};
use simpleharness_link::local::{self, Local, Pipe, PipeError};
use simpleharness_link::runner::{Runner, RunnerError, Talk, Way};
use simpleharness_link::serve::{Untold, serve_one};
use simpleharness_link::window::{Heard, Link};
use simpleharness_link::wire::LONGEST;
use stage::{SOON, Stage, hold_on_to_the_test, runner, told};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

/// Instead of the five seconds that a runner stays without a window.
const LINGER: Duration = Duration::from_millis(300);

async fn soon<T>(what: impl Future<Output = T>) -> T {
  timeout(SOON, what).await.expect("in time")
}

async fn open<const VERSION: usize>(
  runner: &dyn Runner,
) -> Result<(Link<Small<VERSION>>, Heard<Small<VERSION>>), RunnerError> {
  soon(Link::open(runner)).await
}

async fn process<const VERSION: usize>(link: &Link<Small<VERSION>>) -> u32 {
  match soon(link.ask(Ask::About)).await.unwrap() {
    Reply::About { process, .. } => process,
    other => panic!("{other:?}"),
  }
}

fn way(stream: DuplexStream) -> Way {
  let (incoming, outgoing) = tokio::io::split(stream);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

/// A runner in the same program, over a way that carries so many bytes at once.
struct Near {
  service: Arc<Counter<0>>,
  at_once: usize,
}

impl Runner for Near {
  fn name(&self) -> &str {
    "Near"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (ours, theirs) = duplex(self.at_once);
    tokio::spawn(serve_one(way(theirs), self.service.clone()));
    Box::pin(async { Ok(way(ours)) })
  }
}

/// A runner that says this, whatever it hears, and then waits for `goes` before it goes.
struct Scripted {
  says: Vec<u8>,
  goes: Arc<tokio::sync::Notify>,
}

impl Runner for Scripted {
  fn name(&self) -> &str {
    "Scripted"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (ours, mut theirs) = duplex(MEGABYTE);
    let (says, goes) = (self.says.clone(), self.goes.clone());
    tokio::spawn(async move {
      theirs.write_all(&says).await.unwrap();
      goes.notified().await;
    });
    Box::pin(async { Ok(way(ours)) })
  }
}

/// A runner at a real pipe, in the same program.
struct Piped {
  service: Arc<Counter<0>>,
  local: Local,
  _serving: AbortOnDropHandle<()>,
  _folder: tempfile::TempDir,
}

impl Piped {
  async fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    let service = Counter::new(folder.path().into(), 0);
    let mut pipe = Pipe::claim(folder.path()).await.unwrap();
    let served = service.clone();
    let serving = tokio::spawn(async move { local::serve(&mut pipe, served).await });
    Self {
      service,
      // It is there, so nobody starts this.
      local: Local::new("C:\\nowhere\\runner.exe", folder.path()),
      _serving: AbortOnDropHandle::new(serving),
      _folder: folder,
    }
  }
}

fn message(json: &str) -> Vec<u8> {
  let mut message = (json.len() as u32).to_be_bytes().to_vec();
  message.extend(json.as_bytes());
  message
}

fn hello() -> Vec<u8> {
  message(&format!(r#"{{"simpleharness":"{}"}}"#, Small::<0>::VERSION))
}

#[tokio::test]
async fn runner_answers_many_asks_at_once_and_in_any_order() {
  let folder = tempfile::tempdir().unwrap();
  // A single byte at a time, so that every message is cut everywhere.
  for at_once in [1, 7, 4096] {
    let service = Counter::new(folder.path().into(), 9);
    let (link, _heard) = open::<0>(&Near { service, at_once }).await.unwrap();
    let (done, mut order) = mpsc::unbounded_channel();
    for number in 0..10 {
      let (link, done) = (link.clone(), done.clone());
      tokio::spawn(async move {
        assert_eq!(link.ask(Ask::InTurn(number)).await.unwrap(), Reply::Done);
        done.send(number).unwrap();
      });
    }
    for number in (0..10).rev() {
      assert_eq!(soon(order.recv()).await, Some(number));
    }
    let said = "a \"text\"\nwith \u{fc} and \u{1f44b}";
    assert_eq!(link.ask(Ask::Say(said.into())).await.unwrap(), Reply::Said(said.into()));
  }
}

#[tokio::test]
async fn runner_takes_64_mb_whole_and_refuses_more_before_it_is_sent() {
  let runner = Piped::new().await;
  let (link, _heard) = open::<0>(&runner.local).await.unwrap();
  // Room for what is around the text.
  let mut text = "x".repeat(LONGEST - 100);
  text.push_str("the end");
  let Reply::Said(said) = soon(link.ask(Ask::Say(text.clone()))).await.unwrap() else {
    panic!("no text");
  };
  assert!(said == text);

  text.push_str(&"x".repeat(100));
  let refused = soon(link.ask(Ask::Say(text))).await.unwrap_err();
  assert!(
    matches!(&refused, RunnerError::NotSent { why, .. } if why.contains("65 MB")),
    "{refused}"
  );
  let unanswered = soon(link.ask(Ask::Long(LONGEST))).await.unwrap_err();
  assert!(
    matches!(&unanswered, RunnerError::Unanswered { why, .. } if why.contains("65 MB")),
    "{unanswered}"
  );
  let window = runner.service.windows.lock().unwrap()[0].clone();
  let untold = window.tell(&News::Part(0, "x".repeat(LONGEST)));
  assert!(matches!(untold, Err(Untold::NotSent(_))), "{untold:?}");
  // Nothing of this has harmed the connection.
  assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
}

#[tokio::test]
async fn runner_ends_only_the_connection_that_talks_rubbish() {
  let runner = Piped::new().await;
  let (link, mut heard) = open::<0>(&runner.local).await.unwrap();
  link.ask(Ask::Watch { from: 1 }).await.unwrap();
  let after_hello = |bytes: &[u8]| [&hello(), bytes].concat();
  let rubbish = [
    b"GET / HTTP/1.1\r\n\r\n".to_vec(),
    message("{}"),
    message(r#"{"simpleharness":"#),
    after_hello(&message(r#"{"id":1,"ask":"what_the_next_version_can"}"#)),
    after_hello(&message(r#"{"id":1}"#)),
    after_hello(b"\xff\xff\xff\xff"),
    after_hello(&((LONGEST + 1) as u32).to_be_bytes()),
    after_hello(&[&message(r#"{"id":1,"ask":"about"}"#)[..], b"\0\0\0\x05\xff\xfe\xfd\0\0"].concat()),
  ];
  for bytes in rubbish {
    let mut other = runner.local.reach().await.unwrap();
    other.outgoing.write_all(&bytes).await.unwrap();
    // It is closed, whether as an end or as an error, while we still hold our side.
    let _ = soon(other.incoming.read_to_end(&mut Vec::new())).await;
  }
  // Dies in the middle of a message.
  let mut other = runner.local.reach().await.unwrap();
  other
    .outgoing
    .write_all(&after_hello(b"\0\0\x10\0{\"id\":1"))
    .await
    .unwrap();
  drop(other);

  link.ask(Ask::Count { to: 20 }).await.unwrap();
  for number in 1..=20 {
    assert_eq!(soon(heard.next()).await.unwrap(), News::Number(number));
  }
}

#[tokio::test]
async fn runner_that_goes_leaves_nobody_waiting() {
  let news = |number| message(&format!(r#"{{"news":{{"number":{number}}}}}"#));
  let endings = [
    Vec::new(),
    b"\0\0\x10\0{".to_vec(),
    message("{}"),
    b"HTTP/1.1 400".to_vec(),
  ];
  for ending in endings {
    let runner = Scripted {
      says: [hello(), news(1), news(2), ending.clone()].concat(),
      goes: Arc::default(),
    };
    let (link, mut heard) = open::<0>(&runner).await.unwrap();
    let asks = join_all((0..10).map(|_| link.ask(Ask::Never)));
    let (replies, ()) = soon(async { tokio::join!(asks, async { runner.goes.notify_one() }) }).await;
    assert!(
      replies
        .iter()
        .all(|reply| matches!(reply, Err(RunnerError::Lost { .. }))),
      "{replies:?}"
    );
    // What it said before is not lost.
    assert_eq!(soon(heard.next()).await.unwrap(), News::Number(1));
    assert_eq!(soon(heard.next()).await.unwrap(), News::Number(2));
    assert!(matches!(soon(heard.next()).await, Err(RunnerError::Lost { .. })));
    assert!(matches!(
      soon(link.ask(Ask::About)).await,
      Err(RunnerError::Lost { .. })
    ));

    // Rubbish in place of the version, or after it.
    let runner = Scripted {
      says: ending.clone(),
      goes: Arc::default(),
    };
    runner.goes.notify_one();
    let lost = open::<0>(&Again(runner)).await.err();
    assert!(matches!(lost, Some(RunnerError::Lost { .. })), "{lost:?}");
    let runner = Scripted {
      says: [hello(), ending.clone()].concat(),
      goes: Arc::default(),
    };
    runner.goes.notify_one();
    let (link, _heard) = open::<0>(&runner).await.unwrap();
    assert!(matches!(
      soon(link.ask(Ask::Never)).await,
      Err(RunnerError::Lost { .. })
    ));
  }
}

/// Lets a scripted runner go each time it is reached.
struct Again(Scripted);

impl Runner for Again {
  fn name(&self) -> &str {
    self.0.name()
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    self.0.goes.notify_one();
    self.0.reach()
  }
}

#[tokio::test]
async fn runner_drops_a_window_that_does_not_read_and_never_waits_for_it() {
  let runner = Piped::new().await;
  let mut stuck = runner.local.reach().await.unwrap();
  let ask = message(r#"{"id":1,"ask":{"say":"I am here"}}"#);
  stuck.outgoing.write_all(&[hello(), ask].concat()).await.unwrap();
  // Its replies are read, and nothing after them.
  let mut heard = Vec::new();
  while !heard.ends_with(b"I am here\"}}}") {
    let mut byte = [0];
    soon(stuck.incoming.read_exact(&mut byte)).await.unwrap();
    heard.push(byte[0]);
  }
  let (link, _heard) = open::<0>(&runner.local).await.unwrap();

  let window = runner.service.windows.lock().unwrap()[0].clone();
  // More than the pipe holds, so that the runner stands in the middle of a message when it gives up.
  window.tell(&News::Part(0, "x".repeat(MEGABYTE))).unwrap();
  for _ in 0..10 {
    soon(link.ask(Ask::Long(1))).await.unwrap();
  }
  let mut told = 1;
  let dropped = loop {
    // This does not wait, so there is no `await` in here that could.
    match window.tell(&News::Part(told, "x".repeat(MEGABYTE))) {
      Ok(()) => told += 1,
      Err(error) => break error,
    }
    assert!(told < 200, "it fills the memory");
  };
  assert!(matches!(dropped, Untold::Gone), "{dropped}");
  assert!(told > 100, "only {told} MB");
  soon(window.gone()).await;
  assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
  // Its connection is closed, although it still has not read what is on the way.
  soon(async { while stuck.outgoing.write_all(b"x").await.is_ok() {} }).await;
  let (link, _heard) = open::<0>(&runner.local).await.unwrap();
  assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
}

#[tokio::test]
async fn runner_can_tell_more_than_may_wait() {
  let runner = Piped::new().await;
  let (link, mut heard) = open::<0>(&runner.local).await.unwrap();
  let parts = 2 * (LONGEST / MEGABYTE) as u32 + 20;
  let read = async {
    for part in 0..parts {
      let News::Part(number, text) = heard.next().await.unwrap() else {
        panic!("not a part");
      };
      assert_eq!((number, text.len()), (part, MEGABYTE));
    }
  };
  let (reply, ()) = soon(async { tokio::join!(link.ask(Ask::Much { parts }), read) }).await;
  assert_eq!(reply.unwrap(), Reply::Done);
}

#[tokio::test]
async fn runner_answers_the_others_when_one_ask_panics() {
  let runner = Piped::new().await;
  let (link, _heard) = open::<0>(&runner.local).await.unwrap();
  let failed = soon(link.ask(Ask::Panic)).await;
  assert!(matches!(failed, Err(RunnerError::Unanswered { .. })), "{failed:?}");
  assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
}

#[tokio::test]
async fn runner_for_one_window_ends_with_it() {
  let folder = tempfile::tempdir().unwrap();
  let service = Counter::<0>::new(folder.path().into(), 0);
  let (ours, theirs) = duplex(4096);
  let serving = tokio::spawn(serve_one(way(theirs), service));
  let (link, _heard) = open::<0>(&Once(std::sync::Mutex::new(Some(ours)))).await.unwrap();
  link.ask(Ask::Count { to: 3 }).await.unwrap();
  // This one is still open when the window goes.
  let asked = tokio::spawn({
    let link = link.clone();
    async move { link.ask(Ask::Never).await }
  });
  link
    .ask(Ask::Say("the other one was sent before".into()))
    .await
    .unwrap();
  asked.abort();
  let _ = asked.await;
  drop((link, _heard));
  soon(serving).await.unwrap();
}

struct Once(std::sync::Mutex<Option<DuplexStream>>);

impl Runner for Once {
  fn name(&self) -> &str {
    "Once"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let stream = self.0.lock().unwrap().take().unwrap();
    Box::pin(async { Ok(way(stream)) })
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_goes_on_when_its_window_is_killed() {
  let stage = Stage::new();
  let (mut window, job) = stage.window();
  let mut said = BufReader::new(window.stdout.take().unwrap());
  let read = move || {
    let mut line = String::new();
    let (mut runner, mut last) = (0, 0);
    while last < 20 {
      line.clear();
      assert_ne!(said.read_line(&mut line).unwrap(), 0, "the window ended by itself");
      if let Some(number) = line.trim().strip_prefix("runner ") {
        runner = number.parse().unwrap();
      } else if let Some(number) = line.trim().strip_prefix("number ") {
        last = number.parse().unwrap();
      }
    }
    // Everything in the job ends with this, and the runner is not in there.
    drop(job);
    // This only ends when nobody has the other end any more, so the runner did not get it either.
    said.read_to_end(&mut Vec::new()).unwrap();
    (runner, last)
  };
  let (first, last) = soon(tokio::task::spawn_blocking(read)).await.unwrap();
  window.wait().unwrap();

  let (link, mut heard) = open::<0>(&stage.local(0)).await.unwrap();
  assert_eq!(process(&link).await, first);
  let about = soon(link.ask(Ask::About)).await.unwrap();
  assert!(
    matches!(
      about,
      Reply::About {
        has_console_window: false,
        ..
      }
    ),
    "{about:?}"
  );
  link.ask(Ask::Watch { from: last + 1 }).await.unwrap();
  for number in last + 1..=COUNTED {
    assert_eq!(soon(heard.next()).await.unwrap(), News::Number(number));
  }

  // With no window and nothing to do it ends by itself.
  link.ask(Ask::Hold(false)).await.unwrap();
  drop((link, heard));
  stage.ended(first).await;
}

/// How far the window's runner counts.
const COUNTED: u32 = 500;

#[tokio::test(flavor = "multi_thread")]
async fn runner_without_a_window_ends_when_its_work_is_done() {
  let stage = Stage::new();
  let (link, heard) = open::<0>(&stage.local(0)).await.unwrap();
  let runner = process(&link).await;
  // It takes longer than the runner would stay without work.
  soon(link.ask(Ask::Count { to: 500 })).await.unwrap();
  drop((link, heard));
  stage.ended(runner).await;
  assert_eq!(std::fs::read_to_string(stage.folder().join("counted")).unwrap(), "500");
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_that_is_killed_is_lost_and_another_one_starts() {
  let stage = Stage::new();
  let (link, mut heard) = open::<0>(&stage.local(0)).await.unwrap();
  let first = process(&link).await;
  let asks = join_all((0..10).map(|_| link.ask(Ask::Never)));
  let kill = async {
    // The asks are on their way before this one is answered.
    process(&link).await;
    stage.kill(first);
  };
  let (replies, ()) = soon(async { tokio::join!(asks, kill) }).await;
  assert!(
    replies
      .iter()
      .all(|reply| matches!(reply, Err(RunnerError::Lost { .. }))),
    "{replies:?}"
  );
  assert!(matches!(soon(heard.next()).await, Err(RunnerError::Lost { .. })));

  let (link, _heard) = open::<0>(&stage.local(0)).await.unwrap();
  assert_ne!(process(&link).await, first);
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_is_the_same_for_windows_that_start_at_once() {
  let stage = Stage::new();
  let starts = (0..6).map(|_| {
    let local = stage.local(0);
    tokio::spawn(async move { open::<0>(&local).await.unwrap() })
  });
  let mut windows = Vec::new();
  for start in join_all(starts).await {
    windows.push(start.unwrap());
  }
  let mut processes = Vec::new();
  for (link, _) in &windows {
    processes.push(process(link).await);
  }
  processes.dedup();
  assert_eq!(processes.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_of_an_older_version_makes_room_when_it_does_nothing() {
  let stage = Stage::new();
  let (old, mut heard) = open::<0>(&stage.local(0)).await.unwrap();
  let first = process(&old).await;
  soon(old.ask(Ask::Hold(true))).await.unwrap();
  let refused = open::<1>(&stage.local(1)).await.err();
  assert!(
    matches!(&refused, Some(RunnerError::OtherVersion { version, .. }) if version == "1.9.0"),
    "{refused:?}"
  );
  // That it was asked has changed nothing.
  assert_eq!(process(&old).await, first);

  soon(old.ask(Ask::Hold(false))).await.unwrap();
  let (new, _heard) = open::<1>(&stage.local(1)).await.unwrap();
  stage.ended(first).await;
  assert_ne!(process(&new).await, first);
  assert!(matches!(soon(heard.next()).await, Err(RunnerError::Lost { .. })));
  let refused = open::<0>(&stage.local(0)).await.err();
  assert!(
    matches!(&refused, Some(RunnerError::NewerVersion { version, .. }) if version == "1.10.0"),
    "{refused:?}"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_that_cannot_start_says_why() {
  let stage = Stage::new();
  let missing = Local::new("C:\\nowhere\\runner.exe", stage.folder());
  let failed = open::<0>(&missing).await.err();
  assert!(
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.contains("C:\\nowhere\\runner.exe")),
    "{failed:?}"
  );
  let failed = open::<0>(&stage.local(FAILS)).await.err();
  assert!(
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.contains("code 7")),
    "{failed:?}"
  );
  // The program that is installed is older than the window.
  let failed = open::<1>(&stage.local(0)).await.err();
  assert!(
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.contains("1.9.0") && why.contains("1.10.0")),
    "{failed:?}"
  );
}

/// In place of a version: ends with an error.
const FAILS: usize = 7;

/// Not a test: others start it as the runner's program.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a runner for other tests"]
async fn runner_helper_that_serves() {
  let Some((port, version, folder)) = told() else { return };
  hold_on_to_the_test(port);
  match version {
    0 => run::<0>(&folder).await,
    1 => run::<1>(&folder).await,
    _ => std::process::exit(version as i32),
  }
}

async fn run<const VERSION: usize>(folder: &Path) {
  let mut pipe = match Pipe::claim(folder).await {
    Ok(pipe) => pipe.linger(LINGER),
    Err(PipeError::Taken { .. }) => return,
    Err(error) => panic!("{error}"),
  };
  local::serve(&mut pipe, Counter::<VERSION>::new(folder.into(), 0)).await;
}

/// Not a test: another starts it as a window and kills it.
#[tokio::test]
#[ignore = "a window for another test"]
async fn runner_helper_that_shows() {
  let Some((port, version, folder)) = told() else { return };
  std::io::stdin().read_line(&mut String::new()).unwrap();
  hold_on_to_the_test(port);
  let (link, mut heard) = open::<0>(&runner(port, version, &folder)).await.unwrap();
  println!("\nrunner {}", process(&link).await);
  link.ask(Ask::Hold(true)).await.unwrap();
  link.ask(Ask::Watch { from: 1 }).await.unwrap();
  link.ask(Ask::Count { to: COUNTED }).await.unwrap();
  while let Ok(News::Number(number)) = heard.next().await {
    println!("number {number}");
  }
}
