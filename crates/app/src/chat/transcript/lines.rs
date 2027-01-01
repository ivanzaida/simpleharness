use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent, ScrollEvent};
use lurq::components::{Column, Stack};
use lurq::core::{ElementRef, Memo, RectObserver};
use lurq::layout::StackAlignment;
use lurq::node::Element;
use simpleharness_link::chat::{Goes, Waiting};
use simpleharness_ui::chat::BYLINE;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::HoldsStill;
use simpleharness_ui::step::{PICTURES_REACH, Thought};
use simpleharness_ui::theme::Space;
use simpleharness_ui::under_message::HIGH;
use simpleharness_ui::waiting::Holds;

use super::acts::Standing;
use super::changes::{Changes, LeavingPlan};
use super::end::{ToTheEnd, ToTheEndProps};
use super::reading::Reading;
use super::row::{BETWEEN_PARTS, LineRow, OnPress, ROW, ROW_OF_A_STEP, RowProps, about, about_text, leads_there};
use super::under::{BETWEEN_BLOCKS, Part, Pointed, ROW_BELOW, Under};
use super::{ALL, TranscriptProps, reading_of};
use crate::chat::at_work::is_unfolded;
use crate::chat::step::thought::{self, Beside, Held, beside, held};
use crate::desk::Desk;
use crate::known::{Fold, lock};
use crate::story::{Does, Key, Line, Says, Showed, Thinking, WokenBy, line_of_thought, thought_in};

pub const BELOW_UNREAD: f32 = Space::Sm.px();

/// While a row grows, lurq asks in each frame about every line below it that it has not measured itself. With the height in
/// the item that takes no lock.
#[derive(Clone, Copy)]
pub struct About {
  content: f32,
  measured: Option<f32>,
}

impl From<f32> for About {
  fn from(content: f32) -> Self {
    Self {
      content,
      measured: None,
    }
  }
}

/// lurq asks about every line that it has not measured whenever one of them comes or changes.
#[derive(Default)]
struct Estimates(Vec<(Arc<Line>, f32)>);

impl Estimates {
  fn of(&mut self, lines: &[Arc<Line>]) -> Vec<f32> {
    let before = std::mem::take(&mut self.0);
    let now = lines.iter().enumerate().map(|(at, line)| match before.get(at) {
      Some((of, about)) if Arc::ptr_eq(of, line) => (line.clone(), *about),
      _ => (line.clone(), about(&line.says)),
    });
    self.0 = now.collect();
    self.0.iter().map(|(_, about)| *about).collect()
  }
}

#[derive(Clone)]
pub enum Item {
  Line {
    line: Arc<Line>,
    at: usize,
    above: f32,
    below: f32,
    head: Option<Key>,
    beside: Option<Under>,
    about: About,
  },
  AtWork {
    above: f32,
    head: Option<Key>,
  },
  Thought {
    first: u64,
    part: usize,
    above: f32,
    below: f32,
    head: Option<Key>,
    about: About,
  },
  FoldsAboveTheWork {
    first: u64,
    head: Option<Key>,
    high: f32,
    below: f32,
  },
  Under {
    above: f32,
    under: Under,
  },
  Unread(Arc<Waiting>, bool, Option<Holds>),
  LeavingPlan(Arc<LeavingPlan>),
  Bottom(f32),
  RoomBehindTheBox {
    more: f32,
  },
  RoomAbove(f32),
}

impl Item {
  pub fn key(&self) -> Option<Key> {
    match self {
      Self::Line { line, .. } => Some(line.row()),
      Self::AtWork { .. } => Some(Key::AtWork),
      Self::Thought { first, part, .. } => Some(Key::Thought(*first, *part)),
      Self::FoldsAboveTheWork { .. }
      | Self::LeavingPlan(_)
      | Self::Under { .. }
      | Self::Unread(..)
      | Self::Bottom(_)
      | Self::RoomBehindTheBox { .. }
      | Self::RoomAbove(_) => None,
    }
  }

