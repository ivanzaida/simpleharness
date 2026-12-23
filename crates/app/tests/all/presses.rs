//! What a press does in the parts that are made of others: a row with a button in it, the field for another name, and a
//! button that asks the runner.

use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::{Effect, Signal};
use lurq::node::Element;
use simpleharness::errand::Errand;
use simpleharness::parts::controls::{Rename, icon_button, quiet};
use simpleharness::parts::dialog::choice;
use simpleharness::parts::menu::{Handle, item, menu};
use simpleharness::parts::rows::{Mark, ProjectRow, row};
use simpleharness_link::messages::Ask;

use crate::support::scene::CSV;
use crate::support::screen::Screen;
use crate::support::stage::Stage;

/// What was pressed, in the order it was.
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

fn rows<'s>(stage: &'s Stage, pressed: &Pressed) -> Screen<'s> {
  let pressed = pressed.clone();
  Screen::of(stage, (600, 400), move |ctx| {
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
      name: "ferry-times".to_owned(),
      folded: Some((3, Some(Mark::Works))),
      buttons: vec![new.mount(ctx)],
      on_click: Arc::new(project),
    };
    let choices = ["claude", "codex"].map(|agent| {
      let choose = pressed.adds(agent);
      choice(agent, "asterisk", agent, "Signs in", agent == "codex", choose)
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
  let (stage, pressed) = (Stage::new(), Pressed::default());
  let mut screen = rows(&stage, &pressed);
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
  let (stage, pressed) = (Stage::new(), Pressed::default());
  let mut screen = rows(&stage, &pressed);
  for id in ["file", "remove", "project", "new", "claude", "codex"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
    for key in ["Enter", "Space"] {
      screen.key(key);
      assert_eq!(pressed.take(), [id], "by {key}");
    }
  }
}

/// What stands there after the first time has not been read.
#[test]
fn presses_by_a_held_key_happen_once() {
  let (stage, pressed) = (Stage::new(), Pressed::default());
  let mut screen = rows(&stage, &pressed);
  for id in ["file", "remove"] {
    screen.key("Tab");
    for key in ["Enter", "Space"] {
      screen.hold(key, 5);
      assert_eq!(pressed.take(), [id], "by {key}");
    }
  }
}

/// A menu that stays open while things in it are switched.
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

#[test]
fn presses_by_a_held_key_switch_once() {
  let (stage, pressed) = (Stage::new(), Pressed::default());
  let props = PressedProps(pressed.clone());
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| ctx.mount::<Tools>(props.clone()));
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
  let (stage, pressed) = (Stage::new(), Pressed::default());
  let mut screen = rows(&stage, &pressed);
  assert_eq!(screen.label("file"), "csv.rs");
  assert_eq!(screen.said("file", "a11y_role").as_deref(), Some("button"));
  assert_eq!(screen.said("says", "a11y_role").as_deref(), Some("listitem"));
  assert_eq!(screen.said("claude", "a11y_checked").as_deref(), Some("false"));
  assert_eq!(screen.said("codex", "a11y_checked").as_deref(), Some("true"));
}

/// The name of a chat, which can be changed where it stands.
struct Named {
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
struct NamedProps {
  pressed: Pressed,
  is_open: Signal<bool>,
  /// Whether the runner takes the next name.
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
        save: self.save.clone(),
        cancel: self.cancel.clone(),
      })
    });
    Column::new()
      .child(quiet("Elsewhere").id("elsewhere"))
      .with_children(field)
  }
}

fn named<'s>(stage: &'s Stage, pressed: &Pressed) -> (Screen<'s>, NamedProps) {
  let props = NamedProps {
    pressed: pressed.clone(),
    is_open: Signal::new(true),
    refuses: Signal::new(false),
    refused: Signal::new(None),
  };
  let own = props.clone();
  let mut screen = Screen::of(stage, (600, 400), move |ctx| ctx.mount::<Named>(own.clone()));
  screen.click("name");
  (screen, props)
}

#[test]
fn presses_save_a_name_once() {
  let stage = Stage::new();
  for (how, writes, saved) in [
    ("Enter", " again", "Last CSV row missing again"),
    ("held", " again", "Last CSV row missing again"),
    ("elsewhere", " again", "Last CSV row missing again"),
    ("Esc", " again", "cancel"),
    // Nothing was changed.
    ("Enter", "", "cancel"),
    ("elsewhere", "", "cancel"),
    ("Enter", "  ", "cancel"),
  ] {
    let pressed = Pressed::default();
    let (mut screen, _) = named(&stage, &pressed);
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
  let (stage, pressed) = (Stage::new(), Pressed::default());
  let (mut screen, props) = named(&stage, &pressed);
  props.refuses.set(true);
  screen.key("End");
  screen.write("!");
  screen.hold("Enter", 5);
  assert_eq!(pressed.take(), ["Last CSV row missing!"]);
  assert!(screen.shows("There is one with this name."));
  // Whoever looks elsewhere now has not asked for it once more. Whoever presses Enter has.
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

fn rename() -> Ask {
  Ask::Rename {
    chat: CSV,
    title: "Winter".to_owned(),
  }
}

/// Whether the button is busy, and what stands beside it.
type State = (bool, Option<String>);

/// Every state from now on.
fn states(errand: &Errand) -> (Arc<Mutex<Vec<State>>>, Effect) {
  let seen = Arc::new(Mutex::new(Vec::new()));
  let (errand, sees) = (errand.clone(), seen.clone());
  let watching = Effect::new(move || {
    let refused = errand.refused().map(|refusal| refusal.sentence);
    sees.lock().unwrap().push((errand.is_busy(), refused));
  });
  (seen, watching)
}

#[test]
fn presses_that_ask_the_runner_are_busy_until_all_is_done() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let errand = Errand::default();
  let (seen, _watching) = states(&errand);
  let was_busy = Pressed::default();
  let held = stage.holds(|ask| matches!(ask, Ask::Rename { .. }));
  for _ in 0..3 {
    let (own, is_busy) = (errand.clone(), was_busy.clone());
    errand.ask(&desk, rename(), move |_| {
      is_busy.add(if own.is_busy() { "busy" } else { "free" });
    });
  }
  stage.until("it was asked", || {
    !stage
      .asked(|ask| matches!(ask, Ask::Rename { .. }).then_some(()))
      .is_empty()
  });
  held.go();
  stage.until("it is done", || !errand.is_busy());
  assert_eq!(was_busy.take(), ["busy"], "the other two presses were none");
  assert_eq!(*seen.lock().unwrap(), [(false, None), (true, None), (false, None)]);
}

#[test]
fn presses_that_are_refused_say_so_when_they_are_over() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let errand = Errand::default();
  let (seen, _watching) = states(&errand);
  stage.refuses(
    |ask| matches!(ask, Ask::Rename { .. }),
    "There is a chat `Winter` already.",
  );
  errand.ask(&desk, rename(), |_| unreachable!("it was refused"));
  stage.until("it is refused", || errand.refused().is_some());
  errand.forget();
  let why = Some("There is a chat Winter already.".to_owned());
  assert_eq!(
    *seen.lock().unwrap(),
    [(false, None), (true, None), (false, why), (false, None)],
    "it was never free without a reason"
  );
}
