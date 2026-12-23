#![allow(dead_code)]

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::screen::{self, Backstage, PATIENCE};
use simpleharness_ui::window::Around;

pub struct Screen {
  pub backstage: Arc<Backstage>,
  pub keys: Keys,
  pub dialogs: Dialogs<Own>,
  pub in_front: Signal<bool>,
  pub theme: Signal<Theme>,
  screen: screen::Screen,
}

impl Screen {
  pub fn of(size: (u32, u32), draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let backstage = Arc::new(Backstage::new());
    let clock = backstage.clock.clone();
    backstage.runtime().spawn(async move { clock.tick().await });
    let (dialogs, in_front, theme) = (Dialogs::default(), Signal::new(true), Signal::new(Theme::default()));
    let keys = Keys::new(dialogs.clone(), in_front.clone());
    let around = Around {
      clock: backstage.clock.clone(),
      keys: keys.clone(),
      dialogs: dialogs.clone(),
      theme: Memo::new({
        let theme = theme.clone();
        move || theme.get()
      }),
    };
    let mut screen = screen::Screen::new(&backstage, size);
    screen.show_part(around, |_| {}, draws);
    Self {
      backstage,
      keys,
      dialogs,
      in_front,
      theme,
      screen,
    }
  }

  #[track_caller]
  pub fn until(&mut self, what: &str, holds: impl FnMut(&mut Self) -> bool) {
    self.until_within(PATIENCE, what, holds);
  }

  #[track_caller]
  pub fn until_within(&mut self, patience: Duration, what: &str, holds: impl FnMut(&mut Self) -> bool) {
    screen::until_within(self, patience, what, holds);
  }

  #[track_caller]
  pub fn renders(&mut self, does: impl FnOnce(&mut Self)) -> BTreeMap<&'static str, usize> {
    screen::renders(self, does)
  }
}

impl Deref for Screen {
  type Target = screen::Screen;

  fn deref(&self) -> &screen::Screen {
    &self.screen
  }
}

impl DerefMut for Screen {
  fn deref_mut(&mut self) -> &mut screen::Screen {
    &mut self.screen
  }
}
