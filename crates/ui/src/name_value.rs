use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Row, Stack, Text};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonPart, ButtonSize, Input, InputPart, PartStyle, Recipe, Styled};
use simpleharness_link::visible::written_out;

use crate::controls::{
  CODE, edge, field, focus, icon_button, icon_button_in_list, input, plain, quiet, secret, symbol,
};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::motion::{come_and_go, turned, unfolds};
use crate::presses::Presses;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::in_one_line;

const ALL: Dimension = Dimension::Pct(100.0);
const NAME: f32 = 236.0;
const LEAST_NAME: f32 = 96.0;
const LEAST_VALUE: f32 = 160.0;
const LOCK: f32 = 14.0;
const RING: f32 = 2.0;
const BESIDE_THE_RING: f32 = 2.0;
/// `controls::secret` draws a lock of its own there, which this button covers.
const LOCK_FROM_THE_EDGE: f32 = Space::Md.px() - (height::PANE_BUTTON - LOCK) / 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
  Header,
  Variable,
}

impl Pair {
  fn title(self) -> &'static str {
    match self {
      Self::Header => "name_value.header.title",
      Self::Variable => "name_value.variable.title",
    }
  }

  fn name(self) -> &'static str {
    match self {
      Self::Header => "name_value.header.name",
      Self::Variable => "name_value.variable.name",
    }
  }

  fn value(self) -> &'static str {
    match self {
      Self::Header => "name_value.header.value",
      Self::Variable => "name_value.variable.value",
    }
  }

  fn remove(self) -> &'static str {
    match self {
      Self::Header => "name_value.header.remove",
      Self::Variable => "name_value.variable.remove",
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
  Open,
  Locked,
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
  pub times_led_to_value: usize,
  pub removes: ElementRef,
  /// Made once, in `create`: a new one in each `render` would render the fields each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for NameAndValue {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.pair, self.value) == (&other.id, other.pair, other.value)
      && (self.name.id(), self.typed.id()) == (other.name.id(), other.typed.id())
      && (&self.wrong_name, &self.wrong_value) == (&other.wrong_name, &other.wrong_value)
      && (self.is_busy, self.takes_focus) == (other.is_busy, other.takes_focus)
      && self.times_led_to_value == other.times_led_to_value
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<NameAndValue> for Element {
  fn from(pair: NameAndValue) -> Self {
    Element::component_keyed::<Fields>(pair.id.clone(), pair)
  }
}

pub struct Pairs {
  pub id: Arc<str>,
  pub label: Arc<str>,
  pub add: Arc<str>,
  pub note: Arc<str>,
  /// Each with its key.
  pub pairs: Vec<(Arc<str>, Element)>,
  pub is_busy: bool,
  pub adds: ElementRef,
  pub on_add: Arc<dyn Fn() + Send + Sync>,
}

impl From<Pairs> for Element {
  fn from(pairs: Pairs) -> Self {
    let on_add = pairs.on_add;
    let add = plain(&pairs.add)
      .icon("plus")
      .size(ButtonSize::Sm)
      .id(format!("add-{}", pairs.id))
      .ref_element(pairs.adds);
    let add = held(add, pairs.is_busy).on_click(move |_| on_add());
    let heading = Row::new()
      .spacing(Space::Sm)
      .height(height::ROW)
      .align_items(Alignment::Center)
      .child(Text::new(&pairs.label).variant(Type::Name).flex(1.0))
      .child(add);
    let note = Text::new(&pairs.note)
      .variant(Type::Caption.wrapped())
      .color(Shade::Soft);
    Column::new()
      .id(&*pairs.id)
      .width(ALL)
      .describe("a11y_role", "group")
      .describe("a11y_name", pairs.label)
      .child(
        come_and_go("pairs")
          .gap(Space::Sm)
          .row("heading", heading)
          .rows(pairs.pairs)
          .row("note", note),
      )
      .into()
  }
}

pub fn more(
  id: &str,
  label: &str,
  behind: &str,
  is_open: bool,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  let shown = Behind {
    id: id.into(),
    label: label.into(),
    behind: (!is_open).then(|| behind.into()),
    on_click: Arc::new(on_click),
  };
  Element::component_keyed::<More>(id, shown)
}

#[derive(Clone)]
struct Behind {
  id: Arc<str>,
  label: Arc<str>,
  /// `None` once it is open.
  behind: Option<Arc<str>>,
  on_click: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Behind {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.behind) == (&other.id, &other.label, &other.behind)
      && Arc::ptr_eq(&self.on_click, &other.on_click)
  }
}

