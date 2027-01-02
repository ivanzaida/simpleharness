mod acts;
mod changes;
mod end;
mod goes_on;
mod lines;
pub mod reading;
mod row;
mod script;
pub mod under;
mod yours;

use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Stack};
use lurq::core::{Ref, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::Now;
use simpleharness_ui::controls::spinner;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::kept::Kept;
use simpleharness_ui::notice;
use simpleharness_ui::theme::Space;
use tokio_util::task::AbortOnDropHandle;

use self::lines::Lines;
use self::reading::{InTab, Reading};
pub use self::row::{BETWEEN_PARTS, OnPress, ROW_OF_A_STEP, leads_there, stands};
pub use self::under::BETWEEN_BLOCKS;
use crate::desk::Desk;
use crate::known::{OpenChat, Opening};
use crate::story::{AtWork, Helper, Key, Line, Says, Told, last_turn_is_over};

const ALL: Dimension = Dimension::Pct(100.0);

const MOMENT: Duration = Duration::from_secs(1);
const KEEPS_THE_ONE_BEFORE: Duration = Duration::from_millis(150);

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
  match of.helper {
    None => of.chat.own::<Reading>(Key::Entry(0)).get_untracked(),
    Some(helper) => in_tab(&of.chat, helper).with_untracked(InTab::get).unwrap_or_default(),
  }
}

fn in_tab(chat: &OpenChat, helper: u32) -> Signal<InTab> {
  chat.own::<InTab>(Key::Several(helper.into()))
}

/// Not for what only grows, such as a text that is being written: the room is painted once before it is taken back, and the
/// scrollbar would jump with each piece.
pub fn makes_room(chat: &OpenChat, told: &Told) {
  let lines = chat.lines.get_untracked();
  let changes = !Arc::ptr_eq(&lines, &told.lines);
  let stays = || {
    chat.held.with_untracked(|held| *held == told.held)
      && chat.work.with_untracked(|work| has_the_same_steps(work, &told.work))
      && chat.thinking.with_untracked(|thinking| {
        thinking.as_ref().map(|now| now.first) == told.thinking.as_ref().map(|now| now.first)
      })
  };
  let own = (changes && !(only_grow(&lines, &told.lines) && stays())).then_some(None);
  let helpers = chat.helpers.get_untracked();
  let changed = helpers.iter().zip(told.helpers.iter()).filter(|(old, new)| {
    let only_grows = || only_grow(&old.lines, &new.lines) && has_the_same_steps(&old.work, &new.work);
    !Arc::ptr_eq(old, new) && !only_grows()
  });
  let changed = changed.map(|(old, _)| Some(old.number));
  for helper in own.into_iter().chain(changed) {
    let chat = chat.clone();
    reading_of(&TranscriptProps { chat, helper }).makes_room();
  }
}

fn only_grow(old: &[Arc<Line>], new: &[Arc<Line>]) -> bool {
  let grows = |old: &Arc<Line>, new: &Arc<Line>| {
    Arc::ptr_eq(old, new)
      || old == new
      || old.row() == new.row()
        && matches!((&old.says, &new.says), (Says::Text(was), Says::Text(is)) if is.starts_with(was.as_str()))
  };
  old.len() <= new.len() && old.iter().zip(new).all(|(old, new)| grows(old, new))
}

fn has_the_same_steps(old: &Option<Arc<AtWork>>, new: &Option<Arc<AtWork>>) -> bool {
  match (old, new) {
    (Some(old), Some(new)) => old.made.lines == new.made.lines && old.running == new.running,
    (None, None) => true,
    _ => false,
  }
}

#[derive(Clone)]
struct Seen {
  chat: OpenChat,
  /// Of the first chat that is waited for after it, and also for those that are gone to meanwhile.
  until: Option<u64>,
}

#[derive(Clone)]
pub struct SeenLast(Ref<Option<Seen>>);

impl Default for SeenLast {
  fn default() -> Self {
    Self(Ref::new(None))
  }
}

impl SeenLast {
  pub fn is_nothing(&self) {
    self.0.set(None);
  }

  fn is(&self, chat: OpenChat) {
    self.0.set(Some(Seen { chat, until: None }));
  }

