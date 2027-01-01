//! What a window and a runner on two computers say to each other: their bytes, several windows at once over one session.

use std::collections::HashMap;
use std::sync::Arc;

use simpleharness_link::runner::Way;
use simpleharness_sealed::wire::Id;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;

const OPEN: u8 = 0;
const DATA: u8 = 1;
const TOOK: u8 = 2;
const CLOSE: u8 = 3;

const PIECE: usize = 48 * 1024;
/// What may be on its way in each direction: a window that does not read holds up its own runner and nobody else.
const AHEAD: usize = 512 * 1024;
/// Of one other device, for each holds memory here.
const MOST: usize = 32;

/// A stream belongs to the session in which it was opened, and each side can have begun one with the other.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Place {
  pub device: Id,
  pub is_ours: bool,
  number: u32,
}

pub struct Event {
  place: Place,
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

impl Default for Streams {
  fn default() -> Self {
    let (events, happened) = mpsc::channel(16);
    Self {
      all: HashMap::new(),
      events,
      happened,
      next: 0,
    }
  }
}

impl Streams {
  /// Can be dropped and called again.
  pub async fn next(&mut self) -> Event {
    match self.happened.recv().await {
      Some(event) => event,
      None => std::future::pending().await,
    }
  }

  pub fn is_empty(&self) -> bool {
    self.all.is_empty()
  }

  /// For a window that has come here. Gives what the other computer has to be told first.
  pub fn begins(&mut self, device: Id, way: Way) -> Vec<u8> {
    self.next += 1;
    let place = Place {
      device,
      is_ours: true,
      number: self.next,
    };
    self.add(place, async { way });
    frame(place, OPEN, &[])
  }

  fn add(&mut self, place: Place, way: impl Future<Output = Way> + Send + 'static) {
    let (writes, mut to_write) = mpsc::unbounded_channel::<Vec<u8>>();
    let may_read = Arc::new(Semaphore::new(AHEAD));
    let (events, room) = (self.events.clone(), may_read.clone());
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
      let say = async |what| events.send(Event { place, what }).await.is_ok();
      let Way {
        mut incoming,
        mut outgoing,
      } = way.await;
      let reads = async {
        let mut piece = vec![0; PIECE];
        while let Ok(length @ 1..) = incoming.read(&mut piece).await {
          let Ok(taken) = room.acquire_many(length as u32).await else {
            break;
          };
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

  /// `opens` leads to the runner here. It is `None` for a session that we have begun: in that one we are given a runner.
  pub fn hears<F>(
    &mut self,
    device: Id,
    is_ours: bool,
    frame: &[u8],
    opens: Option<impl FnOnce() -> F>,
  ) -> Result<(), &'static str>
  where
    F: Future<Output = Way> + Send + 'static,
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
        return Err("a stream that is open already");
      }
      let opens = opens.ok_or("a stream where nobody may open one")?;
      let theirs = self.all.keys().filter(|open| open.device == device && !open.is_ours);
      if theirs.count() >= MOST {
        return Err("too many streams");
      }
      self.add(place, opens());
      return Ok(());
    }
    // It may have been closed here in the same moment.
    let Some(stream) = self.all.get_mut(&place) else {
      return Ok(());
    };
    match *kind {
      DATA => {
        stream.not_taken += rest.len();
        if stream.not_taken > AHEAD {
          return Err("more than was allowed");
        }
        if let Some(writes) = &stream.writes {
          let _ = writes.send(rest.to_vec());
        }
      }
      TOOK => {
        let length = u32::from_be_bytes(rest.try_into().map_err(|_| "no number")?) as usize;
        if stream.may_read.available_permits() + length > AHEAD {
          return Err("more was taken than was sent");
        }
        stream.may_read.add_permits(length);
      }
      CLOSE => stream.writes = None,
      _ => return Err("something unknown of a stream"),
    }
    Ok(())
  }

