use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, with_synthetic_input};
use lurq::components::{self, Column};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::controls::{Rename, icon_button, quiet};
use simpleharness_ui::copy::copy;
use simpleharness_ui::dialog::choice;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::reply::Reply;
use simpleharness_ui::rows::{Mark, ProjectRow, row};
use simpleharness_ui::screen;
use simpleharness_ui::step::{Opens, State, Step, Word, step};
use simpleharness_ui::theme::Space;

use crate::support::Screen;

#[derive(Clone, Default)]
struct Pressed(Arc<Mutex<Vec<String>>>);

impl Pressed {
  fn add(&self, what: &str) {
    self.0.lock().unwrap().push(what.to_owned());
  }

  fn adds(&self, what: &'static str) -> impl Fn() + Send + Sync + Clone + 'static {
    let own = self.clone();
    move || own.add(what)
  }

  fn take(&self) -> Vec<String> {
    std::mem::take(&mut self.0.lock().unwrap())
  }
}

fn rows(pressed: &Pressed) -> Screen {
  let pressed = pressed.clone();
  Screen::of((600, 400), move |ctx| {
    let (file, remove, project, new) = (
      pressed.adds("file"),
      pressed.adds("remove"),
      pressed.adds("project"),
      pressed.adds("new"),
    );
    let remove = icon_button("x", "Remove").id("remove").on_click(move |_| remove());
    let new = icon_button("plus", "New chat").id("new").on_click(move |_| new());
    let project = ProjectRow {
      id: "project".into(),
      name: None,
      folder: "ferry-times".to_owned(),
      differs_in: None,
      elsewhere: None,
      folded: Some((3, Some(Mark::Works))),
      is_selected: false,
      buttons: vec![new.mount(ctx)],
      on_click: Arc::new(project),
    };
    let choices = ["claude", "codex"].map(|agent| {
      let choose = pressed.adds(agent);
      choice(agent, "globe", agent, "Signs in", agent == "codex", choose)
    });
    Column::new()
      .child(
        row("csv.rs")
          .id("file")
          .control(remove.mount(ctx))
          .on_click(move |_| file()),
      )
      .child(project)
      .child(row("Only says something").id("says"))
      .with_children(choices)
      .into()
  })
}

#[test]
fn presses_on_a_button_in_a_row_are_not_on_the_row() {
  let pressed = Pressed::default();
  let mut screen = rows(&pressed);
  for id in ["file", "remove", "project", "new"] {
    screen.click(id);
    assert_eq!(pressed.take(), [id]);
  }
  // The ring before the button is no control: the row is pressed there as everywhere.
  let button = screen.bounds("new");
  let (x, y) = (button.x - 12.0, button.center().1);
  screen.click_at(x, y, MouseButton::Left, 1);
  assert_eq!(pressed.take(), ["project"]);
}

#[test]
fn presses_come_from_the_keyboard_too() {
  let pressed = Pressed::default();
  let mut screen = rows(&pressed);
  for id in ["file", "remove", "project", "new", "claude", "codex"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
    for key in ["Enter", "Space"] {
      screen.key(key);
      assert_eq!(pressed.take(), [id], "by {key}");
    }
  }
}

#[test]
fn presses_by_a_held_key_happen_once() {
  let pressed = Pressed::default();
  let mut screen = rows(&pressed);
  for id in ["file", "remove"] {
    screen.key("Tab");
    for key in ["Enter", "Space"] {
      screen.hold(key, 5);
      assert_eq!(pressed.take(), [id], "by {key}");
    }
  }
}

fn swaps(pressed: &Pressed) -> Screen {
  let (pressed, is_waiting) = (pressed.clone(), Signal::new(false));
  Screen::of((600, 400), move |ctx| {
    let presses = Keys::of(ctx).presses().clone();
    let (adds, turns, waits) = (pressed.clone(), is_waiting.clone(), is_waiting.get());
    let (control, says) = if waits {
      ("cancel", "Cancel")
    } else {
      ("sign-in", "Sign in")
    };
    let does = move || {
      adds.add(control);
      turns.set(!waits);
    };
    let more = presses.once("more", pressed.adds("more"));
    Column::new()
      .spacing(Space::Xl)
      .child(quiet(says).id("help").on_click(presses.once(control, does)).mount(ctx))
      .child(quiet("Show more").id("more").on_click(more).mount(ctx))
      .into()
  })
}

#[test]
fn presses_of_a_double_click_do_not_reach_what_the_first_one_has_brought() {
  let pressed = Pressed::default();
  let mut screen = swaps(&pressed);
  screen.click("help");
  screen.wait(DOUBLE / 2);
  screen.click("help");
  assert_eq!(pressed.take(), ["sign-in"]);
  screen.wait(DOUBLE / 2);
  screen.click("help");
  assert_eq!(
    pressed.take(),
    ["cancel"],
    "the press that was lost begins no new pause"
  );

  screen.click("more");
  screen.click("more");
  assert_eq!(pressed.take(), ["more", "more"], "it is still the same control");
}

fn project(pressed: &Pressed) -> Element {
  let project = ProjectRow {
    id: "project".into(),
    name: None,
    folder: "ferry-times".to_owned(),
    differs_in: None,
    elsewhere: None,
    folded: None,
    is_selected: false,
    buttons: Vec::new(),
    on_click: Arc::new(pressed.adds("project")),
  };
  project.into()
}

fn ran(pressed: &Pressed) -> Step {
  let link = pressed.adds("link");
  step("step", State::Done { after: None }, "Read")
    .about([Word::Link("src/import/csv.rs".to_owned())])
    .opens(Opens::Below { is_open: false }, Arc::new(pressed.adds("step")))
    .on_link(Arc::new(move |_| link()))
}

fn reply(pressed: &Pressed) -> Element {
  let page = pressed.adds("page");
  let reply = Reply {
    id: "reply".into(),
    text: "[here](https://example.org)".into(),
    grows: false,
    on_press: Arc::new(move |_| page()),
  };
  reply.into()
}

#[test]
fn presses_of_a_double_click_reach_nothing_that_comes_under_the_pointer() {
  const AT_THE_LEFT: f32 = 5.0;
  type Draws = fn(&Pressed) -> Element;
  let all: [(&str, &str, Draws); 5] = [
    ("project", "project", project),
    ("step", "step", |pressed| ran(pressed).about([]).into()),
    ("step-0", "link", |pressed| ran(pressed).into()),
    ("reply", "page", reply),
    ("copy", "cargo test", |_| copy("copy", "cargo test".into())),
  ];
  for (id, does, draws) in all {
    let (pressed, is_there) = (Pressed::default(), Signal::new(true));
    let mut screen = Screen::of((600, 400), {
      let (pressed, is_there) = (pressed.clone(), is_there.clone());
      move |ctx| {
        let brings = {
          let is_there = is_there.clone();
          Keys::of(ctx).presses().once("brings", move || is_there.set(true))
        };
        match is_there.get() {
          true => Column::new().child(draws(&pressed)).into(),
          false => components::Button::empty().size(600.0, 400.0).on_click(brings).into(),
        }
      }
    });
    let place = screen.bounds(id);
    let (x, y) = (place.x + AT_THE_LEFT, place.center().1);
    is_there.set(false);
    screen.settle();
    let presses = |screen: &mut Screen| {
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
      let heard = pressed.take().into_iter().chain(screen.copied());
      heard.collect::<Vec<_>>()
    };
    assert_eq!(presses(&mut screen), [""; 0], "{id}");
    screen.wait(DOUBLE / 2);
    assert!(screen.is_there(id));
    assert_eq!(presses(&mut screen), [""; 0], "{id}");
    screen.wait(DOUBLE);
    assert_eq!(presses(&mut screen), [does], "{id}");
  }
}

fn unfolds(pressed: &Pressed, is_open: &Signal<bool>) -> Screen {
  let (pressed, is_open) = (pressed.clone(), is_open.clone());
  Screen::of((600, 400), move |ctx| {
    let presses = Keys::of(ctx).presses().clone();
    let (adds, opens, open) = (pressed.clone(), is_open.clone(), is_open.get());
    let more = presses.once("more", move || {
      adds.add("more");
      opens.set(true);
    });
    let more = quiet("Show more").id("more").on_click(more).mount(ctx);
    let line = |id: &'static str| {
      let line = quiet(id).id(id).on_click(presses.once(id, pressed.adds(id)));
      Column::new().key(id).child(line)
    };
    let (haiku, opus) = (line("haiku"), open.then(|| line("opus")));
    Column::new().child(haiku).with_children(opus).child(more).into()
  })
}

