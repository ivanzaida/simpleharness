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

use super::acts::Standing;
use super::end::{ToTheEnd, ToTheEndProps};
use super::reading::Reading;
use super::row::{LineRow, OnPress, ROW, RowProps, about, about_text, leads_there};
use super::under::{BETWEEN_BLOCKS, Part, Pointed, ROW_BELOW, Under};
use super::{ALL, TranscriptProps, reading_of};
use crate::chat::step::thought;
use crate::desk::Desk;
use crate::story::{Key, Line, Says, Showed, Thinking};

pub const BELOW_UNREAD: f32 = Space::Sm.px();

#[derive(Clone)]
pub enum Item {
  Line {
    line: Arc<Line>,
    at: usize,
    above: f32,
    head: Option<Key>,
  },
  LiveThought {
    first: u64,
    head: Option<Key>,
  },
  Thought {
    first: u64,
    part: usize,
    head: Option<Key>,
    about: f32,
  },
  Under(Under),
  Unread(Arc<Waiting>, bool),
  Bottom(f32),
  RoomBehindTheBox {
    more: f32,
  },
}

impl Item {
  pub fn key(&self) -> Option<Key> {
    match self {
      Self::Line { line, .. } => Some(line.key),
      // The same as that of its line once it is done, so that the row stays.
      Self::LiveThought { first, .. } => Some(Key::Entry(*first)),
      Self::Thought { first, part, .. } => Some(Key::Thought(*first, *part)),
      Self::Under(_) | Self::Unread(..) | Self::Bottom(_) | Self::RoomBehindTheBox { .. } => None,
    }
  }

  pub fn part(&self) -> Option<Part> {
    match self {
      Self::Line { head, .. } | Self::LiveThought { head, .. } | Self::Thought { head, .. } => {
        head.map(|of| Part { of, line: self.key() })
      }
      Self::Under(under) => Some(Part {
        of: under.head.key,
        line: None,
      }),
      Self::Unread(..) | Self::Bottom(_) | Self::RoomBehindTheBox { .. } => None,
    }
  }

  fn has_its_row(&self) -> bool {
    match self {
      Self::Line { line, .. } => matches!(line.says, Says::You { .. }),
      Self::Under(_) | Self::Unread(..) => true,
      Self::LiveThought { .. } | Self::Thought { .. } | Self::Bottom(_) | Self::RoomBehindTheBox { .. } => false,
    }
  }

  fn name(&self) -> String {
    match self {
      Self::Line { line, .. } => line.key.to_string(),
      Self::LiveThought { first, .. } => Key::Entry(*first).to_string(),
      Self::Thought { first, part, .. } => Key::Thought(*first, *part).to_string(),
      Self::Under(under) => under.id(),
      Self::Unread(row, _) => format!("unread-{}", row.number),
      Self::Bottom(_) => "bottom".to_owned(),
      Self::RoomBehindTheBox { .. } => "covered".to_owned(),
    }
  }

  fn height(&self, reading: &Reading) -> f32 {
    match self {
      Self::Line { line, above, .. } => {
        let known = reading.height(line.key);
        known.unwrap_or_else(|| above + about(&line.says))
      }
      Self::LiveThought { first, .. } => {
        let known = reading.height(Key::Entry(*first));
        known.unwrap_or(Space::Sm.px() + ROW)
      }
      Self::Thought { first, part, about, .. } => {
        let known = reading.height(Key::Thought(*first, *part));
        known.unwrap_or_else(|| above_part(*part) + about)
      }
      Self::Under(_) => ROW_BELOW,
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
      (Self::Under(one), Self::Under(two)) => one == two,
      (Self::Unread(a, asking), Self::Unread(b, other)) => a == b && asking == other,
      (Self::Bottom(one), Self::Bottom(two))
      | (Self::RoomBehindTheBox { more: one }, Self::RoomBehindTheBox { more: two }) => one == two,
      (
        Self::Line { line, above, head, .. },
        Self::Line {
          line: other,
          above: other_above,
          head: other_head,
          ..
        },
      ) => (line.key, above, head) == (other.key, other_above, other_head),
      (Self::LiveThought { head, .. }, Self::LiveThought { head: other_head, .. })
      | (Self::Thought { head, .. }, Self::Thought { head: other_head, .. }) => {
        (self.key(), head) == (other.key(), other_head)
      }
      _ => false,
    }
  }
}

