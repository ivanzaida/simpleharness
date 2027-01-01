#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::{SinkExt, StreamExt};
use simpleharness_relay::Relay;
use simpleharness_relay::list::{List, own_keys};
use simpleharness_sealed::keys::{Keys, Public};
use simpleharness_sealed::session::Opening;
use simpleharness_sealed::wire::comes_in::{ComesIn, Then};
use simpleharness_sealed::wire::lets_in::{self, LetsIn};
use simpleharness_sealed::wire::{
  GUEST_SAYS, JOIN, KNOWN, LET_IN, LISTED, NO, OFFER, PASS, REMOVE, THERE, message, split,
};
use tempfile::TempDir;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

struct Place {
  relay: Arc<Relay>,
  address: String,
  folder: TempDir,
}

async fn place() -> Place {
  let folder = tempfile::tempdir().unwrap();
  let (list, keys) = (List::load(folder.path()).unwrap(), own_keys(folder.path()).unwrap());
  let relay = Relay::new("relay.example".into(), list, keys);
  let listens = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = format!("ws://{}/connect", listens.local_addr().unwrap());
  let router = relay.router();
  tokio::spawn(async move { axum::serve(listens, router).await });
  Place { relay, address, folder }
}

const SOON: Duration = Duration::from_secs(60);

