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

/// From the edge of the copy button to its symbol, which stands where the text ends.
const BESIDE_SYMBOL: f32 = (height::PANE_BUTTON - 14.0) / 2.0;

/// A text of this size is laid out at once, and again when something is added to it.
const LINES: usize = 128;
const BYTES: usize = 8192;

pub(crate) fn boxed(heading: &str, copy: Option<Element>, body: Vec<Element>) -> Column {
  let heading = Row::new()
    .width(ALL)
    .height(height::PANE_BUTTON)
    .padding_left(Space::Md)
    .padding_right(Space::Md.px() - BESIDE_SYMBOL)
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

/// The mark on a block of code that `drawn` draws. All others keep the look of lurq.
const OF_A_REPLY: &str = "of-a-reply";

/// lurq tells of a block of code nothing but its text and what its fence says, which `written` leaves there if it has to.
/// Two with the same text have the same name: whoever looks for it finds the first.
pub(crate) fn numbered(reply: Arc<str>, codes: Arc<[Code]>) -> impl Fn(CodeBlock, &MarkdownCode<'_>) -> CodeBlock {
  move |block, shown| {
    let block = block.style(OF_A_REPLY, |style| style.width(Length::Fill));
    let mut same = codes.iter().filter(|code| code.text == shown.code);
    let code = match shown.language {
      Some(language) => same.find(|code| code.language == language),
      None => same.next(),
    };
    match code {
      Some(code) if code.language.is_empty() => block.id(format!("{reply}-code-{}", code.number)),
      Some(code) => block.id(format!("{reply}-code-{}", code.number)).title(&code.language),
      None => block,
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
