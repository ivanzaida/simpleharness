use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::components::{Button, Column, Row, Text, TextInput, TextInputController};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, FocusGroup};
use simpleharness_link::folders::{Inside, Places, Subfolder, join};
use simpleharness_link::project::name_of;

use crate::controls::scrolled::Scrolled;
use crate::controls::{Beside, edge, edge_in_focus, focus, icon_button, input, symbol};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::cut;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::in_one_line;

pub const WIDTH: f32 = 680.0;

const ALL: Dimension = Dimension::Pct(100.0);
const HIGH: f32 = 296.0;
const PLACES: f32 = 148.0;

/// What is in one folder of a computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
  pub path: String,
  pub above: Option<String>,
  pub places: Places,
  pub all: Arc<Vec<Subfolder>>,
  pub left_out: usize,
  pub trouble: Option<Arc<str>>,
}

impl Opened {
  pub fn new(words: &Words, folders: simpleharness_link::folders::Folders) -> Self {
    let (all, left_out, trouble) = match folders.inside {
      Inside::Folders { all, left_out } => (all, left_out, None),
      Inside::NotOpened(why) => (Vec::new(), 0, Some(words.told(&why))),
    };
    Self {
      path: folders.path,
      above: folders.above,
      places: folders.places,
      all: Arc::new(all),
      left_out,
      trouble,
    }
  }
}

/// Every signal is made once, in `create`. The focus begins in the field of the path.
#[derive(Clone)]
pub struct Folders {
  pub id: Arc<str>,
  pub path: Signal<String>,
  /// The one before stays until the next one is there.
  pub opened: Signal<Option<Arc<Opened>>>,
  pub is_opening: Signal<bool>,
  /// The name of one in `opened`.
  pub chosen: Signal<Option<Arc<str>>>,
  pub is_making: Signal<bool>,
  pub new_name: Signal<String>,
  /// Made once, in `create`.
  pub on_open: Arc<dyn Fn(&str) + Send + Sync>,
}

impl PartialEq for Folders {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id && self.path.id() == other.path.id() && Arc::ptr_eq(&self.on_open, &other.on_open)
  }
}

impl From<Folders> for Element {
  fn from(folders: Folders) -> Self {
    Self::component_keyed::<Drawn>(folders.id.clone(), folders)
  }
}

impl Folders {
  fn chooses(&self, name: Option<Arc<str>>) {
    set(&self.is_making, false);
    set(&self.chosen, name);
  }

  fn opens_chosen(&self) {
    if let Some(chosen) = self.chosen.get_untracked() {
      self.opens(&chosen);
    }
  }

  fn opens(&self, name: &str) {
    if let Some(opened) = self.opened.get_untracked() {
      (self.on_open)(&join(&opened.path, name));
    }
  }

  fn goes_up(&self) {
    let above = self.opened.get_untracked().and_then(|opened| opened.above.clone());
    if let Some(above) = above {
      (self.on_open)(&above);
    }
  }

  /// `None` if the key moves nothing.
  fn moved_to(&self, key: &str, page: usize) -> Option<usize> {
    let opened = self.opened.get_untracked()?;
    let last = opened.all.len().checked_sub(1)?;
    let chosen = self.chosen.get_untracked();
    let at = chosen.and_then(|chosen| opened.all.iter().position(|folder| *folder.name == *chosen));
    let next = match (key, at) {
      ("ArrowDown" | "PageDown" | "Home", None) => 0,
      ("ArrowUp" | "PageUp" | "End", None) => last,
      ("ArrowDown", Some(at)) => at + 1,
      ("ArrowUp", Some(at)) => at.saturating_sub(1),
      ("PageDown", Some(at)) => at + page,
      ("PageUp", Some(at)) => at.saturating_sub(page),
      ("Home", Some(_)) => 0,
      ("End", Some(_)) => last,
      _ => return None,
    };
    Some(next.min(last))
  }
}

