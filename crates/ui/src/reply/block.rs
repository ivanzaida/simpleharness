use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, MarkdownCode, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::{CodeBlock, CodeBlockPart, CodeBlockView, Length};

use super::lock;
use super::written::Code;
use crate::code::{ALL, Built, Coloured, Colours, Language, Run, Stands, painted, pieces, without_written_out};
use crate::copy::copy;
use crate::rows::cut;
use crate::theme::{Shade, Space, Type, height};

pub(crate) const BUTTON_EDGE_TO_SYMBOL: f32 = (height::PANE_BUTTON - 14.0) / 2.0;

const BELOW_HEADING: Space = Space::Sm;

/// Not as high as its button, for the design has only the symbol there.
pub(crate) fn heading(says: &str, copy: Option<Element>, beside: Space) -> Row {
  Row::new()
    .width(ALL)
    .height(Space::Sm.px() + Type::Caption.line() + Space::Xs.px() + BELOW_HEADING.px())
    .overflow_visible()
    .spacing(Space::Sm)
    .padding_top(Space::Xs)
    .padding_bottom(BELOW_HEADING)
    .padding_left(beside)
    .padding_right(beside.px() - BUTTON_EDGE_TO_SYMBOL)
    .align_items(Alignment::Center)
    .justify(Justify::SpaceBetween)
    .child(cut(says, Type::Caption).color(Shade::Soft))
    .with_children(copy)
}

pub(crate) fn boxed(says: &str, copy: Option<Element>, body: Vec<Element>) -> Column {
  let body = Column::new()
    .width(ALL)
    .padding_left(Space::Md)
    .padding_right(Space::Md)
    .align_items(Alignment::Start)
    .with_children(body);
  Stands::InChat
    .frame()
    .padding_bottom(Space::Sm)
    .child(heading(says, copy, Space::Md))
    .child(body)
}

/// In several texts, so that a long one that grows is laid out again only at its end. A selection goes over all of them.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = Element> {
  lines_in(text, None)
}

fn lines_in(text: &str, coloured: Option<Arc<Coloured>>) -> impl Iterator<Item = Element> {
  pieces(text).enumerate().map(move |(number, piece)| {
    let piece = &text[piece];
    let lines = Lines {
      // The end of the line between two of them is what parts them.
      text: piece.strip_suffix('\n').unwrap_or(piece).into(),
      runs: coloured
        .as_ref()
        .map(|coloured| coloured.runs(number))
        .unwrap_or_default(),
    };
    Element::component_keyed::<LinesText>(format!("lines-{number}"), lines)
  })
}

#[derive(Clone, PartialEq)]
struct Lines {
  text: Arc<str>,
  runs: Arc<[Run]>,
}

struct LinesText;

impl Component for LinesText {
  type Props = Lines;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Lines { text, runs } = ctx.props::<Lines>();
    painted(ctx, text, &without_written_out(text, runs))
  }
}

/// lurq mounts a block anew when it has 400 lines, and nothing that is in it stays then.
#[derive(Clone, Default)]
pub(super) struct KnownColours(Arc<Mutex<HashMap<Arc<str>, Colours>>>);

impl KnownColours {
  fn of(&self, block: &Arc<str>) -> Colours {
    let mut blocks = lock(&self.0);
    let new = || Colours::of(Built::Whole);
    blocks.entry(block.clone()).or_insert_with(new).clone()
  }
}

#[derive(Clone, PartialEq)]
struct Block {
  known_by: Arc<str>,
  text: Arc<str>,
  language: Option<Language>,
}

struct BlockText {
  known: KnownColours,
}

impl Component for BlockText {
  type Props = Block;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      known: ctx.use_context::<KnownColours>().unwrap_or_default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Block {
      known_by,
      text,
      language,
    } = ctx.props::<Block>();
    let (coloured, rest) = self.known.of(known_by).follow(*language, text);
    Column::new()
      .width(ALL)
      .align_items(Alignment::Start)
      .with_children(lines_in(text, coloured))
      .with_children(rest)
  }
}

const OF_A_REPLY: &str = "of-a-reply";

/// lurq tells of a block of code nothing but its text. Of two with the same text each says the languages of both, and has
/// the name of the first.
pub(crate) fn numbered(
  code: Arc<str>,
  reply: Arc<str>,
  codes_before: usize,
  codes: Arc<[Code]>,
) -> impl Fn(CodeBlock, &MarkdownCode<'_>) -> CodeBlock {
  move |block, shown| {
    let block = block.title(&code).style(OF_A_REPLY, |style| style.width(Length::Fill));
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
    let block = match languages.iter().find_map(|said| Language::named(said)) {
      // Not as its `language`: lurq would look for the colours of all of it before it draws anything.
      Some(language) => block.bar_meta(&language.name()),
      None => block,
    };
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
  let block = Block {
    known_by: id,
    text: view.whole_code.clone(),
    language: view.meta.as_deref().and_then(Language::named),
  };
  let body = vec![Element::component::<BlockText>(block)];
  boxed(view.title.as_deref().unwrap_or_default(), Some(copy), body).into()
}
