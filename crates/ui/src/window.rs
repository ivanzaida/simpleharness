use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{ChromeBorderPolicy, ChromeTitleBar, Column, WindowChrome};
use lurq::core::Memo;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Theme;

use crate::clock::Clock;
use crate::dialogs::{Dialog, Dialogs, Host};
use crate::keys::Keys;
use crate::theme::{self, Shade, height};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone)]
pub struct Around<D: Dialog> {
  pub clock: Clock,
  pub keys: Keys,
  pub dialogs: Dialogs<D>,
  pub theme: Memo<Theme>,
}

impl<D: Dialog> Around<D> {
  /// Only in `create` of the outermost component: in that of another one `ctx.window()` would let the one around it render
  /// with whatever happens to the window.
  pub fn provide(&self, ctx: &mut Ctx) {
    let window = ctx.window();
    ctx.provide(self.clock.clone());
    ctx.provide(self.keys.clone());
    ctx.provide(self.dialogs.clone());
    ctx.provide(window);
  }

  pub fn window(&self, ctx: &mut Ctx, chrome: WindowChrome, page: impl FnOnce(&mut Ctx) -> Element) -> Column {
    // First, for it changes what all the others are drawn with.
    let look = ctx.mount::<Look>(Theirs(self.theme.clone()));
    // lurq hangs layers in the order of the tree. Beside the chrome the dialogs would come behind `keys`, which then hears a
    // key before what stands in them.
    let content = Column::new()
      .size(ALL, ALL)
      .child(page(ctx))
      .child(ctx.mount::<Host<D>>(()));
    let window = chrome.content(content).overlay(self.keys.last());
    self
      .keys
      .first(Column::new().size(ALL, ALL))
      .child(look)
      .child(window.mount(ctx))
      .child(ctx.mount::<Front>(()))
  }
}

pub fn chrome(title_bar: ChromeTitleBar) -> WindowChrome {
  let title_bar = title_bar
    .height(height::TITLE_BAR)
    .background(Shade::Frame)
    .border_bottom(None);
  WindowChrome::new()
    .title_bar(title_bar)
    .border(ChromeBorderPolicy::Visible {
      size: 1.0,
      color: Shade::Line.into(),
    })
}

/// No effect: that would run on the thread that has changed the theme. If it changes the look while a field of lurq is drawn,
/// the two wait for each other and the window stands still.
struct Look;

struct Theirs(Memo<Theme>);

impl PartialEq for Theirs {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

impl Component for Look {
  type Props = Theirs;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let theme = ctx.props::<Theirs>().0.get();
    theme::show(ctx.app_ref().theme(), theme);
    Column::new()
  }
}

/// By itself, because it renders with whatever happens to the window.
struct Front {
  keys: Keys,
}

impl Component for Front {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self { keys: Keys::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    self.keys.window_is_in_front(ctx.window().info().is_focused);
    Column::new()
  }
}