fn is_plain(event: &KeyboardEvent) -> bool {
  event.focus_within && !event.composing && !(event.shift || event.ctrl || event.alt || event.meta)
}

fn takes(event: &KeyboardEvent) {
  event.stop_propagation();
  event.prevent_default();
}

struct Drawn {
  scrolled: Scrolled,
}

impl Component for Drawn {
  type Props = Folders;

  fn create(ctx: &mut Ctx) -> Self {
    Beside::provide(ctx);
    Self {
      scrolled: Scrolled::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = Of {
      folders: ctx.props::<Folders>().clone(),
      scrolled: self.scrolled.clone(),
    };
    Column::new()
      .id(of.folders.id.clone())
      .width(ALL)
      .spacing(Space::Md)
      .child(Element::component::<PathLine>(of.clone()))
      .child(
        Row::new()
          .width(ALL)
          .height(HIGH)
          .spacing(Space::Md)
          .align_items(Alignment::Start)
          .child(Element::component::<PlacesDrawn>(of.clone()))
          .child(Element::component::<List>(of)),
      )
  }
}

#[derive(Clone)]
struct Of {
  folders: Folders,
  scrolled: Scrolled,
}

impl PartialEq for Of {
  fn eq(&self, other: &Self) -> bool {
    self.folders == other.folders
  }
}

impl Of {
  fn moves(&self, event: &KeyboardEvent) -> bool {
    let scroll = &self.scrolled.scroll;
    let page = ((scroll.viewport_height() / height::ROW) as usize)
      .saturating_sub(1)
      .max(1);
    let Some(at) = self.folders.moved_to(&event.key, page) else {
      return false;
    };
    let name = self.folders.opened.with_untracked(|opened| {
      let folder = opened.as_ref().and_then(|opened| opened.all.get(at));
      folder.map(|folder| Arc::from(&*folder.name))
    });
    self.folders.chooses(name);
    self.shows(at);
    true
  }

  fn shows(&self, at: usize) {
    let scroll = &self.scrolled.scroll;
    let (y, view) = (scroll.scroll_target().1, scroll.viewport_height());
    let top = at as f32 * height::ROW;
    let y = match view <= 0.0 || top < y {
      true => top,
      false => y.max(top + height::ROW - view),
    };
    scroll.set_scroll_pending(0.0, y);
  }
}

struct PathLine {
  field: ElementRef,
}

impl Component for PathLine {
  type Props = Of;