struct Line(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Line {
  async fn new(place: &Place) -> Self {
    Self(connect_async(&place.address).await.unwrap().0)
  }

  async fn say(&mut self, kind: u8, parts: &[&[u8]]) {
    let _ = self.0.send(Message::Binary(message(kind, parts).into())).await;
  }

  async fn next(&mut self) -> Option<Vec<u8>> {
    loop {
      match self.0.next().await? {
        Ok(Message::Binary(bytes)) => return Some(bytes.into()),
        Ok(Message::Close(_)) | Err(_) => return None,
        Ok(_) => {}
      }
    }
  }

  async fn any(&mut self) -> Option<Vec<u8>> {
    timeout(SOON, self.next()).await.expect("nothing came")
  }

  async fn hear(&mut self, kind: u8) -> Vec<u8> {
    let hears = async {
      loop {
        let heard = self.next().await.expect("the connection ended");
        if heard[0] == kind {
          return heard[1..].to_vec();
        }
        assert_ne!(heard[0], NO, "{}", String::from_utf8_lossy(&heard[1..]));
      }
    };
    timeout(SOON, hears).await.expect("it did not come")
  }

  /// It never reads what it is answered.
  async fn pings_until_it_is_cut_off(&mut self, within: Duration) {
    let begun = Instant::now();
    loop {
      let ping = Message::Ping(vec![0; 125].into());
      match timeout(Duration::from_secs(1), self.0.send(ping)).await {
        Ok(Ok(())) => tokio::time::sleep(Duration::from_millis(1)).await,
        Ok(Err(_)) => return,
        Err(_) => {}
      }
      assert!(begun.elapsed() < within, "it keeps its place");
    }
  }
}

fn code(relay: &Relay) -> String {
  relay.new_first_code().unwrap().rsplit_once('/').unwrap().1.to_owned()
}

/// Gives what the one that let it in said first.
async fn join(line: &mut Line, keys: &Keys, code: &str) -> Result<(serde_json::Value, Public), String> {
  let (mut comes, first) = ComesIn::new(code, [3; 16]).unwrap();
  line.say(JOIN, &[&first]).await;
  loop {
    let heard = line.any().await.ok_or("ended")?;
    if heard[0] == NO {
      return Err(String::from_utf8_lossy(&heard[1..]).into_owned());
    }
    match comes.hears(keys, &heard[1..]).map_err(|error| error.to_string())? {
      Then::Say(says) => line.say(JOIN, &[&says]).await,
      Then::In { mut session, there } => {
        let said = session.open(&line.hear(JOIN).await).unwrap().unwrap();
        return Ok((serde_json::from_slice(&said).unwrap(), there));
      }
    }
  }
}

async fn known(place: &Place, keys: &Keys, relay: &Public) -> Line {
  let mut line = Line::new(place).await;
  let mut opening = Opening::again(keys, relay, true).unwrap();
  line.say(KNOWN, &[&keys.public().id(), &opening.says().unwrap()]).await;
  opening.hears(&line.hear(KNOWN).await).unwrap();
  let mut session = opening.done().unwrap();
  let proof = session.seal(b"here").unwrap();
  line.say(KNOWN, &[&proof[0]]).await;
  assert_eq!(session.open(&line.hear(KNOWN).await).unwrap().unwrap(), b"welcome");
  let listed = line.any().await.unwrap();
  assert_eq!(listed[0], LISTED);
  assert!(listed[1..].chunks(16).any(|id| id == keys.public().id()));
  line
}

async fn first(place: &Place) -> (Keys, Public) {
  let keys = Keys::new().unwrap();
  let (said, there) = join(&mut Line::new(place).await, &keys, &code(&place.relay))
    .await
    .unwrap();
  let relay = Public::from_bytes(&STANDARD.decode(said["relay"].as_str().unwrap()).unwrap()).unwrap();
  assert_eq!(relay, there);
  (keys, relay)
}

fn another(place: &Place) -> Keys {
  let keys = Keys::new().unwrap();
  place.relay.let_in(None, &keys.public()).unwrap();
  keys
}

/// Its handshake is done, and only the proof is still to come.
async fn without_proof(place: &Place, keys: &Keys, relay: &Public) -> (Line, Vec<u8>) {
  let mut line = Line::new(place).await;
  let mut opening = Opening::again(keys, relay, true).unwrap();
  line.say(KNOWN, &[&keys.public().id(), &opening.says().unwrap()]).await;
  opening.hears(&line.hear(KNOWN).await).unwrap();
  let proof = opening.done().unwrap().seal(b"here").unwrap().remove(0);
  (line, proof)
}

#[tokio::test]
async fn a_computer_comes_in_by_the_log_and_a_phone_by_the_computer() {
  let place = place().await;
  let (computer, relay) = first(&place).await;
  assert_eq!(place.relay.new_first_code(), None);
  let mut at_computer = known(&place, &computer, &relay).await;
  at_computer.say(OFFER, &[&[1]]).await;

  let phone = Keys::new().unwrap();
  let phones = phone.public();
  let computers = computer.public();
  let mut at_phone = Line::new(&place).await;
  let comes = tokio::spawn(async move {
    let joined = join(&mut at_phone, &phone, "271828").await;
    (joined, phone)
  });
  let mut lets_in = LetsIn::Waits;
  let mut lets = loop {
    let heard = at_computer.hear(GUEST_SAYS).await;
    let (guest, heard) = split::<8>(&heard).unwrap();
    match lets_in.hears("271828", &computer, heard).unwrap() {
      lets_in::Then::Say(says) => at_computer.say(GUEST_SAYS, &[&guest, &says]).await,
      lets_in::Then::In { last, session, new } => {
        assert_eq!(new, phones);
        at_computer.say(LET_IN, &[&guest, &new.to_bytes()]).await;
        assert_eq!(at_computer.hear(LET_IN).await, guest);
        let helper = Keys::new().unwrap().public();
        at_computer.say(LET_IN, &[&guest, &helper.to_bytes()]).await;
        at_computer.say(GUEST_SAYS, &[&guest, &last]).await;
        break (guest, session);
      }
    }
  };
  let sealed = lets.1.seal(br#"{"name":"PC"}"#).unwrap();
  at_computer.say(GUEST_SAYS, &[&lets.0, &sealed[0]]).await;
  let (joined, phone) = comes.await.unwrap();
  let (said, there) = joined.unwrap();
  assert_eq!((said["name"].as_str(), there), (Some("PC"), computers.clone()));

  let mut at_phone = known(&place, &phone, &relay).await;
  assert_eq!(at_phone.hear(THERE).await, [&computers.id()[..], &[1]].concat());
  assert_eq!(at_computer.hear(THERE).await, [&phones.id()[..], &[1]].concat());

  at_phone.say(PASS, &[&computers.id(), b"sealed"]).await;
  assert_eq!(at_computer.hear(PASS).await, [&phones.id()[..], b"sealed"].concat());
  drop(at_phone);
  assert_eq!(at_computer.hear(THERE).await, [&phones.id()[..], &[0]].concat());
  at_computer.say(PASS, &[&phones.id(), b"sealed"]).await;
  assert_eq!(at_computer.hear(THERE).await, [&phones.id()[..], &[0]].concat());

  let kept = List::load(place.folder.path()).unwrap();
  assert_eq!(kept.len(), 2, "one guest is one device");
  assert_eq!(own_keys(place.folder.path()).unwrap().public(), relay);
}

#[tokio::test]
async fn a_removed_device_is_cut_off_and_does_not_get_in_again() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let mut line = known(&place, &keys, &relay).await;
  line.say(REMOVE, &[&keys.public().id()]).await;
  assert_eq!(line.any().await.unwrap()[0], NO);
  assert_eq!(line.any().await, None);
  assert!(List::load(place.folder.path()).unwrap().is_empty());

  let mut line = Line::new(&place).await;
  let hello = Opening::again(&keys, &relay, true).unwrap().says().unwrap();
  line.say(KNOWN, &[&keys.public().id(), &hello]).await;
  assert_eq!(line.any().await.unwrap()[0], NO);
  assert!(place.relay.new_first_code().is_some());
}

#[tokio::test]
async fn a_device_that_is_removed_while_it_comes_does_not_get_in() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let (mut half, proof) = without_proof(&place, &keys, &relay).await;
  let mut line = known(&place, &keys, &relay).await;
  line.say(REMOVE, &[&keys.public().id()]).await;
  assert_eq!(line.any().await.unwrap()[0], NO);
  half.say(KNOWN, &[&proof]).await;
  while let Some(heard) = half.any().await {
    assert_ne!(heard[0], THERE, "it is in");
  }
}

