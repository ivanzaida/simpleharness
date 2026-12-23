use std::num::NonZeroIsize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::app::render_engine::RenderEngine;
use lurq::app::theme::MotionDuration;
use lurq::app::{App, Tree};
use lurq::components::{Column, Row};
use lurq::core::{ElementRect, Memo, Signal};
use lurq::layout::render_list::{RectCmd, RenderList};
use lurq::node::Element;
use lurq::raw_window_handle::{
  DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};
use simpleharness_link::settings::Theme;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::keys::{Keys, Stroke};
use simpleharness_ui::screen::{now, zone};
use simpleharness_ui::theme::{self, Radius, Shade};
use simpleharness_ui::window::{Around, chrome, pressable, title_bar};

use super::SIZE;

/// How much of something is seen, and how large, is only in what lurq hands to the graphics card.
pub struct Sight {
  app: App,
  tree: Tree,
  list: Arc<Mutex<Option<RenderList>>>,
  moment: Instant,
  pressed: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
  pub width: f32,
  pub seen: f32,
  pub scale: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Glyph {
  pub from_left: f32,
  pub size: (f32, f32),
}

type Draws = Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>;

#[derive(Clone)]
struct Page {
  around: Around<Own>,
  draws: Draws,
}

impl PartialEq for Page {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.draws, &other.draws)
  }
}

struct Window;

impl Component for Window {
  type Props = Page;

  fn create(ctx: &mut Ctx) -> Self {
    ctx.props::<Page>().around.clone().provide(ctx);
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Page { around, draws } = ctx.props::<Page>().clone();
    let bar = Row::new().child(pressable::<Own>(quiet("Details").id("details")));
    around.window(ctx, chrome(title_bar::<Own>(bar)), |ctx| {
      Column::new().background(Shade::Frame).child(draws(ctx)).into()
    })
  }
}

struct Pen(Arc<Mutex<Option<RenderList>>>);

impl RenderEngine for Pen {
  fn resize(&mut self, _: u32, _: u32) {}

  fn render(&mut self, list: &RenderList, _: WindowHandle<'_>, _: DisplayHandle<'_>) -> bool {
    *self.0.lock().unwrap() = Some(list.clone());
    true
  }
}

struct NoWindow;

impl HasWindowHandle for NoWindow {
  fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
    // SAFETY: nothing looks at the window, for a `Pen` draws in none.
    Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(NonZeroIsize::MIN).into()) })
  }
}

impl HasDisplayHandle for NoWindow {
  fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
    Ok(DisplayHandle::windows())
  }
}

impl Sight {
  pub fn of(draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let mut app = App::new();
    theme::install(&mut app);
    let list = Arc::new(Mutex::new(None));
    let mut tree = Tree::new();
    tree.resize(SIZE.0, SIZE.1);
    let pen = list.clone();
    tree.set_render_engine_factory(move || Box::new(Pen(pen.clone())));
    let dialogs = Dialogs::default();
    let around = Around {
      clock: Clock::standing(now(), zone()),
      keys: Keys::new(dialogs.clone(), Signal::new(true)),
      dialogs,
      theme: Memo::new(Theme::default),
    };
    let draws = Arc::new(draws);
    tree.mount_root::<Window>(&mut app, Page { around, draws });
    let moment = Instant::now();
    let mut sight = Self {
      app,
      tree,
      list,
      moment,
      pressed: moment,
    };
    sight.rest();
    sight
  }

  pub fn after(&mut self, time: Duration) {
    self.moment += time;
    self.tree.set_animation_clock(Some(self.moment));
    self.tree.request_redraw();
    self.tree.pass(&mut self.app, &NoWindow);
  }

  pub fn rest(&mut self) {
    for _ in 0..3 {
      self.after(Duration::from_secs(1));
    }
  }

  pub fn lasts(&self, duration: MotionDuration) -> Duration {
    self.app.theme().duration_value(duration)
  }

  pub fn reduce_motion(&mut self) {
    self.app.theme().set_reduced_motion(Some(true));
    self.rest();
  }

  pub fn is_there(&mut self, id: &str) -> bool {
    self.tree.get_element_by_id_mut(id).is_some()
  }

  pub fn focus(&self) -> Option<String> {
    self.tree.focused_element()?.id().map(str::to_owned)
  }

  #[track_caller]
  pub fn bounds(&mut self, id: &str) -> ElementRect {
    let element = self.tree.get_element_by_id_mut(id);
    element.and_then(|element| element.bounds()).unwrap()
  }

  #[track_caller]
  pub fn value(&mut self, id: &str) -> String {
    let field = self.tree.get_element_by_id_mut(id);
    field.and_then(|field| field.as_text_input()).unwrap().value()
  }

