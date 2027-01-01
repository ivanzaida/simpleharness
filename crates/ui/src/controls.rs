mod beside;
pub mod scrolled;
mod split;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::{KeyboardEvent, ScrollEvent};
use lurq::app::theme::{BorderSize, IconSize, ShadowStyle};
use lurq::components::{Column, Popup, Row, ScrollVertical, Text, TextInput, TextInputController};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;
use lurq::layout::scrollbar::ScrollBarStyle;
use lurq::layout::text_style::TextStyle;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, HitTestBehavior, Outline};
use lurq::ui::{
  Button, ButtonSize, ButtonVariant, Field, FieldControl, Icon, Input, InputPart, InputSize, PasswordInput, Recipe,
  SegmentedControl, Switch, Textarea, Tooltip,
};

pub use self::beside::tipped;
pub(crate) use self::beside::{Beside, Outside, Room, Tipped, tip_beside};
pub use self::split::{SplitButton, split_button};
use crate::theme::{NOT_NOW, Radius, Shade, Space, Type, height, icon};

const ALL: Dimension = Dimension::Pct(100.0);

pub const ON: &str = "on";
pub const CODE: &str = "code";
pub(crate) const MENU: &str = "menu";
pub(crate) const CHOOSER: &str = "chooser";
pub(crate) const KEYED: &str = "keyed";
pub(crate) const TIP: f32 = 320.0;
const BESIDE_A_BAR: f32 = 4.0;

pub fn main(label: &str) -> Button {
  Button::new(label).variant(ButtonVariant::Primary).size(ButtonSize::Md)
}

pub fn quiet(label: &str) -> Button {
  Button::new(label)
    .variant(ButtonVariant::Secondary)
    .size(ButtonSize::Md)
}

pub fn plain(label: &str) -> Button {
  Button::new(label).variant(ButtonVariant::Ghost).size(ButtonSize::Md)
}

/// It only shows the key. Whoever has the button hears it.
pub fn keyed(button: Button, key: &str) -> Button {
  button
    .trailing(Text::new(key).variant(Type::Caption))
    .state(KEYED, true)
}

/// For words that say what is going on, "Connecting". A button that is only `.loading(true)` keeps its width, so that the
/// spinner covers the words.
pub fn working(button: Button) -> Button {
  button.icon("loader-circle").loading(true)
}

/// The label becomes a tooltip only with `.mount(ctx)`. `ButtonSize::Xs`, for the heading of a pane, makes only the symbol
/// smaller.
pub fn icon_button(symbol: &'static str, label: &str) -> Button {
  Button::new(label)
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Sm)
    .icon(symbol)
    .icon_only(true)
}

pub fn icon_button_in_list(symbol: &'static str, label: &str) -> Button {
  // Above the button it would lie over that of the row there.
  let beside = tip(label).placement(Placement::Right);
  icon_button(symbol, label).tooltip(beside)
}

pub fn menu_button(value: &str) -> Button {
  quiet(value).trailing_icon("chevron-down").state(MENU, true)
}

pub fn chooser(symbol_name: &'static str, value: &str) -> Button {
  quiet(value)
    .size(ButtonSize::Lg)
    .leading(symbol(symbol_name).size(IconSize::Sm))
    .trailing_icon("chevron-down")
    .full_width(true)
    .fill_label(true)
    .state(CHOOSER, true)
}

pub fn switch(label: &str) -> Switch {
  Switch::new(label).label_hidden(true)
}

/// An id that is given to the element leaves its segments without one. So `sets` changes the control before it is mounted,
/// with `.id(..)` or `.disabled(..)`.
pub fn segments<T: Clone + PartialEq + Send + Sync + 'static>(
  ctx: &mut Ctx,
  label: &str,
  value: T,
  choices: impl IntoIterator<Item = (T, impl AsRef<str>)>,
  on_change: impl Fn(&T) + Send + Sync + 'static,
  sets: impl FnOnce(SegmentedControl<T>) -> SegmentedControl<T>,
) -> Element {
  let control = SegmentedControl::controlled(value, choices, on_change)
    .label(label)
    .full_width(true);
  sets(control).mount(ctx)
}

pub fn input(label: &str, text: &Signal<String>) -> Input {
  Input::new(text.clone())
    .label(label)
    .size(InputSize::Lg)
    .full_width(true)
}

pub fn secret(label: &str, text: &Signal<String>) -> PasswordInput {
  PasswordInput::new(text.clone())
    .label(label)
    .size(InputSize::Lg)
    .full_width(true)
    .reveal_button(false)
    .input_rules(&Recipe::new().base(InputPart::Control, |style| style.typography(Type::Code)))
}

pub fn growing(label: &str, text: &Signal<String>, most: usize) -> Textarea {
  Textarea::new(text.clone()).label(label).rows(1, most).full_width(true)
}

