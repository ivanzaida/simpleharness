use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::window::{WindowHandle, WindowInfo};
use lurq::components::{ChromeBorderPolicy, ChromeTitleBar, Column, Row, Stack, WindowChrome};
use lurq::core::{ElementRef, Memo, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_link::settings::Theme;

use crate::clock::Clock;
use crate::dialogs::{Dialog, Dialogs, Host, Opened};
use crate::keys::{IS_A_MAC, Keys};
use crate::signals::set;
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
    self.keys.presses().go_by(&self.clock);
    ctx.on_effect({
      let (look, theme) = (ctx.app_ref().theme().clone(), self.theme.clone());
      move || theme::show(&look, theme.get())
    });
    ctx.provide(self.clock.clone());
    ctx.provide(self.keys.clone());
    ctx.provide(self.dialogs.clone());
    ctx.provide(IsMaximized(Signal::new(false)));
    ctx.provide(HasLights(Signal::new(IS_A_MAC)));
    ctx.provide(window);
  }

  pub fn window(&self, ctx: &mut Ctx, chrome: WindowChrome, page: impl FnOnce(&mut Ctx) -> Element) -> Column {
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
      .child(window.mount(ctx))
      .child(front)
  }
}

/// What can be pressed in `holds` has to be `pressable`: a press on anything else drags the window, and so does every press
/// behind a dialog that dims. One that does not dim is closed by the press, for what catches those beside it lies below the bar.
/// The buttons of the window work all the while, so they are not in `holds` but put beside it, with `.controls(..)` or
/// [`with_buttons`].
pub fn title_bar<D: Dialog>(holds: impl Into<Element>) -> ChromeTitleBar {
  ChromeTitleBar::new()
    .height(height::TITLE_BAR)
    .background(Shade::Frame)
    .border_bottom(None)
    .without_controls()
    .center(Element::component_with::<Holds<D>>((), vec![holds.into()]))
}

pub fn with_buttons(title_bar: ChromeTitleBar, buttons: impl Into<Element>) -> ChromeTitleBar {
  match IS_A_MAC {
    true => title_bar.leading(buttons),
    false => title_bar.trailing(buttons),
  }
}

/// Without it the bar gets the press too and drags the window. The system then keeps the release, and nothing is clicked. A test
/// sees that with `Screen::click_drags` alone.
pub fn pressable<D: Dialog>(control: impl Into<Element>) -> Element {
  Element::component_with::<Pressable<D>>((), vec![control.into()])
}

pub fn chrome(title_bar: ChromeTitleBar) -> WindowChrome {
  let line = ChromeBorderPolicy::Visible {
    size: 1.0,
    color: Shade::Line.into(),
  };
  WindowChrome::new().title_bar(title_bar).border(line)
}

/// A render that asked the window for it would come with each step in which that is moved.
#[derive(Clone)]
struct IsMaximized(Signal<bool>);

impl IsMaximized {
  fn of(ctx: &mut Ctx) -> Self {
    ctx.use_context().expect("`Around::provide` has provided it")
  }
}

/// On a Mac, but for a window in full screen: the system has them in a bar of its own then.
#[derive(Clone)]
pub struct HasLights(Signal<bool>);

impl HasLights {
  pub fn of(ctx: &mut Ctx) -> Self {
    ctx.use_context().expect("`Around::provide` has provided it")
  }

  pub fn get(&self) -> bool {
    self.0.get()
  }

  pub fn are_over(window: &WindowInfo) -> bool {
    IS_A_MAC && !window.is_full_screen
  }
}

struct Holds<D> {
  dialogs: Dialogs<D>,
  keys: Keys,
  bar: ElementRef,
  window: WindowHandle,
  is_maximized: IsMaximized,
}

impl<D: Dialog> Component for Holds<D> {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      keys: Keys::of(ctx),
      bar: ElementRef::new(),
      window: ctx.use_context().expect("`Around::provide` has provided it"),
      is_maximized: IsMaximized::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let topmost_dims = |open: &Arc<[Opened<D>]>| open.last().is_some_and(|topmost| topmost.dialog().dims());
    let hears = match self.dialogs.all().with(topmost_dims) {
      true => HitTestBehavior::None,
      false => HitTestBehavior::Auto,
    };
    let (dialogs, keys, bar) = (self.dialogs.clone(), self.keys.clone(), self.bar.clone());
    let (window, IsMaximized(is_maximized)) = (self.window.clone(), self.is_maximized.clone());
    // As high as the bar, or a press at its edge would go by.
    Row::new()
      .width(ALL)
      .height(height::TITLE_BAR)
      .align_items(Alignment::Center)
      .ref_element(self.bar.clone())
      .hit_test(hears)
      .on_mouse_down(move |event: MouseEvent| {
        keys.pressed(&event, &[]);
        if event.button != MouseButton::Middle {
          dialogs.close_topmost();
        }
        if event.button != MouseButton::Left {
          return;
        }
        // A field on the page keeps the focus: who drags the window while writing there writes on. Once a mouse is pressed,
        // only a field still shows that it has it.
        if !bar.focus_visible_within_signal().get_untracked() {
          event.prevent_default();
        }
        // lurq's bar would do this only for a press that nobody in it hears.
        match event.click_count % 2 {
          0 => window.set_maximized(!is_maximized.get_untracked()),
          _ => window.start_drag(),
        }
        event.stop_propagation();
      })
      .with_children(ctx.children().to_vec())
  }
}

struct Pressable<D> {
  dialogs: Dialogs<D>,
  keys: Keys,
}

impl<D: Dialog> Component for Pressable<D> {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      keys: Keys::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (dialogs, keys) = (self.dialogs.clone(), self.keys.clone());
    Row::new()
      .flex_shrink(1.0)
      .shrink_limit(ShrinkLimit::Content)
      .align_items(Alignment::Center)
      .on_mouse_down(move |event: MouseEvent| {
        keys.pressed(&event, &[]);
        if event.button != MouseButton::Middle {
          dialogs.close_topmost();
        }
        event.stop_propagation();
      })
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
  is_maximized: IsMaximized,
  has_lights: HasLights,
}

impl Component for Front {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      keys: Keys::of(ctx),
      is_maximized: IsMaximized::of(ctx),
      has_lights: HasLights::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let window = ctx.window().info();
    self.keys.window_is_in_front(window.is_focused);
    set(&self.is_maximized.0, window.is_maximized);
    set(&self.has_lights.0, HasLights::are_over(&window));
    Column::new()
  }
}
