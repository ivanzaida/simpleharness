use std::mem;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use simpleharness_ui::controls::CODE;
use simpleharness_ui::motion::{FOLDS, OPENS};
use simpleharness_ui::name_value::{NameAndValue, Pair, Pairs, Press, Secret, Value, line, more};
use simpleharness_ui::screen::REDO;
use simpleharness_ui::theme::Shade;

use crate::accounts::ink_below;
use crate::controls::{Paper, both, rgb};
use crate::support::Screen;

const DIALOG: (u32, u32) = (512, 300);
const SECRET: &str = "s3cret-of-ada";
const REFUSED: &str = "mcp.sentry.dev refused this value (401 Unauthorized).";
const TYPE_AGAIN: &str = "Another address needs this secret typed again.";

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
      times_led_to_value: 0,
      removes: ElementRef::new(),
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
    says_nothing_of(&mut self.screen, ["header", "value-header", "lock-header"], secret);
  }
}

#[track_caller]
fn says_nothing_of<const MANY: usize>(screen: &mut Screen, ids: [&str; MANY], secret: &str) {
  for id in ids {
    for what in ["name", "description", "value", "valuetext"] {
      let said = screen.said(id, &format!("a11y_{what}")).unwrap_or_default();
      assert!(!said.contains(secret), "{what} of {id} is {said}");
    }
  }
}

struct Alone {
  screen: Screen,
  secret: Signal<Secret>,
  pressed: Arc<Mutex<Vec<Press>>>,
}

