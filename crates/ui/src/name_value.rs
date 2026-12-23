use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Stack, Text};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonPart, ButtonSize, InputPart, PartStyle, Recipe};
use simpleharness_link::visible::written_out;

use crate::controls::{CODE, edge, icon_button, input, quiet, secret};
use crate::theme::{Radius, Shade, Space, Type, height};

const ALL: Dimension = Dimension::Pct(100.0);
const NAME: f32 = 236.0;
const LEAST_NAME: f32 = 96.0;
const LEAST_VALUE: f32 = 160.0;
const LOCK: f32 = 14.0;
/// `controls::secret` draws a lock of its own there, which this button covers.
const LOCK_FROM_THE_EDGE: f32 = Space::Md.px() - (height::PANE_BUTTON - LOCK) / 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
  Header,
  Variable,
}

impl Pair {
  fn says(self) -> &'static str {
    match self {
      Self::Header => "header",
      Self::Variable => "variable",
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
  Open,
  Locked,
  /// Nobody but the runner knows it, so there is nothing to show and nothing to change.
  Saved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Lock,
  /// What was typed is gone by then: whoever has locked it does not expect to see it again.
  Unlock,
  Replace,
  Remove,
}

/// What is pressed has an id that ends with this one, `lock-header-2` for `header-2`.
#[derive(Clone)]
pub struct NameAndValue {
  pub id: Arc<str>,
  pub pair: Pair,
  pub name: Signal<String>,
  pub typed: Signal<String>,
  pub value: Value,
  pub wrong_name: Option<String>,
  pub wrong_value: Option<String>,
  pub is_busy: bool,
  pub takes_focus: bool,
  /// Made once, in `create`: a new one in each `render` would render the fields each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for NameAndValue {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.pair, self.value) == (&other.id, other.pair, other.value)
      && (self.name.id(), self.typed.id()) == (other.name.id(), other.typed.id())
      && (&self.wrong_name, &self.wrong_value) == (&other.wrong_name, &other.wrong_value)
      && (self.is_busy, self.takes_focus) == (other.is_busy, other.takes_focus)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<NameAndValue> for Element {
  fn from(pair: NameAndValue) -> Self {
    Element::component_keyed::<Fields>(pair.id.clone(), pair)
  }
}

struct Fields {
  name: ElementRef,
  value: ElementRef,
  was_saved: Ref<bool>,
}

impl Component for Fields {
  type Props = NameAndValue;

  fn create(ctx: &mut Ctx) -> Self {
    let name = ElementRef::new();
    if ctx.props::<NameAndValue>().takes_focus {
      ctx.focus(&name);
    }
    Self {
      name,
      value: ElementRef::new(),
      was_saved: Ref::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let pair = ctx.props::<NameAndValue>().clone();
    self.goes_to_the_value(ctx, pair.value);
    let what = pair.pair.says();
    let remove = {
      let on_press = pair.on_press.clone();
      let button = icon_button("x", &format!("Remove this {what}")).id(format!("remove-{}", pair.id));
      held(button, pair.is_busy)
        .style(ButtonPart::Icon, |part| part.square(IconSize::Sm))
        .on_click(move |_| on_press(Press::Remove))
        .mount(ctx)
    };
    let name = named(&pair).ref_element(self.name.clone());
    let value = self.value(ctx, &pair);
    let fields = Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(name)
      .child(value)
      .child(remove);
    let wrong = [&pair.wrong_name, &pair.wrong_value];
    let wrong = wrong.into_iter().flatten().map(|why| {
      Text::new(&written_out(why))
        .variant(Type::Caption.wrapped())
        .color(Shade::Attention)
    });
    Column::new()
      .id(&*pair.id)
      .width(ALL)
      .spacing(Space::Sm)
      .describe("a11y_role", "group")
      .describe("a11y_name", what)
      .child(fields)
      .with_children(wrong)
  }
}

impl Fields {
  /// The button that is pressed to replace a value goes with it.
  fn goes_to_the_value(&self, ctx: &Ctx, value: Value) {
    let is_saved = value == Value::Saved;
    let was_saved = self.was_saved.get();
    self.was_saved.set(is_saved);
    if was_saved && !is_saved && self.value.focus_visible_within_signal().get_untracked() {
      ctx.focus_visible(&self.value);
    }
  }