struct More {
  button: ElementRef,
}

impl Component for More {
  type Props = Behind;

  fn create(_: &mut Ctx) -> Self {
    Self {
      button: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Behind>().clone();
    let is_open = shown.behind.is_none();
    let behind = shown.behind.map(|behind| {
      Text::new(&format!("· {behind}"))
        .variant(Type::Label)
        .color(Shade::Soft)
        .nowrap()
    });
    let says = Row::new()
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .child(Text::new(&shown.label).variant(Type::Label).nowrap())
      .with_children(behind);
    let mut inside = Row::new()
      .height(height::ROW - 2.0 * (RING + BESIDE_THE_RING))
      .padding_right(Space::Xs)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .rounded(Radius::Md)
      .child(turned(symbol("chevron-right"), is_open, true))
      .child(says);
    if self.button.focus_visible() {
      // Before the arrow it goes over the edge of the fields, above and below it stays in the button.
      inside = inside.outline(focus().offset(BESIDE_THE_RING));
    }
    let on_click = shown.on_click;
    let button = components::Button::empty()
      .ref_element(self.button.clone())
      .describe("a11y_role", "button")
      .describe("a11y_name", shown.label)
      .describe("a11y_expanded", if is_open { "true" } else { "false" })
      .tab_index(0)
      .cursor(CursorIcon::Pointer)
      .width(ALL)
      .height(height::ROW)
      .align_items(Alignment::Center)
      .on_click(move |_| on_click())
      .child(inside);
    Element::from(button).id(shown.id)
  }
}

pub fn line(label: &str, text: &Signal<String>, is_busy: bool) -> Input {
  let line = input(label, text).read_only(is_busy);
  match is_busy {
    true => line.style(InputPart::Control, |part| typed_into(part, false)),
    false => line,
  }
}

struct Fields {
  name: ElementRef,
}

impl Component for Fields {
  type Props = NameAndValue;

  fn create(ctx: &mut Ctx) -> Self {
    let name = ElementRef::new();
    if ctx.props::<NameAndValue>().takes_focus {
      ctx.focus(&name);
    }
    Self { name }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let pair = ctx.props::<NameAndValue>().clone();
    let words = Words::of(ctx);
    let name = named(&words, &pair).ref_element(self.name.clone());
    let value = Row::new()
      .flex_full(1.0, 0.0, Some(LEAST_VALUE))
      .child(Element::component::<ValueField>(Shown::of_pair(&words, &pair)));
    let fields = Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(name)
      .child(value)
      .child(Element::component::<Cross>(pair.clone()));
    let wrong = |id: &str, why: &Option<String>| {
      let says = why.as_ref().map(|why| {
        let says = Text::new(&written_out(why)).variant(Type::Caption.wrapped());
        says.color(Shade::Attention).into()
      });
      unfolds(id, says).above(Space::Sm.px())
    };
    Column::new()
      .id(&*pair.id)
      .width(ALL)
      .describe("a11y_role", "group")
      .describe("a11y_name", words.t(pair.pair.title()))
      .child(fields)
      .child(wrong("wrong-name", &pair.wrong_name))
      .child(wrong("wrong-value", &pair.wrong_value))
  }
}

struct Cross;

impl Component for Cross {
  type Props = NameAndValue;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let pair = ctx.props::<NameAndValue>().clone();
    let words = Words::of(ctx);
    let (on_press, id) = (pair.on_press.clone(), format!("remove-{}", pair.id));
    let removes = Keys::of(ctx).presses().once(&id, move || on_press(Press::Remove));
    let label = words.t(pair.pair.remove());
    let name = pair.name.get();
    let whose = match name.trim() {
      "" => label.clone(),
      name => words.t_args("common.of.remove", [("name", in_one_line(name))]),
    };
    held(icon_button_in_list("x", &label).id(id), pair.is_busy)
      .describe("a11y_name", whose)
      .ref_element(pair.removes.clone())
      .style(ButtonPart::Icon, |part| part.square(IconSize::Sm))
      .on_click(removes)
      .mount(ctx)
  }
}

