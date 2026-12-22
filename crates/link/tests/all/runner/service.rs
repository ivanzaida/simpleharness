//! A small runner: it counts, holds, and says what it is told.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use simpleharness_link::runner::Talk;
use simpleharness_link::serve::{Service, Window};
use tokio::sync::watch;
use tokio::task::consume_budget;
use tokio::time::interval;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
  /// The same back.
  Say(String),
  /// So many bytes back.
  Long(usize),
  /// The same, but no reply is ready before this many of them were asked. Then all are.
  LongTogether {
    size: usize,
    asks: u32,
  },
  /// Answered once those with a higher number are.
  InTurn(u32),
  /// Waits for as long as the window is there.
  Never,
  Panic,
  /// Puts its number behind those that are there, once it gets in. Before it waits for that it does so many things in one
  /// go.
  InLine {
    number: u32,
    after: u32,
  },
  /// So many bytes back, as one of those that can be large.
  Large(usize),
  /// Counts to this number, slowly.
  Count {
    to: u32,
  },
  /// Every number from this one on, as news.
  Watch {
    from: u32,
  },
  /// So many parts of a megabyte, as news, at the window's pace. It is answered at once.
  Much {
    parts: u32,
  },
  /// Works from now on, until it is told to stop.
  Hold(bool),
  About,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
  Done,
  Said(String),
  About { process: u32, has_console_window: bool },
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
  Number(u32),
  Part(u32, String),
}

pub struct Small<const VERSION: usize>;

impl<const VERSION: usize> Talk for Small<VERSION> {
  // The second is the higher one only if they are compared as numbers.
  const VERSION: &'static str = ["1.9.0", "1.10.0"][VERSION];
  type Ask = Ask;
  type Reply = Reply;
  type News = News;
}

pub const MEGABYTE: usize = 1024 * 1024;

pub struct Counter<const VERSION: usize> {
  /// Where it says how far it has counted when it is done.
  folder: PathBuf,
  number: Arc<watch::Sender<u32>>,
  counts: Arc<AtomicBool>,
  holds: AtomicBool,
  turn: watch::Sender<u32>,
  together: watch::Sender<u32>,
  /// What has come in here, in the order in which it did.
  pub line: tokio::sync::Mutex<Vec<u32>>,
  /// How many large ones have begun.
  pub large: AtomicUsize,
  /// How many parts it has told.
  pub told: Arc<watch::Sender<u32>>,
  /// The window of every ask that has begun.
  pub windows: Mutex<Vec<Window<Small<VERSION>>>>,
}

impl<const VERSION: usize> Counter<VERSION> {
  /// The first `InTurn` that is answered has the number `last`.
  pub fn new(folder: PathBuf, last: u32) -> Arc<Self> {
    Arc::new(Self {
      folder,
      number: Arc::default(),
      counts: Arc::default(),
      holds: AtomicBool::new(false),
      turn: watch::Sender::new(last),
      together: watch::Sender::default(),
      line: tokio::sync::Mutex::default(),
      large: AtomicUsize::new(0),
      told: Arc::default(),
      windows: Mutex::default(),
    })
  }

  fn count(&self, to: u32) {
    self.counts.store(true, Ordering::SeqCst);
    let (number, counts) = (self.number.clone(), self.counts.clone());
    let file = self.folder.join("counted");
    tokio::spawn(async move {
      let mut pace = interval(Duration::from_millis(2));
      for next in 1..=to {
        pace.tick().await;
        number.send_replace(next);
      }
      std::fs::write(file, to.to_string()).unwrap();
      counts.store(false, Ordering::SeqCst);
    });
  }

  fn tell(&self, window: &Window<Small<VERSION>>, parts: u32) {
    let (window, told) = (window.clone(), self.told.clone());
    tokio::spawn(async move {
      for part in 0..parts {
        let part = News::Part(part, "x".repeat(MEGABYTE));
        if window.tell_at_its_pace(&part).await.is_err() {
          return;
        }
        told.send_modify(|told| *told += 1);
      }
    });
  }

  fn watch(&self, window: &Window<Small<VERSION>>, from: u32) {
    let (window, mut number) = (window.clone(), self.number.subscribe());
    tokio::spawn(async move {
      let mut next = from;
      loop {
        let reached = *number.borrow_and_update();
        for number in next..=reached {
          if window.tell(&News::Number(number)).is_err() {
            return;
          }
        }
        next = next.max(reached + 1);
        tokio::select! {
          Ok(()) = number.changed() => {}
          () = window.gone() => return,
        }
      }
    });
  }
}

impl<const VERSION: usize> Service for Counter<VERSION> {
  type Talk = Small<VERSION>;

  fn answer<'a>(&'a self, window: &'a Window<Self::Talk>, ask: Ask) -> BoxFuture<'a, Reply> {
    Box::pin(async move {
      self.windows.lock().unwrap().push(window.clone());
      match ask {
        Ask::Say(text) => return Reply::Said(text),
        Ask::Long(size) => return Reply::Said("x".repeat(size)),
        Ask::LongTogether { size, asks } => {
          self.together.send_modify(|together| *together += 1);
          let mut together = self.together.subscribe();
          together.wait_for(|together| *together >= asks).await.unwrap();
          return Reply::Said("x".repeat(size));
        }
        Ask::InTurn(number) => {
          self.turn.subscribe().wait_for(|turn| *turn == number).await.unwrap();
          self.turn.send_modify(|turn| *turn = turn.wrapping_sub(1));
        }
        Ask::Never => window.gone().await,
        Ask::Panic => panic!("on purpose"),
        Ask::InLine { number, after } => {
          for _ in 0..after {
            consume_budget().await;
          }
          self.line.lock().await.push(number);
        }
        Ask::Large(size) => {
          self.large.fetch_add(1, Ordering::SeqCst);
          return Reply::Said("x".repeat(size));
        }
        Ask::Count { to } => self.count(to),
        Ask::Watch { from } => self.watch(window, from),
        Ask::Much { parts } => self.tell(window, parts),
        Ask::Hold(holds) => self.holds.store(holds, Ordering::SeqCst),
        Ask::About => {
          return Reply::About {
            process: std::process::id(),
            has_console_window: super::stage::has_console_window(),
          };
        }
      }
      Reply::Done
    })
  }

  fn is_large(ask: &Ask) -> bool {
    matches!(ask, Ask::Large(_))
  }

  fn works(&self) -> bool {
    self.counts.load(Ordering::SeqCst) || self.holds.load(Ordering::SeqCst)
  }
}
