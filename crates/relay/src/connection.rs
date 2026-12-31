use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::header::ORIGIN;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use simpleharness_sealed::keys::Public;
use simpleharness_sealed::session::Opening;
use simpleharness_sealed::wire::lets_in::{LetsIn, Then};
use simpleharness_sealed::wire::{
  GUEST_SAYS, Id, JOIN, KNOWN, LET_IN, LONGEST, NO, NOT_IN, OFFER, PASS, REMOVE, THERE, message, split,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{MissedTickBehavior, interval, timeout};

use crate::{Answers, CODE_HOLDS, Guest, Offer, Relay, Sender, Waits};

const QUEUE: usize = 64;
/// Of a stranger. It is passed on with a little before it, and too long a message would end the connection of who gets it.
const LONGEST_OF_A_GUEST: usize = 8 * 1024;
/// What one does not read waits here, the answers to its pings as well.
const NOT_READ: usize = 512 * 1024;
const PING: Duration = Duration::from_secs(25);
const SILENT: Duration = Duration::from_secs(60);
const BEGINS_WITHIN: Duration = Duration::from_secs(15);
const TAKES_WITHIN: Duration = Duration::from_secs(10);

type Ends = Result<(), &'static str>;

pub async fn connect(State(relay): State<Arc<Relay>>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
  // Only a browser says where it comes from, and none of ours is one.
  if headers.contains_key(ORIGIN) {
    return StatusCode::FORBIDDEN.into_response();
  }
  let Ok(place) = relay.room.clone().try_acquire_owned() else {
    return StatusCode::SERVICE_UNAVAILABLE.into_response();
  };
  upgrade
    .max_message_size(LONGEST)
    .max_frame_size(LONGEST)
    .max_write_buffer_size(NOT_READ)
    .on_upgrade(async move |socket| {
      serve(&relay, socket).await;
      drop(place);
    })
}

async fn serve(relay: &Arc<Relay>, socket: WebSocket) {
  let (outgoing, incoming) = socket.split();
  let (to, queue) = mpsc::channel(QUEUE);
  let writes = tokio::spawn(write(outgoing, queue));
  let mut hears = Hears(incoming);
  let ended = match timeout(BEGINS_WITHIN, hears.next()).await {
    Ok(Some(first)) => match first.split_first() {
      Some((&KNOWN, rest)) => match proves(relay, &mut hears, &to, rest).await {
        Ok(Some(id)) => {
          stays(relay, &mut hears, to, id, writes).await;
          return;
        }
        ended => ended.map(drop),
      },
      Some((&JOIN, rest)) => joins(relay, &mut hears, &to, rest).await,
      _ => Err("this is not one of ours"),
    },
    _ => Ok(()),
  };
  if let Err(why) = ended {
    let _ = to.try_send(message(NO, &[why.as_bytes()]));
  }
  drop(to);
  let _ = timeout(TAKES_WITHIN, writes).await;
}

struct Hears(SplitStream<WebSocket>);

impl Hears {
  /// `None` once the other side is gone, or has not even answered a ping.
  async fn next(&mut self) -> Option<Vec<u8>> {
    loop {
      match timeout(SILENT, self.0.next()).await.ok()??.ok()? {
        Message::Binary(bytes) => return Some(bytes.into()),
        Message::Ping(_) | Message::Pong(_) => {}
        Message::Text(_) | Message::Close(_) => return None,
      }
    }
  }
}

async fn write(mut outgoing: SplitSink<WebSocket, Message>, mut queue: mpsc::Receiver<Vec<u8>>) {
  let mut pings = interval(PING);
  pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
  loop {
    let next = tokio::select! {
      next = queue.recv() => match next {
        Some(bytes) => Message::Binary(bytes.into()),
        None => break,
      },
      _ = pings.tick() => Message::Ping(Vec::new().into()),
    };
    if !matches!(timeout(TAKES_WITHIN, outgoing.send(next)).await, Ok(Ok(()))) {
      return;
    }
  }
  let _ = timeout(TAKES_WITHIN, outgoing.close()).await;
}

async fn proves(relay: &Relay, hears: &mut Hears, to: &Sender, first: &[u8]) -> Result<Option<Id>, &'static str> {
  let (id, first) = split::<16>(first).ok_or(NOT_IN)?;
  let device = relay.state().list.get(&id).cloned().ok_or(NOT_IN)?;
  let mut opening = Opening::again(&relay.keys, &device, false).map_err(|_| NOT_IN)?;
  opening.hears(first).map_err(|_| NOT_IN)?;
  let answer = opening.says().map_err(|_| NOT_IN)?;
  let mut session = opening.done().map_err(|_| NOT_IN)?;
  say(to, message(KNOWN, &[&answer])).await;

  let Ok(Some(proof)) = timeout(BEGINS_WITHIN, hears.next()).await else {
    return Ok(None);
  };
  let proof = proof.strip_prefix(&[KNOWN]).ok_or(NOT_IN)?;
  if session.open(proof).map_err(|_| NOT_IN)?.as_deref() != Some(b"here") {
    return Err(NOT_IN);
  }
  for piece in session.seal(b"welcome").map_err(|_| NOT_IN)? {
    say(to, message(KNOWN, &[&piece])).await;
  }
  Ok(Some(id))
}

