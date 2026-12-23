mod drawn;

use std::mem;
use std::sync::{Arc, Mutex};

use lurq::components::Column;
use lurq::core::Signal;
use simpleharness_ui::name_value::{NameAndValue, Pair, Press, Value, saved};

use self::drawn::drawn_with;
use crate::support::Screen;

const DIALOG: (u32, u32) = (512, 300);
const SECRET: &str = "s3cret-of-ada";

struct Shown {
  screen: Screen,
  pair: Signal<NameAndValue>,
  pressed: Arc<Mutex<Vec<Press>>>,
}

impl Shown {
  fn of(value: Value, name: &str, typed: &str) -> Self {
    Self::in_room(DIALOG, value, name, typed)
  }

  fn in_room(size: (u32, u32), value: Value, name: &str, typed: &str) -> Self {
    let pressed = Arc::<Mutex<Vec<Press>>>::default();
    let pair = Signal::new(NameAndValue {
      id: "header".into(),
      pair: Pair::Header,
      name: Signal::new(name.to_owned()),
      typed: Signal::new(typed.to_owned()),
      value,
      wrong_name: None,
      wrong_value: None,
      is_busy: false,
      takes_focus: false,
      on_press: Arc::new(|_| {}),
    });
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (pair, pressed) = (pair.clone(), pressed.clone());
      Arc::new(move |press| {
        pressed.lock().unwrap().push(press);
        pair.update(|pair| {
          pair.value = match press {
            Press::Lock | Press::Replace => Value::Locked,
            Press::Unlock => Value::Open,
            Press::Remove => pair.value,
          }
        });
      })
    };
    pair.update(|pair| pair.on_press = on_press);
    let mut screen = {
      let pair = pair.clone();
      Screen::of(size, move |_| Column::new().id("all").child(pair.get()).into())
    };
    screen.settle();
    Self { screen, pair, pressed }
  }

  fn change(&mut self, change: impl FnOnce(&mut NameAndValue)) {
    self.pair.update(change);
    self.screen.settle();
  }

  fn pressed(&self) -> Vec<Press> {
    mem::take(&mut self.pressed.lock().unwrap())
  }

  fn typed(&self) -> String {
    self.pair.with_untracked(|pair| pair.typed.get_untracked())
  }

  #[track_caller]
  fn says_nothing_of(&mut self, secret: &str) {
    for id in ["header", "value-header", "lock-header"] {
      for what in ["name", "description", "value", "valuetext"] {
        let said = self.screen.said(id, &format!("a11y_{what}")).unwrap_or_default();
        assert!(!said.contains(secret), "{what} of {id} is {said}");
      }
    }
  }
}

#[test]
fn name_value_has_the_measures_of_the_drawing() {
  let mut shown = Shown::of(Value::Locked, "Authorization", SECRET);
  let measures = [
    ("header", (0.0, 512.0, 36.0)),
    ("name-header", (0.0, 236.0, 36.0)),
    ("value-header", (244.0, 232.0, 36.0)),
    ("lock-header", (445.0, 24.0, 24.0)),
    ("remove-header", (484.0, 28.0, 28.0)),
  ];
  for value in [Value::Locked, Value::Open] {
    shown.change(|pair| pair.value = value);
    for (id, (left, width, height)) in measures {
      let part = shown.screen.bounds(id);
      assert_eq!(
        (part.x, part.width, part.height),
        (left, width, height),
        "{value:?} {id}"
      );
    }
  }
  shown.change(|pair| pair.value = Value::Saved);
  let replace = shown.screen.bounds("replace-header");
  assert_eq!((replace.x + replace.width, replace.height), (476.0, 28.0));
  assert!(!shown.screen.is_there("value-header") && !shown.screen.is_there("lock-header"));
}