#[test]
fn presses_reach_nothing_that_came_while_they_waited_for_a_frame() {
  let (pressed, is_open) = (Pressed::default(), Signal::new(false));
  let mut screen = unfolds(&pressed, &is_open);
  let (x, y) = screen.bounds("more").center();
  let press = |screen: &mut screen::Screen| screen.click_at(x, y, MouseButton::Left, 1);
  screen.frames_take(DOUBLE * 2);
  is_open.set(true);
  screen.turn();
  screen.frames_take(Duration::ZERO);
  assert!(screen.is_there("opus"));
  screen.pressed_before(DOUBLE, press);
  assert_eq!(pressed.take(), [""; 0]);
  screen.pressed_before(DOUBLE, |screen| screen.click("haiku"));
  assert_eq!(pressed.take(), ["haiku"], "it was there before");
  press(&mut screen);
  assert_eq!(pressed.take(), ["opus"], "it is on the screen now");
}

#[test]
fn presses_of_a_tool_that_drives_the_window_are_made_when_they_come() {
  let (pressed, is_open) = (Pressed::default(), Signal::new(false));
  for mut screen in [unfolds(&pressed, &is_open), changes_places(&pressed)] {
    let (x, y) = screen.bounds("haiku").center();
    let press = |screen: &mut screen::Screen| screen.click_at(x, y, MouseButton::Left, 1);
    screen.wait(DOUBLE * 4);
    is_open.set(true);
    press(&mut screen);
    screen.wait(DOUBLE);
    pressed.take();
    let (x, y) = screen.bounds("opus").center();
    let press = |screen: &mut screen::Screen| screen.click_at(x, y, MouseButton::Left, 1);
    screen.pressed_before(DOUBLE * 2, press);
    assert_eq!(pressed.take(), [""; 0], "a person pressed before the line was there");
    screen.pressed_before(DOUBLE * 2, |screen| with_synthetic_input(|| press(screen)));
    assert_eq!(pressed.take(), ["opus"]);
  }
}

