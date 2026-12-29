use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Stack};
use lurq::core::Memo;
use lurq::layout::StackAlignment;
use lurq::node::Element;
use simpleharness_link::chat::{Goes, Waiting};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::Thought;
use simpleharness_ui::theme::Space;
use simpleharness_ui::waiting::Holds;

use super::acts::Standing;
use super::end::{ToTheEnd, ToTheEndProps};
use super::reading::Reading;
use super::row::{LineRow, OnPress, ROW, ROW_OF_A_STEP, RowProps, about, about_text, leads_there};
use super::under::{BETWEEN_BLOCKS, Part, Pointed, ROW_BELOW, Under};
use super::{ALL, TranscriptProps, reading_of};
use crate::chat::step::thought::{self, Held, held};
use crate::desk::Desk;
use crate::story::{Does, Key, Line, Says, Showed, Thinking, thought_in};

pub const BELOW_UNREAD: f32 = Space::Sm.px();

#[derive(Clone)]
pub enum Item {
  Line {
    line: Arc<Line>,
    at: usize,
    above: f32,
    head: Option<Key>,
    beside: Option<Under>,
  },
  AtWork {
    above: f32,
    head: Option<Key>,
  },
  Thought {
    first: u64,
    part: usize,
    head: Option<Key>,
    about: f32,
  },
  Under {
    under: Under,
    room: f32,
  },
  Unread(Arc<Waiting>, bool, Option<Holds>),
  Bottom(f32),
  RoomBehindTheBox {
    more: f32,
  },
}

impl Item {
  pub fn key(&self) -> Option<Key> {
    match self {
      Self::Line { line, .. } => Some(line.row()),
      Self::AtWork { .. } => Some(Key::AtWork),
      Self::Thought { first, part, .. } => Some(Key::Thought(*first, *part)),
      Self::Under { .. } | Self::Unread(..) | Self::Bottom(_) | Self::RoomBehindTheBox { .. } => None,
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
      Self::Unread(..) | Self::Bottom(_) | Self::RoomBehindTheBox { .. } => None,
    }
  }

  fn has_its_row(&self) -> bool {
    match self {
      Self::Line { line, .. } => matches!(line.says, Says::You { .. }),
      Self::Under { .. } | Self::Unread(..) => true,
      Self::AtWork { .. } | Self::Thought { .. } | Self::Bottom(_) | Self::RoomBehindTheBox { .. } => false,
    }
  }

  fn name(&self) -> String {
    match self {
      Self::Line { line, .. } => line.row().to_string(),
      Self::AtWork { .. } => Key::AtWork.to_string(),
      Self::Thought { first, part, .. } => Key::Thought(*first, *part).to_string(),
      Self::Under { under, .. } => under.id(),
      Self::Unread(row, ..) => format!("unread-{}", row.number),
      Self::Bottom(_) => "bottom".to_owned(),
      Self::RoomBehindTheBox { .. } => "covered".to_owned(),
    }
  }

  fn height(&self, reading: &Reading) -> f32 {
    match self {
      Self::Line { line, above, .. } => {
        let known = reading.height(line.row());
        known.unwrap_or_else(|| above + about(&line.says))
      }
      Self::AtWork { above, .. } => reading.height(Key::AtWork).unwrap_or(above + ROW),
      Self::Thought { first, part, about, .. } => {
        let known = reading.height(Key::Thought(*first, *part));
        known.unwrap_or_else(|| above_part(*part) + about)
      }
      Self::Under { room, .. } => room + ROW_BELOW,
      Self::Unread(..) => BETWEEN_BLOCKS + ROW_BELOW,
      Self::Bottom(height) => *height,
      Self::RoomBehindTheBox { more } => more + reading.covered_below().get_untracked(),
    }
  }
}

pub fn above_part(part: usize) -> f32 {
  if part == 0 { Space::Sm.px() } else { 0.0 }
}

/// A row finds its line by itself, so that a further piece of a text is no other list.
impl PartialEq for Item {
  fn eq(&self, other: &Self) -> bool {
    match (self, other) {
      (
        Self::Under { under, room },
        Self::Under {
          under: other,
          room: other_room,
        },
      ) => (under, room) == (other, other_room),
      (Self::Unread(a, asking, held), Self::Unread(b, other, other_held)) => {
        (a, asking, held) == (b, other, other_held)
      }
      (Self::Bottom(one), Self::Bottom(two))
      | (Self::RoomBehindTheBox { more: one }, Self::RoomBehindTheBox { more: two }) => one == two,
      (
        Self::Line {
          line,
          above,
          head,
          beside,
          ..
        },
        Self::Line {
          line: other,
          above: other_above,
          head: other_head,
          beside: other_beside,
          ..
        },
      ) => (line.row(), above, head, beside) == (other.row(), other_above, other_head, other_beside),
      (
        Self::AtWork { above, head },
        Self::AtWork {
          above: other_above,
          head: other_head,
        },
      ) => (above, head) == (other_above, other_head),
      (Self::Thought { head, .. }, Self::Thought { head: other_head, .. }) => {
        (self.key(), head) == (other.key(), other_head)
      }
      _ => false,
    }
  }
}

