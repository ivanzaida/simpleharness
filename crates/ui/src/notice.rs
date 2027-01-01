use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ShrinkLimit};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonSize, ButtonVariant};
use simpleharness_link::visible::written_out;

use crate::controls::icon_button;
use crate::i18n::Words;
use crate::pane::joined;
use crate::signals::set;
use crate::step::{can_hold_a_card, cut, whole_if_one_is_cut};
use crate::theme::{Radius, Shade, Space, Type, height, icon};

const ALL: Dimension = Dimension::Pct(100.0);
const RING: f32 = 14.0;
const LEAST: f32 = 96.0;
/// A button can name an account, whose name is as long as a person likes, and the reason still has to be read.
const READABLE: f32 = 240.0;
const LEAST_OF_A_HELP: f32 = 120.0;
const READABLE_IN_A_LINE: f32 = 160.0;
const LEAST_IN_A_LINE: f32 = 48.0;
/// In letters. For more of them `READABLE` has no room.
const LONGEST_PIECE: usize = 30;

/// Of the buttons it decides only how they look.
pub fn failed(ctx: &mut Ctx, why: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  with_helps(ctx, "alert", says(why, Shade::Attention), helps)
}

/// Nothing has failed: a person may do something about it.
pub fn stands(ctx: &mut Ctx, how: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  with_helps(ctx, "status", says(how, Shade::Text), helps)
}

fn with_helps(ctx: &mut Ctx, role: &'static str, says: Column, helps: impl IntoIterator<Item = Button>) -> Element {
  let helps = helps
    .into_iter()
    .map(|help| help.variant(ButtonVariant::Secondary).size(ButtonSize::Sm))
    .map(|help| {
      Row::new()
        .flex_shrink(1.0)
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_HELP))
        .child(help.mount(ctx))
    });
  let helps = Row::new()
    .flex_shrink(1.0)
    .shrink_limit(ShrinkLimit::ContentOr(READABLE))
    .shrink_then(2, ShrinkLimit::Content)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .with_children(helps);
  let says = says
    .shrink_order(1)
    .shrink_limit(ShrinkLimit::ContentOr(READABLE))
    .shrink_then(3, ShrinkLimit::MinSize);
  card(role).child(says).child(helps).into()
}

pub fn working(what: &str) -> Element {
  let ring = icon("loader-circle").size(IconSize::Sm).color(Shade::Text).spin(true);
  let ring = Row::new()
    .size(RING, height::ROW)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .child(ring);
  card("status").child(ring).child(says(what, Shade::Text)).into()
}

pub fn stopped(ctx: &mut Ctx, id: &str, what: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  let helps = helps.into_iter().map(|help| help.variant(ButtonVariant::Ghost));
  in_one_line(ctx, id, what, Shade::Soft, "status", helps)
}

pub fn broke_off(ctx: &mut Ctx, id: &str, why: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  let helps = helps.into_iter().map(|help| help.variant(ButtonVariant::Secondary));
  in_one_line(ctx, id, why, Shade::Attention, "alert", helps)
}

fn in_one_line(
  ctx: &mut Ctx,
  id: &str,
  says: &str,
  shade: Shade,
  role: &'static str,
  helps: impl Iterator<Item = Button>,
) -> Element {
  let helps: Vec<_> = helps
    .map(|help| help.size(ButtonSize::Sm).tooltip_when_cut(true))
    .map(|help| {
      Row::new()
        .flex_shrink(1.0)
        .shrink_order(1)
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_HELP))
        .shrink_then(3, ShrinkLimit::ContentOr(LEAST_IN_A_LINE))
        .child(help.mount(ctx))
    })
    .collect();
  let why = Why {
    id: format!("{id}-why").into(),
    says: written_out(says).into(),
    shade,
  };
  let why = Row::new()
    .flex_shrink(1.0)
    .min_width(LEAST_IN_A_LINE)
    .shrink_limit(ShrinkLimit::ContentOr(READABLE_IN_A_LINE))
    .shrink_then(2, ShrinkLimit::MinSize)
    .child(Element::component::<WhyInOneLine>(why));
  let row = Row::new()
    .height(height::ROW)
    .max_width(ALL)
    .min_width(0.0)
    .flex_shrink(1.0)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .describe("a11y_role", role)
    .child(why)
    .with_children(helps);
  Element::from(row).id(id)
}

#[derive(Clone, PartialEq)]
struct Why {
  id: Arc<str>,
  says: Arc<str>,
  shade: Shade,
}

struct WhyInOneLine {
  text: ElementRef,
  is_cut: Signal<bool>,
}

impl Component for WhyInOneLine {
  type Props = Why;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      text: ElementRef::new(),
      is_cut: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Why { id, says, shade } = ctx.props::<Why>().clone();
    let shown = joined(&says);
    let text = Text::new(&shown).variant(Type::Label).color(shade).nowrap();
    let text = cut(text).selectable(true).ref_element(self.text.clone());
    let held = Row::new().min_width(0.0).flex_shrink(1.0).child(text);
    // Tab comes to it only where there is more to read than one sees.
    let held = can_hold_a_card(&id, &shown, held, self.is_cut.get());
    whole_if_one_is_cut(ctx, &id, &says, false, std::slice::from_ref(&self.text), held)
  }

  fn after_layout(&self) {
    set(&self.is_cut, self.text.text_cut());
  }
}

pub fn refused(ctx: &mut Ctx, id: &str, why: &str, on_close: impl Fn() + Send + Sync + 'static) -> Element {
  let close = icon_button("x", &Words::of(ctx).t("common.close"))
    .id(id)
    .on_click(move |_| on_close());
  card("alert")
    .child(says(why, Shade::Attention))
    .child(close.mount(ctx))
    .into()
}