#[tokio::test]
async fn a_removed_device_hears_who_did_it_and_then_it_is_out() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let removed = another(&place);
  let mut line = known(&place, &keys, &relay).await;
  let mut cut_off = known(&place, &removed, &relay).await;
  let (own, id) = (keys.public().id(), removed.public().id());
  assert_eq!(cut_off.hear(THERE).await, [&own[..], &[1]].concat());
  line.say(REMOVE, &[&id, b"farewell"]).await;
  assert_eq!(line.hear(LISTED).await, own);
  assert_eq!(line.hear(REMOVE).await, id);
  assert_eq!(cut_off.hear(PASS).await, [&own[..], b"farewell"].concat());
  assert_eq!(cut_off.any().await.unwrap()[0], NO);
  assert_eq!(cut_off.any().await, None);
}

#[tokio::test]
async fn a_removed_device_that_goes_on_talking_does_not_keep_its_place() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let removed = another(&place);
  let mut line = known(&place, &keys, &relay).await;
  let mut stays = known(&place, &removed, &relay).await;
  line.say(REMOVE, &[&removed.public().id()]).await;
  line.hear(REMOVE).await;
  stays.pings_until_it_is_cut_off(Duration::from_secs(20)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_device_that_reads_nothing_is_cut_off_and_holds_nobody_up() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let deaf = another(&place);
  let id = deaf.public().id();
  let mut line = known(&place, &keys, &relay).await;
  let mut hears_nothing = known(&place, &deaf, &relay).await;
  assert_eq!(line.hear(THERE).await, [&id[..], &[1]].concat());
  let pings = tokio::spawn(async move { hears_nothing.pings_until_it_is_cut_off(Duration::from_secs(90)).await });
  let is_out = async {
    loop {
      line.say(PASS, &[&id, &vec![0; 60_000]]).await;
      if let Ok(Some(Ok(Message::Binary(heard)))) = timeout(Duration::from_millis(5), line.0.next()).await {
        assert_eq!(heard[..], message(THERE, &[&id, &[0]]));
        break;
      }
    }
  };
  timeout(Duration::from_secs(60), is_out)
    .await
    .expect("it is still there");
  pings.await.unwrap();
}

#[tokio::test]
async fn only_so_many_new_devices_come_in_an_hour() {
  let place = place().await;
  let (_, relay) = first(&place).await;
  for _ in 1..10 {
    another(&place);
  }
  assert!(place.relay.let_in(None, &Keys::new().unwrap().public()).is_err());
  assert_eq!(List::load(place.folder.path()).unwrap().len(), 10);

  place.relay.starts_over().unwrap();
  let known_again = first(&place).await;
  known(&place, &known_again.0, &relay).await;
}