fn items_of_helper(lines: &[Arc<Line>]) -> Vec<Item> {
  let rows = lines.iter().enumerate().map(|(at, line)| Item::Line {
    line: line.clone(),
    at,
    above: match &line.says {
      _ if at == 0 => Space::Md.px(),
      Says::You { .. } | Says::Agent { .. } | Says::Task(_) => Space::Md.px(),
      _ => Space::Sm.px(),
    },
    head: None,
  });
  rows.chain([Item::Bottom(BETWEEN_BLOCKS)]).collect()
}

/// The row under a message or a reply stands in the space that is there anyway, and below the last line there is room for
/// it while its turn goes on, so that nothing has to move when it comes.
fn items(lines: &[Arc<Line>], live: Option<&Thinking>, is_open: impl Fn(&Thinking) -> bool) -> Vec<Item> {
  let words = |thought: &Thinking, head| {
    let (first, is_open) = (thought.first, is_open(thought));
    let parts = Thought::parts_of(&thought.words).take_while(move |_| is_open);
    let parts = parts.enumerate().map(move |(part, words)| Item::Thought {
      first,
      part,
      head,
      about: about_text(words),
    });
    parts.collect::<Vec<_>>()
  };
  let mut items = Vec::with_capacity(lines.len() + 1);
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
      items.extend(reply.take().and_then(|reply| reply.under()));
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
        });
      }
      (Says::Text(_), Some(reply)) => reply.words = Some(line),
      _ => {}
    }
    let head = match &reply {
      Some(reply) => Some(reply.byline.key),
      None => begins.then_some(line.key),
    };
    items.push(Item::Line {
      line: line.clone(),
      at,
      above,
      head,
    });
    if let Says::Thought(thought) = &line.says {
      items.extend(words(thought, head));
    }
    if let Says::OwnMessage(own) = &line.says {
      items.push(Item::Under(Under {
        head: line.clone(),
        words: Some(line.clone()),
        at: own.at_in_ms,
      }));
    }
    woken_before = is_woken;
  }
  let is_there = |key: Key| lines.iter().rev().any(|line| line.key == key);
  if let Some(live) = live.filter(|live| !is_there(Key::Entry(live.first))) {
    let head = reply.as_ref().map(|reply| reply.byline.key);
    items.push(Item::LiveThought {
      first: live.first,
      head,
    });
    items.extend(words(live, head));
  }
  items.extend(reply.and_then(|reply| reply.under()));
  let room = match items.last() {
    Some(item) if item.has_its_row() => 0.0,
    _ => ROW_BELOW,
  };
  items.push(Item::Bottom(room + Space::Sm.px()));
  items
}

struct Reply<'l> {
  byline: &'l Arc<Line>,
  words: Option<&'l Arc<Line>>,
}

impl Reply<'_> {
  fn under(&self) -> Option<Item> {
    let Says::Agent { ended, .. } = self.byline.says else {
      return None;
    };
    Some(Item::Under(Under {
      head: self.byline.clone(),
      words: self.words.cloned(),
      at: ended?,
    }))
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
      let (of, clock) = (of.clone(), desk.clock.clone());
      ctx.memo(move || {
        let lines = of.lines();
        Arc::new(match of.helper {
          None => {
            let live = thought::live(&of.chat, &clock);
            let mut items = items(&lines, live.as_ref(), |thought| thought::is_open(&of.chat, thought));
            let (waiting, asked) = (of.chat.waiting.get(), of.chat.asked_back.get());
            let unread = waiting.iter().filter(|row| row.goes == Goes::Unread);
            items.extend(unread.map(|row| Item::Unread(row.clone(), asked.contains(&row.number))));
            let more = match items.last() {
              Some(Item::Unread(..)) => BETWEEN_BLOCKS - BELOW_UNREAD,
              _ => 0.0,
            };
            items.push(Item::RoomBehindTheBox { more });
            items
          }
          Some(_) => items_of_helper(&lines),
        })
      })
    };
    let growing = {
      let of = of.clone();
      ctx.memo(move || {
        let (lines, goes_on) = (of.lines(), of.goes_on());
        growing(&lines).filter(|_| goes_on)
      })
    };
    if of.helper.is_none() {
      thought::waits_for_gaps(ctx, &desk, &of.chat);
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