pub fn field(label: &str, control: impl FieldControl + 'static) -> Field {
  Field::new(label, control).full_width(true)
}

pub fn tip(text: &str) -> Tooltip {
  Tooltip::new(text)
}

#[track_caller]
pub fn symbol(name: &'static str) -> Icon {
  icon(name).size(IconSize::Md).color(Shade::Soft)
}

pub fn spinner() -> Icon {
  icon("loader-circle").size(IconSize::Sm).color(Shade::Soft).spin(true)
}

/// It is drawn inside, for lists cut what stands over their edge.
pub fn focus() -> Outline {
  Outline::new(2.0, Shade::Focus).offset(-2.0)
}

/// It scrolls once it has a height, such as `.height(Dimension::Pct(100.0))`. Without one it is as high as its content.
/// Only with a `.label(..)` does Tab stop at it and the keys scroll it, which it needs unless Tab goes through what it holds.
pub fn scroll(content: impl Into<Element>) -> Scroll {
  let content = Column::new().width(ALL).child(content);
  Scroll(ScrollVertical::new(content).middle_button_autoscroll(true))
}

pub struct Scroll(ScrollVertical);

impl Scroll {
  pub fn id(self, id: impl Into<Arc<str>>) -> Self {
    Self(self.0.id(id))
  }

  pub fn key(self, key: impl Into<Arc<str>>) -> Self {
    Self(self.0.key(key))
  }

  pub fn width(self, width: impl Into<Dimension>) -> Self {
    Self(self.0.width(width))
  }

  pub fn height(self, height: impl Into<Dimension>) -> Self {
    Self(self.0.height(height))
  }

  pub fn max_height(self, height: impl Into<Dimension>) -> Self {
    Self(self.0.max_height(height))
  }

  /// As high as its content, until it is given less.
  pub fn shrinks(self) -> Self {
    Self(self.0.flex_shrink(1.0).min_height(0.0))
  }

  pub fn scroll_state(self, state: ScrollState) -> Self {
    Self(self.0.with_scroll_state(state))
  }

  pub(crate) fn on_scroll(self, hears: impl Fn(ScrollEvent) + Send + Sync + 'static) -> Self {
    Self(self.0.on_scroll(hears))
  }

  /// lurq gives the bar each press within four pixels of its track, and not of its thumb. As wide as the thumb and so far to
  /// the edge, the track leaves the rows beside the gap all of theirs.
  pub(crate) fn bar_in(self, ctx: &Ctx, gap: Space) -> Self {
    let bar = ctx.theme().scrollbar().clone();
    let width = bar.width - 2.0 * bar.thumb_inset;
    let bar = ScrollBarStyle {
      width,
      thumb_inset: 0.0,
      edge_inset: Some(gap.px() - width - BESIDE_A_BAR),
      ..bar
    };
    Self(self.0.scrollbar(bar))
  }

  pub fn focusable(self, focusable: bool) -> Self {
    Self(self.0.focusable(focusable))
  }

  pub fn label(self, label: &str) -> Self {
    let area = self.0.tab_index(0).focus_visible(|style| style.outline(focus()));
    Self(area.describe("a11y_role", "region").describe("a11y_name", label))
  }

  pub fn with_other_focus_ring(self, ring: Outline) -> Self {
    Self(self.0.focus_visible(|style| style.outline(ring)))
  }
}

impl From<Scroll> for Element {
  fn from(scroll: Scroll) -> Self {
    scroll.0.into()
  }
}

/// It takes the focus as it appears, with all of the name selected.
#[derive(Clone)]
pub struct Rename {
  pub id: Arc<str>,
  pub label: Arc<str>,
  pub name: Arc<str>,
  pub width: f32,
  pub refused: Option<Arc<str>>,
  /// Whoever has the field then says beside it why it is refused.
  pub beside: bool,
  /// Made once, in `create`: a new one in each `render` would render the field each time.
  pub save: Arc<dyn Fn(String) + Send + Sync>,
  pub cancel: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Rename {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.name, &self.refused) == (&other.id, &other.label, &other.name, &other.refused)
      && (self.width, self.beside) == (other.width, other.beside)
      && Arc::ptr_eq(&self.save, &other.save)
      && Arc::ptr_eq(&self.cancel, &other.cancel)
  }
}

impl From<Rename> for Element {
  fn from(rename: Rename) -> Self {
    Element::component_keyed::<RenameField>(rename.id.clone(), rename)
  }
}

struct RenameField {
  text: Signal<String>,
  field: TextInputController,
  left: Arc<Mutex<Left>>,
}

/// A field that goes loses the focus, and must not save once more then.
#[derive(Default)]
struct Left {
  is_over: bool,
  saved: Option<String>,
}

impl Component for RenameField {
  type Props = Rename;