  fn create(ctx: &mut Ctx) -> Self {
    let field = ElementRef::new();
    ctx.focus(&field);
    Self { field }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<Of>().clone();
    let folders = of.folders.clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let up = format!("{}-up", folders.id);
    let has_above = folders
      .opened
      .with(|opened| opened.as_ref().is_some_and(|opened| opened.above.is_some()));
    let goes_up = folders.clone();
    let up = icon_button("arrow-up", &words.t("folders.up"))
      .loading(folders.is_opening.get())
      .disabled(!has_above)
      .on_click(keys.presses().once(&up, move || goes_up.goes_up()))
      .id(up);
    let field = input(&words.t("folders.path"), &folders.path).id(format!("{}-path", folders.id));
    let on_key = move |event: KeyboardEvent| {
      if !is_plain(&event) {
        return;
      }
      match event.key.as_str() {
        "ArrowDown" | "ArrowUp" | "PageDown" | "PageUp" if of.moves(&event) => takes(&event),
        "Enter" => {
          let typed = folders.path.get_untracked();
          let typed = typed.trim();
          let opened = folders.opened.get_untracked();
          let is_there = opened.is_some_and(|opened| opened.path == typed);
          if !is_there && !typed.is_empty() {
            takes(&event);
            (folders.on_open)(typed);
          }
        }
        _ => {}
      }
    };
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(up.mount(ctx))
      .child(
        Row::new()
          .flex(1.0)
          .min_width(0.0)
          .ref_element(self.field.clone())
          .on_key_down(on_key)
          .child(field),
      )
  }
}

struct PlacesDrawn;

impl Component for PlacesDrawn {
  type Props = Of;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Folders {
      id, opened, on_open, ..
    } = ctx.props::<Of>().folders.clone();
    let words = Words::of(ctx);
    let places = opened.with(|opened| {
      let opened = opened.as_ref()?;
      Some((opened.places.clone(), opened.path.clone()))
    });
    let (Places { home, own, drives }, path) = places.unwrap_or_default();
    let above = home
      .iter()
      .map(|path| ("house", path))
      .chain(own.iter().map(|path| ("folder", path)));
    let below = drives.iter().map(|path| ("hard-drive", path));
    let holding = drives
      .iter()
      .chain(&own)
      .chain(&home)
      .filter(|place| lies_in(&path, place));
    let nearest = holding.max_by_key(|place| place.len()).cloned();
    let drawn = |(symbol_name, place): (&'static str, &String), at: usize| {
      let is_it = nearest.as_ref() == Some(place);
      let (on_open, to) = (on_open.clone(), place.clone());
      let name = in_one_line(name_of(place));
      let mut line = Button::empty()
        .width(ALL)
        .height(height::ROW)
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .padding_horizontal(Space::Sm)
        .rounded(Radius::Md)
        .cursor(CursorIcon::Pointer)
        .tab_index(0)
        .focus_entry(is_it)
        .hovered(|style| style.background(Shade::Raised))
        .focus_visible(|style| style.outline(focus()))
        .describe("a11y_role", "button")
        .describe("a11y_name", name.clone())
        .child(symbol(symbol_name))
        .child(Row::new().flex(1.0).min_width(0.0).child(cut(&name, Type::Label)))
        .on_click(move |_| on_open(&to))
        .id(format!("{id}-place-{at}"));
      if is_it {
        line = line.background(Shade::Raised2).describe("a11y_selected", "true");
      }
      Element::from(line)
    };
    let many = usize::from(home.is_some()) + own.len();
    let above: Vec<_> = above.zip(0..).map(|(place, at)| drawn(place, at)).collect();
    let below: Vec<_> = below.zip(many..).map(|(place, at)| drawn(place, at)).collect();
    let divider = (!above.is_empty() && !below.is_empty()).then(|| {
      Column::new()
        .width(ALL)
        .padding_horizontal(Space::Sm)
        .padding_vertical(Space::Xs)
        .child(Row::new().width(ALL).height(1.0).background(Shade::Line))
    });
    Column::new()
      .width(PLACES)
      .flex_shrink(0.0)
      .padding_vertical(Space::Xs)
      .focus_group(FocusGroup::both().one_stop(true))
      .describe("a11y_role", "group")
      .describe("a11y_name", words.t("folders.places"))
      .with_children(above)
      .with_children(divider)
      .with_children(below)
  }
}

/// Both are as their own computer spells them.
fn lies_in(path: &str, place: &str) -> bool {
  let rest = path.strip_prefix(place);
  rest.is_some_and(|rest| place.ends_with(['/', '\\']) || rest.is_empty() || rest.starts_with(['/', '\\']))
}

struct List {
  shown: Mutex<Option<Arc<Opened>>>,
}

impl Component for List {
  type Props = Of;

