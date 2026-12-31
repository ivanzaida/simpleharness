use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;

use crate::accounts::Said;
use crate::bar::{self, Bar};
use crate::i18n::Words;
use crate::rows::{cut, noted};
use crate::theme::{Shade, Space, Type, height, with_even_digits};

const ALL: Dimension = Dimension::Pct(100.0);
const LIMIT: f32 = 88.0;
const LEAST_OF_A_LONG_LIMIT: f32 = 200.0;
const PERCENT: f32 = 72.0;
const MORE: f32 = 200.0;

pub(super) struct Line {
  pub of: Option<Arc<str>>,
  pub says: Arc<str>,
  pub more: Option<Arc<str>>,
  pub is_short: bool,
  pub shows: Shows,
  pub is_balance: bool,
  pub button: Option<Row>,
}

pub(super) enum Shows {
  Share(Bar),
  NotKnown,
  Amount,
  Sentence(Row),
}

impl Line {
  pub fn saying(ctx: &mut Ctx, said: &Said) -> Self {
    Self {
      of: None,
      says: said.text().into(),
      more: None,
      is_short: false,
      shows: Shows::Sentence(said.wrapped(ctx)),
      is_balance: false,
      button: None,
    }
  }

  pub fn drawn(self, words: &Words, account: &str, widths: &Widths) -> Row {
    let read_as = self.read_as(words, account);
    let (strong, soft) = match self.is_short {
      true => (Shade::Attention, Shade::Attention),
      false => (Shade::Text, Shade::Soft),
    };
    let limit = self.of.as_deref().map(|of| {
      Row::new()
        .width(widths.limit)
        .min_width(0.0)
        .flex_shrink(1.0)
        .shrink_limit(ShrinkLimit::ContentOr(widths.least_limit))
        .shrink_then(2, ShrinkLimit::MinSize)
        .min_height(height::ROW)
        .align_items(Alignment::Center)
        .child(cut(of, Type::Label).color(Shade::Soft))
    });
    let more = self.more.as_deref().map(|more| sentence(more, soft));
    let shares = |share| shares(share, more, widths);
    let (says, least) = match self.shows {
      Shows::Share(bar) => {
        let percent = Row::new()
          .width(widths.percent)
          .flex_shrink(0.0)
          .child(noted(&self.says, Type::Label, strong));
        let share = Row::new().spacing(Space::Md).child(bar.filling_the_room());
        (shares(share.child(percent)), Some(widths.share()))
      }
      Shows::NotKnown => {
        let share = Row::new().child(noted(&self.says, Type::Label, soft));
        (shares(share), Some(widths.share()))
      }
      Shows::Amount => (Row::new().child(sentence(&self.says, strong)), None),
      Shows::Sentence(row) => (row, None),
    };
    let rest = with_button(says, least, self.button)
      .flex_full(1.0, 1.0, Some(widths.rest()))
      .min_width(widths.share())
      .shrink_order(1);
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .describe("a11y_role", "listitem")
      .describe("a11y_name", read_as)
      .with_children(limit)
      .child(rest)
  }

  fn read_as(&self, words: &Words, account: &str) -> Arc<str> {
    let name = match &self.of {
      Some(of) => words.t_args("usage.read.name", [("account", account), ("name", of)]),
      None => account.into(),
    };
    match &self.more {
      Some(more) => {
        let read = [("name", &name), ("says", &self.says), ("more", more)];
        words.t_args("usage.read.with_more", read)
      }
      None => words.t_args("usage.read.plain", [("name", &name), ("says", &self.says)]),
    }
  }
}

fn sentence(text: &str, shade: Shade) -> Text {
  Text::new(text)
    .variant(Type::Label.wrapped())
    .color(shade)
    .min_width(0.0)
    .flex_shrink(1.0)
}

/// Without room for both, `more` begins below the share, so the gap between them is the share's.
fn shares(share: Row, more: Option<Text>, widths: &Widths) -> Row {
  let share = share
    .flex_full(1.0, 1.0, Some(widths.share()))
    .height(height::ROW)
    .align_items(Alignment::Center)
    .padding_right(Space::Md);
  let more = more.map(|more| more.padding_vertical(Space::Xxs));
  let more = Row::new().width(widths.more).max_width(ALL).with_children(more);
  Row::new().wrap().child(share).child(more)
}

fn with_button(says: Row, least: Option<f32>, button: Option<Row>) -> Row {
  let gap = if button.is_some() { Space::Sm.px() } else { 0.0 };
  let says = says
    .flex_full(1.0, 1.0, least)
    .min_width(0.0)
    .min_height(height::ROW)
    .align_items(Alignment::Center)
    .padding_right(gap);
  Row::new()
    .wrap()
    .align_items(Alignment::Center)
    .child(says)
    .with_children(button)
}

/// The same in all lines, and nearly always in all accounts, or their bars would not stand below each other.
pub(super) struct Widths {
  limit: f32,
  least_limit: f32,
  percent: f32,
  more: f32,
}

impl Widths {
  pub fn of(ctx: &Ctx, words: &Words, lines: &[Line]) -> Self {
    let (app, scale) = (ctx.app_ref(), ctx.theme().text_scale());
    let wide = |text: &str, style: &TextStyle| (app.measure_text(text, style).width * scale).ceil();
    let measured = |text: &str| wide(text, &Type::Label.style()) + 1.0;
    let percent = wide(&words.percent_used(Some(100)), &with_even_digits(Type::Label));
    let extra = words.t("usage.extra");
    let names = lines.iter().filter_map(|line| line.of.as_deref()).chain([&*extra]);
    let longest = names.map(measured).fold(LIMIT, f32::max);
    let more = lines.iter().filter_map(|line| line.more.as_deref()).map(measured);
    Self {
      limit: longest,
      least_limit: longest.min(LEAST_OF_A_LONG_LIMIT * scale),
      percent: percent.max(PERCENT),
      more: more.fold(MORE, f32::max),
    }
  }

  fn share(&self) -> f32 {
    bar::SMALL + Space::Md.px() + self.percent + Space::Md.px()
  }

  fn rest(&self) -> f32 {
    self.share() + self.more
  }

  pub fn whole(&self) -> f32 {
    self.limit + Space::Sm.px() + self.rest()
  }
}
