use std::sync::Arc;

use jiff::tz::TimeZone;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::node::{Element, IntoMouseEventHandler};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use simpleharness_link::update::Changed;
use simpleharness_link::visible::written_out;

use crate::dialog::says;
use crate::i18n::Words;
use crate::rows::{card, sidebar_link};
use crate::theme::{Radius, Shade, Space, Type};

const DOT: f32 = 4.0;
const DEEPEST: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
  Offered,
  Downloading,
  WhenDone,
  NotInstalled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
  pub version: Arc<str>,
  pub stands: Stands,
}

impl Line {
  pub(crate) fn drawn(&self, words: &Words, id: &str, press: impl IntoMouseEventHandler) -> Column {
    let version = [("version", &*self.version)];
    let (symbol, says) = match self.stands {
      Stands::Offered => ("circle-arrow-up", words.t_args("update.offered", version)),
      Stands::Downloading => ("circle-arrow-up", words.t_args("update.downloading", version)),
      Stands::WhenDone => ("circle-arrow-up", words.t("update.when_done")),
      Stands::NotInstalled => ("circle-alert", words.t_args("update.not_installed", version)),
    };
    let line = sidebar_link(symbol, &says)
      .id(id)
      .running(self.stands == Stands::Downloading)
      .on_click(press);
    let place = Column::new().key("update");
    match self.stands {
      Stands::NotInstalled => {
        let line = line.leading(crate::controls::symbol(symbol).color(Shade::Attention));
        place.foreground(Shade::Attention).child(line)
      }
      _ => place.child(line),
    }
  }
}

#[derive(Debug, PartialEq, Eq)]
enum Block {
  Heading(String),
  Paragraph(String),
  Point { deep: usize, text: String },
}

impl Block {
  fn text(&mut self) -> &mut String {
    match self {
      Self::Heading(text) | Self::Paragraph(text) | Self::Point { text, .. } => text,
    }
  }
}

/// Whoever wrote it is not known for sure, so a link and a picture are nothing but their words, and HTML is what is written.
fn blocks(notes: &str) -> Vec<Block> {
  let mut blocks: Vec<Block> = Vec::new();
  let (mut deep, mut is_open) = (0, false);
  for event in Parser::new(notes) {
    let begins = match event {
      Event::Start(Tag::Heading { .. }) => Block::Heading(String::new()),
      Event::Start(Tag::Paragraph | Tag::CodeBlock(_) | Tag::HtmlBlock) => {
        let is_first_in_a_point =
          matches!(blocks.last(), Some(Block::Point { text, .. }) if is_open && text.is_empty());
        if is_first_in_a_point {
          continue;
        }
        Block::Paragraph(String::new())
      }
      Event::Start(Tag::List(_)) => {
        deep += 1;
        is_open = false;
        continue;
      }
      Event::Start(Tag::Item) => Block::Point {
        deep: deep.min(DEEPEST),
        text: String::new(),
      },
      Event::End(TagEnd::List(_)) => {
        deep = deep.saturating_sub(1);
        is_open = false;
        continue;
      }
      Event::End(TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::Item) => {
        is_open = false;
        continue;
      }
      Event::Text(text) | Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
        if !is_open {
          blocks.push(Block::Paragraph(String::new()));
          is_open = true;
        }
        if let Some(block) = blocks.last_mut() {
          block.text().push_str(&text);
        }
        continue;
      }
      Event::SoftBreak | Event::HardBreak => {
        let space = if event == Event::HardBreak { '\n' } else { ' ' };
        if let Some(block) = blocks.last_mut() {
          block.text().push(space);
        }
        continue;
      }
      _ => continue,
    };
    blocks.push(begins);
    is_open = true;
  }
  for block in &mut blocks {
    let text = block.text();
    *text = written_out(text.trim()).into_owned();
  }
  blocks.retain_mut(|block| !block.text().is_empty());
  blocks
}