  fn create(_: &mut Ctx) -> Self {
    Self {
      shown: Mutex::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<Of>().clone();
    let Folders {
      id,
      opened,
      chosen,
      is_making,
      ..
    } = of.folders.clone();
    let words = Words::of(ctx);
    let (opened, chosen, is_making) = (opened.get(), chosen.get(), is_making.get());
    self.begins_at_chosen(&of, opened.as_ref(), chosen.as_deref());
    let around = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .height(ALL)
      .padding(Space::Xs)
      .rounded(Radius::Xl)
      .background(Shade::Raised);
    let making = is_making.then(|| Element::component_keyed::<NewFolder>("new", of.clone()));
    let Some(opened) = opened else {
      return around;
    };
    let says = |text: &str, shade| {
      Column::new()
        .width(ALL)
        .flex(1.0)
        .align_items(Alignment::Center)
        .justify(Justify::Center)
        .padding_horizontal(Space::Lg)
        .child(Text::new(text).variant(Type::Label.wrapped()).color(shade))
    };
    if let Some(why) = &opened.trouble {
      return around.id(format!("{id}-trouble")).child(says(why, Shade::Attention));
    }
    let around = around.with_children(making);
    if opened.all.is_empty() {
      return around.child(says(&words.t("folders.none"), Shade::Soft));
    }
    let keyed = of.clone();
    let on_key = move |event: KeyboardEvent| {
      if !is_plain(&event) {
        return;
      }
      match event.key.as_str() {
        "ArrowRight" => keyed.folders.opens_chosen(),
        "ArrowLeft" => keyed.folders.goes_up(),
        _ if keyed.moves(&event) => {}
        _ => return,
      }
      takes(&event);
    };
    let shown = of.clone();
    let lit = chosen.clone().filter(|_| !is_making);
    let list = of
      .scrolled
      .list(ctx, &opened.all)
      .estimate_height(|_| height::ROW)
      .width(ALL)
      .height(ALL)
      .mount_keyed::<Line, _, _, _>(
        |folder| folder.name.clone(),
        move |folder| LineProps {
          of: shown.clone(),
          is_chosen: lit.as_deref() == Some(&*folder.name),
          folder: folder.clone(),
        },
      );
    let mut listed = Column::new()
      .id(format!("{id}-list"))
      .width(ALL)
      .flex_full(1.0, 1.0, Some(0.0))
      .min_height(0.0)
      .rounded(Radius::Lg)
      .tab_index(0)
      .focus_visible(|style| style.outline(focus()))
      .describe("a11y_role", "listbox")
      .describe("a11y_name", words.t("folders.list"))
      .on_key_down(on_key)
      .child(list);
    if let Some(chosen) = chosen {
      listed = listed.describe("a11y_activedescendant", chosen);
    }
    let left_out = (opened.left_out > 0).then(|| {
      let says = words.t_count("folders.left_out", opened.left_out);
      Column::new()
        .width(ALL)
        .flex_shrink(0.0)
        .padding_horizontal(Space::Sm)
        .padding_top(Space::Xs)
        .child(Text::new(&says).variant(Type::Label.wrapped()).color(Shade::Soft))
    });
    around.child(listed).with_children(left_out)
  }
}

impl List {
  fn begins_at_chosen(&self, of: &Of, opened: Option<&Arc<Opened>>, chosen: Option<&str>) {
    let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
    let is_new = match (shown.as_ref(), opened) {
      (Some(before), Some(now)) => !Arc::ptr_eq(before, now),
      (None, Some(_)) => true,
      (_, None) => false,
    };
    if let Some(opened) = opened.filter(|_| is_new) {
      let at = chosen.and_then(|chosen| opened.all.iter().position(|folder| folder.name == chosen));
      let middle = (HIGH / height::ROW / 2.0) as usize;
      let top = at.map_or(0, |at| at.saturating_sub(middle));
      of.scrolled.scroll.set_scroll_pending(0.0, top as f32 * height::ROW);
      *shown = Some(opened.clone());
    }
  }
}

#[derive(Clone, PartialEq)]
struct LineProps {
  of: Of,
  is_chosen: bool,
  folder: Subfolder,
}

struct Line;

impl Component for Line {
  type Props = LineProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LineProps { of, is_chosen, folder } = ctx.props::<LineProps>().clone();
    let words = Words::of(ctx);
    let says = match &folder {
      Subfolder { is_link: true, .. } => Some("folders.link"),
      Subfolder {
        is_project: true,
        has_git: true,
        ..
      } => Some("folders.added_with_git"),
      Subfolder { is_project: true, .. } => Some("folders.added"),
      Subfolder { has_git: true, .. } => Some("folders.git"),
      _ => None,
    };
    let says = says.map(|says| words.t(says));
    let (name, called) = (in_one_line(&folder.name), Arc::<str>::from(folder.name));
    let folders = of.folders;
    let mut row = Row::new()
      .id(format!("{}-in-{called}", folders.id))
      .describe("a11y_role", "option")
      .describe("a11y_name", name.clone())
      .describe("a11y_selected", if is_chosen { "true" } else { "false" })
      .width(ALL)
      .height(height::ROW)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Sm)
      .rounded(Radius::Md)
      .cursor(CursorIcon::Pointer)
      .hovered(|style| style.background(Shade::Raised2))
      .on_click(move |event: MouseEvent| match event.click_count {
        0 | 1 => folders.chooses(Some(called.clone())),
        2 => folders.opens(&called),
        _ => {}
      })
      .child(symbol("folder"))
      .child(Row::new().flex(1.0).min_width(0.0).child(cut(&name, Type::Label)));
    if let Some(says) = says {
      row = row.describe("a11y_description", says.clone()).child(
        Text::new(&says)
          .variant(Type::Label)
          .color(Shade::Soft)
          .nowrap()
          .flex_shrink(0.0),
      );
    }
    match is_chosen {
      true => row.background(Shade::Raised2),
      false => row,
    }
  }
}