  #[track_caller]
  pub fn hover(&mut self, id: &str) {
    let (x, y) = self.bounds(id).center();
    self.tree.mouse_move(x, y);
    self.after(Duration::ZERO);
  }

  pub fn leave(&mut self) {
    self.tree.mouse_leave_window();
    self.after(Duration::ZERO);
  }

  /// The clock stands still, as it does for each key.
  #[track_caller]
  pub fn press(&mut self, id: &str, button: MouseButton) {
    let point = self.bounds(id).center();
    self.press_at(point, button);
  }

  pub fn press_at(&mut self, (x, y): (f32, f32), button: MouseButton) {
    self.pressed += Duration::from_secs(2);
    self.tree.set_press_clock(Some(self.pressed));
    self.tree.mouse_move(x, y);
    self.tree.mouse_down(x, y, button);
    self.tree.mouse_up(x, y, button);
    self.after(Duration::ZERO);
  }

  pub fn key(&mut self, key: &str) {
    let Stroke {
      key,
      code,
      ctrl,
      shift,
      alt,
    } = Stroke::from(key);
    self.tree.key_down(key.clone(), code.clone(), shift, ctrl, alt);
    self.tree.key_up(key, code, shift, ctrl, alt);
    self.after(Duration::ZERO);
  }

  pub fn write(&mut self, text: &str) {
    self.tree.keyboard_insert(text);
    self.after(Duration::ZERO);
  }

  fn list(&self) -> RenderList {
    self.list.lock().unwrap().clone().unwrap()
  }

  /// Of the menus, the one below first.
  pub fn panels(&self) -> Vec<Panel> {
    let list = self.list();
    let of_menus = fills(&list, Shade::Raised).filter(|(rect, _)| rect.radii[0] == Radius::Xl.px());
    let panels = of_menus.map(|(rect, seen)| Panel {
      width: rect.width,
      seen,
      scale: rect.transform[0],
    });
    panels.collect()
  }

  #[track_caller]
  pub fn fills(&mut self, id: &str, shade: Shade) -> Vec<(f32, f32)> {
    let (bounds, list) = (self.bounds(id), self.list());
    let seen = fills(&list, shade).filter(|(rect, seen)| {
      let middle = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
      *seen > 0.0 && is_in(&bounds, middle)
    });
    seen.map(|(rect, _)| (rect.width, rect.height)).collect()
  }

  #[track_caller]
  pub fn colours(&mut self, id: &str) -> Vec<[f32; 4]> {
    let (bounds, list) = (self.bounds(id), self.list());
    let own = list
      .glyphs
      .iter()
      .filter(|glyph| is_in(&bounds, (glyph.x + glyph.width / 2.0, glyph.y + glyph.height / 2.0)));
    let mut colours: Vec<_> = own.map(|glyph| glyph.color).collect();
    colours.dedup();
    colours
  }

  /// From left to right.
  #[track_caller]
  pub fn glyphs(&mut self, id: &str) -> Vec<Glyph> {
    let (bounds, list) = (self.bounds(id), self.list());
    let seen = list.glyphs.iter().filter(|glyph| {
      let middle = (glyph.x + glyph.width / 2.0, glyph.y + glyph.height / 2.0);
      glyph.color[3] * seen(&list, glyph.order) > 0.0 && is_in(&bounds, middle)
    });
    let mut glyphs: Vec<Glyph> = seen
      .map(|glyph| Glyph {
        from_left: glyph.x - bounds.x,
        size: (glyph.width, glyph.height),
      })
      .collect();
    glyphs.sort_by(|one, other| one.from_left.total_cmp(&other.from_left));
    glyphs
  }
}

fn is_in(bounds: &ElementRect, (x, y): (f32, f32)) -> bool {
  (bounds.x..bounds.x + bounds.width).contains(&x) && (bounds.y..bounds.y + bounds.height).contains(&y)
}

fn fills(list: &RenderList, shade: Shade) -> impl Iterator<Item = (&RectCmd, f32)> {
  let shade = shade.value(Theme::Dark);
  let is_of_shade = move |rect: &&RectCmd| {
    let color = rect.color;
    rect.shadow.is_none() && color.a() > 0 && (color.r(), color.g(), color.b()) == (shade.r(), shade.g(), shade.b())
  };
  let seen = |rect: &RectCmd| seen(list, rect.order) * f32::from(rect.color.a()) / 255.0;
  list
    .rects
    .iter()
    .filter(is_of_shade)
    .map(move |rect| (rect, seen(rect)))
}

fn seen(list: &RenderList, order: usize) -> f32 {
  let layers = list
    .layers
    .iter()
    .filter(|layer| (layer.start_order..layer.end_order).contains(&order));
  layers.map(|layer| layer.opacity).product()
}
