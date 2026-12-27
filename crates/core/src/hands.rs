//! Who asks an app that hangs waits for it, sometimes for good, and only the end of the program that asks helps. So all of
//! this runs in one of its own, `simpleharness-hands`.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::rc::Rc;

use serde::{Deserialize, Serialize};
use simpleharness_link::on_screen;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::IUIAutomationElement;

use self::look::Tree;
use crate::question::Who;
use crate::tools::Image;

pub mod act;
mod call;
pub mod look;
mod messages;
pub(crate) mod patience;
pub mod script;
mod serve;
mod stop;
pub(crate) mod timing;
mod window;

pub use call::{Allowed, Call};
pub use messages::{Did, End, News, Order, Refused, Run, Wish, Work};
pub use serve::{Play, serve, serve_with};
pub use stop::{Stop, Why};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
  #[error("{0}")]
  Refused(String),
  #[error("{why}")]
  Denied { why: String, decision: u32 },
  #[error("The window is closed.")]
  Closed,
  #[error("The window has changed in that place since you looked at it. Look again.")]
  Changed,
  /// A click still goes to what is meant, and the mouse over it can have done this: that place has other colours, or more stands
  /// near a control than it had.
  #[error("{0}")]
  LooksDifferent(String),
  /// Something else stands near the control, or it is gone. Says which number it has now if there is room for what stands there.
  #[error("{0}")]
  Renumbered(String),
  #[error("{app} does not answer. Wait and look again, or tell the user that it hangs.")]
  Hangs { app: String },
  /// A script that catches it ends all the same.
  #[error("{0}")]
  Stopped(Why),
}