  pub fn part(&self) -> Option<Part> {
    match self {
      Self::Line { head, .. } | Self::AtWork { head, .. } | Self::Thought { head, .. } => {
        head.map(|of| Part { of, line: self.key() })
      }
      Self::Under { under, .. } => Some(Part {
        of: under.head.key,
        line: None,
      }),
      Self::FoldsAboveTheWork { head, .. } => head.map(|of| Part { of, line: None }),
      Self::Unread(..)
      | Self::LeavingPlan(_)
      | Self::Bottom(_)
      | Self::RoomBehindTheBox { .. }
      | Self::RoomAbove(_) => None,
    }
  }

  /// What is left of the room between two blocks once the row in it is there.
  fn below_its_row(&self) -> Option<f32> {
    match self {
      Self::Line { line, .. } => matches!(line.says, Says::You { .. }).then_some(Space::Sm.px()),
      Self::Under { above, .. } => Some(BETWEEN_BLOCKS - above - HIGH),
      Self::Unread(..) => Some(Space::Sm.px()),
      Self::AtWork { .. }
      | Self::Thought { .. }
      | Self::FoldsAboveTheWork { .. }
      | Self::LeavingPlan(_)
      | Self::Bottom(_)
      | Self::RoomBehindTheBox { .. }
      | Self::RoomAbove(_) => None,
    }
  }

  pub fn name(&self) -> String {
    match self {
      Self::Line { line, .. } => line.row().to_string(),
      Self::AtWork { .. } => Key::AtWork.to_string(),
      Self::Thought { first, part, .. } => Key::Thought(*first, *part).to_string(),
      Self::FoldsAboveTheWork { first, .. } => format!("folds-{first}"),
      Self::LeavingPlan(leaves) => format!("leaving-plan-{}", leaves.number),
      Self::Under { under, .. } => under.id(),
      Self::Unread(row, ..) => format!("unread-{}", row.number),
      Self::Bottom(_) => "bottom".to_owned(),
      Self::RoomBehindTheBox { .. } => "covered".to_owned(),
      Self::RoomAbove(_) => "room-above".to_owned(),
    }
  }

  fn height(&self, reading: &Reading) -> f32 {
    match self {
      Self::Line {
        line,
        above,
        below,
        about,
        ..
      } => {
        let known = reading.height(line.row());
        known.unwrap_or(above + about.content + below)
      }
      Self::AtWork { above, .. } => reading.height(Key::AtWork).unwrap_or(above + ROW),
      Self::Thought {
        first,
        part,
        above,
        below,
        about,
        ..
      } => {
        let known = reading.height(Key::Thought(*first, *part));
        known.unwrap_or(above + about.content + below)
      }
      Self::FoldsAboveTheWork { high, below, .. } => high + below,
      Self::LeavingPlan(leaves) => leaves.from.high,
      Self::Under { above, .. } => above + HIGH,
      Self::Unread(..) => BETWEEN_BLOCKS + ROW_BELOW,
      Self::Bottom(height) | Self::RoomAbove(height) => *height,
      Self::RoomBehindTheBox { more } => {
        more + reading.covered_below().get_untracked() + reading.laid_out_room().height()
      }
    }
  }

  fn about(&self, reading: &Reading) -> f32 {
    match self {
      Self::Line {
        above, below, about, ..
      }
      | Self::Thought {
        above, below, about, ..
      } => about.measured.unwrap_or(above + about.content + below),
      _ => self.height(reading),
    }
  }

  fn has_pictures_that_reach_out(&self) -> bool {
    matches!(self, Self::Line { line, .. } if matches!(&line.says, Says::Step(step) if step.is_joined))
  }

  fn are_words(&self) -> bool {
    matches!(self, Self::Thought { .. } | Self::FoldsAboveTheWork { .. })
  }

  fn room_below(&mut self) -> Option<&mut f32> {
    match self {
      Self::Line { below, .. } | Self::Thought { below, .. } | Self::FoldsAboveTheWork { below, .. } => Some(below),
      Self::AtWork { .. }
      | Self::LeavingPlan(_)
      | Self::Under { .. }
      | Self::Unread(..)
      | Self::Bottom(_)
      | Self::RoomBehindTheBox { .. }
      | Self::RoomAbove(_) => None,
    }
  }

  fn room_above(&mut self) -> Option<&mut f32> {
    match self {
      Self::Line { above, .. }
      | Self::AtWork { above, .. }
      | Self::Thought { above, .. }
      | Self::Under { above, .. }
      | Self::Bottom(above) => Some(above),
      Self::FoldsAboveTheWork { .. }
      | Self::LeavingPlan(_)
      | Self::Unread(..)
      | Self::RoomBehindTheBox { .. }
      | Self::RoomAbove(_) => None,
    }
  }

