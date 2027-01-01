use lurq::core::Signal;
use simpleharness::place::{Dialog, Pane, Place, Seen};
use simpleharness_link::messages::Ask;
use simpleharness_link::project::{Folder, FolderKind};

use crate::support::scene::{self, CLAUDE, CSV, FERRY_TIMES, Far};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const OF_THE_PAGE: [&str; 3] = ["Ctrl+Enter", "Ctrl+N", "Esc"];

#[derive(Clone)]
struct Heard(Signal<Vec<&'static str>>);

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

#[test]
fn keys_that_nobody_has_taken_come_last_in_the_window() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  for (id, dialog) in dialogs() {
    assert!(!screen.is_there(id), "{id} is there before {dialog:?}");
    screen.desk.dialogs.open(dialog.clone());
    screen.settle();
    assert!(screen.is_there(id), "{id} is not there for {dialog:?}");
    let ids = screen.ids("");
    assert_eq!(ids.last().map(String::as_str), Some("keys"), "{dialog:?}: {ids:?}");
    screen.desk.dialogs.close_all();
    screen.turn();
  }
}

#[test]
fn dialogs_dim_the_title_bar_with_the_page() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  for (id, dialog) in dialogs() {
    let dims = usize::from(dialog != Dialog::Search);
    screen.desk.dialogs.open(dialog);
    screen.turn();
    assert_eq!(screen.ids("scrim-").len(), dims, "{id}");
  }
}

fn dialogs() -> Vec<(&'static str, Dialog)> {
  let account = CLAUDE.to_owned();
  let folder = Folder {
    path: r"E:\".to_owned(),
    kind: FolderKind::Drive,
  };
  let becomes_a_project = Dialog::Folder {
    folder: folder.clone(),
    trusted_by: None,
    takes_draft: false,
  };
  let is_trusted = Dialog::Folder {
    folder,
    trusted_by: Some(FERRY_TIMES.to_owned()),
    takes_draft: false,
  };
  let there = Dialog::ChooseFolder {
    trusted_by: None,
    takes_draft: false,
  };
  let project = FERRY_TIMES.to_owned();
  let picture = Dialog::Picture {
    pictures: [Seen::Attached(scene::attached())].into(),
    at: 0,
  };
  let removed = Dialog::RemoveAccount {
    account: account.clone(),
  };
  let edited = Dialog::EditApi {
    name: "OpenRouter".to_owned(),
  };
  let server = "GitHub".to_owned();
  let changed = Dialog::Server {
    server: Some(server.clone()),
  };
  vec![
    ("folder-question", becomes_a_project),
    ("folder-question", is_trusted),
    ("choose-folder-dialog", there),
    ("remove-project", Dialog::RemoveProject { project }),
    ("search-chats", Dialog::Search),
    ("delete-chat", Dialog::DeleteChat { chat: CSV }),
    ("picture-over", picture),
    ("remove-account", removed),
    ("add-account", Dialog::AddAccount { agent: None }),
    ("key-of", Dialog::Key { account }),
    ("key-of", Dialog::DeepSeekKey),
    ("add-api", Dialog::AddApi),
    ("edit-api", edited),
    ("remove-server", Dialog::RemoveServer { server }),
    ("server-form", Dialog::Server { server: None }),
    ("server-form", changed),
    ("closing", Dialog::Closing),
  ]
}

#[test]
fn keys_do_nothing_behind_what_lies_over_the_window() {
  let stage = Stage::with(scene::world_with(scene::csv(Far::Asked)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let pane = Pane::Changes { file: None };
  let desk = screen.desk.clone();
  let heard = Heard::new();
  for (_, dialog) in dialogs() {
    // Anew each time: the last one that came is asked first, and so keeps the keys from the window once the dialog is gone.
    let _listens = OF_THE_PAGE.map(|key| {
      let heard = heard.clone();
      desk.keys.listen(key, move || {
        heard.0.update(|all| all.push(key));
        true
      })
    });
    desk.side.open(pane.clone());
    desk.dialogs.open(dialog.clone());
    screen.settle();
    stage.forget_asked();
    for key in OF_THE_PAGE {
      // Ctrl+Enter presses the button that has the focus, and in a question that one closes it.
      if !desk.dialogs.is_open() {
        desk.dialogs.open(dialog.clone());
        screen.settle();
      }
      screen.key(key);
    }
    screen.settle();
    assert_eq!(heard.take(), [""; 0], "behind {dialog:?}");
    let answered = stage.asked(|ask| match ask {
      Ask::Answer { question, .. } => Some(*question),
      _ => None,
    });
    assert!(answered.is_empty(), "something was allowed behind {dialog:?}");
    assert_eq!(desk.places.now().get_untracked(), Place::Chat(CSV), "behind {dialog:?}");
    assert!(desk.side.is_open(&pane), "a pane was closed behind {dialog:?}");
    desk.dialogs.close_all();
    screen.turn();
    for key in OF_THE_PAGE {
      screen.key(key);
    }
    assert_eq!(heard.take(), OF_THE_PAGE, "after {dialog:?}");
  }
}
