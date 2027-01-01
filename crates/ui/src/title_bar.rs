use std::marker::PhantomData;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::app::theme::IconSize;
use lurq::components::{Row, Text, TextOverflow};
use lurq::core::{ElementRef, ElementRefMut};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ShrinkLimit};
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, Style, WindowControl};
use lurq::ui::{self, ButtonPart, ButtonSize, ButtonVariant, Length, Recipe};

use crate::controls::{ON, icon_button, symbol, tip};
use crate::dialogs::Dialog;
use crate::dot::Dot;
use crate::i18n::Words;
use crate::menu::Handle;
use crate::rows::LEAST_OF_A_NAME;
use crate::sidebar;
use crate::theme::{NOT_NOW, Shade, Space, Type, height, icon};
use crate::window::{pressable, pressable_with};

const ALL: Dimension = Dimension::Pct(100.0);
const WITHOUT_SIDEBAR: f32 = 108.0;
pub(crate) const LEAST_OF_A_PROJECT: f32 = 120.0;
const FROM_MENU_TO_ITS_WORDS: f32 = Space::Xs.px() + Space::Sm.px();
const WINDOW_BUTTON: f32 = 46.0;
const BEFORE_WINDOW_BUTTONS: f32 = 6.0;
const AT_THE_EDGE: f32 = Space::Xxs.px();
const SYMBOL: f32 = 16.0;
const LIGHT: f32 = 14.0;
const BETWEEN_LIGHTS: f32 = 9.0;
const BEFORE_LIGHTS: f32 = 15.0;
const LIGHTS: f32 = 78.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
  Sidebar,
  Back,
  Forward,
  Details,
  Panes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
  AtRest,
  Marked,
  Dimmed,
  NotThere,
}

#[derive(Clone)]
pub struct Press {
  pub button: Button,
  pub is_by_key: bool,
  pub at: ElementRef,
}

type OnPress = Arc<dyn Fn(Press) + Send + Sync>;

#[must_use = "it is an element once it is put into one"]
pub struct TitleBar<D> {
  shown: Shown,
  renaming: Option<Element>,
  dialog: PhantomData<fn() -> D>,
}

#[derive(Clone)]
struct Shown {
  id: Arc<str>,
  is_beside_sidebar: bool,
  is_sidebar_over: bool,
  is_beside_lights: bool,
  states: [State; 5],
  dot: Option<Dot>,
  title: Option<Title>,
  before_title: Option<BeforeTitle>,
  on_press: OnPress,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.states, &self.title) == (&other.id, other.states, &other.title)
      && (self.is_beside_sidebar, self.is_sidebar_over) == (other.is_beside_sidebar, other.is_sidebar_over)
      && (self.is_beside_lights, self.dot) == (other.is_beside_lights, other.dot)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl<D: Dialog> TitleBar<D> {
  /// `on_press` is made once, in `create`.
  pub fn new(id: &str, on_press: Arc<dyn Fn(Press) + Send + Sync>) -> Self {
    Self {
      shown: Shown {
        id: id.into(),
        is_beside_sidebar: true,
        is_sidebar_over: false,
        is_beside_lights: false,
        states: [
          State::AtRest,
          State::Dimmed,
          State::Dimmed,
          State::NotThere,
          State::NotThere,
        ],
        dot: None,
        title: None,
        before_title: None,
        on_press,
      },
      renaming: None,
      dialog: PhantomData,
    }
  }

  pub fn beside_sidebar(mut self, is_open: bool) -> Self {
    self.shown.is_beside_sidebar = is_open;
    self
  }

  /// It then lies over the page, and nothing in the bar makes room for it.
  pub fn sidebar_over(mut self, is_over: bool) -> Self {
    self.shown.is_sidebar_over = is_over;
    self
  }

  /// The title then stands where it stands without them, as long as the sidebar is open.
  pub fn beside_lights(mut self, has_lights: bool) -> Self {
    self.shown.is_beside_lights = has_lights;
    self
  }

  pub fn before_title(mut self, room: &BeforeTitle) -> Self {
    self.shown.before_title = Some(room.clone());
    self
  }

  pub fn button(mut self, button: Button, state: State) -> Self {
    self.shown.states[button as usize] = state;
    self
  }

  /// At the button of the side pane, for what has come there while it is put away.
  pub fn dot(mut self, dot: Option<Dot>) -> Self {
    self.shown.dot = dot;
    self
  }

  pub fn title(mut self, title: Title) -> Self {
    self.shown.title = Some(title);
    self
  }

  pub fn renaming(mut self, field: Option<Element>) -> Self {
    self.renaming = field;
    self
  }
}

