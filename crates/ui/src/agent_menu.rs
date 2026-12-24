use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, ScrollVertical, Text, TextInput, TextInputController};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonSize, ButtonVariant, MenuItem, MenuItemPart, MenuItemState, Recipe, Selector};
use simpleharness_link::visible::written_out;

use crate::controls::{edge, edge_in_focus, focus, spinner};
use crate::i18n::Words;
use crate::menu::{CHOICE, Handle, Search, TYPED, item};
use crate::rows::cut;
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height, icon};

const ALL: Dimension = Dimension::Pct(100.0);
const RING: f32 = 14.0;
/// The menu also has its heading and the button, and all of it has to fit above the message box of a small window.
const MOST_OF_THE_WINDOW: f32 = 0.25;
const FIELD: f32 = 120.0;
const WHY: &str = "agent-menu-why";

/// Of the buttons it decides only how they look.
pub fn trouble(why: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  let why = written_out(why);
  // A sentence that comes in the place of another one is read from its beginning.
  let says = Element::component_keyed::<Why>(&*why, Arc::from(&*why));
  in_place_of_the_models("alert", says, helps)
}

/// Of the buttons it decides only how they look.
pub fn waiting(says: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  let ring = Row::new()
    .size(RING, Type::Label.wrapped_line())
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .child(spinner());
  let says = Text::new(&written_out(says))
    .variant(Type::Label.wrapped())
    .color(Shade::Soft);
  let says = Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .padding_horizontal(Space::Sm)
    .child(ring)
    .child(Column::new().flex(1.0).min_width(0.0).child(says));
  in_place_of_the_models("status", says, helps)
}

fn in_place_of_the_models(
  role: &'static str,
  says: impl Into<Element>,
  helps: impl IntoIterator<Item = Button>,
) -> Element {
  let helps = helps
    .into_iter()
    .map(|help| help.variant(ButtonVariant::Secondary).size(ButtonSize::Sm));
  let helps: Vec<Button> = helps.collect();
  let helps = (!helps.is_empty()).then(|| {
    Row::new()
      .wrap()
      .spacing(Space::Sm)
      .padding_horizontal(Space::Sm)
      .with_children(helps)
  });
  Column::new()
    .width(ALL)
    .spacing(Space::Md)
    .padding_top(Space::Xs)
    .padding_bottom(Space::Sm)
    .describe("a11y_role", role)
    .child(says)
    .with_children(helps)
    .into()
}

struct Why {
  scrolls: Signal<bool>,
  _watching: Watching,
  room: ElementRef,
  says: ElementRef,
  scrolled: ScrollState,
}

impl Component for Why {
  type Props = Arc<str>;

  fn create(ctx: &mut Ctx) -> Self {
    let (scrolls, room, says) = (ctx.signal(false), ElementRef::new(), ElementRef::new());
    let watching = Watching::default();
    watching.on([&room, &says], {
      let (scrolls, room, says) = (scrolls.clone(), room.clone(), says.clone());
      move || set(&scrolls, says.height() > room.height() + 0.5)
    });
    Self {
      scrolls,
      _watching: watching,
      room,
      says,
      scrolled: ScrollState::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let why = ctx.props::<Arc<str>>().clone();
    let says = Text::new(&why)
      .variant(Type::Label.wrapped())
      .color(Shade::Attention)
      .selectable(true);
    // The bar for scrolling stands in what is free at the right.
    let says = Column::new()
      .ref_element(self.says.clone())
      .width(ALL)
      .padding_horizontal(Space::Sm)
      .child(says);
    let scrolled = self.scrolled.clone();
    let room = ScrollVertical::new(says)
      .with_scroll_state(scrolled.clone())
      .ref_element(self.room.clone())
      .width(ALL)
      .max_height(ctx.window().logical_height() * MOST_OF_THE_WINDOW);
    match self.scrolls.get() {
      true => room
        .tab_index(0)
        .rounded(Radius::Sm)
        .focus_visible(|style| style.outline(focus()))
        .describe("a11y_role", "region")
        .describe("a11y_name", Words::of(ctx).t("agent_menu.why"))
        .id(WHY)
        // The arrow keys of the menu would lead past what is not seen yet, and Tab closes it.
        .on_key_down(move |event: KeyboardEvent| {
          let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
          let down = match event.key.as_str() {
            "ArrowDown" => 2.0,
            "ArrowUp" => -2.0,
            _ => return,
          };
          if !(event.focus_within && is_plain) {
            return;
          }
          let before = scrolled.scroll_y();
          scrolled.scroll_by(0.0, down * Type::Label.wrapped_line());
          if scrolled.scroll_y() != before {
            event.stop_propagation();
            event.prevent_default();
          }
        }),
      false => room,
    }
  }
}

/// One for each menu, made in `create`.
#[derive(Clone)]
pub struct Typing {
  id: Arc<str>,
  is_on: Signal<bool>,
  text: Signal<String>,
  field: TextInputController,
  search: ElementRef,
}

impl Typing {
  /// The line has this id, and the field `<id>-field`. The line has to stand in the menu of this handle.
  pub fn new(id: &str, menu: &Handle) -> Self {
    Self {
      id: id.into(),
      is_on: menu.is_typed_in.clone(),
      text: Signal::new(String::new()),
      field: TextInputController::new(),
      search: ElementRef::new(),
    }
  }

