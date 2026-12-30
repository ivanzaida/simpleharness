mod acts;
mod end;
mod goes_on;
mod lines;
pub mod reading;
mod row;
mod script;
mod under;
mod yours;

use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::Now;
use simpleharness_ui::controls::spinner;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice;
use simpleharness_ui::theme::Space;
use tokio_util::task::AbortOnDropHandle;

use self::lines::Lines;
use self::reading::Reading;
pub use self::row::{BETWEEN_PARTS, OnPress, ROW_OF_A_STEP, leads_there, stands};
pub use self::under::BETWEEN_BLOCKS;
use crate::desk::Desk;
use crate::known::{OpenChat, Opening};
use crate::story::{AtWork, Helper, Key, Line, Told, last_turn_is_over};

const ALL: Dimension = Dimension::Pct(100.0);

const MOMENT: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq)]
pub struct TranscriptProps {
  pub chat: OpenChat,
  pub helper: Option<u32>,
}

impl TranscriptProps {
  fn lines(&self) -> Arc<[Arc<Line>]> {
    match self.helper {
      None => self.chat.lines.get(),
      Some(_) => self.chat.helpers.with(|helpers| {
        let helper = self.helper(helpers);
        helper.map(|helper| helper.lines.clone()).unwrap_or_default()
      }),
    }
  }

  pub fn lines_untracked(&self) -> Arc<[Arc<Line>]> {
    match self.helper {
      None => self.chat.lines.get_untracked(),
      Some(_) => self.chat.helpers.with_untracked(|helpers| {
        let helper = self.helper(helpers);
        helper.map(|helper| helper.lines.clone()).unwrap_or_default()
      }),
    }
  }

  pub fn work(&self) -> Option<Arc<AtWork>> {
    match self.helper {
      None => self.chat.work.get(),
      Some(_) => self
        .chat
        .helpers
        .with(|helpers| self.helper(helpers).and_then(|helper| helper.work.clone())),
    }
  }

  fn goes_on(&self) -> bool {
    let (listed, asked) = (self.chat.listed.get(), self.chat.asked.get());
    match self.helper {
      // Its helpers can work on when its turn is over.
      None => {
        listed.is_some_and(|listed| listed.chat.now == Now::Working)
          && !self.chat.lines.with(|lines| last_turn_is_over(lines))
      }
      Some(_) => {
        let works = self
          .chat
          .helpers
          .with(|helpers| self.helper(helpers).is_some_and(Helper::works));
        works && !asked.iter().any(|asked| asked.who.helper == self.helper)
      }
    }
  }

  fn helper<'h>(&self, helpers: &'h [Arc<Helper>]) -> Option<&'h Helper> {
    let own = helpers.iter().find(|helper| Some(helper.number) == self.helper);
    own.map(|own| &**own)
  }
}

pub fn reading_of(of: &TranscriptProps) -> Reading {
  let whose = of.helper.map_or(Key::Entry(0), |helper| Key::Several(helper.into()));
  of.chat.own::<Reading>(whose).get_untracked()
}

pub fn makes_room(chat: &OpenChat, told: &Told) {
  let lines = chat.lines.get_untracked();
  let helpers = chat.helpers.get_untracked();
  let changed = helpers
    .iter()
    .zip(told.helpers.iter())
    .filter(|(old, new)| !Arc::ptr_eq(old, new));
  let changed = changed.map(|(old, _)| Some(old.number));
  let all = (!Arc::ptr_eq(&lines, &told.lines))
    .then_some(None)
    .into_iter()
    .chain(changed);
  for helper in all {
    let chat = chat.clone();
    reading_of(&TranscriptProps { chat, helper }).makes_room();
  }
}

pub struct Transcript;

impl Component for Transcript {
  type Props = TranscriptProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<TranscriptProps>().clone();
    let (chat, helper) = (of.chat.identity, of.helper);
    let shown = match of.chat.opening.get() {
      Opening::There => ctx.mount_keyed::<Lines>(&format!("{chat} {helper:?}"), of),
      Opening::Reading => ctx.mount_keyed::<Waits>(&format!("{chat} waits"), of),
      Opening::Lost { why } => {
        let why = Words::of(ctx).told(&why);
        stands(helper, Space::Xl.px(), notice::failed(ctx, &why, [])).into()
      }
    };
    Column::new().size(ALL, ALL).child(shown)
  }
}

struct Waits {
  is_long: Signal<bool>,
  _waiting: AbortOnDropHandle<()>,
}

impl Component for Waits {
  type Props = TranscriptProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let is_long = ctx.signal(false);
    let waiting = {
      let (moment, is_long) = (desk.clock.after(MOMENT), is_long.clone());
      desk.runtime().spawn(async move {
        moment.await;
        is_long.set(true);
      })
    };
    Self {
      is_long,
      _waiting: AbortOnDropHandle::new(waiting),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let covered = reading_of(ctx.props::<TranscriptProps>()).covered_below().clone();
    let middle = Column::new()
      .size(ALL, ALL)
      .padding_bottom(covered.get())
      .align_items(Alignment::Center)
      .justify(Justify::Center);
    if !self.is_long.get() {
      return middle;
    }
    middle
      .id("chat-waits")
      .describe("a11y_role", "status")
      .describe("a11y_name", &*Words::of(ctx).t("transcript.opening"))
      .child(spinner())
  }
}