#[test]
fn presses_reach_nothing_that_is_built_and_not_drawn_yet() {
  let (pressed, is_open) = (Pressed::default(), Signal::new(false));
  let mut screen = unfolds(&pressed, &is_open);
  let (x, y) = screen.bounds("more").center();
  let press = |screen: &mut screen::Screen| screen.click_at(x, y, MouseButton::Left, 1);
  screen.before_the_next_frame(|screen| {
    press(screen);
    assert!(screen.is_there("opus"));
    screen.wait(DOUBLE * 2);
    screen.pressed_before(DOUBLE / 2, press);
  });
  assert_eq!(pressed.take(), ["more"]);
  press(&mut screen);
  assert_eq!(pressed.take(), ["opus"], "it is on the screen now");

  is_open.set(false);
  screen.settle();
  screen.before_the_next_frame(|screen| {
    is_open.set(true);
    press(screen);
    assert!(screen.is_there("opus"));
  });
  assert_eq!(pressed.take(), [""; 0], "the press itself has let it be built");
  press(&mut screen);
  assert_eq!(pressed.take(), ["opus"]);
}

#[test]
fn presses_reach_nothing_that_is_drawn_and_not_on_the_screen_yet() {
  let (pressed, is_open) = (Pressed::default(), Signal::new(false));
  let mut screen = unfolds(&pressed, &is_open);
  let (x, y) = screen.bounds("more").center();
  let press = |screen: &mut screen::Screen| screen.click_at(x, y, MouseButton::Left, 1);
  screen.draws_on_another_thread();
  screen.frames_take(DOUBLE * 2);
  press(&mut screen);
  screen.frames_take(Duration::ZERO);
  press(&mut screen);
  assert_eq!(pressed.take(), ["more"]);
  screen.wait(Duration::from_millis(100));
  press(&mut screen);
  assert_eq!(pressed.take(), ["opus"]);
}

#[test]
fn presses_are_heard_after_the_clock_was_set_back() {
  let pressed = Pressed::default();
  let mut screen = rows(&pressed);
  screen.backstage.at("2026-03-12 13:20");
  for id in ["file", "remove", "project", "new"] {
    screen.click(id);
    assert_eq!(pressed.take(), [id]);
  }
}