  fn is_measured(&mut self, heights: &HashMap<Key, f32>) {
    let key = self.key();
    if let Self::Line { about, .. } | Self::Thought { about, .. } = self {
      about.measured = key.and_then(|key| heights.get(&key).copied());
    }
  }
}

pub fn above_part(part: usize) -> f32 {
  if part == 0 { BETWEEN_PARTS } else { 0.0 }
}

/// lurq cuts what reaches below its row. All lines have the room, or what follows would move when one with pictures comes
/// above it. Words that open or fold have it in place of their line, for they begin and end without any height.
fn has_room_below_the_lines(items: &mut [Item]) {
  for at in 1..items.len() {
    let (before, next) = items.split_at_mut(at);
    let (item, next) = (&mut before[at - 1], &mut next[0]);
    if next.are_words() && !item.has_pictures_that_reach_out() {
      continue;
    }
    let above = next.room_above().filter(|above| **above >= PICTURES_REACH);
    if let (Some(below), Some(above)) = (item.room_below(), above) {
      *below = PICTURES_REACH;
      *above -= PICTURES_REACH;
    }
  }
}

pub fn lent_to_the_row_before(items: &[Item], at: usize) -> f32 {
  let before = at.checked_sub(1).map(|before| &items[before]);
  match before {
    Some(Item::Line { below, .. } | Item::Thought { below, .. } | Item::FoldsAboveTheWork { below, .. }) => *below,
    _ => 0.0,
  }
}

/// A row finds its line by itself, so that a further piece of a text is no other list.
impl PartialEq for Item {
  fn eq(&self, other: &Self) -> bool {
    match (self, other) {
      (
        Self::Under { above, under },
        Self::Under {
          above: other_above,
          under: other,
        },
      ) => (above, under) == (other_above, other),
      (Self::Unread(a, asking, held), Self::Unread(b, other, other_held)) => {
        (a, asking, held) == (b, other, other_held)
      }
      (Self::LeavingPlan(one), Self::LeavingPlan(two)) => Arc::ptr_eq(one, two),
      (Self::Bottom(one), Self::Bottom(two))
      | (Self::RoomAbove(one), Self::RoomAbove(two))
      | (Self::RoomBehindTheBox { more: one }, Self::RoomBehindTheBox { more: two }) => one == two,
      (
        Self::Line {
          line,
          above,
          below,
          head,
          beside,
          ..
        },
        Self::Line {
          line: other,
          above: other_above,
          below: other_below,
          head: other_head,
          beside: other_beside,
          ..
        },
      ) => {
        (line.row(), above, below, head, beside) == (other.row(), other_above, other_below, other_head, other_beside)
      }
      (
        Self::AtWork { above, head },
        Self::AtWork {
          above: other_above,
          head: other_head,
        },
      ) => (above, head) == (other_above, other_head),
      (
        Self::Thought { above, below, head, .. },
        Self::Thought {
          above: other_above,
          below: other_below,
          head: other_head,
          ..
        },
      ) => (self.key(), above, below, head) == (other.key(), other_above, other_below, other_head),
      (
        Self::FoldsAboveTheWork { first, head, below, .. },
        Self::FoldsAboveTheWork {
          first: other,
          head: other_head,
          below: other_below,
          ..
        },
      ) => (first, head, below) == (other, other_head, other_below),
      _ => false,
    }
  }
}

/// The line at work is as high as what stands under a reply, with the room that is left below each of them.
const BELOW_THE_WORK: f32 = BETWEEN_BLOCKS - ROW_OF_A_STEP;
pub const ABOVE_A_BUTTON: f32 = Space::Xs.px();