  fn value(&self, ctx: &mut Ctx, pair: &NameAndValue) -> Element {
    let label = format!("Value of the {}", pair.pair.says());
    let room = Row::new()
      .flex_full(1.0, 0.0, Some(LEAST_VALUE))
      .ref_element(self.value.clone());
    let id = format!("value-{}", pair.id);
    let is_wrong = pair.wrong_value.is_some();
    // Each with a key of its own, for a field that stays remembers what was typed into it and gives it back with Ctrl+Z.
    let field = match pair.value {
      Value::Saved => {
        let on_press = pair.on_press.clone();
        let saved = saved_box(&pair.id, &label, is_wrong, pair.is_busy, move || {
          on_press(Press::Replace);
        });
        return room.child(saved).into();
      }
      Value::Locked => {
        let field = secret(&label, &pair.typed)
          .placeholder("Value")
          .invalid(is_wrong)
          .read_only(pair.is_busy)
          .input_rules(&Recipe::new().base(InputPart::Control, |part| typed_into(part, is_wrong)))
          .id(id);
        Row::new().key("locked").child(field)
      }
      Value::Open => {
        let field = input(&label, &pair.typed)
          .state(CODE, true)
          .placeholder("Value")
          .invalid(is_wrong)
          .read_only(pair.is_busy)
          .style(InputPart::Control, |part| {
            typed_into(part, is_wrong).padding_end(Space::Md.px() + LOCK + Space::Sm.px())
          })
          .id(id);
        Row::new().key("open").child(field)
      }
    };
    let lock = Row::new()
      .padding_right(LOCK_FROM_THE_EDGE)
      .child(lock(pair).mount(ctx));
    let field = Stack::new()
      .width(ALL)
      .stack_align(StackAlignment::CenterEnd)
      .child(field.width(ALL))
      .child(lock);
    room.child(field).into()
  }
}

fn named(pair: &NameAndValue) -> Row {
  let is_wrong = pair.wrong_name.is_some();
  let field = input(&format!("Name of the {}", pair.pair.says()), &pair.name)
    .state(CODE, true)
    .placeholder("Name")
    .invalid(is_wrong)
    .read_only(pair.is_busy)
    .style(InputPart::Control, |part| typed_into(part, is_wrong))
    .id(format!("name-{}", pair.id));
  Row::new()
    .width(NAME)
    .min_width(LEAST_NAME)
    .flex_shrink(1.0)
    .child(field)
}

/// While a server is tried nothing can be typed, and the drawing shows that nowhere but on the button of the dialog.
fn typed_into(part: PartStyle, is_wrong: bool) -> PartStyle {
  let shade = if is_wrong { Shade::Attention } else { Shade::Edge };
  part
    .background(Shade::Frame)
    .foreground(Shade::Text)
    .border(edge(shade))
}

fn held(button: Button, is_busy: bool) -> Button {
  button
    .disabled(is_busy)
    .style(ButtonPart::Root, |part| part.opacity(1.0))
}

fn lock(pair: &NameAndValue) -> Button {
  let (symbol, label, press) = match pair.value {
    Value::Open => ("lock-open", "Lock", Press::Lock),
    _ => ("lock", "Unlock and empty", Press::Unlock),
  };
  let (typed, on_press) = (pair.typed.clone(), pair.on_press.clone());
  let button = icon_button(symbol, label).id(format!("lock-{}", pair.id));
  held(button, pair.is_busy)
    .style(ButtonPart::Root, |part| {
      part.square(height::PANE_BUTTON).background(Shade::Frame)
    })
    .style(ButtonPart::Icon, |part| part.square(IconSize::Sm))
    .on_click(move |_| {
      if press == Press::Unlock {
        typed.set(String::new());
      }
      on_press(press);
    })
}

pub fn saved(id: &str, label: &str, is_busy: bool, on_replace: impl Fn() + Send + Sync + 'static) -> Element {
  saved_box(id, label, false, is_busy, on_replace).into()
}

fn saved_box(
  id: &str,
  label: &str,
  is_wrong: bool,
  is_busy: bool,
  on_replace: impl Fn() + Send + Sync + 'static,
) -> Row {
  let shade = if is_wrong { Shade::Attention } else { Shade::Edge };
  let says = Row::new()
    .flex(1.0)
    .min_width(0.0)
    .height(height::FIELD)
    .align_items(Alignment::Center)
    .padding_horizontal(Space::Md)
    .rounded(Radius::Lg)
    .background(Shade::Frame)
    .border(edge(shade))
    .describe("a11y_name", label)
    .describe("a11y_description", "Saved")
    .child(Text::new("Saved").variant(Type::Code).color(Shade::Soft).nowrap());
  let replace = quiet("Replace").size(ButtonSize::Sm).id(format!("replace-{id}"));
  Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(says)
    .child(held(replace, is_busy).on_click(move |_| on_replace()))
}