/// The line at work is as high as what stands under a reply, with the room that is left below each of them.
const BELOW_THE_WORK: f32 = BETWEEN_BLOCKS - ROW_OF_A_STEP;
const ABOVE_A_BUTTON: f32 = Space::Xs.px();

/// The first step that is over between two texts has its line there, so that the line at work has not to move for it, nor has
/// what stands in its place at the end of the turn.
const ROOM_FOR_STEPS: f32 = ROW_OF_A_STEP;

fn room_for_steps(before: &[Arc<Line>]) -> f32 {
  let stands_beside_steps = |line: &Line| {
    matches!(
      (&line.says, line.key),
      (Says::Thought(_) | Says::Plan(_), _) | (_, Key::Untold(_))
    )
  };
  let last = before.iter().rev().find(|line| !stands_beside_steps(line));
  match last.map(|line| &line.says) {
    Some(Says::Step(step)) if step.is_joined => 0.0,
    _ => ROOM_FOR_STEPS,
  }
}

fn items_of_helper(lines: &[Arc<Line>], works: bool) -> Vec<Item> {
  let above = |at: usize| match lines.get(at).map(|line| &line.says) {
    _ if at == 0 => Space::Md.px(),
    Some(Says::You { .. } | Says::Agent { .. } | Says::Task(_)) => Space::Md.px(),
    _ => Space::Sm.px(),
  };
  let rows = lines.iter().enumerate().map(|(at, line)| Item::Line {
    line: line.clone(),
    at,
    above: match line.says {
      Says::End(_) => above(at) + room_for_steps(&lines[..at]) - ABOVE_A_BUTTON,
      _ => above(at),
    },
    head: None,
    beside: None,
  });
  let mut items: Vec<_> = rows.collect();
  let room = room_for_steps(lines);
  let below = puts_the_work(&mut items, works.then(|| (above(lines.len()) + room, None)));
  items.push(Item::Bottom(below.unwrap_or_else(|| {
    if ends_with_a_reason(lines) {
      BELOW_THE_WORK - ABOVE_A_BUTTON
    } else {
      BETWEEN_BLOCKS + room
    }
  })));
  items
}

/// Right above the plan, and else last. Tells how much room is below it, if it is the last one.
fn puts_the_work(items: &mut Vec<Item>, work: Option<(f32, Option<Key>)>) -> Option<f32> {
  let (above, head) = work?;
  let plan = items.pop_if(|item| matches!(item, Item::Line { line, .. } if is_the_plan_at_work(line)));
  let is_last = plan.is_none();
  items.push(Item::AtWork { above, head });
  items.extend(plan);
  is_last.then_some(BELOW_THE_WORK)
}

fn ends_with_a_reason(lines: &[Arc<Line>]) -> bool {
  lines.last().is_some_and(|line| matches!(line.says, Says::End(_)))
}

fn is_the_plan_at_work(line: &Line) -> bool {
  matches!(&line.says, Says::Plan(plan) if plan.works)
}

struct Stands<'s> {
  live: Option<&'s Thinking>,
  held: &'s Held,
  works: bool,
}

