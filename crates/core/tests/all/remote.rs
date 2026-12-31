use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use simpleharness_core::keys::Keys;
use simpleharness_core::remote::{AtSignIn, Keeper, Means};
use simpleharness_link::devices::{Ask, Device, Devices, Line, Reply, Source, Stands, door_to};
use simpleharness_link::local::{self, Local, Pipe, Through};
use simpleharness_link::messages::Messages;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::told::Told;
use simpleharness_link::window::{Heard, Link};
use simpleharness_relay::Relay;
use simpleharness_relay::list::{List, own_keys};
use simpleharness_sealed::keys::Keys as Pair;
use simpleharness_sealed::wire::lets_in::{LetsIn, Then};
use simpleharness_sealed::wire::{JOIN, message};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy, duplex, split};
use tokio::net::TcpListener;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::task::AbortOnDropHandle;

use crate::support::keys::MemoryKeys;

const SOON: Duration = Duration::from_secs(30);

struct AtHome {
  relay: Arc<Relay>,
  folder: TempDir,
  _serving: AbortOnDropHandle<()>,
}

impl AtHome {
  async fn new() -> Self {
    Self::begin(tempfile::tempdir().unwrap()).await
  }

  async fn begin(folder: TempDir) -> Self {
    let listens = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let name = listens.local_addr().unwrap().to_string();
    let (list, keys) = (List::load(folder.path()).unwrap(), own_keys(folder.path()).unwrap());
    let relay = Relay::new(name, list, keys);
    let router = relay.router();
    Self {
      relay,
      folder,
      _serving: AbortOnDropHandle::new(tokio::spawn(async move {
        axum::serve(listens, router).await.unwrap();
      })),
    }
  }

  fn line(&self) -> String {
    self.relay.new_first_code().unwrap()
  }
}

/// Says back what it hears, so that a test sees whose bytes arrive where.
struct Echo;

impl Runner for Echo {
  fn name(&self) -> &str {
    "Echo"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (ours, theirs) = duplex(4096);
    tokio::spawn(async move {
      let (mut incoming, mut outgoing) = split(theirs);
      let _ = copy(&mut incoming, &mut outgoing).await;
    });
    let (incoming, outgoing) = split(ours);
    Box::pin(async {
      Ok(Way {
        incoming: Box::new(incoming),
        outgoing: Box::new(outgoing),
      })
    })
  }
}

struct Computer {
  folder: TempDir,
  keys: Arc<MemoryKeys>,
  link: Link<Devices>,
  heard: Heard<Devices>,
  stands: Stands,
  _runs: [AbortOnDropHandle<()>; 2],
}

/// It is there already, so nothing is started.
fn keeper(folder: &Path) -> Local {
  Local::new("nobody-starts-this", folder)
}

impl Computer {
  async fn new(name: &str) -> Self {
    Self::begin(name, tempfile::tempdir().unwrap(), Arc::new(MemoryKeys::default())).await
  }

  async fn begin(name: &str, folder: TempDir, keys: Arc<MemoryKeys>) -> Self {
    let (keeps, remote) = Keeper::new(Means {
      folder: folder.path().into(),
      keys: keys.clone(),
      runner: Arc::new(Echo),
      at_sign_in: AtSignIn::Never,
      name: name.into(),
    })
    .unwrap();
    let mut pipe = Pipe::claim(folder.path()).await.unwrap();
    let runs = [
      AbortOnDropHandle::new(tokio::spawn(keeps.keep())),
      AbortOnDropHandle::new(tokio::spawn(async move { local::serve(&mut pipe, remote).await })),
    ];
    let (link, heard) = Link::<Devices>::open(&keeper(folder.path())).await.unwrap();
    link.ask(Ask::Follow).await.unwrap().unwrap();
    Self {
      folder,
      keys,
      link,
      heard,
      stands: Stands::default(),
      _runs: runs,
    }
  }

  async fn ends(self) -> (TempDir, Arc<MemoryKeys>) {
    let Self {
      folder,
      keys,
      link,
      heard,
      _runs: runs,
      ..
    } = self;
    drop((link, heard));
    for run in runs {
      run.abort();
      let _ = run.await;
    }
    (folder, keys)
  }

