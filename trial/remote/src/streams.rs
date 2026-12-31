//! What a window and a runner on two computers say to each other: their bytes, several windows at once over one session.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use secret::wire::Id;
use simpleharness_link::runner::Way;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;

use crate::Any;

/// Before the bytes of a stream, where the JSON of a phone has its brace.
pub const STREAM: u8 = 2;

const OPEN: u8 = 0;
const DATA: u8 = 1;
const TOOK: u8 = 2;
const CLOSE: u8 = 3;

const PIECE: usize = 48 * 1024;
/// What may be on its way in each direction: a window that does not read holds up its own runner and nobody else.
const AHEAD: usize = 512 * 1024;

/// A stream belongs to the session in which it was opened, and each side can have begun one with the other.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Place {
  pub device: Id,
  pub is_ours: bool,
  pub number: u32,
}

pub struct Event {
  pub place: Place,
  what: What,
}

enum What {
  Read(Vec<u8>),
  Took(u32),
  Over,
}

struct Stream {
  /// `None` once the other side has closed it. What came before that is still written.
  writes: Option<mpsc::UnboundedSender<Vec<u8>>>,
  may_read: Arc<Semaphore>,
  not_taken: usize,
  _tasks: JoinSet<()>,
}

pub struct Streams {
  all: HashMap<Place, Stream>,
  events: mpsc::Sender<Event>,
  happened: mpsc::Receiver<Event>,
  next: u32,
}

impl Streams {
  pub fn new() -> Self {
    let (events, happened) = mpsc::channel(16);
    Self {
      all: HashMap::new(),
      events,
      happened,
      next: 0,
    }
  }

  /// Can be dropped and called again.
  pub async fn next(&mut self) -> Event {
    match self.happened.recv().await {
      Some(event) => event,
      None => std::future::pending().await,
    }
  }

  pub fn len(&self) -> usize {
    self.all.len()
  }

  /// For a window that has come here. Gives what the other computer has to be told first.
  pub fn begins(&mut self, device: Id, way: Way) -> Vec<u8> {
    self.next += 1;
    let place = Place {
      device,
      is_ours: true,
      number: self.next,
    };
    self.add(place, async { Ok(way) });
    frame(place, OPEN, &[])
  }

  fn add(&mut self, place: Place, way: impl Future<Output = Any<Way>> + Send + 'static) {
    let (writes, mut to_write) = mpsc::unbounded_channel::<Vec<u8>>();
    let may_read = Arc::new(Semaphore::new(AHEAD));
    let (events, room) = (self.events.clone(), may_read.clone());
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
      let say = async |what| events.send(Event { place, what }).await.is_ok();
      let Way { mut incoming, mut outgoing } = match way.await {
        Ok(way) => way,
        Err(error) => {
          println!("the runner is not reached: {error}");
          say(What::Over).await;
          return;
        }
      };
      let reads = async {
        let mut piece = vec![0; PIECE];
        while let Ok(length @ 1..) = incoming.read(&mut piece).await {
          let Ok(taken) = room.acquire_many(length as u32).await else { break };
          taken.forget();
          if !say(What::Read(piece[..length].to_vec())).await {
            break;
          }
        }
      };
      let writes = async {
        while let Some(piece) = to_write.recv().await {
          if outgoing.write_all(&piece).await.is_err() || outgoing.flush().await.is_err() {
            break;
          }
          if !say(What::Took(piece.len() as u32)).await {
            break;
          }
        }
      };
      tokio::select! {
        () = reads => {}
        () = writes => {}
      }
      say(What::Over).await;
    });
    let stream = Stream {
      writes: Some(writes),
      may_read,
      not_taken: 0,
      _tasks: tasks,
    };
    self.all.insert(place, stream);
  }

  /// What the other computer has to be told of this. Nothing if the stream is gone already.
  pub fn tells(&mut self, event: Event) -> Option<(Place, Vec<u8>)> {
    let place = event.place;
    let stream = self.all.get_mut(&place)?;
    if stream.writes.is_none() {
      if matches!(event.what, What::Over) {
        self.all.remove(&place);
      }
      return None;
    }
    let frame = match event.what {
      What::Read(piece) => frame(place, DATA, &piece),
      What::Took(length) => {
        stream.not_taken = stream.not_taken.saturating_sub(length as usize);
        frame(place, TOOK, &length.to_be_bytes())
      }
      What::Over => {
        self.all.remove(&place);
        frame(place, CLOSE, &[])
      }
    };
    Some((place, frame))
  }

  /// `opens` reaches the runner here. It is only there for a session that another computer has begun.
  pub fn hears<F>(&mut self, device: Id, is_ours: bool, frame: &[u8], opens: impl FnOnce() -> Option<F>) -> Any<()>
  where
    F: Future<Output = Any<Way>> + Send + 'static,
  {
    let (number, rest) = frame.split_first_chunk::<4>().ok_or("a stream without a number")?;
    let (kind, rest) = rest.split_first().ok_or("a stream that says nothing")?;
    let place = Place {
      device,
      is_ours,
      number: u32::from_be_bytes(*number),
    };
    if *kind == OPEN {
      if self.all.contains_key(&place) {
        return Err("this stream is open already".into());
      }
      let way = opens().ok_or("no runner is given away here")?;
      self.add(place, way);
      return Ok(());
    }
    // It may have been closed here in the same moment.
    let Some(stream) = self.all.get_mut(&place) else { return Ok(()) };
    match *kind {
      DATA => {
        stream.not_taken += rest.len();
        if stream.not_taken > AHEAD {
          return Err("more came than was allowed".into());
        }
        if let Some(writes) = &stream.writes {
          let _ = writes.send(rest.to_vec());
        }
      }
      TOOK => {
        let length = u32::from_be_bytes(rest.try_into().map_err(|_| "no number")?) as usize;
        if stream.may_read.available_permits() + length > AHEAD {
          return Err("more was taken than was sent".into());
        }
        stream.may_read.add_permits(length);
      }
      CLOSE => stream.writes = None,
      _ => return Err("a stream says something unknown".into()),
    }
    Ok(())
  }

  pub fn forget(&mut self, device: Id, is_ours: bool) {
    self.all.retain(|place, _| place.device != device || place.is_ours != is_ours);
  }
}