/// The row under a message or a reply stands in the space that is there anyway, and below the last line there is room for
/// it while its turn goes on, so that nothing has to move when it comes.
fn items(lines: &[Arc<Line>], stands: &Stands, is_open: impl Fn(&Thinking) -> bool) -> Vec<Item> {
  let words = |thought: &Thinking, head, is_open: bool| {
    let first = thought.first;
    let parts = Thought::parts_of(&thought.words).take_while(move |_| is_open);
    let parts = parts.enumerate().map(move |(part, words)| Item::Thought {
      first,
      part,
      head,
      about: about_text(words),
    });
    parts.collect::<Vec<_>>()
  };
  let mut items = Vec::with_capacity(lines.len() + 2);
  let mut reply: Option<Reply> = None;
  let mut woken_before = false;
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
    if is_block {
      let reply = reply.take().filter(|reply| !reply.has_its_row);
      items.extend(reply.and_then(|reply| reply.row_below(0.0)));
    }
    let above = match items.last() {
      None => Space::Xl.px(),
      Some(_) if woken_before && matches!(line.says, Says::Agent { .. }) => Space::Lg.px(),
      Some(_) if woken_before && is_woken => Space::Sm.px(),
      Some(item) if is_block && !item.has_its_row() => BETWEEN_BLOCKS,
      Some(_) => Space::Sm.px(),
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
    let Held(held) = stands.held;
    let held: Vec<_> = held
      .iter()
      .filter(|held| thought_in(line, held.first).is_some())
      .collect();
    let line_comes_later = !held.is_empty() && matches!(line.says, Says::Thought(_));
    let stands_for_the_work = matches!(line.says, Says::End(_)) || is_in_place_of_the_work(line);
    let above = match stands_for_the_work {
      true => above + room_for_steps(&lines[..at]),
      false => above,
    };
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
        head,
        beside,
      });
    }
    if let Says::Thought(thought) = &line.says {
      items.extend(words(thought, head, line_comes_later || is_open(thought)));
    } else {
      items.extend(held.into_iter().flat_map(|held| words(held, head, true)));
    }
    if let Says::OwnMessage(own) = &line.says {
      items.push(Item::Under {
        under: Under {
          head: line.clone(),
          words: Some(line.clone()),
          at: own.at_in_ms,
        },
        room: 0.0,
      });
    }
    woken_before = is_woken;
  }
  let head = reply.as_ref().map(|reply| reply.byline.key);
  let is_named = reply.is_some();
  // Until the next message comes, the row stands where the line at work was.
  let room = if stands.works { 0.0 } else { room_for_steps(lines) };
  // As long as a question stands there instead of the line at work, for example.
  let goes_on = reply.as_ref().is_some_and(|reply| reply.under().is_none());
  let reply = reply.filter(|reply| !reply.has_its_row);
  items.extend(reply.and_then(|reply| reply.row_below(room)));
  let plan = items.pop_if(|item| stands.works && matches!(item, Item::Line { line, .. } if is_the_plan_at_work(line)));
  if let Some(live) = stands.live {
    items.extend(words(live, head, is_open(live)));
  }
  items.extend(plan);
  // The name of the agent comes above the line, which is not to move for that.
  let above = match items.last() {
    _ if is_named => Space::Sm.px(),
    None => Space::Xl.px() + ROW_OF_A_STEP,
    Some(item) if item.has_its_row() => Space::Sm.px() + ROW_OF_A_STEP,
    Some(_) => BETWEEN_BLOCKS + ROW_OF_A_STEP,
  };
  let below = puts_the_work(&mut items, stands.works.then(|| (above + room_for_steps(lines), head)));
  let below = below.unwrap_or_else(|| match items.last() {
    Some(item) if item.has_its_row() => Space::Sm.px(),
    Some(Item::Line { line, .. }) if matches!(line.says, Says::End(_)) => BELOW_THE_WORK - ABOVE_A_BUTTON,
    Some(Item::Line { line, .. }) if is_in_place_of_the_work(line) => BELOW_THE_WORK,
    _ if goes_on => BETWEEN_BLOCKS + room,
    _ => BETWEEN_BLOCKS,
  });
  items.push(Item::Bottom(below));
  items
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
  held
    .cloned()
    .or_else(|| lines.iter().rev().find_map(|line| thought_in(line, first).cloned()))
}

struct Reply<'l> {
  byline: &'l Arc<Line>,
  words: Option<&'l Arc<Line>>,
  has_its_row: bool,
}

impl Reply<'_> {
  fn row_below(&self, room: f32) -> Option<Item> {
    Some(Item::Under {
      under: self.under()?,
      room,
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
    ctx.provide(reading.clone());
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
      ctx.memo(move || {
        let (lines, works) = (of.lines(), works.get());
        Arc::new(match of.helper {
          None => {
            thought::hears_changes(&of.chat);
            let (live, held) = (of.chat.thinking.get(), held(&of.chat).get());
            let stands = Stands {
              live: live.as_ref(),
              held: &held,
              works,
            };
            let mut items = items(&lines, &stands, |thought| thought::is_open(&of.chat, thought));
            let (waiting, asked) = (of.chat.waiting.get(), of.chat.asked_back.get());
            let unread = waiting.iter().filter(|row| row.goes == Goes::Unread);
            let held = of.chat.held.get();
            items.extend(unread.map(|row| Item::Unread(row.clone(), asked.contains(&row.number), held.clone())));
            let more = match items.last() {
              Some(Item::Unread(..)) => BETWEEN_BLOCKS - BELOW_UNREAD,
              _ => 0.0,
            };
            items.push(Item::RoomBehindTheBox { more });
            items
          }
          Some(_) => items_of_helper(&lines, works),
        })
      })
    };
    let growing = {
      let of = of.clone();
      ctx.memo(move || {
        let (lines, goes_on) = (of.lines(), of.goes_on());
        let is_over = of
          .work()
          .is_some_and(|work| !work.running.is_empty() && work.does != Does::Writes);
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
      Arc::new(move || {
        reading.to_the_end();
        // The button is gone then.
        focus.focus(&reading.scrolled().region);
      })
    };
    Self {
      of,
      reading,
      items,
      growing,
      on_press,
      on_waiting,
      on_end,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let estimated = self.reading.clone();
    let row = RowProps {
      of: self.of.clone(),
      item: Item::Bottom(0.0),
      reading: self.reading.clone(),
      growing: self.growing.clone(),
      on_press: self.on_press.clone(),
      on_waiting: self.on_waiting.clone(),
    };
    let items = self.items.get();
    let list = self
      .reading
      .list(ctx, &items)
      .estimate_height(move |item| item.height(&estimated))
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
    let region = self.reading.scrolled().around(Column::new(), &name);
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

/// By itself, so that a wheel that turns over what covers the lines renders nothing else.
struct GoesWithTheWheel;

impl Component for GoesWithTheWheel {
  type Props = Reading;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let reading = ctx.props::<Reading>().clone();
    reading.goes_with_the_wheel(ctx);
    Column::new()
  }
}
