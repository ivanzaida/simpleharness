//! Keys that count on the whole page, and what lies over it.

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::MenuKeys;
use simpleharness::desk::Desk;
use simpleharness::keys::{self, Listening, Stroke};
use simpleharness::parts::controls::{Rename, growing, input, quiet};
use simpleharness::parts::menu::{Handle, item, menu, search};
use simpleharness::place::{Dialog, Pane, Place, Seen};
use simpleharness_link::messages::Ask;
use simpleharness_link::project::{Folder, FolderKind};

use crate::support::scene::{self, CLAUDE, CSV, FERRY_TIMES, Far};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const OF_THE_PAGE: [&str; 3] = ["Ctrl+Enter", "Ctrl+N", "Esc"];

/// What the page has heard.
#[derive(Clone)]
struct Heard(Signal<Vec<&'static str>>);

impl PartialEq for Heard {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

impl Heard {
  fn new() -> Self {
    Self(Signal::new(Vec::new()))
  }

  fn take(&self) -> Vec<&'static str> {
    let heard = self.0.get_untracked();
    self.0.set(Vec::new());
    heard
  }
}

/// A page with a field, a button that has a menu, and the keys that count wherever the focus is.
struct Listens {
  text: Signal<String>,
  more: Handle,
  _keys: Vec<Listening>,
}

impl Component for Listens {
  type Props = Heard;

  fn create(ctx: &mut Ctx) -> Self {
    let heard = ctx.props::<Heard>().clone();
    let keys = OF_THE_PAGE.map(|key| {
      let heard = heard.clone();
      keys::on_page(ctx, key, move || {
        heard.0.update(|all| all.push(key));
        true
      })
    });
    Self {
      text: Signal::new(String::new()),
      more: Handle::new(ctx),
      _keys: keys.into(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
      .child(input("Message", &self.text).id("message"))
      .child(self.more.on(quiet("More")).id("more").mount(ctx))
      .child(menu(&self.more).item(item("Rename").id("rename")).id("menu"))
  }
}

fn listens<'s>(stage: &'s Stage, heard: &Heard) -> Screen<'s> {
  let heard = heard.clone();
  Screen::of(stage, (600, 400), move |ctx| ctx.mount::<Listens>(heard.clone()))
}

#[test]
fn keys_of_the_page_are_heard_wherever_the_focus_is() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let mut screen = listens(&stage, &heard);
  assert_eq!(screen.focus(), None);
  for focus in [None, Some("message"), Some("more")] {
    match focus {
      Some("message") => screen.click("message"),
      Some(_) => screen.key("Tab"),
      None => {}
    }
    assert_eq!(screen.focus().as_deref(), focus);
    for key in OF_THE_PAGE {
      screen.key(key);
      assert_eq!(heard.take(), [key], "with the focus on {focus:?}");
    }
  }
  // Nothing else is held down with it.
  for key in ["Ctrl+Shift+Enter", "Ctrl+Alt+N", "Enter", "Shift+Esc"] {
    screen.click("message");
    screen.key(key);
    assert_eq!(heard.take(), [""; 0], "{key}");
  }
}

#[test]
fn keys_of_the_page_are_not_heard_behind_a_menu() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let mut screen = listens(&stage, &heard);
  screen.click("more");
  screen.key("Ctrl+N");
  assert!(screen.is_there("rename"));
  screen.key("Esc");
  assert!(!screen.is_there("rename"));
  assert_eq!(heard.take(), [""; 0], "it has closed the menu, and that was all");

  // Enter chooses what has the focus in the menu, whatever is held down with it.
  screen.click("more");
  screen.key("Ctrl+Enter");
  assert!(!screen.is_there("rename"));
  assert_eq!(heard.take(), [""; 0]);
  screen.key("Ctrl+Enter");
  screen.key("Esc");
  assert_eq!(heard.take(), ["Ctrl+Enter", "Esc"]);
}

/// A button with a menu that is searched. The field in it is told of a key before the page is, and may have closed the menu
/// by then.
pub struct Models {
  text: Signal<String>,
  keys: MenuKeys,
  menu: Handle,
}

impl Component for Models {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      text: Signal::new(String::new()),
      keys: MenuKeys::new(ElementRef::new()),
      menu: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let models = menu(&self.menu)
      .keeps_focus(&self.keys)
      .child(search("Find a model", &self.text, &self.keys).id("find"))
      .item(item("Fable 5.2").id("fable"));
    Column::new()
      .child(self.menu.on(quiet("Models")).id("models").mount(ctx))
      .child(models)
  }
}

/// A page on which Enter counts wherever the focus is, and Esc.
struct Hears {
  _keys: [Listening; 2],
}

impl Component for Hears {
  type Props = Heard;

  fn create(ctx: &mut Ctx) -> Self {
    let heard = ctx.props::<Heard>().clone();
    let keys = ["Enter", "Esc"].map(|key| {
      let heard = heard.clone();
      keys::on_page(ctx, key, move || {
        heard.0.update(|all| all.push(key));
        true
      })
    });
    Self { _keys: keys }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().child(ctx.mount::<Models>(()))
  }
}