fn changes_places(pressed: &Pressed) -> Screen {
  let (pressed, is_first) = (pressed.clone(), Signal::new(false));
  Screen::of((600, 400), move |ctx| {
    let presses = Keys::of(ctx).presses().clone();
    let mut line = |id: &'static str| {
      let (adds, is_first) = (pressed.clone(), is_first.clone());
      let does = move || {
        adds.add(id);
        is_first.set(true);
      };
      let line = quiet(id).id(id).on_click(presses.once(id, does)).mount(ctx);
      Column::new().key(id).child(line)
    };
    let (haiku, opus) = (line("haiku"), line("opus"));
    let lines = if is_first.get() { [opus, haiku] } else { [haiku, opus] };
    Column::new().with_children(lines).into()
  })
}

#[test]
fn presses_reach_nothing_that_moved_below_them_while_they_waited_for_a_frame() {
  let pressed = Pressed::default();
  let mut screen = changes_places(&pressed);
  let (x, y) = screen.bounds("haiku").center();
  let press = |screen: &mut screen::Screen| screen.click_at(x, y, MouseButton::Left, 1);
  screen.frames_take(DOUBLE * 2);
  press(&mut screen);
  screen.frames_take(Duration::ZERO);
  screen.pressed_before(DOUBLE / 2, press);
  assert_eq!(pressed.take(), ["haiku"]);
  press(&mut screen);
  assert_eq!(pressed.take(), ["opus"]);
}

#[test]
fn presses_of_a_key_are_heard_right_after_the_pointer() {
  let pressed = Pressed::default();
  let mut screen = swaps(&pressed);
  screen.click("help");
  assert_eq!(screen.focus().as_deref(), Some("help"));
  screen.key("Enter");
  screen.key("Space");
  assert_eq!(pressed.take(), ["sign-in", "cancel", "sign-in"]);
}

struct Tools {
  menu: Handle,
}

impl Component for Tools {
  type Props = PressedProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { menu: Handle::new(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let web = ctx.props::<PressedProps>().0.adds("web");
    let tools = item("Web search").id("web").keeps_open(true).on_select(web);
    Column::new()
      .child(self.menu.on(quiet("Tools")).id("tools").mount(ctx))
      .child(menu(&self.menu).item(tools))
  }
}

#[derive(Clone)]
struct PressedProps(Pressed);

impl PartialEq for PressedProps {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0.0, &other.0.0)
  }
}

struct Efforts {
  menu: Handle,
  second: Handle,
}

impl Component for Efforts {
  type Props = PressedProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      menu: Handle::new(ctx),
      second: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let pressed = ctx.props::<PressedProps>().0.clone();
    let line = |name: &'static str| item(name).id(name).on_select(pressed.adds(name));
    let second = menu(&self.second).items(["Low", "High"].map(line));
    let menu = menu(&self.menu)
      .items(["Opus", "Sonnet"].map(line))
      .opens(item("Effort").id("effort"), second);
    let page = Keys::of(ctx).presses().once("page", pressed.adds("page"));
    Column::new()
      .child(self.menu.on(quiet("Models")).id("models").mount(ctx))
      .child(components::Button::empty().size(600.0, 360.0).on_click(page))
      .child(menu)
  }
}

#[test]
fn presses_of_a_double_click_on_a_line_do_not_reach_what_was_below_its_menu() {
  let pressed = Pressed::default();
  let props = PressedProps(pressed.clone());
  let mut screen = Screen::of((600, 400), move |ctx| ctx.mount::<Efforts>(props.clone()));
  for (line, opens) in [("Sonnet", None), ("High", Some("effort"))] {
    screen.click("models");
    opens.into_iter().for_each(|id| screen.click(id));
    screen.settle();
    let (x, y) = screen.bounds(line).center();
    let mut presses = |pause| {
      screen.wait(pause);
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
      pressed.take()
    };
    assert_eq!(presses(DOUBLE), [line]);
    assert_eq!(presses(DOUBLE / 2), [""; 0], "after {line}");
    assert_eq!(presses(DOUBLE), ["page"], "after {line}");
    screen.wait(DOUBLE);
  }
}

#[test]
fn presses_by_a_held_key_switch_once() {
  let pressed = Pressed::default();
  let props = PressedProps(pressed.clone());
  let mut screen = Screen::of((600, 400), move |ctx| ctx.mount::<Tools>(props.clone()));
  screen.key("Tab");
  screen.key("Enter");
  assert!(screen.is_there("web"));
  for key in ["Enter", "Space"] {
    screen.hold(key, 5);
    assert_eq!(pressed.take(), ["web"], "by {key}");
    assert!(screen.is_there("web"));
  }
}