  fn create(ctx: &mut Ctx) -> Self {
    let name = ctx.props::<Rename>().name.to_string();
    let field = TextInputController::new();
    ctx.focus(&field.element_ref());
    Self {
      text: Signal::new(name),
      field,
      left: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let rename = ctx.props::<Rename>().clone();
    let cancel = {
      let (left, cancel) = (self.left.clone(), rename.cancel.clone());
      move || {
        left.lock().unwrap_or_else(PoisonError::into_inner).is_over = true;
        cancel();
      }
    };
    let save = {
      let (rename, text) = (rename.clone(), self.text.clone());
      let (left, cancel) = (self.left.clone(), cancel.clone());
      move |is_left: bool| {
        let name = text.get_untracked();
        let name = name.trim();
        let mut done = left.lock().unwrap_or_else(PoisonError::into_inner);
        if done.is_over || is_left && done.saved.as_deref() == Some(name) {
          return;
        }
        if name.is_empty() || name == &*rename.name {
          drop(done);
          cancel();
        } else {
          done.saved = Some(name.to_owned());
          drop(done);
          (rename.save)(name.to_owned());
        }
      }
    };
    let on_key = {
      let save = save.clone();
      move |event: KeyboardEvent| {
        // One that is held comes here again, with its default prevented.
        if !event.focus_within || event.composing || event.default_prevented() {
          return;
        }
        let is_plain = !(event.ctrl || event.alt || event.meta);
        match event.key.as_str() {
          "Escape" => cancel(),
          "Enter" if is_plain => save(false),
          _ => return,
        }
        event.stop_propagation();
        event.prevent_default();
      }
    };
    let look = ctx.theme();
    let text = TextStyle {
      color: look.palette_color(Shade::Text),
      ..look.typography_style(Type::Body)
    };
    let (at_rest, focused) = match rename.refused {
      Some(_) => (Shade::Attention, Shade::Attention),
      None => (Shade::Edge, Shade::Focus),
    };
    let mut field = TextInput::new(self.text.clone())
      .single_line()
      .controller(self.field.clone())
      .select_on_focus(true)
      .text_style(text)
      .cursor(CursorIcon::Text)
      .width(ALL)
      .height(height::PANE_BUTTON)
      .padding_horizontal(Space::Xs)
      .rounded(Radius::Md)
      .background(Shade::Frame)
      .border(edge(at_rest))
      .focus_visible(move |style| style.outline(edge_in_focus(focused)))
      .tab_index(0)
      .describe("a11y_role", "textbox")
      .describe("a11y_name", rename.label.clone())
      .describe("a11y_invalid", if rename.refused.is_some() { "true" } else { "false" })
      .on_key_down(on_key)
      .on_blur(move || save(true))
      .id(rename.id.clone());
    if let Some(why) = &rename.refused {
      field = field.describe("a11y_description", why.clone());
    }
    let below = rename.refused.filter(|_| !rename.beside);
    Column::new()
      .width(rename.width)
      .max_width(ALL)
      .child(field)
      .with_children(below.map(|why| refusal(&self.field.element_ref(), &why)))
  }
}

pub(crate) fn framed(column: Column) -> Column {
  column
    .width(ALL)
    .padding_horizontal(Space::Lg)
    .padding_vertical(Space::Md)
    .rounded(Radius::Xl)
    .border_inside(1.0, Shade::Line)
}

/// Not disabled: lurq takes the focus from such a button, and here it stays for when it can be pressed again.
pub(crate) fn dimmed_if(is_dimmed: bool, row: Row) -> Row {
  match is_dimmed {
    true => row
      .opacity(NOT_NOW)
      .pointer_events_none()
      .describe("a11y_disabled", "true"),
    false => row,
  }
}

pub(crate) fn edge(shade: Shade) -> Border {
  Border::inside(BorderSize::Sm, shade)
}

/// Not the border itself, for its colour under the pointer would lie over that of the focus.
pub(crate) fn edge_in_focus(shade: Shade) -> Outline {
  Outline::new(BorderSize::Sm, shade).offset(-1.0)
}

pub(crate) fn refusal(field: &ElementRef, why: &str) -> Popup {
  let says = Column::new()
    .padding_horizontal(Space::Md)
    .padding_vertical(Space::Sm)
    .rounded(Radius::Lg)
    .background(Shade::Raised)
    .border(edge(Shade::Edge))
    .box_shadow(ShadowStyle::Md)
    .child(Text::new(why).variant(Type::Label.wrapped()).color(Shade::Attention));
  Popup::new(field.clone(), says)
    .open_when(true)
    // By itself lurq gives a press beside the text to what lies under it.
    .hit_test(HitTestBehavior::Auto)
    .offset(0.0, Space::Xs.px())
    .match_anchor_width(true)
    .dismiss_on_escape(false)
    .dismiss_on_outside_click(false)
    .switch_on_anchor_press(false)
}
