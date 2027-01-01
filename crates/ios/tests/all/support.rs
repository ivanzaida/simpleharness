use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

use lurq::app::window::SafeAreaInsets;
use simpleharness_ios::around::Around;
use simpleharness_ios::frame::Frame;
use simpleharness_ios::kept::Kept;
use simpleharness_ios::look;
use simpleharness_ios::phone::Connection;
use simpleharness_ios::start::TEXTS;
use simpleharness_link::chat::ChatId;
use simpleharness_ui::i18n;
use simpleharness_ui::screen::{Backstage, Screen};
use tempfile::TempDir;

pub use self::computer::{Computer, MINI, STUDIO};
pub use self::iphone::Iphone;
pub use self::relay::{RELAY, Relay};

pub mod computer;
mod iphone;
mod relay;

const IPHONE_17: (u32, u32) = (402, 874);
const EDGES: SafeAreaInsets = SafeAreaInsets {
  top: 62.0,
  right: 0.0,
  bottom: 34.0,
  left: 0.0,
  keyboard: 0.0,
};
const KEYBOARD: f32 = 302.0;

/// The app on an iPhone, with a relay and computers that the test plays.
pub struct App {
  screen: Screen,
  pub backstage: Arc<Backstage>,
  pub connection: Connection,
  pub relay: Relay,
  pub iphone: Iphone,
  _folder: TempDir,
}

impl Deref for App {
  type Target = Screen;

  fn deref(&self) -> &Screen {
    &self.screen
  }
}

impl DerefMut for App {
  fn deref_mut(&mut self) -> &mut Screen {
    &mut self.screen
  }
}

pub fn alone() -> App {
  shown(Relay::new(vec![studio()]))
}

pub fn studio() -> Computer {
  Computer::new(STUDIO, "STUDIO", true)
}

pub fn connected() -> App {
  connected_to(vec![studio()])
}

pub fn connected_to_two() -> App {
  connected_to(vec![
    Computer::new(STUDIO, "STUDIO", false),
    Computer::new(MINI, "Mini PC", false),
  ])
}

pub fn connected_to(computers: Vec<Computer>) -> App {
  let relay = Relay::new(computers);
  relay.connects();
  shown(relay)
}

fn shown(relay: Relay) -> App {
  let backstage = Arc::new(Backstage::new());
  let folder = tempfile::tempdir().unwrap();
  let iphone = Iphone::default();
  let around = Around {
    reaches: Arc::new(relay.clone()),
    system: Arc::new(iphone.clone()),
    kept: Kept::read(folder.path(), backstage.runtime()),
    clock: backstage.clock.clone(),
    runtime: backstage.runtime(),
  };
  let connection = Connection::new(around);
  let mut screen = Screen::new(&backstage, IPHONE_17);
  look::install(screen.app());
  i18n::install(screen.app(), &[TEXTS]);
  screen.keeps_clear(EDGES);
  screen.show::<Frame>(connection.clone());
  screen.settle();
  screen.hold_still();
  App {
    screen,
    backstage,
    connection,
    relay,
    iphone,
    _folder: folder,
  }
}

pub fn opens(chat: ChatId) -> App {
  let mut app = connected();
  app.presses(&format!("chat-{chat}"));
  app
}

impl App {
  pub fn studio(&self) -> Computer {
    self.relay.computer(STUDIO)
  }

  /// Without a pointer: where a sheet stands on the screen is not in the bounds of what is in it.
  #[track_caller]
  pub fn presses(&mut self, id: &str) {
    self.press_without_a_pointer(id);
    self.rests();
  }

  /// A sheet comes and goes by a timer besides its motion.
  #[track_caller]
  pub fn rests(&mut self) {
    self.settle();
    self.draws_in(Duration::from_millis(1600));
    self.settle();
  }

  #[track_caller]
  pub fn holds(&mut self, id: &str) {
    self.hold_with_finger(id);
    self.rests();
  }

  #[track_caller]
  pub fn writes(&mut self, id: &str, text: &str) {
    self.begins_to_write_in(id);
    self.write(text);
    self.settle();
  }

  #[track_caller]
  pub fn searches(&mut self, words: &str) {
    self.presses("search");
    assert_eq!(self.focus().as_deref(), Some("query"));
    self.write(words);
    self.settle();
  }

  pub fn keyboard_goes(&mut self) {
    self.keeps_clear(EDGES);
    self.settle();
  }

  pub fn keyboard_comes(&mut self) {
    self.keeps_clear(SafeAreaInsets {
      bottom: EDGES.bottom + KEYBOARD,
      keyboard: KEYBOARD,
      ..EDGES
    });
    self.settle();
  }
}
