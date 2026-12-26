use std::iter;
use std::time::{Duration, Instant};

use super::desk::{Came, Hit, Touches};
use super::frame;
use crate::hands::{Handle, window};

const OPENS_A_WINDOW: Duration = Duration::from_secs(1);
/// From the desktop, a folder or the Start menu a whole app is started, and that takes its time.
const STARTS_AN_APP: Duration = Duration::from_secs(5);
/// Whoever types does not see at once that another window has come up. What they type until then was meant for the last one.
const UNNOTICED: Duration = Duration::from_secs(2);

type IsOfOurs<'a> = dyn FnMut(Handle, u32) -> bool + 'a;

/// Windows says which window is in front, and never who has brought it there.
#[derive(Default)]
pub struct Front {
  theirs: Option<Theirs>,
  ours: Option<Ours>,
  /// Where they were before stays theirs.
  led_elsewhere_since: Option<Instant>,
  acted: Option<Instant>,
  acted_in: Vec<Handle>,
  acted_in_windows_of: Vec<Handle>,
  is_acting: bool,
  input_of_last_action: Option<InputOfLastAction>,
  waits_for_the_app: bool,
}

struct InputOfLastAction {
  since: Instant,
  last: Instant,
}

struct Theirs {
  window: Handle,
  owners: Vec<Handle>,
  since: Instant,
}

impl Theirs {
  fn leads_to(&self, window: Handle) -> bool {
    self.window == window || self.owners.contains(&window)
  }
}

#[derive(Clone, Copy)]
struct Ours {
  window: Handle,
  since: Instant,
}

impl Front {
  pub fn brings(&mut self, window: Handle) {
    let since = Instant::now();
    self.ours = Some(Ours { window, since });
  }

  pub fn acts_in(&mut self, window: Handle) {
    self.acted = Some(Instant::now());
    self.is_acting = true;
    self.input_of_last_action = None;
    if !self.acted_in.contains(&window) {
      self.acted_in.push(window);
      self.acted_in_windows_of.extend(window::owners_from_the_nearest(window));
    }
  }

  pub fn sends_input(&mut self) {
    let last = Instant::now();
    let since = self.input_of_last_action.as_ref().map_or(last, |input| input.since);
    self.input_of_last_action = Some(InputOfLastAction { since, last });
  }

  pub fn has_acted(&mut self) {
    self.is_acting = false;
  }

  /// Meanwhile a window of it is there because of us, also if the person clicks around in the one that they are in.
  pub fn waits_for_the_app(&mut self, waits: bool) {
    self.acted = Some(Instant::now());
    self.waits_for_the_app = waits;
  }

  pub fn look_for_pushed_back(
    &mut self,
    fronts: Vec<Came>,
    mut is_of_ours: impl FnMut(Handle, u32) -> bool,
  ) -> Option<Handle> {
    let mut has_come_by_itself = false;
    for came in fronts {
      self.see_if_taken_over(&came.touches);
      if frame::leads_elsewhere(came.window) {
        self.led_elsewhere_since.get_or_insert(came.when);
        continue;
      }
      let is_theirs = self.is_theirs(&came, &mut is_of_ours);
      self.led_elsewhere_since = None;
      match &mut self.ours {
        _ if is_theirs => {
          self.they_are_in(came.window, came.owners, came.when);
          has_come_by_itself = false;
        }
        Some(ours) => ours.window = came.window,
        None => {
          self.ours = Some(Ours {
            window: came.window,
            since: came.when,
          });
          has_come_by_itself = !self.has_come_by_our_input(came.when);
        }
      }
    }
    self.to_give_back().filter(|_| has_come_by_itself)
  }

  /// Unlike a press by message it goes into the window in front, and only once the person has paused. Much of what opens there
  /// closes as soon as another window is before it, such as the popup of an extension.
  fn has_come_by_our_input(&self, when: Instant) -> bool {
    self
      .input_of_last_action
      .as_ref()
      .is_some_and(|input| when >= input.since && (self.is_acting || when <= input.last + OPENS_A_WINDOW))
  }

  pub fn to_give_back(&self) -> Option<Handle> {
    self.ours?;
    let theirs = self.theirs.as_ref()?;
    let mut all = iter::once(theirs.window).chain(theirs.owners.iter().copied());
    // Their dialog can have closed meanwhile.
    let back = all.find(|window| frame::is_open(*window))?;
    // While a dialog of it is open it would come to the front, but get no key.
    frame::is_enabled(back).then_some(back)
  }

  fn they_are_in(&mut self, window: Handle, owners: Vec<Handle>, since: Instant) {
    self.ours = None;
    if self.theirs.as_ref().is_none_or(|theirs| theirs.window != window) {
      self.theirs = Some(Theirs { window, owners, since });
    }
  }

