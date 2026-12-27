use std::collections::{HashMap, HashSet};

use simpleharness_core::hands::{
  Aim, Allowed, App, Handle, Look, Mark, Seen, Since, Stop, Target, Trouble, Wanted, Window,
};
use simpleharness_core::question::Who;
use windows::Win32::UI::Accessibility::IUIAutomationElement;

use super::own::{self, Own};
use super::{Room, set};
use crate::support::windows::{MadeUp, field};

struct Reads {
  world: MadeUp,
  elements: HashMap<String, IUIAutomationElement>,
}

impl Look for Reads {
  fn works_for(&mut self, who: &Who, stop: &Stop, sees: bool) {
    self.world.works_for(who, stop, sees);
  }

  fn go_on_after(&mut self, last: u32) {
    self.world.go_on_after(last);
  }

  fn hold(&mut self, marks: HashSet<Mark>) {
    self.world.hold(marks);
  }

  fn apps(&mut self) -> Result<Vec<App>, Trouble> {
    self.world.apps()
  }

  fn app(&mut self, name: &str) -> Result<App, Trouble> {
    Look::app(&mut self.world, name)
  }

  fn windows(&mut self, app: &Allowed) -> Result<Vec<Window>, Trouble> {
    self.world.windows(app)
  }

  fn is_of(&mut self, app: &App, window: Handle) -> Result<bool, Trouble> {
    self.world.is_of(app, window)
  }

  fn look(&mut self, window: &Window, wanted: &Wanted) -> Result<Seen, Trouble> {
    Look::look(&mut self.world, window, wanted)
  }

  fn knows(&self, window: &Window, number: u32) -> Result<(), Trouble> {
    self.world.knows(window, number)
  }

  fn since(&mut self, window: &Window, seen: Option<Mark>) -> Result<Since, Trouble> {
    Look::since(&mut self.world, window, seen)
  }

  fn mark(&mut self, window: &Window) -> Result<Mark, Trouble> {
    Look::mark(&mut self.world, window)
  }

  fn has_changed(&mut self, window: &Window, since: Mark) -> Result<bool, Trouble> {
    Look::has_changed(&mut self.world, window, since)
  }

  fn has_moved(&mut self, window: &Window) -> Result<bool, Trouble> {
    Look::has_moved(&mut self.world, window)
  }

  fn will_write(&mut self, window: &Window, target: Target) -> Result<Option<u32>, Trouble> {
    Look::will_write(&mut self.world, window, target)
  }

  fn has_written(&mut self, window: &Window, field: u32, text: &str, replaces_all: bool) -> Result<(), Trouble> {
    Look::has_written(&mut self.world, window, field, text, replaces_all)
  }

  fn last_place(&self, window: &Window, target: Target) -> Option<(Handle, simpleharness_core::hands::Point)> {
    self.world.last_place(window, target)
  }

  fn aim(&mut self, window: &Window, target: Target) -> Result<Aim, Trouble> {
    let mut aim = Look::aim(&mut self.world, window, target)?;
    if let Some(control) = &aim.control
      && let Some(element) = self.elements.get(&control.name)
    {
      aim.element = Some(element.clone());
    }
    Ok(aim)
  }

  fn aim_mark(&self, window: &Window) -> Option<Mark> {
    Look::aim_mark(&self.world, window)
  }
}

#[test]
fn hands_read_a_window_at_most_three_times_for_one_input() {
  let own = Own::new(vec![own::Child {
    name: "field",
    class: own::FIELD,
    style: 0,
    at: (0, 0, 200, 24),
  }]);
  let room = Room::new(own.handle);
  let window = room.window.clone();
  room.world.comes_below(&window, field("Name", "old"));
  let field_handle = own.child("field");
  let mut elements = HashMap::new();
  elements.insert("Name".to_owned(), own::element(field_handle));
  room.world.watch(&window, move || own::text(field_handle));
  let number = room.world.number("Name");
  let mut look = Reads {
    world: room.world.clone(),
    elements,
  };
  room.world.forget_reads();
  look.look(&window, &Wanted::default()).unwrap();
  let target = Target::Control(number);
  let field = look.will_write(&window, target).unwrap();
  let mut hand = room.hand();
  let done = hand.act(&mut look, &window, &set(target, "Grace")).unwrap();
  assert!(done.arrived);
  look.has_written(&window, field.unwrap(), "Grace", true).unwrap();
  assert!(room.world.reads() <= 3, "{} reads of the controls", room.world.reads());
  assert_eq!(own::text(field_handle), "Grace");
}

#[test]
fn hands_refuse_a_key_or_text_if_the_person_clicks_during_foreground_settling() {
  for action in [super::write("a"), super::key("ctrl+s")] {
    let own = Own::new(vec![
      super::child("A", own::FIELD, 0, 0),
      super::child("B", own::FIELD, 0, 1),
    ]);
    let room = Room::new(own.handle);
    let (first, other) = (own.handle, own.child("B"));
    room.desk.focuses(own.child("A"), false);
    let desk = room.desk.clone();
    let clicked = std::cell::Cell::new(false);
    room.world.watch(&room.window, move || {
      if desk.is_in_front() == Some(first) && !clicked.replace(true) {
        desk.person_clicks(first);
        desk.focuses(other, false);
      }
      String::new()
    });
    let why = super::why(room.act(action));
    assert!(why.contains("another place"), "{why}");
    assert!(room.desk.sent().is_empty());
  }
}
