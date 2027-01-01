use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::app::window::WindowHandle;
use lurq::node::Element;
use simpleharness::computers::Computers;
use simpleharness::desk::Desk;
use simpleharness::frame::Frame;
use simpleharness::known::Opening;
use simpleharness::place::Place;
use simpleharness::start::TEXTS;
use simpleharness::web::Web;
use simpleharness_link::chat::ChatId;
use simpleharness_link::settings::Theme;
use simpleharness_ui::i18n;
use simpleharness_ui::screen::{self, Cost, PATIENCE};

use super::stage::Stage;

pub const SIZE: (u32, u32) = (1536, 900);

/// `Screen::on(light(&stage))`: a screen that is there already only becomes light.
pub fn light(stage: &Stage) -> &Stage {
  stage.change(|world| world.settings.general.theme = Theme::Light);
  stage
}

pub struct Screen<'s> {
  pub stage: &'s Stage,
  pub desk: Desk,
  screen: screen::Screen,
}

impl<'s> Screen<'s> {
  pub fn on(stage: &'s Stage) -> Self {
    let mut own = Self::new(stage, SIZE);
    own.screen.show::<Frame>(own.desk.clone().into());
    own.begin();
    own
  }

  /// For what the app asks of its window: that of a screen does not tell.
  pub fn with(stage: &'s Stage, window: WindowHandle) -> Self {
    let mut own = Self::new(stage, SIZE);
    own.desk = stage.desk_of(window);
    own.screen.show::<Frame>(own.desk.clone().into());
    own.begin();
    own
  }

  /// With pages of a real browser, which only a window shows.
  pub fn browsing(stage: &'s Stage, web: Arc<dyn Web>) -> Self {
    let mut own = Self::new(stage, SIZE);
    own.desk = stage.desk_with(own.screen.window(), web);
    own.screen.show::<Frame>(own.desk.clone().into());
    own.begin();
    own.screen.has_a_window();
    own
  }

  pub fn of(stage: &'s Stage, size: (u32, u32), draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let mut own = Self::new(stage, size);
    let desk = own.desk.clone();
    let computers = Computers::from(desk.clone());
    let provides = move |ctx: &mut Ctx| {
      ctx.provide(desk.clone());
      ctx.provide(computers.clone());
    };
    own.screen.show_part(own.desk.around(), provides, draws);
    own.begin();
    own
  }

  fn new(stage: &'s Stage, size: (u32, u32)) -> Self {
    let screen = screen::Screen::new(&stage.backstage, size);
    i18n::add(screen.app(), &TEXTS);
    Self {
      stage,
      desk: stage.desk_of(screen.window()),
      screen,
    }
  }

  fn begin(&mut self) {
    if !self.stage.is_reached() {
      self.turn();
      return;
    }
    let known = self.desk.known.clone();
    self.until("the runner has told what there is", |_| {
      known.has_begun().get_untracked() && known.remembered().is_read.get_untracked()
    });
    if let Some(seen) = self.stage.world(|world| world.seen.clone()) {
      known.remembered().seen.set(Arc::new(seen));
      self.turn();
    }
  }

  #[track_caller]
  pub fn open(&mut self, chat: ChatId) {
    self.desk.places.go(Place::Chat(chat));
    let known = self.desk.known.clone();
    self.until("the chat is there", |_| {
      let shown = known.shown().get_untracked();
      shown.number.get_untracked() == Some(chat) && shown.opening.get_untracked() == Opening::There
    });
  }

  pub fn dot(&mut self, id: &str) -> Option<String> {
    let says = self.said(id, "a11y_description");
    says.filter(|says| ["New", "Needs you"].contains(&says.as_str()))
  }

  /// An answered card stays for a moment, so that the next one can come in its place.
  #[track_caller]
  pub fn until_gone(&mut self, card: &str) {
    self.until(&format!("`{card}` is gone"), |screen| {
      screen.wait(Duration::from_millis(100));
      !screen.is_there(card)
    });
  }

  pub fn hears_a_key_on_the_page(&mut self) -> bool {
    let has_heard = Arc::new(AtomicBool::new(false));
    let hears = has_heard.clone();
    let _listening = self.desk.keys.listen("F9", move || {
      hears.store(true, Ordering::Relaxed);
      true
    });
    self.key("F9");
    has_heard.load(Ordering::Relaxed)
  }

  #[track_caller]
  pub fn is_dimmed(&mut self, id: &str) -> bool {
    let own = self.controls().into_iter().find(|control| control.id == id);
    let own = own.unwrap_or_else(|| panic!("nobody can press {id}"));
    own.is_unavailable || self.points_at(&own).iter().all(|at| at.is_disabled)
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
  pub fn cost(&mut self, does: impl FnOnce(&mut Self)) -> Cost {
    screen::cost(self, does)
  }

  #[track_caller]
  pub fn renders(&mut self, does: impl FnOnce(&mut Self)) -> BTreeMap<&'static str, usize> {
    screen::renders(self, does)
  }
}

impl Deref for Screen<'_> {
  type Target = screen::Screen;

  fn deref(&self) -> &screen::Screen {
    &self.screen
  }
}

impl DerefMut for Screen<'_> {
  fn deref_mut(&mut self) -> &mut screen::Screen {
    &mut self.screen
  }
}
