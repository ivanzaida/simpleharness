mod service;
mod stage;

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, join_all};
use serde::{Deserialize, Serialize};
use service::{Ask, Counter, MEGABYTE, News, Reply, Small};
use simpleharness_link::local::{self, Local, Pipe, PipeError};
use simpleharness_link::runner::{Runner, RunnerError, Talk, Way};
use simpleharness_link::serve::{Untold, refuse_one, serve_one};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::window::{Heard, Link};
use simpleharness_link::wire::LONGEST;
use stage::{SOON, Stage, hold_on_to_the_test, runner, told};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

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

fn asked(asks: impl IntoIterator<Item = Ask>) -> Vec<u8> {
  let asks = (0..).zip(asks).map(|(id, ask): (u32, _)| {
    let ask = serde_json::to_string(&ask).unwrap();
    message(&format!(r#"{{"ask":{{"id":{id},"ask":{ask}}}}}"#))
  });
  [hello()].into_iter().chain(asks).flatten().collect()
}

async fn hear(incoming: &mut (impl AsyncRead + Unpin)) -> Vec<u8> {
  let hear = async {
    let mut heard = vec![0; incoming.read_u32().await.unwrap() as usize];
    incoming.read_exact(&mut heard).await.unwrap();
    heard
  };
  soon(hear).await
}

async fn until(is_so: impl Fn() -> bool) {
  let waits = async {
    while !is_so() {
      tokio::time::sleep(Duration::from_millis(5)).await;
    }
  };
  soon(waits).await;
}

async fn settled(count: impl Fn() -> usize) -> usize {
  let mut last = (count(), Instant::now());
  while last.1.elapsed() < Duration::from_secs(1) {
    tokio::time::sleep(Duration::from_millis(20)).await;
    if count() != last.0 {
      last = (count(), Instant::now());
    }
  }
  last.0
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_begins_what_a_window_asks_in_its_order() {
  let runner = Piped::new().await;
  let mut window = runner.local.reach().await.unwrap();
  let held = runner.service.line.lock().await;
  let asks: Vec<_> = (0..1000)
    .map(|number| match number % 100 {
      7 => Ask::Panic,
      8 => Ask::InLine { number, after: 1000 },
      _ => Ask::InLine { number, after: 0 },
    })
    .collect();
  let expected = asks.iter().filter_map(|ask| match ask {
    Ask::InLine { number, .. } => Some(*number),
    _ => None,
  });
  let expected: Vec<_> = expected.collect();
  let count = asks.len();
  window.outgoing.write_all(&asked(asks)).await.unwrap();
  until(|| runner.service.windows.lock().unwrap().len() == count).await;
  drop(held);
  for _ in 0..=count {
    hear(&mut window.incoming).await;
  }
  assert_eq!(*runner.service.line.lock().await, expected);
}

#[tokio::test]
async fn runner_has_only_a_few_large_answers_at_a_time() {
  let runner = Piped::new().await;
  let mut window = runner.local.reach().await.unwrap();
  let large = || runner.service.large.load(Ordering::SeqCst);
  let asks = (0..10).map(|_| Ask::Large(MEGABYTE));
  let asks = asks.chain((0..5).map(|_| Ask::Say("short".into())));
  window.outgoing.write_all(&asked(asks)).await.unwrap();
  until(|| runner.service.windows.lock().unwrap().len() == 4 + 5).await;
  assert_eq!(large(), 4);
  hear(&mut window.incoming).await;
  let mut read = 0;
  for _ in 0..15 {
    read += usize::from(hear(&mut window.incoming).await.len() > MEGABYTE);
    // The next one is not sent, for the pipe holds only a little of it.
    assert!(large() <= read + 4, "{} have begun, and {read} were read", large());
  }
  assert_eq!((read, large()), (10, 10));
}

#[tokio::test]
async fn runner_hears_no_more_of_a_window_while_thousands_of_large_answers_wait() {
  const ASKS: usize = 40_000;
  let runner = Piped::new().await;
  let stuck = runner.local.reach().await.unwrap();
  let (mut incoming, mut outgoing) = (stuck.incoming, stuck.outgoing);
  let written = Arc::new(AtomicUsize::new(0));
  // The first ones have all the places, for nobody reads them.
  let asks = (0..ASKS).map(|number| Ask::Large(if number < 4 { MEGABYTE } else { 1 }));
  let asks = asked(asks);
  let all = asks.len();
  let writes = written.clone();
  let asking = AbortOnDropHandle::new(tokio::spawn(async move {
    for part in asks.chunks(4096) {
      outgoing.write_all(part).await.unwrap();
      writes.fetch_add(part.len(), Ordering::SeqCst);
    }
    outgoing
  }));
  assert!(
    settled(|| written.load(Ordering::SeqCst)).await < all,
    "it has taken all asks"
  );
  assert_eq!(runner.service.large.load(Ordering::SeqCst), 4);
  for _ in 0..=ASKS {
    hear(&mut incoming).await;
  }
  assert_eq!(runner.service.large.load(Ordering::SeqCst), ASKS);
  drop(asking);
}

#[tokio::test]
async fn runner_drops_the_large_answers_that_wait_when_their_window_goes() {
  let folder = tempfile::tempdir().unwrap();
  let service = Counter::<0>::new(folder.path().into(), 0);
  let (mut window, theirs) = duplex(4096);
  let serving = tokio::spawn(serve_one(way(theirs), service.clone()));
  let asks = (0..10).map(|_| Ask::Large(MEGABYTE));
  let asks = asks.chain([Ask::Say("the last".into())]);
  window.write_all(&asked(asks)).await.unwrap();
  until(|| service.windows.lock().unwrap().len() == 4 + 1).await;
  drop(window);
  soon(serving).await.unwrap();
  assert_eq!(service.large.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn runner_answers_many_asks_at_once_and_in_any_order() {
  let folder = tempfile::tempdir().unwrap();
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
    matches!(&refused, RunnerError::NotSent { why, .. } if why.sentence.contains("65 MB")),
    "{refused}"
  );
  let unanswered = soon(link.ask(Ask::Long(LONGEST))).await.unwrap_err();
  assert!(
    matches!(&unanswered, RunnerError::Unanswered { why, .. } if why.sentence.contains("65 MB")),
    "{unanswered}"
  );
  let window = runner.service.windows.lock().unwrap()[0].clone();
  let untold = window.tell(&News::Part(0, "x".repeat(LONGEST)));
  assert!(matches!(untold, Err(Untold::NotSent(_))), "{untold:?}");
  assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
}

struct OtherBuild;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OtherAsk {
  WhatTheNextBuildCan { chat: u64 },
  Long(usize),
}

impl Talk for OtherBuild {
  const VERSION: &'static str = Small::<0>::VERSION;
  type Ask = OtherAsk;
  type Reply = Reply;
  type News = News;
}

#[tokio::test]
async fn runner_refuses_what_only_another_build_of_its_version_knows_and_goes_on() {
  let runner = Piped::new().await;
  let (link, _heard) = soon(Link::<OtherBuild>::open(&runner.local)).await.unwrap();
  let refused = soon(link.ask(OtherAsk::WhatTheNextBuildCan { chat: 1 })).await;
  let Err(RunnerError::Unanswered { why, .. }) = refused else {
    panic!("{refused:?}");
  };
  assert_eq!(why.key, "runner.unknown_ask");
  assert_eq!(
    soon(link.ask(OtherAsk::Long(1))).await.unwrap(),
    Reply::Said("x".into())
  );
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
    after_hello(&message(r#"{"ask":{"id":1}}"#)),
    after_hello(&message(r#"{"wish":1}"#)),
    after_hello(b"\xff\xff\xff\xff"),
    after_hello(&((LONGEST + 1) as u32).to_be_bytes()),
    after_hello(
      &[
        &message(r#"{"ask":{"id":1,"ask":"about"}}"#)[..],
        b"\0\0\0\x05\xff\xfe\xfd\0\0",
      ]
      .concat(),
    ),
  ];
  for bytes in rubbish {
    let mut other = runner.local.reach().await.unwrap();
    other.outgoing.write_all(&bytes).await.unwrap();
    // It is closed, whether as an end or as an error, while we still hold our side.
    let _ = soon(other.incoming.read_to_end(&mut Vec::new())).await;
  }
  let mut other = runner.local.reach().await.unwrap();
  other
    .outgoing
    .write_all(&after_hello(b"\0\0\x10\0{\"ask\":1"))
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
    assert_eq!(soon(heard.next()).await.unwrap(), News::Number(1));
    assert_eq!(soon(heard.next()).await.unwrap(), News::Number(2));
    assert!(matches!(soon(heard.next()).await, Err(RunnerError::Lost { .. })));
    assert!(matches!(
      soon(link.ask(Ask::About)).await,
      Err(RunnerError::Lost { .. })
    ));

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
  let ask = message(r#"{"ask":{"id":1,"ask":{"say":"I am here"}}}"#);
  stuck.outgoing.write_all(&[hello(), ask].concat()).await.unwrap();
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
  soon(async { while stuck.outgoing.write_all(b"x").await.is_ok() {} }).await;
  let (link, _heard) = open::<0>(&runner.local).await.unwrap();
  assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
}

#[tokio::test]
async fn runner_answers_with_many_large_replies_at_once() {
  let runner = Piped::new().await;
  let (link, _heard) = open::<0>(&runner.local).await.unwrap();
  // More than may wait together.
  let (size, asks) = (20 * MEGABYTE, 10);
  let replies = soon(join_all((0..asks).map(|_| link.ask(Ask::LongTogether { size, asks })))).await;
  for reply in replies {
    assert!(matches!(reply.unwrap(), Reply::Said(text) if text.len() == size));
  }
}

#[tokio::test]
async fn runner_takes_no_more_asks_while_replies_wait() {
  const ASKS: usize = 100;
  let runner = Piped::new().await;
  let stuck = runner.local.reach().await.unwrap();
  let (mut incoming, mut outgoing) = (stuck.incoming, stuck.outgoing);
  let asking = AbortOnDropHandle::new(tokio::spawn(async move {
    outgoing.write_all(&hello()).await.unwrap();
    let ask = format!(r#"{{"ask":{{"id":1,"ask":{{"say":"{}"}}}}}}"#, "x".repeat(MEGABYTE));
    for _ in 0..ASKS {
      outgoing.write_all(&message(&ask)).await.unwrap();
    }
    outgoing
  }));
  let begun = || runner.service.windows.lock().unwrap().len();
  assert!(settled(begun).await < ASKS, "it has taken all asks");
  let read = async {
    for _ in 0..=ASKS {
      let size = incoming.read_u32().await.unwrap();
      let mut reply = vec![0; size as usize];
      incoming.read_exact(&mut reply).await.unwrap();
    }
  };
  soon(read).await;
  assert_eq!(begun(), ASKS);
  drop(asking);
}

#[tokio::test]
async fn runner_tells_a_long_chat_at_the_pace_of_the_window() {
  let runner = Piped::new().await;
  let (link, mut heard) = open::<0>(&runner.local).await.unwrap();
  let parts = 200;
  soon(link.ask(Ask::Much { parts })).await.unwrap();
  let mut told = runner.service.told.subscribe();
  soon(told.wait_for(|told| *told > 20)).await.unwrap();
  for _ in 0..20 {
    assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
  }
  assert!(*told.borrow() < 100, "{} MB wait in the window", *told.borrow());
  for part in 0..parts {
    let News::Part(number, text) = soon(heard.next()).await.unwrap() else {
      panic!("not a part");
    };
    assert_eq!((number, text.len()), (part, MEGABYTE));
  }
}

#[tokio::test]
async fn runner_does_not_drop_a_window_that_wants_no_news() {
  let runner = Piped::new().await;
  let (link, heard) = open::<0>(&runner.local).await.unwrap();
  let parts = 150;
  soon(link.ask(Ask::Much { parts })).await.unwrap();
  let mut told = runner.service.told.subscribe();
  soon(told.wait_for(|told| *told > 20)).await.unwrap();
  drop(heard);
  soon(told.wait_for(|told| *told == parts)).await.unwrap();
  assert_eq!(soon(link.ask(Ask::Long(1))).await.unwrap(), Reply::Said("x".into()));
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
async fn runner_goes_on_when_everything_around_its_window_is_ended() {
  let stage = Stage::new();
  let (window, job) = stage.window(true);
  let (first, last) = watch_and_end(window, |_| drop(job)).await;
  goes_on(&stage, first, last).await.ask(Ask::Hold(false)).await.unwrap();
  stage.ended(first).await;
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn runner_goes_on_when_its_window_crashes_in_a_job_that_keeps_it() {
  let stage = Stage::new();
  let (window, job) = stage.window(false);
  let (first, last) = watch_and_end(window, |window| window.kill().unwrap()).await;
  let link = goes_on(&stage, first, last).await;
  drop(job);
  stage.ended(first).await;
  assert!(matches!(
    soon(link.ask(Ask::About)).await,
    Err(RunnerError::Lost { .. })
  ));
}

async fn watch_and_end(mut window: Child, end: impl FnOnce(&mut Child) + Send + 'static) -> (u32, u32) {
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
    end(&mut window);
    // This only comes back when nobody has the other end any more, so the runner did not get it either.
    said.read_to_end(&mut Vec::new()).unwrap();
    window.wait().unwrap();
    (runner, last)
  };
  soon(tokio::task::spawn_blocking(read)).await.unwrap()
}

async fn goes_on(stage: &Stage, first: u32, last: u32) -> Link<Small<0>> {
  let (link, mut heard) = open::<0>(&stage.local(0)).await.unwrap();
  let about = soon(link.ask(Ask::About)).await.unwrap();
  let same = Reply::About {
    process: first,
    has_console_window: false,
  };
  assert_eq!(about, same);
  link.ask(Ask::Watch { from: last + 1 }).await.unwrap();
  for number in last + 1..=COUNTED {
    assert_eq!(soon(heard.next()).await.unwrap(), News::Number(number));
  }
  link
}

const COUNTED: u32 = 500;

#[tokio::test(flavor = "multi_thread")]
async fn runner_without_a_window_ends_when_its_work_is_done() {
  let stage = Stage::new();
  let (link, heard) = open::<0>(&stage.local(0)).await.unwrap();
  let runner = process(&link).await;
  // Longer than the runner would stay without work.
  soon(link.ask(Ask::Count { to: 500 })).await.unwrap();
  drop((link, heard));
  stage.ended(runner).await;
  assert_eq!(std::fs::read_to_string(stage.folder().join("counted")).unwrap(), "500");
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_stays_without_a_window_for_what_is_planned() {
  let stage = Stage::new();
  let (link, heard) = open::<0>(&stage.local(0)).await.unwrap();
  let runner = process(&link).await;
  soon(link.ask(Ask::Stay(true))).await.unwrap();
  drop((link, heard));
  tokio::time::sleep(5 * LINGER).await;
  let (link, heard) = open::<0>(&stage.local(0)).await.unwrap();
  assert_eq!(process(&link).await, runner);
  soon(link.ask(Ask::Stay(false))).await.unwrap();
  drop((link, heard));
  stage.ended(runner).await;

  // A newer one finds it on the disk and need not wait until nothing is planned.
  let (old, _heard) = open::<0>(&stage.local(0)).await.unwrap();
  let first = process(&old).await;
  soon(old.ask(Ask::Stay(true))).await.unwrap();
  let (new, _heard) = open::<1>(&stage.local(1)).await.unwrap();
  stage.ended(first).await;
  assert_ne!(process(&new).await, first);
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_ends_with_its_last_window_if_it_is_to_but_not_before_its_work_is_done() {
  let stage = Stage::new();
  let ((one, heard), (other, others)) = (
    open::<0>(&stage.local(0)).await.unwrap(),
    open::<0>(&stage.local(0)).await.unwrap(),
  );
  let runner = process(&one).await;
  soon(one.ask(Ask::Stay(true))).await.unwrap();
  soon(one.ask(Ask::EndWithWindows)).await.unwrap();
  drop((one, heard));
  tokio::time::sleep(2 * LINGER).await;
  assert_eq!(process(&other).await, runner);
  soon(other.ask(Ask::Count { to: 500 })).await.unwrap();
  drop((other, others));
  stage.ended(runner).await;
  let counted = std::fs::read_to_string(stage.folder().join("counted")).unwrap();
  assert_eq!(counted, "500");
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

struct Elsewhere(Local);

impl Runner for Elsewhere {
  fn name(&self) -> &str {
    "Elsewhere"
  }

  fn is_on_this_computer(&self) -> bool {
    false
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    self.0.reach()
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_of_an_older_version_makes_room_when_it_does_nothing() {
  let stage = Stage::new();
  let (old, mut heard) = open::<0>(&stage.local(0)).await.unwrap();
  let first = process(&old).await;
  // On another computer it would only be started again, as old as before.
  let refused = open::<1>(&Elsewhere(stage.local(0))).await.err();
  assert!(
    matches!(&refused, Some(RunnerError::OtherVersion { version, .. }) if version == "1.9.0"),
    "{refused:?}"
  );
  assert_eq!(process(&old).await, first);
  soon(old.ask(Ask::Hold(true))).await.unwrap();
  let refused = open::<1>(&stage.local(1)).await.err();
  assert!(
    matches!(&refused, Some(RunnerError::OtherVersion { version, .. }) if version == "1.9.0"),
    "{refused:?}"
  );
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
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.sentence.contains("C:\\nowhere\\runner.exe")),
    "{failed:?}"
  );
  let failed = open::<0>(&stage.local(FAILS)).await.err();
  assert!(
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.sentence.contains("code 7")),
    "{failed:?}"
  );
  let failed = open::<1>(&stage.local(0)).await.err();
  assert!(
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.sentence.contains("1.9.0") && why.sentence.contains("1.10.0")),
    "{failed:?}"
  );
}

/// In place of a version: the program ends with this code.
const FAILS: usize = 7;
const REFUSES: usize = 8;
const BROKEN: &str = "the database data.db was written by a newer version";

#[tokio::test(flavor = "multi_thread")]
async fn runner_that_cannot_open_its_data_says_why() {
  let stage = Stage::new();
  let failed = open::<0>(&stage.local(REFUSES)).await.err();
  assert!(
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.sentence == BROKEN),
    "{failed:?}"
  );
  let started = stage.started();
  assert_eq!(started.len(), 1);
  stage.ended(started[0]).await;
  let (link, heard) = open::<0>(&stage.local(0)).await.unwrap();
  let lucky = process(&link).await;
  drop((link, heard));
  stage.ended(lucky).await;
  let (one, two) = (stage.local(REFUSES), stage.local(REFUSES));
  let (one, two) = tokio::join!(open::<0>(&one), open::<1>(&two));
  assert!(matches!(&one.err(), Some(RunnerError::NotStarted { why, .. }) if why.sentence == BROKEN));
  assert!(matches!(&two.err(), Some(RunnerError::NotStarted { why, .. }) if why.sentence == BROKEN));
}

#[tokio::test]
async fn runner_for_one_window_says_why_it_cannot_work() {
  let (ours, theirs) = duplex(4096);
  let refusing = tokio::spawn(async move { refuse_one::<Small<0>>(way(theirs), &Told::said(BROKEN)).await });
  let failed = open::<0>(&Once(std::sync::Mutex::new(Some(ours)))).await.err();
  assert!(
    matches!(&failed, Some(RunnerError::NotStarted { why, .. }) if why.sentence == BROKEN),
    "{failed:?}"
  );
  soon(refusing).await.unwrap();
}

#[tokio::test]
async fn runner_that_cannot_work_gives_a_window_of_another_version_only_the_sentence() {
  let why = told!("database.newer", file = "data.db");
  let refused = async |version: usize| {
    let (ours, theirs) = duplex(4096);
    let window = Once(std::sync::Mutex::new(Some(ours)));
    let opened = async {
      match version {
        0 => open::<0>(&window).await.err(),
        _ => open::<1>(&window).await.err(),
      }
    };
    let (failed, ()) = tokio::join!(opened, refuse_one::<Small<0>>(way(theirs), &why));
    match failed {
      Some(RunnerError::NotStarted { why, .. }) => why,
      other => panic!("{other:?}"),
    }
  };
  assert_eq!(refused(0).await, why);
  assert_eq!(refused(1).await, Told::said(&why.sentence));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a runner for other tests"]
async fn runner_helper_that_serves() {
  let Some((port, version, folder)) = told() else { return };
  hold_on_to_the_test(port);
  match version {
    0 => run::<0>(&folder).await,
    1 => run::<1>(&folder).await,
    REFUSES => {
      let mut pipe = Pipe::claim(&folder).await.unwrap().linger(LINGER);
      local::refuse::<Small<0>>(&mut pipe, &Told::said(BROKEN)).await;
    }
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
