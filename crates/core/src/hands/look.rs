mod apps;
pub mod cards;
mod controls;
mod installed;
mod picture;
pub(crate) mod signature;
pub mod text;
mod tree;
mod whose;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use std::{iter, mem, thread};

use windows::Win32::UI::Accessibility::{IUIAutomationElement, UIA_DocumentControlTypeId};
use windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime;

use self::apps::Apps;
use self::cards::Numbers;
use self::controls::{Asker, Found, Limits, Silence, Slow, USUAL_LIMITS};
use self::picture::{Camera, Compared, NoPicture, Tiles};
use self::tree::{Controls, HOLDS_OTHERS, Known, Part, is_row};
pub use self::tree::{Node, Tree};
use super::timing;
use super::window::{place_in_sight, root};
use super::{
  Aim, Allowed, App, Area, Handle, Look, Mark, Offer, Picture, Point, Seen, Since, Stands, Stop, Target, Tells,
  Trouble, Wanted, Window, has, patience, window,
};
use crate::question::Who;

/// Each keeps the controls of a whole window. So many of those that are held, and as many of the others.
const MOST_MARKS: usize = 128;
/// Windows reads the whole file of each app that is new to us.
const LISTING_APPS: Duration = Duration::from_secs(60);
/// Each is one more question for as many controls as the whole window, every time that it is read.
const MOST_LOOKED_INSIDE: usize = 3;
/// Whoever holds one keeps it in the memory of the app as well.
const MOST_ELEMENTS: usize = 20_000;
/// Edge had the controls of a page of 400 rows 0.4 seconds after the first question.
const WAKING: Duration = Duration::from_secs(4);
const WAKING_STEP: Duration = Duration::from_millis(100);
/// The slowest that the settings of Windows offer. If nothing blinks at all, Windows says that it takes for ever.
const LONGEST_BLINK: Duration = Duration::from_millis(1200);
const BLINK_STEP: Duration = Duration::from_millis(50);
/// A look that begins this soon after a reading has ended does not repeat it. To read a window takes about as long itself.
const STILL_NEW: Duration = Duration::from_millis(100);
const BESIDE_A_POINT: i32 = 120;
const ABOVE_A_POINT: i32 = 24;
/// At 100 %. Most signs are narrower, and most lines are lower.
const WIDE_SIGN: f32 = 10.0;
const HIGH_LINE: f32 = 24.0;
const PAGE: &str = "chrome_renderwidgethosthwnd";
const SAYS_LITTLE: [&str; 6] = ["window", "pane", "custom", "document", "image", "group"];
const SAYS_WHICH_IT_IS: [&str; 11] = [
  "button",
  "checkbox",
  "radio button",
  "link",
  "tab",
  "menu item",
  "list item",
  "tree item",
  "row",
  "cell",
  "column header",
];
const NAMED_AFTER_WHAT_IT_HOLDS: [&str; 2] = ["list item", "tree item"];
const FILLED_IN: [&str; 4] = ["field", "combobox", "spinner", "slider"];
const SAME_ALL_OVER: [&str; 7] = ["button", "checkbox", "radio button", "link", "tab", "menu item", "text"];

pub(crate) fn at_original_path(path: &Path) -> bool {
  use crate::tools::path::plain;
  path
    .canonicalize()
    .is_ok_and(|real| Path::new(&plain(&real)) == Path::new(&plain(path)))
}

pub fn begin() -> Result<Box<dyn Look>, Trouble> {
  Ok(Box::new(Eyes::new(USUAL_LIMITS)?))
}

#[cfg(test)]
type BeforePair = Box<dyn Fn(&mut Eyes)>;

struct Eyes {
  #[cfg(test)]
  before_pair: Option<BeforePair>,
  #[cfg(test)]
  readings: usize,
  #[cfg(test)]
  during_read: Option<Box<dyn FnOnce()>>,
  asker: Asker,
  apps: Apps,
  camera: Camera,
  read: HashMap<Handle, Read>,
  /// Only of windows that have too many controls to be read at once. The one that was asked for last is at the end.
  looked_inside: HashMap<Handle, Vec<Known>>,
  slow: HashMap<Handle, SlowSpells>,
  awake: HashSet<Handle>,
  /// The one that was used last is at the end.
  marks: VecDeque<(Mark, Moment)>,
  held: HashSet<Mark>,
  controls: Controls,
  numbers: Numbers,
  who: Who,
  marked: u64,
  last_at_rest: Option<Moment>,
  last_aim: Option<(Handle, Mark)>,
  /// What was found when a window was last read.
  last_found: Option<(Handle, Parts)>,
  once_settled: Option<Settled>,
  sees: bool,
}

/// Read once a window was at rest. The picture is older than the controls, so whatever changed in between shows in the next.
#[derive(Clone)]
struct Settled {
  now: Now,
  found: Parts,
  tiles: Rc<Tiles>,
  read_at: Instant,
}

#[derive(Default)]
struct SlowSpells {
  controls: Option<Spell>,
  values: Option<Spell>,
}

struct Spell {
  since: Instant,
  lasts: Duration,
}

impl Spell {
  /// Each lasts longer than the one before it, for what is slow for good would be asked in vain again and again.
  fn after(last: Option<Self>, is_slow: bool, first: Duration) -> Option<Self> {
    match last {
      Some(last) if last.is_on() => Some(last),
      last => is_slow.then(|| Self {
        since: Instant::now(),
        lasts: last.map_or(first, |last| last.lasts * 2),
      }),
    }
  }

  fn is_on(&self) -> bool {
    self.since.elapsed() < self.lasts
  }
}

struct PointCheck {
  is_front: bool,
  pixels: Option<Result<Rc<Tiles>, Trouble>>,
  may_blink: bool,
}

fn missing_picture() -> Trouble {
  Trouble::Refused("The window or its menu could not be captured to verify the point. Look again.".into())
}

struct Read {
  tree: Rc<Tree>,
  /// By [`Node::control`], also of those that were read before and not this time.
  elements: HashMap<u32, IUIAutomationElement>,
}

#[derive(Clone)]
struct Moment {
  window: Handle,
  popups: Vec<(Handle, Area)>,
  tree: Rc<Tree>,
  tiles: Option<Rc<Tiles>>,
  picture_size: Option<(u32, u32)>,
  is_front: bool,
}

#[derive(Clone)]
struct Now {
  window: Window,
  tree: Rc<Tree>,
  attached: Vec<Handle>,
}

#[derive(Clone, Copy, PartialEq)]
enum Depth {
  WindowAlone,
  AndAllLookedInside,
  AndInside(u32),
}

type Parts = Rc<Vec<(Handle, Found)>>;

struct Reading {
  window_and_popups: Vec<(Handle, Found)>,
  attached: Vec<Handle>,
  is_minimized: bool,
}

/// By [`Node::control`], as in [`Depth`].
#[derive(Clone, Copy)]
enum Sought {
  Alone(u32),
  WithAllInside(u32),
  Focus,
}

struct First {
  window: Handle,
  branch: Found,
  inside: Option<Found>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Same {
  Yes,
  No,
  NotKnown,
}

impl Look for Eyes {
  fn works_for(&mut self, who: &Who, stop: &Stop, sees: bool) {
    self.who = who.clone();
    self.asker.stop = stop.clone();
    self.sees = sees;
  }

  fn aim_mark(&self, window: &Window) -> Option<Mark> {
    self
      .last_aim
      .filter(|(handle, _)| *handle == window.handle)
      .map(|(_, mark)| mark)
  }

  fn go_on_after(&mut self, last: u32) {
    self.numbers.go_on_after(last);
  }

  fn hold(&mut self, marks: HashSet<Mark>) {
    self.held = marks;
  }

  fn apps(&mut self) -> Result<Vec<App>, Trouble> {
    self.ask_for_apps(Apps::running)
  }

  fn app(&mut self, name: &str) -> Result<App, Trouble> {
    let name = name.to_owned();
    self.ask_for_apps(move |apps| apps.find(&name))?
  }

  fn windows(&mut self, app: &Allowed) -> Result<Vec<Window>, Trouble> {
    Ok(whose::windows(app))
  }

  fn window(&mut self, app: &Allowed, handle: Handle) -> Result<Option<Window>, Trouble> {
    Ok(whose::window_of(app, handle))
  }

  fn is_of(&mut self, app: &App, window: Handle) -> Result<bool, Trouble> {
    Ok(whose::is_of(app, window))
  }

  fn look(&mut self, window: &Window, wanted: &Wanted) -> Result<Seen, Trouble> {
    let _part = timing::start("look");
    let known = wanted
      .inside
      .map(|number| self.numbers.find(&self.who, window.handle, number));
    let known = known.transpose()?.cloned();
    let which = known.as_ref().map(|known| known.control);
    let depth = which.map_or(Depth::AndAllLookedInside, Depth::AndInside);
    let settled = self.settled_just_now(window).filter(|_| wanted.inside.is_none());
    let (now, tiles) = match settled {
      Some(settled) => (settled.now, Some(settled.tiles).filter(|_| wanted.picture.is_none())),
      None => (self.read(window, depth, which.map(Sought::WithAllInside))?, None),
    };
    let inside = known.map(|known| {
      known
        .find_in(&now.tree)
        .ok_or_else(|| is_not_there(&now.tree, wanted.inside))
    });
    let inside = inside.transpose()?;
    let tree = self.numbered(&now);
    let shown = text::shown(&tree, inside);
    let mut text = text::look(&tree, inside, &shown, self.sees);
    let nodes = tree.nodes.iter().zip(&shown).filter(|(_, shown)| **shown);
    let controls = nodes.map(|(node, _)| node.as_control()).collect();
    let tells = tree.tells(inside);
    let sought = wanted.sought.as_ref().map(|text| self.where_is(&now, text));

    let mut moment = Moment::of(&now);
    let mut picture: Option<Picture> = None;
    let scene = match &tiles {
      Some(_) => None,
      None => self.scene(&now),
    };
    moment.tiles = tiles;
    match scene {
      Some(Ok(scene)) => {
        moment.tiles = Some(Rc::new(scene.tiles()));
        picture = wanted.picture.map(|largest| scene.picture(largest)).transpose()?;
        moment.picture_size = picture.as_ref().map(|picture| (picture.width, picture.height));
      }
      Some(Err(why)) if wanted.picture.is_some() => {
        let why = match why {
          NoPicture::Kept => "the app does not let its window be captured",
          NoPicture::Failed => "Windows gave none",
        };
        text.insert_str(0, &format!("There is no picture: {why}.\n"));
      }
      _ => {}
    }
    self.is_still_wanted()?;
    Ok(Seen {
      window: now.window,
      mark: self.keep(moment),
      tree,
      text,
      controls,
      tells,
      picture,
      sought,
    })
  }

  fn knows(&self, window: &Window, number: u32) -> Result<(), Trouble> {
    self.numbers.find(&self.who, window.handle, number).map(drop)
  }

  fn since(&mut self, window: &Window, seen: Option<Mark>) -> Result<Since, Trouble> {
    let _part = timing::start("since");
    let then = seen.and_then(|seen| self.then(window, seen).ok());
    let (now, moment) = match self.settled_just_now(window) {
      Some(Settled { now, tiles, .. }) => {
        let moment = Moment {
          tiles: Some(tiles),
          ..Moment::of(&now)
        };
        (now, moment)
      }
      None => {
        let now = self.read(window, Depth::AndAllLookedInside, None)?;
        let moment = self.moment(&now)?;
        (now, moment)
      }
    };
    Ok(Since {
      looks_different: then.is_some_and(|then| has_other_pixels(&then, &moment)),
      mark: self.keep(moment),
      tree: self.numbered(&now),
    })
  }

  fn mark(&mut self, window: &Window) -> Result<Mark, Trouble> {
    let _part = timing::start("mark");
    let now = self.glance(window)?;
    let moment = self.moment(&now)?;
    Ok(self.keep(moment))
  }

  fn has_changed(&mut self, window: &Window, since: Mark) -> Result<bool, Trouble> {
    let _part = timing::start("changed");
    let then = self.then(window, since)?;
    let now = self.glance(window)?;
    Ok(then.has_changed_to(&self.moment(&now)?))
  }

  fn has_moved(&mut self, window: &Window) -> Result<bool, Trouble> {
    let _part = timing::start("moved");
    let now = self.glance(window)?;
    let now = self.moment(&now)?;
    let then = self.last_at_rest.take().filter(|then| then.window == now.window);
    let has_moved = then.as_ref().is_some_and(|then| then.has_changed_to(&now));
    self.last_at_rest = then.filter(|_| !has_moved).or(Some(now));
    Ok(has_moved)
  }

  fn watch_until(
    &mut self,
    window: &Window,
    before: Option<Mark>,
    rested: &mut dyn FnMut(bool, bool) -> Result<bool, Trouble>,
  ) -> Result<bool, Trouble> {
    self.once_settled = None;
    let then = before.map(|mark| self.then(window, mark)).transpose()?;
    let stop = &self.asker.stop;
    let mut last: Option<(Vec<Handle>, Rc<Tiles>)> = None;
    let mut watch = None;
    loop {
      let part = timing::start("moved");
      let picture = timing::start("picture");
      stop.check()?;
      let attached = popups(window)?;
      if last.is_none() && attached.is_empty() {
        watch = self.camera.watch(window.handle, stop)?;
      }
      if !attached.is_empty() {
        watch = None;
      }
      let current = match &mut watch {
        Some(watch) => watch.current(stop)?,
        None => None,
      };
      let tiles = match current {
        Some(tiles) => tiles,
        None => {
          watch = None;
          let scene = self.camera.take(window, &attached, stop);
          stop.check()?;
          let scene = scene.map_err(|_| {
            Trouble::Refused(
              "The window or its menu cannot be captured to check that it has settled. Look again.".into(),
            )
          })?;
          Rc::new(scene.tiles())
        }
      };
      drop(picture);
      let compare = timing::start("compare");
      let moved = last.as_ref().is_some_and(|(previous, pixels)| {
        *previous != attached || (!Rc::ptr_eq(pixels, &tiles) && pixels.differ(&tiles))
      });
      let changed = then
        .as_ref()
        .and_then(|then| then.tiles.as_ref())
        .is_some_and(|before| before.differ(&tiles));
      drop((compare, part));
      if rested(moved, changed)? {
        drop(watch);
        let Some(then) = then else { return Ok(false) };
        let _part = timing::start("changed");
        let now = self.glance(window)?;
        let has_changed = changed || then.tree.has_changed_to(&now.tree);
        let found = self.last_found.take().filter(|_| self.is_read_at_once(window.handle));
        self.once_settled = found.map(|(_, found)| Settled {
          now,
          found,
          tiles,
          read_at: Instant::now(),
        });
        return Ok(has_changed);
      }
      last = Some((attached, tiles));
    }
  }

  fn will_write(&mut self, window: &Window, target: Target) -> Result<Option<u32>, Trouble> {
    let field = match target {
      Target::Control(number) => Some(self.numbers.find(&self.who, window.handle, number)?.control),
      target => self.aim(window, target)?.which,
    };
    if let Some(read) = self.read.get(&window.handle) {
      self.numbers.will_write(&self.who, &read.tree, field);
    }
    Ok(field)
  }

  fn has_written(&mut self, window: &Window, field: u32, text: &str, replaces_all: bool) -> Result<(), Trouble> {
    let _part = timing::start("written");
    let handle = window.handle;
    let tree = match self.read.get(&handle) {
      Some(read) => read.tree.clone(),
      None => {
        let now = self.read(window, Depth::AndAllLookedInside, Some(Sought::WithAllInside(field)))?;
        now.tree
      }
    };
    self.numbers.has_written(&self.who, handle, &tree, text, replaces_all);
    Ok(())
  }

  fn last_place(&self, window: &Window, target: Target) -> Option<(Handle, Point)> {
    let (handle, place) = match target {
      Target::Control(number) => {
        let known = self.numbers.find(&self.who, window.handle, number).ok()?;
        let tree = &self.read.get(&window.handle)?.tree;
        let node = &tree.nodes[known.find_in(tree)?];
        (node.handle, middle(node.seen?))
      }
      Target::Point { at, seen } => {
        let is_it = |(mark, then): &&(Mark, Moment)| *mark == seen && then.window == window.handle;
        let (_, then) = self.marks.iter().find(is_it)?;
        (window.handle, then.place(at)?)
      }
      // It moves with each key and each click, so where it was says little.
      Target::Focus => return None,
    };
    let Area { x, y, .. } = place_in_sight(window.handle);
    let at = Point {
      x: x + place.x,
      y: y + place.y,
    };
    Some((handle, at))
  }

  fn aim(&mut self, window: &Window, target: Target) -> Result<Aim, Trouble> {
    let [aim] = self.aim_together(window, [target])?;
    aim
  }

  fn aim_at_control(&mut self, window: &Window, target: Target) -> Result<Aim, Trouble> {
    if let Target::Control(number) = target
      && let Some(aim) = self.aim_by_what_is_near(window, number)?
    {
      return Ok(aim);
    }
    self.aim(window, target)
  }