fn items_of_helper(lines: &[Arc<Line>], abouts: &[f32], works: bool) -> Vec<Item> {
  let rows = lines.iter().enumerate().map(|(at, line)| Item::Line {
    line: line.clone(),
    at,
    above: match line.says {
      Says::End(_) => BETWEEN_PARTS - ABOVE_A_BUTTON,
      _ => BETWEEN_PARTS,
    },
    below: 0.0,
    head: None,
    beside: None,
    about: abouts[at].into(),
  });
  let mut items: Vec<_> = rows.collect();
  items.extend(works.then_some(Item::AtWork {
    above: BETWEEN_PARTS,
    head: None,
  }));
  items.push(Item::Bottom(match works {
    true => BELOW_THE_WORK,
    false if ends_with_a_reason(lines) => BELOW_THE_WORK - ABOVE_A_BUTTON,
    false => BETWEEN_BLOCKS,
  }));
  items.push(Item::RoomBehindTheBox { more: 0.0 });
  items
}

fn ends_with_a_reason(lines: &[Arc<Line>]) -> bool {
  lines.last().is_some_and(|line| matches!(line.says, Says::End(_)))
}

fn is_the_plan_at_work(line: &Line) -> bool {
  matches!(&line.says, Says::Plan(plan) if plan.works)
}

struct Stands<'s> {
  live: Option<&'s Thinking>,
  folds: Option<f32>,
  held: &'s Held,
  beside: &'s [u64],
  at_work: &'s [Arc<Line>],
  is_unfolded: bool,
  works: bool,
}