#[test]
fn keys_that_have_closed_a_menu_are_not_heard() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let page = heard.clone();
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| ctx.mount::<Hears>(page.clone()));
  for key in ["Enter", "Esc"] {
    screen.click("models");
    screen.click("find");
    screen.key(key);
    assert!(!screen.is_there("fable"), "{key} has closed the menu");
    assert_eq!(heard.take(), [""; 0]);
  }
  screen.key("Esc");
  assert_eq!(heard.take(), ["Esc"]);
}

/// Somebody closes what lies over the page and does not say that this was for the key.
#[test]
fn keys_that_were_for_something_over_the_page_are_not_heard() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let (page, menu) = (heard.clone(), Signal::new(false));
  let closes = menu.clone();
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| {
    let (menu, dialogs) = (closes.clone(), Desk::of(ctx).dialogs.clone());
    Column::new()
      .on_key_down(move |_| {
        menu.set(false);
        dialogs.close_all();
      })
      .child(ctx.mount::<Hears>(page.clone()))
      .into()
  });
  let _covers = screen.desk.keys.covers(menu.clone());
  menu.set(true);
  screen.key("Enter");
  assert_eq!(heard.take(), [""; 0]);
  screen.desk.dialogs.open(Dialog::Search);
  screen.key("Enter");
  assert_eq!(heard.take(), [""; 0]);
  screen.key("Enter");
  assert_eq!(heard.take(), ["Enter"]);
}

#[test]
fn keys_that_somebody_has_taken_are_not_heard() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let page = heard.clone();
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| {
    let takes = |event: KeyboardEvent| {
      if event.focus_within && event.key == "Escape" {
        event.stop_propagation();
      }
    };
    Column::new()
      .child(Column::new().on_key_down(takes).child(quiet("Card").id("card")))
      .child(ctx.mount::<Listens>(page.clone()))
      .into()
  });
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("card"));
  screen.key("Esc");
  screen.key("Ctrl+Enter");
  assert_eq!(heard.take(), ["Ctrl+Enter"]);
}

#[test]
fn keys_that_are_held_are_heard_once() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let mut screen = listens(&stage, &heard);
  for key in OF_THE_PAGE {
    screen.hold(key, 5);
    assert_eq!(heard.take(), [key], "what came up meanwhile has not been read");
    screen.key(key);
    assert_eq!(heard.take(), [key]);
  }
  // It was pressed for the menu, which is gone now.
  screen.click("more");
  screen.hold("Ctrl+Enter", 5);
  assert!(!screen.is_there("rename"));
  assert_eq!(heard.take(), [""; 0]);
}

/// A handler that wants to know whether the key is only held.
struct Counts {
  desk: Desk,
}

impl Component for Counts {
  type Props = Heard;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (keys, heard) = (self.desk.keys.clone(), ctx.props::<Heard>().clone());
    Column::new().on_key_down(move |event: KeyboardEvent| {
      if event.key == "Enter" {
        let what = if keys.is_held() { "held" } else { "pressed" };
        heard.0.update(|all| all.push(what));
      }
    })
  }
}

#[test]
fn keys_say_whether_they_are_only_held() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let counts = heard.clone();
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| ctx.mount::<Counts>(counts.clone()));
  screen.hold("Enter", 3);
  screen.key("Shift+Enter");
  assert_eq!(heard.take(), ["pressed", "held", "held", "pressed"]);
}

/// What one writes goes on, and what one opens with a key stays open.
#[test]
fn keys_that_are_held_act_once() {
  let (stage, heard) = (Stage::new(), Heard::new());
  let (page, lines) = (heard.clone(), Signal::new(String::new()));
  let text = lines.clone();
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| {
    let listens = ctx.mount::<Listens>(page.clone());
    Column::new()
      .child(growing("Lines", &text, 6).id("lines"))
      .child(listens)
      .into()
  });
  screen.click("lines");
  screen.hold("Enter", 3);
  screen.hold("Space", 3);
  assert_eq!(lines.get_untracked(), "\n\n\n   ");

  for key in ["Enter", "Space"] {
    screen.click("message");
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some("more"));
    screen.hold(key, 4);
    assert!(
      screen.is_there("rename"),
      "{key} has neither chosen something nor closed it again"
    );
    screen.key(key);
    assert!(!screen.is_there("rename"));
  }
}

/// lurq hangs the title bar behind the page, so the order is not the one on the screen.
#[test]
fn keys_that_nobody_has_taken_come_last_in_the_window() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let ids = screen.ids("");
  let place = |wanted: &str| ids.iter().position(|id| id == wanted).unwrap();
  assert!(place("page") < place("title-bar"));
  assert_eq!(place("keys"), ids.len() - 1, "{ids:?}");
  let bounds = screen.bounds("keys");
  assert_eq!((bounds.width, bounds.height), (0.0, 0.0));
}