#[test]
fn presses_find_what_a_row_says_of_itself() {
  let pressed = Pressed::default();
  let mut screen = rows(&pressed);
  assert_eq!(screen.label("file"), "csv.rs");
  assert_eq!(screen.said("file", "a11y_role").as_deref(), Some("button"));
  assert_eq!(screen.said("says", "a11y_role").as_deref(), Some("listitem"));
  assert_eq!(screen.said("claude", "a11y_checked").as_deref(), Some("false"));
  assert_eq!(screen.said("codex", "a11y_checked").as_deref(), Some("true"));
}

struct Named {
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
struct NamedProps {
  pressed: Pressed,
  is_open: Signal<bool>,
  refuses: Signal<bool>,
  refused: Signal<Option<Arc<str>>>,
}

impl PartialEq for NamedProps {
  fn eq(&self, other: &Self) -> bool {
    self.is_open.id() == other.is_open.id()
  }
}

impl Component for Named {
  type Props = NamedProps;

  fn create(ctx: &mut Ctx) -> Self {
    let own = ctx.props::<NamedProps>().clone();
    let (saves, cancels) = (own.clone(), own);
    Self {
      save: Arc::new(move |name| {
        saves.pressed.add(&name);
        if saves.refuses.get_untracked() {
          saves.refused.set(Some("There is one with this name.".into()));
        } else {
          saves.is_open.set(false);
        }
      }),
      cancel: Arc::new(move || {
        cancels.pressed.add("cancel");
        cancels.is_open.set(false);
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let NamedProps { is_open, refused, .. } = ctx.props::<NamedProps>().clone();
    let field = is_open.get().then(|| {
      Element::from(Rename {
        id: "name".into(),
        label: "Name of the chat".into(),
        name: "Last CSV row missing".into(),
        width: 300.0,
        refused: refused.get(),
        beside: false,
        save: self.save.clone(),
        cancel: self.cancel.clone(),
      })
    });
    Column::new()
      .child(quiet("Elsewhere").id("elsewhere"))
      .with_children(field)
  }
}

fn named(pressed: &Pressed) -> (Screen, NamedProps) {
  let props = NamedProps {
    pressed: pressed.clone(),
    is_open: Signal::new(true),
    refuses: Signal::new(false),
    refused: Signal::new(None),
  };
  let own = props.clone();
  let mut screen = Screen::of((600, 400), move |ctx| ctx.mount::<Named>(own.clone()));
  screen.click("name");
  (screen, props)
}

#[test]
fn presses_save_a_name_once() {
  for (how, writes, saved) in [
    ("Enter", " again", "Last CSV row missing again"),
    ("held", " again", "Last CSV row missing again"),
    ("elsewhere", " again", "Last CSV row missing again"),
    ("Esc", " again", "cancel"),
    ("Enter", "", "cancel"),
    ("elsewhere", "", "cancel"),
    ("Enter", "  ", "cancel"),
  ] {
    let pressed = Pressed::default();
    let (mut screen, _) = named(&pressed);
    screen.key("End");
    if !writes.is_empty() {
      screen.write(writes);
    }
    match how {
      "held" => screen.hold("Enter", 5),
      "elsewhere" => screen.click("elsewhere"),
      key => screen.key(key),
    }
    screen.settle();
    assert_eq!(pressed.take(), [saved], "{how} after “{writes}”");
    assert!(!screen.is_there("name"));
  }
}

#[test]
fn presses_try_a_refused_name_again() {
  let pressed = Pressed::default();
  let (mut screen, props) = named(&pressed);
  props.refuses.set(true);
  screen.key("End");
  screen.write("!");
  screen.hold("Enter", 5);
  assert_eq!(pressed.take(), ["Last CSV row missing!"]);
  assert!(screen.shows("There is one with this name."));
  screen.click("elsewhere");
  assert_eq!(pressed.take(), [""; 0]);
  assert!(screen.is_there("name"));
  screen.click("name");
  screen.key("Enter");
  assert_eq!(pressed.take(), ["Last CSV row missing!"]);
  props.refuses.set(false);
  screen.key("End");
  screen.write("!");
  screen.click("elsewhere");
  assert_eq!(pressed.take(), ["Last CSV row missing!!"]);
  assert!(!screen.is_there("name"));
}
