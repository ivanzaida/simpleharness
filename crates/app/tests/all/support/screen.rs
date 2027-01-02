use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::app::window::WindowHandle;
use lurq::layout::quad::QuadContent;
use lurq::node::Element;
use simpleharness::computers::{Computers, Reaches};
use simpleharness::desk::Desk;
use simpleharness::devices::Another;
use simpleharness::frame::Frame;
use simpleharness::known::Opening;
use simpleharness::place::Place;
use simpleharness::start::TEXTS;
use simpleharness::web::Web;
use simpleharness_link::chat::ChatId;
use simpleharness_link::runner::Runner;
use simpleharness_link::settings::Theme;
use simpleharness_ui::i18n;
use simpleharness_ui::screen::{self, Cost, PATIENCE};

use super::runner::Door;
use super::stage::Stage;
use super::web::Played;

pub const SIZE: (u32, u32) = (1536, 900);

/// `Screen::on(light(&stage))`: a screen that is there already only becomes light.
pub fn light(stage: &Stage) -> &Stage {
  stage.change(|world| world.settings.general.theme = Theme::Light);
  stage
}

/// The runners of other computers by the numbers that the relay has for these.
struct Others(BTreeMap<&'static str, (Arc<Door>, Arc<Played>)>);

impl Others {
  fn of(others: &[(&'static str, &Stage)]) -> Self {
    let others = others.iter();
    Self(
      others
        .map(|(id, stage)| (*id, (Arc::new(stage.door()), stage.own_web())))
        .collect(),
    )
  }
}

impl Reaches for Others {
  fn reach(&self, another: &Another) -> (Arc<dyn Runner>, Arc<dyn Web>) {
    let (door, web) = self.0[&*another.id].clone();
    (door, web)
  }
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

  /// A window that works with other computers as well. They are there, unless the keeper of `stage` says otherwise.
  pub fn with_others(stage: &'s Stage, others: &[(&'static str, &Stage)]) -> (Self, Computers) {
    let mut own = Self::new(stage, SIZE);
    let computers = Computers::with_others(own.desk.clone(), true, Others::of(others));
    own.screen.show::<Frame>(computers.clone());
    own.begin();
    let listed = stage.keeper.stands().devices;
    let is_listed = |id: &str| listed.iter().any(|device| device.id == id);
    let has_to_be = others
      .iter()
      .filter(|(id, stage)| is_listed(id) && stage.is_reached())
      .count();
    own.until("the other computers are there", |_| {
      let others = computers.others().get_untracked();
      let are_there = others.iter().filter(|desk| desk.known.has_begun().get_untracked());
      are_there.count() == has_to_be
    });
    (own, computers)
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

  /// Each text that is seen in it, with how far it stands below its upper edge.
  #[track_caller]
  pub fn stands_in(&mut self, id: &str) -> Vec<(i32, String)> {
    let region = self.bounds(id);
    let painted = self.painted().into_iter();
    let inside = painted.filter(|quad| {
      let is_beside = quad.x >= region.x && quad.x < region.x + region.width;
      is_beside && quad.y < region.y + region.height && quad.y + quad.height > region.y
    });
    let texts = inside.filter_map(|quad| {
      let text = match quad.content {
        QuadContent::Text { text, .. } => text,
        QuadContent::RichText { spans, .. } => spans.iter().map(|span| &*span.text).collect(),
        _ => return None,
      };
      Some(((quad.y - region.y).round() as i32, text))
    });
    texts.collect()
  }

  /// Without waiting for anything else, so that it is seen as it stands at first.
  #[track_caller]
  pub fn stands_at_first_in(&mut self, id: &str) -> Vec<(i32, String)> {
    self.until_in_a_frame(id);
    self.stands_in(id)
  }

  #[track_caller]
  fn until_in_a_frame(&mut self, id: &str) {
    for _ in 0..1000 {
      if self.is_there(id) {
        return;
      }
      self.turn();
      std::thread::sleep(Duration::from_millis(1));
    }
    panic!("`{id}` does not come");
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
