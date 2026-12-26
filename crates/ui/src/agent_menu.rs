use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Placement};
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::app::theme::{IconSize, Theme};
use lurq::components::{Column, Row, ScrollVertical, Text, TextInput, TextInputController};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ScrollState, ShrinkLimit};
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonSize, ButtonVariant, MenuItem, MenuItemPart, MenuItemState, MenuKeys, Recipe, Selector};
use simpleharness_link::visible::written_out;

use crate::controls::{edge, edge_in_focus, focus, menu_button, spinner};
use crate::i18n::{Part, Words};
use crate::menu::{CHOICE, Handle, Line, Menu, TYPED, item, menu};
use crate::rows::cut;
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::under_box::Opens;
use crate::words::{agent_symbol, in_one_line};

const ALL: Dimension = Dimension::Pct(100.0);
const HALF: Dimension = Dimension::Pct(50.0);
const RING: f32 = 14.0;
/// The menu also has its heading and the button, and all of it has to fit above the message box of a small window.
const MOST_OF_THE_WINDOW: f32 = 0.25;
const FIELD: f32 = 120.0;
const WHY: &str = "agent-menu-why";

const AGENTS: f32 = 300.0;
const ACCOUNTS: f32 = 240.0;
const ACCOUNTS_ON_TOP: f32 = 220.0;
const EFFORTS: f32 = 160.0;
const TICK: f32 = 14.0;

pub fn agents(handle: &Handle) -> Menu {
  menu(handle)
    .width(AGENTS)
    .placement(Placement::TopEnd)
    .offset(-Space::Xxs.px(), Space::Md.px() + Space::Xxs.px())
}

pub fn models(handle: &Handle) -> Menu {
  menu(handle).width(AGENTS).placement(Placement::BottomEnd)
}

pub fn efforts(handle: &Handle) -> Menu {
  menu(handle).width(EFFORTS)
}

pub fn accounts_on_top(handle: &Handle) -> Menu {
  menu(handle)
    .width(ACCOUNTS_ON_TOP)
    .grows()
    .placement(Placement::BottomEnd)
}

pub fn accounts(handle: &Handle, opens: Opens) -> Menu {
  let placement = match opens {
    Opens::Above => Placement::TopStart,
    Opens::Below => Placement::BottomStart,
  };
  menu(handle)
    .width(ACCOUNTS)
    .grows()
    .placement(placement)
    .offset(Space::Sm.px(), Space::Xs.px())
}

/// Down leads from it to the [`name_field`] with the same `keys`, if that is there: a menu that keeps the focus in a field
/// moves it nowhere by itself.
pub fn account_on_top(ctx: &mut Ctx, id: &str, name: &str, handle: &Handle, keys: &MenuKeys) -> Element {
  let (field, moves) = (keys.field().clone(), ctx.focus_handle());
  let button = menu_button(&in_one_line(name)).size(ButtonSize::Xs).id(id);
  Row::new()
    .min_width(0.0)
    .flex_shrink(1.0)
    .shrink_limit(ShrinkLimit::Content)
    .child(handle.on(button).mount(ctx))
    .on_key_down(move |event: KeyboardEvent| {
      if event.focus_within && event.key == "ArrowDown" && field.is_attached() {
        event.stop_propagation();
        event.prevent_default();
        moves.focus(&field);
      }
    })
    .into()
}

#[derive(Clone, Copy, Debug)]
pub struct Model<'a> {
  pub agent: &'a str,
  pub name: &'a str,
  pub effort: Option<&'a str>,
  pub account: &'a str,
  pub back: Option<&'a str>,
}

pub fn model(ctx: &Ctx, model: Model) -> MenuItem {
  let Model {
    agent,
    name,
    effort,
    account,
    back,
  } = model;
  let part = || Row::new().max_width(ALL).height(TICK).align_items(Alignment::Center);
  let name = in_one_line(name);
  let named = Row::new()
    .min_width(0.0)
    .flex_shrink(1.0)
    .spacing(Space::Xs)
    .align_items(Alignment::Center)
    .child(cut(&name, Type::Label).name())
    .with_children(effort.map(|effort| cut(&in_one_line(effort), Type::Label).name().color(Shade::Soft)));
  let named = part()
    .spacing(Space::Sm)
    .child(icon(agent_symbol(agent)).size(IconSize::Md).color(Shade::Soft))
    .child(named);
  let whose = part().with_children(whose(ctx, &in_one_line(account), back));
  let content = Row::new().width(ALL).spacing(Space::Sm);
  let content = match back {
    // A time is never cut, and with a day in it there is often no room left beside it.
    Some(_) => content
      .wrap()
      .justify(Justify::End)
      .child(named.flex_full(1.0, 0.0, None))
      .child(whose),
    None => content
      .child(named.flex_full(1.0, 1.0, None))
      .child(whose.max_width(HALF).flex_shrink(0.0)),
  };
  // Of a choice alone the content is all that the line shows, and its tick is level with its top.
  let line = item(&name)
    .state(CHOICE, true)
    .style(MenuItemPart::Root, |root| root.padding_y((height::ROW - TICK) / 2.0))
    .content(content);
  if back.is_some() { line.quiet() } else { line }
}

