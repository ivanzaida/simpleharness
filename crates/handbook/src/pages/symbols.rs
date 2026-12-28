use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::approval::Mode;
use simpleharness_ui::controls::symbol;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::theme::{self, Shade, Space, Type};
use simpleharness_ui::words;

use crate::pages::Page;
use crate::show::{group, note};

pub const PAGE: Page = Page::of("symbols", "Symbols", draw);

const COLUMN: f32 = 214.0;
const NAMED: f32 = 170.0;

fn draw(ctx: &mut Ctx) -> Element {
  let says = Words::of(ctx);
  let agents = [
    ("Claude Code", "Claude Code"),
    ("Codex", "Codex"),
    ("DeepSeek", "DeepSeek"),
    ("OpenRouter", "OpenRouter or another API"),
  ];
  let agents = agents.map(|(agent, means)| meaning(symbol(words::agent_symbol(agent)), means));
  let modes = [Mode::Read, Mode::Write, Mode::Autopilot].map(|mode| {
    let symbol = symbol(words::mode_symbol(mode));
    match mode {
      Mode::Autopilot => said(
        symbol.color(Shade::Attention),
        words_of(&says.mode(mode)).color(Shade::Attention),
      ),
      _ => meaning(symbol, &says.mode(mode)),
    }
  });
  let parts = [
    ("folder", "Project"),
    ("folders", "Trusted folders"),
    ("git-branch", "Branch"),
    ("square-terminal", "Command or background task"),
    ("clock", "Message that goes later"),
    ("messages-square", "Message of another chat"),
    ("wrench", "Built-in tools"),
    ("lock", "Value that stays hidden"),
  ];
  let parts = parts.map(|(name, means)| meaning(symbol(name), means));
  let states = [
    (Some(Mark::Works), "An agent is working"),
    (Some(Mark::Needs), "It waits for you"),
    (Some(Mark::Needs), "It broke off, not seen yet"),
    (Some(Mark::New), "Finished, not read yet"),
    (None, "Nothing new"),
  ];
  let states = states.map(|(mark, means)| {
    let mark = Row::new()
      .size(Space::Lg.px(), Space::Lg.px())
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .with_children(mark);
    meaning(mark, means)
  });
  let columns = Row::new()
    .width(Dimension::Pct(100.0))
    .wrap()
    .spacing(Space::Xl)
    .child(group("Agents", agents).width(COLUMN))
    .child(group("Modes", modes).width(COLUMN))
    .child(group("Parts", parts).width(COLUMN))
    .child(group("State of a chat", states).width(COLUMN));
  let named = theme::symbols().map(|name| {
    Row::new()
      .width(NAMED)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(symbol(name))
      .child(Text::new(name).variant(Type::Code))
  });
  let named = Row::new()
    .width(Dimension::Pct(100.0))
    .wrap()
    .spacing(Space::Lg)
    .with_children(named);
  Column::new()
    .width(Dimension::Pct(100.0))
    .spacing(Space::Section)
    .child(note(
      "Icons are Lucide’s. A symbol always means the same thing. Claude Code, Codex and DeepSeek have the logos of their makers.",
    ))
    .child(columns)
    .child(group("By name", [named]))
    .into()
}

fn meaning(sign: impl Into<Element>, means: &str) -> Row {
  said(sign, words_of(means))
}

fn said(sign: impl Into<Element>, words: Text) -> Row {
  Row::new()
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .child(sign)
    .child(words)
}

fn words_of(text: &str) -> Text {
  Text::new(text).variant(Type::Label.wrapped()).flex(1.0).min_width(0.0)
}