impl Alone {
  fn of(size: (u32, u32), is_saved: bool, wrong: Option<&str>) -> Self {
    let pressed = Arc::<Mutex<Vec<Press>>>::default();
    let secret = Signal::new(Secret {
      id: "client-secret".into(),
      label: "Client secret".into(),
      typed: Signal::new(String::new()),
      is_saved,
      wrong: wrong.map(str::to_owned),
      is_busy: false,
      on_press: Arc::new(|_| {}),
    });
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (secret, pressed) = (secret.clone(), pressed.clone());
      Arc::new(move |press| {
        pressed.lock().unwrap().push(press);
        secret.update(|secret| secret.is_saved = false);
      })
    };
    secret.update(|secret| secret.on_press = on_press);
    let mut screen = {
      let secret = secret.clone();
      Screen::of(size, move |_| Column::new().id("all").child(secret.get()).into())
    };
    screen.settle();
    Self {
      screen,
      secret,
      pressed,
    }
  }

  fn typed(&self) -> String {
    self.secret.with_untracked(|secret| secret.typed.get_untracked())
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
    let mut shown = Shown::of(value, "Authorization", "");
    shown.screen.hold_still();
    let [one, other] = [SECRET, "another-of-bo"].map(|text| {
      shown.pair.with_untracked(|pair| pair.typed.set(text.to_owned()));
      shown.screen.rest();
      let glyphs = shown.screen.drawn().glyphs.into_iter();
      glyphs
        .map(|glyph| (glyph.x, glyph.y, glyph.atlas_min, glyph.atlas_max))
        .collect::<Vec<_>>()
    });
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
  for key in ["Ctrl+Z", REDO, "Ctrl+Z"] {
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
}

#[test]
fn name_value_that_is_replaced_takes_what_one_types_next() {
  let with_the_keys = |screen: &mut Screen| {
    screen.key("Tab");
    screen.key("Tab");
    screen.key("Enter");
  };
  let with_the_pointer = |screen: &mut Screen| screen.click("replace-header");
  for replaces in [with_the_keys as fn(&mut Screen), with_the_pointer] {
    let mut shown = Shown::of(Value::Saved, "DATABASE_URI", "");
    replaces(&mut shown.screen);
    shown.screen.settle();
    assert_eq!(shown.pressed(), [Press::Replace]);
    assert_eq!(shown.screen.focus().as_deref(), Some("value-header"));
    shown.screen.write(SECRET);
    assert_eq!(shown.typed(), SECRET);
    shown.says_nothing_of(SECRET);
  }
}

#[test]
fn name_value_takes_no_focus_that_nobody_has_given_it() {
  let mut shown = Shown::of(Value::Saved, "DATABASE_URI", "");
  shown.screen.click("name-header");
  shown.change(|pair| pair.value = Value::Locked);
  assert!(shown.screen.is_there("value-header"));
  assert_eq!(shown.screen.focus().as_deref(), Some("name-header"));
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
  shown.change(|pair| pair.wrong_value = Some(REFUSED.to_owned()));
  assert!(shown.screen.shows(REFUSED));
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
  assert!(both.find("A name has").unwrap() < both.find(REFUSED).unwrap());
  assert_eq!(
    shown.screen.said("name-header", "a11y_invalid").as_deref(),
    Some("true")
  );
}

#[test]
fn name_value_opens_and_folds_what_is_wrong() {
  let mut shown = Shown::of(Value::Locked, "Authorization", SECRET);
  let pair = shown.pair.clone();
  let high = |screen: &mut simpleharness_ui::screen::Screen| screen.bounds("header").height;
  for (lasts, wrong) in [(OPENS, Some(REFUSED)), (FOLDS, None)] {
    let says = |_: &mut _| pair.update(|pair| pair.wrong_value = wrong.map(str::to_owned));
    shown.screen.glides(lasts, high, says);
  }
}

#[test]
fn name_value_has_an_orange_edge_only_where_it_is_wrong() {
  for (value, field) in [
    (Value::Locked, "value-header"),
    (Value::Open, "value-header"),
    (Value::Saved, "saved-header"),
  ] {
    let shown = Shown::of(value, "Authorization", SECRET);
    let mut paper = Paper(shown.screen);
    paper.hold_still();
    for (name_edge, value_edge) in [
      (Shade::Edge, Shade::Edge),
      (Shade::Attention, Shade::Edge),
      (Shade::Edge, Shade::Attention),
    ] {
      let wrong = |edge| (edge == Shade::Attention).then(|| REFUSED.to_owned());
      shown
        .pair
        .update(|pair| (pair.wrong_name, pair.wrong_value) = (wrong(name_edge), wrong(value_edge)));
      for theme in both() {
        paper.theme.set(theme);
        paper.rest();
        let what = format!("{value:?} {theme:?}");
        assert_eq!(paper.edge("name-header"), Some(name_edge.value(theme)), "{what}");
        assert_eq!(paper.edge(field), Some(value_edge.value(theme)), "{what}");
        assert_eq!(paper.ink("name-header"), rgb(Shade::Text, theme), "{what}");
        let ink = if value == Value::Saved {
          Shade::Soft
        } else {
          Shade::Text
        };
        assert_eq!(paper.ink(field), rgb(ink, theme), "{what}");
        if name_edge != value_edge {
          assert_eq!(ink_below(&mut paper, field), rgb(Shade::Attention, theme), "{what}");
        }
      }
    }
  }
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
fn name_value_leads_to_what_changes_the_value() {
  for (value, id) in [
    (Value::Open, "value-header"),
    (Value::Locked, "value-header"),
    (Value::Saved, "replace-header"),
  ] {
    let mut shown = Shown::of(value, "X-Team", "timetables");
    shown.pair.update(|pair| pair.is_busy = true);
    shown.screen.settle();
    shown
      .pair
      .update(|pair| (pair.is_busy, pair.times_led_to_value) = (false, 1));
    shown.screen.settle();
    assert_eq!(shown.screen.focus().as_deref(), Some(id), "{value:?}");
    shown.screen.key("Shift+Tab");
    shown
      .pair
      .update(|pair| pair.wrong_value = Some("It is refused.".to_owned()));
    shown.screen.settle();
    assert_eq!(shown.screen.focus().as_deref(), Some("name-header"), "only once");
    shown.pair.update(|pair| pair.id = "made-anew".into());
    shown.screen.settle();
    let again = id.replace("header", "made-anew");
    assert_ne!(shown.screen.focus(), Some(again), "it was led to before");
  }
}

#[test]
fn name_value_does_not_render_while_one_types() {
  let mut shown = Shown::of(Value::Open, "X-Team", "");
  shown.screen.click("value-header");
  shown.screen.settle();
  let renders = shown.screen.renders(|screen| screen.write("timetables"));
  for component in ["Fields", "ValueField"] {
    assert_eq!(renders.get(component), None, "{renders:?}");
  }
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
fn name_value_a_secret_without_a_name_is_replaced_and_typed() {
  let mut alone = Alone::of(DIALOG, true, None);
  assert!(alone.screen.shows("Client secret Saved Replace"));
  alone.screen.click("replace-client-secret");
  alone.screen.settle();
  assert_eq!(*alone.pressed.lock().unwrap(), [Press::Replace]);
  assert_eq!(alone.screen.focus().as_deref(), Some("value-client-secret"));
  let renders = alone.screen.renders(|screen| screen.write(SECRET));
  assert_eq!(renders.get("ValueField"), None, "{renders:?}");
  assert_eq!(alone.typed(), SECRET);
  assert!(!alone.screen.is_there("lock-client-secret"));
  says_nothing_of(&mut alone.screen, ["client-secret", "value-client-secret"], SECRET);
  for key in ["Ctrl+A", "Ctrl+C", "Ctrl+X"] {
    alone.screen.key(key);
  }
  assert_eq!(alone.screen.copied(), None);
  alone.secret.update(|secret| secret.is_busy = true);
  alone.screen.settle();
  alone.screen.write("more");
  assert_eq!(alone.typed(), SECRET);
}

#[test]
fn name_value_a_secret_without_a_name_says_what_is_wrong_with_it() {
  for (is_saved, field) in [(true, "saved-client-secret"), (false, "value-client-secret")] {
    let Alone { screen, secret, .. } = Alone::of(DIALOG, is_saved, None);
    let mut paper = Paper(screen);
    paper.hold_still();
    for (wrong, edge) in [(None, Shade::Edge), (Some(TYPE_AGAIN), Shade::Attention)] {
      secret.update(|secret| secret.wrong = wrong.map(str::to_owned));
      for theme in both() {
        paper.theme.set(theme);
        paper.rest();
        assert_eq!(paper.edge(field), Some(edge.value(theme)), "saved {is_saved} {theme:?}");
        let is_wrong = if wrong.is_some() { "true" } else { "false" };
        assert_eq!(paper.said(field, "a11y_invalid").as_deref(), Some(is_wrong));
        assert_eq!(paper.shows(TYPE_AGAIN), wrong.is_some());
        if wrong.is_some() {
          assert_eq!(ink_below(&mut paper, field), rgb(Shade::Attention, theme));
        }
      }
    }
  }
}

#[test]
fn name_value_a_secret_without_a_name_fits_where_there_is_little_room() {
  let long = "TIMETABLES_OF_ALL_HARBOURS_".repeat(8);
  for width in [160, 248] {
    for is_saved in [true, false] {
      let mut alone = Alone::of((width, 300), is_saved, Some(&long));
      alone.secret.update(|secret| secret.typed.set(long.clone()));
      alone.screen.settle();
      assert_eq!(
        alone.screen.sticks_out_of("all"),
        [""; 0],
        "saved {is_saved} in {width}"
      );
    }
  }
}

#[test]
fn name_value_stands_in_a_list_that_can_grow() {
  let (adds, is_busy) = (Arc::new(AtomicUsize::new(0)), Signal::new(false));
  let shown = Shown::of(Value::Open, "X-Team", "timetables").pair;
  let mut screen = {
    let (adds, is_busy) = (adds.clone(), is_busy.clone());
    Screen::of(DIALOG, move |_| {
      let adds = adds.clone();
      Pairs {
        id: "headers".into(),
        label: "Headers".into(),
        add: "Add header".into(),
        note: "The lock keeps a value.".into(),
        pairs: vec![("header".into(), shown.get().into())],
        is_busy: is_busy.get(),
        adds: ElementRef::new(),
        on_add: Arc::new(move || {
          adds.fetch_add(1, Ordering::Relaxed);
        }),
      }
      .into()
    })
  };
  let measures = [
    ("headers", 0.0, 512.0),
    ("add-headers", 0.0, 28.0),
    ("header", 36.0, 36.0),
  ];
  for (id, top, side) in measures {
    let part = screen.bounds(id);
    let own = if id == "headers" { part.width } else { part.height };
    assert_eq!((part.y, own), (top, side), "{id}");
  }
  let add = screen.bounds("add-headers");
  assert_eq!(add.x + add.width, 512.0);
  assert_eq!(screen.said("headers", "a11y_name").as_deref(), Some("Headers"));
  screen.click("add-headers");
  screen.key("Enter");
  assert_eq!(adds.load(Ordering::Relaxed), 2);
  is_busy.set(true);
  screen.settle();
  screen.click("add-headers");
  assert_eq!(adds.load(Ordering::Relaxed), 2);
}

#[test]
fn name_value_says_what_is_behind_more_only_until_it_is_open() {
  let is_open = Signal::new(false);
  let mut screen = Screen::of(DIALOG, move |_| {
    let (shown, opens) = (is_open.get(), is_open.clone());
    more("more", "More options", "time limit", shown, move || opens.set(!shown))
  });
  let row = screen.bounds("more");
  assert_eq!((row.x, row.width, row.height), (0.0, 512.0, 28.0));
  for (is_open, says) in [("false", "More options · time limit"), ("true", "More options")] {
    assert!(screen.text("more").ends_with(says));
    assert_eq!(screen.said("more", "a11y_expanded").as_deref(), Some(is_open));
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some("more"));
    screen.key("Enter");
    screen.settle();
  }
  assert!(screen.shows("time limit"));
  screen.click("more");
  screen.settle();
  assert!(!screen.shows("time limit"));
}

#[test]
fn name_value_a_line_looks_the_same_but_takes_nothing_while_it_is_tried() {
  let (text, is_busy) = (Signal::new("uvx mcp-grafana".to_owned()), Signal::new(false));
  let screen = {
    let (text, is_busy) = (text.clone(), is_busy.clone());
    Screen::of(DIALOG, move |_| {
      let line = line("Command", &text, is_busy.get()).state(CODE, true).id("line");
      Column::new().id("all").child(line).into()
    })
  };
  let mut paper = Paper(screen);
  paper.hold_still();
  for theme in both() {
    paper.theme.set(theme);
    for busy in [false, true] {
      is_busy.set(busy);
      paper.rest();
      assert_eq!(paper.edge("line"), Some(Shade::Edge.value(theme)), "{theme:?} {busy}");
      assert_eq!(paper.ink("line"), rgb(Shade::Text, theme), "{theme:?} {busy}");
    }
  }
  paper.click("line");
  paper.write("!");
  assert_eq!(text.get_untracked(), "uvx mcp-grafana");
  is_busy.set(false);
  paper.settle();
  paper.write("!");
  assert_eq!(text.get_untracked(), "uvx mcp-grafana!");
}

#[test]
fn name_value_says_which_header_its_cross_removes() {
  let mut shown = Shown::of(Value::Open, "", "");
  let screen = &mut shown.screen;
  assert_eq!(screen.label("remove-header"), "Remove this header");
  screen.click("name-header");
  screen.write("Authorization");
  screen.settle();
  assert_eq!(screen.label("remove-header"), "Remove Authorization");
}

#[test]
fn name_value_the_ring_around_more_leaves_its_arrow_room() {
  let screen = Screen::of(DIALOG, move |_| {
    let more = more("more", "More options", "time limit", false, || {});
    Column::new().padding(24.0).child(more).into()
  });
  let mut paper = Paper(screen);
  paper.hold_still();
  paper.click("more");
  paper.rest();
  assert!(paper.lines().is_empty(), "nobody has used a key");
  paper.key("Shift+Tab");
  paper.key("Tab");
  paper.rest();
  let ring = paper.lines()[0];
  let arrow = paper.read().inks.iter().map(|ink| ink.0).fold(f32::MAX, f32::min);
  assert!((24.0..32.0).contains(&arrow), "{arrow}");
  assert!(ring.x + 6.0 < arrow, "{ring:?} touches the arrow at {arrow}");
  let button = paper.bounds("more");
  assert_eq!((ring.y, ring.height), (button.y, button.height), "a list would cut it");
}
