use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use simpleharness_core::keys::Keys;
use simpleharness_core::remote::{GivesWay, OfSystem, Phones, Pipes};
use simpleharness_devices::{Gives, Inwards, Keeper, Means, Remote, Updates, Wanted, Within};
use simpleharness_link::devices::{Ask, Device, Devices, Line, Offered, Reply, Source, Stands, Updating, door_to};
use simpleharness_link::local::{self, Local, Pipe, Through};
use simpleharness_link::messages::Messages;
use simpleharness_link::phone::Phone as OfPhones;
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
use tokio::sync::watch;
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
    let folder = tempfile::tempdir().unwrap();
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

const FOR_PHONES: &str = "this is for phones";

struct Nobody;

impl Runner for Nobody {
  fn name(&self) -> &str {
    "Nobody"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      let why = Told::said(FOR_PHONES);
      Err(RunnerError::NoData { why })
    })
  }
}

const NOW: &str = "1.2.0";

#[derive(Default)]
struct Updated {
  wanted: Mutex<Vec<Wanted>>,
  stands: watch::Sender<Updating>,
}

impl Updates for Updated {
  fn to(&self, wanted: Wanted) {
    self.wanted.lock().unwrap().push(wanted);
    self.stands.send_replace(Updating::Waits);
  }

  fn stands(&self) -> watch::Receiver<Updating> {
    self.stands.subscribe()
  }
}