#[test]
fn name_value_never_gives_away_what_is_typed_into_a_locked_one() {
  let mut shown = Shown::of(Value::Locked, "Authorization", "");
  shown.screen.click("value-header");
  shown.screen.write(SECRET);
  assert_eq!(shown.typed(), SECRET);
  shown.says_nothing_of(SECRET);
  for keys in [["Ctrl+A", "Ctrl+C"], ["Ctrl+A", "Ctrl+X"]] {
    for key in keys {
      shown.screen.key(key);
    }
    assert_eq!(shown.screen.copied(), None, "{keys:?}");
  }
  shown.says_nothing_of(SECRET);
}

#[test]
fn name_value_draws_every_locked_value_alike() {
  for (value, is_alike) in [(Value::Locked, true), (Value::Open, false)] {
    let shown = Shown::of(value, "Authorization", "");
    let pair = shown.pair.get_untracked();
    let [one, other] = drawn_with(pair, [SECRET, "another-of-bo"]);
    assert!(one.len() >= "Authorization".len() + SECRET.len(), "{one:?}");
    assert_eq!(one == other, is_alike, "{value:?}");
  }
}

#[test]
fn name_value_is_empty_once_its_lock_is_opened() {
  let mut shown = Shown::of(Value::Locked, "Authorization", "");
  shown.screen.click("value-header");
  shown.screen.write(SECRET);
  shown.screen.click("lock-header");
  shown.screen.settle();
  assert_eq!(shown.pressed(), [Press::Unlock]);
  assert_eq!(shown.screen.label("lock-header"), "Lock");
  assert_eq!(shown.typed(), "");
  shown.screen.click("value-header");
  for key in ["Ctrl+Z", "Ctrl+Y", "Ctrl+Z"] {
    shown.screen.key(key);
    assert_eq!(shown.typed(), "", "{key} brings back what was locked");
  }
  shown.says_nothing_of(SECRET);
}

#[test]
fn name_value_keeps_what_was_typed_openly_when_it_is_locked() {
  let mut shown = Shown::of(Value::Open, "Authorization", "");
  shown.screen.click("value-header");
  shown.screen.write(SECRET);
  assert_eq!(shown.screen.value("value-header"), SECRET);
  shown.screen.key("Tab");
  assert_eq!(shown.screen.focus().as_deref(), Some("lock-header"));
  shown.screen.key("Enter");
  shown.screen.settle();
  assert_eq!(shown.pressed(), [Press::Lock]);
  assert_eq!(shown.screen.focus().as_deref(), Some("lock-header"));
  assert_eq!(shown.typed(), SECRET);
  shown.says_nothing_of(SECRET);
}

#[test]
fn name_value_that_is_saved_can_only_be_replaced() {
  let mut shown = Shown::of(Value::Saved, "DATABASE_URI", "");
  assert!(shown.screen.shows("Saved"));
  for id in ["name-header", "replace-header"] {
    shown.screen.key("Tab");
    assert_eq!(shown.screen.focus().as_deref(), Some(id));
  }
  shown.screen.key("Enter");
  shown.screen.settle();
  assert_eq!(shown.pressed(), [Press::Replace]);
  assert_eq!(shown.screen.focus().as_deref(), Some("value-header"));
  shown.screen.write(SECRET);
  assert_eq!(shown.typed(), SECRET);
  shown.says_nothing_of(SECRET);
}

#[test]
fn name_value_is_gone_through_with_the_keyboard() {
  let mut shown = Shown::of(Value::Open, "X-Sentry-Org", "ferry-times");
  for id in ["name-header", "value-header", "lock-header", "remove-header"] {
    shown.screen.key("Tab");
    assert_eq!(shown.screen.focus().as_deref(), Some(id));
  }
  shown.screen.key("Enter");
  assert_eq!(shown.pressed(), [Press::Remove]);
}

