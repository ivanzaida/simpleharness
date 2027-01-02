mod near;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ScrollState;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonPart, ButtonSize};

pub use self::near::Near;
use self::near::View;
use crate::controls::{Beside, Scroll, icon_button, scroll};
use crate::i18n::Words;
use crate::keys::{CTRL_K, CTRL_N, Keys};
use crate::menu::Handle;
use crate::rows::{Entry, Mark, sidebar_link};
use crate::theme::{Shade, Space, Type, height};
use crate::title_bar::opens_at;
use crate::update;

/// With the gap before the page, for the scroll bar stands in it.
pub const WIDTH: f32 = ROWS + 2.0 * Space::Sm.px();

pub(crate) const ROWS: f32 = 252.0;
const ALL: Dimension = Dimension::Pct(100.0);
const HEADING_BUTTON: f32 = 22.0;
/// The words of the filter's menu stand below its symbol, which is 12 from the edge of the menu and 4 from that of the button.
const BEFORE_FILTER: f32 = 8.0;
const BEFORE_ADD: f32 = 26.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
  NewChat,
  Search,
  AddProject,
  BackToChats,
  Settings,
  Update,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
  NothingKnown,
  NoProjects,
  Chats,
  Archived { mark_of_chats: Option<Mark> },
}

pub struct Sidebar {
  pub id: Arc<str>,
  pub shows: Shows,
  pub is_new_chat: bool,
  /// Made once, in `create`.
  pub new_chat: ElementRef,
  /// Its menu is not in here: whoever makes the sidebar puts it beside it.
  pub filter: Handle,
  /// As with that one. Without it a press says [`Pressed::AddProject`].
  pub adds: Option<Handle>,
  pub is_adding: bool,
  pub refused: Option<Arc<str>>,
  pub update: Option<update::Line>,
  /// Each of them a component of its own, or all of them render with one.
  pub rows: Vec<Element>,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl From<Sidebar> for Element {
  fn from(sidebar: Sidebar) -> Self {
    let shown = Shown {
      id: sidebar.id,
      shows: sidebar.shows,
      is_new_chat: sidebar.is_new_chat,
      new_chat: sidebar.new_chat,
      filter: sidebar.filter,
      adds: sidebar.adds,
      is_adding: sidebar.is_adding,
      refused: sidebar.refused,
      update: sidebar.update,
      on_press: sidebar.on_press,
    };
    Element::component_with::<Drawn>(shown, sidebar.rows)
  }
}

#[derive(Clone)]
struct Shown {
  id: Arc<str>,
  shows: Shows,
  is_new_chat: bool,
  new_chat: ElementRef,
  filter: Handle,
  adds: Option<Handle>,
  is_adding: bool,
  refused: Option<Arc<str>>,
  update: Option<update::Line>,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.shows, self.is_new_chat, self.is_adding)
      == (&other.id, other.shows, other.is_new_chat, other.is_adding)
      && self.refused == other.refused
      && self.update == other.update
      && self.filter == other.filter
      && self.adds == other.adds
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct Drawn {
  beside: Beside,
  filter: ElementRef,
  add: ElementRef,
  view: ElementRef,
  around: View,
  chats: ScrollState,
  archived: ScrollState,
}

impl Component for Drawn {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let view = ElementRef::new();
    let around = View::of(view.clone());
    ctx.provide(around.clone());
    Self {
      beside: Beside::provide(ctx),
      filter: ElementRef::new(),
      add: ElementRef::new(),
      view,
      around,
      chats: ScrollState::new(),
      archived: ScrollState::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let rows = ctx.children().to_vec();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let link = |symbol, label: &str, name: &str, pressed| {
      let (on_press, id) = (shown.on_press.clone(), format!("{}-{name}", shown.id));
      let presses = keys.presses().once(&id, move || on_press(pressed));
      sidebar_link(symbol, &words.t(label)).id(id).on_click(presses)
    };
    let has_projects = matches!(shown.shows, Shows::Chats | Shows::Archived { .. });
    let new_chat = link("square-pen", "sidebar.new_chat", "new-chat", Pressed::NewChat)
      .note(&*words.t(CTRL_N))
      .selected(shown.is_new_chat)
      .disabled(!has_projects)
      .ref_element(shown.new_chat.clone());
    let search = link("search", "sidebar.search", "search", Pressed::Search)
      .note(&*words.t(CTRL_K))
      .disabled(!has_projects);
    let settings =
      link("settings", "sidebar.settings", "settings", Pressed::Settings).disabled(shown.shows == Shows::NothingKnown);
    let mut below = Column::new().width(ROWS);
    below = match shown.shows {
      Shows::NothingKnown => below,
      Shows::NoProjects => below.child(says(&words.t("sidebar.no_projects"))),
      Shows::Chats => below.with_children(rows),
      Shows::Archived { mark_of_chats } => {
        let nothing = rows.is_empty().then(|| says(&words.t("sidebar.no_archived_chats")));
        let back = link("arrow-left", "sidebar.back_to_chats", "back", Pressed::BackToChats).mark(mark_of_chats);
        below.child(way_back(back)).with_children(rows).with_children(nothing)
      }
    };
    let heading = (shown.shows != Shows::NothingKnown).then(|| self.heading(ctx, &words, &shown));
    let refused = shown.refused.filter(|_| shown.shows != Shows::NothingKnown).map(|why| {
      Column::new()
        .id(format!("{}-refused", shown.id))
        .width(ALL)
        .padding_horizontal(Space::Sm)
        .padding_bottom(Space::Sm)
        .child(Text::new(&why).variant(Type::Label.wrapped()).color(Shade::Attention))
    });
    let update = shown.update.as_ref().map(|update| {
      let (id, on_press) = (format!("{}-update", shown.id), shown.on_press.clone());
      let presses = keys.presses().once(&id, move || on_press(Pressed::Update));
      update.drawn(&words, &id, presses)
    });
    let scrolled = match shown.shows {
      Shows::Archived { .. } => &self.archived,
      _ => &self.chats,
    };
    let below = scroll(self.around.around(below)).scroll_state(scrolled.clone());
    column(&shown.id)
      .ref_element(self.beside.frame())
      .child(new_chat)
      .child(search)
      .with_children(heading)
      .with_children(refused)
      .child(scrolls(ctx, below).ref_element(self.view.clone()))
      .with_children(update)
      .child(settings)
  }
}

impl Drawn {
  fn heading(&self, ctx: &mut Ctx, words: &Words, shown: &Shown) -> Row {
    let is_archive = matches!(shown.shows, Shows::Archived { .. });
    let button = |symbol, label: &str, name: &str| {
      let label = words.t(label);
      icon_button(symbol, &label)
        .tooltip(self.beside.tip(&label))
        .id(format!("{}-{name}", shown.id))
        .size(ButtonSize::Xs)
        .style(ButtonPart::Root, |style| style.square(HEADING_BUTTON))
    };
    let mut filter = button("list-filter", "sidebar.filter_chats", "filter").disabled(shown.shows == Shows::NoProjects);
    if is_archive || shown.filter.is_open() {
      filter = filter.style(ButtonPart::Root, |style| style.foreground(Shade::Text));
    }
    let place = self.filter.clone();
    let filter: Button = opens_at(&shown.filter, filter, move || {
      let button = place.bounds();
      (button.x - BEFORE_FILTER, button.y + button.height)
    });
    let add = button("plus", "common.add_project", "add").loading(shown.is_adding);
    let add: Button = match &shown.adds {
      Some(menu) => {
        let place = self.add.clone();
        opens_at(menu, add, move || {
          let button = place.bounds();
          (button.x - BEFORE_ADD, button.y + button.height)
        })
      }
      None => {
        let (keys, on_press) = (Keys::of(ctx), shown.on_press.clone());
        let adds = move || on_press(Pressed::AddProject);
        add.on_click(keys.presses().once(&format!("{}-add", shown.id), adds))
      }
    };
    let says = if is_archive {
      "sidebar.archived_chats"
    } else {
      "sidebar.projects"
    };
    heading(&words.t(says))
      .child(Row::new().ref_element(self.filter.clone()).child(filter.mount(ctx)))
      .child(Row::new().ref_element(self.add.clone()).child(add.mount(ctx)))
  }
}

pub(crate) fn column(id: &str) -> Column {
  Column::new()
    .id(id)
    .width(WIDTH)
    .height(ALL)
    .padding_top(Space::Xs)
    .padding_horizontal(Space::Sm)
}

pub(crate) fn heading(says: &str) -> Row {
  let says = Text::new(says).variant(Type::Label).color(Shade::Soft).nowrap();
  Row::new()
    .width(ALL)
    .height(height::TITLE_BAR)
    .align_items(Alignment::Center)
    .padding_top(Space::Md)
    .padding_start(Space::Sm)
    .padding_end(Space::Xs)
    .child(says)
    .child(Row::new().flex(1.0))
}

pub(crate) fn way_back(link: Entry) -> Column {
  Column::new().width(ALL).foreground(Shade::Soft).child(link)
}

pub(crate) fn scrolls(ctx: &Ctx, area: Scroll) -> Column {
  Column::new()
    .width(ROWS + Space::Sm.px())
    .flex(1.0)
    .min_height(0.0)
    .child(area.height(ALL).bar_in(ctx, Space::Sm))
}

fn says(nothing: &str) -> Row {
  Row::new()
    .height(height::LINE)
    .align_items(Alignment::Center)
    .padding_horizontal(Space::Sm)
    .child(Text::new(nothing).variant(Type::Label).color(Shade::Soft).nowrap())
}
