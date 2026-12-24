use std::cell::RefCell;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::quad::QuadContent;
use lurq::node::Element;
use lurq::ui::Dialog;
use simpleharness_ui::controls::{field, growing, input, main, quiet};
use simpleharness_ui::dialog::{NARROW, WIDTH, buttons, choice, choices, dialog, question, refused, says};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::presses::DOUBLE;

use super::{LONG, bottom, right};
use crate::support::Screen;

const SIZE: (u32, u32) = (900, 600);

thread_local! {
  static HEARD: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn hears(what: &'static str) {
  HEARD.with_borrow_mut(|heard| heard.push(what));
}

fn heard() -> Vec<&'static str> {
  HEARD.take()
}

struct Asks {
  dialogs: Dialogs<Own>,
}

impl Component for Asks {
  type Props = Own;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (dialogs, own) = (self.dialogs.clone(), *ctx.props::<Own>());
    Column::new().child(quiet("Asks").id("asks").on_click(move |_| dialogs.open(own)))
  }
}

type Draws = fn(&mut Ctx, &Sheet, &Opened<Own>) -> Dialog;

#[derive(Clone)]
struct Drawing {
  opened: Opened<Own>,
  draws: Draws,
}

impl PartialEq for Drawing {
  fn eq(&self, other: &Self) -> bool {
    self.opened == other.opened
  }
}

struct Sheet {
  dialogs: Dialogs<Own>,
  name: Signal<String>,
  about: Signal<String>,
}

impl Sheet {
  fn draw(ctx: &mut Ctx, opened: Opened<Own>, draws: Draws) -> Element {
    let key = opened.number().to_string();
    ctx.mount_keyed::<Self>(&key, Drawing { opened, draws })
  }