#[test]
fn name_value_says_below_it_what_is_wrong() {
  let mut shown = Shown::of(Value::Locked, "Authorization", SECRET);
  let refused = "mcp.sentry.dev refused this value (401 Unauthorized).";
  shown.change(|pair| pair.wrong_value = Some(refused.to_owned()));
  assert!(shown.screen.shows(refused));
  assert_eq!(
    shown.screen.said("value-header", "a11y_invalid").as_deref(),
    Some("true")
  );
  assert_ne!(
    shown.screen.said("name-header", "a11y_invalid").as_deref(),
    Some("true")
  );
  let one = shown.screen.bounds("header").height;
  assert!((one - 62.0).abs() < 1.0, "a line of 18 stands 8 below it: {one}");
  shown.change(|pair| pair.wrong_name = Some("A name has no spaces.".to_owned()));
  let both = shown.screen.text("header");
  assert!(both.find("A name has").unwrap() < both.find(refused).unwrap());
  assert_eq!(
    shown.screen.said("name-header", "a11y_invalid").as_deref(),
    Some("true")
  );
}

#[test]
fn name_value_cannot_be_changed_while_it_is_tried() {
  for value in [Value::Open, Value::Locked, Value::Saved] {
    let mut shown = Shown::of(value, "Authorization", SECRET);
    shown.change(|pair| pair.is_busy = true);
    for id in [
      "name-header",
      "value-header",
      "lock-header",
      "replace-header",
      "remove-header",
    ] {
      if shown.screen.is_there(id) {
        shown.screen.click(id);
        shown.screen.write("more");
      }
    }
    assert_eq!(shown.pressed(), []);
    assert_eq!(shown.typed(), SECRET);
    assert_eq!(shown.screen.value("name-header"), "Authorization");
  }
}

#[test]
fn name_value_that_was_just_added_takes_the_focus() {
  let adds = Signal::new(false);
  let mut screen = {
    let adds = adds.clone();
    let shown = Shown::of(Value::Open, "", "").pair;
    Screen::of(DIALOG, move |_| {
      let pair = NameAndValue {
        takes_focus: true,
        ..shown.get()
      };
      let pair = adds.get().then_some(pair);
      Column::new().with_children(pair).into()
    })
  };
  adds.set(true);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("name-header"));
  screen.write("X-Team");
  assert_eq!(screen.value("name-header"), "X-Team");
}

#[test]
fn name_value_does_not_render_while_one_types() {
  let mut shown = Shown::of(Value::Open, "X-Team", "");
  shown.screen.click("value-header");
  shown.screen.settle();
  let renders = shown.screen.renders(|screen| screen.write("timetables"));
  assert_eq!(renders.get("Fields"), None, "{renders:?}");
  assert_eq!(shown.typed(), "timetables");
}

#[test]
fn name_value_fits_where_there_is_little_room() {
  let long = "TIMETABLES_OF_ALL_HARBOURS_".repeat(8);
  assert!(long.len() > 200);
  for width in [300, 512] {
    for value in [Value::Open, Value::Locked, Value::Saved] {
      let mut shown = Shown::in_room((width, 300), value, &long, &long);
      shown.change(|pair| {
        pair.wrong_name = Some(long.clone());
        pair.wrong_value = Some(long.clone());
      });
      assert_eq!(shown.screen.sticks_out_of("all"), [""; 0], "{value:?} in {width}");
      let cross = shown.screen.bounds("remove-header");
      assert_eq!((cross.x + cross.width, cross.width), (width as f32, 28.0));
    }
  }
}

#[test]
fn name_value_a_saved_secret_without_a_name_can_be_replaced() {
  let pressed = Arc::<Mutex<usize>>::default();
  let mut screen = {
    let pressed = pressed.clone();
    Screen::of(DIALOG, move |_| {
      let pressed = pressed.clone();
      saved("client-secret", "Client secret", false, move || {
        *pressed.lock().unwrap() += 1;
      })
    })
  };
  screen.click("replace-client-secret");
  assert_eq!(*pressed.lock().unwrap(), 1);
}