  fn aim_pair(&mut self, window: &Window, targets: [Target; 2]) -> [Result<Aim, Trouble>; 2] {
    #[cfg(test)]
    if let Some(prepare) = self.before_pair.take() {
      prepare(self);
      self.before_pair = Some(prepare);
    }
    self
      .aim_together(window, targets)
      .unwrap_or_else(|why| [Err(why.clone()), Err(why)])
  }

  fn for_hover(&mut self, window: &Window, target: Target) -> Option<Aim> {
    let handle = window.handle;
    let tree = self.read.get(&handle)?.tree.clone();
    let (_, last) = self
      .marks
      .iter()
      .rev()
      .find(|(_, mark)| mark.window == handle && Rc::ptr_eq(&tree, &mark.tree))?;
    let before = last.tiles.as_ref()?;
    let attached = popups(window).ok()?;
    let place = place_in_sight(handle);
    if target == Target::Focus
      || last.popups != popup_places(&attached)
      || last.popups.iter().any(|(_, popup)| !picture::is_near(place, *popup))
    {
      return None;
    }
    let current = self.camera.take(window, &attached, &self.asker.stop).ok()?.tiles();
    if before.as_ref() != &current
      || place != place_in_sight(handle)
      || last.popups != popup_places(&popups(window).ok()?)
    {
      return None;
    }
    let now = Now {
      window: whose::window(handle, &window.app),
      tree,
      attached,
    };
    let mut check = PointCheck {
      is_front: now.is_front(),
      pixels: Some(Ok(Rc::new(current))),
      may_blink: false,
    };
    self.aim_in(&now, target, &mut check).ok()
  }
}

impl Eyes {
  fn aim_together<const N: usize>(
    &mut self,
    window: &Window,
    targets: [Target; N],
  ) -> Result<[Result<Aim, Trouble>; N], Trouble> {
    let _part = timing::start("aim");
    self.last_aim = None;
    self.once_settled = None;
    let began = Instant::now();
    let mut first = targets[0];
    let mut tried_again = false;
    loop {
      let sought = match first {
        Target::Point { at, seen } => sought_at(&self.then(window, seen)?, at),
        Target::Control(number) => {
          let known = self.numbers.find(&self.who, window.handle, number)?;
          Some(Sought::WithAllInside(self.what_to_read(window.handle, known)))
        }
        Target::Focus => Some(Sought::Focus),
      };
      let attached = popups(window)?;
      let front = is_front(window.handle, &attached);
      let mut needs_controls = false;
      for target in targets {
        needs_controls |= match target {
          Target::Point { seen, .. } => self.then(window, seen)?.is_front != front,
          _ => true,
        };
      }
      // A number or a foreground colour exception needs the controls checked after capture.
      let before = if needs_controls {
        let scene = self.camera.take(window, &attached, &self.asker.stop);
        self.is_still_wanted()?;
        Some(scene.map(|scene| Rc::new(scene.tiles())))
      } else {
        None
      };
      let now = self.read(window, Depth::AndAllLookedInside, sought)?;
      let mut moment = Moment::of(&now);
      let has_point = targets.iter().any(|target| matches!(target, Target::Point { .. }));
      if has_point && (attached != now.attached || moment.is_front != front) {
        return Err(Trouble::Changed);
      }
      let mut check = PointCheck {
        is_front: moment.is_front,
        pixels: None,
        may_blink: false,
      };
      let aims = targets.map(|target| self.aim_in(&now, target, &mut check));
      self.is_still_wanted()?;
      moment.tiles = check.pixels.transpose()?;
      if has_point
        && (popup_places(&popups(window)?) != moment.popups
          || now.is_front() != front
          || place_in_sight(window.handle) != now.window.place)
      {
        return Err(Trouble::Changed);
      }
      // A late picture can verify the canvas but cannot prove what was under the numbered end during the read.
      match before {
        Some(Err(_)) if has_point => return Err(missing_picture()),
        Some(Ok(before)) => {
          if moment.tiles.as_ref().is_some_and(|after| *after != before) {
            return Err(Trouble::Changed);
          }
          moment.tiles = Some(before);
        }
        // Without a point the picture is only a baseline for detecting a reply.
        Some(Err(_)) | None => {}
      }
      if check.may_blink {
        // SAFETY: it only asks for a setting.
        let blink = Duration::from_millis(unsafe { GetCaretBlinkTime() }.into()).min(LONGEST_BLINK) + BLINK_STEP;
        if began.elapsed() < blink {
          self.asker.stop.wait(BLINK_STEP)?;
          continue;
        }
      }
      if !tried_again
        && now.tree.tells(None) == Tells::Part
        && let Some(at) = aims.iter().position(|aim| matches!(aim, Err(Trouble::Renumbered(_))))
      {
        first = targets[at];
        tried_again = true;
        continue;
      }
      if aims
        .iter()
        .all(|aim| matches!(aim, Ok(_) | Err(Trouble::LooksDifferent(_))))
      {
        self.last_aim = Some((window.handle, self.keep(moment)));
      }
      return Ok(aims);
    }
  }

  /// `None` if anything is not as it was when the window had settled, and then all of it has to be read.
  fn aim_by_what_is_near(&mut self, window: &Window, number: u32) -> Result<Option<Aim>, Trouble> {
    let _part = timing::start("aim");
    let handle = window.handle;
    let Some(settled) = self
      .once_settled
      .take()
      .filter(|settled| settled.now.window.handle == handle)
    else {
      return Ok(None);
    };
    self.last_aim = None;
    let Settled { now, found, tiles, .. } = settled;
    let known = self.numbers.find(&self.who, handle, number)?;
    let Some(around) = known.find_in(&now.tree).map(|at| cards::holds_the_card(&now.tree, at)) else {
      return Ok(None);
    };
    let node = &now.tree.nodes[around];
    // To read most of the window takes as long as to read all of it.
    if around == 0 || (node.end - around) * 2 > now.tree.nodes.len() {
      return Ok(None);
    }
    let read = self.read.get(&handle).filter(|read| Rc::ptr_eq(&read.tree, &now.tree));
    let Some(element) = read.and_then(|read| read.elements.get(&node.control)).cloned() else {
      return Ok(None);
    };
    if !self.stands_as(window, &now) {
      return Ok(None);
    }
    let scene = self.camera.take(window, &now.attached, &self.asker.stop);
    self.is_still_wanted()?;
    let looks_the_same = scene.is_ok_and(|scene| scene.tiles() == *tiles);
    if !looks_the_same || !patience::answers(handle, &self.asker.stop)? {
      return Ok(None);
    }
    let last_question = Instant::now() + self.asker.limits.whole_reading;
    let windows = [&now.attached[..], &[handle]].concat();
    let branch = self
      .asker
      .branch_from_the_window_down(&element, &windows, last_question);
    let Some((part, branch)) = branch else {
      self.is_still_wanted()?;
      return Ok(None);
    };
    let inside = self.ask(part, Some(element), &now.attached, last_question);
    self.is_still_wanted()?;
    let before = found.iter().find(|(handle, _)| *handle == part);
    let is_the_same =
      inside.is_ok_and(|inside| before.is_some_and(|(_, before)| before.has_the_same(&branch, &inside)));
    if !is_the_same || !self.stands_as(window, &now) {
      return Ok(None);
    }
    let Ok(aim) = self.aim_at_number(&now, number) else {
      return Ok(None);
    };
    let moment = Moment {
      tiles: Some(tiles),
      ..Moment::of(&now)
    };
    self.last_aim = Some((handle, self.keep(moment)));
    Ok(Some(aim))
  }

  fn aim_in(&mut self, now: &Now, target: Target, check: &mut PointCheck) -> Result<Aim, Trouble> {
    match target {
      Target::Point { at, seen } => {
        let then = self.then(&now.window, seen)?;
        self.aim_at_point(&then, now, at, check)
      }
      Target::Control(number) => self.aim_at_number(now, number),
      Target::Focus => Ok(self.aim_at_focus(now)),
    }
  }

  fn new(limits: Limits) -> Result<Self, Trouble> {
    let asker = Asker::new(limits).map_err(|error| {
      let why = error.message();
      Trouble::Refused(format!(
        "Windows does not let the controls of other apps be read: {why}"
      ))
    })?;
    Ok(Self {
      #[cfg(test)]
      readings: 0,
      #[cfg(test)]
      before_pair: None,
      #[cfg(test)]
      during_read: None,
      asker,
      apps: Apps::default(),
      camera: Camera::default(),
      read: HashMap::new(),
      looked_inside: HashMap::new(),
      slow: HashMap::new(),
      awake: HashSet::new(),
      marks: VecDeque::new(),
      held: HashSet::new(),
      controls: Controls::default(),
      numbers: Numbers::default(),
      who: nobody(),
      marked: 0,
      last_at_rest: None,
      last_aim: None,
      last_found: None,
      once_settled: None,
      sees: true,
    })
  }

  /// What was asked for when the call was stopped has said less than there is.
  fn is_still_wanted(&self) -> Result<(), Trouble> {
    self.asker.stop.check()
  }

  fn hangs(&self, window: Handle) -> bool {
    patience::answers(window, &self.asker.stop) == Ok(false)
  }

  fn ask_for_apps<T: Send + 'static>(
    &mut self,
    ask: impl FnOnce(&mut Apps) -> T + Send + 'static,
  ) -> Result<T, Trouble> {
    let mut apps = mem::take(&mut self.apps);
    let found = patience::within(LISTING_APPS, &self.asker.stop, move || (ask(&mut apps), apps));
    let Some((found, apps)) = found else {
      self.is_still_wanted()?;
      return Err(Trouble::Refused(
        "Windows has not told its apps in time. Try it again, or ask the user.".into(),
      ));
    };
    self.apps = apps;
    Ok(found)
  }

  fn numbered(&mut self, now: &Now) -> Rc<Tree> {
    let mut tree = (*now.tree).clone();
    self.numbers.give(&self.who, now.window.handle, &mut tree, None);
    Rc::new(tree)
  }

  fn aim_at_number(&mut self, now: &Now, number: u32) -> Result<Aim, Trouble> {
    let mut numbers = mem::take(&mut self.numbers);
    let aimed =
      |tree: &Tree, at: usize| self.aimed(now, tree, Some(at), tree.nodes[at].handle, in_the_middle(tree, at));
    let aim = numbers.aim(&self.who, now.window.handle, number, (*now.tree).clone(), aimed);
    self.numbers = numbers;
    aim
  }

  /// Of the window itself nothing more is read than of any other time.
  fn what_to_read(&self, window: Handle, known: &cards::Known) -> u32 {
    let read = self.read.get(&window);
    let needed = known.needs_all_inside;
    let is_the_window = |read: &Read| read.tree.nodes.first().is_some_and(|node| node.control == needed);
    match read {
      Some(read) if read.elements.contains_key(&needed) && !is_the_window(read) => needed,
      _ => known.control,
    }
  }

  /// It is asked for several times a second. So a slow app is not asked for all that was looked inside as well.
  fn glance(&mut self, window: &Window) -> Result<Now, Trouble> {
    let slow = self.slow(window.handle);
    self.read(
      window,
      match slow.controls || slow.values {
        true => Depth::WindowAlone,
        false => Depth::AndAllLookedInside,
      },
      None,
    )
  }

  fn slow(&self, window: Handle) -> Slow {
    let is_on = |spell: &Option<Spell>| spell.as_ref().is_some_and(Spell::is_on);
    self.slow.get(&window).map_or_else(Slow::default, |spells| Slow {
      controls: is_on(&spells.controls),
      values: is_on(&spells.values),
    })
  }

  fn is_read_at_once(&self, window: Handle) -> bool {
    let slow = self.slow(window);
    let is_whole = self.read.get(&window).is_some_and(|read| read.tree.is_whole());
    is_whole && !slow.controls && !slow.values && !self.looked_inside.contains_key(&window)
  }

  fn settled_just_now(&self, window: &Window) -> Option<Settled> {
    let settled = self.once_settled.as_ref()?;
    let is_new = settled.read_at.elapsed() < STILL_NEW && self.stands_as(window, &settled.now);
    is_new.then(|| settled.clone())
  }

  fn stands_as(&self, window: &Window, then: &Now) -> bool {
    then.window.handle == window.handle
      && popups(window).is_ok_and(|now| now == then.attached)
      && whose::window(window.handle, &window.app) == then.window
      && dialogs_before(window) == then.tree.dialogs_before
  }

  fn read(&mut self, window: &Window, depth: Depth, sought: Option<Sought>) -> Result<Now, Trouble> {
    let handle = window.handle;
    #[cfg(test)]
    {
      self.readings += 1;
    }
    self.read.retain(|read, _| window::is_visible(*read));
    self.looked_inside.retain(|window, _| window::is_visible(*window));
    self.slow.retain(|slow, _| window::is_visible(*slow));
    self.awake.retain(|awake| window::is_visible(*awake));
    self.numbers.forget_all_but(window::exists);
    // Windows gives the number of a window that is gone to another one, which can be of another app.
    if !window::is_visible(handle) || !whose::is_of(&window.app, handle) {
      return Err(Trouble::Closed);
    }
    let trouble = |silence| match silence {
      Silence::Gone => Trouble::Closed,
      Silence::Hangs | Silence::NoTimeLeft => Trouble::Hangs {
        app: window.app.name.clone(),
      },
      Silence::Stopped(why) => why,
      Silence::Failed(why) => Trouble::Refused(format!("The controls of the window cannot be read: {why}.")),
    };
    if !patience::answers(handle, &self.asker.stop)? {
      return Err(trouble(Silence::Hangs));
    }
    // An app that is busy can take as long for its first answer as what was asked for has.
    let began = Instant::now();
    let whole_reading = self.asker.limits.whole_reading;
    let last_question = began + whole_reading;
    let attached = popups(window)?;
    // The window and what else was looked inside can take all of the time. But without the window nothing has a place.
    let first = sought
      .filter(|_| !self.is_read_at_once(handle))
      .and_then(|sought| self.read_first(sought, handle, &attached, began + whole_reading * 3 / 5));
    let mut reading = self.ask_all(handle, attached, last_question).map_err(trouble)?;
    let was_missing = first
      .as_ref()
      .is_some_and(|first| reading.put_and_tell_if_some_was_missing(first));
    if depth != Depth::WindowAlone {
      let those = self.looked_inside.get(&handle).cloned().unwrap_or_default();
      self
        .look_inside(&mut reading, those, first.as_ref(), last_question)
        .map_err(trouble)?;
    }
    self.is_still_wanted()?;
    let now = self.grow(window, &reading);
    self.last_found = Some((handle, Rc::new(reading.window_and_popups.clone())));
    #[cfg(test)]
    if let Some(change) = self.during_read.take() {
      change();
    }
    let Depth::AndInside(control) = depth else {
      return Ok(now);
    };
    let Some(at) = now.tree.find_control(control) else {
      return Ok(now);
    };
    let is_whole = now.tree.has_all_inside(at);
    if !was_missing && is_whole && !self.was_looked_inside(handle, &now.tree.nodes[at]) {
      return Ok(now);
    }
    let was_asked = first.is_some_and(|first| first.inside.is_some());
    match self.remember_and_give_if_new(handle, &now.tree, at) {
      Some(new) if !was_asked => {
        self
          .look_inside(&mut reading, vec![new], None, last_question)
          .map_err(trouble)?;
        self.is_still_wanted()?;
        Ok(self.grow(window, &reading))
      }
      _ => Ok(now),
    }
  }

  fn read_first(
    &mut self,
    sought: Sought,
    window: Handle,
    attached: &[Handle],
    last_question: Instant,
  ) -> Option<First> {
    let element = match sought {
      Sought::Focus => self.focused(window, attached)?,
      Sought::Alone(control) | Sought::WithAllInside(control) => {
        let Read { tree, elements } = self.read.get(&window)?;
        let is_the_window = tree.nodes.first().is_some_and(|node| node.control == control);
        elements.get(&control).filter(|_| !is_the_window)?.clone()
      }
    };
    let windows = [attached, &[window]].concat();
    let (window, branch) = self
      .asker
      .branch_from_the_window_down(&element, &windows, last_question)?;
    let inside = match sought {
      Sought::WithAllInside(_) => self.ask(window, Some(element), attached, last_question).ok(),
      Sought::Alone(_) | Sought::Focus => None,
    };
    Some(First { window, branch, inside })
  }

  fn focused(&self, window: Handle, attached: &[Handle]) -> Option<IUIAutomationElement> {
    let on_the_screen = is_front(window, attached).then(|| self.asker.focused_on_the_screen());
    let found = on_the_screen.flatten().or_else(|| {
      let own = focus_inside(window, attached).filter(|focus| *focus != window)?;
      self.asker.at(own)
    });
    found.map(|(_, element)| element)
  }