/// Only the list keeps our sender, so that the writing ends with a removal or a newer connection. This one then ends as well,
/// whatever the device still says, or it would keep its place.
async fn stays(relay: &Arc<Relay>, hears: &mut Hears, to: Sender, id: Id, mut writes: JoinHandle<()>) {
  let Some((number, others)) = relay.comes(id, to.clone()) else {
    let _ = to.try_send(message(NO, &[NOT_IN.as_bytes()]));
    drop(to);
    let _ = timeout(TAKES_WITHIN, writes).await;
    return;
  };
  for other in others {
    say(&to, message(THERE, &[&other, &[1]])).await;
  }
  let replaced = to.downgrade();
  drop(to);
  loop {
    let heard = tokio::select! {
      heard = hears.next() => heard,
      _ = &mut writes => break,
    };
    let (Some(heard), Some(to)) = (heard, replaced.upgrade()) else {
      break;
    };
    if relay.state().here.get(&id).is_none_or(|here| here.number != number) {
      break;
    }
    of_a_device(relay, id, &to, &heard).await;
  }
  relay.goes(id, number);
  if !writes.is_finished() {
    let _ = timeout(TAKES_WITHIN, &mut writes).await;
  }
}

async fn of_a_device(relay: &Arc<Relay>, id: Id, to: &Sender, heard: &[u8]) {
  let Some((kind, rest)) = heard.split_first() else {
    return;
  };
  match *kind {
    PASS => {
      let Some((other, rest)) = split::<16>(rest) else { return };
      let there = relay
        .state()
        .here
        .get(&other)
        .map(|there| (there.number, there.to.clone()));
      match there {
        // One that takes nothing would hold up each message to it, and with them what comes behind, such as its removal.
        Some((number, there)) => {
          if !say(&there, message(PASS, &[&id, rest])).await {
            relay.goes(other, number);
          }
        }
        None => {
          say(to, message(THERE, &[&other, &[0]])).await;
        }
      }
    }
    OFFER => {
      relay.state().offer = (!rest.is_empty()).then(|| Offer {
        by: id,
        until: Instant::now() + CODE_HOLDS,
      });
    }
    GUEST_SAYS => {
      let Some((guest, rest)) = split::<8>(rest) else { return };
      if let Some(there) = guest_of(relay, &guest, &id) {
        say(&there, message(JOIN, &[rest])).await;
      }
    }
    LET_IN => {
      let Some((guest, rest)) = split::<8>(rest) else { return };
      let Ok(new) = Public::from_bytes(rest) else { return };
      let mut is_first = |waits: &mut Waits| waits.answers == id && !std::mem::replace(&mut waits.is_let_in, true);
      let is_first = relay.state().guests.get_mut(&guest).is_some_and(&mut is_first);
      if is_first && relay.let_in(&new).is_ok() {
        say(to, message(LET_IN, &[&guest])).await;
      }
    }
    REMOVE => {
      let Some((gone, farewell)) = split::<16>(rest) else {
        return;
      };
      if relay.remove(&gone, &id, farewell).is_ok() && gone != id {
        say(to, message(REMOVE, &[&gone])).await;
      }
    }
    _ => {}
  }
}

fn guest_of(relay: &Relay, guest: &Guest, id: &Id) -> Option<Sender> {
  let state = relay.state();
  let waits = state.guests.get(guest).filter(|waits| waits.answers == *id)?;
  Some(waits.to.clone())
}

async fn joins(relay: &Arc<Relay>, hears: &mut Hears, to: &Sender, first: &[u8]) -> Ends {
  const NO_CODE: &str = "no code holds at the moment";
  if first.len() > LONGEST_OF_A_GUEST {
    return Err("this is too long");
  }
  match relay.who_answers().ok_or(NO_CODE)? {
    Answers::Us(code) => answers(relay, hears, to, &code, first).await,
    Answers::Device(answers, there) => {
      let mut guest = Guest::default();
      getrandom::fill(&mut guest).map_err(|_| NO_CODE)?;
      relay.state().guests.insert(
        guest,
        Waits {
          to: to.clone(),
          answers,
          is_let_in: false,
        },
      );
      say(&there, message(GUEST_SAYS, &[&guest, first])).await;
      // A new device has three messages to say.
      for _ in 0..4 {
        let Ok(Some(heard)) = timeout(BEGINS_WITHIN, hears.next()).await else {
          break;
        };
        let Some(rest) = heard.strip_prefix(&[JOIN]) else { break };
        if rest.len() > LONGEST_OF_A_GUEST {
          break;
        }
        say(&there, message(GUEST_SAYS, &[&guest, rest])).await;
      }
      relay.state().guests.remove(&guest);
      Ok(())
    }
  }
}

/// While nobody is in the list the relay itself knows the code: whoever reads its log runs it.
async fn answers(relay: &Relay, hears: &mut Hears, to: &Sender, code: &str, first: &[u8]) -> Ends {
  const WRONG: &str = "this code is wrong";
  let mut lets_in = LetsIn::Waits;
  let mut heard = first.to_vec();
  loop {
    match lets_in.hears(code, &relay.keys, &heard) {
      Ok(Then::Say(says)) => drop(say(to, message(JOIN, &[&says])).await),
      Ok(Then::In { last, mut session, new }) => {
        relay
          .let_in(&new)
          .map_err(|_| "the relay takes no new device now, and its log says why")?;
        say(to, message(JOIN, &[&last])).await;
        let ours = serde_json::json!({ "relay": STANDARD.encode(relay.keys.public().to_bytes()) });
        for piece in session.seal(ours.to_string().as_bytes()).map_err(|_| WRONG)? {
          say(to, message(JOIN, &[&piece])).await;
        }
        return Ok(());
      }
      Err(_) => return Err(WRONG),
    }
    match timeout(BEGINS_WITHIN, hears.next()).await {
      Ok(Some(next)) => heard = next.strip_prefix(&[JOIN]).ok_or(WRONG)?.to_vec(),
      _ => return Ok(()),
    }
  }
}

/// `false` if it takes nothing any more. It loses this message, and its session with it.
async fn say(to: &Sender, message: Vec<u8>) -> bool {
  to.send_timeout(message, TAKES_WITHIN).await.is_ok()
}