/// The row under a message or a reply stands in the space that is there anyway, and below the last line there is room for
/// it while its turn goes on, so that nothing has to move when it comes.
fn items(
  lines: &[Arc<Line>],
  abouts: &[f32],
  stands: &Stands,
  is_open: impl Fn(&Thinking) -> bool,
  is_folded: impl Fn(&Line) -> bool,
) -> Vec<Item> {
  let words = |thought: &Thinking, head, is_open: bool| {
    let first = thought.first;
    let parts = Thought::parts_of(&thought.words).take_while(move |_| is_open);
    let parts = parts.enumerate().map(move |(part, words)| Item::Thought {
      first,
      part,
      above: above_part(part),
      below: 0.0,
      head,
      about: about_text(words).into(),
    });
    parts.collect::<Vec<_>>()
  };
  // Of those that are folded into these lines, what one has opened or still reads stays where it is.
  let Held(held) = stands.held;
  let shown = |lines: &[Arc<Line>], is_folded: &dyn Fn() -> bool, head| {
    let own = stands.beside.iter();
    let own = own.filter_map(|first| Some((*first, line_of_thought(lines, *first)?)));
    let own = own.filter(|_| is_folded());
    let own = own.map(|(first, line)| {
      let own = Item::Line {
        line: line.clone(),
        at: 0,
        above: BETWEEN_PARTS,
        below: 0.0,
        head,
        beside: None,
        about: about(&line.says).into(),
      };
      let words = thought_in(line, first).map(|thought| words(thought, head, is_open(thought)));
      (first, [own].into_iter().chain(words.into_iter().flatten()).collect())
    });
    let read = held.iter().filter(|held| !stands.beside.contains(&held.first));
    let read = read.filter(|held| line_of_thought(lines, held.first).is_some());
    let mut all: Vec<(u64, Vec<Item>)> = own
      .chain(read.map(|held| (held.first, words(held, head, true))))
      .collect();
    all.sort_by_key(|(first, _)| *first);
    all
  };
  let mut items = Vec::with_capacity(lines.len() + 2);
  let mut reply: Option<Reply> = None;
  let (mut woken_before, mut mail_before) = (false, false);
  let mut ends_with_what_is_told_next = false;
  let mut behind = 0;
  for (at, line) in lines.iter().enumerate() {
    let begins = matches!(line.says, Says::You { .. } | Says::OwnMessage(_) | Says::Agent { .. });
    let is_woken = matches!(line.says, Says::Woken(_));
    let is_block = begins
      || is_woken
      || matches!(
        line.says,
        Says::FromScript {
          showed: Showed::Sent(_),
          ..
        } | Says::GoesOnFrom { .. }
      )
      || matches!(&line.says, Says::Compacts(compacts) if !compacts.in_turn);
    let goes_on = reply.as_ref().and_then(Reply::agent_that_goes_on);
    let is_told_in_the_turn = goes_on.is_some_and(|agent| is_told_to(line, agent));
    if is_block {
      let reply = reply.take().filter(|reply| !reply.has_its_row);
      items.extend(reply.and_then(|reply| reply.row_below()));
    }
    let above = match items.last() {
      None => Space::Xl.px(),
      Some(_) if mail_before && is_block => BETWEEN_BLOCKS,
      Some(_) if woken_before && matches!(line.says, Says::Agent { .. }) => Space::Lg.px(),
      Some(_) if woken_before && is_woken && !begins_with_mail(line) => Space::Sm.px(),
      Some(item) if is_block => item.below_its_row().unwrap_or(match &line.says {
        // The reply above it goes on, so it has no row that the room would be for.
        Says::OwnMessage(own) if own.is_meanwhile => BETWEEN_PARTS,
        Says::You { is_meanwhile: true, .. } if goes_on.is_some() => BETWEEN_PARTS,
        Says::Woken(_) if is_told_in_the_turn => BETWEEN_PARTS,
        _ => BETWEEN_BLOCKS,
      }),
      Some(_) => BETWEEN_PARTS,
    };
    match (&line.says, reply.as_mut()) {
      (Says::Agent { .. }, _) => {
        reply = Some(Reply {
          byline: line,
          words: None,
          has_its_row: false,
        });
      }
      (Says::Text(_), Some(reply)) => reply.words = Some(line),
      _ => {}
    }
    let head = match &reply {
      Some(reply) => Some(reply.byline.key),
      None => begins.then_some(line.key),
    };
    if let Says::Thought(thought) = &line.says {
      let mut before = shown(stands.at_work, &|| !stands.is_unfolded, head);
      before.retain(|(first, _)| (behind..thought.first).contains(first));
      items.extend(before.into_iter().flat_map(|(_, items)| items));
      behind = thought.first;
    }
    let line_comes_later = matches!(&line.says, Says::Thought(of) if held.iter().any(|held| held.first == of.first));
    let mut beside = None;
    let above = match line.says {
      // Its button is higher than the line at work was, and reaches as far above and below.
      Says::End(_) => {
        if let Some(reply) = &mut reply {
          beside = reply.under();
          reply.has_its_row = true;
        }
        above - ABOVE_A_BUTTON
      }
      _ => above,
    };
    if !line_comes_later {
      items.push(Item::Line {
        line: line.clone(),
        at,
        above,
        below: 0.0,
        head,
        beside,
        about: abouts[at].into(),
      });
    }
    if let Says::Thought(thought) = &line.says {
      items.extend(words(thought, head, line_comes_later || is_open(thought)));
    } else {
      let shown = shown(std::slice::from_ref(line), &|| is_folded(line), head);
      items.extend(shown.into_iter().flat_map(|(_, items)| items));
    }
    if let Says::OwnMessage(own) = &line.says {
      items.push(Item::Under {
        above: Space::Sm.px(),
        under: Under {
          head: line.clone(),
          words: Some(line.clone()),
          at: own.at_in_ms,
        },
      });
    }
    (woken_before, mail_before) = (is_woken, ends_with_mail(line));
    ends_with_what_is_told_next = is_told_in_the_turn && matches!(line.key, Key::Untold(_));
  }
  let head = reply.as_ref().map(|reply| reply.byline.key);
  let is_named = reply.is_some();
  let reply = reply.filter(|reply| !reply.has_its_row);
  items.extend(reply.and_then(|reply| reply.row_below()));
  let mut read = shown(stands.at_work, &|| !stands.is_unfolded, head);
  read.retain(|(first, _)| *first >= behind);
  let plan = items.pop_if(|item| stands.works && matches!(item, Item::Line { line, .. } if is_the_plan_at_work(line)));
  items.extend(read.into_iter().flat_map(|(_, items)| items));
  if let Some(live) = stands.live {
    items.extend(words(live, head, is_open(live)));
    let first = live.first;
    items.extend(stands.folds.map(|high| Item::FoldsAboveTheWork {
      first,
      head,
      high,
      below: 0.0,
    }));
  }
  items.extend(plan);
  // The name of the agent comes above the line, which is not to move for that.
  let above = match items.last() {
    _ if is_named => BETWEEN_PARTS,
    None => Space::Xl.px() + ROW_OF_A_STEP,
    Some(Item::Line { .. }) if ends_with_what_is_told_next => Space::Lg.px() + BYLINE + BETWEEN_PARTS,
    Some(item) => item.below_its_row().unwrap_or(BETWEEN_BLOCKS) + ROW_OF_A_STEP,
  };
  items.extend(stands.works.then_some(Item::AtWork { above, head }));
  let below = match items.last() {
    Some(Item::AtWork { .. }) => BELOW_THE_WORK,
    Some(Item::Line { line, .. }) if matches!(line.says, Says::End(_)) => BELOW_THE_WORK - ABOVE_A_BUTTON,
    Some(Item::Line { line, .. }) if is_in_place_of_the_work(line) => BELOW_THE_WORK,
    item => item.and_then(Item::below_its_row).unwrap_or(BETWEEN_BLOCKS),
  };
  items.push(Item::Bottom(below));
  items
}

