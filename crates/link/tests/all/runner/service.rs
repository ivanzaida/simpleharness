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
  Say(String),
  Long(usize),
  LongTogether { size: usize, asks: u32 },
  InTurn(u32),
  Never,
  Panic,
  InLine { number: u32, after: u32 },
  Large(usize),
  Count { to: u32 },
  Watch { from: u32 },
  Much { parts: u32 },
  Hold(bool),
  Stay(bool),
  EndWithWindows,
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
  folder: PathBuf,
  number: Arc<watch::Sender<u32>>,
  counts: Arc<AtomicBool>,
  holds: AtomicBool,
  stays: AtomicBool,
  ends_with_windows: AtomicBool,
  turn: watch::Sender<u32>,
  together: watch::Sender<u32>,
  pub line: tokio::sync::Mutex<Vec<u32>>,
  pub large: AtomicUsize,
  pub told: Arc<watch::Sender<u32>>,
  pub windows: Mutex<Vec<Window<Small<VERSION>>>>,
}

impl<const VERSION: usize> Counter<VERSION> {
  pub fn new(folder: PathBuf, last: u32) -> Arc<Self> {
    Arc::new(Self {
      folder,
      number: Arc::default(),
      counts: Arc::default(),
      holds: AtomicBool::new(false),
      stays: AtomicBool::new(false),
      ends_with_windows: AtomicBool::new(false),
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
        Ask::Stay(stays) => self.stays.store(stays, Ordering::SeqCst),
        Ask::EndWithWindows => self.ends_with_windows.store(true, Ordering::SeqCst),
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

  fn stays_for(&self) -> Option<String> {
    let stays = self.stays.load(Ordering::SeqCst);
    stays.then(|| "something is planned".into())
  }

  fn ends_with_its_windows(&self) -> bool {
    self.ends_with_windows.load(Ordering::SeqCst)
  }
}