  fn closes(&self, opened: &Opened<Own>, says: &'static str) -> impl Fn() + Clone + Send + Sync + 'static {
    let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
    move || {
      hears(says);
      dialogs.close(&opened);
    }
  }
}

impl Component for Sheet {
  type Props = Drawing;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      name: Signal::new(String::new()),
      about: Signal::new(String::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Drawing { opened, draws } = ctx.props::<Drawing>().clone();
    draws(ctx, self, &opened).id("dialog")
  }
}

fn asked(own: Own) -> Screen {
  let mut screen = Screen::of(SIZE, move |ctx| ctx.mount::<Asks>(own));
  screen.click("asks");
  screen.settle();
  screen
}

fn with_fields(ctx: &mut Ctx, sheet: &Sheet, opened: &Opened<Own>) -> Dialog {
  let (adds, cancels) = (sheet.closes(opened, "adds"), sheet.closes(opened, "cancels"));
  opened.on_enter(adds.clone());
  dialog(ctx, opened, "Add server")
    .child(says("Every agent can use it.").id("says"))
    .child(field("Name", input("Name", &sheet.name).id("name")))
    .child(field("About it", growing("About it", &sheet.about, 6).id("about")))
    .footer(buttons([
      quiet("Cancel").id("cancel").on_click(move |_| cancels()),
      main("Add server").id("add").on_click(move |_| adds()),
    ]))
}

const FIELDS: Own = Own {
  name: "fields",
  draws: |ctx, opened| Sheet::draw(ctx, opened, with_fields),
};

const STAYS: Own = Own {
  name: "stays",
  draws: |ctx, opened| {
    Sheet::draw(ctx, opened, |ctx, sheet, opened| {
      with_fields(ctx, sheet, opened).dismiss_on_escape(false)
    })
  },
};

const DELETE: Own = Own {
  name: "delete",
  draws: |ctx, opened| {
    Sheet::draw(ctx, opened, |ctx, sheet, opened| {
      let (deletes, cancels) = (sheet.closes(opened, "deletes"), sheet.closes(opened, "cancels"));
      question(ctx, opened, "Delete this chat?")
        .child(says("All that was said in it is gone for good."))
        .footer(buttons([
          quiet("Delete").id("delete").on_click(move |_| deletes()),
          main("Cancel").id("cancel").on_click(move |_| cancels()),
        ]))
    })
  },
};

const WAITS: Own = Own {
  name: "waits",
  draws: |ctx, opened| {
    Sheet::draw(ctx, opened, |ctx, sheet, opened| {
      let cancels = sheet.closes(opened, "cancels");
      dialog(ctx, opened, "Add account")
        .child(says("Go on in your browser."))
        .footer(buttons([
          quiet("Copy the address").id("copy"),
          main("Cancel").id("cancel").on_click(move |_| cancels()),
        ]))
    })
  },
};

const GOES_ON: Own = Own {
  name: "goes on",
  draws: |ctx, opened| {
    Sheet::draw(ctx, opened, |ctx, sheet, opened| {
      let (adds, cancels) = (sheet.about.clone(), sheet.closes(opened, "cancels"));
      let is_waiting = sheet.about.get() == "waits";
      opened.on_enter(move || adds.set("waits".to_owned()));
      let dialog = dialog(ctx, opened, "Add account");
      let dialog = match is_waiting {
        true => dialog.child(says("Go on in your browser.")),
        false => dialog.child(field("Name", input("Name", &sheet.name).id("name"))),
      };
      dialog.footer(buttons([main("Cancel").id("cancel").on_click(move |_| cancels())]))
    })
  },
};

const MANY_FIELDS: Own = Own {
  name: "many fields",
  draws: |ctx, opened| {
    Sheet::draw(ctx, opened, |ctx, sheet, opened| {
      let fields = (0..20).map(|number| field("Header", input("Header", &sheet.name).id(format!("header-{number}"))));
      with_fields(ctx, sheet, opened).children(fields)
    })
  },
};

const MANY_WORDS: Own = Own {
  name: "many words",
  draws: |ctx, opened| {
    Sheet::draw(ctx, opened, |ctx, sheet, opened| {
      let cancels = sheet.closes(opened, "cancels");
      question(ctx, opened, LONG)
        .children((0..60).map(|number| says(LONG).id(format!("words-{number}"))))
        .footer(buttons([main("Cancel").id("cancel").on_click(move |_| cancels())]))
    })
  },
};

#[test]
fn menus_dialogs_are_drawn_as_wide_as_they_are_and_in_the_middle() {
  for (own, width) in [(FIELDS, WIDTH), (DELETE, NARROW)] {
    let mut screen = asked(own);
    let dialog = screen.bounds("dialog");
    assert_eq!(dialog.width, width);
    assert_eq!(dialog.center(), (450.0, 300.0));
    let (cross, cancel) = (screen.bounds("dialog-close"), screen.bounds("cancel"));
    assert_eq!((cross.width, cross.height), (28.0, 28.0));
    assert_eq!(cross.y, dialog.y + 24.0);
    assert_eq!(right(&mut screen, "dialog-close"), dialog.x + width - 24.0);
    assert_eq!(cancel.height, 32.0);
    assert_eq!(bottom(&mut screen, "cancel"), dialog.y + dialog.height - 24.0);
  }
}

#[test]
fn menus_dialogs_begin_in_their_first_field_or_on_the_white_button() {
  for (own, begins) in [(FIELDS, "name"), (WAITS, "cancel")] {
    assert_eq!(asked(own).focus().as_deref(), Some(begins));
  }
  let mut screen = asked(DELETE);
  assert_eq!(screen.focus().as_deref(), Some("cancel"));
  screen.hold("Enter", 3);
  assert!(!screen.is_there("dialog"));
  assert_eq!(heard(), ["cancels"], "nothing is deleted by Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("asks"));
}

#[test]
fn menus_dialogs_do_the_main_thing_with_enter_but_not_in_a_field_of_several_lines() {
  let mut screen = asked(FIELDS);
  screen.click("about");
  screen.write("One");
  screen.key("Enter");
  screen.write("Two");
  assert_eq!(screen.value("about"), "One\nTwo");
  assert_eq!(heard(), [""; 0]);
  screen.click("name");
  screen.key("Enter");
  assert_eq!(heard(), ["adds"]);
  assert!(!screen.is_there("dialog"));
}

#[test]
fn menus_dialogs_close_with_esc_and_the_cross_and_give_the_focus_back() {
  for way in ["Esc", "cross", "cross by key"] {
    let mut screen = asked(FIELDS);
    match way {
      "Esc" => screen.key("Esc"),
      "cross" => screen.click("dialog-close"),
      _ => {
        screen.key("Shift+Tab");
        assert_eq!(screen.focus().as_deref(), Some("dialog-close"));
        screen.key("Enter");
      }
    }
    screen.settle();
    assert!(!screen.is_there("dialog"), "{way}");
    assert_eq!(screen.focus().as_deref(), Some("asks"), "{way}");
    assert_eq!(heard(), [""; 0], "{way}");
  }
}

#[test]
fn menus_dialogs_do_not_close_with_the_press_that_opened_them() {
  let mut screen = asked(FIELDS);
  let (x, y) = screen.bounds("dialog-close").center();
  screen.key("Esc");
  screen.settle();
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.dialogs.open(FIELDS);
  screen.wait(DOUBLE / 2);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert!(screen.is_there("dialog"));

  screen.wait(DOUBLE);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert!(!screen.is_there("dialog"));
}

#[test]
fn menus_dialogs_stay_if_they_are_told_to() {
  let mut screen = asked(STAYS);
  screen.key("Esc");
  screen.click("dialog-close");
  assert!(screen.is_there("dialog"));
  screen.key("Shift+Tab");
  assert_eq!(
    screen.focus().as_deref(),
    Some("add"),
    "nobody comes to a cross that does nothing"
  );
  screen.click("cancel");
  assert!(!screen.is_there("dialog"));
}

#[test]
fn menus_dialogs_cast_no_shadow() {
  let screen = asked(DELETE);
  let quads = screen.painted();
  let shadows = quads
    .iter()
    .filter(|quad| matches!(quad.content, QuadContent::BoxShadow(_)));
  assert_eq!(shadows.count(), 0);
}

#[test]
fn menus_dialogs_keep_the_focus_whatever_is_pressed() {
  for own in [FIELDS, DELETE] {
    let mut screen = asked(own);
    let first = screen.focus();
    let dialog = screen.bounds("dialog");
    let beside = [
      (10.0, 590.0),
      (dialog.x + 40.0, dialog.y + 30.0),
      (dialog.x + 40.0, dialog.y + 80.0),
    ];
    for (x, y) in beside {
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
      assert!(screen.is_there("dialog"));
      assert_eq!(screen.focus(), first, "after a press at {x}, {y}");
    }
    for key in ["Tab", "Shift+Tab"] {
      for _ in 0..8 {
        screen.key(key);
        let focus = screen.focus().unwrap();
        assert_ne!(focus, "asks", "{key}");
      }
    }
  }
}

#[test]
fn menus_dialogs_go_on_with_the_keyboard_when_the_field_that_had_the_focus_is_gone() {
  let mut screen = asked(GOES_ON);
  screen.key("Enter");
  screen.settle();
  assert!(screen.shows("Go on in your browser."));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("cancel"));

  let mut screen = asked(GOES_ON);
  screen.key("Enter");
  screen.settle();
  screen.key("Escape");
  screen.settle();
  assert!(!screen.shows("Go on in your browser."));
}

#[test]
fn menus_dialogs_scroll_between_their_heading_and_their_buttons() {
  let mut screen = asked(MANY_FIELDS);
  for height in [600, 420] {
    screen.resize(900, height);
    screen.settle();
    let dialog = screen.bounds("dialog");
    assert!(
      dialog.y >= 32.0 && dialog.y + dialog.height <= height as f32 - 32.0,
      "{dialog:?}"
    );
    assert!(screen.in_view("dialog-close") && screen.in_view("add") && !screen.in_view("header-19"));
  }
  let (cross, add) = (screen.bounds("dialog-close"), screen.bounds("add"));
  // The keyboard brings one there.
  for _ in 0..22 {
    screen.key("Tab");
  }
  screen.settle();
  assert!(screen.in_view("header-19"), "{:?} has the focus", screen.focus());
  assert_eq!((screen.bounds("dialog-close"), screen.bounds("add")), (cross, add));

  screen.resize(900, 1400);
  screen.settle();
  assert_eq!(
    screen.bounds("dialog").height,
    1200.0,
    "it stays away from the edge of a high window"
  );
}

#[test]
fn menus_dialogs_with_many_words_are_read_with_the_keyboard() {
  let mut screen = asked(MANY_WORDS);
  assert_eq!(screen.focus().as_deref(), Some("cancel"));
  assert!(screen.in_view("words-0") && !screen.in_view("words-59"));
  screen.key("Shift+Tab");
  screen.key("End");
  screen.settle();
  assert!(screen.in_view("words-59") && screen.in_view("cancel") && screen.in_view("dialog-close"));
  assert_eq!(screen.sticks_out_of("dialog"), [""; 0]);
}

#[test]
fn menus_dialogs_draw_only_what_is_typed_into() {
  let mut screen = asked(FIELDS);
  let renders = screen.renders(|screen| screen.write("S"));
  assert!(
    !renders.contains_key("Sheet") && !renders.contains_key("Drawn"),
    "{renders:?}"
  );
}

#[test]
fn menus_dialogs_let_one_choose() {
  let chosen = Signal::new("Workspace write");
  let mut screen = Screen::of((400, 400), {
    let chosen = chosen.clone();
    move |_| {
      let modes = [("read", "Workspace read"), ("write", "Workspace write")];
      let modes = modes.map(|(id, name)| {
        let chooses = chosen.clone();
        choice(id, "eye", name, LONG, chosen.get() == name, move || chooses.set(name))
      });
      Column::new()
        .id("all")
        .with_children(modes)
        .child(says(LONG))
        .child(refused(LONG))
        .into()
    }
  });
  assert_eq!(screen.said("write", "a11y_checked").as_deref(), Some("true"));
  let read = screen.bounds("read");
  assert!((72.0..76.0).contains(&read.height), "{read:?}");
  screen.click("read");
  assert_eq!(chosen.get_untracked(), "Workspace read");
  assert_eq!(screen.said("write", "a11y_checked").as_deref(), Some("false"));
  assert_eq!(screen.sticks_out_of("all"), [""; 0]);
}

#[test]
fn menus_dialogs_choose_nothing_with_an_arrow_key() {
  let chosen = Signal::new("write");
  let mut screen = Screen::of((400, 400), {
    let chosen = chosen.clone();
    move |_| {
      let modes = ["read", "write", "autopilot"].map(|id| {
        let chooses = chosen.clone();
        choice(id, "eye", id, LONG, chosen.get() == id, move || chooses.set(id))
      });
      Column::new()
        .child(quiet("Before").id("before"))
        .child(choices("Mode for new chats", modes))
        .child(quiet("After").id("after"))
        .into()
    }
  });
  screen.click("before");
  for (key, focus) in [
    ("Tab", "write"),
    ("Down", "autopilot"),
    ("Down", "read"),
    ("Left", "autopilot"),
    ("Tab", "after"),
    ("Shift+Tab", "write"),
    ("Right", "autopilot"),
  ] {
    screen.key(key);
    assert_eq!(screen.focus().as_deref(), Some(focus), "{key}");
    assert_eq!(chosen.get_untracked(), "write", "{key}");
  }
  screen.key("Space");
  assert_eq!(chosen.get_untracked(), "autopilot");
  screen.key("Up");
  screen.key("Enter");
  assert_eq!(chosen.get_untracked(), "write");
}