#[tokio::test]
async fn whoever_has_the_server_gets_it_back_from_a_device_that_keeps_all_out() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let mut line = known(&place, &keys, &relay).await;
  line.say(OFFER, &[&[1]]).await;
  line.say(PASS, &[&[7; 16], b"it has heard of the offer"]).await;
  line.hear(THERE).await;
  assert_eq!(place.relay.new_first_code(), None);
  place.relay.starts_over().unwrap();
  assert_eq!(line.any().await.unwrap()[0], NO);
  assert_eq!(line.any().await, None);
  let helper = Keys::new().unwrap().public();
  assert!(place.relay.let_in(Some(&keys.public().id()), &helper).is_err());
  first(&place).await;
  let kept = List::load(place.folder.path()).unwrap();
  assert!(kept.len() == 1 && kept.get(&keys.public().id()).is_none());
}

#[test]
fn a_list_takes_nobody_back_who_was_removed() {
  let folder = tempfile::tempdir().unwrap();
  let mut list = List::load(folder.path()).unwrap();
  let (one, other) = (Keys::new().unwrap().public(), Keys::new().unwrap().public());
  list.add(&one).unwrap();
  list.add(&other).unwrap();
  list.remove(&one.id()).unwrap();
  for mut list in [list, List::load(folder.path()).unwrap()] {
    assert!(list.add(&one).is_err());
    assert!(list.get(&one.id()).is_none() && list.get(&other.id()).is_some());
  }
}

#[tokio::test]
async fn a_newer_connection_of_a_device_ends_the_older_one() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let mut old = known(&place, &keys, &relay).await;
  let _new = known(&place, &keys, &relay).await;
  while old.any().await.is_some() {}
}

#[tokio::test]
async fn a_stranger_is_refused_also_with_the_id_of_a_device() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let stranger = Keys::new().unwrap();
  for id in [stranger.public().id(), keys.public().id()] {
    let mut line = Line::new(&place).await;
    let mut opening = Opening::again(&stranger, &relay, true).unwrap();
    line.say(KNOWN, &[&id, &opening.says().unwrap()]).await;
    assert_eq!(line.any().await.unwrap()[0], NO);
    assert_eq!(line.any().await, None);
  }
}

/// Without its proof it would be enough to send again what a device once sent.
#[tokio::test]
async fn what_a_device_once_sent_lets_nobody_in() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let (_line, recorded) = without_proof(&place, &keys, &relay).await;
  let (mut line, right) = without_proof(&place, &keys, &relay).await;
  assert_ne!(recorded, right);
  line.say(KNOWN, &[&recorded]).await;
  assert_eq!(line.any().await.unwrap()[0], NO);
  assert_eq!(line.any().await, None);
}

#[tokio::test]
async fn wrong_codes_of_a_stranger_use_nothing_up() {
  let place = place().await;
  let keys = Keys::new().unwrap();
  let right = code(&place.relay);
  for _ in 0..30 {
    assert!(join(&mut Line::new(&place).await, &keys, "000000").await.is_err());
  }
  assert!(join(&mut Line::new(&place).await, &keys, &right).await.is_ok());
  let error = join(&mut Line::new(&place).await, &keys, &right).await.unwrap_err();
  assert_eq!(error, "no code holds at the moment");
}

#[tokio::test]
async fn a_stranger_does_not_cut_off_the_device_that_waits_for_a_new_one() {
  let place = place().await;
  let (keys, relay) = first(&place).await;
  let mut line = known(&place, &keys, &relay).await;
  line.say(OFFER, &[&[1]]).await;
  line.say(PASS, &[&[7; 16], b"it has heard of the offer"]).await;
  line.hear(THERE).await;
  let mut stranger = Line::new(&place).await;
  stranger.say(JOIN, &[&vec![0; 60_000]]).await;
  assert_eq!(stranger.any().await.unwrap()[0], NO);
  let mut stranger = Line::new(&place).await;
  stranger.say(JOIN, &[b"short"]).await;
  assert_eq!(&line.hear(GUEST_SAYS).await[8..], b"short");
}

#[tokio::test]
async fn a_browser_and_too_long_a_message_are_refused() {
  let place = place().await;
  let mut request = place.address.clone().into_client_request().unwrap();
  request
    .headers_mut()
    .insert("origin", "https://evil.example".parse().unwrap());
  assert!(connect_async(request).await.is_err());

  let mut line = Line::new(&place).await;
  line.say(JOIN, &[&vec![0; 100_000]]).await;
  assert_eq!(line.any().await, None);
}