/// What is pressed has an id that ends with this one, `replace-client-secret` for `client-secret`.
#[derive(Clone)]
pub struct Secret {
  pub id: Arc<str>,
  pub label: Arc<str>,
  pub typed: Signal<String>,
  pub is_saved: bool,
  pub wrong: Option<String>,
  pub is_busy: bool,
  /// Only `Press::Replace` comes. Made once, in `create`: a new one in each `render` would render the field each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl From<Secret> for Element {
  fn from(secret: Secret) -> Self {
    let value = Element::component_keyed::<ValueField>(secret.id.clone(), Shown::of_secret(&secret));
    let field = field(&secret.label, value).id(&*secret.id);
    match &secret.wrong {
      Some(why) => field.error(&written_out(why)).into(),
      None => field.into(),
    }
  }
}

#[derive(Clone)]
struct Shown {
  id: Arc<str>,
  label: Arc<str>,
  hint: Arc<str>,
  typed: Signal<String>,
  value: Value,
  has_lock: bool,
  is_wrong: bool,
  is_busy: bool,
  leads: usize,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.hint) == (&other.id, &other.label, &other.hint)
      && (self.typed.id(), self.value, self.has_lock) == (other.typed.id(), other.value, other.has_lock)
      && (self.is_wrong, self.is_busy, self.leads) == (other.is_wrong, other.is_busy, other.leads)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl Shown {
  fn of_pair(words: &Words, pair: &NameAndValue) -> Self {
    Self {
      id: pair.id.clone(),
      label: words.t(pair.pair.value()),
      hint: words.t("name_value.value"),
      typed: pair.typed.clone(),
      value: pair.value,
      has_lock: true,
      is_wrong: pair.wrong_value.is_some(),
      is_busy: pair.is_busy,
      leads: pair.times_led_to_value,
      on_press: pair.on_press.clone(),
    }
  }

  fn of_secret(secret: &Secret) -> Self {
    Self {
      id: secret.id.clone(),
      label: secret.label.clone(),
      hint: Arc::default(),
      typed: secret.typed.clone(),
      value: if secret.is_saved { Value::Saved } else { Value::Locked },
      has_lock: false,
      is_wrong: secret.wrong.is_some(),
      is_busy: secret.is_busy,
      leads: 0,
      on_press: secret.on_press.clone(),
    }
  }
}

struct ValueField {
  field: ElementRef,
  replace: ElementRef,
  was_replaced: Ref<bool>,
  led: Ref<usize>,
}

impl Component for ValueField {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      field: ElementRef::new(),
      replace: ElementRef::new(),
      was_replaced: Ref::new(false),
      // A form that comes back to its pairs makes them anew, and has led to the value before.
      led: Ref::new(ctx.props::<Shown>().leads),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let leads = shown.leads > self.led.get();
    self.led.set(shown.leads);
    if shown.value == Value::Saved {
      if leads {
        ctx.focus(&self.replace);
      }
      return self.saved(&Words::of(ctx), &shown, Keys::of(ctx).presses());
    }
    if self.was_replaced.get() || leads {
      self.was_replaced.set(false);
      ctx.focus(&self.field);
    }
    self.typed(ctx, &shown)
  }
}

