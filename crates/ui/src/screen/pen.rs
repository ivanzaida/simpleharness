use std::num::NonZeroIsize;
use std::sync::{Arc, Mutex};

use lurq::app::render_engine::RenderEngine;
use lurq::app::{App, Tree};
use lurq::layout::render_list::RenderList;
use lurq::raw_window_handle::{
  DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};

use super::backstage::lock;

type Drawn = Arc<Mutex<Option<RenderList>>>;

pub struct Pen(Drawn);

impl Pen {
  pub fn before(tree: &mut Tree) -> Self {
    let drawn = Drawn::default();
    let keeps = drawn.clone();
    tree.set_render_engine_factory(move || Box::new(Keeps(keeps.clone())));
    Self(drawn)
  }

  /// For a window in which nothing is to be drawn.
  pub fn idles(tree: &mut Tree) {
    tree.set_render_engine_factory(|| Box::new(Keeps(Drawn::default())));
  }

  pub fn draw(&self, tree: &mut Tree, app: &mut App) {
    tree.pass(app, &NoWindow);
  }

  pub fn drawn(&self) -> RenderList {
    lock(&self.0).clone().expect("it has drawn at least once")
  }
}

struct Keeps(Drawn);

impl RenderEngine for Keeps {
  fn resize(&mut self, _: u32, _: u32) {}

  fn render(&mut self, list: &RenderList, _: WindowHandle<'_>, _: DisplayHandle<'_>) -> bool {
    *lock(&self.0) = Some(list.clone());
    true
  }
}

struct NoWindow;

impl HasWindowHandle for NoWindow {
  fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
    // SAFETY: nothing looks at the window, for `Keeps` draws in none.
    Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(NonZeroIsize::MIN).into()) })
  }
}

impl HasDisplayHandle for NoWindow {
  fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
    Ok(DisplayHandle::windows())
  }
}