impl<D: Dialog> From<TitleBar<D>> for Element {
  fn from(bar: TitleBar<D>) -> Self {
    let key = bar.shown.id.clone();
    drawn_with::<Bar<D>>(bar.shown, bar.renaming.into_iter().collect()).key(key)
  }
}

#[derive(Clone, PartialEq)]
pub struct Title {
  symbol: Option<&'static str>,
  project: Option<Arc<str>>,
  name: Arc<str>,
  is_archived: bool,
  menu: Option<Handle>,
  is_menu_disabled: bool,
}

impl Title {
  pub fn of(name: &str) -> Self {
    Self {
      symbol: None,
      project: None,
      name: name.into(),
      is_archived: false,
      menu: None,
      is_menu_disabled: false,
    }
  }

  pub fn symbol(mut self, name: &'static str) -> Self {
    self.symbol = Some(name);
    self
  }

  pub fn in_project(mut self, project: &str) -> Self {
    self.project = Some(project.into());
    self.symbol("folder")
  }

  pub fn archived(mut self, is_archived: bool) -> Self {
    self.is_archived = is_archived;
    self
  }

  pub fn menu(mut self, handle: &Handle) -> Self {
    self.menu = Some(handle.clone());
    self
  }

  pub fn menu_disabled(mut self, is_disabled: bool) -> Self {
    self.is_menu_disabled = is_disabled;
    self
  }

  fn says(&self) -> String {
    match &self.project {
      Some(project) => format!("{project} · {}", self.name),
      None => self.name.to_string(),
    }
  }
}

#[derive(Clone, Default)]
pub struct BeforeTitle(ElementRefMut);

impl BeforeTitle {
  /// `sidebar` is how much of it is open, from 0 to 1, or nothing for one that does not move.
  pub fn goes_with(&self, sidebar: Option<f32>, is_beside_lights: bool) {
    let [without, with] = [false, true].map(|is_open| room_before_title(is_open, is_beside_lights));
    let wide = sidebar.map(|sidebar| Dimension::Px(without + (with - without) * sidebar));
    self.0.set_size(wide, None);
  }
}

fn room_before_title(is_beside_sidebar: bool, is_beside_lights: bool) -> f32 {
  match (is_beside_sidebar, is_beside_lights) {
    (true, true) => sidebar::WIDTH - Space::Sm.px() - LIGHTS,
    (true, false) => sidebar::WIDTH - Space::Sm.px(),
    (false, _) => WITHOUT_SIDEBAR,
  }
}

struct Bar<D> {
  buttons: [ElementRef; 5],
  dialog: PhantomData<fn() -> D>,
}

