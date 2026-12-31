use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollHorizontal, ScrollVertical, Text, TextOverflow};
use lurq::layout::Alignment;
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_link::phone::{Changed, Kind};
use simpleharness_ui::code::ColouredLines;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::ALL;
use super::buttons::round_plain;
use crate::look::{BUBBLE, Size, TOUCH, line, wrapped};

const BESIDE: f32 = 14.0;

pub fn code_card(ctx: &Ctx, id: &str, language: &str, code: &str) -> Element {
  let theme = ctx.theme();
  let style = theme.typography_style(Size::Code.wrapped());
  let rows = ColouredLines::of(code, language).0.into_iter().map(|parts| {
    if parts.is_empty() {
      return wrapped(" ", Size::Code, Shade::Text);
    }
    let spans = parts.into_iter().map(|(text, shade)| {
      let color = theme.palette_color(shade);
      RichTextSpan::new(text, TextStyle { color, ..style.clone() })
    });
    Text::rich(spans).nowrap()
  });
  let rows = Column::new()
    .padding_horizontal(BESIDE)
    .padding_bottom(BESIDE)
    .with_children(rows);
  let (window, copied): (_, Arc<str>) = (ctx.window(), Arc::from(code));
  let name = Words::of(ctx).t("talk.copy_code");
  let copy = round_plain(&format!("{id}-copy"), name, "copy", 18.0, Shade::Soft, move || {
    window.copy_to_clipboard(&*copied);
  });
  let head = Row::new()
    .width(ALL)
    .height(TOUCH)
    .padding_left(BESIDE)
    .align_items(Alignment::Center)
    .child(line(language, Size::Footnote, Shade::Soft))
    .child(Row::new().flex(1.0))
    .child(copy);
  Column::new()
    .id(id)
    .width(ALL)
    .rounded(BUBBLE)
    .background(Shade::Frame)
    .border_inside(1.0, Shade::Line)
    .clip()
    .child(head)
    .child(ScrollHorizontal::new(rows).width(ALL))
    .into()
}

pub fn command_card(command: &str, output: Option<(&str, f32)>) -> Element {
  let output = output.filter(|(output, _)| !output.is_empty());
  let output = output.map(|(output, most)| {
    let output = wrapped(output, Size::Code, Shade::Soft).width(ALL);
    ScrollVertical::new(output)
      .id("command-output")
      .width(ALL)
      .max_height(most)
  });
  Column::new()
    .width(ALL)
    .padding(BESIDE)
    .spacing(12.0)
    .rounded(BUBBLE)
    .background(Shade::Frame)
    .child(wrapped(command, Size::Command, Shade::Text).width(ALL))
    .with_children(output)
    .into()
}

pub fn change_card(words: &Words, change: &Changed) -> Element {
  let head = Row::new()
    .width(ALL)
    .padding_horizontal(BESIDE)
    .padding_vertical(12.0)
    .spacing(8.0)
    .child(
      line(&change.path, Size::Subhead, Shade::Text)
        .text_overflow(TextOverflow::ElipsisStart)
        .flex(1.0)
        .min_width(0.0),
    )
    .with_children(counts(change.lines));
  let rows = change.shows.iter().map(|of| {
    let (sign, ground, shade) = match of.kind {
      Kind::Same => (' ', Shade::Frame, Shade::Text),
      Kind::Added => ('+', Shade::AddedGround, Shade::Added),
      Kind::Removed => ('−', Shade::RemovedGround, Shade::Removed),
    };
    Row::new()
      .padding_horizontal(BESIDE)
      .padding_vertical(1.0)
      .spacing(12.0)
      .background(ground)
      .child(wrapped(&of.number.to_string(), Size::Code, Shade::Soft).max_lines(1))
      .child(wrapped(&format!("{sign}{}", of.text), Size::Code, shade).max_lines(1))
  });
  let rows = Column::new().align_items(Alignment::Stretch).with_children(rows);
  let left_out = change.left_out.then(|| {
    let says = wrapped(&words.t("sheets.left_out"), Size::Footnote, Shade::Soft).width(ALL);
    Row::new().width(ALL).padding_horizontal(BESIDE).child(says)
  });
  Column::new()
    .width(ALL)
    .padding_bottom(10.0)
    .rounded(BUBBLE)
    .background(Shade::Frame)
    .clip()
    .child(head)
    .child(ScrollHorizontal::new(rows).fill_width(true).id("diff").width(ALL))
    .with_children(left_out)
    .into()
}

pub fn counts(of: Lines) -> [Text; 2] {
  [
    line(&format!("+{}", of.added), Size::Subhead, Shade::Added).flex_shrink(0.0),
    line(&format!("−{}", of.removed), Size::Subhead, Shade::Removed).flex_shrink(0.0),
  ]
}
