use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::ButtonSize;
use simpleharness_link::visible::written_out;

use crate::chat::link_or_name;
use crate::controls::{edge, main, plain, quiet, scroll};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::output;
use crate::rows::cut;
use crate::theme::{Radius, Shade, Space, Type, icon};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 525.0;
/// With less room beside them the buttons go below the words.
const LEAST: f32 = 240.0;

fn text(id: &str, label: &str, says: &str) -> Element {
  let lines: Vec<_> = says.trim_end().lines().map(written_out).collect();
  let text = Text::new(&lines.join("\n"))
    .variant(Type::Label.wrapped())
    .color(Shade::Text)
    .selectable(true);
  scroll(text).id(id).label(label).max_height(output::HIGH).into()
}

fn frame() -> Column {
  Column::new()
    .width(ALL)
    .max_width(WIDEST)
    .padding_horizontal(Space::Md)
    .padding_vertical(Space::Sm)
    .rounded(Radius::Xl)
    .border(edge(Shade::Line))
}

/// Of the step that has written it, below which it stands.
pub fn message(id: &str, label: &str, says: &str) -> Element {
  frame().child(text(id, label, says)).into()
}

pub(crate) struct Received<'a> {
  pub id: &'a str,
  pub symbol: &'static str,
  pub from: &'a str,
  pub says: &'a str,
  pub on_open: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Received<'_> {
  pub fn drawn(self, ctx: &mut Ctx) -> Element {
    let (words, from) = (Words::of(ctx), &*written_out(self.from));
    let label = words.t_args("mail.from", [("who", from)]);
    let says = words.t_parts("mail.from").into_iter().map(|part| match &part {
      Part::Text(text) => Text::new(text.trim())
        .variant(Type::Label)
        .color(Shade::Soft)
        .nowrap()
        .into(),
      Part::Place(_) => link_or_name(ctx, self.id, from, self.on_open.clone()),
    });
    let says: Vec<Element> = says.collect();
    let heading = Row::new()
      .max_width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(icon(self.symbol).size(IconSize::Sm).color(Shade::Soft))
      .with_children(says);
    let message = frame()
      .spacing(Space::Xs)
      .describe("a11y_role", "group")
      .describe("a11y_name", &*label)
      .child(heading)
      .child(text(&format!("{}-text", self.id), &label, self.says));
    Element::from(message).id(format!("{}-message", self.id))
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asks {
  /// The two chats have written ten messages without the person.
  GoesOn { with: Arc<str> },
  NewChat {
    name: Arc<str>,
    brief: Arc<str>,
    /// What it works with, each a note of its own.
    with: Vec<Arc<str>>,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Yes,
  NotNow,
}

#[derive(Clone)]
pub struct AsksYou {
  pub id: Arc<str>,
  pub asks: Asks,
  pub can_be_answered: bool,
  pub answering: Option<Press>,
  pub refused: Option<Arc<str>>,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for AsksYou {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.asks, &self.refused) == (&other.id, &other.asks, &other.refused)
      && (self.can_be_answered, self.answering) == (other.can_be_answered, other.answering)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AsksYou> for Element {
  fn from(card: AsksYou) -> Self {
    Element::component_keyed::<Card>(card.id.clone(), card)
  }
}

struct Card;

impl Component for Card {
  type Props = AsksYou;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let card = ctx.props::<AsksYou>().clone();
    let words = Words::of(ctx);
    let label = |says: &str| {
      Text::new(&written_out(says))
        .variant(Type::Label.wrapped())
        .color(Shade::Text)
    };
    let (says, no, yes) = match &card.asks {
      Asks::GoesOn { with } => {
        let says = words.t_args("mail.goes_on", [("chat", written_out(with))]);
        let says = Column::new().child(label(&says));
        let yes = quiet(&words.t("mail.go_on"));
        (says, quiet(&words.t("mail.not_now")), yes)
      }
      Asks::NewChat { name, brief, with } => {
        let with: Vec<_> = with.iter().map(|note| written_out(note)).collect();
        let says = Column::new()
          .spacing(Space::Xs)
          .child(label(name))
          .child(text(&format!("{}-brief", card.id), name, brief))
          .child(cut(&with.join(" · "), Type::Label).color(Shade::Soft));
        (says, plain(&words.t("mail.not_now")), main(&words.t("mail.start_chat")))
      }
    };
    let presses = Keys::of(ctx).presses().clone();
    let buttons = [(no, "no", Press::NotNow), (yes, "yes", Press::Yes)].map(|(button, name, press)| {
      let (id, on_press) = (format!("{}-{name}", card.id), card.on_press.clone());
      button
        .size(ButtonSize::Sm)
        .loading(card.answering == Some(press))
        .disabled(!card.can_be_answered || card.answering.is_some_and(|own| own != press))
        .on_click(presses.once(&id, move || on_press(press)))
        .id(id)
        .mount(ctx)
    });
    let buttons = Row::new()
      .flex_shrink(0.0)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(buttons);
    let says = Column::new()
      .flex(1.0)
      .min_width(LEAST)
      .child(says.width(ALL).max_width(WIDEST).padding_vertical(Space::Xs));
    let asks = Row::new()
      .width(ALL)
      .wrap()
      .justify(Justify::End)
      .spacing(Space::Lg)
      .align_items(Alignment::Start)
      .child(says)
      .child(buttons);
    let refused = card.refused.as_deref().map(|why| {
      Column::new()
        .padding_vertical(Space::Xs)
        .describe("a11y_role", "alert")
        .child(
          Text::new(&written_out(why))
            .variant(Type::Label.wrapped())
            .color(Shade::Attention),
        )
    });
    let whole = Column::new()
      .width(ALL)
      .padding(Space::Sm)
      .padding_left(Space::Md)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border(edge(Shade::Line))
      .describe("a11y_role", "group")
      .child(asks)
      .with_children(refused);
    Element::from(whole).id(card.id)
  }
}