impl<D: Dialog> Component for Bar<D> {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self {
      buttons: std::array::from_fn(|_| ElementRef::new()),
      dialog: PhantomData,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let renaming = ctx.children().to_vec();
    let mut drawn = |button| drawn::<D>(ctx, &shown, button, &self.buttons[button as usize]);
    let start = [Button::Sidebar, Button::Back, Button::Forward].map(&mut drawn);
    let end = [Button::Details, Button::Panes].map(drawn);
    let title = shown.title.map(|title| {
      let id = format!("{}-name", shown.id).into();
      drawn_with::<Named<D>>(Titled { id, title }, renaming).key("title")
    });
    let start_of_bar = Row::new()
      .width(room_before_title(shown.is_beside_sidebar, shown.is_beside_lights))
      .align_items(Alignment::Center)
      .spacing(Space::Xxs)
      .with_children(start.into_iter().flatten());
    let start_of_bar = match shown.before_title {
      Some(BeforeTitle(room)) => start_of_bar.ref_element(room),
      None => start_of_bar,
    };
    Row::new()
      .id(shown.id)
      .width(ALL)
      .height(height::TITLE_BAR)
      .align_items(Alignment::Center)
      .spacing(Space::Xs)
      .padding_horizontal(Space::Sm)
      .child(start_of_bar)
      .child(
        Row::new()
          .flex(1.0)
          .min_width(0.0)
          .align_items(Alignment::Center)
          .with_children(title),
      )
      .with_children(end.into_iter().flatten())
  }
}

/// With slot children, even if there are none, lurq renders a component as often as the one around it.
fn drawn_with<C: Component>(props: C::Props, field: Vec<Element>) -> Element
where
  C::Props: Clone,
{
  match field.is_empty() {
    true => Element::component::<C>(props),
    false => Element::component_with::<C>(props, field),
  }
}

fn drawn<D: Dialog>(ctx: &mut Ctx, shown: &Shown, button: Button, at: &ElementRef) -> Option<Element> {
  let state = shown.states[button as usize];
  let (symbol, name, says) = match button {
    Button::Sidebar if shown.is_beside_sidebar || shown.is_sidebar_over => {
      ("panel-left", "sidebar", "title_bar.hide_sidebar")
    }
    Button::Sidebar => ("panel-left", "sidebar", "title_bar.show_sidebar"),
    Button::Back => ("arrow-left", "back", "title_bar.back"),
    Button::Forward => ("arrow-right", "forward", "title_bar.forward"),
    Button::Details => ("layout-list", "details", "title_bar.details"),
    Button::Panes => ("panel-right", "panes", "title_bar.panes"),
  };
  let on_press = shown.on_press.clone();
  (state != State::NotThere).then(|| {
    let words = Words::of(ctx);
    let dot = shown.dot.filter(|_| button == Button::Panes);
    let rules = match dot {
      Some(dot) => Recipe::new().describe("a11y_description", words.t(dot.says())),
      None => Recipe::new(),
    };
    let drawn = icon_button(symbol, &words.t(says))
      .rules(&rules)
      .id(format!("{}-{name}", shown.id))
      .state(ON, state == State::Marked)
      .disabled(state == State::Dimmed)
      .ref_element(at.clone())
      .on_click({
        let at = at.clone();
        move |event: MouseEvent| {
          on_press(Press {
            button,
            is_by_key: event.from_keyboard,
            at: at.clone(),
          });
        }
      })
      .mount(ctx);
    // Those at the end come and go, and what is made anew loses the focus.
    let around = (height::ROW - SYMBOL) / 2.0;
    let dot = dot.map(|dot| dot.over_symbol((around, around), SYMBOL));
    pressable_with::<D>(drawn, dot).key(name)
  })
}

#[derive(Clone, PartialEq)]
struct Titled {
  id: Arc<str>,
  title: Title,
}

struct Named<D> {
  whole: ElementRef,
  project: ElementRef,
  name: ElementRef,
  archived: ElementRef,
  dialog: PhantomData<fn() -> D>,
}

impl<D: Dialog> Component for Named<D> {
  type Props = Titled;