fn frame(place: Place, kind: u8, rest: &[u8]) -> Vec<u8> {
  [&[STREAM][..], &place.number.to_be_bytes(), &[kind], rest].concat()
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use tokio::io::{DuplexStream, duplex, split};
  use tokio::time::timeout;

  use super::*;

  const DEVICE: Id = [1; 16];

  fn way(end: DuplexStream) -> Way {
    let (incoming, outgoing) = split(end);
    Way {
      incoming: Box::new(incoming),
      outgoing: Box::new(outgoing),
    }
  }

  /// Both computers, with nothing between them.
  async fn carries(mut near: Streams, mut far: Streams, first: Vec<u8>, runner: DuplexStream) {
    let mut runner = Some(runner);
    let mut opens = || runner.take().map(|runner| async { Ok(way(runner)) });
    far.hears(DEVICE, false, &first[1..], &mut opens).unwrap();
    loop {
      tokio::select! {
        event = near.next() => if let Some((_, frame)) = near.tells(event) {
          far.hears(DEVICE, false, &frame[1..], &mut opens).unwrap();
        },
        event = far.next() => if let Some((_, frame)) = far.tells(event) {
          near.hears(DEVICE, true, &frame[1..], || None::<std::future::Ready<Any<Way>>>).unwrap();
        },
      }
    }
  }

  #[tokio::test]
  async fn bytes_of_any_length_arrive_in_both_directions_and_the_end_as_well() {
    let ((mut window, here), (there, mut runner)) = (duplex(1000), duplex(1000));
    let (mut near, far) = (Streams::new(), Streams::new());
    let first = near.begins(DEVICE, way(here));
    tokio::spawn(carries(near, far, first, there));
    let much: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
    let sent = much.clone();
    let answers = tokio::spawn(async move {
      let mut got = vec![0; sent.len()];
      runner.read_exact(&mut got).await.unwrap();
      assert!(got == sent);
      runner.write_all(b"all of it").await.unwrap();
    });
    window.write_all(&much).await.unwrap();
    let mut said = Vec::new();
    timeout(Duration::from_secs(20), window.read_to_end(&mut said)).await.unwrap().unwrap();
    assert_eq!(said, b"all of it");
    answers.await.unwrap();
  }

  #[tokio::test]
  async fn a_window_that_does_not_read_holds_up_only_its_own_runner() {
    let (_window, here) = duplex(1000);
    let (there, mut runner) = duplex(1000);
    let (mut near, far) = (Streams::new(), Streams::new());
    let first = near.begins(DEVICE, way(here));
    tokio::spawn(carries(near, far, first, there));
    let mut sent = 0;
    while timeout(Duration::from_millis(300), runner.write_all(&[7; 1000])).await.is_ok() {
      sent += 1000;
    }
    assert!((AHEAD..AHEAD + 200_000).contains(&sent), "{sent}");
  }

  #[tokio::test]
  async fn nobody_opens_a_runner_where_none_is_given_away_or_sends_without_end() {
    let none = || None::<std::future::Ready<Any<Way>>>;
    let mut streams = Streams::new();
    let open = [0, 0, 0, 1, OPEN];
    assert!(streams.hears(DEVICE, false, &open, none).is_err());
    let (_kept, end) = duplex(10);
    streams.hears(DEVICE, false, &open, || Some(async { Ok(way(end)) })).unwrap();
    let data = [&[0, 0, 0, 1, DATA][..], &[0; 300_000]].concat();
    streams.hears(DEVICE, false, &data, none).unwrap();
    assert!(streams.hears(DEVICE, false, &data, none).is_err());
  }
}