pub fn notes(text: &str) -> Column {
  let mut before: Option<Block> = None;
  let mut all = Column::new();
  for block in blocks(text) {
    let gap = match (&before, &block) {
      (None, _) => 0.0,
      (Some(Block::Heading(_) | Block::Point { .. }), Block::Point { .. }) => Space::Xs.px(),
      _ => Space::Md.px(),
    };
    all = all.child(Column::new().padding_top(gap).child(drawn(&block)));
    before = Some(block);
  }
  all
}

fn drawn(block: &Block) -> Element {
  let written = |text: &str| Text::new(text).variant(Type::Label.wrapped());
  match block {
    Block::Heading(text) => Text::new(text).variant(Type::Name.wrapped()).into(),
    Block::Paragraph(text) => written(text).into(),
    Block::Point { deep, text } => {
      let dot = Row::new().size(DOT, DOT).rounded(Radius::Full).background(Shade::Soft);
      let dot = Row::new()
        .height(Type::Label.wrapped_line())
        .flex_shrink(0.0)
        .align_items(Alignment::Center)
        .child(dot);
      Row::new()
        .spacing(Space::Sm)
        .align_items(Alignment::Start)
        .padding_start(Space::Lg.px() * deep.saturating_sub(1) as f32)
        .child(dot)
        .child(written(text).flex(1.0))
        .into()
    }
  }
}

/// The version stands over its notes only where there are several.
pub fn versions(words: &Words, changed: &Changed, now: u64, zone: &TimeZone) -> Column {
  let has_several = changed.releases.len() > 1 || changed.is_cut;
  let releases = changed.releases.iter().map(|release| {
    let heading = has_several.then(|| {
      let date = release.published.map(|at| words.date_of(at, now, zone));
      Row::new()
        .spacing(Space::Sm)
        .child(Text::new(&written_out(&release.version)).variant(Type::Name))
        .with_children(date.map(|date| Text::new(&date).variant(Type::Label).color(Shade::Soft)))
    });
    let notes = match blocks(&release.notes).is_empty() {
      true => Column::new().child(says(&words.t("update.nothing_said"))),
      false => notes(&release.notes),
    };
    Column::new().spacing(Space::Md).with_children(heading).child(notes)
  });
  let releases: Vec<_> = releases.collect();
  card()
    .padding(Space::Md)
    .spacing(Space::Xl)
    .with_children(releases)
    .with_children(changed.is_cut.then(|| says(&words.t("update.older"))))
}

#[cfg(test)]
mod tests {
  use super::{Block, blocks};

  fn paragraph(text: &str) -> Block {
    Block::Paragraph(text.to_owned())
  }

  fn point(deep: usize, text: &str) -> Block {
    let text = text.to_owned();
    Block::Point { deep, text }
  }

  #[test]
  fn update_notes_are_headings_points_and_paragraphs() {
    let notes = "Two lines\nof one.\n\n## New\n\n- One `step`\n  - deeper\n- **Two**\n\n  and more\n\nEnd.";
    let all = [
      paragraph("Two lines of one."),
      Block::Heading("New".to_owned()),
      point(1, "One step"),
      point(2, "deeper"),
      point(1, "Two"),
      paragraph("and more"),
      paragraph("End."),
    ];
    assert_eq!(blocks(notes), all);
    assert_eq!(blocks("- One\n\n- Two\n"), [point(1, "One"), point(1, "Two")]);
    assert_eq!(blocks(" \n\n"), []);
  }

  #[test]
  fn update_notes_keep_the_lines_of_code_and_numbers_become_points() {
    assert_eq!(blocks("```\none\ntwo\n```"), [paragraph("one\ntwo")]);
    assert_eq!(blocks("1. One\n2. Two"), [point(1, "One"), point(1, "Two")]);
  }

  #[test]
  fn update_notes_have_only_the_words_of_links_pictures_and_tags() {
    let notes = "[Look](https://a.example) ![a ferry](https://a.example/f.png)\n\n<img src=\"https://a.example\">\n\nexe\u{202e}txt";
    let all = [
      paragraph("Look a ferry"),
      paragraph("<img src=\"https://a.example\">"),
      paragraph("exe\\u{202E}txt"),
    ];
    assert_eq!(blocks(notes), all);
  }
}