  fn ask_all(&mut self, window: Handle, attached: Vec<Handle>, last_question: Instant) -> Result<Reading, Silence> {
    let found = self.controls(window, &attached, last_question)?;
    let is_minimized = window::is_minimized(window);
    let mut window_and_popups = vec![(window, found)];
    for popup in &attached {
      match self.ask(*popup, None, &attached, last_question) {
        Ok(found) => window_and_popups.push((*popup, found)),
        Err(Silence::Gone) => {}
        Err(Silence::Hangs) if self.hangs(*popup) => return Err(Silence::Hangs),
        // It is on the screen, and nobody would know that it is there.
        Err(_) => window_and_popups[0].1.raws[0].lacks_some_inside = true,
      }
    }
    Ok(Reading {
      window_and_popups,
      attached,
      is_minimized,
    })
  }

  /// What cannot be read of it is missing as before, and is still said to be.
  fn look_inside(
    &mut self,
    reading: &mut Reading,
    mut those: Vec<Known>,
    first: Option<&First>,
    last_question: Instant,
  ) -> Result<(), Silence> {
    while let Some(Next { which, part, raw }) = next_inside(&reading.window_and_popups, &those) {
      those.remove(which);
      let (window, found) = &mut reading.window_and_popups[part];
      let window = *window;
      if !found.lacks_some(raw) {
        continue;
      }
      let element = found.elements[raw].clone();
      match self.ask(window, Some(element), &reading.attached, last_question) {
        Ok(inside) => {
          found.replace_if_more_is_known(raw, inside);
          if let Some(first) = first {
            reading.put_and_tell_if_some_was_missing(first);
          }
        }
        Err(Silence::Hangs) if self.hangs(window) => return Err(Silence::Hangs),
        Err(_) => {}
      }
    }
    Ok(())
  }

  fn grow(&mut self, window: &Window, reading: &Reading) -> Now {
    let handle = window.handle;
    let parts: Vec<_> = reading
      .window_and_popups
      .iter()
      .map(|(handle, found)| part(*handle, &found.raws))
      .collect();
    let (old, mut elements) = match self.read.remove(&handle) {
      Some(Read { tree, elements }) => (Some(tree), elements),
      None => (None, HashMap::new()),
    };
    let (mut tree, origins) = tree::grow(&parts, reading.is_minimized, &mut self.controls);
    tree.dialogs_before = dialogs_before(window);
    if let Some(old) = &old {
      let unread = old.absent_in(&tree).into_iter().filter(|absent| absent.is_unread_there);
      let unread: HashSet<_> = unread.map(|absent| absent.at).collect();
      for (at, node) in old.nodes.iter().enumerate() {
        if !unread.contains(&at) {
          elements.remove(&node.control);
        }
      }
    }
    if elements.len() > MOST_ELEMENTS {
      elements.clear();
    }
    let new = tree.nodes.iter().zip(origins).filter_map(|(node, origin)| {
      let found = &reading.window_and_popups[origin.part].1;
      Some((node.control, found.elements.get(origin.raw)?.clone()))
    });
    elements.extend(new);
    // What has stayed the same is kept once, however many marks there are.
    let tree = match old {
      Some(old) if *old == tree => old,
      _ => Rc::new(tree),
    };
    let read = Read {
      tree: tree.clone(),
      elements,
    };
    self.read.insert(handle, read);
    Now {
      window: whose::window(handle, &window.app),
      tree,
      attached: reading.attached.clone(),
    }
  }

  fn was_looked_inside(&self, window: Handle, node: &Node) -> bool {
    let known = node.known();
    let looked_inside = self.looked_inside.get(&window);
    known.is_some_and(|known| looked_inside.is_some_and(|all| all.contains(&known)))
  }

  fn remember_and_give_if_new(&mut self, window: Handle, tree: &Tree, node: usize) -> Option<Known> {
    // The window itself is read as far as it goes each time.
    let new = tree.nodes[node].known().filter(|_| node > 0)?;
    let around: Vec<_> = tree.above(node).filter_map(|at| tree.nodes[at].known()).collect();
    let looked_inside = self.looked_inside.entry(window).or_default();
    let is_new = !looked_inside.contains(&new);
    put_last(looked_inside, &around, new.clone());
    is_new.then_some(new)
  }

  fn controls(&mut self, window: Handle, attached: &[Handle], last_question: Instant) -> Result<Found, Silence> {
    let began = Instant::now();
    let mut found = self.ask(window, None, attached, last_question)?;
    if !whose::has_inside(window, PAGE) {
      return Ok(found);
    }
    // Edge, VS Code and their like make the controls of a page only when somebody asks for them, and answer before that.
    let mut before = 0;
    while !self.awake.contains(&window) && began.elapsed() < WAKING {
      let count = if has_a_page(&found) { found.raws.len() } else { 0 };
      if count > 0 && count == before {
        break;
      }
      before = count;
      thread::sleep(WAKING_STEP);
      match self.ask(window, None, attached, last_question) {
        Err(Silence::NoTimeLeft) => break,
        again => found = again?,
      }
    }
    self.awake.insert(window);
    // Nothing tells one that is empty from one that is not ready yet.
    found.raws[0].lacks_some_inside |= !has_a_page(&found);
    Ok(found)
  }

  fn ask(
    &mut self,
    window: Handle,
    only_inside: Option<IUIAutomationElement>,
    together: &[Handle],
    last_question: Instant,
  ) -> Result<Found, Silence> {
    let slow = self.slow(window);
    // For UI Automation the list then contains the combobox that contains it, and it follows that for seconds until it fails.
    let has_dropped_list = together
      .iter()
      .any(|other| *other != window && whose::is_dropped_list(*other));
    let was = Slow {
      controls: slow.controls || has_dropped_list,
      ..slow
    };
    let found = self.asker.controls(window, only_inside, together, was, last_question);
    let now = match &found {
      Ok(found) => found.slow,
      Err(silence) => Slow {
        controls: *silence == Silence::Hangs,
        values: false,
      },
    };
    let (spells, first) = (self.slow.entry(window).or_default(), self.asker.limits.slow_for);
    spells.controls = Spell::after(spells.controls.take(), now.controls, first);
    spells.values = Spell::after(spells.values.take(), now.values, first);
    found
  }

  fn where_is(&self, now: &Now, text: &str) -> Stands {
    let (tree, last_question) = (&now.tree, Instant::now() + self.asker.limits.whole_reading);
    let shown = text::shown(tree, None);
    let is_there = |at: usize| shown[at] || text::can_come_into_sight(tree, at);
    let says = |node: &Node| has(&node.name, text) || node.value.as_deref().is_some_and(|value| has(value, text));
    let all = || (0..tree.nodes.len()).filter(|at| is_there(*at));
    let mut those = all().filter(|at| says(&tree.nodes[*at])).peekable();
    if those.peek().is_some() {
      return match those.any(|at| shown[at]) {
        true => Stands::InSight,
        false => Stands::OutOfSight,
      };
    }
    let mut is_known = tree.tells(None) != Tells::Part;
    for at in all().filter(|at| tree.nodes[*at].value_goes_on) {
      let read = self.read.get(&now.window.handle);
      let element = read.and_then(|read| read.elements.get(&tree.nodes[at].control));
      match element.and_then(|element| self.asker.has_in_its_value(element, text, last_question)) {
        Some(true) => return Stands::OutOfSight,
        Some(false) => {}
        None => is_known = false,
      }
    }
    match is_known {
      true => Stands::Nowhere,
      false => Stands::NotKnown,
    }
  }

  fn scene(&mut self, now: &Now) -> Option<Result<picture::Scene, NoPicture>> {
    let stop = &self.asker.stop;
    (!now.window.minimized).then(|| self.camera.take(&now.window, &now.attached, stop))
  }

  fn moment(&mut self, now: &Now) -> Result<Moment, Trouble> {
    let tiles = self.scene(now).and_then(Result::ok).map(|scene| Rc::new(scene.tiles()));
    self.is_still_wanted()?;
    Ok(Moment {
      tiles,
      ..Moment::of(now)
    })
  }

  fn keep(&mut self, moment: Moment) -> Mark {
    if let Some((mark, last)) = self.marks.iter().rev().find(|(_, last)| last.window == moment.window)
      && Rc::ptr_eq(&last.tree, &moment.tree)
      && last.popups == moment.popups
      && last.is_front == moment.is_front
      && last.tiles == moment.tiles
      && moment.picture_size.is_none()
    {
      return *mark;
    }
    self.marked += 1;
    let mark = Mark(self.marked);
    self.marks.push_back((mark, moment));
    for is_held in [true, false] {
      let is_one = |mark: &Mark| self.held.contains(mark) == is_held;
      let count = self.marks.iter().filter(|(mark, _)| is_one(mark)).count();
      let mut too_many = count.saturating_sub(MOST_MARKS);
      self.marks.retain(|(mark, _)| {
        let goes = too_many > 0 && is_one(mark);
        too_many -= usize::from(goes);
        !goes
      });
    }
    mark
  }

  fn then(&mut self, window: &Window, seen: Mark) -> Result<Moment, Trouble> {
    let at = self
      .marks
      .iter()
      .position(|(mark, then)| *mark == seen && then.window == window.handle);
    let kept = at.and_then(|at| self.marks.remove(at)).ok_or(Trouble::Changed)?;
    self.marks.push_back(kept.clone());
    Ok(kept.1)
  }

  fn aim_at_point(&mut self, then: &Moment, now: &Now, point: Point, check: &mut PointCheck) -> Result<Aim, Trouble> {
    let (Some(tiles), Some(size)) = (&then.tiles, then.picture_size) else {
      return Err(Trouble::Refused(
        "A point is counted in the last picture, and there was none. Look with a picture first.".into(),
      ));
    };
    let Some(place) = then.place(point) else {
      let (width, height) = size;
      return Err(Trouble::Refused(format!(
        "[{}, {}] is outside of the picture, which has {width} x {height} pixels.",
        point.x, point.y
      )));
    };
    let handle = now.handle_at(place).ok_or_else(|| {
      Trouble::Refused(format!(
        "There is nothing of the app at [{}, {}] of the picture.",
        point.x, point.y
      ))
    })?;
    let [before, there] = [&then.tree, &now.tree].map(|tree| tree.innermost_front_first(place));
    let same = has_same_places(&then.tree, &before, &now.tree, &there);
    let at = there.first().copied();
    let node = at.map(|at| &now.tree.nodes[at]);
    let was = before.first().map(|before| &then.tree.nodes[*before]);
    // A window that comes to the front draws what is chosen or has the focus in other colours, and each real click brings it
    // there first. Where a control or its row says which one it is, or all that is in it, that is enough then.
    let is_drawn_anew = same == Same::Yes && then.is_front != check.is_front;
    let says_the_same = match (was, at) {
      (Some(_), Some(at)) if is_drawn_anew && says_which_it_is(&now.tree, at) => Same::Yes,
      (Some(was), Some(at)) if is_drawn_anew => says_the_same(was, &now.tree.nodes[at], now.window.scale),
      _ => Same::NotKnown,
    };
    let is_it = match (same, says_the_same) {
      (Same::No, _) | (_, Same::No) => false,
      (_, Same::Yes) => true,
      _ => {
        // A canvas can repaint without changing a single control during the read.
        let frame = check.pixels.get_or_insert_with(|| {
          self
            .scene(now)
            .and_then(Result::ok)
            .map(|scene| Rc::new(scene.tiles()))
            .ok_or_else(missing_picture)
        });
        let current = frame.as_ref().map_err(Clone::clone)?;
        match tiles.compare(current, around(place, node)) {
          Compared::Same => true,
          Compared::MayBlink => {
            check.may_blink = true;
            false
          }
          Compared::Other => false,
        }
      }
    };
    if is_it {
      let numbered = self.numbered(now);
      return Ok(self.aimed(now, &numbered, at, handle, place));
    }
    if !is_still_in_front(&then.tree, before.first().copied(), &now.tree, at) {
      return Err(Trouble::Changed);
    }
    if let Some(unread) = unread_at(&now.tree, &there) {
      // What is new can be gone with the mouse, and then nobody can look inside it.
      let mut around = iter::once(unread).chain(now.tree.above(unread)).filter(|at| *at > 0);
      let known = around.find(|at| then.tree.find_control(now.tree.nodes[*at].control).is_some());
      return Err(known.map_or(Trouble::Changed, |at| {
        let around = now.tree.nodes[at].named();
        Trouble::Refused(format!(
          "That place looks different by now, and what the {around} there contains was not read to its end, so something else \
           can be there. Look inside it first, or use the number of a control instead of a point."
        ))
      }));
    }
    // If only the colours differ, to look again does not help: each picture is taken while the window is behind.
    let by_number = at.filter(|at| stands_for_each_point_in_it(&now.tree, *at));
    Err(Trouble::LooksDifferent(match by_number {
      _ if !is_drawn_anew || says_the_same != Same::NotKnown => Trouble::Changed.to_string(),
      Some(at) => format!(
        "That place looks different now that its window is in front, and nobody can tell whether something else in it has \
         changed. Look again, and use the number of the {} there instead of a point.",
        now.tree.nodes[at].named()
      ),
      None => "That place looks different now that its window is in front, and nobody can tell whether something else is \
               there. Look again. If that does not help, use the number of a control there, or a key, instead of a point."
        .into(),
    }))
  }

  /// In a window that is not in front most apps keep to themselves where the focus will be. Then only the window is known
  /// that has it, or nothing.
  fn aim_at_focus(&self, now: &Now) -> Aim {
    let handle = now.window.handle;
    let focused = if now.is_front() {
      self.asker.focused_on_the_screen()
    } else {
      None
    };
    let by_id = focused.and_then(|(id, _)| now.tree.nodes.iter().position(|node| node.has_id(&id)));
    let focus = focus_inside(handle, &now.attached);
    let at = by_id.or_else(|| now.tree.nodes.iter().rposition(|node| node.has_focus));
    let at = at.or_else(|| {
      let (id, _) = focus.and_then(|focus| self.asker.at(focus))?;
      now
        .tree
        .nodes
        .iter()
        .position(|node| node.has_id(&id) && !says_little(node))
    });
    let place = match (at, focus) {
      (Some(at), _) => now.tree.nodes[at].place,
      (None, Some(focus)) => tree::from(place_in_sight(focus), now.corner()),
      (None, None) => tree::from(now.window.place, now.corner()),
    };
    let handle = at.map(|at| now.tree.nodes[at].handle).or(focus).unwrap_or(handle);
    self.aimed(now, &now.tree, at, handle, middle(place))
  }

  fn aimed(&self, now: &Now, tree: &Tree, at: Option<usize>, handle: Handle, place: Point) -> Aim {
    let read = self.read.get(&now.window.handle);
    let corner = now.corner();
    let point = Point {
      x: corner.x + place.x,
      y: corner.y + place.y,
    };
    Aim {
      element: at.and_then(|at| read?.elements.get(&tree.nodes[at].control).cloned()),
      control: at.map(|at| tree.nodes[at].as_control()),
      which: at.map(|at| tree.nodes[at].control),
      handle,
      point,
      is_in_sight: at.is_none_or(|at| tree.is_in_front(at, place)) && !now.is_under_a_dialog(handle, point),
      gets_its_click: None,
    }
  }
}

impl Moment {
  fn of(now: &Now) -> Self {
    Self {
      window: now.window.handle,
      popups: popup_places(&now.attached),
      tree: now.tree.clone(),
      tiles: None,
      picture_size: None,
      is_front: now.is_front(),
    }
  }

  fn has_changed_to(&self, now: &Self) -> bool {
    self.tree.has_changed_to(&now.tree) || has_other_pixels(self, now)
  }

  fn place(&self, in_the_picture: Point) -> Option<Point> {
    self
      .tiles
      .as_ref()?
      .place_in_the_window(in_the_picture, self.picture_size?)
  }
}

impl Reading {
  fn put_and_tell_if_some_was_missing(&mut self, first: &First) -> bool {
    let parts = &mut self.window_and_popups;
    let is_there = parts.iter().any(|(handle, _)| *handle == first.window);
    if !is_there && window::is_visible(first.window) {
      parts.push((first.window, first.branch.clone()));
      let place = |handle: &Handle| self.attached.iter().position(|popup| popup == handle);
      parts.sort_by_key(|(handle, _)| place(handle));
    }
    let Some((_, found)) = parts.iter_mut().find(|(handle, _)| *handle == first.window) else {
      return false;
    };
    let Some(at) = found.graft(&first.branch) else {
      return false;
    };
    let is_missing = found.lacks_some(at);
    // By now it can be another row that has the same ID.
    let inside = first
      .inside
      .as_ref()
      .filter(|inside| inside.raws[0].name == found.raws[at].name);
    if let Some(inside) = inside.filter(|_| is_missing) {
      found.replace_if_more_is_known(at, inside.clone());
    }
    is_missing
  }
}

impl Now {
  fn is_front(&self) -> bool {
    is_front(self.window.handle, &self.attached)
  }

  /// It stays in front of the window that it belongs to, also when that one comes to the front.
  fn is_under_a_dialog(&self, handle: Handle, on_the_screen: Point) -> bool {
    let is_in_a_popup = root(handle).is_some_and(|root| root != self.window.handle);
    let mut dialogs = whose::dialogs_before(self.window.handle).into_iter();
    !is_in_a_popup && dialogs.any(|dialog| tree::is_in(on_the_screen, place_in_sight(dialog)))
  }