  pub fn forget(&mut self, device: Id, is_ours: bool) {
    self
      .all
      .retain(|place, _| place.device != device || place.is_ours != is_ours);
  }

  /// Those in which others work with the runner here. Gives what they have to be told.
  pub fn end_theirs(&mut self) -> Vec<(Place, Vec<u8>)> {
    let theirs = self.all.extract_if(|place, _| !place.is_ours);
    theirs.map(|(place, _)| (place, frame(place, CLOSE, &[]))).collect()
  }
}

fn frame(place: Place, kind: u8, rest: &[u8]) -> Vec<u8> {
  [&place.number.to_be_bytes()[..], &[kind], rest].concat()
}

#[cfg(test)]
mod tests {
  use std::future::Ready;
  use std::time::Duration;

  use tokio::io::{DuplexStream, duplex};
  use tokio::time::timeout;

  use super::*;
  use crate::remote::way;

  const DEVICE: Id = [1; 16];
  const NOBODY: Option<fn() -> Ready<Way>> = None;

  /// Both computers, with nothing between them.
  async fn carries(mut near: Streams, mut far: Streams, first: Vec<u8>, runner: DuplexStream) {
    let opens = || async move { way(runner) };
    far.hears(DEVICE, false, &first, Some(opens)).unwrap();
    loop {
      tokio::select! {
        event = near.next() => if let Some((_, frame)) = near.tells(event) {
          far.hears(DEVICE, false, &frame, NOBODY).unwrap();
        },
        event = far.next() => if let Some((_, frame)) = far.tells(event) {
          near.hears(DEVICE, true, &frame, NOBODY).unwrap();
        },
      }
    }
  }

  #[tokio::test]
  async fn bytes_of_any_length_arrive_in_both_directions_and_the_end_as_well() {
    let ((mut window, here), (there, mut runner)) = (duplex(1000), duplex(1000));
    let (mut near, far) = (Streams::default(), Streams::default());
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
    let reads = timeout(Duration::from_secs(60), window.read_to_end(&mut said)).await;
    reads.unwrap().unwrap();
    assert_eq!(said, b"all of it");
    answers.await.unwrap();
  }

  #[tokio::test]
  async fn window_that_does_not_read_holds_up_only_its_own_runner() {
    let (_window, here) = duplex(1000);
    let (there, mut runner) = duplex(1000);
    let (mut near, far) = (Streams::default(), Streams::default());
    let first = near.begins(DEVICE, way(here));
    tokio::spawn(carries(near, far, first, there));
    let mut sent = 0;
    while timeout(Duration::from_millis(300), runner.write_all(&[7; 1000]))
      .await
      .is_ok()
    {
      sent += 1000;
    }
    assert!((AHEAD..AHEAD + 200_000).contains(&sent), "{sent}");
  }

  #[tokio::test]
  async fn nobody_opens_a_runner_where_none_is_given_or_sends_without_end() {
    let mut streams = Streams::default();
    let open = [0, 0, 0, 1, OPEN];
    assert!(streams.hears(DEVICE, true, &open, NOBODY).is_err());
    let (_kept, end) = duplex(10);
    streams
      .hears(DEVICE, false, &open, Some(|| async { way(end) }))
      .unwrap();
    let data = [&[0, 0, 0, 1, DATA][..], &[0; 300_000]].concat();
    streams.hears(DEVICE, false, &data, NOBODY).unwrap();
    assert!(streams.hears(DEVICE, false, &data, NOBODY).is_err());
  }

  #[tokio::test]
  async fn device_opens_only_so_many_streams() {
    let mut streams = Streams::default();
    let mut open = |number: u32| {
      let frame = [&number.to_be_bytes()[..], &[OPEN]].concat();
      streams.hears(DEVICE, false, &frame, Some(|| async { way(duplex(10).0) }))
    };
    for number in 0..MOST as u32 {
      open(number).unwrap();
    }
    assert!(open(MOST as u32).is_err());
  }
}
