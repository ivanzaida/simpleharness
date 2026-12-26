use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, TextInput, TextInputController};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::text_style::TextStyle;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{ButtonPart, ButtonSize, Recipe};
use url::Url;

use super::menus::{OfPage, of_the_page, who_may_work};
use super::{ALL, strip};
use crate::controls::{edge_in_focus, icon_button, plain, refusal, symbol, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::menu::Handle;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words;

/// A pane has 520 where there is room for it, and 480 where there is not.
const HAS_ROOM_FOR_WORDS: f32 = 500.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Back,
  Forward,
  Reload,
  StopLoading,
  /// The keyboard has come into the field.
  IsIn,
  Go(String),
  GiveUp,
  Shares(bool),
  OpenOutside,
  CopyAddress,
  ZoomIn,
  ZoomOut,
  SignOut,
  Close,
}

#[derive(Clone)]
pub struct AddressRow {
  pub address: Arc<str>,
  pub can_go_back: bool,
  pub can_go_forward: bool,
  pub loads: bool,
  pub is_refused: bool,
  /// `None` where nobody can choose it.
  pub is_shared: Option<bool>,
  /// `None` where nobody can change it.
  pub zoom_percent: Option<u16>,
  pub can_be_closed: bool,
  /// The field takes the focus when this is another number than before, also as it comes, unless that is 0.
  pub asks_for_focus: u64,
  /// The last button is in it. It leads there from behind.
  pub end: ElementRef,
  /// Made once, in `create`: a new one in each `render` would render the row each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for AddressRow {
  fn eq(&self, other: &Self) -> bool {
    (&self.address, self.can_go_back, self.can_go_forward, self.loads)
      == (&other.address, other.can_go_back, other.can_go_forward, other.loads)
      && (self.is_refused, self.is_shared, self.zoom_percent) == (other.is_refused, other.is_shared, other.zoom_percent)
      && (self.can_be_closed, self.asks_for_focus) == (other.can_be_closed, other.asks_for_focus)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AddressRow> for Element {
  fn from(row: AddressRow) -> Self {
    Element::component_keyed::<Drawn>("browser-address-row", row)
  }
}

struct Drawn {
  row: ElementRef,
  has_room: Signal<bool>,
  who: Handle,
  more: Handle,
}

impl Component for Drawn {
  type Props = AddressRow;

  fn create(ctx: &mut Ctx) -> Self {
    let (row, has_room) = (ElementRef::new(), ctx.signal(true));
    row.observe_rect_before_paint({
      let has_room = has_room.clone();
      move |rect| set(&has_room, rect.width >= HAS_ROOM_FOR_WORDS)
    });
    Self {
      row,
      has_room,
      who: Handle::new(ctx),
      more: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<AddressRow>().clone();
    let words = Words::of(ctx);
    let presses = Keys::of(ctx).presses().clone();
    let has_page = !props.address.is_empty();
    let mut button = |sign: &'static str, id: &'static str, label: &str, press: Press, can: bool| {
      let on_press = props.on_press.clone();
      icon_button(sign, label)
        .id(id)
        .disabled(!can)
        .on_click(presses.once(id, move || on_press(press.clone())))
        .mount(ctx)
    };
    let back = button(
      "arrow-left",
      "browser-back",
      &words.t("browser.address.back"),
      Press::Back,
      props.can_go_back,
    );
    let forward = button(
      "arrow-right",
      "browser-forward",
      &words.t("browser.address.forward"),
      Press::Forward,
      props.can_go_forward,
    );
    let reload = match props.loads {
      true => button(
        "x",
        "browser-stop",
        &words.t("browser.address.stop"),
        Press::StopLoading,
        true,
      ),
      false => button(
        "rotate-cw",
        "browser-reload",
        &words.t("browser.address.reload"),
        Press::Reload,
        has_page,
      ),
    };
    let field = FieldProps {
      address: props.address.clone(),
      is_refused: props.is_refused,
      asks_for_focus: props.asks_for_focus,
      on_press: props.on_press.clone(),
    };
    let field = Row::new()
      .flex(1.0)
      .min_width(0.0)
      .child(ctx.mount_keyed::<Field>("browser-address", field));
    let who = props.is_shared.map(|is_shared| {
      let (sign, says) = match is_shared {
        true => ("users", words.t("browser.who.agents")),
        false => ("user", words.t("browser.who.you")),
      };
      let label = words.t_args("browser.address.who", [("who", &says)]);
      // Without words two gaps are left between the signs.
      let (shown, gap) = match self.has_room.get() {
        true => (&*says, Space::Xs),
        false => ("", Space::Xxs),
      };
      let button = plain(shown)
        .size(ButtonSize::Sm)
        .leading(symbol(sign).size(IconSize::Sm))
        .trailing(symbol("chevron-down").size(IconSize::Xs))
        .style(ButtonPart::Root, move |root| root.padding_x(Space::Xs).gap(gap))
        .style(ButtonPart::Label, |label| label.typography(Type::Label))
        .rules(&Recipe::new().describe("a11y_name", label.clone()))
        .tooltip(tip(&label));
      let button = self.who.on(button).id("browser-who").mount(ctx);
      let menu = who_may_work(&words, &self.who, is_shared, &props.on_press);
      Row::new().flex_shrink(0.0).child(button).child(menu)
    });
    let more = icon_button("ellipsis", &words.t("browser.address.more"));
    let more = self.more.on(more).id("browser-more").mount(ctx);
    let of = OfPage {
      has_page,
      zoom: props.zoom_percent,
      can_be_closed: props.can_be_closed,
    };
    let menu = of_the_page(&words, &self.more, &of, &props.on_press);
    strip()
      .ref_element(self.row.clone())
      .id("browser-address-row")
      .spacing(Space::Xs)
      .child(back)
      .child(forward)
      .child(reload)
      .child(field)
      .with_children(who)
      .child(Row::new().flex_shrink(0.0).ref_element(props.end.clone()).child(more))
      .child(menu)
  }
}

#[derive(Clone)]
struct FieldProps {
  address: Arc<str>,
  is_refused: bool,
  asks_for_focus: u64,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for FieldProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.address, self.is_refused, self.asks_for_focus) == (&other.address, other.is_refused, other.asks_for_focus)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

/// At rest it shows the address as one reads it, and while one is in it the whole, to be copied and changed.
struct Field {
  text: Signal<String>,
  field: TextInputController,
  now: Ref<Arc<str>>,
  asked: Ref<u64>,
  is_in: Signal<bool>,
  comes_by_press: Arc<AtomicBool>,
  focus: FocusHandle,
}

fn at_rest(whole: &str) -> String {
  Url::parse(whole).map(|page| words::address(&page)).unwrap_or_default()
}

impl Field {
  fn is_typed_in(&self, whole: &str) -> bool {
    self.is_in.get_untracked() && self.text.with_untracked(|text| text != whole)
  }
}

impl Component for Field {
  type Props = FieldProps;

  fn create(ctx: &mut Ctx) -> Self {
    let address = ctx.props::<FieldProps>().address.clone();
    Self {
      text: Signal::new(at_rest(&address)),
      field: TextInputController::new(),
      now: ctx.create_ref(address),
      asked: ctx.create_ref(0),
      is_in: ctx.signal(false),
      comes_by_press: Arc::default(),
      focus: ctx.focus_handle(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let FieldProps {
      address,
      is_refused,
      asks_for_focus,
      on_press,
    } = ctx.props::<FieldProps>().clone();
    let before = self.now.get();
    if before != address {
      // What somebody types meanwhile stays, wherever the page goes.
      if !self.is_typed_in(&before) {
        let shown = match self.is_in.get_untracked() {
          true => address.to_string(),
          false => at_rest(&address),
        };
        set(&self.text, shown);
      }
      self.now.set(address.clone());
    }
    if self.asked.get() != asks_for_focus {
      self.asked.set(asks_for_focus);
      if asks_for_focus != 0 {
        ctx.focus(&self.field.element_ref());
      }
    }
    let words = Words::of(ctx);
    let look = ctx.theme();
    let style = TextStyle {
      color: look.palette_color(Shade::Text),
      ..look.typography_style(Type::Label)
    };
    let placeholder = TextStyle {
      color: look.palette_color(Shade::Soft),
      ..style.clone()
    };
    let comes = {
      let (text, field, now) = (self.text.clone(), self.field.clone(), self.now.clone());
      let (is_in, on_press) = (self.is_in.clone(), on_press.clone());
      move || {
        on_press(Press::IsIn);
        set(&is_in, true);
        let whole = now.get();
        set(&text, whole.to_string());
        let _ = field.select(0, whole.len());
      }
    };
    let gives_up = {
      let on_press = on_press.clone();
      move || {
        if is_refused {
          on_press(Press::GiveUp);
        }
      }
    };
    let leaves = {
      let (text, now, is_in) = (self.text.clone(), self.now.clone(), self.is_in.clone());
      let gives_up = gives_up.clone();
      move || {
        set(&is_in, false);
        set(&text, at_rest(&now.get()));
        gives_up();
      }
    };
    // The press that leads into it is for all of it, as in any browser, while lurq puts the caret there, and a selection.
    let pressed = {
      let (is_in, focus, field) = (self.is_in.clone(), self.focus.clone(), self.field.clone());
      let comes = self.comes_by_press.clone();
      move |event: MouseEvent| {
        let is_first = !is_in.get_untracked();
        comes.store(is_first && event.button == MouseButton::Left, Ordering::Relaxed);
        if is_first {
          event.prevent_default();
          focus.focus(&field.element_ref());
        }
      }
    };
    let clicked = {
      let comes = self.comes_by_press.clone();
      move |event: MouseEvent| {
        if comes.swap(false, Ordering::Relaxed) {
          event.prevent_default();
        }
      }
    };
    let on_key = {
      let (text, field, now) = (self.text.clone(), self.field.clone(), self.now.clone());
      move |event: KeyboardEvent| {
        if !event.focus_within || event.composing || event.default_prevented() {
          return;
        }
        let is_plain = !(event.ctrl || event.alt || event.meta);
        match event.key.as_str() {
          // With any other Enter lurq takes the focus out of the field, and the next key would be for the window.
          "Enter" => {
            let typed = text.get_untracked();
            if is_plain && !typed.trim().is_empty() {
              on_press(Press::Go(typed.trim().to_owned()));
            }
          }
          "Escape" if text.with_untracked(|text| **text != *now.get()) => {
            let whole = now.get();
            set(&text, whole.to_string());
            let _ = field.select(0, whole.len());
            gives_up();
          }
          _ => return,
        }
        event.stop_propagation();
        event.prevent_default();
      }
    };
    let ring = if is_refused { Shade::Attention } else { Shade::Focus };
    let mut field = TextInput::new(self.text.clone())
      .single_line()
      .controller(self.field.clone())
      .select_on_focus(true)
      .text_style(style)
      .placeholder(&words.t("browser.address.address"))
      .placeholder_style(placeholder)
      .cursor(CursorIcon::Text)
      .width(ALL)
      .height(height::ROW)
      .padding_horizontal(Space::Sm)
      .rounded(Radius::Lg)
      .background(Shade::Raised)
      .focus_visible(move |style| style.outline(edge_in_focus(ring)))
      .tab_index(0)
      .describe("a11y_role", "textbox")
      .describe("a11y_name", words.t("browser.address.address"))
      .describe("a11y_invalid", if is_refused { "true" } else { "false" })
      .on_focus(comes)
      .on_blur(leaves)
      .on_mouse_down(pressed)
      .on_click(clicked)
      .on_key_down(on_key)
      .id("browser-address");
    let why = is_refused.then(|| words.t("browser.address.not_one"));
    if let Some(why) = &why {
      field = field.describe("a11y_description", why.clone());
    }
    let tip = tip(&words.t("browser.address.tip")).disabled(self.is_in.get() || is_refused);
    let field = tip.mount(ctx, field);
    Column::new()
      .width(ALL)
      .child(field)
      .with_children(why.map(|why| refusal(&self.field.element_ref(), &why)))
  }
}