  fn corner(&self) -> Point {
    let Area { x, y, .. } = self.window.place;
    Point { x, y }
  }

  fn handle_at(&self, place: Point) -> Option<Handle> {
    let all = self.attached.iter().copied().chain(iter::once(self.window.handle));
    let is_there = |handle: &Handle| tree::is_in(place, tree::from(place_in_sight(*handle), self.corner()));
    all.into_iter().find(is_there)
  }
}

fn sought_at(then: &Moment, at: Point) -> Option<Sought> {
  let there = then.tree.innermost_front_first(then.place(at)?);
  let at = *there.first()?;
  let control = |at: usize| then.tree.nodes[at].control;
  Some(match row_of(&then.tree, at) {
    Some(row) => Sought::WithAllInside(control(row)),
    None => Sought::Alone(control(at)),
  })
}

fn is_front(window: Handle, attached: &[Handle]) -> bool {
  window::front().is_some_and(|front| front == window || attached.contains(&front))
}

fn focus_inside(window: Handle, attached: &[Handle]) -> Option<Handle> {
  let focus = window::keyboard_in(window::thread_of(window))?.focus?;
  let root = root(focus)?;
  (root == window || attached.contains(&root)).then_some(focus)
}

fn nobody() -> Who {
  Who {
    agent: String::new(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

struct Next {
  which: usize,
  part: usize,
  raw: usize,
}

/// The one that was asked for last, for the time can end, but before it whatever contains it: read afterwards, that would take
/// its place.
fn next_inside(parts: &[(Handle, Found)], those: &[Known]) -> Option<Next> {
  let place = |known: &Known| {
    let mut parts = parts.iter().enumerate();
    parts.find_map(|(part, (_, found))| Some((part, found.raws.iter().position(|raw| known.is(raw))?)))
  };
  let places: Vec<_> = those.iter().map(place).collect();
  let (part, last) = places.iter().rev().flatten().next().copied()?;
  let raws = &parts[part].1.raws;
  let with_all_around = iter::successors(Some(last), |at| raws[*at].parent);
  let wanted = with_all_around.filter_map(|raw| {
    let which = places.iter().position(|place| *place == Some((part, raw)))?;
    Some(Next { which, part, raw })
  });
  wanted.last()
}

/// Without what contains it, it is not found again.
fn put_last(looked_inside: &mut Vec<Known>, around: &[Known], new: Known) {
  looked_inside.retain(|known| *known != new);
  looked_inside.sort_by_key(|known| around.contains(known));
  let others = looked_inside.iter().filter(|known| !around.contains(known)).count();
  let too_many = (looked_inside.len() + 1).saturating_sub(MOST_LOOKED_INSIDE);
  looked_inside.drain(..too_many.min(others));
  looked_inside.push(new);
}

fn part(handle: Handle, raws: &[tree::Raw]) -> Part<'_> {
  Part {
    handle,
    place: place_in_sight(handle),
    raws,
    knows_what_is_offscreen: whose::is_all_on_the_screen(handle),
  }
}

fn has_a_page(found: &Found) -> bool {
  let is_page = |raw: &tree::Raw| raw.kind == UIA_DocumentControlTypeId.0;
  found
    .raws
    .iter()
    .any(|raw| raw.parent.is_some_and(|parent| is_page(&found.raws[parent])))
}

fn popup_places(attached: &[Handle]) -> Vec<(Handle, Area)> {
  attached.iter().map(|&popup| (popup, place_in_sight(popup))).collect()
}

fn dialogs_before(window: &Window) -> Vec<String> {
  let mut before = whose::dialogs_before(window.handle);
  before.retain(|other| whose::is_of(&window.app, *other));
  before.into_iter().map(whose::title).collect()
}

fn popups(window: &Window) -> Result<Vec<Handle>, Trouble> {
  if !window::is_visible(window.handle) || !whose::is_of(&window.app, window.handle) {
    return Err(Trouble::Closed);
  }
  let mut attached = whose::popups_front_first(window.handle);
  attached.retain(|popup| whose::is_of(&window.app, *popup));
  Ok(attached)
}

fn has_other_pixels(then: &Moment, now: &Moment) -> bool {
  match (&then.tiles, &now.tiles) {
    (Some(then), Some(now)) => then.differ(now),
    _ => false,
  }
}

fn is_not_there(tree: &Tree, number: Option<u32>) -> Trouble {
  let number = number.unwrap_or_default();
  Trouble::Refused(match tree.is_whole() {
    true => format!("There is no control {number} in this window any more. Look again."),
    false => format!(
      "There is no control {number} in what was read of this window, for the app has too many controls, or tells of them too \
       slowly. Look again, and then inside what contains it."
    ),
  })
}

fn says_little(node: &Node) -> bool {
  SAYS_LITTLE.contains(&node.kind) && node.offers.is_empty()
}

fn says_which_it_is(tree: &Tree, at: usize) -> bool {
  let node = &tree.nodes[at];
  if SAYS_WHICH_IT_IS.contains(&node.kind) && (!node.name.is_empty() || node.value.is_some()) {
    return true;
  }
  // What is filled in or scrolls can show something else in the same row.
  let row = row_of(tree, at).filter(|_| !is_filled_in(node) && node.scrolled.is_none());
  row.is_some_and(|row| says_which_row_it_is(tree, row))
}

fn says_which_row_it_is(tree: &Tree, row: usize) -> bool {
  match said_in_a_row(tree, row) {
    Ok(said) => said
      .iter()
      .any(|(_, name, value)| !name.is_empty() || value.is_some_and(|value| !value.is_empty())),
    Err(_) => !tree.nodes[row].name.is_empty(),
  }
}

/// A click on a number goes to the middle, into whatever is there. And if a row says nothing, nobody can tell then that it is
/// another one by now.
fn stands_for_each_point_in_it(tree: &Tree, at: usize) -> bool {
  let node = &tree.nodes[at];
  let is_same_all_over = match is_filled_in(node) {
    // A slider goes to where it is clicked.
    true => node.kind != "slider",
    false => SAME_ALL_OVER.contains(&node.kind) && !node.is_split && !node.offers.contains(&Offer::Scroll),
  };
  let is_in_its_middle = |seen| tree.innermost_front_first(middle(seen)).first() == Some(&at);
  is_same_all_over
    && !node.lacks_some_inside
    && node.seen.is_some_and(is_in_its_middle)
    && row_of(tree, at).is_none_or(|row| says_which_row_it_is(tree, row))
}

fn is_filled_in(node: &Node) -> bool {
  FILLED_IN.contains(&node.kind) || node.kind == "document" && node.offers.contains(&Offer::Set)
}

fn says_the_same(then: &Node, now: &Node, scale: f32) -> Same {
  let is_told = |node: &Node| is_filled_in(node) && node.value.is_some() && !node.value_goes_on;
  if !is_told(then) || !is_told(now) {
    return Same::NotKnown;
  }
  let said = |node: &Node| {
    (
      node.value.clone(),
      node.states_but_for_the_focus().to_owned(),
      node.scrolled,
    )
  };
  match said(then) == said(now) {
    false => Same::No,
    true if now.scrolled.is_some() || has_room_for_all(now, scale) => Same::Yes,
    true => Same::NotKnown,
  }
}

/// Not every app tells how far a text is scrolled. One that has room for all of it cannot be.
fn has_room_for_all(node: &Node, scale: f32) -> bool {
  let text = node.value.as_deref().unwrap_or_default();
  let signs = |line: &str| line.chars().count() as f32 * WIDE_SIGN * scale;
  let lines: f32 = text
    .lines()
    .map(|line| (signs(line) / node.place.width.max(1) as f32).ceil().max(1.0))
    .sum();
  let can_have_lines = ["field", "document"].contains(&node.kind);
  !can_have_lines || lines <= 1.0 || lines * HIGH_LINE * scale <= node.place.height as f32
}

fn row_of(tree: &Tree, node: usize) -> Option<usize> {
  let mut around = iter::once(node).chain(tree.above(node));
  around.find(|at| is_row(&tree.nodes[*at]))
}

/// Lists use the same controls again for other rows, and in some tables the names only count: `Row 0`. So the row has to say
/// the same, as well as what is in it.
fn is_same_place(then: &Tree, before: usize, now: &Tree, at: usize) -> Same {
  let is_same = |before: usize, at: usize| then.nodes[before].is_same_as(&now.nodes[at]);
  let rows = match (row_of(then, before), row_of(now, at)) {
    _ if !is_same(before, at) => return Same::No,
    (None, None) => return Same::Yes,
    (Some(row_before), Some(row)) if is_same(row_before, row) => (row_before, row),
    _ => return Same::No,
  };
  let Node { kind, name, .. } = &now.nodes[rows.1];
  match (said_in_a_row(then, rows.0), said_in_a_row(now, rows.1)) {
    (Ok(before), Ok(now)) if before == now => Same::Yes,
    (Ok(_), Ok(_)) => Same::No,
    (Err(Gap::Unread), _) | (_, Err(Gap::Unread)) => Same::NotKnown,
    // A slow app is asked for the rows, and in the time that is left hardly for what is in each of them.
    _ if NAMED_AFTER_WHAT_IT_HOLDS.contains(kind) && !name.is_empty() => Same::Yes,
    _ => Same::NotKnown,
  }
}

fn has_same_places(then: &Tree, before: &[usize], now: &Tree, at: &[usize]) -> Same {
  let pairs = before.iter().zip(at);
  let mut pairs: Vec<_> = pairs
    .map(|(before, at)| is_same_place(then, *before, now, *at))
    .collect();
  if before.len() != at.len() {
    pairs.push(Same::No);
  }
  let lacks_some = |tree: &Tree, there: &[usize]| {
    let mut all = there.iter().flat_map(|at| iter::once(*at).chain(tree.above(*at)));
    all.any(|at| tree.nodes[at].lacks_some_inside)
  };
  match pairs.iter().find(|same| **same != Same::Yes) {
    None => Same::Yes,
    // Then the colours have to tell it.
    Some(_) if lacks_some(then, before) || lacks_some(now, at) => Same::NotKnown,
    Some(_) if pairs.contains(&Same::No) => Same::No,
    Some(_) => Same::NotKnown,
  }
}

/// The mouse over a control can give it another name.
fn is_still_in_front(then: &Tree, before: Option<usize>, now: &Tree, at: Option<usize>) -> bool {
  let (Some(before), Some(at)) = (before, at) else {
    return before == at;
  };
  // That the app has told of a button is not enough: it can have been out of sight or in another place.
  let was_there = |gets_it: usize| {
    let mut was_there = iter::once(before).chain(then.above(before));
    was_there.any(|before| now.nodes[gets_it].is_in_place_of(&then.nodes[before]))
  };
  if takes_the_click(now, at).is_some_and(|gets_it| !was_there(gets_it)) {
    return false;
  }
  let (was, is) = (&then.nodes[before], &now.nodes[at]);
  // A text is left out as long as the name of what contains it says the same and nothing else.
  let was_left_out = || {
    let is_in_it = now.above(at).any(|around| now.nodes[around].is_in_place_of(was));
    is_in_it && ["text", "image"].contains(&is.kind) && has(&was.name, &is.name)
  };
  // A list uses its controls again for other rows, and then what it was called is somewhere else by now.
  let has_moved = || {
    let mut others = now.nodes.iter().enumerate().filter(|(other, _)| *other != at);
    others.any(|(_, other)| is.name != was.name && (other.kind, &other.name) == (was.kind, &was.name))
  };
  is.is_in_place_of(was) && !has_moved() || was_left_out()
}

/// Such as a button that a row shows only under the mouse.
fn gets_its_click(tree: &Tree, at: usize) -> Option<usize> {
  let gets_it = takes_the_click(tree, in_front_in_its_middle(tree, at)).filter(|gets_it| *gets_it > at)?;
  let (around, node) = (&tree.nodes[at], &tree.nodes[gets_it]);
  // A list has other rows in its middle each time that it is scrolled.
  let is_data = is_row(node) || node.kind == "cell";
  let is_only_scrolled = is_data && HOLDS_OTHERS.contains(&around.kind) && !takes_a_click(around);
  (!is_only_scrolled).then_some(gets_it)
}

fn in_front_in_its_middle(tree: &Tree, at: usize) -> usize {
  let Node { seen, end, .. } = &tree.nodes[at];
  let there = seen.map(|seen| tree.innermost_front_first(middle(seen)));
  let mut there = there.into_iter().flatten();
  there.find(|there| (at..*end).contains(there)).unwrap_or(at)
}

/// What is in front there is often only the text of a button.
fn takes_the_click(tree: &Tree, front: usize) -> Option<usize> {
  let mut there = iter::once(front).chain(tree.above(front));
  there.find(|at| takes_a_click(&tree.nodes[*at]))
}

/// A slider goes to where it is clicked, and offers only to be set.
fn takes_a_click(node: &Node) -> bool {
  let mut offers = node.offers.iter();
  node.kind == "slider" || offers.any(|offer| !matches!(offer, Offer::Set | Offer::Scroll))
}

/// Not the window itself: whoever looks inside it gets no more of it, and some apps never tell what their page contains.
fn unread_at(tree: &Tree, there: &[usize]) -> Option<usize> {
  let mut all = there.iter().flat_map(|at| iter::once(*at).chain(tree.above(*at)));
  all.find(|at| *at > 0 && tree.nodes[*at].lacks_some_inside)
}

type Said<'a> = (&'static str, &'a str, Option<&'a str>);

#[derive(Debug, PartialEq)]
enum Gap {
  Unread,
  Missing,
}

fn said_in_a_row(tree: &Tree, row: usize) -> Result<Vec<Said<'_>>, Gap> {
  let mut said = Vec::new();
  let mut lacks_some = false;
  let mut at = row;
  while at < tree.nodes[row].end {
    let node = &tree.nodes[at];
    // What is under a branch of a tree are other rows.
    if at != row && is_row(node) {
      at = node.end;
      continue;
    }
    // A field that is filled in, or how far something has come, does not make another row of it.
    let can_change = node.kind != "cell" && !is_row(node) && node.offers.contains(&Offer::Set);
    let value = node
      .value
      .as_deref()
      .filter(|_| !can_change && node.kind != "progress bar");
    if node.is_unread && !can_change {
      return Err(Gap::Unread);
    }
    lacks_some |= node.hides_more();
    said.push((node.kind, &*node.name, value));
    at += 1;
  }
  if lacks_some { Err(Gap::Missing) } else { Ok(said) }
}

/// The lines of a text and the rows of a drawn list often begin alike. So more is compared beside a point than above it, and
/// all of the line where they scroll.
fn around(point: Point, node: Option<&Node>) -> Area {
  let near = Area {
    x: point.x - BESIDE_A_POINT,
    y: point.y - ABOVE_A_POINT,
    width: 2 * BESIDE_A_POINT,
    height: 2 * ABOVE_A_POINT,
  };
  let Some((node, seen)) = node.and_then(|node| Some((node, node.seen?))) else {
    return near;
  };
  let has_lines = node.offers.contains(&Offer::Set) || node.offers.contains(&Offer::Scroll);
  let line = Area {
    y: near.y,
    height: near.height,
    ..seen
  };
  tree::common(if has_lines { line } else { near }, seen).unwrap_or(near)
}

fn in_the_middle(tree: &Tree, at: usize) -> Point {
  middle(tree.nodes[at].seen.unwrap_or(tree.nodes[at].place))
}

fn middle(area: Area) -> Point {
  Point {
    x: area.x + area.width / 2,
    y: area.y + area.height / 2,
  }
}

#[cfg(test)]
#[allow(dead_code, reason = "the tests in `tests/all` use more of it")]
#[path = "../../tests/all/hands_look/apart.rs"]
mod apart;

#[cfg(test)]
mod tests {
  use std::env;
  use std::sync::atomic::{AtomicIsize, Ordering};
  use std::sync::mpsc;

  use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
  use windows::Win32::System::Com::CoIncrementMTAUsage;
  use windows::Win32::UI::Accessibility::*;
  use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
  use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
  use windows::Win32::UI::WindowsAndMessaging::*;
  use windows::core::{HSTRING, PCWSTR, w};

  use super::tree::tests::{raws, tree};
  use super::*;
  use crate::hands::{Largest, Program, Why};

  const MINUTE: Duration = Duration::from_secs(60);
  /// A computer that builds something else beside the tests makes every app slow.
  const PATIENT: Limits = Limits {
    controls: 14,
    at_once: MINUTE,
    one_by_one: MINUTE,
    whole_reading: MINUTE,
    slow_for: MINUTE,
  };

  static LIST: AtomicIsize = AtomicIsize::new(0);

