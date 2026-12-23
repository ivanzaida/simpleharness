use std::num::NonZeroIsize;
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::render_engine::RenderEngine;
use lurq::app::{App, Tree};
use lurq::core::Signal;
use lurq::layout::render_list::{GlyphCmd, RenderList};
use lurq::node::Element;
use lurq::raw_window_handle::{
  DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};
use simpleharness_ui::name_value::NameAndValue;
use simpleharness_ui::theme;

struct Sheet;

impl Component for Sheet {
  type Props = NameAndValue;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    ctx.props::<NameAndValue>().clone()
  }
}

/// Where each letter stands and which one it is, by its place among the letters that lurq has drawn so far.
type Letters = Vec<[f32; 4]>;

struct Pen(Arc<Mutex<Letters>>);

impl RenderEngine for Pen {
  fn resize(&mut self, _: u32, _: u32) {}

  fn render(&mut self, list: &RenderList, _: WindowHandle<'_>, _: DisplayHandle<'_>) -> bool {
    let letter = |glyph: &GlyphCmd| [glyph.x, glyph.y, glyph.atlas_min[0], glyph.atlas_min[1]];
    *self.0.lock().unwrap() = list.glyphs.iter().map(letter).collect();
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

pub fn drawn_with(pair: NameAndValue, texts: [&str; 2]) -> [Letters; 2] {
  let mut app = App::new();
  theme::install(&mut app);
  let letters = Arc::<Mutex<Letters>>::default();
  let mut tree = Tree::new();
  tree.resize(super::DIALOG.0, super::DIALOG.1);
  let pen = letters.clone();
  tree.set_render_engine_factory(move || Box::new(Pen(pen.clone())));
  let typed: Signal<String> = pair.typed.clone();
  tree.mount_root::<Sheet>(&mut app, pair);
  texts.map(|text| {
    typed.set(text.to_owned());
    for _ in 0..3 {
      tree.request_redraw();
      tree.pass(&mut app, &NoWindow);
    }
    letters.lock().unwrap().clone()
  })
}