fn is_told_to(line: &Line, agent: &str) -> bool {
  let Says::Woken(woken) = &line.says else {
    return false;
  };
  let waits_for_another = woken.waits_for.as_deref().is_some_and(|other| other != agent);
  !begins_with_mail(line) && !waits_for_another && woken.untold.is_none()
}

fn begins_with_mail(line: &Line) -> bool {
  matches!(&line.says, Says::Woken(woken) if matches!(woken.by.first(), Some(WokenBy::Mail(_))))
}

fn ends_with_mail(line: &Line) -> bool {
  matches!(&line.says, Says::Woken(woken) if matches!(woken.by.last(), Some(WokenBy::Mail(_))))
}

fn is_in_place_of_the_work(line: &Line) -> bool {
  match &line.says {
    Says::Unanswered(_) | Says::SumsUp { .. } => true,
    Says::Compacts(compacts) => compacts.in_turn && compacts.end.is_none(),
    _ => false,
  }
}

/// Of one that is over, that goes on, or that waits to be folded.
pub fn thought_of(of: &TranscriptProps, first: u64) -> Option<Thinking> {
  let (lines, live, Held(held)) = (of.lines(), of.chat.thinking.get(), held(&of.chat).get());
  let held = held.iter().chain(&live).find(|thought| thought.first == first);
  let in_lines = || lines.iter().rev().find_map(|line| thought_in(line, first).cloned());
  let at_work = || {
    let work = of.work()?;
    work.made.lines.iter().find_map(|line| thought_in(line, first).cloned())
  };
  held.cloned().or_else(in_lines).or_else(at_work)
}

struct Reply<'l> {
  byline: &'l Arc<Line>,
  words: Option<&'l Arc<Line>>,
  has_its_row: bool,
}

impl<'l> Reply<'l> {
  fn agent_that_goes_on(&self) -> Option<&'l str> {
    match &self.byline.says {
      Says::Agent { by, ended: None, .. } => Some(&by.agent),
      _ => None,
    }
  }

  fn row_below(&self) -> Option<Item> {
    Some(Item::Under {
      above: BETWEEN_PARTS,
      under: self.under()?,
    })
  }

  fn under(&self) -> Option<Under> {
    let Says::Agent { ended, .. } = self.byline.says else {
      return None;
    };
    Some(Under {
      head: self.byline.clone(),
      words: self.words.cloned(),
      at: ended?,
    })
  }
}

/// Behind the last text only the plan can stand while the text goes on, and what no agent has been told of yet.
fn growing(lines: &[Arc<Line>]) -> Option<Key> {
  let stands_behind = |line: &Line| matches!((&line.says, line.key), (Says::Plan(_), _) | (_, Key::Untold(_)));
  let last = lines.iter().rev().find(|line| !stands_behind(line))?;
  matches!(last.says, Says::Text(_)).then_some(last.key)
}

