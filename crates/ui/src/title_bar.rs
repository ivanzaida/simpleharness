use std::marker::PhantomData;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Row, Text, TextOverflow};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{self, ButtonPart, ButtonSize, ButtonVariant, Length};

use crate::controls::{ON, icon_button, symbol, tip};
use crate::dialogs::Dialog;
use crate::menu::Handle;
use crate::rows::LEAST_OF_A_NAME;
use crate::sidebar;
use crate::theme::{NOT_NOW, Shade, Space, Type, height};
use crate::window::pressable;

const ALL: Dimension = Dimension::Pct(100.0);
const WITHOUT_SIDEBAR: f32 = 108.0;
/// A longer one gives way before the name of the chat does.
pub(crate) const LEAST_OF_A_PROJECT: f32 = 120.0;
const FROM_MENU_TO_ITS_WORDS: f32 = Space::Xs.px() + Space::Sm.px();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
  Sidebar,
  Back,
  Forward,
  Changes,
  Details,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
  AtRest,
  Marked,
  Dimmed,
  NotThere,
}

type OnPress = Arc<dyn Fn(Button) + Send + Sync>;

/// Back and forward are dimmed until [`TitleBar::button`] says something else, and those for the changes and the details are not
/// there.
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
  states: [State; 5],
  title: Option<Title>,
  on_press: OnPress,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.is_beside_sidebar, self.states, &self.title)
      == (&other.id, other.is_beside_sidebar, other.states, &other.title)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl<D: Dialog> TitleBar<D> {
  /// `on_press` is made once, in `create`.
  pub fn new(id: &str, on_press: Arc<dyn Fn(Button) + Send + Sync>) -> Self {
    Self {
      shown: Shown {
        id: id.into(),
        is_beside_sidebar: true,
        states: [
          State::AtRest,
          State::Dimmed,
          State::Dimmed,
          State::NotThere,
          State::NotThere,
        ],
        title: None,
        on_press,
      },
      renaming: None,
      dialog: PhantomData,
    }
  }

  /// The title begins where the page does, which is further left once the sidebar is closed.
  pub fn beside_sidebar(mut self, is_open: bool) -> Self {
    self.shown.is_beside_sidebar = is_open;
    self
  }

  pub fn button(mut self, button: Button, state: State) -> Self {
    self.shown.states[button as usize] = state;
    self
  }

  pub fn title(mut self, title: Title) -> Self {
    self.shown.title = Some(title);
    self
  }

  /// It stands in place of the name and of the arrow, and is made narrower where there is too little room.
  pub fn renaming(mut self, field: Option<Element>) -> Self {
    self.renaming = field;
    self
  }
}

impl<D: Dialog> From<TitleBar<D>> for Element {
  fn from(bar: TitleBar<D>) -> Self {
    drawn_with::<Bar<D>>(bar.shown, bar.renaming.into_iter().collect())
  }
}

#[derive(Clone, PartialEq)]
pub struct Title {
  symbol: Option<&'static str>,
  project: Option<Arc<str>>,
  name: Arc<str>,
  is_archived: bool,
  menu: Option<Handle>,
  is_disabled: bool,
}

impl Title {
  pub fn of(name: &str) -> Self {
    Self {
      symbol: None,
      project: None,
      name: name.into(),
      is_archived: false,
      menu: None,
      is_disabled: false,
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

  /// All of the title is the button of this menu.
  pub fn menu(mut self, handle: &Handle) -> Self {
    self.menu = Some(handle.clone());
    self
  }

  /// Only the arrow of its menu is dimmed: what the chat is called can still be read.
  pub fn disabled(mut self, is_disabled: bool) -> Self {
    self.is_disabled = is_disabled;
    self
  }

  fn says(&self) -> String {
    match &self.project {
      Some(project) => format!("{project} · {}", self.name),
      None => self.name.to_string(),
    }
  }
}

struct Bar<D>(PhantomData<fn() -> D>);

impl<D: Dialog> Component for Bar<D> {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self(PhantomData)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let renaming = ctx.children().to_vec();
    let start = [Button::Sidebar, Button::Back, Button::Forward].map(|button| drawn::<D>(ctx, &shown, button));
    let end = [Button::Changes, Button::Details].map(|button| drawn::<D>(ctx, &shown, button));
    let title = shown.title.map(|title| {
      let id = format!("{}-name", shown.id).into();
      drawn_with::<Named<D>>(Titled { id, title }, renaming)
    });
    Row::new()
      .id(shown.id)
      .width(ALL)
      .height(height::TITLE_BAR)
      .align_items(Alignment::Center)
      .spacing(Space::Xs)
      .padding_horizontal(Space::Sm)
      .child(
        Row::new()
          .width(match shown.is_beside_sidebar {
            true => sidebar::WIDTH,
            false => WITHOUT_SIDEBAR,
          })
          .align_items(Alignment::Center)
          .spacing(Space::Xxs)
          .with_children(start.into_iter().flatten()),
      )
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

fn drawn<D: Dialog>(ctx: &mut Ctx, shown: &Shown, button: Button) -> Option<Element> {
  let state = shown.states[button as usize];
  let (symbol, name, says) = match button {
    Button::Sidebar if shown.is_beside_sidebar => ("panel-left", "sidebar", "Hide sidebar"),
    Button::Sidebar => ("panel-left", "sidebar", "Show sidebar"),
    Button::Back => ("arrow-left", "back", "Back"),
    Button::Forward => ("arrow-right", "forward", "Forward"),
    Button::Changes => ("file-diff", "changes", "Changes"),
    Button::Details => ("panel-right", "details", "Details"),
  };
  let on_press = shown.on_press.clone();
  (state != State::NotThere).then(|| {
    let drawn = icon_button(symbol, says)
      .id(format!("{}-{name}", shown.id))
      .state(ON, state == State::Marked)
      .disabled(state == State::Dimmed)
      .on_click(move |_| on_press(button))
      .mount(ctx);
    pressable::<D>(drawn)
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
        .child(place)
        .child(pressable::<D>(field));
      return whole.mount(ctx, row);
    }
    let name = text(&title.name, Type::Strong, &self.name)
      .color(Shade::Text)
      .shrink_order(1)
      .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
      .shrink_then(4, ShrinkLimit::MinSize);
    let archived = title.is_archived.then(|| {
      text("archived", Type::Label, &self.archived)
        .color(Shade::Soft)
        .shrink_order(3)
    });
    let arrow = title.menu.is_some().then(|| {
      Row::new()
        .opacity(if title.is_disabled { NOT_NOW } else { 1.0 })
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
    let Some(handle) = title.menu.as_ref().filter(|_| !title.is_disabled) else {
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

/// `below` gives the left corner of the menu, without the gap between it and what it stands below.
pub(crate) fn opens_at(
  handle: &Handle,
  button: ui::Button,
  below: impl Fn() -> (f32, f32) + Send + Sync + 'static,
) -> ui::Button {
  let opened = handle.clone();
  // After that of the handle, which has just opened or closed it.
  handle.on(button).on_click(move |_| {
    if opened.is_open() {
      let (x, y) = below();
      opened.open_at((x, y + Space::Xs.px()));
    }
  })
}