  fn stays(&self, now: u64) -> Option<(OpenChat, Duration)> {
    let mut seen = self.0.get()?;
    let until = *seen.until.get_or_insert(now + KEEPS_THE_ONE_BEFORE.as_millis() as u64);
    let left = Duration::from_millis(until.saturating_sub(now)).min(KEEPS_THE_ONE_BEFORE);
    if left.is_zero() {
      self.is_nothing();
      return None;
    }
    let chat = seen.chat.clone();
    self.0.set(Some(seen));
    Some((chat, left))
  }
}

pub struct Transcript {
  _of_helper: Option<Reading>,
  seen_last: Option<SeenLast>,
  before: Ref<Option<OpenChat>>,
  stays: Option<Duration>,
  has_waited: Signal<bool>,
}

impl Component for Transcript {
  type Props = TranscriptProps;

  fn create(ctx: &mut Ctx) -> Self {
    let of = ctx.props::<TranscriptProps>().clone();
    let seen_last = ctx.use_context::<SeenLast>().filter(|_| of.helper.is_none());
    let is_read = matches!(of.chat.opening.get_untracked(), Opening::Reading);
    let now = Desk::of(ctx).clock.now();
    let before = seen_last.as_ref().filter(|_| is_read).and_then(|last| last.stays(now));
    let (before, stays) = before.unzip();
    let of_helper = of.helper.map(|helper| {
      let reading = Kept::of(ctx).get(&format!("lines-of-{helper}"), Reading::default);
      in_tab(&of.chat, helper).set(InTab::of(&reading));
      reading
    });
    Self {
      _of_helper: of_helper,
      before: Ref::new(before),
      stays,
      seen_last,
      has_waited: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<TranscriptProps>().clone();
    let (chat, helper) = (of.chat.identity, of.helper);
    let lines = |ctx: &mut Ctx, of: TranscriptProps| {
      ctx.mount_keyed::<Lines>(&format!("{} {:?}", of.chat.identity, of.helper), of)
    };
    let mut waits = None;
    let shown = match of.chat.opening.get() {
      Opening::There => {
        self.before.set(None);
        if let Some(last) = &self.seen_last {
          last.is(of.chat.clone());
        }
        lines(ctx, of)
      }
      Opening::Reading => {
        if self.has_waited.get() {
          self.shows_none_before();
        }
        let before_is_gone = (self.stays, self.has_waited.clone());
        waits = Some(ctx.mount_keyed::<Waits>(&format!("{chat} waits"), WaitsProps { of, before_is_gone }));
        match self.before.get() {
          Some(chat) => lines(ctx, TranscriptProps { chat, helper }),
          None => Column::new().into(),
        }
      }
      Opening::Lost { why } => {
        self.shows_none_before();
        let why = Words::of(ctx).told(&why);
        stands(helper, Space::Xl.px(), notice::failed(ctx, &why, [])).into()
      }
    };
    // What is still there of another chat is not to be pressed.
    Stack::new()
      .size(ALL, ALL)
      .inert(waits.is_some())
      .child(shown)
      .with_children(waits)
  }
}

impl Transcript {
  fn shows_none_before(&self) {
    self.before.set(None);
    if let Some(last) = &self.seen_last {
      last.is_nothing();
    }
  }
}

#[derive(Clone)]
struct WaitsProps {
  of: TranscriptProps,
  before_is_gone: (Option<Duration>, Signal<bool>),
}

impl PartialEq for WaitsProps {
  fn eq(&self, other: &Self) -> bool {
    let ((after, is_gone), (other_after, other_is_gone)) = (&self.before_is_gone, &other.before_is_gone);
    self.of == other.of && after == other_after && is_gone.id() == other_is_gone.id()
  }
}

struct Waits {
  is_long: Signal<bool>,
  _waiting: AbortOnDropHandle<()>,
}

impl Component for Waits {
  type Props = WaitsProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let is_long = ctx.signal(false);
    let waiting = {
      let (stays, is_gone) = ctx.props::<WaitsProps>().before_is_gone.clone();
      let (stays, moment) = (stays.map(|stays| desk.clock.after(stays)), desk.clock.after(MOMENT));
      let is_long = is_long.clone();
      desk.runtime().spawn(async move {
        if let Some(stays) = stays {
          stays.await;
          is_gone.set(true);
        }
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
    let covered = reading_of(&ctx.props::<WaitsProps>().of).covered_below().clone();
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