  unsafe extern "system" fn answers_slowly(list: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    // SAFETY: the number is what Windows gave for a list before, and it calls this with a list of ours.
    unsafe {
      if message == WM_APP {
        thread::sleep(Duration::from_millis(first.0 as u64));
      }
      if message == LB_GETTEXT || message == LB_GETTEXTLEN {
        thread::sleep(Duration::from_millis(GetWindowLongPtrW(list, GWLP_USERDATA) as u64));
      }
      let usual = std::mem::transmute::<isize, WNDPROC>(LIST.load(Ordering::Relaxed));
      CallWindowProcW(usual, list, message, first, second)
    }
  }

  fn send(window: Handle, message: u32, text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: the window belongs to a thread of this process that answers, and the text is there until it has.
    unsafe {
      SendMessageW(
        window.into(),
        message,
        Some(WPARAM(0)),
        Some(LPARAM(text.as_ptr() as isize)),
      )
    };
  }

  fn tell(window: Handle, message: u32, what: usize) {
    // SAFETY: the window belongs to a thread of this process that answers.
    unsafe { SendMessageW(window.into(), message, Some(WPARAM(what)), None) };
  }

  fn keep_busy(list: Handle, takes: Duration) {
    // SAFETY: the message says only a number.
    unsafe { PostMessageW(Some(list.into()), WM_APP, WPARAM(takes.as_millis() as usize), LPARAM(0)) }.unwrap();
  }

  fn child(parent: Handle, class: PCWSTR, text: &str, style: WINDOW_STYLE, place: [i32; 4]) -> Handle {
    let (style, [x, y, width, height]) = (style | WS_CHILD | WS_VISIBLE, place);
    let (text, more, parent) = (HSTRING::from(text), WINDOW_EX_STYLE(0), Some(parent.into()));
    // SAFETY: all that is pointed to outlives the call.
    let child = unsafe { CreateWindowExW(more, class, &text, style, x, y, width, height, parent, None, None, None) };
    child.unwrap().into()
  }

  fn show(window: Handle, how: SHOW_WINDOW_CMD) {
    // SAFETY: the window belongs to this process.
    let _ = unsafe { ShowWindow(window.into(), how) };
  }

