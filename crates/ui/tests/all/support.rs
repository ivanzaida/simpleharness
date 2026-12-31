#![allow(dead_code)]

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::layout::quad::Quad;
use lurq::node::Element;
use lurq::node::color::Color;
use simpleharness_link::settings::Theme;
use simpleharness_ui::dialogs::{Dialog, Dialogs, Own};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::screen::{self, Backstage, PATIENCE};
use simpleharness_ui::theme::Shade;
use simpleharness_ui::window::Around;

pub struct Screen<D: Dialog = Own> {
  pub backstage: Arc<Backstage>,
  pub keys: Keys,
  pub dialogs: Dialogs<D>,
  pub in_front: Signal<bool>,
  pub theme: Signal<Theme>,
  screen: screen::Screen,
}

impl Screen {
  pub fn of(size: (u32, u32), draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    Self::in_theme(Theme::default(), size, draws)
  }

  pub fn in_theme(theme: Theme, size: (u32, u32), draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    Self::begin(theme, size, |screen, around| screen.show_part(around, |_| {}, draws))
  }
}

impl<D: Dialog> Screen<D> {
  pub fn of_window<C: Component>(theme: Theme, size: (u32, u32), props: impl FnOnce(Around<D>) -> C::Props) -> Self {
    Self::begin(theme, size, |screen, around| screen.show::<C>(props(around)))
  }

  fn begin(theme: Theme, size: (u32, u32), shows: impl FnOnce(&mut screen::Screen, Around<D>)) -> Self {
    let backstage = Arc::new(Backstage::new());
    let clock = backstage.clock.clone();
    backstage.runtime().spawn(async move { clock.tick().await });
    let (dialogs, in_front, theme) = (Dialogs::default(), Signal::new(true), Signal::new(theme));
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
    shows(&mut screen, around);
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

  /// From above, how high and how much of each is seen.
  #[track_caller]
  pub fn scrims(&self) -> Vec<(f32, f32, f32)> {
    let rgb = |color: Color| [color.r(), color.g(), color.b()];
    let (list, shade) = (self.drawn(), Shade::Scrim.value(self.theme.get_untracked()));
    let mut all: Vec<_> = list
      .rects
      .iter()
      // lurq fades a single rectangle by its colour, without a layer.
      .filter(|rect| rect.x == 0.0 && rect.color.a() > 0 && rgb(rect.color) == rgb(shade))
      .map(|rect| {
        let layers = list.layers.iter();
        let around = layers.filter(|layer| (layer.start_order..layer.end_order).contains(&rect.order));
        let seen: f32 = around.map(|layer| layer.opacity).product();
        (rect.y, rect.height, seen * f32::from(rect.color.a()) / f32::from(shade.a()))
      })
      .collect();
    all.sort_by(|one, other| one.0.total_cmp(&other.0));
    all
  }

  /// lurq draws it, and gives it presses, only once the pointer is over what scrolls.
  #[track_caller]
  pub fn bar_beside(&mut self, id: &str) -> Quad {
    self.hover(id);
    self.settle();
    let of = self.bounds(id);
    let is_bar = |quad: &Quad| {
      quad.width == 4.0 && quad.height > 20.0 && quad.y <= of.y + of.height && quad.y + quad.height > of.y
    };
    let mut bars: Vec<_> = self.painted().into_iter().filter(is_bar).collect();
    assert_eq!(bars.len(), 1, "bars beside {id}");
    bars.remove(0)
  }
}

impl<D: Dialog> Deref for Screen<D> {
  type Target = screen::Screen;

  fn deref(&self) -> &screen::Screen {
    &self.screen
  }
}

impl<D: Dialog> DerefMut for Screen<D> {
  fn deref_mut(&mut self) -> &mut screen::Screen {
    &mut self.screen
  }
}