  async fn asks(&self, ask: Ask) -> Result<Reply, Told> {
    timeout(SOON, self.link.ask(ask)).await.unwrap().unwrap()
  }

  async fn joins(&self, line: String, from: Source) -> Result<Reply, Told> {
    let name = String::new();
    self.asks(Ask::Connect { line, name, from }).await
  }

  async fn connects(&self, line: String, from: Source) {
    assert_eq!(self.joins(line, from).await, Ok(Reply::Done));
  }

  async fn offers(&self) -> String {
    match self.asks(Ask::Offer).await {
      Ok(Reply::Offered(offered)) => offered.line,
      other => panic!("{other:?}"),
    }
  }

  async fn until(&mut self, is_so: impl Fn(&Stands) -> bool) {
    while !is_so(&self.stands) {
      let next = timeout(SOON, self.heard.next()).await;
      self.stands = next.unwrap_or_else(|_| panic!("it stays {:?}", self.stands)).unwrap();
    }
  }

  async fn is_connected(&mut self) {
    let is_so = |stands: &Stands| stands.relay.as_ref().is_some_and(|relay| relay.line == Line::Connected);
    self.until(is_so).await;
  }

  async fn sees(&mut self, names: &[&str]) {
    let is_so = |stands: &Stands| {
      let mut here: Vec<_> = stands.devices.iter().filter(|device| device.is_here).collect();
      here.sort_by_key(|device| &device.name);
      here.len() == stands.devices.len() && here.iter().map(|device| &device.name).eq(names)
    };
    self.until(is_so).await;
  }

  fn device(&self, name: &str) -> &Device {
    let mut devices = self.stands.devices.iter();
    devices.find(|device| device.name == name).unwrap()
  }

  fn runner_of(&self, name: &str) -> Through {
    let device = self.device(name);
    let door = door_to(self.folder.path(), &device.id);
    Through::new(keeper(self.folder.path()), door, name.into())
  }
}

async fn two(relay: &AtHome) -> (Computer, Computer) {
  let (mut desk, mut mini) = (Computer::new("Desk").await, Computer::new("Mini").await);
  desk.connects(relay.line(), Source::Log).await;
  desk.is_connected().await;
  mini.connects(desk.offers().await, Source::Computer).await;
  desk.sees(&["Mini"]).await;
  mini.sees(&["Desk"]).await;
  (desk, mini)
}

async fn open(runner: &Through) -> Way {
  let mut way = timeout(SOON, runner.reach()).await.unwrap().unwrap();
  way.outgoing.write_all(b"who is there").await.unwrap();
  let mut said = vec![0; 12];
  timeout(SOON, way.incoming.read_exact(&mut said))
    .await
    .unwrap()
    .unwrap();
  assert_eq!(said, b"who is there");
  way
}

async fn says_back(runner: &Through) {
  drop(open(runner).await);
}

