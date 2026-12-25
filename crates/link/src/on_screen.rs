//! What the runner tells `simpleharness.exe --on-screen` on its input and hears from its output, a line of JSON each. The two
//! can be of different versions: a line that one of them does not know is passed over, and what comes to a message later needs
//! a default. It ends when its input closes.
//!
//! Neither what somebody has typed nor the title of a window has a place here. The name of the chat is all that comes from the
//! person, for the pointer over the sign shows it.

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::chat::ChatId;
use crate::settings::Theme;

pub const ARGUMENT: &str = "--on-screen";
/// The property that each of its windows has, for whoever must not take one for a window of the person.
pub const MARK: &str = "simpleharness.on-screen";
/// Whoever has not said it for three times as long hangs.
pub const ALIVE_EVERY: Duration = Duration::from_secs(1);

const SHORTEST_GLIDE: f32 = 100.0;
pub const LONGEST_GLIDE: Duration = Duration::from_millis(250);
const MILLIS_PER_PIXEL: f32 = 0.2;

/// The runner gives one to each agent that uses the screen, also to a helper, and gets it back with [`Said::Stop`].
pub type Who = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
  Theme(Theme),
  /// Before all else of an agent. Of one that is at work it changes the names and nothing else.
  Begins(AtWork),
  Does {
    who: Who,
    act: Act,
  },
  /// Until it does something again.
  WaitsForTheMouse {
    who: Who,
    has: String,
  },
  /// `None` once it has its answer.
  Asks {
    who: Who,
    what: Option<Asks>,
  },
  /// The sign says so for a moment, and the rest goes at once.
  Stopped {
    who: Who,
  },
  Ends {
    who: Who,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtWork {
  pub who: Who,
  pub agent: String,
  /// For a helper it is the one that it works for.
  pub chat: ChatId,
  pub chat_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asks {
  Yes,
  Question,
  Plan,
}

/// The hands tell each before it happens, but for a press, which they tell with the press itself. A window is told by the
/// number of its handle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
  Starts {
    app: String,
  },
  Uses {
    window: i64,
    app: String,
  },
  /// Again if the aim finds another place.
  Goes {
    window: i64,
    to: Point,
  },
  /// Each press of an agent has a number that none of its others has, and a double click is two.
  Presses {
    window: i64,
    at: Point,
    number: u64,
  },
  /// `at` is `None` where only the app knows what has the keyboard.
  Types {
    window: i64,
    at: Option<Point>,
  },
  Scrolls {
    window: i64,
    at: Option<Point>,
  },
  /// A drag by messages is told whole. One with the mouse is told step by step, each a way of one point that lasts nothing.
  Drags {
    window: i64,
    way: Vec<Point>,
    lasts: Duration,
  },
  /// It types, scrolls and drags no more, or the program that it wanted to start has not come.
  Rests,
  HasTheMouse(bool),
  WaitsForThePerson(bool),
}

/// In the pixels that the monitors really have. Left of the first one and above it they are below zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
  pub x: i32,
  pub y: i32,
}

impl Point {
  pub fn exact(self) -> (f32, f32) {
    (self.x as f32, self.y as f32)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
  /// No program is used before this.
  Ready,
  Alive,
  Stop {
    who: Who,
  },
}

impl Order {
  /// `None` for a line that is not known here, or of which the runner could not write the end.
  pub fn read(line: &[u8]) -> Option<Self> {
    read(line)
  }

  pub fn line(&self) -> String {
    line(self)
  }
}

impl Said {
  pub fn read(line: &[u8]) -> Option<Self> {
    read(line)
  }

  pub fn line(&self) -> String {
    line(self)
  }
}

fn read<T: DeserializeOwned>(line: &[u8]) -> Option<T> {
  serde_json::from_slice(line).ok()
}

fn line(said: &impl Serialize) -> String {
  let json = serde_json::to_string(said).expect("all of it can be written as JSON");
  format!("{json}\n")
}

/// How long the agent's cursor is on its way. On the screen both sides ask in real pixels, whatever the scale is, and so agree.
pub fn glide(from: (f32, f32), to: (f32, f32)) -> Duration {
  let far = (to.0 - from.0).hypot(to.1 - from.1);
  if far == 0.0 {
    return Duration::ZERO;
  }
  let millis = SHORTEST_GLIDE + far * MILLIS_PER_PIXEL;
  Duration::from_secs_f32(millis / 1000.0).min(LONGEST_GLIDE)
}