pub struct Lines {
  of: TranscriptProps,
  reading: Reading,
  items: Memo<Arc<Vec<Item>>>,
  shown: Mutex<Arc<Vec<Item>>>,
  growing: Memo<Option<Key>>,
  on_press: OnPress,
  on_waiting: simpleharness_ui::waiting::OnPress,
  on_end: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Lines {
  type Props = TranscriptProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, of) = (Desk::of(ctx), ctx.props::<TranscriptProps>().clone());
    let reading = reading_of(&of);
    reading.comes_back();
    reading.hears_frames(ctx);
    ctx.provide(reading.clone());
    ctx.provide({
      let (folds, opens) = (reading.clone(), reading.clone());
      HoldsStill::with(move |button| folds.stays(button, true), move || opens.opens_below())
    });
    let pointed = Pointed::new(ctx);
    ctx.provide(pointed);
    let standing = Standing::new(ctx, &desk, &of);
    ctx.provide(standing);
    let items = {
      let of = of.clone();
      let works = {
        let of = of.clone();
        ctx.memo(move || of.work().is_some())
      };
      let room_above = reading.room_above().clone();
      let (estimates, reading) = (Mutex::new(Estimates::default()), reading.clone());
      let (changes, theme) = (Mutex::new(Changes::default()), ctx.app_ref().theme().clone());
      ctx.memo(move || {
        let (lines, works) = (of.lines(), works.get());
        let abouts = lock(&estimates).of(&lines);
        let mut items = match of.helper {
          None => {
            thought::hears_changes(&of.chat);
            let (live, held, Beside(beside)) = (of.chat.thinking.get(), held(&of.chat).get(), beside(&of.chat).get());
            // Else each step would lay out all lines anew.
            let has_any = !held.0.is_empty() || !beside.is_empty();
            let work = has_any.then(|| of.work()).flatten();
            let stands = Stands {
              live: live.as_ref(),
              folds: live
                .as_ref()
                .and_then(|live| thought::folds_above_the_work(&of.chat, live.first)),
              held: &held,
              beside: &beside,
              at_work: work.as_ref().map_or(&[], |work| &work.made.lines),
              is_unfolded: work.as_ref().is_some_and(|work| is_unfolded(&of.chat, None, work)),
              works,
            };
            let is_folded = |line: &Line| of.chat.fold(line.key).get_untracked() != Fold::Open;
            let mut items = items(
              &lines,
              &abouts,
              &stands,
              |thought| thought::is_open(&of.chat, thought),
              is_folded,
            );
            let (waiting, asked) = (of.chat.waiting.get(), of.chat.asked_back.get());
            let unread = waiting.iter().filter(|row| row.goes == Goes::Unread);
            let held = of.chat.held.get();
            items.extend(unread.map(|row| Item::Unread(row.clone(), asked.contains(&row.number), held.clone())));
            // What stands in the room between two blocks has taken it, and the box is to be as far from that.
            let more = match items.last() {
              Some(Item::Bottom(below)) if *below >= BETWEEN_BLOCKS => 0.0,
              _ => BETWEEN_BLOCKS - BELOW_UNREAD,
            };
            items.push(Item::RoomBehindTheBox { more });
            items
          }
          Some(_) => items_of_helper(&lines, &abouts, works),
        };
        has_room_below_the_lines(&mut items);
        lock(&changes).follow(&of.chat, &reading, &theme, &mut items);
        let above = room_above.get();
        if above > 0.0 {
          items.insert(0, Item::RoomAbove(above));
        }
        reading.heights(|heights| items.iter_mut().for_each(|item| item.is_measured(heights)));
        Arc::new(items)
      })
    };
    let growing = {
      let of = of.clone();
      ctx.memo(move || {
        let (lines, goes_on) = (of.lines(), of.goes_on());
        let is_over = of
          .work()
          .is_some_and(|work| (work.made.steps > 0 || !work.running.is_empty()) && work.does != Does::Writes);
        growing(&lines).filter(|_| goes_on && !is_over)
      })
    };
    if of.helper.is_none() {
      thought::folds_when_over(ctx, &of.chat, &reading);
      let reading = reading.clone();
      ctx.watch(&of.chat.sending, move |is_sending| {
        if *is_sending {
          reading.to_the_end();
        }
      });
    }
    let on_waiting = crate::chat::waiting::on_waiting(desk.clone(), of.chat.clone());
    let on_press = leads_there(desk, of.chat.clone(), of.helper);
    let on_end = {
      let (reading, focus) = (reading.clone(), ctx.focus_handle());
      let theme = ctx.app_ref().theme().clone();
      Arc::new(move || {
        reading.glides_to_the_end(!theme.reduced_motion());
        // The button goes then.
        focus.focus(&reading.scrolled().region);
      })
    };
    Self {
      of,
      reading,
      items,
      shown: Mutex::default(),
      growing,
      on_press,
      on_waiting,
      on_end,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (estimated, scrolls) = (self.reading.clone(), self.reading.clone());
    let row = RowProps {
      of: self.of.clone(),
      item: Item::Bottom(0.0),
      reading: self.reading.clone(),
      growing: self.growing.clone(),
      on_press: self.on_press.clone(),
      on_waiting: self.on_waiting.clone(),
    };
    let items = self.items.get();
    self.keeps_what_is_in_view(&items);
    let list = self
      .reading
      .list(ctx, &items)
      .estimate_height(move |item| item.about(&estimated))
      .on_scroll(move |_: ScrollEvent| scrolls.stops_gliding())
      .width(ALL)
      .flex(1.0)
      .mount_keyed::<LineRow, _, _, _>(Item::name, move |item| RowProps {
        item: item.clone(),
        ..row.clone()
      });
    let words = Words::of(ctx);
    let (id, name) = match self.of.helper {
      None => ("lines".to_owned(), words.t("transcript.lines")),
      Some(helper) => (format!("lines-of-{helper}"), words.t("transcript.lines_of_helper")),
    };
    let end = ToTheEndProps {
      id: format!("{id}-end").into(),
      of: self.of.clone(),
      reading: self.reading.clone(),
      on_press: self.on_end.clone(),
    };
    let (theme, reading) = (ctx.app_ref().theme().clone(), self.reading.clone());
    let to_the_end = move |_| reading.glides_to_the_end(!theme.reduced_motion());
    let (pressed, typed) = (self.reading.clone(), self.reading.clone());
    let column = Column::new()
      .on_mouse_down_passive(move |_: MouseEvent| pressed.stops_gliding())
      .on_key_down(move |event: KeyboardEvent| {
        if event.key != "End" {
          typed.stops_gliding();
        }
      });
    let region = self.reading.scrolled().around_with_end(column, &name, to_the_end);
    Stack::new()
      .size(ALL, ALL)
      .stack_align(StackAlignment::BottomCenter)
      .child(region.id(id).size(ALL, ALL).child(list))
      .child(ctx.mount_keyed::<ToTheEnd>("end", end))
      .child(ctx.mount_keyed::<GoesWithTheWheel>("wheel", self.reading.clone()))
  }