struct NewFolder {
  field: TextInputController,
}

impl Component for NewFolder {
  type Props = Of;

  fn create(ctx: &mut Ctx) -> Self {
    let field = TextInputController::new();
    ctx.focus(&field.element_ref());
    Self { field }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let folders = ctx.props::<Of>().folders.clone();
    let look = ctx.theme();
    let style = |shade: Shade| TextStyle {
      color: look.palette_color(shade),
      ..look.typography_style(Type::Label)
    };
    let label = Words::of(ctx).t("folders.new_name");
    let stops = folders.is_making.clone();
    let field = TextInput::new(folders.new_name.clone())
      .single_line()
      .controller(self.field.clone())
      .text_style(style(Shade::Text))
      .placeholder(&label)
      .placeholder_style(style(Shade::Soft))
      .cursor(CursorIcon::Text)
      .width(ALL)
      .height(height::PANE_BUTTON)
      .padding_horizontal(Space::Xs)
      .rounded(Radius::Md)
      .background(Shade::Frame)
      .border(edge(Shade::Edge))
      .focus_visible(|style| style.outline(edge_in_focus(Shade::Focus)))
      .tab_index(0)
      .describe("a11y_role", "textbox")
      .describe("a11y_name", label)
      .on_key_down(move |event: KeyboardEvent| {
        if is_plain(&event) && event.key == "Escape" {
          takes(&event);
          set(&stops, false);
        }
      })
      .id(format!("{}-new", folders.id));
    Row::new()
      .width(ALL)
      .height(height::ROW)
      .flex_shrink(0.0)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Sm)
      .rounded(Radius::Md)
      .background(Shade::Raised2)
      .child(symbol("folder"))
      .child(Row::new().flex(1.0).min_width(0.0).child(field))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn folders_know_the_place_in_which_a_path_lies() {
    for (path, place, lies) in [
      ("/Users/kim/code", "/Users/kim", true),
      ("/Users/kim", "/Users/kim", true),
      ("/Users/kimberly", "/Users/kim", false),
      ("/Users/kim", "/", true),
      (r"D:\code", r"D:\", true),
      (r"D:\code", r"C:\", false),
    ] {
      assert_eq!(lies_in(path, place), lies, "{path} in {place}");
    }
  }
}
