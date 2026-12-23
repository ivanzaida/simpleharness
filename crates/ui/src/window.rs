use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::window::WindowHandle;
use lurq::components::{ChromeBorderPolicy, ChromeTitleBar, Column, Row, Stack, WindowChrome};
use lurq::core::Memo;
use lurq::layout::Alignment;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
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
    // Before the page, which can mount more or less than before: lurq tells components by their place among all that are
    // mounted, and would make the open dialogs anew.
    let dialogs = ctx.mount::<Host<D>>(());
    let dimmed = ctx.mount::<Dimmed<D>>(());
    let front = ctx.mount::<Front>(());
    // lurq hangs layers in the order of the tree. Beside the chrome the dialogs would come behind `keys`, which then hears a
    // key before what stands in them.
    let content = Column::new().size(ALL, ALL).child(page(ctx)).child(dialogs);
    let window = chrome.content(content).overlay(dimmed).overlay(self.keys.last());
    self
      .keys
      .first(Column::new().size(ALL, ALL))
      .child(look)
      .child(window.mount(ctx))
      .child(front)
  }
}

/// While a dialog is open what it holds takes no press, and one there drags the window. The buttons of the window work all the
/// while, so they are not in `holds` but put beside it, with `.controls(..)` or `.trailing(..)`.
pub fn title_bar<D: Dialog>(holds: impl Into<Element>) -> ChromeTitleBar {
  ChromeTitleBar::new()
    .height(height::TITLE_BAR)
    .background(Shade::Frame)
    .border_bottom(None)
    .without_controls()
    .center(Element::component_with::<Holds<D>>((), vec![holds.into()]))
}

pub fn chrome(title_bar: ChromeTitleBar) -> WindowChrome {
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

struct Holds<D> {
  dialogs: Dialogs<D>,
}

impl<D: Dialog> Component for Holds<D> {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let hears = match self.dialogs.all().with(|open| open.is_empty()) {
      true => HitTestBehavior::Auto,
      false => HitTestBehavior::None,
    };
    Row::new()
      .width(ALL)
      .align_items(Alignment::Center)
      .hit_test(hears)
      .with_children(ctx.children().to_vec())
  }
}

/// lurq's dialogs leave the title bar alone.
struct Dimmed<D> {
  dialogs: Dialogs<D>,
  window: WindowHandle,
}

impl<D: Dialog> Component for Dimmed<D> {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      window: ctx.use_context().expect("`Around::provide` has provided it"),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let open = self.dialogs.all().get();
    // One for each, for a dialog over another dims the page a second time.
    let scrims = open.iter().filter(|opened| opened.dialog().dims()).map(|opened| {
      Row::new()
        .id(format!("scrim-{}", opened.number()))
        .size(ALL, ALL)
        .background(Shade::Scrim)
    });
    Stack::new()
      .width(ALL)
      .height(self.window.title_bar_inset())
      .hit_test(HitTestBehavior::None)
      .with_children(scrims)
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