impl Trouble {
  fn refusal(&self) -> Option<u32> {
    match self {
      Self::Denied { decision, .. } => Some(*decision),
      _ => None,
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct App {
  /// From Windows' own list of apps, else from the version information of the file, else the file's name. Whatever
  /// decides goes by the others.
  pub name: String,
  pub program: Program,
  /// Only of a signature that Windows has found to be valid.
  pub signer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
  File(String),
  AppId(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Handle(pub isize);

impl From<HWND> for Handle {
  fn from(window: HWND) -> Self {
    Self(window.0 as isize)
  }
}

impl From<Handle> for HWND {
  fn from(handle: Handle) -> Self {
    Self(handle.0 as _)
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
  pub x: i32,
  pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
  pub x: i32,
  pub y: i32,
  pub width: i32,
  pub height: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
  pub handle: Handle,
  pub app: App,
  pub title: String,
  /// On the screen, in the pixels that it really has. Left of the first monitor and above it they are below zero.
  pub place: Area,
  /// 1.5 at 150 %.
  pub scale: f32,
  pub minimized: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
  /// Of this control with what stands near it, for the agent that has looked: see [`look::cards`]. 0 for what has the focus.
  pub number: u32,
  pub kind: String,
  pub name: String,
  /// Never that of a field for a password.
  pub value: Option<String>,
  /// In the pixels of the screen, from the corner of the window.
  pub place: Area,
  pub offers: Vec<Offer>,
  pub is_password: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
  Press,
  Tick,
  Open,
  Choose,
  Set,
  Scroll,
}

/// Only the [`Look`] that gave it knows what the whole window was like then, however little of it was looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mark(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
  pub window: Window,
  pub mark: Mark,
  pub tree: Rc<Tree>,
  pub text: String,
  /// Those in sight, and long values are cut. What is in none of them can be in the window all the same, however much the
  /// app [tells](Self::tells): only [`Self::sought`] goes by all of it.
  pub controls: Vec<Control>,
  pub tells: Tells,
  /// Only if it was wanted. If there is none all the same, the text says why.
  pub picture: Option<Picture>,
  pub sought: Option<Stands>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
  InSight,
  /// Also behind the end of what is kept of a long value.
  OutOfSight,
  /// Some apps make the rows of a long list only when they come into sight, and nobody can know of those.
  Nowhere,
  NotKnown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tells {
  All,
  /// It has too many controls, or tells of them too slowly.
  Part,
  /// It draws all of it itself.
  Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
  pub image: Image,
  pub width: u32,
  pub height: u32,
}

/// A picture keeps within both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Largest {
  pub side: u32,
  pub pixels: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
  pub picture: Option<Largest>,
  pub inside: Option<u32>,
  /// In any case of its letters, and in the whole window, whatever is looked inside.
  pub sought: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Since {
  pub mark: Mark,
  pub tree: Rc<Tree>,
  /// In its pixels, whatever its controls say.
  pub looks_different: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
  Control(u32),
  /// In the pixels of the picture that came with this mark.
  Point {
    at: Point,
    seen: Mark,
  },
  /// Whatever has it in the window, also while the window is not the front one.
  Focus,
}

#[derive(Clone, Debug)]
pub struct Aim {
  /// `None` where the app tells Windows nothing of its controls.
  pub element: Option<IUIAutomationElement>,
  pub control: Option<Control>,
  /// The same for the same control, whatever stands in it or near it by now.
  pub which: Option<u32>,
  /// Not always the one that was looked at: a menu or a list that has dropped down is a window of its own.
  pub handle: Handle,
  /// On the screen, as in [`Window::place`]. The middle of a control.
  pub point: Point,
  /// `false` if the mouse does not get to it there: it is scrolled away, or something lies over it. What the control itself
  /// offers can be used all the same.
  pub is_in_sight: bool,
  /// Something inside the control that is not on its card, in the words of a look. The wheel gets to the control all the same.
  pub gets_its_click: Option<String>,
}

/// It lives as long as the program, and so do the numbers that it gives. Nobody can end its wait for an app from outside, so
/// each has to have a limit, and to end with the call that it [works for](Self::works_for).
pub trait Look {
  /// Until it is told of the next call. Each agent has numbers of its own. Whoever sees no pictures is told nothing of them,
  /// nor of points.
  fn works_for(&mut self, who: &Who, stop: &Stop, sees: bool);

  /// Before it gives any number. An agent can still have those of a program that has ended.
  fn go_on_after(&mut self, last: u32);

  /// In place of those that were held before. Each of the others is lost once enough newer ones have come, and a wait makes
  /// hundreds of them. One that is lost is [`Trouble::Changed`].
  fn hold(&mut self, marks: HashSet<Mark>);

  fn apps(&mut self) -> Result<Vec<App>, Trouble>;

  /// Running or not. If the name fits several, the refusal names them.
  fn app(&mut self, name: &str) -> Result<App, Trouble>;

  /// The front one first. Dialogs and menus are among them.
  fn windows(&mut self, app: &Allowed) -> Result<Vec<Window>, Trouble>;

  fn window(&mut self, app: &Allowed, handle: Handle) -> Result<Option<Window>, Trouble> {
    Ok(self.windows(app)?.into_iter().find(|window| window.handle == handle))
  }

  /// Asked before every key, so it has to be quick. `window` can be any on the screen, also one inside another.
  fn is_of(&mut self, app: &App, window: Handle) -> Result<bool, Trouble>;

  fn look(&mut self, window: &Window, wanted: &Wanted) -> Result<Seen, Trouble>;

  /// Asked before anything else is done with a number, for whatever is read gives numbers that nobody was told of.
  fn knows(&self, window: &Window, number: u32) -> Result<(), Trouble>;

  fn since(&mut self, window: &Window, seen: Option<Mark>) -> Result<Since, Trouble>;

  /// The window as it is now, without showing it to anybody.
  fn mark(&mut self, window: &Window) -> Result<Mark, Trouble>;

  /// Anywhere in it, in its controls or only in its pixels.
  fn has_changed(&mut self, window: &Window, since: Mark) -> Result<bool, Trouble>;

  /// The same since it was last asked this, several times a second, and of no use the first time. It makes no mark.
  fn has_moved(&mut self, window: &Window) -> Result<bool, Trouble>;

  fn watch_until(
    &mut self,
    window: &Window,
    before: Option<Mark>,
    rested: &mut dyn FnMut(bool, bool) -> Result<bool, Trouble>,
  ) -> Result<bool, Trouble> {
    while !rested(self.has_moved(window)?, false)? {}
    before.map_or(Ok(false), |mark| self.has_changed(window, mark))
  }

  /// Before an action that writes. Gives the [`Aim::which`] of the field, for [what comes after it](Self::has_written).
  fn will_write(&mut self, window: &Window, target: Target) -> Result<Option<u32>, Trouble>;

  /// If just that stands there now, the numbers near it stay.
  fn has_written(&mut self, window: &Window, field: u32, text: &str, replaces_all: bool) -> Result<(), Trouble>;

  /// No app is asked for it. `None` if nobody knows, or if it was out of sight when the window was last read.
  fn last_place(&self, window: &Window, target: Target) -> Option<(Handle, Point)>;

  /// A control is aimed at where it is by now, and only while the same stands near it: else [`Trouble::Renumbered`], or
  /// [`Trouble::LooksDifferent`] if all of it is still there and only more has come. A point is refused with
  /// [`Trouble::Changed`] if there is something else in its place than at the mark, and with [`Trouble::LooksDifferent`] if only
  /// the colours are others.
  fn aim(&mut self, window: &Window, target: Target) -> Result<Aim, Trouble>;

  fn aim_pair(&mut self, window: &Window, targets: [Target; 2]) -> [Result<Aim, Trouble>; 2] {
    targets.map(|target| self.aim(window, target))
  }

  fn for_hover(&mut self, _window: &Window, _target: Target) -> Option<Aim> {
    None
  }

  fn aim_mark(&self, _window: &Window) -> Option<Mark> {
    None
  }
}

/// Made for one call. Its drop lifts every key and button that it holds, and puts the front window and the pointer back.
/// It tells of all that it has done with [`Call::did`], for only it knows what went out before it failed or was stopped.
pub trait Act {
  /// Until it has a window, or a limit is reached. What this program starts itself is in its job and ends with it, whatever
  /// the person has done in there by then. So something outside has to start it, such as Explorer.
  fn start(&mut self, look: &mut dyn Look, app: &Allowed) -> Result<(), Trouble>;

  /// A minimized window comes back without becoming the front one. An action does so by itself.
  fn restore(&mut self, window: &Window) -> Result<(), Trouble>;

  /// Right before each real click the window at that point, and before each real key the one with the focus, has to pass
  /// [`Look::is_of`] for the app of `window`, or it is refused. An action that closes `window` is `Ok` and has arrived.
  fn act(&mut self, look: &mut dyn Look, window: &Window, action: &Action) -> Result<Done, Trouble>;

  /// Until nothing has changed for a moment, or a limit is reached. [`Act::act`] ends with it.
  fn settle(&mut self, look: &mut dyn Look, window: &Window) -> Result<(), Trouble>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
  Press(Target),
  Set {
    target: Target,
    value: String,
  },
  Click {
    target: Target,
    button: Button,
    times: u32,
    /// Those held meanwhile, as in `Key`. Empty for none.
    keys: String,
  },
  Type(String),
  /// As the script has it, `ctrl+shift+s`. A name that is not known is refused with those that are.
  Key(String),
  /// In notches of the wheel. Up and to the left are below zero.
  Scroll {
    target: Target,
    down: i32,
    right: i32,
  },
  Drag {
    from: Target,
    to: Target,
  },
}

/// For the log, so nothing that is typed or set is in it, and no key either: they could spell a text.
impl fmt::Display for Action {
  fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
    match self {
      Self::Press(target) => write!(out, "press {target}"),
      Self::Set { target, .. } => write!(out, "set {target}"),
      Self::Click { target, .. } => write!(out, "click {target}"),
      Self::Type(_) => write!(out, "type"),
      Self::Key(_) => write!(out, "key"),
      Self::Scroll { target, .. } => write!(out, "scroll {target}"),
      Self::Drag { from, to } => write!(out, "drag {from} to {to}"),
    }
  }
}

impl fmt::Display for Target {
  fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
    match self {
      Self::Control(number) => write!(out, "{number}"),
      Self::Point { at, .. } => write!(out, "[{}, {}]", at.x, at.y),
      Self::Focus => write!(out, "what has the focus"),
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
  #[default]
  Left,
  Right,
  Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {
  pub way: Way,
  /// `false` if it cannot be told. In a [`Did`] it is so too for one that failed or was stopped halfway.
  pub arrived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
  Control,
  Message,
  Real,
}

/// Both are made on the thread that runs the scripts, and stay there with all that they hold of COM.
pub trait World {
  fn look(&self) -> Result<Box<dyn Look>, Trouble>;

  fn act(&self, call: &Call) -> Result<Box<dyn Act>, Trouble>;
}

pub trait Runner {
  /// Waits for the answer, however long a person thinks about it.
  fn may(&self, wish: &Wish) -> Result<(), Trouble>;

  fn did(&self, did: &Did);

  fn parts_us(&self, _parts: &BTreeMap<String, u64>) {}

  fn does(&self, act: &on_screen::Act);

  fn is_watched(&self) -> bool;

  /// It was watched, and is not any more.
  fn has_lost_sight(&self) -> bool;
}

fn has(text: &str, part: &str) -> bool {
  text.to_lowercase().contains(&part.to_lowercase())
}