  fn see_if_taken_over(&mut self, touches: &Touches) {
    let Some(ours) = self.ours else { return };
    let clicked = touches.click.map(|click| click.when);
    let went = clicked.max(touches.window_switch).filter(|when| *when >= ours.since);
    let typed = touches.key.filter(|when| *when >= ours.since + UNNOTICED);
    if let Some(since) = went.or(typed) {
      self.they_are_in(ours.window, window::owners_from_the_nearest(ours.window), since);
    }
  }

  fn is_theirs(&mut self, came: &Came, is_of_ours: &mut IsOfOurs) -> bool {
    self.leave_what_is_closed();
    let Some(theirs) = &self.theirs else { return true };
    if theirs.window == came.window {
      return true;
    }
    if self.ours.is_some_and(|ours| ours.window == came.window) {
      return false;
    }
    if self.have_gone_there(theirs, came) {
      return true;
    }
    if let Some(is_theirs) = self.is_theirs_by_its_owner(theirs, came) {
      return is_theirs;
    }
    !is_of_ours(came.window, came.process)
      || self.ours.is_none() && (frame::is_put_away(theirs.window) || self.have_opened(theirs, came, is_of_ours))
  }

  /// A dialog leaves them in the window that it belonged to.
  fn leave_what_is_closed(&mut self) {
    while let Some(theirs) = &mut self.theirs
      && !window::exists(theirs.window)
    {
      match theirs.owners.is_empty() {
        true => self.theirs = None,
        false => theirs.window = theirs.owners.remove(0),
      }
    }
  }

  fn have_gone_there(&self, theirs: &Theirs, came: &Came) -> bool {
    let touches = &came.touches;
    // However long ago: an app that is busy comes only some time after the click on it. If the window waits for a dialog,
    // Windows brings that one.
    let clicked = |click: Hit| {
      let waits_for_it = click.window != theirs.window && came.owners.contains(&click.window);
      (click.window == came.window || waits_for_it) && click.when >= theirs.since
    };
    let switched = |when: Instant| came.when <= when + OPENS_A_WINDOW;
    let chose = |since: Instant| !touches.has_typed_since(since);
    touches.click.is_some_and(clicked)
      || touches.window_switch.is_some_and(switched)
      || self.led_elsewhere_since.is_some_and(chose)
  }

  /// An owner that both of us lead to tells nothing. That can be the window that they are in, or a hidden one that some
  /// programs give to all their windows.
  fn is_theirs_by_its_owner(&self, theirs: &Theirs, came: &Came) -> Option<bool> {
    // What we do in a window can bring it up, or one that it belongs to.
    if self.our_work_leads_to(came.window) {
      return None;
    }
    // From elsewhere they can open any window of the app, as by a double click on a file.
    let are_elsewhere = !came.owners.iter().any(|owner| theirs.leads_to(*owner));
    iter::once(came.window)
      .chain(came.owners.iter().copied())
      .find_map(
        |window| match (theirs.leads_to(window), self.our_work_leads_to(window)) {
          (true, false) => Some(true),
          (false, true) => (!are_elsewhere || self.acted_in.contains(&window)).then_some(false),
          _ => None,
        },
      )
  }

  fn our_work_leads_to(&self, window: Handle) -> bool {
    self.acted_in.contains(&window) || self.acted_in_windows_of.contains(&window)
  }

  fn have_opened(&self, theirs: &Theirs, came: &Came, is_of_ours: &mut IsOfOurs) -> bool {
    let is_only_ours = self.our_work_leads_to(came.window) && !theirs.leads_to(came.window);
    let was_used = is_only_ours || self.acted_in.contains(&came.window);
    // Some apps bring their window up whenever something is done in it, and Windows the owner of a dialog that has closed,
    // while the person clicks around somewhere else.
    if self.waits_for_the_app || self.is_acting && was_used {
      return false;
    }
    let touches = &came.touches;
    let is_after_us = |hit: Hit| self.acted.is_none_or(|acted| hit.when >= acted);
    let opens = |hit: Hit| came.when <= hit.when + OPENS_A_WINDOW && (!was_used || is_after_us(hit));
    // So long after it, it counts only if neither they nor we have done anything else since.
    let starts = |hit: Hit| {
      came.when <= hit.when + STARTS_AN_APP
        && frame::is_of_the_shell(hit.window, hit.process)
        && (hit.when >= theirs.since || hit.window == theirs.window)
        && is_after_us(hit)
        && !touches.has_typed_since(hit.when)
    };
    let commanded = |key: Hit| opens(key) && is_of_ours(key.window, key.process) || starts(key);
    touches.click.is_some_and(|click| opens(click) || starts(click)) || touches.command.is_some_and(commanded)
  }
}