  fn after_layout(&self) {
    self.reading.settle();
  }
}

impl Lines {
  /// lurq keeps the topmost row in its place, but none of the others where that one is gone.
  fn keeps_what_is_in_view(&self, items: &Arc<Vec<Item>>) {
    let before = std::mem::replace(&mut *lock(&self.shown), items.clone());
    if Arc::ptr_eq(&before, items) {
      return;
    }
    let in_view = self.reading.rows_in_view();
    if in_view.is_empty() {
      return;
    }
    let places: HashMap<_, _> = items.iter().enumerate().map(|(at, item)| (item.name(), at)).collect();
    let mut rows = in_view.into_iter().enumerate();
    let left = rows.find_map(|(number, row)| Some((number, *places.get(&row.name)?, row)));
    let Some((number, at, mut row)) = left else { return };
    // What one reads stays, and not the edge of its row, which moves with the room that is lent.
    let was_at = before.iter().position(|item| item.name() == row.name);
    let lent = was_at.map_or(0.0, |was_at| {
      lent_to_the_row_before(items, at) - lent_to_the_row_before(&before, was_at)
    });
    row.below_the_edge += lent;
    // Unless lurq is asked to go there, it puts the edge back.
    if number > 0 || lent != 0.0 {
      let top = items[..at].iter().map(|item| item.height(&self.reading)).sum();
      self.reading.goes_to(&row, top);
    }
    self.reading.keeps_in_place(row);
  }
}

/// By itself, so that a wheel that turns over what covers the lines renders nothing else.
struct GoesWithTheWheel {
  mark: ElementRef,
  _watches: RectObserver,
}

impl Component for GoesWithTheWheel {
  type Props = Reading;

  fn create(_: &mut Ctx) -> Self {
    let mark = ElementRef::new();
    let watches = mark.add_rect_observer_before_paint(|_| {});
    Self {
      mark,
      _watches: watches,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let reading = ctx.props::<Reading>().clone();
    reading.goes_with_the_wheel(ctx);
    // lurq lays a frame out again before it paints it only if something that is watched has changed.
    let wide = if reading.placed().get() % 2 == 1 { 1.0 } else { 2.0 };
    Column::new().size(wide, 0.0).ref_element(self.mark.clone())
  }
}
