use std::collections::HashMap;
use std::iter;
use std::mem;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::{
  FontStyle, FontWeight, TextAlign, TextStrikethrough, TextStyle, TextUnderline, VerticalAlign,
};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use simpleharness_link::terminal::Ink;

use super::cells::{Cell, cells};
use super::ink::{Paint, Paints};
use super::screen::Line;
use crate::theme::Type;

/// That of [`Type::Code`] where it wraps.
pub(super) const HIGH: f32 = 18.0;

const MANY: usize = 100;

/// How wide a cell is, and which letters fill one. Others, such as those that another font has, would move all behind them.
#[derive(Clone)]
pub(super) struct Grid {
  pub cell: f32,
  fills: Arc<Mutex<HashMap<char, bool>>>,
}

impl PartialEq for Grid {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.fills, &other.fills)
  }
}

impl Grid {
  pub fn of(ctx: &Ctx) -> Self {
    let many = "0".repeat(MANY);
    Self {
      cell: ctx.app_ref().measure_text(&many, &Type::Code.style()).width / MANY as f32,
      fills: Arc::default(),
    }
  }

  pub fn at(&self, column: u16) -> f32 {
    f32::from(column) * self.cell
  }

  fn is_filled_by(&self, ctx: &Ctx, cell: &Cell<'_>) -> bool {
    let mut letters = cell.text.chars();
    let (Some(letter), None) = (letters.next(), letters.next()) else {
      return false;
    };
    if cell.wide != 1 {
      return false;
    }
    let mut fills = self.fills.lock().unwrap_or_else(PoisonError::into_inner);
    letter.is_ascii()
      || *fills.entry(letter).or_insert_with(|| {
        let text: String = iter::repeat_n(letter, MANY).collect();
        let wide = ctx.app_ref().measure_text(&text, &Type::Code.style()).width / MANY as f32;
        (wide - self.cell).abs() < 0.01
      })
  }
}

#[derive(Clone)]
pub(super) struct RowView {
  pub line: Signal<Line>,
  pub grid: Grid,
}

impl PartialEq for RowView {
  fn eq(&self, other: &Self) -> bool {
    self.line.id() == other.line.id() && self.grid == other.grid
  }
}

pub(super) struct TerminalRow;

impl Component for TerminalRow {
  type Props = RowView;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RowView { line, grid } = ctx.props::<RowView>().clone();
    let (line, paints) = (line.get(), Paints::of(ctx));
    let cells: Vec<(Cell<'_>, Paint)> = cells(&line.row)
      .map(|cell| (cell, paints.ink(cell.ink, line.selected.contains(&cell.at))))
      .collect();
    let end = cells.last().map_or(0, |(cell, _)| cell.end());
    let selected_blank = end.max(line.selected.start)..line.selected.end;
    let blank = paints.ink(&Ink::default(), true).behind;
    let mut grounds = stretches(cells.iter().map(|(cell, paint)| (cell.at..cell.end(), paint.behind)));
    grounds.push((selected_blank, blank));
    let grounds = grounds.into_iter().filter_map(|(cells, behind)| {
      let wide = grid.at(cells.end.saturating_sub(cells.start));
      let ground = Column::new()
        .absolute(grid.at(cells.start), 0.0, wide, HIGH)
        .background(behind?);
      (wide > 0.0).then(|| Element::from(ground))
    });
    let mut row = Column::new()
      .width(Dimension::Pct(100.0))
      .height(HIGH)
      .flex_shrink(0.0)
      .with_children(grounds);
    let mut spans: Vec<(String, TextStyle)> = Vec::new();
    let mut begins = 0;
    for (cell, paint) in &cells {
      if grid.is_filled_by(ctx, cell) {
        if spans.is_empty() {
          begins = cell.at;
        }
        let style = styled(cell.ink, paint.letters);
        let text = if cell.ink.hidden { " " } else { cell.text };
        match spans.last_mut() {
          Some((before, of)) if *of == style || (text == " " && is_bare(of) && is_bare(&style)) => {
            before.push_str(text)
          }
          _ => spans.push((text.to_owned(), style)),
        }
        continue;
      }
      row = row.with_children(stretch(&grid, begins, mem::take(&mut spans)));
      if !cell.ink.hidden {
        row = row.child(alone(&grid, cell, paint.letters));
      }
    }
    row.with_children(stretch(&grid, begins, spans))
  }
}

fn stretch(grid: &Grid, begins: u16, spans: Vec<(String, TextStyle)>) -> Option<Element> {
  let is_empty = spans
    .iter()
    .all(|(text, style)| text.trim().is_empty() && is_bare(style));
  (!is_empty).then(|| {
    let spans = spans.into_iter().map(|(text, style)| RichTextSpan::new(text, style));
    Text::rich(spans)
      .nowrap()
      .absolute_position(grid.at(begins), 0.0)
      .height(HIGH)
      .into()
  })
}

pub(super) fn alone(grid: &Grid, cell: &Cell<'_>, letters: Color) -> Element {
  let style = TextStyle {
    text_align: TextAlign::Center,
    ..styled(cell.ink, letters)
  };
  Text::rich([RichTextSpan::new(cell.text, style)])
    .nowrap()
    .absolute(grid.at(cell.at), 0.0, grid.at(cell.wide), HIGH)
    .into()
}

pub(super) fn styled(ink: &Ink, letters: Color) -> TextStyle {
  let style = Type::Code.style();
  TextStyle {
    line_height: HIGH / style.font_size,
    vertical_align: VerticalAlign::LineBox,
    color: letters,
    weight: if ink.bold { FontWeight::Bold } else { style.weight },
    style: if ink.italic {
      FontStyle::Italic
    } else {
      FontStyle::Normal
    },
    underline: ink.underlined.then(TextUnderline::new),
    strikethrough: ink.struck.then(TextStrikethrough::new),
    ..style
  }
}

fn is_bare(style: &TextStyle) -> bool {
  style.underline.is_none() && style.strikethrough.is_none()
}

fn stretches<T: PartialEq>(parts: impl Iterator<Item = (Range<u16>, T)>) -> Vec<(Range<u16>, T)> {
  let mut all: Vec<(Range<u16>, T)> = Vec::new();
  for (range, of) in parts {
    match all.last_mut() {
      Some((last, before)) if *before == of => last.end = range.end,
      _ => all.push((range, of)),
    }
  }
  all
}
