use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{self, Column, Row, Text, TextOverflow};
use lurq::core::{ElementRef, RectObserver, Ref, Signal};
use lurq::layout::Alignment;
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::ButtonPart;
use simpleharness_link::visible::written_out;

use crate::chat::{lines_high, link_or_name, named};
use crate::controls::{focus, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::notice::object_among;
use crate::sent::folds;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type};
use crate::woken::{Note, Untold};
use crate::words::{agent_symbol, beginning_that_fits, in_one_line};

const ALL: Dimension = Dimension::Pct(100.0);
pub const LINES: usize = 8;
const LINE_WITH_TAG: f32 = 24.0;
const TAG: f32 = 23.0;
const WIDEST_NAME: f32 = 240.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leads {
  There,
  /// It names the conversation in which it stands.
  Here,
  Nowhere,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
  pub says: Arc<str>,
  pub leads: Leads,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writer {
  /// Empty where nobody knows it.
  pub agent: Arc<str>,
  pub place: Name,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Became {
  pub says: Arc<str>,
  pub is_a_fault: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
  To,
  Writer,
  Folds,
  Tells,
}

#[derive(Clone)]
pub struct Message {
  pub id: Arc<str>,
  /// `None` where it stands among the words of whoever has written it.
  pub from: Option<Writer>,
  pub to: Name,
  pub says: Arc<str>,
  pub became: Option<Became>,
  pub untold: Option<Untold>,
  pub is_open: bool,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl PartialEq for Message {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.from, &self.to, &self.says) == (&other.id, &other.from, &other.to, &other.says)
      && (&self.became, &self.untold, self.is_open) == (&other.became, &other.untold, other.is_open)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Message> for Element {
  fn from(message: Message) -> Self {
    Element::component_keyed::<Drawn>(message.id.clone(), message)
  }
}

struct Drawn {
  text: ElementRef,
  is_long: Signal<bool>,
  is_open: Ref<bool>,
  _measuring: RectObserver,
}

impl Component for Drawn {
  type Props = Message;

  fn create(ctx: &mut Ctx) -> Self {
    let begins_open = ctx.props::<Message>().is_open;
    let (text, is_long, is_open) = (ElementRef::new(), ctx.signal(begins_open), Ref::new(begins_open));
    // How many lines a text has is known only once it is laid out.
    let measuring = text.add_rect_observer_before_paint({
      let (is_long, is_open) = (is_long.clone(), is_open.clone());
      move |shown| {
        if !is_open.get() {
          set(&is_long, shown.height > highest() + 1.0);
        }
      }
    });
    Self {
      text,
      is_long,
      is_open,
      _measuring: measuring,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let message = ctx.props::<Message>().clone();
    let words = Words::of(ctx);
    self.is_open.set(message.is_open);
    let is_long = self.is_long.get();
    let label = match &message.from {
      Some(Writer { place, .. }) => words.t_args("mail.from", [("who", in_one_line(&place.says))]),
      None => words.t_args("mail.to", [("who", in_one_line(&message.to.says))]),
    };
    let byline = message.from.as_ref().map(|from| byline(ctx, &message, from));
    let text = text(ctx, &message).flex_shrink(0.0).ref_element(self.text.clone());
    let text = match is_long && !message.is_open {
      true => Column::new().width(ALL).max_height(highest()).child(text),
      false => Column::new().width(ALL).overflow_visible().child(text),
    };
    let more = is_long.then(|| {
      let label = words.t(match message.is_open {
        true => "common.show_less",
        false => "common.show_more",
      });
      let (id, on_press) = (format!("{}-more", message.id), message.on_press.clone());
      folds(&label)
        .style(ButtonPart::Root, |part| {
          part.height(Type::Caption.wrapped_line()).padding_x(0.0)
        })
        .id(&*id)
        .on_click(Keys::of(ctx).presses().once(&id, move || on_press(Pressed::Folds)))
    });
    let became = message.became.as_ref().map(|became| {
      let shade = match became.is_a_fault {
        true => Shade::Attention,
        false => Shade::Soft,
      };
      let says = Text::new(&written_out(&became.says))
        .variant(Type::Caption.wrapped())
        .color(shade)
        .selectable(true);
      let row = Column::new().width(ALL).describe("a11y_role", "status").child(says);
      Element::from(row).id(format!("{}-became", message.id))
    });
    let written = Column::new()
      .width(ALL)
      .overflow_visible()
      .align_items(Alignment::Start)
      .child(text)
      .with_children(more)
      .with_children(became);
    let untold = message.untold.as_ref().map(|untold| {
      let on_press = message.on_press.clone();
      let note = Note::of(ctx, &message.id, untold, Arc::new(move || on_press(Pressed::Tells)));
      Column::new().width(ALL).padding_top(Space::Sm).child(note.drawn(false))
    });
    let whole = Column::new()
      .width(ALL)
      .overflow_visible()
      .describe("a11y_role", "group")
      .describe("a11y_name", label)
      .with_children(byline.map(|byline| {
        Column::new()
          .width(ALL)
          .overflow_visible()
          .padding_bottom(Space::Md)
          .child(byline)
      }))
      .child(written)
      .with_children(untold);
    Element::from(whole).id(message.id)
  }
}

/// The line that the tag stands in is higher than the others.
fn highest() -> f32 {
  LINE_WITH_TAG + lines_high(LINES as u32 - 1)
}

fn byline(ctx: &mut Ctx, message: &Message, from: &Writer) -> Element {
  let on_press = message.on_press.clone();
  let leads = from.place.leads == Leads::There;
  let on_open = leads.then(|| Arc::new(move || on_press(Pressed::Writer)) as _);
  let place = link_or_name(ctx, &message.id, &in_one_line(&from.place.says), on_open);
  let symbol = match &*from.agent {
    "" => "messages-square",
    agent => agent_symbol(agent),
  };
  named(symbol, &in_one_line(&from.agent), Some(place))
}

fn text(ctx: &mut Ctx, message: &Message) -> Text {
  let plain = TextStyle {
    color: ctx.theme().palette_color(Shade::Text),
    ..ctx.theme().typography_style(Type::Body.wrapped())
  };
  let says = written_out(message.says.trim());
  let spans = [
    // The first span gives the whole text its height of a line, and the tag needs a higher one only in its own.
    RichTextSpan::new("", plain.clone()),
    RichTextSpan::object(TextStyle {
      line_height: LINE_WITH_TAG,
      ..object_among(&plain)
    }),
    RichTextSpan::new(format!(" {says}"), plain),
  ];
  Text::rich(spans).objects([tag(ctx, message)]).selectable(true)
}

fn tag(ctx: &mut Ctx, message: &Message) -> Element {
  let whole = format!("@{}", in_one_line(&message.to.says));
  let app = ctx.app_ref();
  let short = beginning_that_fits(&whole, |short| {
    app.measure_text(short, &Type::Body.style()).width <= WIDEST_NAME
  });
  let shade = match message.to.leads {
    Leads::There | Leads::Here => Shade::Link,
    Leads::Nowhere => Shade::Text,
  };
  let says = Text::new(&short)
    .variant(Type::Body)
    .color(shade)
    .nowrap()
    .text_overflow(TextOverflow::Elipsis)
    .min_width(0.0)
    .flex_shrink(1.0);
  let id = format!("{}-to", message.id);
  let tag: Element = match message.to.leads {
    Leads::There => {
      let on_press = message.on_press.clone();
      components::Button::empty()
        .height(TAG)
        .min_width(0.0)
        .flex_shrink(1.0)
        .align_items(Alignment::Center)
        .padding_horizontal(Space::Xs)
        .rounded(Radius::Sm)
        .background(Shade::Raised2)
        // Outside of it the ring would be cut together with the text.
        .focus_visible(|style| style.outline(focus().offset(-2.0)))
        .cursor(CursorIcon::Pointer)
        .tab_index(0)
        .describe("a11y_role", "link")
        .describe("a11y_name", &*whole)
        .on_click(Keys::of(ctx).presses().once(&id, move || on_press(Pressed::To)))
        .child(says)
        .into()
    }
    Leads::Here | Leads::Nowhere => Row::new()
      .height(TAG)
      .min_width(0.0)
      .flex_shrink(1.0)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Xs)
      .rounded(Radius::Sm)
      .background(Shade::Raised2)
      .child(says)
      .into(),
  };
  let tag = tag.id(id);
  let tag = match short == whole {
    true => tag,
    false => tip(&whole).mount(ctx, tag),
  };
  Row::new().max_width(ALL).copy_text(&whole).child(tag).into()
}