  fn window_with<T: Send + 'static>(fill: impl FnOnce(Handle) -> T + Send + 'static) -> (Window, T) {
    // SAFETY: this process has asked nothing of Windows yet that would depend on it.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.unwrap();
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
      // SAFETY: all that is pointed to outlives the calls.
      unsafe {
        let (style, more) = (WS_POPUP | WS_CLIPCHILDREN, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW);
        let [class, title] = [w!("STATIC"), w!("lists")];
        let window = CreateWindowExW(more, class, title, style, 100, 100, 400, 500, None, None, None, None);
        let window = window.unwrap();
        let filled = fill(window.into());
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        tell.send((Handle::from(window), filled)).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
          DispatchMessageW(&message);
        }
      }
    });
    let (handle, filled) = told.recv().unwrap();
    (test_window(handle), filled)
  }

  fn test_window(handle: Handle) -> Window {
    let app = App {
      name: "Test".into(),
      program: Program::File(whose::real_path(&env::current_exe().unwrap())),
      signer: None,
    };
    whose::window(handle, &app)
  }

  fn window_with_lists(all: &'static [(&'static str, usize)]) -> (Window, Vec<Handle>) {
    window_with(move |window| add_lists(window, all))
  }

  fn add_lists(window: Handle, all: &[(&str, usize)]) -> Vec<Handle> {
    let page = child(window, w!("STATIC"), "Page", WS_CLIPCHILDREN, [0, 0, 400, 400]);
    let lists = all.iter().zip(0..).map(|((name, rows), at)| {
      child(page, w!("STATIC"), name, WINDOW_STYLE(0), [0, at * 100, 80, 20]);
      let style = WINDOW_STYLE(WS_VSCROLL.0);
      let list = child(page, w!("LISTBOX"), "", style, [80, at * 100, 200, 90]);
      for row in 1..=*rows {
        send(list, LB_ADDSTRING, &format!("{name} {row}"));
      }
      let own = answers_slowly as *const () as isize;
      // SAFETY: the list belongs to this thread, and what was there before is still called.
      unsafe {
        LIST.store(GetWindowLongPtrW(list.into(), GWLP_WNDPROC), Ordering::Relaxed);
        SetWindowLongPtrW(list.into(), GWLP_WNDPROC, own);
      }
      list
    });
    lists.collect()
  }

  fn tell_the_rows_slowly(lists: &[Handle], takes: Duration) {
    for list in lists {
      // SAFETY: only a number is kept with the list.
      unsafe { SetWindowLongPtrW((*list).into(), GWLP_USERDATA, takes.as_millis() as isize) };
    }
  }

  struct Looking {
    eyes: Eyes,
    window: Window,
  }

  impl Looking {
    fn new(window: Window) -> Self {
      // SAFETY: it lasts as long as the program.
      unsafe { CoIncrementMTAUsage() }.unwrap();
      let eyes = Eyes::new(PATIENT).unwrap();
      let mut looking = Self { eyes, window };
      let began = Instant::now();
      loop {
        let mark = looking.mark();
        thread::sleep(Duration::from_millis(100));
        if !looking.has_changed(mark) {
          return looking;
        }
        assert!(began.elapsed() < MINUTE, "the window is still drawn");
      }
    }

    fn until_it_answers<T>(&mut self, ask: impl Fn(&mut Eyes, &Window) -> Result<T, Trouble>) -> Result<T, Trouble> {
      let began = Instant::now();
      loop {
        match ask(&mut self.eyes, &self.window) {
          Err(Trouble::Hangs { .. }) if began.elapsed() < MINUTE => {}
          answer => return answer,
        }
      }
    }

    fn number(&mut self, name: &str) -> Option<u32> {
      let handle = self.window.handle;
      let mut tree = (*self.eyes.read[&handle].tree).clone();
      let at = tree.nodes.iter().position(|node| node.name == name)?;
      self.eyes.numbers.give(&nobody(), handle, &mut tree, None);
      Some(tree.nodes[at].number)
    }

    fn see(&mut self, wanted: &Wanted) -> Seen {
      self.until_it_answers(|eyes, window| eyes.look(window, wanted)).unwrap()
    }

    fn look(&mut self, inside: Option<u32>) -> Seen {
      self.see(&Wanted {
        inside,
        ..Wanted::default()
      })
    }

    fn look_with_a_picture(&mut self) -> Seen {
      let largest = Largest {
        side: 4000,
        pixels: 16_000_000,
      };
      self.see(&Wanted {
        picture: Some(largest),
        ..Wanted::default()
      })
    }

    /// More than the app takes for the rows of a quick list, and less than for those of a slow one.
    fn has_little_time(&mut self, slow: &[Handle]) {
      self.eyes.asker.limits.whole_reading = Duration::from_secs(2);
      tell_the_rows_slowly(slow, Duration::from_millis(150));
    }

    /// The computer can be too slow for it once, but not each time.
    fn although_busy<T>(&mut self, list: Handle, ask: impl Fn(&mut Self) -> Result<T, String>) -> T {
      let began = Instant::now();
      loop {
        keep_busy(list, self.eyes.asker.limits.whole_reading * 3 / 4);
        match ask(self) {
          Ok(answer) => return answer,
          Err(why) => assert!(began.elapsed() < MINUTE / 2, "{why}"),
        }
      }
    }

    fn is_slow_from_now_on(&mut self) {
      let spells = self.eyes.slow.entry(self.window.handle).or_default();
      spells.controls = Spell::after(None, true, self.eyes.asker.limits.slow_for);
    }

    fn forget_the_elements(&mut self) {
      let read = self.eyes.read.get_mut(&self.window.handle);
      read.unwrap().elements.clear();
    }

    fn look_inside(&mut self, name: &str) -> Seen {
      let number = self.number(name);
      assert!(number.is_some(), "there is no {name}");
      self.look(number)
    }

    fn since(&mut self, seen: &Seen) -> String {
      let since = self.until_it_answers(|eyes, window| eyes.since(window, Some(seen.mark)));
      text::changes(&seen.tree, &since.unwrap().tree, &HashMap::new(), 6000)
    }

    fn mark(&mut self) -> Mark {
      self.until_it_answers(|eyes, window| eyes.mark(window)).unwrap()
    }

    fn tree_within(&mut self, time: Duration) -> Rc<Tree> {
      self.eyes.asker.limits.whole_reading = time;
      self.until_it_answers(|eyes, window| eyes.glance(window)).unwrap().tree
    }

    fn settles(&mut self) {
      let before = self.mark();
      let mut looks = 0;
      let rested = &mut |_, _| {
        looks += 1;
        Ok(looks == 2)
      };
      self.eyes.watch_until(&self.window, Some(before), rested).unwrap();
    }

    fn has_changed(&mut self, since: Mark) -> bool {
      self
        .until_it_answers(|eyes, window| eyes.has_changed(window, since))
        .unwrap()
    }

    fn aim(&mut self, target: Target) -> Result<Aim, Trouble> {
      self.until_it_answers(|eyes, window| eyes.aim(window, target))
    }

    fn aim_at(&mut self, number: u32) -> Result<Aim, Trouble> {
      self.aim(Target::Control(number))
    }
  }

  #[allow(dead_code)]
  mod made {
    use crate as simpleharness_core;
    include!("../../tests/all/hands_look/made.rs");
  }

  #[test]
  fn look_rejects_a_canvas_repaint_during_the_control_read() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_rejects_a_canvas_repaint_during_the_control_read") {
      return;
    }
    let canvas = made::made(|| made::window("canvas", Point { x: 100, y: 100 }, (400, 300), None));
    made::colour(canvas, made::RED);
    let mut looking = Looking::new(test_window(canvas));
    let seen = looking.look_with_a_picture();
    let target = Target::Point {
      at: Point { x: 80, y: 120 },
      seen: seen.mark,
    };
    looking.aim(target).unwrap();
    let tree = looking.eyes.read[&canvas].tree.clone();
    looking.eyes.during_read = Some(Box::new(move || made::colour(canvas, made::GREEN)));
    assert!(matches!(looking.aim(target), Err(Trouble::LooksDifferent(_))));
    assert!(Rc::ptr_eq(&tree, &looking.eyes.read[&canvas].tree));
  }

  #[test]
  fn look_checks_the_button_after_capture_even_when_brought_forward() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_checks_the_button_after_capture_even_when_brought_forward",
    ) {
      return;
    }
    let (window, button) =
      window_with(|window| child(window, w!("BUTTON"), "Save", WINDOW_STYLE(0), [10, 10, 120, 40]));
    let mut looking = Looking::new(window);
    let seen = looking.look_with_a_picture();
    let target = Target::Point {
      seen: seen.mark,
      at: Point { x: 60, y: 30 },
    };
    let (_, then) = looking
      .eyes
      .marks
      .iter_mut()
      .find(|(mark, _)| *mark == seen.mark)
      .unwrap();
    then.is_front = !then.is_front;
    assert_eq!(looking.aim(target).unwrap().control.unwrap().name, "Save");
    looking.eyes.camera.during_capture = Some(Box::new(move || send(button, WM_SETTEXT, "Delete")));
    assert!(looking.aim(target).is_err());
  }

  #[test]
  fn look_never_takes_a_second_picture_after_aiming_at_a_point() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_never_takes_a_second_picture_after_aiming_at_a_point")
    {
      return;
    }
    let (window, _) = window_with(|_| ());
    let mut looking = Looking::new(window);
    let seen = looking.look_with_a_picture();
    let before = looking.eyes.camera.pictures;
    looking
      .aim(Target::Point {
        seen: seen.mark,
        at: Point { x: 100, y: 100 },
      })
      .unwrap();
    assert_eq!(looking.eyes.camera.pictures - before, 1);
  }

  #[allow(dead_code)]
  mod desk {
    use crate as simpleharness_core;
    include!("../../tests/all/hands_act/desk.rs");
  }

  use crate::hands::{Action, Button, Call, Did, Runner, Way, Wish, act};

  struct Granted;
  impl Runner for Granted {
    fn may(&self, _: &Wish) -> Result<(), Trouble> {
      Ok(())
    }
    fn did(&self, _: &Did) {}
    fn does(&self, _: &simpleharness_link::on_screen::Act) {}
    fn is_watched(&self) -> bool {
      false
    }
    fn has_lost_sight(&self) -> bool {
      false
    }
  }

  #[test]
  fn look_never_presses_when_a_mixed_drag_loses_either_frame() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_never_presses_when_a_mixed_drag_loses_either_frame") {
      return;
    }
    let (window, row) = window_with(|window| child(window, w!("STATIC"), "File A", WINDOW_STYLE(0), [10, 70, 120, 40]));
    for from_row in [true, false] {
      for missing in [1, 2] {
        send(row, WM_SETTEXT, "File A");
        let mut looking = Looking::new(window.clone());
        let seen = looking.look_with_a_picture().mark;
        let file = Target::Control(looking.number("File A").unwrap());
        let canvas = Target::Point {
          at: Point { x: 320, y: 360 },
          seen,
        };
        let (from, to) = if from_row { (file, canvas) } else { (canvas, file) };
        let desk = desk::MadeUpDesk::new(window.handle);
        desk.covers(window.handle);
        desk.turns_the_animations_off();
        let call = Call::new(Stop::after(MINUTE), Rc::new(Granted));
        let mut hand = act::begin_on(&call, Box::new(desk.clone()), act::Pace::default()).unwrap();
        let start = looking.eyes.last_place(&window, from).unwrap().1;
        let checked = Rc::new(std::cell::Cell::new(false));
        let (at_start, read) = (desk.clone(), checked.clone());
        looking.eyes.before_pair = Some(Box::new(move |eyes| {
          // The message probe may also check both ends before moving the pointer.
          if read.get() || at_start.is_at() != start {
            return;
          }
          let read = read.clone();
          eyes.camera.fail_at = Some(eyes.camera.pictures + missing);
          eyes.during_read = Some(Box::new(move || {
            if missing == 1 {
              send(row, WM_SETTEXT, "File B");
            }
            read.set(true);
          }));
        }));
        let result = hand.act(&mut looking.eyes, &window, &Action::Drag { from, to });
        assert!(checked.get());
        assert!(looking.eyes.camera.fail_at.is_none());
        assert!(result.is_err(), "from row {from_row}, missing frame {missing}");
        assert!(
          desk
            .sent()
            .iter()
            .flatten()
            .all(|event| matches!(event, act::Event::Move(_)))
        );
      }
    }
  }

  #[test]
  fn look_requires_a_frame_even_when_a_button_comes_to_the_front() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_requires_a_frame_even_when_a_button_comes_to_the_front",
    ) {
      return;
    }
    let (window, _) = window_with(|window| child(window, w!("BUTTON"), "Save", WINDOW_STYLE(0), [10, 10, 120, 40]));
    let mut looking = Looking::new(window);
    let seen = looking.look_with_a_picture().mark;
    let at = Point { x: 60, y: 30 };
    for _ in 0..2 {
      looking.eyes.camera.fail_at = Some(looking.eyes.camera.pictures + 1);
      assert_eq!(looking.aim(Target::Point { at, seen }).unwrap_err(), missing_picture());
      assert!(looking.eyes.aim_mark(&looking.window).is_none());
      let (_, then) = looking.eyes.marks.iter_mut().find(|(mark, _)| *mark == seen).unwrap();
      then.is_front = !then.is_front;
    }
  }

  #[test]
  fn look_reads_controls_at_most_three_times_per_click_even_without_a_reply() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_reads_controls_at_most_three_times_per_click_even_without_a_reply",
    ) {
      return;
    }
    let (window, button) = window_with(|window| {
      child(window, w!("STATIC"), "Start", WINDOW_STYLE(0), [10, 70, 120, 40]);
      child(window, w!("STATIC"), "End", WINDOW_STYLE(0), [160, 70, 120, 40]);
      child(window, w!("BUTTON"), "Keep", WINDOW_STYLE(0), [10, 10, 120, 40])
    });
    let mut looking = Looking::new(window);
    let seen = looking.look_with_a_picture().mark;
    let target = Target::Control(looking.number("Keep").unwrap());
    let [from, to] = ["Start", "End"].map(|name| Target::Control(looking.number(name).unwrap()));
    let Looking { mut eyes, window } = looking;
    let call = Call::new(Stop::after(MINUTE), Rc::new(Granted));
    let desk = desk::MadeUpDesk::new(window.handle);
    desk.covers(button);
    desk.turns_the_animations_off();
    let mut hand = act::begin_on(&call, Box::new(desk.clone()), act::Pace::default()).unwrap();
    for (keys, way, reads) in [("", Way::Message, 2), ("ctrl", Way::Real, 3)] {
      let click = Action::Click {
        target,
        button: Button::Middle,
        times: 1,
        keys: keys.into(),
      };
      let began = Instant::now();
      eyes.readings = 0;
      let done = hand.act(&mut eyes, &window, &click).unwrap();
      assert_eq!(done.way, way);
      assert!(!done.arrived);
      assert!(began.elapsed() >= Duration::from_secs(1));
      assert_eq!(eyes.readings, reads, "{way:?}");
    }
    desk.covers(window.handle);
    for action in [
      Action::Click {
        target: from,
        button: Button::Left,
        times: 1,
        keys: String::new(),
      },
      Action::Drag { from, to },
      Action::Drag {
        from: Target::Point {
          at: Point { x: 70, y: 90 },
          seen,
        },
        to: Target::Point {
          at: Point { x: 220, y: 90 },
          seen,
        },
      },
      Action::Scroll {
        target: to,
        down: 1,
        right: 0,
      },
    ] {
      eyes.readings = 0;
      let done = hand.act(&mut eyes, &window, &action).unwrap();
      assert_eq!(done.way, Way::Real);
      assert!(!done.arrived);
      assert_eq!(eyes.readings, 3, "{action:?}");
    }
    assert!(!desk.sent().is_empty());

    let owner = window.handle;
    let popup = made::made(move || made::popup(owner, Point { x: 150, y: 360 }));
    made::colour(popup, made::BLUE);
    assert_eq!(popups(&window).unwrap(), [popup]);
    let mut looking = Looking { eyes, window };
    let seen = looking.look_with_a_picture().mark;
    let [from, to] = ["Start", "End"].map(|name| Target::Control(looking.number(name).unwrap()));
    let Looking { mut eyes, window } = looking;
    for action in [
      Action::Drag { from, to },
      Action::Drag {
        from: Target::Point {
          at: Point { x: 70, y: 90 },
          seen,
        },
        to: Target::Point {
          at: Point { x: 220, y: 90 },
          seen,
        },
      },
      Action::Scroll {
        target: to,
        down: 1,
        right: 0,
      },
    ] {
      eyes.readings = 0;
      let done = hand.act(&mut eyes, &window, &action).unwrap();
      assert_eq!(done.way, Way::Real);
      assert!(!done.arrived);
      assert_eq!(eyes.readings, 3, "{action:?} with popup");
      assert_eq!(popups(&window).unwrap(), [popup]);
    }
    assert!(eyes.for_hover(&window, from).is_some());
    eyes.camera.during_capture = Some(Box::new(move || made::colour(popup, made::GREEN)));
    assert!(eyes.for_hover(&window, from).is_none());
    made::colour(popup, made::BLUE);
    made::move_to(popup, 160, 360);
    assert!(eyes.for_hover(&window, from).is_none());
  }

  #[test]
  fn look_does_not_read_again_what_was_read_when_the_window_had_just_settled() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_does_not_read_again_what_was_read_when_the_window_had_just_settled",
    ) {
      return;
    }
    let (window, _) = window_with_lists(&[("Few", 4)]);
    let mut looking = Looking::new(window);
    let reads = |looking: &mut Looking| {
      looking.eyes.readings = 0;
      assert!(looking.look(None).text.contains("Few 4"));
      looking.eyes.readings
    };
    // A busy computer can take longer than that between two lines of this test.
    let is_reused = (0..20).any(|_| {
      looking.settles();
      reads(&mut looking) == 0
    });
    assert!(is_reused);
    looking.settles();
    thread::sleep(STILL_NEW);
    assert_eq!(reads(&mut looking), 1, "too much time has gone by");
    looking.settles();
    send(looking.window.handle, WM_SETTEXT, "another title");
    assert_eq!(reads(&mut looking), 1, "it has another title");
  }

  #[test]
  fn look_reads_only_what_is_near_a_control_if_the_window_is_as_it_had_settled() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_reads_only_what_is_near_a_control_if_the_window_is_as_it_had_settled",
    ) {
      return;
    }
    let (window, lists) = window_with_lists(&[("Few", 4), ("More", 4)]);
    let mut looking = Looking::new(window);
    looking.look(None);
    let target = Target::Control(looking.number("Few 2").unwrap());
    let reads = |looking: &mut Looking| {
      looking.eyes.readings = 0;
      let aim = looking.eyes.aim_at_control(&looking.window, target);
      assert_eq!(aim.unwrap().control.unwrap().name, "Few 2");
      looking.eyes.readings
    };
    looking.settles();
    assert_eq!(reads(&mut looking), 0);
    assert!(looking.eyes.aim_mark(&looking.window).is_some());
    // Something can have been done since then.
    assert_eq!(reads(&mut looking), 1);

    looking.settles();
    show(lists[1], SW_HIDE);
    assert_eq!(reads(&mut looking), 1, "it looks different elsewhere");

    looking.settles();
    let settled = looking.eyes.once_settled.as_mut().unwrap();
    let raws = Rc::make_mut(&mut settled.found)
      .iter_mut()
      .flat_map(|(_, found)| &mut found.raws);
    raws
      .filter(|raw| raw.name == "Few 2")
      .for_each(|raw| raw.is_chosen = !raw.is_chosen);
    assert_eq!(reads(&mut looking), 1, "it is not as it was, and looks the same");
  }

  #[test]
  fn look_reads_more_of_a_part_than_of_a_whole_window() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_reads_more_of_a_part_than_of_a_whole_window") {
      return;
    }
    let (window, _) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 16)]);
    let mut looking = Looking::new(window);
    let whole = looking.look(None);
    assert!(
      whole.text.starts_with("Some of it is missing") && whole.text.contains("`inside`"),
      "{}",
      whole.text
    );
    assert_eq!(whole.tells, Tells::Part);
    let stands = ["First 1", "Third 16"].map(|text| {
      let sought = Some(text.into());
      looking.see(&Wanted {
        sought,
        ..Wanted::default()
      })
    });
    assert_eq!(
      stands.map(|seen| seen.sought),
      [Some(Stands::InSight), Some(Stands::NotKnown)]
    );
    let third = looking.number("Third").unwrap();
    let list = format!("{third} list \"Third\"");
    let mut lines = whole.text.lines();
    let is_cut = lines.any(|line| line.contains(&list) && line.contains("not read to its end"));
    assert!(is_cut, "{}", whole.text);

    let of_the_second = looking.look_inside("Second");
    let last = looking.number("Second 6").unwrap();
    assert!(!of_the_second.text.contains("missing"), "{}", of_the_second.text);
    assert_eq!(of_the_second.tells, Tells::All);
    // This one alone has more than are read at once.
    let of_the_third = looking.look(Some(third));
    let note = "Some of what is inside it is missing";
    assert!(of_the_third.text.starts_with(note), "{}", of_the_third.text);
    assert!(looking.number("Third 6").is_some() && looking.number("Third 16").is_none());

    // What was seen in there is still known.
    assert_eq!(looking.since(&of_the_third), "");
    let aim = looking.aim_at(last).unwrap();
    assert!(!aim.is_in_sight && aim.element.is_some());
    assert_eq!(aim.control.unwrap().name, "Second 6");
  }

  #[test]
  fn look_inside_what_is_around_a_part_takes_nothing_of_it_away() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_inside_what_is_around_a_part_takes_nothing_of_it_away")
    {
      return;
    }
    let (window, _) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 16)]);
    let mut looking = Looking::new(window);
    looking.look(None);
    looking.look_inside("Second");
    let last = looking.number("Second 6").unwrap();
    for around in ["lists", "Page"] {
      let wider = looking.look_inside(around);
      assert!(wider.text.starts_with("Some of what is inside"), "{}", wider.text);
      assert!(looking.aim_at(last).is_ok(), "{around}");
      let again = looking.look_inside("Second");
      assert!(
        !again.text.contains("missing") && again.text.contains("\"Second 6\""),
        "{around}:\n{}",
        again.text
      );
      assert!(looking.aim_at(last).is_ok(), "{around}");
    }
  }

  #[test]
  fn look_says_where_a_control_is_that_is_no_longer_read() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_says_where_a_control_is_that_is_no_longer_read") {
      return;
    }
    let lists = &[("Long", 12), ("First", 6), ("Second", 6), ("Third", 6), ("Fourth", 6)];
    let mut looking = Looking::new(window_with_lists(lists).0);
    looking.look(None);
    let first = looking.look_inside("First");
    let last = looking.number("First 6").unwrap();
    // The one that was asked for again stays longer than the one after it.
    for name in ["Second", "Third", "First", "Fourth"] {
      let seen = looking.look_inside(name);
      assert!(!seen.text.contains("missing"), "{}", seen.text);
    }
    looking.mark();
    assert!(looking.number("First 6").is_some() && looking.number("Second 6").is_none());
    for name in ["Second", "Third"] {
      looking.look_inside(name);
    }
    looking.mark();
    assert!(looking.number("First 6").is_none());
    assert!(looking.aim_at(last).is_ok());
    looking.forget_the_elements();
    // Nothing of that can have changed: we have only stopped asking for it.
    let trouble = looking.aim_at(last).unwrap_err().to_string();
    assert!(
      trouble.contains("it is not in what could be read of this window"),
      "{trouble}"
    );
    let since = looking.since(&first);
    assert!(
      since.contains("not read to its end") && !since.contains("Gone"),
      "{since}"
    );
    let in_the_third = looking.number("Third 6").unwrap();
    looking.look(None);
    assert!(looking.aim_at(in_the_third).is_ok());
    let first = looking.look_inside("First");
    assert!(!first.text.contains("missing"), "{}", first.text);
    // Another one is not read any more for that.
    looking.look(None);
    assert!(looking.aim_at(last).is_ok());
  }

  #[test]
  fn look_ends_with_the_call_however_slow_the_app_is() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_ends_with_the_call_however_slow_the_app_is") {
      return;
    }
    let (window, lists) = window_with_lists(&[("First", 40)]);
    let mut looking = Looking::new(window);
    let seen = looking.look(None).mark;
    let target = Target::Control(looking.number("First 2").unwrap());
    // To hear all of them takes 40 seconds.
    tell_the_rows_slowly(&lists, Duration::from_secs(1));
    let Looking { eyes, window } = &mut looking;
    type Ask<'a> = &'a dyn Fn(&mut Eyes, &Window) -> Result<(), Trouble>;
    let asks: [Ask; 7] = [
      &|eyes, window| eyes.look(window, &Wanted::default()).map(drop),
      &|eyes, window| eyes.since(window, Some(seen)).map(drop),
      &|eyes, window| eyes.mark(window).map(drop),
      &|eyes, window| eyes.has_changed(window, seen).map(drop),
      &|eyes, window| eyes.has_moved(window).map(drop),
      &|eyes, window| eyes.aim(window, target).map(drop),
      &|eyes, _| eyes.ask_for_apps(|_| thread::sleep(MINUTE)),
    ];
    for (at, ask) in asks.iter().enumerate() {
      eyes.works_for(&nobody(), &Stop::after(Duration::from_millis(300)), true);
      let began = Instant::now();
      assert_eq!(ask(eyes, window), Err(Trouble::Stopped(Why::Late)), "{at}");
      assert!(began.elapsed() < Duration::from_secs(8), "{at}: {:?}", began.elapsed());
    }
    // It is no slow app for that, and what was known of it before is still known.
    assert!(!eyes.slow(window.handle).controls);
    tell_the_rows_slowly(&lists, Duration::ZERO);
    looking.eyes.works_for(&nobody(), &Stop::never(), true);
    assert!(looking.aim(target).is_ok());
  }

  #[test]
  fn look_tells_all_again_once_an_app_is_no_longer_busy() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_tells_all_again_once_an_app_is_no_longer_busy") {
      return;
    }
    // Nothing in it has a value, for those are read in the same time as the steps.
    let (window, _) = window_with(|window| child(window, w!("BUTTON"), "Save", WINDOW_STYLE(0), [10, 10, 80, 24]));
    let mut looking = Looking::new(window);
    looking.eyes.asker.limits = Limits {
      // With all of the time for one question there would be none left for the others, and it would not be asked.
      at_once: MINUTE / 2,
      // So it is in a large window: step by step it comes nowhere near its end.
      one_by_one: Duration::ZERO,
      slow_for: Duration::from_secs(5),
      ..PATIENT
    };
    looking.is_slow_from_now_on();
    assert_eq!(looking.look(None).tells, Tells::Part);
    let began = Instant::now();
    while looking.look(None).tells != Tells::All {
      assert!(began.elapsed() < MINUTE, "it stays slow for good");
      thread::sleep(Duration::from_millis(100));
    }
  }

  #[test]
  fn look_asks_an_app_that_is_slow_for_good_less_and_less() {
    let long_ago = |lasts| {
      let since = Instant::now().checked_sub(MINUTE).unwrap();
      Some(Spell { since, lasts })
    };
    let [first, second] = [1, 2].map(Duration::from_secs);
    let lasts = |last, is_slow| Spell::after(last, is_slow, first).map(|spell| spell.lasts);
    assert_eq!([lasts(None, false), lasts(None, true)], [None, Some(first)]);
    assert_eq!(lasts(long_ago(first), true), Some(second));
    assert_eq!(lasts(long_ago(second), false), None);
    // It is asked step by step then, and to be quick at that says nothing.
    assert_eq!(lasts(long_ago(2 * MINUTE), false), Some(2 * MINUTE));
  }

  #[test]
  fn look_waits_as_long_for_an_app_as_an_action_does() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_waits_as_long_for_an_app_as_an_action_does") {
      return;
    }
    let (window, lists) = window_with_lists(&[("First", 1)]);
    let mut looking = Looking::new(window);
    keep_busy(lists[0], patience::LONGEST_ANSWER * 7 / 10);
    let Looking { eyes, window } = &mut looking;
    assert!(eyes.mark(window).is_ok());
  }

  fn nowhere() -> Window {
    // SAFETY: it lasts as long as the program.
    unsafe { CoIncrementMTAUsage() }.unwrap();
    let app = App {
      name: "Test".into(),
      program: Program::File(String::new()),
      signer: None,
    };
    whose::window(Handle(0), &app)
  }

  #[test]
  fn look_loses_no_mark_that_somebody_holds() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_loses_no_mark_that_somebody_holds") {
      return;
    }
    let window = nowhere();
    let mut eyes = Eyes::new(PATIENT).unwrap();
    let new = |eyes: &mut Eyes| {
      let now = Now {
        window: window.clone(),
        tree: Rc::default(),
        attached: Vec::new(),
      };
      eyes.keep(Moment::of(&now))
    };
    let [told, picture, other] = [(); 3].map(|()| new(&mut eyes));
    eyes.hold([told, picture].into());
    for _ in 0..2 * MOST_MARKS {
      new(&mut eyes);
    }
    let is_known = |eyes: &mut Eyes, mark| eyes.then(&window, mark).is_ok();
    assert_eq!(
      [told, picture, other].map(|mark| is_known(&mut eyes, mark)),
      [true, true, false]
    );

    let mut held: HashSet<_> = [told].into();
    for _ in 0..2 * MOST_MARKS {
      held.insert(new(&mut eyes));
      eyes.hold(held.clone());
    }
    assert!(!is_known(&mut eyes, told) && eyes.marks.len() <= 2 * MOST_MARKS);
  }

  #[test]
  fn look_ends_in_time_however_much_was_looked_inside() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_ends_in_time_however_much_was_looked_inside") {
      return;
    }
    let (window, lists) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 6)]);
    let mut looking = Looking::new(window);
    let mut seen = looking.look(None);
    for name in ["First", "Second", "Third"] {
      seen = looking.look_inside(name);
    }
    let (third, last) = (looking.number("Third").unwrap(), looking.number("Third 6").unwrap());
    assert!(looking.aim_at(last).is_ok());

    looking.eyes.asker.limits.whole_reading = Duration::from_millis(300);
    tell_the_rows_slowly(&lists, Duration::from_millis(60));
    looking.forget_the_elements();
    let trouble = looking.aim_at(last).unwrap_err().to_string();
    assert!(trouble.contains("in what could be read of this window"), "{trouble}");
    // Not the pictures: the lists are drawn by the same thread that tells of their rows so slowly.
    for (first, second) in [(300, 300), (300, 40), (40, 300), (120, 220)] {
      let [then, now] = [first, second].map(|time| looking.tree_within(Duration::from_millis(time)));
      assert!(!then.has_changed_to(&now), "{first} ms, {second} ms: {then:?}, {now:?}");
    }
    looking.eyes.asker.limits.whole_reading = Duration::from_millis(300);
    let lost = looking.since(&seen);
    assert!(lost.contains("not read to its end") && !lost.contains("Gone"), "{lost}");

    looking.eyes.asker.limits = PATIENT;
    tell_the_rows_slowly(&lists, Duration::ZERO);
    let third = looking.look(Some(third));
    assert!(!third.text.contains("missing"), "{}", third.text);
    assert!(looking.aim_at(last).is_ok());
  }

  #[test]
  fn look_comes_to_what_was_asked_for_before_the_time_is_over() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_comes_to_what_was_asked_for_before_the_time_is_over") {
      return;
    }
    let (window, lists) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 6)]);
    let mut looking = Looking::new(window);
    looking.look(None);
    looking.look_inside("Page");
    let list = looking.number("Second").unwrap();
    looking.has_little_time(&lists[..1]);
    let second = looking.although_busy(lists[0], |looking| {
      let began = Instant::now();
      let seen = looking.look(Some(list));
      assert!(began.elapsed() > looking.eyes.asker.limits.whole_reading);
      match seen.text.contains("missing") {
        true => Err(seen.text),
        false => Ok(seen),
      }
    });
    assert!(second.text.contains("\"Second 6\""), "{}", second.text);
    let last = looking.number("Second 6").unwrap();
    let aim = looking.although_busy(lists[0], |looking| {
      let aim = looking.aim_at(last);
      aim.map_err(|trouble| trouble.to_string())
    });
    assert_eq!(aim.control.unwrap().name, "Second 6");

    // Now the list itself is not found either, nor by what is asked several times a second.
    tell_the_rows_slowly(&lists, Duration::ZERO);
    looking.eyes.asker.limits = Limits { controls: 4, ..PATIENT };
    looking.is_slow_from_now_on();
    looking.mark();
    assert!(looking.number("Second").is_none() && looking.number("Second 6").is_none());
    let row = looking.look(Some(last));
    let line = format!("{last} list item \"Second 6\" out of sight\n");
    assert!(row.text.ends_with(&line), "{}", row.text);
    looking.mark();
    let aim = looking.aim_at(last).unwrap();
    assert!(!aim.is_in_sight);
    assert_eq!(aim.control.unwrap().name, "Second 6");
    looking.mark();
    assert!(looking.look(Some(list)).text.contains("\"Second 1\""));

    tell(lists[1], LB_DELETESTRING, 5);
    looking.eyes.asker.limits = PATIENT;
    assert!(matches!(looking.aim_at(last).unwrap_err(), Trouble::Renumbered(_)));
  }

  #[test]
  fn look_comes_to_a_menu_when_the_window_takes_all_the_time() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_comes_to_a_menu_when_the_window_takes_all_the_time") {
      return;
    }
    let (window, (lists, colours)) = window_with(|window| {
      let style = WINDOW_STYLE(CBS_DROPDOWNLIST as u32);
      let colours = child(window, w!("COMBOBOX"), "", style, [0, 420, 200, 200]);
      for colour in ["Red", "Green", "Blue"] {
        send(colours, CB_ADDSTRING, colour);
      }
      (add_lists(window, &[("First", 6)]), colours)
    });
    let mut looking = Looking::new(window);
    looking.eyes.asker.limits.controls = 100;
    tell(colours, CB_SHOWDROPDOWN, 1);
    looking.look(None);
    let blue = looking.number("Blue").unwrap();
    let handle = looking.aim_at(blue).unwrap().handle;
    assert!(handle != looking.window.handle);

    looking.has_little_time(&lists);
    looking.is_slow_from_now_on();
    let whole = looking.look(None);
    assert!(whole.text.starts_with("Some of it is missing"), "{}", whole.text);
    let name = looking.although_busy(lists[0], |looking| {
      // Its card says now that it was not read to its end, so it can have another number.
      let aim = looking.aim_at(blue).or_else(|_| {
        let by_now = looking.number("Blue").unwrap_or(blue);
        looking.aim_at(by_now)
      });
      let aim = aim.map_err(|trouble| trouble.to_string())?;
      match aim.handle == handle {
        true => Ok(aim.control.unwrap().name),
        false => Err(format!("{:?} instead of {handle:?}", aim.handle)),
      }
    });
    assert_eq!(name, "Blue");
  }

  #[test]
  fn look_knows_what_has_the_focus_also_where_it_reads_no_further() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_knows_what_has_the_focus_also_where_it_reads_no_further",
    ) {
      return;
    }
    let (window, ()) = window_with(|window| {
      add_lists(window, &[("First", 16)]);
      let row = child(window, w!("STATIC"), "Below", WS_CLIPCHILDREN, [0, 400, 400, 90]);
      let inner = child(row, w!("STATIC"), "Inner", WS_CLIPCHILDREN, [0, 0, 400, 90]);
      let word = child(
        inner,
        w!("EDIT"),
        "secret",
        WINDOW_STYLE(ES_PASSWORD as u32),
        [0, 0, 200, 24],
      );
      // SAFETY: the field belongs to this thread.
      unsafe { SetFocus(Some(word.into())) }.unwrap();
    });
    let mut looking = Looking::new(window);
    looking.eyes.asker.limits.controls = 4;
    let seen = looking.look(None);
    assert!(
      seen.controls.iter().all(|control| !control.is_password),
      "{}",
      seen.text
    );
    let aim = looking.aim(Target::Focus).unwrap();
    assert!(aim.element.is_some() && aim.control.unwrap().is_password);
  }

  #[test]
  fn look_remembers_what_contains_the_one_that_was_asked_for() {
    let names = ["a", "b", "c", "page", "d", "e"];
    let all: Vec<_> = names.iter().map(|name| ("", UIA_GroupControlTypeId, *name)).collect();
    let known: Vec<_> = raws(&all)
      .into_iter()
      .map(|raw| tree(vec![raw], &mut Controls::default()).nodes[0].known().unwrap())
      .collect();
    let [a, b, c, page, d, e] = known.try_into().unwrap();
    let mut looked_inside = Vec::new();
    for new in [&page, &a, &b, &c] {
      put_last(&mut looked_inside, &[], new.clone());
    }
    assert_eq!(looked_inside, [a.clone(), b.clone(), c.clone()]);
    put_last(&mut looked_inside, &[], a.clone());
    assert_eq!(looked_inside, [b, c.clone(), a.clone()]);
    put_last(&mut looked_inside, &[], page.clone());
    let around = [page.clone()];
    put_last(&mut looked_inside, &around, d.clone());
    assert_eq!(looked_inside, [a.clone(), page.clone(), d.clone()]);
    put_last(&mut looked_inside, &around, a.clone());
    assert_eq!(looked_inside, [d.clone(), page.clone(), a.clone()]);
    let around = [d.clone(), page.clone(), a.clone()];
    put_last(&mut looked_inside, &around, e.clone());
    assert_eq!(looked_inside, [d, page, a, e]);
  }

  #[test]
  fn look_takes_a_field_for_the_same_that_only_has_another_border_in_front() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_takes_a_field_for_the_same_that_only_has_another_border_in_front",
    ) {
      return;
    }
    let (window, [field, text, list]) = window_with(|window| {
      child(window, w!("STATIC"), "Search", WINDOW_STYLE(0), [10, 10, 80, 24]);
      let field = child(window, w!("EDIT"), "Ada", WINDOW_STYLE(0), [100, 10, 200, 24]);
      let text = child(window, w!("STATIC"), "Ready", WINDOW_STYLE(0), [10, 60, 200, 24]);
      child(window, w!("STATIC"), "Files", WINDOW_STYLE(0), [10, 100, 80, 24]);
      let style = WINDOW_STYLE(LBS_NOINTEGRALHEIGHT as u32);
      let list = child(window, w!("LISTBOX"), "", style, [100, 100, 200, 100]);
      for file in ["a.txt", "b.txt"] {
        send(list, LB_ADDSTRING, file);
      }
      [field, text, list]
    });
    let mut looking = Looking::new(window);
    let seen = looking.look_with_a_picture();
    let [number, ready, files] = ["Search", "Ready", "Files"].map(|name| looking.number(name).unwrap());
    let place = |number: u32| {
      let mut controls = seen.controls.iter();
      controls.find(|control| control.number == number).unwrap().place
    };
    let below_the_files = Point {
      y: place(files).y + place(files).height - 10,
      ..middle(place(files))
    };
    let all = [middle(place(number)), middle(place(ready)), below_the_files];
    let [point, on_the_text, below_the_files] = all.map(|at| Target::Point { at, seen: seen.mark });
    for (point, number) in [(point, number), (on_the_text, ready), (below_the_files, files)] {
      assert_eq!(looking.aim(point).unwrap().control.unwrap().number, number);
    }
    for own in [field, text, list] {
      // SAFETY: all belong to a thread of this process that answers.
      unsafe {
        SetWindowLongPtrW(own.into(), GWL_EXSTYLE, WS_EX_CLIENTEDGE.0 as isize);
        let how = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(own.into(), None, 0, 0, 0, 0, how).unwrap();
      }
    }
    for point in [point, on_the_text, below_the_files] {
      assert_eq!(looking.aim(point).unwrap_err(), looks_different());
    }
    for (mark, moment) in &mut looking.eyes.marks {
      moment.is_front ^= *mark == seen.mark;
    }
    let aim = looking.aim(point).unwrap();
    assert_eq!(aim.control.map(|control| control.number), Some(number));
    // No row says that it is the same, and to look again would show the same again.
    let trouble = looking.aim(on_the_text).unwrap_err();
    assert!(
      matches!(&trouble, Trouble::LooksDifferent(why) if why.contains("number of the text \"Ready\" there instead of a point")),
      "{trouble}"
    );
    // The middle of the list is another place, with something else in it.
    let trouble = looking.aim(below_the_files).unwrap_err();
    assert!(
      matches!(&trouble, Trouble::LooksDifferent(why)
        if why.starts_with("That place looks different") && !why.contains(char::is_numeric)),
      "{trouble}"
    );
    send(field, WM_SETTEXT, "Grace");
    assert_eq!(looking.aim(point).unwrap_err(), looks_different());
  }

  fn looks_different() -> Trouble {
    Trouble::LooksDifferent(Trouble::Changed.to_string())
  }

  #[test]
  fn look_does_not_take_a_button_that_comes_up_in_a_control_for_that_control() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_does_not_take_a_button_that_comes_up_in_a_control_for_that_control",
    ) {
      return;
    }
    let (window, [over_the_middle, beside_it]) = window_with(|window| {
      let tile = child(window, w!("BUTTON"), "Holiday", WS_CLIPCHILDREN, [10, 10, 300, 60]);
      let hidden = |name, place| {
        let button = child(tile, w!("BUTTON"), name, WINDOW_STYLE(0), place);
        show(button, SW_HIDE);
        button
      };
      [hidden("Delete", [100, 10, 100, 40]), hidden("Share", [240, 10, 50, 40])]
    });
    let mut looking = Looking::new(window);
    let seen = looking.look_with_a_picture();
    let number = looking.number("Holiday").unwrap();
    let place = seen.controls.iter().find(|control| control.number == number);
    let point = Target::Point {
      at: middle(place.unwrap().place),
      seen: seen.mark,
    };
    show(beside_it, SW_SHOWNA);
    let trouble = looking.aim_at(number).unwrap_err();
    assert!(
      matches!(&trouble, Trouble::LooksDifferent(why) if why.contains("button \"Share\"")),
      "{trouble}"
    );
    assert_eq!(looking.aim(point).unwrap_err(), looks_different());
    looking.look(None);
    let with_the_other = looking.number("Holiday").unwrap();
    show(over_the_middle, SW_SHOWNA);
    let trouble = looking.aim_at(with_the_other).unwrap_err();
    assert!(
      matches!(&trouble, Trouble::Renumbered(why) if why.contains("button \"Delete\"")),
      "{trouble}"
    );
    assert_eq!(looking.aim(point).unwrap_err(), Trouble::Changed);
    looking.look(None);
    let number = looking.number("Holiday").unwrap();
    let aim = looking.aim_at(number).unwrap();
    assert!(aim.is_in_sight && aim.gets_its_click.is_none() && aim.control.unwrap().number == number);
  }

  #[test]
  fn look_names_what_has_come_to_the_middle_of_a_control_also_after_a_wait() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_names_what_has_come_to_the_middle_of_a_control_also_after_a_wait",
    ) {
      return;
    }
    let (window, buy) = window_with(|window| {
      let tile = child(window, w!("BUTTON"), "Shoe", WS_CLIPCHILDREN, [10, 10, 300, 60]);
      for (name, x) in [("Photo", 5), ("Price", 255)] {
        child(tile, w!("STATIC"), name, WINDOW_STYLE(0), [x, 5, 40, 20]);
      }
      let buy = child(tile, w!("BUTTON"), "Buy now", WINDOW_STYLE(0), [100, 10, 100, 40]);
      show(buy, SW_HIDE);
      for line in 0..45 {
        let place = [10 + 130 * (line / 15), 80 + 25 * (line % 15), 120, 20];
        child(window, w!("STATIC"), &format!("Line {line}"), WINDOW_STYLE(0), place);
      }
      buy
    });
    let mut looking = Looking::new(window);
    looking.eyes.asker.limits.controls = 100;
    looking.look(None);
    let shoe = looking.number("Shoe").unwrap();
    assert_eq!(looking.aim_at(shoe).unwrap().gets_its_click, None);
    show(buy, SW_SHOWNA);
    looking.see(&Wanted {
      sought: Some("Line 1".into()),
      ..Wanted::default()
    });
    let gets_it = looking.aim_at(shoe).unwrap().gets_its_click;
    assert_eq!(gets_it.as_deref(), Some("button \"Buy now\""));
  }

  #[test]
  fn look_gives_a_new_number_to_what_was_not_read_to_its_end() {
    if !apart::on_a_desktop_of_its_own("hands::look::tests::look_gives_a_new_number_to_what_was_not_read_to_its_end") {
      return;
    }
    let (window, ()) = window_with(|window| {
      let tile = child(window, w!("BUTTON"), "Holiday", WS_CLIPCHILDREN, [10, 10, 300, 60]);
      child(tile, w!("BUTTON"), "Open", WINDOW_STYLE(0), [100, 10, 100, 40]);
      for line in 1..14 {
        let place = [10, 80 + 25 * line, 100, 20];
        child(window, w!("STATIC"), &format!("Line {line}"), WINDOW_STYLE(0), place);
      }
    });
    let mut looking = Looking::new(window);
    let seen = looking.look(None);
    let tile = looking.number("Holiday").unwrap();
    assert!(looking.number("Open").is_none(), "{}", seen.text);
    let trouble = looking.aim_at(tile).unwrap_err().to_string();
    let with_all_inside = looking.number("Holiday").unwrap();
    assert!(
      trouble.contains("button \"Open\"") && trouble.contains(&format!("So {tile} is {with_all_inside} now")),
      "{trouble}"
    );
    looking.mark();
    assert!(looking.number("Open").is_none());
    assert_eq!(looking.aim_at(with_all_inside).unwrap().gets_its_click, None);
  }

  #[test]
  fn look_blames_no_colours_where_something_unread_can_have_come() {
    if !apart::on_a_desktop_of_its_own(
      "hands::look::tests::look_blames_no_colours_where_something_unread_can_have_come",
    ) {
      return;
    }
    let (window, lists) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 16)]);
    let mut looking = Looking::new(window);
    let point_in_the_second = |looking: &mut Looking| {
      let seen = looking.look_with_a_picture();
      let mut controls = seen.controls.iter();
      let list = controls.find(|control| control.name == "Second" && control.kind == "list");
      Target::Point {
        at: middle(list.unwrap().place),
        seen: seen.mark,
      }
    };
    let point = point_in_the_second(&mut looking);
    assert!(looking.aim(point).is_ok());
    tell(lists[1], LB_DELETESTRING, 0);
    let trouble = looking.aim(point).unwrap_err();
    let list = looking.number("Second").unwrap();
    assert!(
      matches!(&trouble, Trouble::Refused(why) if why.contains("what the list \"Second\" there contains") && why.contains("Look inside it first")),
      "{trouble}"
    );

    looking.look(Some(list));
    let point = point_in_the_second(&mut looking);
    assert!(looking.aim(point).is_ok());
    // SAFETY: the list belongs to a thread of this process that answers.
    let _ = unsafe { EnableWindow(lists[1].into(), false) };
    assert_eq!(looking.aim(point).unwrap_err(), looks_different());
    tell(lists[1], LB_DELETESTRING, 0);
    assert_eq!(looking.aim(point).unwrap_err(), Trouble::Changed);
  }

  #[test]
  fn look_goes_by_what_a_field_says_only_if_that_is_all_of_it() {
    let of = |kind: UIA_CONTROLTYPE_ID, value: &str, change: &dyn Fn(&mut tree::Raw)| {
      let mut raws = raws(&[("", UIA_WindowControlTypeId, "Notes"), (" ", kind, "Text")]);
      raws[1].value = Some(value.into());
      raws[1].offers = vec![Offer::Set];
      change(&mut raws[1]);
      let tree = tree(raws, &mut Controls::default());
      tree.nodes[1].clone()
    };
    let same = |then: &Node, now: &Node| says_the_same(then, now, 1.0);
    let none = |_: &mut tree::Raw| {};
    let field = |value: &str| of(UIA_EditControlTypeId, value, &none);
    let short = field("Ada");
    let in_front = of(UIA_EditControlTypeId, "Ada", &|raw| raw.has_focus = true);
    assert_eq!([same(&short, &in_front), same(&in_front, &short)], [Same::Yes; 2]);
    assert_eq!(same(&short, &field("Eve")), Same::No);
    let closed = of(UIA_EditControlTypeId, "Ada", &|raw| raw.is_enabled = false);
    assert_eq!(same(&short, &closed), Same::No);

    // It is 100 pixels wide and 20 high.
    let long = field("A text that has no room in this field");
    assert_eq!(same(&long, &long), Same::NotKnown);
    let high = |value: &str| of(UIA_DocumentControlTypeId, value, &|raw| raw.place.height = 100);
    assert_eq!(same(&high("a\nb\nc"), &high("a\nb\nc")), Same::Yes);
    assert_eq!(same(&high(&"a\n".repeat(9)), &high(&"a\n".repeat(9))), Same::NotKnown);
    let scrolled = |down: f64| {
      of(UIA_DocumentControlTypeId, &"a\n".repeat(90), &move |raw| {
        raw.scrolled = Some((None, Some(down)))
      })
    };
    assert_eq!(same(&scrolled(30.1), &scrolled(30.1)), Same::Yes);
    // Both are 30 % in a look.
    assert_eq!(same(&scrolled(30.1), &scrolled(30.2)), Same::No);

    let unread = of(UIA_EditControlTypeId, "Ada", &|raw| {
      raw.value = None;
      raw.is_unread = true;
    });
    let goes_on = of(UIA_EditControlTypeId, "Ada", &|raw| raw.value_goes_on = true);
    let password = of(UIA_EditControlTypeId, "Ada", &|raw| raw.is_password = true);
    // The address of a page says nothing of what is on it.
    let page = of(UIA_DocumentControlTypeId, "http://localhost", &|raw| raw.offers.clear());
    for node in [unread, goes_on, password, page] {
      assert_eq!(same(&node, &node), Same::NotKnown);
    }
    let choice = of(
      UIA_ComboBoxControlTypeId,
      "A choice that has no room in it either",
      &none,
    );
    assert_eq!(same(&choice, &choice), Same::Yes);
  }

  #[test]
  fn look_takes_no_rows_for_the_same_whose_names_only_count() {
    let table = |cells: [&str; 2]| {
      let mut raws = raws(&[
        ("", UIA_WindowControlTypeId, "People"),
        (" ", UIA_TableControlTypeId, "Table"),
        ("  ", UIA_CustomControlTypeId, "Row 0"),
        ("   ", UIA_CustomControlTypeId, "Name Row 0"),
        ("   ", UIA_ProgressBarControlTypeId, "Done"),
        ("   ", UIA_EditControlTypeId, "Note"),
      ]);
      raws[3].value = Some(cells[0].into());
      raws[4].value = Some(cells[1].into());
      raws[5].value = Some(cells[1].into());
      raws[5].offers = vec![Offer::Set];
      raws
    };
    let of = |raws| tree(raws, &mut Controls::default());
    let before = of(table(["Ada", "1"]));
    let is_same = |now: &Tree| [2, 3, 4].map(|at| is_same_place(&before, at, now, at));
    assert_eq!(is_same(&of(table(["Ada", "1"]))), [Same::Yes; 3]);
    assert_eq!(is_same(&of(table(["Grace", "1"]))), [Same::No; 3]);
    // How far something has come, and what is filled in, are not what a row says.
    assert_eq!(is_same(&of(table(["Ada", "2"]))), [Same::Yes; 3]);
    let mut unread = table(["Ada", "1"]);
    unread[3].value = None;
    unread[3].is_unread = true;
    let unread = of(unread);
    assert_eq!(is_same(&unread), [Same::NotKnown; 3]);
    assert_eq!(is_same_place(&unread, 3, &unread, 3), Same::NotKnown);
    let mut cut = table(["Ada", "1"]);
    cut.truncate(3);
    cut[2].lacks_some_inside = true;
    let cut = of(cut);
    assert_eq!(is_same_place(&cut, 2, &cut, 2), Same::NotKnown);
    // The colours can tell it there, but not where another row is known to be.
    let there = |now: &Tree, at: usize| has_same_places(&before, &[3], now, &[at]);
    assert_eq!([there(&cut, 2), there(&unread, 3)], [Same::NotKnown; 2]);
    assert_eq!(there(&of(table(["Grace", "1"])), 3), Same::No);
    assert_eq!(there(&before, 3), Same::Yes);
  }

  #[test]
  fn look_tells_what_has_come_over_a_place_from_what_has_only_changed_there() {
    let mail = |name: &str, change: &dyn Fn(&mut Vec<tree::Raw>)| {
      let mut raws = raws(&[
        ("", UIA_WindowControlTypeId, "Mail"),
        (" ", UIA_ListControlTypeId, "Letters"),
        ("  ", UIA_ListItemControlTypeId, name),
        ("   ", UIA_TextControlTypeId, "Ada"),
        ("   ", UIA_TextControlTypeId, "Monday"),
        ("   ", UIA_ButtonControlTypeId, "Delete"),
      ]);
      raws[5].offers = vec![Offer::Press];
      let row = raws[2].place;
      let part = |x: i32, width: i32| Area {
        x: row.x + x,
        width,
        ..row
      };
      raws[1].place.height = 200;
      raws[3].place = part(0, 30);
      raws[4].place = part(70, 30);
      raws[5].place = raws[4].place;
      change(&mut raws);
      raws
    };
    let mut controls = Controls::default();
    let before = tree(mail("Ada Monday", &|raws| raws.truncate(5)), &mut controls);
    // The name of the row says both texts, until the mouse brings the button.
    assert_eq!(before.nodes.len(), 3);
    let mut under_the_mouse =
      |change: &dyn Fn(&mut Vec<tree::Raw>)| tree(mail("Ada Monday Delete", change), &mut controls);
    let at = |tree: &Tree, x: i32| {
      let y = before.nodes[2].place.y + 5;
      tree.innermost_front_first(Point { x, y }).first().copied()
    };
    let is_still = |now: &Tree| [5, 50, 85].map(|x| is_still_in_front(&before, at(&before, x), now, at(now, x)));
    let in_the_middle = |raws: &mut Vec<tree::Raw>| raws[5].place = raws[2].place;
    let has_come = |now: &Tree| gets_its_click(now, 2).is_some();

    let beside = under_the_mouse(&|_| {});
    assert_eq!((is_still(&beside), has_come(&beside)), ([true, true, false], false));
    let over_all = under_the_mouse(&in_the_middle);
    assert_eq!((is_still(&over_all), has_come(&over_all)), ([false; 3], true));
    // What another text does nobody can tell.
    let text = under_the_mouse(&|raws| {
      raws[2].name = "Ada Monday".into();
      raws[5].kind = UIA_TextControlTypeId.0;
      raws[5].offers.clear();
    });
    assert_eq!(is_still(&text), [true, true, false]);
    assert_eq!(
      [(None, None), (None, Some(2)), (Some(2), None)].map(|(was, is)| is_still_in_front(&before, was, &beside, is)),
      [true, false, false]
    );
  }

  fn album(tile: UIA_CONTROLTYPE_ID, change: impl Fn(&mut Vec<tree::Raw>)) -> Vec<tree::Raw> {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Album"),
      (" ", UIA_ListControlTypeId, "Years"),
      ("  ", UIA_ListItemControlTypeId, "Delete old photos"),
      ("   ", tile, "Holiday"),
      ("    ", UIA_ButtonControlTypeId, ""),
      ("     ", UIA_TextControlTypeId, "Delete"),
    ]);
    let place = raws[3].place;
    raws[1].place.height = 400;
    for raw in &mut raws[2..] {
      raw.place = place;
    }
    raws[2].offers = vec![Offer::Choose];
    raws[4].offers = vec![Offer::Press];
    change(&mut raws);
    raws
  }

  #[test]
  fn look_goes_by_what_gets_the_click_and_not_by_what_is_drawn_in_it() {
    let away = |raws: &mut Vec<tree::Raw>| {
      for raw in &mut raws[4..] {
        raw.place.x += 150;
      }
    };
    let out_of_sight = |raws: &mut Vec<tree::Raw>| {
      for raw in &mut raws[4..] {
        raw.is_offscreen = true;
      }
    };
    type Change<'a> = &'a dyn Fn(&mut Vec<tree::Raw>);
    let changes: [Change; 3] = [&|raws| raws.truncate(4), &away, &out_of_sight];
    let tiles = [
      UIA_ButtonControlTypeId,
      UIA_GroupControlTypeId,
      UIA_CustomControlTypeId,
      UIA_PaneControlTypeId,
    ];
    let cases = tiles
      .iter()
      .flat_map(|tile| (0..changes.len()).map(move |which| (*tile, which)));
    for (tile, which) in cases {
      let case = format!("{} {which}", tile.0);
      let mut controls = Controls::default();
      let before = tree(album(tile, changes[which]), &mut controls);
      let now = tree(album(tile, |_| {}), &mut controls);
      let there = middle(now.nodes[3].seen.unwrap());
      let [front_then, front] = [&before, &now].map(|tree| tree.innermost_front_first(there).first().copied());
      assert_eq!((front_then, front), (Some(3), Some(5)), "{case}");
      assert!(!is_still_in_front(&before, front_then, &now, front), "{case}");
      for around in [2, 3] {
        let gets_it = [&before, &now].map(|tree| gets_its_click(tree, around));
        assert_eq!(gets_it, [None, Some(4)], "{case}");
      }
    }

    // The name of the row had left the text out, and by now it is in a button.
    let mut controls = Controls::default();
    let without_the_tile = |raws: &mut Vec<tree::Raw>| {
      raws.remove(3);
      raws[3].parent = Some(2);
      raws[4].parent = Some(3);
    };
    let row_alone = |raws: &mut Vec<tree::Raw>| raws.truncate(3);
    let before = tree(album(UIA_GroupControlTypeId, row_alone), &mut controls);
    let now = tree(album(UIA_GroupControlTypeId, without_the_tile), &mut controls);
    assert_eq!((before.nodes.len(), now.nodes[4].name.as_str()), (3, "Delete"));
    assert!(!is_still_in_front(&before, Some(2), &now, Some(4)));

    let slider = |raws: &mut Vec<tree::Raw>| {
      raws.truncate(5);
      raws[4].kind = UIA_SliderControlTypeId.0;
      raws[4].offers = vec![Offer::Set];
    };
    let now = tree(album(UIA_GroupControlTypeId, slider), &mut controls);
    assert!(gets_its_click(&now, 3).is_some());
  }

  #[test]
  fn look_lets_a_list_have_other_rows_in_its_middle_but_not_what_is_in_them() {
    let mut controls = Controls::default();
    let in_the_middle_of_the_list = |raws: &mut Vec<tree::Raw>| {
      for raw in &mut raws[2..] {
        raw.place.y += 150;
      }
    };
    let row_alone = |raws: &mut Vec<tree::Raw>| {
      raws.truncate(3);
      in_the_middle_of_the_list(raws);
    };
    let group = UIA_GroupControlTypeId;
    let with_a_row = tree(album(group, row_alone), &mut controls);
    assert_eq!(with_a_row.innermost_front_first(middle(with_a_row.nodes[1].place)), [2]);
    assert_eq!(gets_its_click(&with_a_row, 1), None);
    let with_a_button = tree(album(group, in_the_middle_of_the_list), &mut controls);
    assert_eq!(gets_its_click(&with_a_button, 1), Some(4));
  }

  #[test]
  fn look_knows_a_row_by_its_name_where_what_is_in_it_was_not_read() {
    let files = |name: &str, change: &dyn Fn(&mut Vec<tree::Raw>)| {
      let mut raws = raws(&[
        ("", UIA_WindowControlTypeId, "Files"),
        (" ", UIA_ListControlTypeId, "All"),
        ("  ", UIA_ListItemControlTypeId, name),
        ("   ", UIA_EditControlTypeId, "Size"),
      ]);
      raws[3].value = Some("3 KB".into());
      change(&mut raws);
      tree(raws, &mut Controls::default())
    };
    let file = files("a.txt", &|_| {});
    let without_its_inside = |raws: &mut Vec<tree::Raw>| {
      raws.truncate(3);
      raws[2].lacks_some_inside = true;
    };
    let is_same_file = |now: &Tree| [is_same_place(&file, 2, now, 2), is_same_place(now, 2, &file, 2)];
    assert_eq!(is_same_file(&files("a.txt", &without_its_inside)), [Same::Yes; 2]);
    assert_eq!(is_same_file(&files("b.txt", &without_its_inside)), [Same::No; 2]);
    let unread = |raws: &mut Vec<tree::Raw>| {
      raws[2].lacks_some_inside = true;
      raws[3].value = None;
      raws[3].is_unread = true;
    };
    assert_eq!(is_same_file(&files("a.txt", &unread)), [Same::NotKnown; 2]);
  }

  #[test]
  fn look_lets_only_what_says_which_it_is_have_other_colours() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Shop"),
      (" ", UIA_ButtonControlTypeId, "OK"),
      (" ", UIA_ButtonControlTypeId, ""),
      (" ", UIA_DocumentControlTypeId, "Page"),
      (" ", UIA_TextControlTypeId, "Total"),
      (" ", UIA_ListControlTypeId, "People"),
      ("  ", UIA_ListItemControlTypeId, "Shop.Person"),
      ("   ", UIA_TextControlTypeId, "Ada"),
      ("   ", UIA_ImageControlTypeId, "Photo"),
      ("   ", UIA_ButtonControlTypeId, ""),
      ("   ", UIA_EditControlTypeId, "Note"),
      ("  ", UIA_ListItemControlTypeId, ""),
      ("   ", UIA_TextControlTypeId, "Eve"),
      ("  ", UIA_ListItemControlTypeId, ""),
      ("   ", UIA_ButtonControlTypeId, ""),
    ]);
    raws[10].offers = vec![Offer::Set];
    let tree = tree(raws, &mut Controls::default());
    let says = |at: usize| says_which_it_is(&tree, at);
    let all: Vec<_> = (0..tree.nodes.len()).filter(|at| says(*at)).collect();
    // Of the last row nobody knows which one it is.
    assert_eq!((tree.nodes.len(), all), (15, vec![1, 6, 7, 8, 9, 11, 12]));
  }

  #[test]
  fn look_names_a_number_only_where_a_click_on_it_does_the_same_as_the_point() {
    let shop = [
      ("", UIA_WindowControlTypeId, "Shop"),
      (" ", UIA_ButtonControlTypeId, "OK"),
      (" ", UIA_TextControlTypeId, "Total"),
      (" ", UIA_EditControlTypeId, "Name"),
      (" ", UIA_DocumentControlTypeId, "Letter"),
      (" ", UIA_SliderControlTypeId, "Volume"),
      (" ", UIA_DocumentControlTypeId, "Page"),
      (" ", UIA_PaneControlTypeId, "Map"),
      (" ", UIA_CalendarControlTypeId, "Day"),
      (" ", UIA_TabControlTypeId, "Pages"),
      (" ", UIA_ToolBarControlTypeId, "Tools"),
      (" ", UIA_TableControlTypeId, "People"),
      (" ", UIA_ScrollBarControlTypeId, "Down"),
      (" ", UIA_ListControlTypeId, "Photos"),
      ("  ", UIA_ListItemControlTypeId, ""),
      ("   ", UIA_ButtonControlTypeId, ""),
      ("   ", UIA_EditControlTypeId, ""),
      ("  ", UIA_ListItemControlTypeId, "Ada"),
      ("   ", UIA_EditControlTypeId, "Note"),
    ];
    let named = |change: &dyn Fn(&mut Vec<tree::Raw>)| {
      let mut raws = raws(&shop);
      for at in [3, 4, 5, 16, 18] {
        raws[at].offers = vec![Offer::Set];
      }
      for at in [4, 6, 7] {
        raws[at].offers.push(Offer::Scroll);
      }
      change(&mut raws);
      let tree = tree(raws, &mut Controls::default());
      assert_eq!(tree.nodes.len(), shop.len());
      let mut named = Vec::new();
      for (at, node) in tree.nodes.iter().enumerate() {
        if stands_for_each_point_in_it(&tree, at) {
          named.push(node.name.clone());
        }
      }
      named
    };
    assert_eq!(named(&|_| {}), ["OK", "Total", "Name", "Letter", "Note"]);
    let with_links_in_the_middle = |raws: &mut Vec<tree::Raw>| {
      for (link, around) in [(8, 2), (9, 4)] {
        raws[link].kind = UIA_HyperlinkControlTypeId.0;
        raws[link].parent = Some(around);
        raws[link].place = raws[around].place;
      }
    };
    assert_eq!(named(&with_links_in_the_middle), ["OK", "Day", "Name", "Pages", "Note"]);
    let unread = |raws: &mut Vec<tree::Raw>| raws[2].lacks_some_inside = true;
    assert_eq!(named(&unread), ["OK", "Name", "Letter", "Note"]);
    // A click on its arrow opens it, and one in its middle presses it.
    let split = |raws: &mut Vec<tree::Raw>| raws[1].kind = UIA_SplitButtonControlTypeId.0;
    let split_in_windows_forms = |raws: &mut Vec<tree::Raw>| raws[1].offers = vec![Offer::Press, Offer::Open];
    let without_it = ["Total", "Name", "Letter", "Note"];
    assert_eq!([named(&split), named(&split_in_windows_forms)], [without_it; 2]);
    // One that only opens does so wherever it is clicked.
    let opens = |raws: &mut Vec<tree::Raw>| raws[1].offers = vec![Offer::Open];
    assert_eq!(named(&opens), named(&|_| {}));
  }
}