async fn why_not(runner: &Through) -> String {
  match timeout(SOON, Link::<Messages>::open(runner)).await.unwrap() {
    Err(RunnerError::NotStarted { why, .. }) => why.key,
    Err(other) => panic!("{other}"),
    Ok(_) => panic!("there is a runner"),
  }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_computers_reach_the_runner_of_each_other() {
  let relay = AtHome::new().await;
  let (desk, mini) = two(&relay).await;
  says_back(&desk.runner_of("Mini")).await;
  says_back(&mini.runner_of("Desk")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computer_that_gives_its_runner_to_nobody_still_sees_the_others() {
  let relay = AtHome::new().await;
  let (desk, mini) = two(&relay).await;
  assert_eq!(mini.asks(Ask::LetsUse(false)).await, Ok(Reply::Done));
  // What another computer has begun before ends with it, so it may have to begin anew first.
  let why = why_not(&desk.runner_of("Mini")).await;
  assert_eq!(why, "device.not_let");
  says_back(&mini.runner_of("Desk")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computer_that_one_has_added_is_known_to_all_and_gone_from_all() {
  let relay = AtHome::new().await;
  let (mut desk, mut mini) = two(&relay).await;
  let mut tower = Computer::new("Tower").await;
  tower.connects(mini.offers().await, Source::Computer).await;
  tower.sees(&["Desk", "Mini"]).await;
  desk.sees(&["Mini", "Tower"]).await;
  says_back(&desk.runner_of("Tower")).await;

  let theirs = tower.runner_of("Desk");
  let mut still_open = open(&theirs).await;
  let (gone, runner) = (desk.device("Tower").id.clone(), desk.runner_of("Tower"));
  assert_eq!(desk.asks(Ask::Remove(gone)).await, Ok(Reply::Done));
  desk.sees(&["Mini"]).await;
  mini.sees(&["Desk"]).await;
  tower.until(|stands| stands.removed_from.is_some()).await;
  assert_eq!(why_not(&runner).await, "device.not_there");
  assert_eq!((tower.stands.relay.as_ref(), tower.keys.names().len()), (None, 0));
  let ended = timeout(SOON, still_open.incoming.read(&mut [0; 1])).await.unwrap();
  assert!(matches!(ended, Ok(0) | Err(_)), "{ended:?}");
  assert_eq!(why_not(&theirs).await, "device.not_there");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computers_find_each_other_after_a_new_start() {
  let relay = AtHome::new().await;
  let (mut desk, mini) = two(&relay).await;
  let (folder, keys) = mini.ends().await;
  let mut mini = Computer::begin("Another name of the system", folder, keys).await;
  mini.sees(&["Desk"]).await;
  assert_eq!(mini.stands.name, "Mini");
  desk.sees(&["Mini"]).await;
  says_back(&mini.runner_of("Desk")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn word_of_the_relay_alone_deletes_nothing() {
  let relay = AtHome::new().await;
  let (desk, mini) = two(&relay).await;
  let (folder, keys) = mini.ends().await;
  let gone = desk.device("Mini").id.clone();
  assert_eq!(desk.asks(Ask::Remove(gone)).await, Ok(Reply::Done));
  let mut mini = Computer::begin("Mini", folder, keys).await;
  let is_so = |stands: &Stands| stands.relay.as_ref().is_some_and(|relay| relay.line == Line::NotIn);
  mini.until(is_so).await;
  assert_eq!((mini.keys.names().len(), mini.stands.devices.len()), (1, 1));
  assert_eq!(why_not(&mini.runner_of("Desk")).await, "device.not_in");
  assert_eq!(mini.asks(Ask::Disconnect).await, Ok(Reply::Done));
  mini.until(|stands| stands.relay.is_none()).await;
  assert_eq!(mini.keys.names().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_that_only_the_relay_knows_is_shown_and_can_be_removed() {
  let folder = tempfile::tempdir().unwrap();
  let helper = Pair::new().unwrap().public();
  List::load(folder.path()).unwrap().add(&helper).unwrap();
  let relay = AtHome::begin(folder).await;
  relay.relay.wants_a_code();
  let (mut desk, mini) = two(&relay).await;
  desk
    .until(|stands| stands.devices.iter().any(|device| !device.is_known))
    .await;
  let mut unknown = desk.stands.devices.iter().filter(|device| !device.is_known);
  let found = unknown.next().unwrap().clone();
  assert!(unknown.next().is_none() && !found.is_here && found.name.is_empty());
  assert_eq!(desk.asks(Ask::Remove(found.id)).await, Ok(Reply::Done));
  desk.sees(&["Mini"]).await;
  let is_out = async {
    while !List::load(relay.folder.path()).is_ok_and(|list| list.get(&helper.id()).is_none()) {
      sleep(Duration::from_millis(20)).await;
    }
  };
  timeout(SOON, is_out).await.unwrap();
  says_back(&mini.runner_of("Desk")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_says_from_which_device_another_one_came() {
  let relay = AtHome::new().await;
  let (mut desk, mini) = two(&relay).await;
  let mut tower = Computer::new("Tower").await;
  tower.connects(mini.offers().await, Source::Computer).await;
  tower.sees(&["Desk", "Mini"]).await;
  desk.sees(&["Mini", "Tower"]).await;
  let by = |computer: &Computer, name: &str| computer.device(name).by.clone();
  assert_eq!((by(&desk, "Mini"), by(&desk, "Tower")), ("".into(), "Mini".into()));
  assert_eq!((by(&tower, "Mini"), by(&tower, "Desk")), ("".into(), "Mini".into()));
  assert!(desk.stands.devices.iter().all(|device| device.since > 0));
}

/// Knows its own first code, and answers as if it were a computer of the person that is there already.
async fn hostile(listens: TcpListener, code: String) {
  let (own, relay) = (Pair::new().unwrap(), Pair::new().unwrap());
  while let Ok((stream, _)) = listens.accept().await {
    let mut line = accept_async(stream).await.unwrap();
    let mut lets_in = LetsIn::Waits;
    while let Some(Ok(Message::Binary(heard))) = line.next().await {
      let mut says = Vec::new();
      match lets_in.hears(&code, &own, &heard[1..]).unwrap() {
        Then::Say(next) => says.push(next),
        Then::In { last, mut session, .. } => {
          let welcome = serde_json::json!({ "relay": STANDARD.encode(relay.public().to_bytes()) });
          says.push(last);
          says.extend(session.seal(welcome.to_string().as_bytes()).unwrap());
        }
      }
      for next in says {
        let next = Message::Binary(message(JOIN, &[&next]).into());
        line.send(next).await.unwrap();
      }
    }
  }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn relay_that_poses_as_a_computer_is_given_nothing() {
  let listens = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listens.local_addr().unwrap();
  let code = "first7hk2m9x4pqrs3tvw8yza".to_owned();
  let _serving = AbortOnDropHandle::new(tokio::spawn(hostile(listens, code.clone())));
  let mut desk = Computer::new("Desk").await;
  let refused = desk.joins(format!("{address}/{code}"), Source::Log).await.unwrap_err();
  assert_eq!(refused.key, "device.other_answered");
  desk.until(|stands| stands.name == "Desk").await;
  assert_eq!((desk.stands.relay.as_ref(), desk.keys.names().len()), (None, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn line_that_is_said_to_be_from_elsewhere_is_not_used_up() {
  let relay = AtHome::new().await;
  let (mut desk, mini) = (Computer::new("Desk").await, Computer::new("Mini").await);
  let first = relay.line();
  let refused = desk.joins(first.clone(), Source::Computer).await.unwrap_err();
  assert_eq!(refused.key, "device.from_the_log");
  desk.connects(first, Source::Log).await;
  desk.is_connected().await;
  let line = desk.offers().await;
  let refused = mini.joins(line.clone(), Source::Log).await.unwrap_err();
  assert_eq!(refused.key, "device.from_a_computer");
  mini.connects(line, Source::Computer).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computer_that_disconnects_keeps_nothing() {
  let relay = AtHome::new().await;
  let (mut desk, mut mini) = two(&relay).await;
  assert_eq!(mini.asks(Ask::Disconnect).await, Ok(Reply::Done));
  mini.until(|stands| stands.relay.is_none()).await;
  assert_eq!((mini.stands.removed_from.as_ref(), mini.keys.names().len()), (None, 0));
  desk
    .until(|stands| stands.devices.iter().all(|device| !device.is_here))
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn line_that_leads_nowhere_says_why() {
  let relay = AtHome::new().await;
  let desk = Computer::new("Desk").await;
  let line = relay.line();
  let (address, _) = line.rsplit_once('/').unwrap();
  let nobody = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let silent = nobody.local_addr().unwrap().to_string();
  drop(nobody);
  for (line, why) in [
    ("418206".to_owned(), "device.no_line"),
    (format!("{address}/418206"), "device.code_refused"),
    (format!("{silent}/418206"), "device.not_reached"),
  ] {
    let refused = desk.joins(line, Source::Computer).await.unwrap_err();
    assert_eq!(refused.key, why);
  }
  assert!(desk.keys.read("relay").unwrap().is_none());
  desk.connects(line, Source::Log).await;
}