  /// In a menu that [`keeps_focus`](crate::menu::Menu::keeps_focus) no line can have the focus: it goes back to the search,
  /// if that is put in through this.
  pub fn beside(&self, search: Search) -> Element {
    Column::new()
      .align_items(Alignment::Stretch)
      .ref_element(self.search.clone())
      .child(search)
      .into()
  }
}

/// `effort` is `None` for the default of the model, and so is what `save` gets once the field was emptied.
pub fn typed_effort(
  ctx: &mut Ctx,
  typing: &Typing,
  effort: Option<&str>,
  save: impl Fn(Option<String>) + Send + Sync + 'static,
) -> MenuItem {
  let words = Words::of(ctx);
  let (name, unset) = (words.t("agent_menu.effort"), words.t("agent_menu.default"));
  let says = written_out(effort.unwrap_or(&unset)).replace('\n', " ");
  // With the effort in the name, a menu with a search would begin at its first line again as soon as one is saved.
  let line = item(&name)
    .detail(&says)
    .id(typing.id.clone())
    .key(typing.id.clone())
    // Only of a choice is the content all that the line shows.
    .state(CHOICE, true)
    .state(TYPED, true)
    .style(MenuItemPart::Root, |root| root.padding_y(0.0))
    .keeps_open(true);
  let effort = effort.unwrap_or_default().to_owned();
  let moves = ctx.focus_handle();
  let content = Row::new()
    .width(ALL)
    .height(height::ROW)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(Text::new(&name).variant(Type::Label).color(Shade::Soft).nowrap())
    .child(Row::new().flex(1.0));
  if typing.is_on.get() {
    // It stays the line that the keys of the menu are on, or a second Enter would choose the first model.
    let content = content
      .padding_horizontal(Space::Sm)
      // Every press that the menu hears of ends the typing.
      .on_mouse_down(|event: MouseEvent| {
        if event.button == MouseButton::Left {
          event.stop_propagation();
          event.prevent_default();
        }
      })
      .child(field(ctx, typing, moves, effort, save));
    return line.rules(&while_typing()).content(content);
  }
  let typing = typing.clone();
  let content = content
    .child(cut(&says, Type::Label).color(Shade::Soft))
    .child(icon("pencil").size(IconSize::Xs).color(Shade::Soft));
  line.content(content).on_select(move || {
    set(&typing.text, effort.clone());
    set(&typing.is_on, true);
    moves.focus(&typing.field.element_ref());
  })
}

fn while_typing() -> Recipe {
  let root = MenuItemPart::Root;
  Recipe::new()
    .base(root, |root| root.padding_x(0.0).cursor(CursorIcon::Default))
    .hovered(root, |root| root.background(Shade::Raised))
    .state(MenuItemState::Active, root, |root| root.background(Shade::Raised))
    .when(Selector::new().state(MenuItemState::Active).hovered(), root, |root| {
      root.background(Shade::Raised)
    })
}

fn field(
  ctx: &Ctx,
  typing: &Typing,
  moves: FocusHandle,
  effort: String,
  save: impl Fn(Option<String>) + Send + Sync + 'static,
) -> TextInput {
  let on_key = {
    let (id, effort) = (typing.id.clone(), effort.clone());
    let (is_on, text) = (typing.is_on.clone(), typing.text.clone());
    move |event: KeyboardEvent| {
      // One that is held comes here again, with its default prevented.
      if !event.focus_within || event.composing || event.default_prevented() {
        return;
      }
      let is_plain = !(event.ctrl || event.alt || event.meta);
      match event.key.as_str() {
        "Escape" => set(&text, effort.clone()),
        "Enter" if is_plain => {}
        _ => return,
      }
      set(&is_on, false);
      event.stop_propagation();
      event.focus_key(id.clone());
    }
  };
  let on_blur = {
    let (is_on, text, search) = (typing.is_on.clone(), typing.text.clone(), typing.search.clone());
    move || {
      // Where a key or a press in the menu has ended the typing, the field loses the focus because it is taken away.
      if !is_on.get_untracked() && search.is_attached() {
        moves.focus(&search);
      }
      set(&is_on, false);
      let typed = text.get_untracked();
      let typed = typed.trim();
      if typed != effort.trim() {
        save((!typed.is_empty()).then(|| typed.to_owned()));
      }
    }
  };
  let (look, words) = (ctx.theme(), Words::of(ctx));
  let style = |shade: Shade| TextStyle {
    color: look.palette_color(shade),
    ..look.typography_style(Type::Label)
  };
  TextInput::new(typing.text.clone())
    .single_line()
    .controller(typing.field.clone())
    .select_on_focus(true)
    .text_style(style(Shade::Text))
    .placeholder(&words.t("agent_menu.default"))
    .placeholder_style(style(Shade::Soft))
    .width(FIELD)
    .height(height::PANE_BUTTON)
    .padding_horizontal(Space::Xs)
    .rounded(Radius::Md)
    .background(Shade::Frame)
    .border(edge(Shade::Edge))
    .focus_visible(|style| style.outline(edge_in_focus(Shade::Focus)))
    .tab_index(0)
    .describe("a11y_role", "textbox")
    .describe("a11y_name", words.t("agent_menu.effort"))
    // What is around it prevents what a press does by itself, such as to set the caret.
    .on_mouse_down(|event: MouseEvent| {
      if event.button == MouseButton::Left {
        event.stop_propagation();
      }
    })
    .on_key_down(on_key)
    .on_blur(on_blur)
    .id(format!("{}-field", typing.id))
}