fn whose(ctx: &Ctx, account: &str, back: Option<&str>) -> Vec<Element> {
  let account = cut(account, Type::Label).color(Shade::Soft);
  let Some(back) = back else {
    return vec![account.into()];
  };
  let mut around = [String::new(), String::new()];
  let mut side = 0;
  for part in Words::of(ctx).t_parts("agent_menu.of_account") {
    match part {
      Part::Place(name) if name == "account" => side = 1,
      Part::Place(_) => around[side].push_str(back),
      Part::Text(text) => around[side].push_str(&text),
    }
  }
  let [before, after] = around.map(|text| {
    Text::new(&text)
      .variant(Type::Label)
      .color(Shade::Soft)
      .nowrap()
      .flex_shrink(0.0)
  });
  vec![before.into(), account.into(), after.into()]
}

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
    watching.watches_only([&room, &says], {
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
      .middle_button_autoscroll(true)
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
  menu: Handle,
  is_on: Signal<bool>,
  text: Signal<String>,
  field: TextInputController,
  search: ElementRef,
  has_search: Arc<AtomicBool>,
}

impl Typing {
  /// The line has this id, and the field `<id>-field`. The line has to stand in the menu of this handle.
  pub fn new(id: &str, menu: &Handle) -> Self {
    Self {
      id: id.into(),
      menu: menu.clone(),
      is_on: menu.is_typed_in.clone(),
      text: Signal::new(String::new()),
      field: TextInputController::new(),
      search: ElementRef::new(),
      has_search: Arc::default(),
    }
  }

  /// In a menu that [`keeps_focus`](crate::menu::Menu::keeps_focus) no line can have the focus: it goes back to the search or
  /// the [`name_field`], if that is put in through this, before the line. A menu that has one at times needs two of these.
  pub fn beside(&self, search: impl Into<Element>) -> Element {
    self.has_search.store(true, Ordering::Relaxed);
    Column::new()
      .align_items(Alignment::Stretch)
      .ref_element(self.search.clone())
      .child(search)
      .into()
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterEnter {
  MenuCloses,
  MenuStays,
  /// The next Enter chooses the first line, and no longer this one.
  KeysBeginAnew,
}

/// `effort` is `None` for the default of the model, and so is what `save` gets once the field was emptied.
pub fn typed_effort(
  ctx: &mut Ctx,
  typing: &Typing,
  effort: Option<&str>,
  after_enter: AfterEnter,
  save: impl Fn(Option<String>) + Send + Sync + 'static,
) -> MenuItem {
  let words = Words::of(ctx);
  let (name, unset) = (words.t("agent_menu.effort"), words.t("agent_menu.default"));
  let says = in_one_line(effort.unwrap_or(&unset));
  // With the effort in the name, a menu with a search would begin at its first line again as soon as one is saved.
  // lurq has the keys begin anew once a line is called otherwise.
  let is_called = match typing.is_on.get() && after_enter == AfterEnter::KeysBeginAnew {
    true => format!("{name} "),
    false => name.to_string(),
  };
  let line = item(&is_called)
    .detail(&says)
    .id(typing.id.clone())
    // Only of a choice is the content all that the line shows.
    .state(CHOICE, true)
    .state(TYPED, true)
    .style(MenuItemPart::Root, |root| root.padding_y(0.0))
    .keeps_open(true);
  let line = match typing.has_search.load(Ordering::Relaxed) {
    // By a key the keys would stay on this line while one types the name of a model, and Enter would not take that.
    true => line,
    false => line.key(typing.id.clone()),
  };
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
      .child(field(ctx, typing, moves, effort, after_enter, save));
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
  after_enter: AfterEnter,
  save: impl Fn(Option<String>) + Send + Sync + 'static,
) -> TextInput {
  let on_key = {
    let (id, menu, effort) = (typing.id.clone(), typing.menu.clone(), effort.clone());
    let (is_on, text) = (typing.is_on.clone(), typing.text.clone());
    move |event: KeyboardEvent| {
      // One that is held comes here again, with its default prevented.
      if !event.focus_within || event.composing || event.default_prevented() {
        return;
      }
      let is_plain = !(event.ctrl || event.alt || event.meta);
      match event.key.as_str() {
        "Escape" => set(&text, effort.clone()),
        "Enter" if is_plain && after_enter == AfterEnter::MenuCloses => menu.close(),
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
  let style = |shade| of_a_line(look, shade);
  TextInput::new(typing.text.clone())
    .single_line()
    .controller(typing.field.clone())
    .select_on_focus(true)
    .text_style(style(Shade::Text))
    .placeholder(&words.t("agent_menu.default"))
    .placeholder_style(style(Shade::Soft))
    .cursor(CursorIcon::Text)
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

fn of_a_line(look: &Theme, shade: Shade) -> TextStyle {
  TextStyle {
    color: look.palette_color(shade),
    ..look.typography_style(Type::Label)
  }
}

/// The menu needs `.keeps_focus(keys)` with the same `keys`. What was typed is gone when the menu opens again.
pub fn name_field(label: &str, name: &Signal<String>, keys: &MenuKeys) -> NameField {
  NameField {
    id: None,
    label: label.into(),
    name: name.clone(),
    keys: keys.clone(),
    below: None,
  }
}

#[derive(Clone)]
#[must_use = "it is an element once it is put into one"]
pub struct NameField {
  id: Option<Arc<str>>,
  label: Arc<str>,
  name: Signal<String>,
  keys: MenuKeys,
  below: Option<Handle>,
}

impl NameField {
  pub fn id(mut self, id: &str) -> Self {
    self.id = Some(id.into());
    self
  }

  /// While nothing is typed, the left arrow leads to the button of this menu: Tab would close them all.
  pub fn below(mut self, menu: &Handle) -> Self {
    self.below = Some(menu.clone());
    self
  }
}

impl From<NameField> for Element {
  fn from(field: NameField) -> Self {
    Element::component_keyed::<Naming>("name-field", field)
  }
}

impl PartialEq for NameField {
  fn eq(&self, other: &Self) -> bool {
    let of = |field: &Self| (field.name.id(), field.keys.field().focus_signal().id());
    (&self.id, &self.label, &self.below) == (&other.id, &other.label, &other.below) && of(self) == of(other)
  }
}

struct Naming {
  name: Signal<String>,
  has_begun: AtomicBool,
}

impl Component for Naming {
  type Props = NameField;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      name: ctx.props::<NameField>().name.clone(),
      has_begun: AtomicBool::new(false),
    }
  }

  fn on_unmounted(&self) {
    set(&self.name, String::new());
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let NameField {
      id,
      label,
      name,
      keys,
      below,
    } = ctx.props::<NameField>().clone();
    if !self.has_begun.swap(true, Ordering::Relaxed) {
      // A page of a menu gives the focus to what comes first in it, and that is the way back.
      ctx.focus(keys.field());
    }
    let look = ctx.theme().clone();
    let moves = ctx.focus_handle();
    let leads_up = move |event: KeyboardEvent| {
      let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
      let is_for_this = event.focus_within && is_plain && !event.composing && event.key == "ArrowLeft";
      if let Some(menu) = &below
        && is_for_this
        && name.with_untracked(String::is_empty)
      {
        event.stop_propagation();
        event.prevent_default();
        moves.focus(&menu.button);
      }
    };
    let mut field = TextInput::new(self.name.clone())
      .single_line()
      .ref_element(keys.field().clone())
      .text_style(of_a_line(&look, Shade::Text))
      .placeholder(&label)
      .placeholder_style(of_a_line(&look, Shade::Soft))
      .cursor(CursorIcon::Text)
      .flex(1.0)
      .min_width(0.0)
      .height(ALL)
      .tab_index(0)
      .describe("a11y_role", "textbox")
      .describe("a11y_name", label)
      .on_key_down(leads_up);
    if let Some(id) = id {
      field = field.id(id);
    }
    Row::new()
      .width(ALL)
      .height(height::ROW)
      .padding_horizontal(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(icon("pencil").size(IconSize::Md).color(Shade::Soft))
      .child(field)
  }
}