fn card(role: &'static str) -> Row {
  Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding(Space::Sm)
    .padding_left(Space::Md)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
    .border_inside(1.0, Shade::Line)
    .describe("a11y_role", role)
}

fn says(text: &str, shade: Shade) -> Column {
  let text = written_out(text);
  let shown = match text.contains('\\') {
    true => Element::component::<WithPaths>(Said {
      text: (&*text).into(),
      shade,
    }),
    false => line(&text, shade).selectable(true).into(),
  };
  Column::new()
    .flex_full(1.0, 1.0, None)
    .min_width(LEAST)
    .padding_vertical(Space::Xs)
    .child(shown)
}

fn line(text: &str, shade: Shade) -> Text {
  Text::new(text).variant(Type::Label.wrapped()).color(shade)
}

#[derive(Clone, PartialEq)]
struct Said {
  text: Arc<str>,
  shade: Shade,
}

/// The sign that lurq puts there for an object comes from another font, which would move the letters beside it.
pub(crate) fn object_among(letters: &TextStyle) -> TextStyle {
  TextStyle {
    font_size: 1.0,
    line_height: letters.line_height * letters.font_size,
    ..letters.clone()
  }
}

/// lurq breaks a path behind the colon of its drive and behind a hyphen, but behind no folder. An object stays whole, and a
/// line may end behind it.
struct WithPaths;

impl Component for WithPaths {
  type Props = Said;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Said { text, shade } = ctx.props::<Said>().clone();
    let look = ctx.theme();
    let style = TextStyle {
      color: look.palette_color(shade),
      ..look.typography_style(Type::Label.wrapped())
    };
    let object = object_among(&style);
    let parts = parts(&text);
    let folders = parts.iter().filter(|part| part.is_whole);
    let folders = folders.map(|part| line(part.text, shade).nowrap().copy_text(part.text));
    let spans = parts.iter().map(|part| match part.is_whole {
      true => RichTextSpan::object(object.clone()),
      false => RichTextSpan::new(part.text, style.clone()),
    });
    Text::rich(spans)
      .objects(folders)
      .selectable(true)
      .describe("a11y_name", text.clone())
  }
}

#[derive(Debug, PartialEq)]
struct Part<'t> {
  text: &'t str,
  is_whole: bool,
}

fn parts(text: &str) -> Vec<Part<'_>> {
  let mut parts = Vec::new();
  let part = |text, is_whole| Part { text, is_whole };
  let mut plain = 0;
  let mut begins = 0;
  for word in text.split_inclusive(char::is_whitespace) {
    let pieces = folders(word.trim_end()).into_iter().flat_map(pieces);
    let mut from = begins;
    for piece in pieces {
      parts.extend([part(&text[plain..from], false), part(piece, true)]);
      from += piece.len();
      plain = from;
    }
    begins += word.len();
  }
  parts.push(part(&text[plain..], false));
  parts.retain(|part| !part.text.is_empty());
  parts
}

/// The drive goes with its first folder, and `\u{202E}`, which stands for a character that cannot be seen, is no folder.
fn folders(path: &str) -> Vec<&str> {
  if !path.contains('\\') {
    return Vec::new();
  }
  let mut folders = Vec::new();
  let mut from = 0;
  for (at, _) in path.match_indices('\\') {
    let (folder, rest) = (&path[from..=at], &path[at + 1..]);
    let has_name = folder.contains(|char| char != '\\') && !folder.ends_with(":\\");
    if has_name && !rest.starts_with("u{") {
      folders.push(folder);
      from = at + 1;
    }
  }
  if from < path.len() {
    folders.push(&path[from..]);
  }
  folders
}

fn pieces(mut folder: &str) -> Vec<&str> {
  let mut pieces = Vec::new();
  while let Some((most, _)) = folder.char_indices().nth(LONGEST_PIECE) {
    let behind_a_hyphen = folder[..most].rfind('-').map(|hyphen| hyphen + 1);
    let (piece, rest) = folder.split_at(behind_a_hyphen.unwrap_or(most));
    pieces.push(piece);
    folder = rest;
  }
  pieces.push(folder);
  pieces
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn notice_keeps_each_folder_of_a_path_whole_or_in_long_pieces() {
    let long = "a".repeat(LONGEST_PIECE);
    let begins = format!(r"E:\{}", &long[3..]);
    for (text, whole) in [
      (
        r"It is gone: E:\code\ferry-times\web. Put it back.",
        &[r"E:\code\", r"ferry-times\", "web."][..],
      ),
      (r"\\harbour\plans\2027 is gone", &[r"\\harbour\", r"plans\", "2027"]),
      (r"E:\my code\a", &[r"E:\my", r"code\", "a"]),
      (r"E:\ is gone", &[r"E:\"]),
      (r"E:\a\rm\u{202E}x\b", &[r"E:\a\", r"rm\u{202E}x\", "b"]),
      ("https://example.com/a-b, and/or", &[]),
      (&format!(r"E:\{long}\b"), &[&begins, r"aaa\", "b"]),
      (
        r"E:\northwind-ferries-timetables-2026\b",
        &[r"E:\northwind-ferries-", r"timetables-2026\", "b"],
      ),
      (
        &format!(r"\\harbour\{}", "\u{e9}".repeat(LONGEST_PIECE + 1)),
        &[r"\\harbour\", &"\u{e9}".repeat(LONGEST_PIECE), "\u{e9}"],
      ),
    ] {
      let parts = parts(text);
      let shown: String = parts.iter().map(|part| part.text).collect();
      assert_eq!(shown, text);
      let found: Vec<_> = parts
        .iter()
        .filter(|part| part.is_whole)
        .map(|part| part.text)
        .collect();
      assert_eq!(found, whole, "{text}");
    }
  }
}
