use std::mem;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use super::look::cards::scroll_only;
use super::patience::{Free, LONGEST_ANSWER, answers, aside};
use super::{
  Act, Action, Aim, Allowed, App, Area, Button, Call, CameOut, Did, Done, Handle, Look, Mark, Point, Target, Trouble,
  Way, Window, window,
};

#[cfg_attr(windows, path = "act/automation/windows.rs")]
#[cfg_attr(target_os = "macos", path = "act/automation/mac.rs")]
mod automation;
mod control;
mod desk;
#[cfg_attr(windows, path = "act/frame/windows.rs")]
#[cfg_attr(target_os = "macos", path = "act/frame/mac.rs")]
mod frame;
mod front;
#[cfg_attr(windows, path = "act/input/windows.rs")]
#[cfg_attr(target_os = "macos", path = "act/input/mac.rs")]
mod input;
mod keys;
#[cfg_attr(windows, path = "act/message/windows.rs")]
#[cfg_attr(target_os = "macos", path = "act/message/mac.rs")]
mod message;
mod person;
mod shown;
#[cfg_attr(windows, path = "act/start/windows.rs")]
#[cfg_attr(target_os = "macos", path = "act/start/mac.rs")]
mod start;
mod typed;

pub use desk::{Came, Desk, Event, Focus, Hit, Touches};
pub use keys::{ALT_GR, Layout, SHIFT};

use automation::Automation;
use control::{Asked, Failed, GaveUp, Leave, NOT_BY_CONTROL};
use desk::ThisDesk;
use front::Front;
#[cfg(target_os = "macos")]
pub use keys::learn_the_keys;
use keys::{Sign, Stroke};
use message::{Taker, Takes};
use shown::{Shown, Spot};
use typed::Typed;

const BEAT: Duration = Duration::from_millis(50);
const SHORT: Duration = Duration::from_millis(10);
/// The new Notepad loses and mixes up signs whose keys are lifted at once or follow each other faster.
const KEY_IS_DOWN: Duration = Duration::from_millis(12);
const BETWEEN_KEYS: Duration = Duration::from_millis(8);
/// So long a key can stay down after Esc or a click of the person.
const KEY_IS_LOOKED_AFTER: Duration = Duration::from_millis(1);
const TRIES_TO_LET_GO: usize = 3;
const BETWEEN_NOTCHES: Duration = Duration::from_millis(5);
/// Such a sign is not in the message of its key. The app asks Windows for it when it comes to that key, and gets the last
/// one that was sent, so the next has to come later than that. Longer than an app takes to draw, at 60 pictures a second.
const SIGN_WITHOUT_A_KEY: Duration = Duration::from_millis(20);
const QUIET: Duration = Duration::from_millis(200);
/// Once a value was read back, there is nothing left to wait for but that the window has drawn it.
const QUIET_ONCE_SET: Duration = Duration::from_millis(50);
const SETTLES: Duration = Duration::from_secs(5);
const LIGHTS_UP: Duration = Duration::from_secs(1);
const PRESS_RETURNS: Duration = Duration::from_secs(1);
const WINDOW_COMES: Duration = Duration::from_secs(2);
const SIGN_MOVES_ASIDE: Duration = Duration::from_millis(300);
/// Windows takes a second click this near to the first for a double click, in pixels at any scale.
const SAME_PLACE: i32 = 12;
const STEPS: i32 = 20;
/// Whatever is still somewhere else after so many looks does not come to rest.
const MOST_MOVES: usize = 3;
const NAMES_TOLD: usize = 20;

const PASSWORD: &str = "That is a field for a password. It is the user's to type: ask them to do it.";
const UNKNOWN_FOCUS: &str = "The system does not say which control has the keyboard there, and it may be a field for a password. So \
                             nothing was typed. Look again, and use `set` with the number of the field if it has one, or ask \
                             the user to type it.";
const DIALOG: &str = "The window takes nothing while a dialog of it is open. Work in the dialog first, it is among the \
                      windows of the app.";
const OFF: &str =
  "It is switched off in the app, so nothing was done. Look again, something else may have to come first.";
const READ_ONLY: &str = "It can only be read, not set.";
const ONLY_A_NUMBER: &str = "It takes only a number, such as 40 or 2.5.";
const NO_CONTROL: &str = "The app tells the system nothing of what is there. Use `click`, `type` and `key` for it.";
const OUT_OF_SIGHT: &str = "It is scrolled out of sight, or something else lies over it. Bring it into sight and look again, or \
                            use `press` or `set`.";
const IN_ITS_MIDDLE: &str = "Its middle belongs to something inside it, which would get the click: ";
const COMES_WITH_THE_MOUSE: &str = "Something else comes up in that place as soon as the mouse is over it, so the mouse was not \
                                    used there. Use `press` or `set`, a key, or another place of what you mean.";
const SCROLL_TO_IT: &str = "It is scrolled out of sight. Scroll to it and look again.";
const OFF_THE_SCREEN: &str = "That place of the window is not on the screen, so the mouse does not get there. Use `press` \
                              or `set`, or ask the user to move the window.";
const COVERED: &str = "Something of another app lies over that place, so it was not clicked. Use `press`, or ask the user to \
                       clear the place.";
const ELSEWHERE: &str = "What has the focus belongs to another app, so no key was pressed. Look again.";
const NOT_IN_FRONT: &str = "The system did not let the window come to the front, so the mouse and keyboard were not used. Use \
                            `press` or `set`, or ask the user to click on the window.";
const PERSON: &str = "The user is using the mouse and keyboard themselves, so they were left alone. Go on with what needs \
                      neither, or ask the user.";
const TAKEN: &str =
  "The user moved the mouse while something was dragged, so it was let go where it was taken. Look again.";
const UNSEEN: &str = "What shows the user where you work was gone for a moment while something was dragged, so it was let go where it \
                      was taken. Look again.";
const MOVED: &str = "The focus has gone to another place in the window meanwhile. Look again.";

#[derive(Clone, Copy, Debug)]
pub struct Pace {
  pub person_pauses: Duration,
  pub person_may_take: Duration,
  pub app_shows_window: Duration,
  pub window_shows_action: Duration,
}

impl Default for Pace {
  fn default() -> Self {
    Self {
      person_pauses: Duration::from_millis(1500),
      person_may_take: Duration::from_secs(30),
      app_shows_window: Duration::from_secs(30),
      window_shows_action: Duration::from_secs(1),
    }
  }
}

pub fn begin(call: &Call) -> Result<Box<dyn Act>, Trouble> {
  let desk = ThisDesk::new(call.stop.clone(), Automation::new(call.stop.clone())?);
  begin_on(call, Box::new(desk), Pace::default())
}

