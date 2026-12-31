use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use simpleharness_core::keys::Keys;
use simpleharness_core::remote::{AtSignIn, Keeper, Means};
use simpleharness_link::devices::{Ask, Device, Devices, Line, Reply, Stands, door_to};
use simpleharness_link::local::{self, Local, Pipe, Through};
use simpleharness_link::messages::Messages;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::told::Told;
use simpleharness_link::window::{Heard, Link};
use simpleharness_relay::Relay;
use simpleharness_relay::list::{List, own_keys};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy, duplex, split};
use tokio::net::TcpListener;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

use crate::support::keys::MemoryKeys;

const SOON: Duration = Duration::from_secs(30);

struct AtHome {
  relay: Arc<Relay>,
  _folder: TempDir,
  _serving: AbortOnDropHandle<()>,
}

impl AtHome {
  async fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    let listens = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let name = listens.local_addr().unwrap().to_string();
    let (list, keys) = (List::load(folder.path()).unwrap(), own_keys(folder.path()).unwrap());
    let relay = Relay::new(name, list, keys);
    let router = relay.router();
    Self {
      relay,
      _folder: folder,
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

  async fn begins_again(self, name: &str) -> Self {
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
    Self::begin(name, folder, keys).await
  }

  async fn asks(&self, ask: Ask) -> Result<Reply, Told> {
    timeout(SOON, self.link.ask(ask)).await.unwrap().unwrap()
  }

  async fn connects(&self, line: String) {
    let name = String::new();
    assert_eq!(self.asks(Ask::Connect { line, name }).await, Ok(Reply::Done));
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
  desk.connects(relay.line()).await;
  desk.is_connected().await;
  mini.connects(desk.offers().await).await;
  desk.sees(&["Mini"]).await;
  mini.sees(&["Desk"]).await;
  (desk, mini)
}

async fn says_back(runner: &Through) -> Vec<u8> {
  let mut way = timeout(SOON, runner.reach()).await.unwrap().unwrap();
  way.outgoing.write_all(b"who is there").await.unwrap();
  let mut said = vec![0; 12];
  timeout(SOON, way.incoming.read_exact(&mut said))
    .await
    .unwrap()
    .unwrap();
  said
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
  assert_eq!(says_back(&desk.runner_of("Mini")).await, b"who is there");
  assert_eq!(says_back(&mini.runner_of("Desk")).await, b"who is there");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computer_that_gives_its_runner_to_nobody_still_sees_the_others() {
  let relay = AtHome::new().await;
  let (desk, mini) = two(&relay).await;
  assert_eq!(mini.asks(Ask::LetsUse(false)).await, Ok(Reply::Done));
  // What another computer has begun before ends with it, so it may have to begin anew first.
  let why = why_not(&desk.runner_of("Mini")).await;
  assert_eq!(why, "device.not_let");
  assert_eq!(says_back(&mini.runner_of("Desk")).await, b"who is there");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computer_that_one_has_added_is_known_to_all_and_gone_from_all() {
  let relay = AtHome::new().await;
  let (mut desk, mut mini) = two(&relay).await;
  let mut tower = Computer::new("Tower").await;
  tower.connects(mini.offers().await).await;
  tower.sees(&["Desk", "Mini"]).await;
  desk.sees(&["Mini", "Tower"]).await;
  assert_eq!(says_back(&desk.runner_of("Tower")).await, b"who is there");

  let (gone, runner) = (desk.device("Tower").id.clone(), desk.runner_of("Tower"));
  assert_eq!(desk.asks(Ask::Remove(gone)).await, Ok(Reply::Done));
  desk.sees(&["Mini"]).await;
  mini.sees(&["Desk"]).await;
  tower.until(|stands| stands.removed_from.is_some()).await;
  assert_eq!(why_not(&runner).await, "device.not_there");
  assert_eq!((tower.stands.relay.as_ref(), tower.keys.names().len()), (None, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computers_find_each_other_after_a_new_start() {
  let relay = AtHome::new().await;
  let (mut desk, mini) = two(&relay).await;
  let mut mini = mini.begins_again("Another name of the system").await;
  mini.sees(&["Desk"]).await;
  assert_eq!(mini.stands.name, "Mini");
  desk.sees(&["Mini"]).await;
  assert_eq!(says_back(&mini.runner_of("Desk")).await, b"who is there");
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
    let name = String::new();
    let refused = desk.asks(Ask::Connect { line, name }).await.unwrap_err();
    assert_eq!(refused.key, why);
  }
  assert!(desk.keys.read("relay").unwrap().is_none());
  desk.connects(line).await;
}