struct Computer {
  folder: TempDir,
  keys: Arc<MemoryKeys>,
  link: Link<Devices>,
  heard: Heard<Devices>,
  stands: Stands,
  updates: Arc<Updated>,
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
    Self::of_version(NOW, name, folder, keys).await
  }

  async fn of_version(version: &str, name: &str, folder: TempDir, keys: Arc<MemoryKeys>) -> Self {
    let updates = Arc::new(Updated::default());
    let (keeps, remote) = Keeper::new(Means {
      folder: folder.path().into(),
      safe: Arc::new(OfSystem(keys.clone())),
      gives: Gives::Computer {
        runner: Arc::new(Echo),
        phones: Arc::new(|phone| Arc::new(Phones::new(GivesWay::new(Arc::new(Nobody)), phone))),
        updates: updates.clone(),
      },
      doors: Box::new(Pipes::new(folder.path().into())),
      is_there: Box::new(|_| ()),
      name: name.into(),
      version: version.into(),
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
      updates,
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
    self.offered().await.line
  }

  async fn offered(&self) -> Offered {
    match self.asks(Ask::Offer).await {
      Ok(Reply::Offered(offered)) => offered,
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

struct Phone {
  remote: Arc<Remote>,
  inwards: Inwards,
  stands: watch::Receiver<Stands>,
  keys: Arc<MemoryKeys>,
  _folder: TempDir,
  _keeps: AbortOnDropHandle<()>,
}

impl Phone {
  fn new() -> Self {
    let (folder, keys) = (tempfile::tempdir().unwrap(), Arc::new(MemoryKeys::default()));
    let (inwards, within) = Within::new();
    let (keeps, remote) = Keeper::new(Means {
      folder: folder.path().into(),
      safe: Arc::new(OfSystem(keys.clone())),
      gives: Gives::Nothing,
      doors: Box::new(within),
      is_there: Box::new(|_| ()),
      name: "iPhone".into(),
      version: NOW.into(),
    })
    .unwrap();
    let (shows, stands) = watch::channel(Stands::default());
    remote.follow(move |stands| shows.send(stands.clone()).is_ok());
    Self {
      remote,
      inwards,
      stands,
      keys,
      _folder: folder,
      _keeps: AbortOnDropHandle::new(tokio::spawn(keeps.keep())),
    }
  }

  async fn asks(&self, ask: Ask) -> Result<Reply, Told> {
    timeout(SOON, self.remote.ask(ask)).await.unwrap()
  }

  async fn joins(&self, line: &str) -> Result<Reply, Told> {
    let (line, name, from) = (line.to_owned(), String::new(), Source::Computer);
    self.asks(Ask::Connect { line, name, from }).await
  }

  async fn until(&mut self, is_so: impl Fn(&Stands) -> bool) -> Stands {
    let stands = timeout(SOON, self.stands.wait_for(is_so)).await;
    stands.expect("in time").unwrap().clone()
  }

  async fn sees(&mut self, names: &[&str]) -> Stands {
    let is_so = |stands: &Stands| {
      let here = stands.devices.iter().filter(|device| device.is_here);
      let mut here: Vec<_> = here.map(|device| &device.name).collect();
      here.sort();
      here.into_iter().eq(names)
    };
    self.until(is_so).await
  }

  async fn runner_of(&mut self, name: &str) -> impl Runner {
    let stands = self
      .until(|stands| stands.devices.iter().any(|device| device.name == name))
      .await;
    let device = stands.devices.iter().find(|device| device.name == name).unwrap();
    self.inwards.to(&device.id, name)
  }
}

/// A computer refuses it too, in the words of whoever has it.
async fn why_no_phone(runner: &dyn Runner) -> Told {
  match timeout(SOON, Link::<OfPhones>::open(runner)).await.unwrap() {
    Err(RunnerError::NotStarted { why, .. }) => why,
    Err(other) => panic!("{other}"),
    Ok(_) => panic!("there is a runner"),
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
async fn computer_has_an_older_one_update_itself_and_sees_how_it_goes() {
  let relay = AtHome::new().await;
  let (mut desk, mini) = two(&relay).await;
  let (folder, keys) = mini.ends().await;
  desk.until(|stands| !stands.devices[0].is_here).await;
  let mut mini = Computer::of_version("1.1.0", "Mini", folder, keys).await;
  desk.sees(&["Mini"]).await;
  mini.sees(&["Desk"]).await;
  let of = |on: &Computer, name: &str| Ask::Update {
    device: on.device(name).id.clone(),
    stops_everything: true,
    by_itself: false,
  };
  // The relay says that it is there before the two have greeted each other.
  says_back(&mini.runner_of("Desk")).await;
  says_back(&desk.runner_of("Mini")).await;
  // The older one can want nothing of the newer one.
  assert_eq!(mini.asks(of(&mini, "Desk")).await, Ok(Reply::Done));
  assert_eq!(desk.asks(of(&desk, "Mini")).await, Ok(Reply::Done));
  desk.until(|stands| stands.devices[0].updating == Updating::Waits).await;
  let wanted = Wanted {
    version: NOW.into(),
    stops_everything: true,
    by_itself: false,
  };
  assert_eq!(*mini.updates.wanted.lock().unwrap(), [wanted]);
  assert_eq!(*desk.updates.wanted.lock().unwrap(), []);

  let failed = Updating::Failed {
    why: "No room on the disk.".into(),
  };
  mini.updates.stands.send_replace(failed.clone());
  desk.until(|stands| stands.devices[0].updating == failed).await;

  assert_eq!(mini.asks(Ask::LetsUse(false)).await, Ok(Reply::Done));
  assert_eq!(desk.asks(of(&desk, "Mini")).await, Ok(Reply::Done));
  // Comes after it on the same way.
  assert_eq!(why_not(&desk.runner_of("Mini")).await, "device.not_let");
  assert_eq!(mini.updates.wanted.lock().unwrap().len(), 1);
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
  let relay = AtHome::new().await;
  let (mut desk, mini) = two(&relay).await;
  let helper = Pair::new().unwrap().public();
  relay.relay.let_in(None, &helper).unwrap();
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
    (format!("{address}/7hk2m9x4pqrs3tvw8yza"), "device.code_refused"),
    (format!("{silent}/7hk2m9x4pqrs3tvw8yza"), "device.not_reached"),
  ] {
    let refused = desk.joins(line, Source::Computer).await.unwrap_err();
    assert_eq!(refused.key, why);
  }
  assert!(desk.keys.read("relay").unwrap().is_none());
  desk.connects(line, Source::Log).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_gets_what_computers_have_for_phones_and_never_their_runner() {
  let relay = AtHome::new().await;
  let (mut desk, mut mini) = two(&relay).await;
  let mut phone = Phone::new();
  let line = desk.offered().await.for_phone;
  assert_eq!(phone.joins(&line).await, Ok(Reply::Done));
  phone.sees(&["Desk", "Mini"]).await;
  for computer in [&mut desk, &mut mini] {
    let is_so = |stands: &Stands| stands.devices.iter().any(|device| device.is_phone && device.is_here);
    computer.until(is_so).await;
  }
  for name in ["Desk", "Mini"] {
    let runner = phone.runner_of(name).await;
    assert_eq!(why_no_phone(&runner).await.sentence, FOR_PHONES, "{name}");
    let as_window = timeout(SOON, Link::<Messages>::open(&runner)).await.unwrap();
    assert!(matches!(as_window, Err(RunnerError::NotStarted { .. })), "{name}");
  }
  assert_eq!(desk.asks(Ask::LetsUse(false)).await, Ok(Reply::Done));
  let runner = phone.runner_of("Desk").await;
  assert_eq!(why_no_phone(&runner).await.key, "device.not_let");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_line_lets_in_only_what_it_is_for() {
  let relay = AtHome::new().await;
  let mut desk = Computer::new("Desk").await;
  desk.connects(relay.line(), Source::Log).await;
  desk.is_connected().await;
  let (phone, mini) = (Phone::new(), Computer::new("Mini").await);
  let Offered { line, for_phone, .. } = desk.offered().await;
  assert_eq!(phone.joins(&line).await.unwrap_err().key, "device.code_for_a_computer");
  let refused = mini.joins(for_phone.clone(), Source::Computer).await;
  assert_eq!(refused.unwrap_err().key, "device.code_for_a_phone");
  assert_eq!(phone.joins(&for_phone).await, Ok(Reply::Done));
  assert_eq!(
    mini.joins(line, Source::Computer).await.unwrap_err().key,
    "device.code_refused",
    "both are for one device"
  );
  mini.connects(desk.offers().await, Source::Computer).await;
  desk
    .until(|stands| stands.devices.len() == 2 && stands.devices.iter().all(|device| device.is_here))
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn six_digits_can_be_guessed_only_a_few_times() {
  let relay = AtHome::new().await;
  let mut desk = Computer::new("Desk").await;
  desk.connects(relay.line(), Source::Log).await;
  desk.is_connected().await;
  let Offered { line, for_phone, .. } = desk.offered().await;
  let (address, code) = for_phone.rsplit_once('/').unwrap();
  let wrong = if code == "000000" { "000001" } else { "000000" };
  let phone = Phone::new();
  for _ in 0..5 {
    let refused = phone.joins(&format!("{address}/{wrong}")).await.unwrap_err();
    assert_eq!(refused.key, "device.code_refused");
  }
  assert_eq!(phone.joins(&for_phone).await.unwrap_err().key, "device.code_refused");
  assert_eq!(phone.keys.names().len(), 0);
  let mini = Computer::new("Mini").await;
  mini.connects(line, Source::Computer).await;
  desk.sees(&["Mini"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_has_the_name_that_a_computer_gave_it_and_is_gone_once_it_is_removed() {
  let relay = AtHome::new().await;
  let (mut desk, mut mini) = two(&relay).await;
  let mut phone = Phone::new();
  let line = desk.offered().await.for_phone;
  assert_eq!(phone.joins(&line).await, Ok(Reply::Done));
  let is_phone = |stands: &Stands| stands.devices.iter().any(|device| device.is_phone);
  desk.until(is_phone).await;
  let id = desk
    .stands
    .devices
    .iter()
    .find(|device| device.is_phone)
    .unwrap()
    .id
    .clone();
  let rename = Ask::Rename {
    device: id.clone(),
    name: "Kim’s iPhone".into(),
  };
  assert_eq!(desk.asks(rename).await, Ok(Reply::Done));
  desk.sees(&["Kim’s iPhone", "Mini"]).await;
  mini.sees(&["Desk", "Kim’s iPhone"]).await;
  // Who removes it can say so itself only once it has greeted it.
  phone.sees(&["Desk", "Mini"]).await;
  assert_eq!(desk.asks(Ask::Remove(id)).await, Ok(Reply::Done));
  desk.sees(&["Mini"]).await;
  mini.sees(&["Desk"]).await;
  phone.until(|stands| stands.removed_from.is_some()).await;
  assert_eq!(phone.keys.names().len(), 0);
}
