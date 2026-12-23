//! Keys that count on the whole page, and what lies over it.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness::keys::{self, Listening, Stroke};
use simpleharness::parts::controls::{input, quiet};
use simpleharness::parts::menu::{Handle, item, menu};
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
