use std::iter;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::BorderSize;
use lurq::components::{Column, MarkdownCode, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{CodeBlock, CodeBlockPart, CodeBlockView, Length};

use super::written::Code;
use crate::copy::copy;
use crate::theme::{Radius, Shade, Space, Type, height};

const ALL: Dimension = Dimension::Pct(100.0);

const BUTTON_EDGE_TO_SYMBOL: f32 = (height::PANE_BUTTON - 14.0) / 2.0;

/// Not more, for a text is laid out again as a whole when something is added to it.
const LINES: usize = 128;
const BYTES: usize = 8192;

pub(crate) fn boxed(heading: &str, copy: Option<Element>, body: Vec<Element>) -> Column {
  let heading = Row::new()
    .width(ALL)
    .height(height::PANE_BUTTON)
    .padding_left(Space::Md)
    .padding_right(Space::Md.px() - BUTTON_EDGE_TO_SYMBOL)
    .align_items(Alignment::Center)
    .justify(Justify::SpaceBetween)
    .child(Element::component::<HeadingText>(Heading { text: heading.into() }))
    .with_children(copy);
  let body = Column::new()
    .width(ALL)
    .padding_left(Space::Md)
    .padding_right(Space::Md)
    .align_items(Alignment::Start)
    .with_children(body);
  Column::new()
    .width(ALL)
    .padding_top(Space::Xs)
    .padding_bottom(Space::Sm)
    .rounded(Radius::Lg)
    .background(Shade::Frame)
    .border_inside(BorderSize::Sm, Shade::Line)
    .child(heading)
    .child(body)
}

/// In several texts, so that a long one that grows is laid out again only at its end. A selection goes over all of them.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = Element> {
  pieces(text).enumerate().map(|(number, piece)| {
    let text = Arc::from(piece);
    Element::component_keyed::<LinesText>(format!("lines-{number}"), Lines { text })
  })
}

fn pieces(text: &str) -> impl Iterator<Item = &str> {
  let mut rest = Some(text);
  iter::from_fn(move || {
    let text = rest?;
    let mut end = 0;
    for line in text.split_inclusive('\n').take(LINES) {
      if end > 0 && end + line.len() > BYTES {
        break;
      }
      end += line.len();
    }
    let piece = &text[..end];
    // The end of the line between two of them is what parts them.
    let part = piece.strip_suffix('\n');
    rest = part.map(|_| &text[end..]);
    Some(part.unwrap_or(piece))
  })
}

#[derive(Clone, PartialEq)]
struct Lines {
  text: Arc<str>,
}

struct LinesText;

impl Component for LinesText {
  type Props = Lines;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Text::new(&ctx.props::<Lines>().text)
      .variant(Type::Code.wrapped())
      .color(Shade::Text)
      .selectable(true)
  }
}

#[derive(Clone, PartialEq)]
struct Heading {
  text: Arc<str>,
}

struct HeadingText;

/// A component of its own, for lurq makes all other texts of a document such that they are selected with it.
impl Component for HeadingText {
  type Props = Heading;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Text::new(&ctx.props::<Heading>().text)
      .variant(Type::Caption)
      .color(Shade::Soft)
  }
}

const OF_A_REPLY: &str = "of-a-reply";

/// lurq tells of a block of code nothing but its text. Of two with the same text each says the languages of both, and has
/// the name of the first.
pub(crate) fn numbered(
  reply: Arc<str>,
  codes_before: usize,
  codes: Arc<[Code]>,
) -> impl Fn(CodeBlock, &MarkdownCode<'_>) -> CodeBlock {
  move |block, shown| {
    let block = block.style(OF_A_REPLY, |style| style.width(Length::Fill));
    let Some(number) = codes.iter().position(|code| code.text == shown.code) else {
      return block;
    };
    let mut languages: Vec<&str> = Vec::new();
    for code in codes.iter().filter(|code| code.text == shown.code) {
      if !code.language.is_empty() && !languages.contains(&&*code.language) {
        languages.push(&code.language);
      }
    }
    let block = block.id(format!("{reply}-code-{}", codes_before + number));
    match languages.is_empty() {
      true => block,
      false => block.title(&languages.join(", ")),
    }
  }
}

pub(crate) fn drawn(view: CodeBlockView) -> Element {
  if !view.recipe.has(OF_A_REPLY) {
    return view.render();
  }
  let id = view.recipe.part_id(CodeBlockPart::Copy).unwrap_or_default();
  let copy = copy(&id, view.whole_code.clone());
  let body = lines(&view.whole_code).collect();
  boxed(view.title.as_deref().unwrap_or("Code"), Some(copy), body).into()
}