impl ValueField {
  fn typed(&self, ctx: &mut Ctx, shown: &Shown) -> Element {
    let is_wrong = shown.is_wrong;
    let id = format!("value-{}", shown.id);
    // Each with a key of its own, for a field that stays remembers what was typed into it and gives it back with Ctrl+Z.
    let field = if shown.value == Value::Open {
      let field = input(&shown.label, &shown.typed)
        .state(CODE, true)
        .placeholder(&shown.hint)
        .invalid(is_wrong)
        .read_only(shown.is_busy)
        .style(InputPart::Control, |part| {
          typed_into(part, is_wrong).padding_end(Space::Md.px() + LOCK + Space::Sm.px())
        })
        .id(id);
      Row::new().key("open").child(field)
    } else {
      let field = secret(&shown.label, &shown.typed)
        .placeholder(&shown.hint)
        .invalid(is_wrong)
        .read_only(shown.is_busy)
        .input_rules(&Recipe::new().base(InputPart::Control, |part| typed_into(part, is_wrong)))
        .id(id);
      Row::new().key("locked").child(field)
    };
    let lock = shown.has_lock.then(|| {
      Row::new()
        .padding_right(LOCK_FROM_THE_EDGE)
        .child(lock(&Words::of(ctx), shown, Keys::of(ctx).presses()).mount(ctx))
    });
    Stack::new()
      .ref_element(self.field.clone())
      .width(ALL)
      .stack_align(StackAlignment::CenterEnd)
      .child(field.width(ALL))
      .with_children(lock)
      .into()
  }

  fn saved(&self, words: &Words, shown: &Shown, presses: &Presses) -> Element {
    let saved = words.t("name_value.saved");
    let shade = if shown.is_wrong { Shade::Attention } else { Shade::Edge };
    let says = Row::new()
      .id(format!("saved-{}", shown.id))
      .flex(1.0)
      .min_width(0.0)
      .height(height::FIELD)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Md)
      .rounded(Radius::Lg)
      .background(Shade::Frame)
      .border(edge(shade))
      .describe("a11y_name", shown.label.clone())
      .describe("a11y_description", saved.clone())
      .describe("a11y_invalid", if shown.is_wrong { "true" } else { "false" })
      .child(Text::new(&saved).variant(Type::Code).color(Shade::Soft).nowrap());
    let replace = {
      let (was_replaced, on_press) = (self.was_replaced.clone(), shown.on_press.clone());
      let id = format!("replace-{}", shown.id);
      let button = quiet(&words.t("name_value.replace")).size(ButtonSize::Sm).id(&*id);
      held(button, shown.is_busy).on_click(presses.once(&id, move || {
        was_replaced.set(true);
        on_press(Press::Replace);
      }))
    };
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(says)
      .child(Row::new().ref_element(self.replace.clone()).child(replace))
      .into()
  }
}

fn named(words: &Words, pair: &NameAndValue) -> Row {
  let is_wrong = pair.wrong_name.is_some();
  let field = input(&words.t(pair.pair.name()), &pair.name)
    .state(CODE, true)
    .placeholder(&words.t("common.name"))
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

fn lock(words: &Words, shown: &Shown, presses: &Presses) -> Button {
  let (symbol, label, press) = match shown.value {
    Value::Open => ("lock-open", "name_value.lock", Press::Lock),
    _ => ("lock", "name_value.unlock", Press::Unlock),
  };
  let (typed, on_press) = (shown.typed.clone(), shown.on_press.clone());
  let button = icon_button(symbol, &words.t(label)).id(format!("lock-{}", shown.id));
  // One after the other they would empty the field that was to be locked.
  let control = format!("{press:?}-{}", shown.id);
  held(button, shown.is_busy)
    .style(ButtonPart::Root, |part| {
      part.square(height::PANE_BUTTON).background(Shade::Frame)
    })
    .style(ButtonPart::Icon, |part| part.square(IconSize::Sm))
    .on_click(presses.once(&control, move || {
      if press == Press::Unlock {
        typed.set(String::new());
      }
      on_press(press);
    }))
}