pub fn begin_on(call: &Call, desk: Box<dyn Desk>, pace: Pace) -> Result<Box<dyn Act>, Trouble> {
  Ok(Box::new(Hand {
    call: call.clone(),
    desk,
    automation: Automation::new(call.stop.clone())?,
    pace,
    before: None,
    looks_different: false,
    sent: None,
    waited_for_them: Duration::ZERO,
    waited_for_the_sign: Duration::ZERO,
    asked_for_them: None,
    dragged_from: None,
    down: Vec::new(),
    front: Front::default(),
    used: Vec::new(),
    moved: None,
    clicked: None,
    typed: None,
    came_out: Vec::new(),
    shown: Shown::new(call.clone()),
  }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
  Arrived,
  /// A field or a slider has the value. After a choice an app may still fill in what belongs to it.
  ReadBack,
  NotTold,
  /// The app comes back from the press only when the dialog is closed, and tells nothing of its controls until then.
  OpenedDialog,
  NotAnswered,
}

impl Went {
  fn arrived_if(is_so: bool) -> Self {
    match is_so {
      true => Self::Arrived,
      false => Self::NotTold,
    }
  }

  fn read_back_if(is_so: bool) -> Self {
    match is_so {
      true => Self::ReadBack,
      false => Self::NotTold,
    }
  }

  fn long_enough(self) -> Duration {
    match self {
      Self::ReadBack => QUIET_ONCE_SET,
      _ => QUIET,
    }
  }
}

#[derive(Clone, Copy, PartialEq)]
enum MouseAt {
  Elsewhere,
  Target,
}

#[derive(Clone, Copy)]
enum Hover {
  Direct,
  Click(Target),
  Scroll(Target),
  DragEnd(Target),
}

enum ByMessage {
  Sent,
  NotTaken,
  AimAgain,
}

struct Hand {
  call: Call,
  desk: Box<dyn Desk>,
  automation: Automation,
  pace: Pace,
  before: Option<Mark>,
  looks_different: bool,
  sent: Option<Way>,
  waited_for_them: Duration,
  waited_for_the_sign: Duration,
  asked_for_them: Option<Instant>,
  dragged_from: Option<Spot>,
  /// What lets go of all that is down, the last one first.
  down: Vec<Event>,
  front: Front,
  /// Those of all windows that were used. Without a look it is only known by them whose window is in front.
  used: Vec<u32>,
  moved: Option<Moved>,
  clicked: Option<(Point, Instant)>,
  /// Only while text is typed.
  typed: Option<Typed>,
  came_out: Vec<CameOut>,
  shown: Shown,
}

#[derive(Clone, Copy)]
struct Moved {
  from: Point,
  last: Instant,
}

struct Place {
  since: Instant,
  field: Option<u32>,
  focus: Option<Focus>,
}

impl Act for Hand {
  fn start(&mut self, look: &mut dyn Look, app: &Allowed) -> Result<(), Trouble> {
    self.lift_the_keys()?;
    self.call.waits_to_be_seen()?;
    self.call.stop.check()?;
    self.desk.is_free()?;
    self.notice(look, app);
    self.call.waits_to_be_seen()?;
    self.shown.starts(app);
    let has_shown = start::start(app).and_then(|()| {
      self.did(app, "start", None);
      self.front.waits_for_the_app(true);
      let has_shown = self.wait_for_a_window(look, app);
      self.front.waits_for_the_app(false);
      has_shown
    });
    match &has_shown {
      Ok(window) => self.shown.uses(*window, app),
      Err(_) => self.shown.rests(),
    }
    has_shown.map(drop)
  }

  fn restore(&mut self, window: &Window) -> Result<(), Trouble> {
    self.can_be_used(window)
  }

  fn act(&mut self, look: &mut dyn Look, window: &Window, action: &Action) -> Result<Done, Trouble> {
    self.lift_the_keys()?;
    self.sent = None;
    self.waited_for_them = Duration::ZERO;
    self.waited_for_the_sign = Duration::ZERO;
    self.shown.begins_an_action(self.desk.has_no_animations());
    let went = self.arrives(look, window, action);
    let Some(way) = self.sent.take() else {
      return Err(went.err().unwrap_or_else(|| refused("There was nothing to do.")));
    };
    let done = |arrived| Done { way, arrived };
    let told = done(*went.as_ref().unwrap_or(&false));
    self.did(&window.app, &action.to_string(), Some(told));
    went.map(done)
  }

  fn settle(&mut self, look: &mut dyn Look, window: &Window) -> Result<(), Trouble> {
    self.wait_until_at_rest(look, window, SETTLES)
  }

  fn came_out_differently(&mut self) -> Vec<CameOut> {
    mem::take(&mut self.came_out)
  }
}

impl Hand {
  fn wait_until_at_rest(&self, look: &mut dyn Look, window: &Window, limit: Duration) -> Result<(), Trouble> {
    self.observe(look, window, limit, None, Duration::ZERO, QUIET).map(drop)
  }

  fn observe(
    &self,
    look: &mut dyn Look,
    window: &Window,
    limit: Duration,
    before: Option<Mark>,
    wait_for_change: Duration,
    long_enough: Duration,
  ) -> Result<bool, Trouble> {
    self.call.stop.check()?;
    let began = Instant::now();
    let mut quiet_since = None;
    self.call.waits_to_be_seen()?;
    let mut looked = Instant::now();
    look.watch_until(window, before, &mut |moved, changed| {
      if moved {
        quiet_since = None;
      }
      // A picture can show its window as it was at any time while it was taken, and the first can take long.
      let quiet_for = looked.saturating_duration_since(*quiet_since.get_or_insert_with(Instant::now));
      let quiet = quiet_for >= long_enough;
      if began.elapsed() >= limit
        || (quiet && (changed || began.elapsed() >= wait_for_change || !frame::is_enabled(window.handle)))
      {
        return Ok(true);
      }
      let left = long_enough.saturating_sub(quiet_since.map_or(Duration::ZERO, |since| since.elapsed()));
      // The picture that tells whether it was quiet for long enough begins as soon as that can be told.
      let is_last = !quiet && left <= BEAT * 2;
      self.call.stop.wait(if is_last { left } else { BEAT })?;
      self.call.waits_to_be_seen()?;
      looked = Instant::now();
      Ok(false)
    })
  }

  fn wait_for_a_window(&mut self, look: &mut dyn Look, app: &Allowed) -> Result<Handle, Trouble> {
    let ends = Instant::now() + self.pace.app_shows_window;
    loop {
      // One that has only begun may not answer yet.
      self.call.waits_to_be_seen()?;
      let windows = look.windows(app).unwrap_or_default();
      for window in &windows {
        self.uses(window);
      }
      self.notice(look, app);
      if let Some(window) = windows.first() {
        // It can show a window first, and come to the front only with the next or when it is done.
        return match self.settle(look, window) {
          Err(why @ Trouble::Stopped(_)) => Err(why),
          _ => {
            self.notice(look, app);
            Ok(window.handle)
          }
        };
      }
      self.desk.is_free()?;
      if Instant::now() >= ends {
        return Err(Trouble::Refused(format!(
          "{} was started, but it has shown no window for {} seconds. Look again later, or ask the user.",
          app.name,
          self.pace.app_shows_window.as_secs()
        )));
      }
      self.call.stop.wait(BEAT)?;
    }
  }

  fn arrives(&mut self, look: &mut dyn Look, window: &Window, action: &Action) -> Result<bool, Trouble> {
    self.can_be_used(window)?;
    if !frame::is_enabled(window.handle) {
      return Err(refused(DIALOG));
    }
    self.uses(window);
    self.notice(look, &window.app);
    self.front.acts_in(window.handle);
    let arrived = self.does(look, window, action);
    self.notice(look, &window.app);
    self.front.has_acted();
    arrived
  }

  fn does(&mut self, look: &mut dyn Look, window: &Window, action: &Action) -> Result<bool, Trouble> {
    self.sets_out(look, window, action);
    self.before = None;
    self.looks_different = false;
    self.typed = matches!(action, Action::Type(_)).then(Typed::default);
    let went = match action {
      Action::Press(target) => self.press(look, window, *target),
      Action::Set { target, value } => self.set(look, window, *target, value),
      Action::Click {
        target,
        button,
        times,
        keys,
      } => self.click(look, window, *target, *button, *times, keys),
      Action::Type(text) => self.write(look, window, text),
      Action::Key(said) => self.key(look, window, said),
      Action::Scroll { target, down, right } => self.scroll(look, window, *target, *down, *right),
      Action::Drag { from, to } => self.drag(look, window, *from, *to),
    };
    self.shown.rests_once_there();
    if went.is_ok() && self.before.is_none() {
      self.before = Some(look.mark(window)?);
    }
    let has_arrived = went.and_then(|went| self.has_arrived(look, window, went));
    self.shown.rests();
    if let Some(typed) = self.typed.take().filter(|_| has_arrived.is_ok()) {
      let person = |since| self.desk.has_the_person_been_in(window.handle, since);
      let came_out = typed.came_out(&self.automation, &self.call.stop, person)?;
      self.came_out.extend(came_out);
    }
    has_arrived
  }

  /// The way takes about as long as to mark the window and to aim, so most often nobody has to wait for the cursor.
  fn sets_out(&mut self, look: &mut dyn Look, window: &Window, action: &Action) {
    let to = match action {
      Action::Press(target) | Action::Drag { from: target, .. } => *target,
      Action::Set { target, .. } | Action::Click { target, .. } | Action::Scroll { target, .. } => *target,
      Action::Type(_) | Action::Key(_) => Target::Focus,
    };
    if let Some((handle, at)) = look.last_place(window, to) {
      self.shown.goes(spot(handle, at));
    }
  }

  /// The app and the person go on meanwhile. So what was seen before a wait counts for nothing after it.
  fn aim_and_go_there(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    target: Target,
    mut aims: impl FnMut(&Self, &mut dyn Look) -> Result<Aim, Trouble>,
  ) -> Result<Aim, Trouble> {
    let mut is_old = false;
    loop {
      is_old |= self.shown.waits()?;
      if is_old {
        self.can_be_used(window)?;
      }
      let aim = aims(self, look)?;
      is_old = match self.goes_to(&aim, target) {
        Some(on) => self.waited_for_the_sign(on)?,
        None => false,
      };
      is_old |= self.call.waits_to_be_seen()?;
      if !is_old && !self.shown.is_on_its_way() {
        self.mark_aim(look, window)?;
        return Ok(aim);
      }
    }
  }

  /// Where only the app knows what has the focus, the cursor stays where it is in that window, as after a click.
  fn goes_to(&mut self, aim: &Aim, target: Target) -> Option<Spot> {
    let on = seen_spot(aim);
    if target == Target::Focus && aim.control.is_none() && self.shown.is_in(on.window) {
      return None;
    }
    self.shown.goes(on);
    Some(on)
  }

  fn types_there(&mut self, aim: &Aim) {
    let Spot { window, at } = seen_spot(aim);
    self.shown.types(window, aim.control.is_some().then_some(at));
    if let Some(typed) = &mut self.typed {
      typed.comes_to(aim, &self.automation);
    }
  }

  fn has_typed(&mut self, sign: Sign, done: &mut usize) {
    *done += 1;
    if let Some(typed) = &mut self.typed {
      typed.has(sign);
    }
  }

  /// `false` as well if the sign has had its time and is still there.
  fn waited_for_the_sign(&mut self, on: Spot) -> Result<bool, Trouble> {
    let is_under_it = move |desk: &mut dyn Desk| desk.window_at(on.at).is_some_and(window::shows_an_agent);
    let left = SIGN_MOVES_ASIDE.saturating_sub(self.waited_for_the_sign);
    if left.is_zero() || !is_under_it(&mut *self.desk) {
      return Ok(false);
    }
    self.shown.goes(on);
    let began = Instant::now();
    self.until(left, |desk| !is_under_it(desk))?;
    self.waited_for_the_sign += began.elapsed();
    Ok(true)
  }

  /// In front a window looks different, and so does what the mouse is over. Neither is an answer to what is sent next.
  fn wait_for_highlight(&mut self, look: &mut dyn Look, window: &Window) -> Result<(), Trouble> {
    if mem::take(&mut self.looks_different) {
      self.wait_until_at_rest(look, window, LIGHTS_UP)?;
    }
    Ok(())
  }

  fn mark_aim(&mut self, look: &mut dyn Look, window: &Window) -> Result<(), Trouble> {
    self.before = Some(match look.aim_mark(window) {
      Some(mark) => mark,
      None => look.mark(window)?,
    });
    Ok(())
  }

  fn can_be_used(&mut self, window: &Window) -> Result<(), Trouble> {
    self.call.waits_to_be_seen()?;
    self.call.stop.check()?;
    self.desk.is_free()?;
    if frame::is_above_us(window.handle)? {
      return Err(Trouble::Refused(format!(
        "{} {}. Ask the user to do this step.",
        window.app.name,
        frame::ABOVE_US
      )));
    }
    self.answers(window)?;
    if window::is_minimized(window.handle) {
      frame::show(window.handle);
      if !self.until(WINDOW_COMES, |_| !window::is_minimized(window.handle))? {
        return Err(hangs(&window.app));
      }
      self.did(&window.app, "restore", None);
    }
    Ok(())
  }

  fn answers(&self, window: &Window) -> Result<(), Trouble> {
    match answers(window.handle, &self.call.stop)? {
      true => Ok(()),
      false => Err(hangs(&window.app)),
    }
  }

  fn has_arrived(&mut self, look: &mut dyn Look, window: &Window, went: Went) -> Result<bool, Trouble> {
    let before = self.before.expect("it is marked before anything is done");
    match went {
      Went::OpenedDialog => return Ok(true),
      Went::NotAnswered => return Ok(false),
      Went::Arrived | Went::ReadBack | Went::NotTold => {}
    }
    // What was posted waits until the app comes to it, and each answer says that it has come a step further.
    for _ in 0..3 {
      match self.answers(window) {
        Err(Trouble::Closed) => return Ok(true),
        answers => answers?,
      }
    }
    let is_there = matches!(went, Went::Arrived | Went::ReadBack);
    let wait = if is_there {
      Duration::ZERO
    } else {
      self.pace.window_shows_action
    };
    match self.observe(look, window, SETTLES, Some(before), wait, went.long_enough()) {
      Err(Trouble::Closed) => Ok(true),
      Err(why) => Err(why),
      Ok(changed) => Ok(is_there || changed || !frame::is_enabled(window.handle)),
    }
  }

  fn aim(&self, look: &mut dyn Look, window: &Window, target: Target) -> Result<Aim, Trouble> {
    self.checked(window, look.aim(window, target)?)
  }

  fn checked(&self, window: &Window, aim: Aim) -> Result<Aim, Trouble> {
    let mut is_password = aim.control.as_ref().is_some_and(|control| control.is_password);
    if let (false, Some(element)) = (is_password, &aim.element) {
      is_password = self.automation.is_password(&window.app, element)?;
    }
    if is_password {
      return Err(refused(PASSWORD));
    }
    match frame::is_enabled(window::root(aim.handle).unwrap_or(aim.handle)) {
      true => Ok(aim),
      false => Err(refused(DIALOG)),
    }
  }

  fn press(&mut self, look: &mut dyn Look, window: &Window, target: Target) -> Result<Went, Trouble> {
    loop {
      let aim = self.aim_and_go_there(look, window, target, |hand, look| hand.aim(look, window, target))?;
      require_full_card(target, &aim)?;
      match self.press_by_message(window, &aim)? {
        ByMessage::Sent => return Ok(Went::NotTold),
        ByMessage::AimAgain => {}
        ByMessage::NotTaken => {
          let (asked, on) = (self.asked(window, &aim)?, seen_spot(&aim));
          return self.by_control(window, &asked, |shown| shown.presses(on, 1), Asked::press);
        }
      }
    }
  }

  fn press_by_message(&mut self, window: &Window, aim: &Aim) -> Result<ByMessage, Trouble> {
    let Some(element) = &aim.element else {
      return Ok(ByMessage::NotTaken);
    };
    let (app, stop, on) = (&window.app, &self.call.stop, seen_spot(aim));
    if let Some(own) = self.automation.window_of(app, element)? {
      let Some(button) = Taker::of(app, stop, own).filter(Taker::is_button) else {
        return Ok(ByMessage::NotTaken);
      };
      let button = can_take(button)?;
      if self.waited_before_message()? {
        return Ok(ByMessage::AimAgain);
      }
      button.press()?;
      self.shown.presses(on, 1);
      return Ok(ByMessage::Sent);
    }
    let around = self.automation.window_around(app, element)?;
    let around = around.and_then(|around| Taker::of(app, stop, around));
    let Some(around) = around.filter(Taker::wants_a_click) else {
      return Ok(ByMessage::NotTaken);
    };
    let around = can_take(around)?;
    if !self.automation.is_on(app, element)? {
      return Err(refused(OFF));
    }
    if around.has(aim.point) && (!around.draws_itself() || self.is_seen(&around, aim.point)) {
      if self.waited_before_message()? {
        return Ok(ByMessage::AimAgain);
      }
      around.click(aim.point, Button::Left, 1)?;
      self.shown.presses(on, 1);
      return Ok(ByMessage::Sent);
    }
    // One of a list that is out of sight is there by its name.
    let name = self.automation.name(app, element)?;
    let chosen = around.set_if_it_can(&name, &mut self.sent);
    if self.sent.is_some() {
      self.shown.presses(on, 1);
    }
    match chosen? {
      Some(_) => Ok(ByMessage::Sent),
      None if around.draws_itself() => Ok(ByMessage::NotTaken),
      None => Err(refused(SCROLL_TO_IT)),
    }
  }

  fn set(&mut self, look: &mut dyn Look, window: &Window, target: Target, value: &str) -> Result<Went, Trouble> {
    let aim = self.aim_and_go_there(look, window, target, |hand, look| hand.aim(look, window, target))?;
    require_full_card(target, &aim)?;
    let Spot { window: around, at } = seen_spot(&aim);
    self.shown.types(around, Some(at));
    let own = self.own_window(window, &aim)?;
    if let Some(taker) = own.and_then(|own| Taker::of(&window.app, &self.call.stop, own))
      && let Some(went) = can_take(taker)?.set_if_it_can(value, &mut self.sent)?
    {
      return Ok(went);
    }
    let asked = self.asked(window, &aim)?;
    let value = value.to_owned();
    self.by_control(window, &asked, |_| {}, move |asked| asked.set(&value))
  }

  fn own_window(&self, window: &Window, aim: &Aim) -> Result<Option<Handle>, Trouble> {
    match &aim.element {
      Some(element) => self.automation.window_of(&window.app, element),
      None => Ok(None),
    }
  }

  fn asked(&self, window: &Window, aim: &Aim) -> Result<Asked, Trouble> {
    Ok(Asked {
      view: self.call.stop.view(),
      element: Free::new(aim.element.clone().ok_or_else(|| refused(NO_CONTROL))?),
      automation: self.automation.clone(),
      app: window.app.name.clone(),
      leave: Leave::default(),
    })
  }

  fn by_control(
    &mut self,
    window: &Window,
    asked: &Asked,
    once_begun: impl FnOnce(&mut Shown),
    work: impl FnOnce(&Asked) -> Result<Went, Failed> + Send + 'static,
  ) -> Result<Went, Trouble> {
    if self.call.has_lost_sight() {
      return Err(Trouble::Changed);
    }
    asked.view.check()?;
    let leave = Leave::default();
    let asked = Asked {
      leave: leave.clone(),
      ..asked.clone()
    };
    let mut answer = aside(move || work(&asked));
    let began = Instant::now();
    let mut is_alive = false;
    let mut once_begun = Some(once_begun);
    let went = loop {
      let answer = answer.wait(BEAT);
      let has_begun = leave.has_begun() && !matches!(answer, Some(Err(Failed::NothingDone(_))));
      if let Some(tells) = once_begun.take_if(|_| has_begun) {
        tells(&mut self.shown);
      }
      match answer {
        Some(Ok(went)) => break Ok(went),
        Some(Err(Failed::NothingDone(why))) => return Err(why),
        // The press has closed it.
        Some(Err(Failed::Halfway(_))) if !window::exists(window.handle) => break Ok(Went::Arrived),
        Some(Err(Failed::Halfway(why))) => break Err(why),
        None if is_alive => break Ok(Went::NotAnswered),
        None => {}
      }
      if let Err(why) = self.call.stop.check() {
        break Err(why);
      }
      if began.elapsed() >= PRESS_RETURNS && !frame::is_enabled(window.handle) {
        break Ok(Went::OpenedDialog);
      }
      if began.elapsed() >= LONGEST_ANSWER {
        match self.answers(window) {
          Err(Trouble::Closed) => break Ok(Went::Arrived),
          Err(why) => break Err(why),
          // To find that out can have taken as long as the answer.
          Ok(()) => is_alive = true,
        }
      }
    };
    match (leave.give_up(), went) {
      (GaveUp::Halfway, went) => {
        self.sent = Some(Way::Control);
        went
      }
      (GaveUp::BeforeAnything, Err(why)) => Err(why),
      (GaveUp::BeforeAnything, Ok(Went::OpenedDialog)) => Err(refused(DIALOG)),
      (GaveUp::BeforeAnything, Ok(_)) => Err(hangs(&window.app)),
    }
  }

  fn click(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    target: Target,
    button: Button,
    times: u32,
    keys: &str,
  ) -> Result<Went, Trouble> {
    if !(1..=3).contains(&times) {
      return Err(refused("A click is done once, twice or three times."));
    }
    let held = keys::only_held(keys)?;
    while held.is_empty() && self.might_take_message(look, window, target, None) {
      let aim = self.aim_and_go_there(look, window, target, |hand, look| {
        hand.aim_to_click(look, window, target)
      })?;
      let Some(taker) = self.taker_at(window, &aim, Takes::Click)? else {
        break;
      };
      if !self.waited_before_message()? {
        taker.click(aim.point, button, times)?;
        self.shown.presses(seen_spot(&aim), times);
        return Ok(Went::NotTold);
      }
    }
    let aims = |hand: &Self, look: &mut dyn Look| hand.aim_to_click(look, window, target);
    let hover = if self.before.is_some() {
      Hover::Click(target)
    } else {
      Hover::Direct
    };
    let aim = self.move_onto(look, window, aims, hover)?;
    let at = aim.point;
    let mut events: Vec<_> = held.iter().map(|key| Event::Press(*key)).collect();
    events.push(Event::Move(at));
    events.extend((0..times).flat_map(|_| [Event::Down(button), Event::Up(button)]));
    events.extend(held.iter().rev().map(|key| Event::Lift(*key)));
    self.send(&events)?;
    self.clicked = Some((at, Instant::now()));
    self.shown.presses(seen_spot(&aim), times);
    Ok(Went::NotTold)
  }

  fn aim_to_click(&self, look: &mut dyn Look, window: &Window, target: Target) -> Result<Aim, Trouble> {
    self.enabled(window, self.aim_to_press_the_mouse(look, window, target)?)
  }

  fn enabled(&self, window: &Window, aim: Aim) -> Result<Aim, Trouble> {
    match &aim.element {
      Some(element) if !self.automation.is_on(&window.app, element)? => Err(refused(OFF)),
      _ => Ok(aim),
    }
  }

  fn aim_to_press_the_mouse(&self, look: &mut dyn Look, window: &Window, target: Target) -> Result<Aim, Trouble> {
    Self::nothing_inside(target, self.aim_in_sight(look, window, target)?)
  }

  fn nothing_inside(target: Target, aim: Aim) -> Result<Aim, Trouble> {
    require_full_card(target, &aim)?;
    match &aim.gets_its_click {
      None => Ok(aim),
      Some(inside) => Err(Trouble::Refused(format!(
        "{IN_ITS_MIDDLE}{inside}. If you mean that, look inside {target} and use its number. For the control itself use \
         `press` or `set`."
      ))),
    }
  }

  /// A click by number would hit what lies in that place instead. One by a point goes to that place, and a message reaches it
  /// also under a dialog.
  fn aim_in_sight(&self, look: &mut dyn Look, window: &Window, target: Target) -> Result<Aim, Trouble> {
    self.in_sight(window, target, self.aim(look, window, target)?)
  }

  fn in_sight(&self, window: &Window, target: Target, aim: Aim) -> Result<Aim, Trouble> {
    let is_by_number = matches!(target, Target::Control(_));
    match is_by_number && (!aim.is_in_sight || self.is_out_of_sight(window, &aim)?) {
      true => Err(refused(OUT_OF_SIGHT)),
      false => Ok(aim),
    }
  }

  /// Of a window that is only partly on the screen the look does not believe this. And one that stands outside of all screens
  /// is told to be out of sight as a whole, and takes messages all the same.
  fn is_out_of_sight(&self, window: &Window, aim: &Aim) -> Result<bool, Trouble> {
    let is_on_a_screen = frame::is_on_a_screen(aim.point);
    match &aim.element {
      Some(element) if is_on_a_screen => self.automation.is_out_of_sight(&window.app, element),
      _ => Ok(false),
    }
  }

  fn write(&mut self, look: &mut dyn Look, window: &Window, text: &str) -> Result<Went, Trouble> {
    let signs = keys::signs(text)?;
    let mut done = 0;
    while done < signs.len() {
      let went = match done {
        0 => Ok(()),
        // Tab or Enter may have led to another field, or to another window.
        _ => self.settle(look, window),
      };
      let went = went.and_then(|()| self.write_until_the_focus_moves(look, window, &signs, &mut done));
      went.map_err(|why| match why {
        Trouble::Hangs { app } if done > 0 => Trouble::HangsWhileTyping {
          app,
          done,
          all: signs.len(),
        },
        Trouble::Refused(why) if done > 0 => Trouble::Refused(format!(
          "{why} Before that {done} of the {} signs were typed.",
          signs.len()
        )),
        why => why,
      })?;
    }
    Ok(Went::NotTold)
  }

  fn write_until_the_focus_moves(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    signs: &[Sign],
    done: &mut usize,
  ) -> Result<(), Trouble> {
    let to = Target::Focus;
    let aim = self.aim_and_go_there(look, window, to, |hand, look| hand.aim(look, window, to))?;
    let Some(field) = self.taker_focused(window, &aim)? else {
      return self.write_real(look, window, signs, done);
    };
    self.types_there(&aim);
    while let Some(sign) = signs.get(*done) {
      self.wait_in_field(look, window, &aim, &field)?;
      let key = match sign {
        Sign::Of(sign) => field.sign(*sign).map(|()| None)?,
        Sign::Enter if field.new_line_if_it_has_lines()? => None,
        Sign::Enter => Some(keys::ENTER),
        Sign::Tab => Some(keys::TAB),
      };
      if let Some(key) = key {
        field.key(key)?;
      }
      self.has_typed(*sign, done);
      if key.is_some() {
        break;
      }
    }
    Ok(())
  }

  fn wait_in_field(&mut self, look: &mut dyn Look, window: &Window, aim: &Aim, field: &Taker) -> Result<(), Trouble> {
    while self.waited_before_message()? {
      let now = self.aim(look, window, Target::Focus)?;
      let taker = self.taker_focused(window, &now)?;
      if now.which != aim.which || !taker.is_some_and(|taker| taker.is_same(field)) {
        return Err(refused(MOVED));
      }
    }
    // A sign before this one can have made it a field for a password.
    match field.is_password()? {
      true => Err(refused(PASSWORD)),
      false => Ok(()),
    }
  }

  fn write_real(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    signs: &[Sign],
    done: &mut usize,
  ) -> Result<(), Trouble> {
    self.call.input(&window.app)?;
    let mut place = self.place(look, window)?;
    while let Some(sign) = signs.get(*done) {
      let focus = self.wait_in_place(look, window, &mut place)?;
      let stroke = match sign {
        Sign::Of(sign) => {
          let layout = self.desk.layout(focus.window);
          layout.and_then(|layout| keys::to_type(*sign, &*layout))
        }
        Sign::Enter => Some(keys::ENTER.into()),
        Sign::Tab => Some(keys::TAB.into()),
      };
      let pause = match (stroke, sign) {
        (None, Sign::Of(sign)) => {
          self.send(&[Event::Sign(*sign)])?;
          SIGN_WITHOUT_A_KEY
        }
        (stroke, _) => {
          stroke.map_or(Ok(()), |stroke| self.strike(&stroke))?;
          BETWEEN_KEYS
        }
      };
      self.has_typed(*sign, done);
      thread::sleep(pause);
      if !matches!(sign, Sign::Of(_)) && *done < signs.len() {
        // The next sign has to wait until the app has gone where this one leads, for that may be a password.
        let before = place.focus;
        let stays = |now: &Focus| now.control.is_some() && Some(*now) == before;
        if self.until(BEAT, |desk| !desk.focus().is_some_and(|now| stays(&now)))? {
          place.focus = None;
        }
      }
    }
    Ok(())
  }

  fn place(&mut self, look: &mut dyn Look, window: &Window) -> Result<Place, Trouble> {
    loop {
      self.come_to_front(look, window)?;
      let since = Instant::now();
      let focus = self.desk.focus();
      self.wait_for_highlight(look, window)?;
      let aim = self.aim(look, window, Target::Focus)?;
      self.goes_to(&aim, Target::Focus);
      let waited = self.shown.waits()?;
      if self.have_they_left(since) {
        self.person_came_between()?;
        return Err(refused(MOVED));
      }
      if !waited {
        if self.sent != Some(Way::Real) {
          self.mark_aim(look, window)?;
        }
        self.types_there(&aim);
        let field = aim.which;
        return Ok(Place { since, field, focus });
      }
    }
  }

  fn have_they_left(&mut self, since: Instant) -> bool {
    let touches = self.desk.touches();
    let clicked = touches.click.map(|click| click.when);
    clicked
      .max(touches.key)
      .max(touches.window_switch)
      .is_some_and(|when| when >= since)
  }

  /// A look into a window can take seconds, and the person can begin in each of them. So they are asked for last.
  fn wait_in_place(&mut self, look: &mut dyn Look, window: &Window, place: &mut Place) -> Result<Focus, Trouble> {
    let mut came_between = self.person_came_between()?;
    let (mut was_led_on, mut is_looked_at) = (false, false);
    loop {
      if came_between {
        let now = self.place(look, window)?;
        // They may only have moved the mouse, while an Enter of ours led to the next field.
        if now.field != place.field && self.have_they_left(place.since) {
          return Err(refused(MOVED));
        }
        *place = now;
        is_looked_at = false;
      }
      let focus = self.focus(look, window);
      let is_unknown = !is_looked_at && focus.as_ref().is_ok_and(|focus| focus.control.is_none());
      match focus {
        // Without the person it was the app that has gone on to another field, as after Enter. Only once for a key: some give
        // another control at each question.
        Ok(focus) if is_unknown || !was_led_on && Some(focus) != place.focus => {
          let since = Instant::now();
          let aim = self.aim(look, window, Target::Focus);
          came_between = self.person_came_between()?;
          if !came_between {
            let aim = aim?;
            if is_unknown {
              self.takes_no_password(window, &aim)?;
            }
            is_looked_at = is_unknown;
            self.types_there(&aim);
            let (field, focus) = (aim.which, Some(focus));
            *place = Place { since, field, focus };
            was_led_on = true;
          }
        }
        focus => {
          came_between = self.person_came_between()?;
          if !came_between {
            return focus;
          }
        }
      }
    }
  }

  /// Only for where the keyboard is, when Windows does not say what has it.
  fn takes_no_password(&self, window: &Window, aim: &Aim) -> Result<(), Trouble> {
    let is_password = match &aim.element {
      Some(element) => self.automation.is_password_with_the_focus(&window.app, element)?,
      None => aim.control.as_ref().map(|control| control.is_password),
    };
    match is_password {
      Some(false) => Ok(()),
      Some(true) => Err(refused(PASSWORD)),
      None => Err(refused(UNKNOWN_FOCUS)),
    }
  }

  fn key(&mut self, look: &mut dyn Look, window: &Window, said: &str) -> Result<Went, Trouble> {
    let stroke = keys::stroke(said, &keys::board_of(window.handle))?;
    let to = Target::Focus;
    let aim = self.aim_and_go_there(look, window, to, |hand, look| hand.aim(look, window, to))?;
    if let Some(taker) = self.taker_focused(window, &aim)?
      && stroke.held.is_empty()
      && Some(stroke.key) != keys::OPENS_THE_MENU
    {
      self.types_there(&aim);
      self.wait_in_field(look, window, &aim, &taker)?;
      return taker.key(stroke.key).map(|()| Went::NotTold);
    }
    self.call.input(&window.app)?;
    let mut place = self.place(look, window)?;
    self.wait_in_place(look, window, &mut place)?;
    self.strike(&stroke)?;
    Ok(Went::NotTold)
  }

  fn strike(&mut self, stroke: &Stroke) -> Result<(), Trouble> {
    let keys = stroke.held.iter().copied().chain([stroke.key]);
    let presses: Vec<_> = keys.map(Event::Press).collect();
    let since = Instant::now();
    self.send(&presses)?;
    self.hold_the_keys(since);
    self.lift_the_keys()
  }

  /// Not by [`Desk::idle`]: while Shift is down it takes ours for that of the person. What has cut it short ends the call or
  /// lets it wait before the next key.
  fn hold_the_keys(&mut self, since: Instant) {
    let ends = Instant::now() + KEY_IS_DOWN;
    while Instant::now() < ends && self.call.stop.check().is_ok() && !self.have_they_left(since) {
      thread::sleep(KEY_IS_LOOKED_AFTER);
    }
  }

  /// Whatever has happened meanwhile, also if nobody sees any more where we work.
  fn lift_the_keys(&mut self) -> Result<(), Trouble> {
    if self.down.is_empty() {
      return Ok(());
    }
    let lets_go = self.down.clone();
    self.insists_on(&lets_go)?;
    self.down.clear();
    Ok(())
  }

  fn insists_on(&mut self, events: &[Event]) -> Result<(), Trouble> {
    let mut sent = self.desk.send(events);
    for _ in 1..TRIES_TO_LET_GO {
      if sent.is_ok() {
        break;
      }
      sent = self.desk.send(events);
    }
    sent
  }

  fn scroll(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    target: Target,
    down: i32,
    right: i32,
  ) -> Result<Went, Trouble> {
    let aim = self.aim_and_go_there(look, window, target, |hand, look| hand.aim(look, window, target))?;
    self.shown.scrolls(seen_spot(&aim));
    if aim.element.is_some() {
      match self.scroll_by_control(window, &aim, down, right) {
        // The app may still hear the wheel.
        Err(Trouble::Refused(why)) if why == NOT_BY_CONTROL => {}
        went => return went,
      }
    }
    match self.taker_at(window, &aim, Takes::Scroll)? {
      Some(taker) => self.scroll_by_message(look, window, target, (aim, taker), notches(down, right)),
      None => self.scroll_real(look, window, target, notches(down, right)),
    }
  }

  /// A notch at a time, so that nothing moves any more once this is over, and a stop is heard in between.
  fn scroll_by_control(&mut self, window: &Window, aim: &Aim, down: i32, right: i32) -> Result<Went, Trouble> {
    let asked = self.asked(window, aim)?;
    let scroller = Arc::new(OnceLock::new());
    let mut all = Went::NotTold;
    for (down, right) in notches(down, right) {
      let scroller = scroller.clone();
      match self.by_control(
        window,
        &asked,
        |_| {},
        move |asked| asked.scroll(&scroller, down, right),
      ) {
        Ok(Went::Arrived) => all = Went::Arrived,
        Ok(Went::NotTold) => break,
        Err(Trouble::Refused(why)) if why == NOT_BY_CONTROL && self.sent.is_some() => break,
        went => return went,
      }
    }
    Ok(all)
  }

  fn scroll_by_message(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    target: Target,
    (mut aim, mut taker): (Aim, Taker),
    notches: impl Iterator<Item = (i32, i32)>,
  ) -> Result<Went, Trouble> {
    for (turn, (down, right)) in notches.enumerate() {
      while self.waited_before_message()? {
        // After that it has scrolled itself, and another look would take that for a change.
        if turn == 0 {
          aim = self.aim(look, window, target)?;
          self.shown.scrolls(seen_spot(&aim));
        }
        let now = self.taker_at(window, &aim, Takes::Scroll)?;
        taker = now
          .filter(|now| turn == 0 || now.is_same(&taker))
          .ok_or(Trouble::Changed)?;
      }
      taker.turn_wheel(aim.point, down, right)?;
    }
    Ok(Went::NotTold)
  }

  fn scroll_real(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    target: Target,
    notches: impl Iterator<Item = (i32, i32)>,
  ) -> Result<Went, Trouble> {
    let mut stands: Option<(Aim, Area)> = None;
    for (down, right) in notches {
      let (aim, area) = match stands {
        Some(stands) if !self.person_came_between()? => stands,
        // By now it has scrolled itself, so that only the window has to be where it was.
        Some((aim, area)) => {
          let still = |_: &Self, _: &mut dyn Look| match window::place_with_edges(window.handle) == area {
            true => Ok(aim.clone()),
            false => Err(Trouble::Changed),
          };
          (self.move_onto(look, window, still, Hover::Direct)?, area)
        }
        None => {
          let aims = |hand: &Self, look: &mut dyn Look| hand.aim_in_sight(look, window, target);
          let aim = self.move_onto(look, window, aims, Hover::Scroll(target))?;
          (aim, window::place_with_edges(window.handle))
        }
      };
      let at = aim.point;
      self.shown.scrolls(seen_spot(&aim));
      stands = Some((aim, area));
      self.lands(look, window, at)?;
      self.send(&[Event::Wheel { down, right }])?;
      thread::sleep(BETWEEN_NOTCHES);
    }
    Ok(Went::NotTold)
  }

  // An old place can rule out a message. Only a fresh aim can send one.
  fn might_take_message(&self, look: &dyn Look, window: &Window, from: Target, to: Option<Target>) -> bool {
    let takes = if to.is_some() { Takes::Drag } else { Takes::Click };
    let Some((handle, at)) = look.last_place(window, from) else {
      return true;
    };
    let Some(start) = Taker::under(&window.app, &self.call.stop, handle, at, takes) else {
      return false;
    };
    let Some((handle, at)) = to.and_then(|end| look.last_place(window, end)) else {
      return true;
    };
    Taker::under(&window.app, &self.call.stop, handle, at, takes).is_some_and(|end| start.is_same(&end))
  }

  fn drag_aim(&self, window: &Window, target: Target, aim: Aim) -> Result<Aim, Trouble> {
    let aim = self.checked(window, aim)?;
    Self::nothing_inside(target, self.in_sight(window, target, aim)?)
  }

  fn endpoints(&self, look: &mut dyn Look, window: &Window, from: Target, to: Target) -> [Result<Aim, Trouble>; 2] {
    let [start, end] = look.aim_pair(window, [from, to]);
    [
      start.and_then(|aim| self.drag_aim(window, from, aim)),
      end.and_then(|aim| self.drag_aim(window, to, aim)),
    ]
  }

  fn drag(&mut self, look: &mut dyn Look, window: &Window, from: Target, to: Target) -> Result<Went, Trouble> {
    let start = loop {
      if !self.might_take_message(look, window, from, Some(to))
        && let Some(aim) = look.for_hover(window, from)
      {
        break seen_spot(&self.drag_aim(window, from, aim)?);
      }
      let mut end = None;
      let start = self.aim_and_go_there(look, window, from, |hand, look| {
        let [start, destination] = hand.endpoints(look, window, from, to);
        let start = start?;
        end = Some(destination?);
        Ok(start)
      })?;
      let end = end.expect("both ends were checked");
      let on = seen_spot(&start);
      let takers = (
        self.taker_at(window, &start, Takes::Drag)?,
        self.taker_at(window, &end, Takes::Drag)?,
      );
      let (Some(first), Some(last)) = takers else {
        break on;
      };
      if !first.is_same(&last) {
        break on;
      }
      if !self.waited_before_message()? {
        let over = way(start.point, end.point);
        self
          .shown
          .drags_at_once(on.window, &[&[start.point], &over[..]].concat());
        return first.drag(start.point, &over).map(|()| Went::NotTold);
      }
    };
    let (start, end) = self.stand_over_the_start(look, window, (from, start), to)?;
    self.lands(look, window, start.at)?;
    self.dragged_from = Some(start);
    self.shown.drags_to(start);
    let went = self
      .send(&[Event::Move(start.at), Event::Down(Button::Left)])
      .and_then(|()| self.pull(look, window, start, end));
    self.let_go();
    went.map(|()| Went::NotTold)
  }

  /// Afterwards the mouse is over the end, and what lights up there is no answer. So that is where the window is marked.
  fn stand_over_the_start(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    (from, mut start): (Target, Spot),
    to: Target,
  ) -> Result<(Spot, Point), Trouble> {
    let mut moves = 0;
    while moves < MOST_MOVES {
      let aims = |hand: &Self, look: &mut dyn Look| hand.aim_to_press_the_mouse(look, window, to);
      let marked = self.move_onto(look, window, aims, Hover::DragEnd(to))?.point;
      self.shown.goes(start);
      self.shown.waits()?;
      self.waited_for_the_sign(start)?;
      if self.call.waits_to_be_seen()? {
        continue;
      }
      let ends = self.both_ends(look, window, (from, start.at), to);
      if self.person_came_between()? {
        continue;
      }
      let (now, end) = ends?;
      if let Some(rest) = self.until_no_double_click(now) {
        self.call.stop.wait(rest)?;
      } else if (now, end) == (start.at, marked) {
        return Ok((start, end));
      } else {
        start.at = now;
        moves += 1;
      }
    }
    Err(Trouble::Changed)
  }

  fn both_ends(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    (from, start): (Target, Point),
    to: Target,
  ) -> Result<(Point, Point), Trouble> {
    self.go_to(start)?;
    self.wait_until_at_rest(look, window, LIGHTS_UP)?;
    let [from_here, to_here] = self.endpoints(look, window, from, to);
    let from_here = from_here.and_then(if_the_mouse_reaches_it);
    let over_start = from_here.is_err();
    let pair = from_here.and_then(|start| {
      to_here
        .and_then(if_the_mouse_reaches_it)
        .map(|end| (start.point, end.point))
    });
    let (start, end) = match pair {
      Ok(pair) => pair,
      Err(why @ (Trouble::Changed | Trouble::LooksDifferent(_) | Trouble::Renumbered(_) | Trouble::Refused(_))) => {
        if !self.take_the_mouse_away(look, window)? {
          return Err(why);
        }
        let [start, end] = self.endpoints(look, window, from, to);
        let start = if_the_mouse_reaches_it(start?)?;
        let end = if_the_mouse_reaches_it(end?)?;
        if over_start {
          Self::after_hover(why)?;
        }
        (start.point, end.point)
      }
      Err(why) => return Err(why),
    };
    if self.desk.pointer() != Some(start) {
      self.go_to(start)?;
    }
    Ok((start, end))
  }

  fn pull(&mut self, look: &mut dyn Look, window: &Window, start: Spot, end: Point) -> Result<(), Trouble> {
    for at in way(start.at, end) {
      self.call.stop.wait(SHORT)?;
      self.is_still_ours()?;
      self.shown.drags_to(Spot { at, ..start });
      self.move_to(at)?;
    }
    // What it is dragged over has to notice that before it is let go.
    self.call.stop.wait(BEAT)?;
    self.waited_for_the_sign(Spot { at: end, ..start })?;
    self.is_still_ours()?;
    self.is_at(end)?;
    self.lands(look, window, end)?;
    self.send(&[Event::Move(end), Event::Up(Button::Left)])?;
    self.dragged_from = None;
    self.clicked = Some((end, Instant::now()));
    Ok(())
  }

  fn is_still_ours(&mut self) -> Result<(), Trouble> {
    self.call.stop.check()?;
    if self.call.has_lost_sight() {
      return Err(refused(UNSEEN));
    }
    match self.desk.idle()? < self.pace.person_pauses {
      true => Err(refused(TAKEN)),
      false => Ok(()),
    }
  }

  /// Where it was taken, for elsewhere it could do something: a file would be moved into the wrong folder.
  fn let_go(&mut self) {
    if let Some(start) = self.dragged_from.take() {
      let _ = self.move_to(start.at);
      let lets_go = [Event::Move(start.at), Event::Up(Button::Left)];
      if self.insists_on(&lets_go).is_err() {
        self.down.splice(0..0, lets_go);
      }
      self.shown.drags_to(start);
    }
  }

  fn taker_at(&mut self, window: &Window, aim: &Aim, what: Takes) -> Result<Option<Taker>, Trouble> {
    let Some(taker) = Taker::under(&window.app, &self.call.stop, aim.handle, aim.point, what) else {
      return Ok(None);
    };
    if what == Takes::Click && taker.has_to_be_seen() && !self.is_seen(&taker, aim.point) {
      return Ok(None);
    }
    can_take(taker).map(Some)
  }

  fn is_seen(&self, taker: &Taker, at: Point) -> bool {
    self.desk.window_at(at).is_some_and(|at| taker.is(at))
  }

  fn taker_focused(&self, window: &Window, aim: &Aim) -> Result<Option<Taker>, Trouble> {
    let known = self.own_window(window, aim)?;
    let taker = Taker::focused(&window.app, &self.call.stop, aim.handle, known);
    taker.map(can_take).transpose()
  }

  // Only the unpressed pointer can follow an earlier reading. After hovering, stand_over aims afresh.
  fn before_hover(&self, look: &mut dyn Look, window: &Window, hover: Hover) -> Option<Aim> {
    if self.sent == Some(Way::Real) {
      return None;
    }
    let target = match hover {
      Hover::Direct => return None,
      Hover::Click(target) | Hover::Scroll(target) | Hover::DragEnd(target) => target,
    };
    let aim = self.checked(window, look.for_hover(window, target)?).ok()?;
    let mut aim = self
      .in_sight(window, target, aim)
      .and_then(if_the_mouse_reaches_it)
      .ok()?;
    if !matches!(hover, Hover::Scroll(_)) {
      aim = Self::nothing_inside(target, aim).ok()?;
    }
    if matches!(hover, Hover::Click(_)) {
      aim = self.enabled(window, aim).ok()?;
    }
    self.lands(look, window, aim.point).ok()?;
    Some(aim)
  }

  fn move_onto(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    aims: impl Fn(&Self, &mut dyn Look) -> Result<Aim, Trouble>,
    hover: Hover,
  ) -> Result<Aim, Trouble> {
    self.call.input(&window.app)?;
    let goes_along = !matches!(hover, Hover::DragEnd(_));
    loop {
      self.come_to_front(look, window)?;
      let aim = match self.before_hover(look, window, hover) {
        Some(aim) => aim,
        None => self.aim_also_without_the_mouse(look, window, &aims, MouseAt::Elsewhere)?,
      };
      if let Some(rest) = self.until_no_double_click(aim.point) {
        self.call.stop.wait(rest)?;
        continue;
      }
      let on = seen_spot(&aim);
      if goes_along {
        self.shown.goes(on);
      }
      if self.waited_for_the_sign(on)? || self.shown.waits()? {
        continue;
      }
      let stands = self.stand_over(look, window, aim, &aims, goes_along);
      if self.person_came_between()? {
        continue;
      }
      let Some(aim) = stands? else { continue };
      if self.waited_for_the_sign(seen_spot(&aim))? || self.call.waits_to_be_seen()? {
        continue;
      }
      self.lands(look, window, aim.point)?;
      return Ok(aim);
    }
  }

  fn stand_over(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    mut aim: Aim,
    aims: &impl Fn(&Self, &mut dyn Look) -> Result<Aim, Trouble>,
    goes_along: bool,
  ) -> Result<Option<Aim>, Trouble> {
    for _ in 0..MOST_MOVES {
      if self.call.waits_to_be_seen()? {
        return Ok(None);
      }
      self.go_to(aim.point)?;
      if self.sent == Some(Way::Real) {
        return Ok(Some(aim));
      }
      self.wait_for_highlight(look, window)?;
      // That has taken its time, and by now something else can be there.
      let now = self.aim_also_without_the_mouse(look, window, aims, MouseAt::Target)?;
      if self.call.waits_to_be_seen()? {
        return Ok(None);
      }
      if now.point == aim.point {
        if self.desk.pointer() != Some(now.point) {
          self.go_to(now.point)?;
        }
        return Ok(Some(now));
      }
      aim = now;
      if goes_along {
        self.shown.goes(seen_spot(&aim));
        self.shown.waits()?;
      }
    }
    Err(Trouble::Changed)
  }

  /// The mouse of ours can have changed how it looks, or have brought up something that goes away with it. But what comes up in
  /// the very place that is meant gets the click.
  fn aim_also_without_the_mouse(
    &mut self,
    look: &mut dyn Look,
    window: &Window,
    aims: &impl Fn(&Self, &mut dyn Look) -> Result<Aim, Trouble>,
    mouse: MouseAt,
  ) -> Result<Aim, Trouble> {
    let aimed = aims(self, look).and_then(if_the_mouse_reaches_it);
    // Even when we have to verify the colours without the mouse, the reply must differ from the hover.
    if mouse == MouseAt::Target && matches!(aimed, Ok(_) | Err(Trouble::LooksDifferent(_))) {
      self.mark_aim(look, window)?;
    }
    let with_the_mouse = match aimed {
      Err(why @ (Trouble::Changed | Trouble::LooksDifferent(_) | Trouble::Renumbered(_) | Trouble::Refused(_))) => why,
      aim => return aim,
    };
    if !self.take_the_mouse_away(look, window)? {
      return Err(with_the_mouse);
    }
    let without = aims(self, look).and_then(if_the_mouse_reaches_it)?;
    if mouse == MouseAt::Target {
      Self::after_hover(with_the_mouse)?;
    }
    Ok(without)
  }

  fn after_hover(with_the_mouse: Trouble) -> Result<(), Trouble> {
    match with_the_mouse {
      Trouble::LooksDifferent(_) => Ok(()),
      Trouble::Refused(why) if why != OUT_OF_SIGHT && !why.starts_with(IN_ITS_MIDDLE) => Err(Trouble::Refused(why)),
      _ => Err(refused(COMES_WITH_THE_MOUSE)),
    }
  }

  /// To where the person has left it, for there it was when the agent has looked. `false` if it is there already.
  fn take_the_mouse_away(&mut self, look: &mut dyn Look, window: &Window) -> Result<bool, Trouble> {
    let now = self.desk.pointer();
    let Some(theirs) = self.their_pointer().filter(|theirs| Some(*theirs) != now) else {
      return Ok(false);
    };
    self.move_to(theirs)?;
    self.wait_until_at_rest(look, window, LIGHTS_UP)?;
    Ok(true)
  }

  fn go_to(&mut self, point: Point) -> Result<(), Trouble> {
    self.move_to(point)?;
    self.is_at(point)
  }

  fn until_no_double_click(&self, at: Point) -> Option<Duration> {
    let (last, when) = self.clicked?;
    let longest = input::double_click_time();
    let is_near = (last.x - at.x).abs() <= SAME_PLACE && (last.y - at.y).abs() <= SAME_PLACE;
    longest.checked_sub(when.elapsed()).filter(|_| is_near)
  }

  fn is_at(&mut self, point: Point) -> Result<(), Trouble> {
    match self.until(BEAT * 2, |desk| desk.pointer() == Some(point))? {
      true => Ok(()),
      false => Err(refused(OFF_THE_SCREEN)),
    }
  }

  fn lands(&self, look: &mut dyn Look, window: &Window, at: Point) -> Result<(), Trouble> {
    match self.desk.window_at(at) {
      Some(there) if look.is_of(&window.app, there)? => Ok(()),
      _ => Err(refused(COVERED)),
    }
  }

  fn focus(&mut self, look: &mut dyn Look, window: &Window) -> Result<Focus, Trouble> {
    let focus = self.desk.focus().ok_or_else(|| refused(ELSEWHERE))?;
    if !look.is_of(&window.app, focus.window)? {
      return Err(refused(ELSEWHERE));
    }
    match focus.is_password {
      true => Err(refused(PASSWORD)),
      false => Ok(focus),
    }
  }

  /// A window sees from the keyboard whether a key is held, and not from the message: a `delete` while the person holds
  /// shift would cut into their clipboard.
  fn waited_before_message(&mut self) -> Result<bool, Trouble> {
    let has_waited = self.wait_while(|desk| Ok(desk.is_modifier_held()))?;
    if !has_waited {
      self.sent.get_or_insert(Way::Message);
    }
    Ok(has_waited)
  }

  /// Since it was last asked. A look into a window can take so long that they have paused again by its end.
  fn person_came_between(&mut self) -> Result<bool, Trouble> {
    let pause = self.pace.person_pauses;
    let has_waited = self.wait_while(|desk| Ok(desk.idle()? < pause))?;
    let last = self.asked_for_them.replace(Instant::now());
    let idle = self.desk.idle()?;
    Ok(has_waited || last.is_some_and(|last| idle < last.elapsed()))
  }

  fn wait_while(&mut self, is_busy: impl Fn(&mut dyn Desk) -> Result<bool, Trouble>) -> Result<bool, Trouble> {
    let has_waited = self.wait_and_tell_while(is_busy);
    self.shown.waits_for_the_person(false);
    has_waited
  }

  fn wait_and_tell_while(&mut self, is_busy: impl Fn(&mut dyn Desk) -> Result<bool, Trouble>) -> Result<bool, Trouble> {
    self.call.stop.check()?;
    let mut has_waited = self.call.waits_to_be_seen()?;
    while is_busy(&mut *self.desk)? {
      if self.waited_for_them >= self.pace.person_may_take {
        return Err(refused(PERSON));
      }
      self.shown.waits_for_the_person(true);
      let began = Instant::now();
      self.call.stop.wait(BEAT)?;
      self.waited_for_them += began.elapsed();
      has_waited = true;
    }
    Ok(has_waited)
  }

  fn come_to_front(&mut self, look: &mut dyn Look, window: &Window) -> Result<(), Trouble> {
    self.person_came_between()?;
    self.shown.has_the_mouse(true);
    self.look_for_pushed_back(|front| look.is_of(&window.app, front).unwrap_or(false));
    let wanted = frame::goes_in_front(window.handle);
    if self.desk.front() == Some(wanted) {
      return Ok(());
    }
    self.front.brings(wanted);
    self.desk.bring(wanted);
    self.looks_different = true;
    match self.until(WINDOW_COMES, |desk| desk.front() == Some(wanted))? {
      true => Ok(()),
      false => Err(refused(NOT_IN_FRONT)),
    }
  }

  /// An app can come to the front by itself, for example with a dialog. Unless we have brought it there it goes back at
  /// once, for the person is typing somewhere else.
  fn notice(&mut self, look: &mut dyn Look, app: &App) {
    let mut is_of = |front: Handle| look.is_of(app, front).unwrap_or(false);
    if let Some(theirs) = self.look_for_pushed_back(&mut is_of) {
      self.desk.bring(theirs);
      self.look_for_pushed_back(is_of);
    }
  }

  fn look_for_pushed_back(&mut self, mut is_of: impl FnMut(Handle) -> bool) -> Option<Handle> {
    let fronts = self.desk.fronts();
    let used = &self.used;
    let is_of_ours = |window, process| used.contains(&process) || is_of(window);
    self.front.look_for_pushed_back(fronts, is_of_ours)
  }

  fn uses(&mut self, window: &Window) {
    let process = window::process_of(window.handle);
    if process != 0 && !self.used.contains(&process) {
      self.used.push(process);
    }
  }

  fn send(&mut self, events: &[Event]) -> Result<(), Trouble> {
    if self.call.has_lost_sight() {
      return Err(Trouble::Changed);
    }
    self.sent = Some(Way::Real);
    self.front.sends_input();
    let mut at = None;
    for event in events {
      match event {
        Event::Press(key) => self.down.insert(0, Event::Lift(*key)),
        Event::Move(to) => at = Some(Event::Move(*to)),
        // What is dragged has its own way back. And wherever the mouse is by the next try, a button comes up only where it
        // went down, or that would drag something there.
        Event::Down(button) if events.contains(&Event::Up(*button)) && !self.down.contains(&Event::Up(*button)) => {
          self.down.splice(0..0, at.into_iter().chain([Event::Up(*button)]));
        }
        _ => {}
      }
    }
    let sent = self.desk.send(events);
    match sent {
      Ok(()) => self
        .down
        .retain(|lets_go| matches!(lets_go, Event::Lift(_)) && !events.contains(lets_go)),
      // Windows can have taken the first of them.
      Err(_) => drop(self.lift_the_keys()),
    }
    sent
  }

  fn move_to(&mut self, point: Point) -> Result<(), Trouble> {
    if self.call.has_lost_sight() {
      return Err(Trouble::Changed);
    }
    let last = Instant::now();
    let now = self.desk.pointer();
    let from = self.their_pointer().or(now);
    self.moved = from.map(|from| Moved { from, last });
    self.looks_different |= now != Some(point);
    self.desk.send(&[Event::Move(point)])
  }

  /// Not by the place where it is now: Windows stops it at the edge of the screen, and apps can move it as well.
  fn their_pointer(&mut self) -> Option<Point> {
    let moved = self.moved?;
    let has_moved_since = self.desk.touches().mouse.is_some_and(|when| when >= moved.last);
    (!has_moved_since).then_some(moved.from)
  }

  fn until(&mut self, limit: Duration, is_so: impl Fn(&mut dyn Desk) -> bool) -> Result<bool, Trouble> {
    let ends = Instant::now() + limit;
    while !is_so(&mut *self.desk) {
      if Instant::now() >= ends {
        return Ok(false);
      }
      self.call.stop.wait(SHORT)?;
    }
    Ok(true)
  }

  fn did(&self, app: &App, what: &str, done: Option<Done>) {
    self.call.did(&Did {
      app: app.name.clone(),
      what: what.into(),
      done,
    });
  }
}

impl Drop for Hand {
  fn drop(&mut self) {
    let _ = self.lift_the_keys();
    self.let_go();
    if !self.used.is_empty() {
      self.look_for_pushed_back(|_| false);
    }
    if let Some(theirs) = self.front.to_give_back() {
      self.desk.bring(theirs);
    }
    // With a button that is still down it would drag something there.
    if self.down.is_empty()
      && let Some(theirs) = self.their_pointer()
    {
      let _ = self.desk.send(&[Event::Move(theirs)]);
    }
    self.shown.has_the_mouse(false);
  }
}

fn spot(handle: Handle, at: Point) -> Spot {
  let window = window::root(handle).unwrap_or(handle);
  Spot { window, at }
}

/// Of what is scrolled out of sight or lies beyond the window, the nearest place in it: over another app it would say that
/// something is done in that one.
fn seen_spot(aim: &Aim) -> Spot {
  let Spot { window, at } = spot(aim.handle, aim.point);
  if aim.is_in_sight {
    return Spot { window, at };
  }
  let Area { x, y, width, height } = window::place_in_sight(window);
  Spot {
    window,
    at: Point {
      x: at.x.clamp(x, x + (width - 1).max(0)),
      y: at.y.clamp(y, y + (height - 1).max(0)),
    },
  }
}

// An app can accept a selection by name even if it only advertised scrolling. Its rows may have changed.
pub(super) fn require_full_card(target: Target, aim: &Aim) -> Result<(), Trouble> {
  if let Target::Control(number) = target
    && let Some(control) = &aim.control
    && scroll_only(&control.kind, &control.offers)
  {
    return Err(Trouble::Refused(format!(
      "Only `scroll` can use {number}. Look inside it and use the number of the row or control you mean."
    )));
  }
  Ok(())
}

fn refused(why: &str) -> Trouble {
  Trouble::Refused(why.into())
}

fn not_among(names: &[String]) -> Trouble {
  Trouble::Refused(format!(
    "There is nothing of that name in it. It has: {}.",
    names.join(", ")
  ))
}

fn out_of_range(least: f64, most: f64) -> Trouble {
  Trouble::Refused(format!("It takes a number from {least} to {most}."))
}

/// Each app ends its lines in its own way.
fn lines(text: &str) -> String {
  text.replace("\r\n", "\n").replace('\r', "\n")
}

fn hangs(app: &App) -> Trouble {
  Trouble::Hangs { app: app.name.clone() }
}

fn can_take(taker: Taker) -> Result<Taker, Trouble> {
  if !taker.is_on() {
    return Err(refused(OFF));
  }
  match taker.is_password()? {
    true => Err(refused(PASSWORD)),
    false => Ok(taker),
  }
}

fn if_the_mouse_reaches_it(aim: Aim) -> Result<Aim, Trouble> {
  match aim.is_in_sight {
    true => Ok(aim),
    false => Err(refused(OUT_OF_SIGHT)),
  }
}

fn way(from: Point, to: Point) -> Vec<Point> {
  let part = |from: i32, to: i32, step: i32| from + (to - from) * step / STEPS;
  let at = |step| Point {
    x: part(from.x, to.x, step),
    y: part(from.y, to.y, step),
  };
  (1..=STEPS).map(at).collect()
}

fn notches(down: i32, right: i32) -> impl Iterator<Item = (i32, i32)> {
  let notch = |all: i32, turn: u32| if turn < all.unsigned_abs() { all.signum() } else { 0 };
  let turns = down.unsigned_abs().max(right.unsigned_abs());
  (0..turns).map(move |turn| (notch(down, turn), notch(right, turn)))
}