#[test]
fn keys_in_a_field_for_a_name_are_its_own() {
  let (stage, heard, is_named) = (Stage::new(), Heard::new(), Signal::new(true));
  let (page, named) = (heard.clone(), is_named.clone());
  let cancel: Arc<dyn Fn() + Send + Sync> = {
    let named = named.clone();
    Arc::new(move || named.set(false))
  };
  let save: Arc<dyn Fn(String) + Send + Sync> = Arc::new(|_| {});
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| {
    let field = Rename {
      id: "name".into(),
      label: "Name of the chat".into(),
      name: "Last CSV row missing".into(),
      width: 300.0,
      refused: None,
      save: save.clone(),
      cancel: cancel.clone(),
    };
    Column::new()
      .child(ctx.mount::<Listens>(page.clone()))
      .with_children(named.get().then(|| Element::from(field)))
      .into()
  });
  screen.click("name");
  screen.hold("Esc", 3);
  assert!(!screen.is_there("name"));
  assert_eq!(heard.take(), [""; 0]);
  screen.key("Esc");
  assert_eq!(heard.take(), ["Esc"]);
}

/// A handler that does not want the key.
struct Passes {
  _keys: Listening,
}

impl Component for Passes {
  type Props = Heard;

  fn create(ctx: &mut Ctx) -> Self {
    let heard = ctx.props::<Heard>().clone();
    let pass = move || {
      heard.0.update(|all| all.push("passed"));
      false
    };
    Self {
      _keys: keys::on_page(ctx, "Ctrl+Enter", pass),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[test]
fn keys_go_to_the_last_one_that_wants_them() {
  let (stage, heard, is_there) = (Stage::new(), Heard::new(), Signal::new(true));
  let (page, shown) = (heard.clone(), is_there.clone());
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| {
    let passes = shown.get().then(|| ctx.mount_keyed::<Passes>("passes", page.clone()));
    let listens = ctx.mount_keyed::<Listens>("listens", page.clone());
    Column::new().child(listens).with_children(passes).into()
  });
  screen.key("Ctrl+Enter");
  let all = heard.take();
  assert!(all.contains(&"Ctrl+Enter"), "{all:?}");

  // Who is gone hears nothing.
  is_there.set(false);
  screen.turn();
  screen.key("Ctrl+Enter");
  assert_eq!(heard.take(), ["Ctrl+Enter"]);
}

/// One of each that can lie over the window.
fn dialogs() -> Vec<Dialog> {
  let account = CLAUDE.to_owned();
  let folder = Folder {
    path: r"E:\".to_owned(),
    kind: FolderKind::Drive,
  };
  vec![
    Dialog::Folder {
      folder: folder.clone(),
      trusted_by: None,
    },
    Dialog::Folder {
      folder,
      trusted_by: Some(FERRY_TIMES.to_owned()),
    },
    Dialog::RemoveProject {
      project: FERRY_TIMES.to_owned(),
    },
    Dialog::Search,
    Dialog::DeleteChat { chat: CSV },
    Dialog::Picture {
      pictures: [Seen::Attached(scene::picture())].into(),
      at: 0,
    },
    Dialog::RemoveAccount {
      account: account.clone(),
    },
    Dialog::AddAccount { agent: None },
    Dialog::Key { account },
    Dialog::DeepSeekKey,
    Dialog::AddApi,
    Dialog::EditApi {
      name: "OpenRouter".to_owned(),
    },
    Dialog::RemoveServer {
      server: "GitHub".to_owned(),
    },
    Dialog::Server { server: None },
    Dialog::Server {
      server: Some("GitHub".to_owned()),
    },
    Dialog::Closing,
  ]
}

#[test]
fn keys_do_nothing_behind_what_lies_over_the_window() {
  let stage = Stage::with(scene::world_with(scene::csv(Far::Asked)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let pane = Pane::Changes { file: None };
  let desk = screen.desk.clone();
  for dialog in dialogs() {
    desk.side.open(pane.clone());
    desk.dialogs.open(dialog.clone());
    screen.settle();
    stage.forget_asked();
    screen.key("Ctrl+N");
    screen.key("Ctrl+Enter");
    screen.key("Esc");
    screen.settle();
    let answered = stage.asked(|ask| match ask {
      Ask::Answer { question, .. } => Some(*question),
      _ => None,
    });
    assert!(answered.is_empty(), "something was allowed behind {dialog:?}");
    assert_eq!(desk.places.now().get_untracked(), Place::Chat(CSV), "behind {dialog:?}");
    assert!(desk.side.is_open(&pane), "a pane was closed behind {dialog:?}");
    desk.dialogs.close_all();
    screen.turn();
  }
}

#[test]
fn keys_are_written_as_the_window_writes_them() {
  let stroke = Stroke::from("Ctrl+Shift+N");
  assert_eq!((&*stroke.key, &*stroke.code), ("n", "KeyN"));
  assert!(stroke.ctrl && stroke.shift && !stroke.alt);
  for (written, key, code) in [
    ("Esc", "Escape", "Escape"),
    ("Enter", "Enter", "Enter"),
    ("Space", " ", "Space"),
    ("Ctrl+,", ",", "Comma"),
    ("Up", "ArrowUp", "ArrowUp"),
    ("7", "7", "Digit7"),
    ("F2", "F2", "F2"),
  ] {
    let stroke = Stroke::from(written);
    assert_eq!((&*stroke.key, &*stroke.code), (key, code), "{written}");
  }
}