  fn create(_: &mut Ctx) -> Self {
    Self {
      whole: ElementRef::new(),
      project: ElementRef::new(),
      name: ElementRef::new(),
      archived: ElementRef::new(),
      dialog: PhantomData,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Titled { id, title } = ctx.props::<Titled>().clone();
    let field = ctx.children().to_vec();
    let whole = tip(&title.says()).when_cut(&self.project).when_cut(&self.name);
    let place = Row::new()
      .align_items(Alignment::Center)
      .spacing(Space::Sm)
      .flex_shrink(1.0)
      .shrink_limit(ShrinkLimit::Content)
      .with_children(title.symbol.map(|name| symbol(name).size(IconSize::Sm)))
      .with_children(title.project.as_ref().map(|project| {
        text(project, Type::Body, &self.project)
          .color(Shade::Soft)
          .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_PROJECT))
          .shrink_then(2, ShrinkLimit::MinSize)
      }));
    if !field.is_empty() {
      let field = Row::new().flex_shrink(1.0).min_width(0.0).with_children(field);
      // The letters of the name stay where they are, for the field begins as far before them as its own edge is.
      let row = Row::new()
        .align_items(Alignment::Center)
        .spacing(Space::Xs)
        .flex_shrink(1.0)
        .padding_start(Space::Sm)
        // Not around the field, under which stands why a name was refused.
        .child(whole.mount(ctx, place))
        .child(pressable::<D>(field));
      return row.into();
    }
    let name = text(&title.name, Type::Strong, &self.name)
      .color(Shade::Text)
      .shrink_order(1)
      .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
      .shrink_then(4, ShrinkLimit::MinSize);
    let archived = title.is_archived.then(|| {
      text(&Words::of(ctx).t("title_bar.archived"), Type::Label, &self.archived)
        .color(Shade::Soft)
        .shrink_order(3)
    });
    let arrow = title.menu.is_some().then(|| {
      Row::new()
        .opacity(if title.is_menu_disabled { NOT_NOW } else { 1.0 })
        .child(symbol("chevron-down").size(IconSize::Xs))
    });
    // The room at both ends is in here, for what is absolute begins only after that of the row.
    let place = place
      .padding_horizontal(Space::Sm)
      .child(name)
      .with_children(archived)
      .with_children(arrow);
    let row = Row::new()
      .ref_element(self.whole.clone())
      .align_items(Alignment::Center)
      .height(height::ROW)
      .flex_shrink(1.0)
      .shrink_limit(ShrinkLimit::Content);
    let Some(handle) = title.menu.as_ref().filter(|_| !title.is_menu_disabled) else {
      return whole.mount(ctx, row.child(place));
    };
    // lurq's button takes no more than one name that gives way, so it lies behind the two and has none.
    let button = ui::Button::new(&title.says())
      .variant(ButtonVariant::Ghost)
      .size(ButtonSize::Sm)
      .icon_only(true)
      .id(id)
      .state(ON, handle.is_open())
      .style(ButtonPart::Root, |style| style.width(Length::Fill));
    let (bar, name) = (self.whole.clone(), self.name.clone());
    let button = opens_at(handle, button, move || {
      let bar = bar.bounds();
      (name.bounds().x - FROM_MENU_TO_ITS_WORDS, bar.y + bar.height)
    });
    let behind = Row::new().absolute(0.0, 0.0, ALL, ALL).child(whole.mount(ctx, button));
    pressable::<D>(row.child(behind).child(place.pointer_events_none()))
  }
}

fn text(says: &str, of: Type, at: &ElementRef) -> Text {
  Text::new(says)
    .variant(of)
    .nowrap()
    .text_overflow(TextOverflow::Elipsis)
    .min_width(0.0)
    .flex_shrink(1.0)
    .ref_element(at.clone())
}

pub(crate) fn opens_at(
  handle: &Handle,
  button: ui::Button,
  corner_without_gap: impl Fn() -> (f32, f32) + Send + Sync + 'static,
) -> ui::Button {
  let opened = handle.clone();
  // After that of the handle, which has just opened or closed it.
  handle.on(button).on_click(move |_| {
    if opened.is_open() {
      let (x, y) = corner_without_gap();
      opened.open_at((x, y + Space::Xs.px()));
    }
  })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButton {
  Minimize,
  Maximize,
  Restore,
  Close,
}

/// They stand beside what `window::title_bar` holds, or a dialog would keep the presses from them. Tab leaves them out, as it
/// does in every window: Alt with the space bar opens the menu that has the same.
#[derive(Clone)]
pub struct WindowButtons {
  pub id: Arc<str>,
  pub is_maximized: bool,
  /// Those of a Mac. The system draws its own over the middle of each and hears the presses; these are only seen by a test and by
  /// whoever drives the window.
  pub are_lights: bool,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(WindowButton) + Send + Sync>,
}

impl PartialEq for WindowButtons {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.is_maximized, self.are_lights) == (&other.id, other.is_maximized, other.are_lights)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<WindowButtons> for Element {
  fn from(buttons: WindowButtons) -> Self {
    Element::component::<WindowButtonsView>(buttons)
  }
}

struct WindowButtonsView;

impl Component for WindowButtonsView {
  type Props = WindowButtons;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let WindowButtons {
      id,
      is_maximized,
      are_lights,
      on_press,
    } = ctx.props::<WindowButtons>().clone();
    let button = |button: WindowButton, name: &str, says: &str, glyph: &'static str| {
      let on_press = on_press.clone();
      let (control, size) = match button {
        WindowButton::Minimize => (WindowControl::Minimize, IconSize::Md),
        WindowButton::Maximize | WindowButton::Restore => (WindowControl::Maximize, IconSize::Xs),
        WindowButton::Close => (WindowControl::Close, IconSize::Sm),
      };
      let pointed = match button {
        WindowButton::Close => Style::new().background(Shade::Removed).foreground(Shade::OnStrong),
        _ => Style::new().background(Shade::Raised).foreground(Shade::Text),
      };
      let drawn = match are_lights {
        true => Row::new().size(LIGHT, LIGHT),
        false => Row::new()
          .size(WINDOW_BUTTON, height::TITLE_BAR)
          .align_items(Alignment::Center)
          .justify(Justify::Center)
          .foreground(Shade::Soft)
          .hovered_style(pointed.clone())
          .active_style(pointed)
          .cursor(CursorIcon::Pointer)
          .child(icon(glyph).size(size)),
      };
      drawn
        .flex_shrink(0.0)
        .focusable(false)
        .describe("a11y_role", "button")
        .describe("a11y_name", says)
        .window_control(control)
        .on_mouse_down(|event: MouseEvent| {
          event.prevent_default();
          event.stop_propagation();
        })
        .on_click(move |_| on_press(button))
        .id(format!("{id}-{name}"))
    };
    let minimize = button(
      WindowButton::Minimize,
      "minimize",
      &words.t("title_bar.minimize"),
      "minus",
    );
    let maximize = match is_maximized {
      true => button(WindowButton::Restore, "maximize", &words.t("title_bar.restore"), "copy"),
      false => button(
        WindowButton::Maximize,
        "maximize",
        &words.t("title_bar.maximize"),
        "square",
      ),
    };
    let close = button(WindowButton::Close, "close", &words.t("common.close"), "x");
    if are_lights {
      return Row::new()
        .size(LIGHTS, height::TITLE_BAR)
        .flex_shrink(0.0)
        .align_items(Alignment::Center)
        .spacing(BETWEEN_LIGHTS)
        .padding_start(BEFORE_LIGHTS)
        .child(close)
        .child(minimize)
        .child(maximize);
    }
    Row::new()
      .flex_shrink(0.0)
      .padding_start(BEFORE_WINDOW_BUTTONS)
      .child(minimize)
      .child(maximize)
      // In a large window a press in the very corner has to close it.
      .child(close.width(WINDOW_BUTTON + AT_THE_EDGE).padding_end(AT_THE_EDGE))
  }
}
