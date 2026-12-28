use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::ScrollEvent;
use lurq::components::{Column, Stack};
use lurq::core::{Memo, Signal};
use lurq::layout::StackAlignment;
use lurq::node::Element;
use lurq::node::padding::Padding;
use simpleharness_link::chat::{Goes, Waiting};
use simpleharness_ui::chat::to_the_end;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::theme::Space;

use super::acts::Standing;
use super::reading::Reading;
use super::row::{LineRow, OnPress, RowProps, about, leads_there};
use super::under::{BETWEEN_BLOCKS, Part, Pointed, ROW_BELOW, Under};
use super::{ALL, TranscriptProps};
use crate::desk::Desk;
use crate::known::lock;
use crate::story::{Key, Line, Says, Showed};

#[derive(Clone)]
pub enum Item {
  Line {
    line: Arc<Line>,
    at: usize,
    above: f32,
    head: Option<Key>,
  },
  Under(Under),
  Unread(Arc<Waiting>, bool),
  Bottom(f32),
}

impl Item {
  pub fn key(&self) -> Option<Key> {
    match self {
      Self::Line { line, .. } => Some(line.key),
      Self::Under(_) | Self::Unread(..) | Self::Bottom(_) => None,
    }
  }

  pub fn part(&self) -> Option<Part> {
    match self {
      Self::Line { line, head, .. } => head.map(|of| Part {
        of,
        line: Some(line.key),
      }),
      Self::Under(under) => Some(Part {
        of: under.head.key,
        line: None,
      }),
      Self::Unread(..) | Self::Bottom(_) => None,
    }
  }

  fn has_its_row(&self) -> bool {
    match self {
      Self::Line { line, .. } => matches!(line.says, Says::You { .. }),
      Self::Under(_) | Self::Unread(..) => true,
      Self::Bottom(_) => false,
    }
  }

  fn stands(&self) -> Option<(Key, f32, Option<Key>)> {
    match self {
      Self::Line { line, above, head, .. } => Some((line.key, *above, *head)),
      Self::Under(_) | Self::Unread(..) | Self::Bottom(_) => None,
    }
  }

  fn name(&self) -> String {
    match self {
      Self::Line { line, .. } => line.key.to_string(),
      Self::Under(under) => under.id(),
      Self::Unread(row, _) => format!("unread-{}", row.number),
      Self::Bottom(_) => "bottom".to_owned(),
    }
  }

  fn height(&self, reading: &Reading) -> f32 {
    match self {
      Self::Line { line, above, .. } => {
        let known = reading.height(line.key);
        known.unwrap_or_else(|| above + about(&line.says))
      }
      Self::Under(_) => ROW_BELOW,
      Self::Unread(..) => BETWEEN_BLOCKS + ROW_BELOW,
      Self::Bottom(height) => *height,
    }
  }
}

/// A row finds its line by itself, so that a further piece of a text is no other list.
impl PartialEq for Item {
  fn eq(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::Under(one), Self::Under(two)) => one == two,
      (Self::Unread(a, asking), Self::Unread(b, other)) => a == b && asking == other,
      (Self::Bottom(one), Self::Bottom(two)) => one == two,
      (Self::Line { .. }, Self::Line { .. }) => self.stands() == other.stands(),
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
  rows.chain([Item::Bottom(Space::Md.px())]).collect()
}

/// The row under a message or a reply stands in the space that is there anyway, and below the last line there is room for
/// it while its turn goes on, so that nothing has to move when it comes.
fn items(lines: &[Arc<Line>]) -> Vec<Item> {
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
          | Says::Compacts(_)
      );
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
    if let Says::OwnMessage(own) = &line.says {
      items.push(Item::Under(Under {
        head: line.clone(),
        words: Some(line.clone()),
        at: own.at_in_ms,
      }));
    }
    woken_before = is_woken;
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
    let whose = of.helper.map_or(Key::Entry(0), |helper| Key::Several(helper.into()));
    let reading = of.chat.own::<Reading>(whose).get_untracked();
    reading.comes_back();
    ctx.provide(reading.clone());
    let pointed = Pointed::new(ctx);
    ctx.provide(pointed);
    let standing = Standing::new(ctx, &desk, &of);
    ctx.provide(standing);
    let items = {
      let of = of.clone();
      ctx.memo(move || {
        let lines = of.lines();
        Arc::new(match of.helper {
          None => {
            let mut items = items(&lines);
            let (waiting, asked) = (of.chat.waiting.get(), of.chat.asked_back.get());
            let unread = waiting.iter().filter(|row| row.goes == Goes::Unread);
            items.extend(unread.map(|row| Item::Unread(row.clone(), asked.contains(&row.number))));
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
      reading: self.reading.clone(),
      on_press: self.on_end.clone(),
    };
    let region = self.reading.scrolled().around(Column::new(), &name);
    Stack::new()
      .size(ALL, ALL)
      .stack_align(StackAlignment::BottomCenter)
      .child(region.id(id).size(ALL, ALL).child(list))
      .child(ctx.mount_keyed::<ToTheEnd>("end", end))
  }

  fn after_layout(&self) {
    self.reading.settle();
  }
}

#[derive(Clone)]
struct ToTheEndProps {
  id: Arc<str>,
  reading: Reading,
  on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for ToTheEndProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.reading) == (&other.id, &other.reading) && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct ToTheEnd {
  turned_to: Arc<Mutex<Option<f32>>>,
  turns: Signal<u64>,
}

impl Component for ToTheEnd {
  type Props = ToTheEndProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      turned_to: Arc::default(),
      turns: ctx.signal(0),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ToTheEndProps { id, reading, on_press } = ctx.props::<ToTheEndProps>().clone();
    self.turns.get();
    let turned_to = lock(&self.turned_to).take();
    if !reading.is_away().get() {
      return Column::new();
    }
    let goes = Keys::of(ctx).presses().once(&id, move || on_press());
    let button = to_the_end(&Words::of(ctx)).id(&*id).on_click(goes);
    let scroll = reading.scrolled().scroll.clone();
    if let Some(to) = turned_to {
      ctx.scroll_state_to(&scroll, 0.0, to);
    }
    let (turned_to, turns) = (self.turned_to.clone(), self.turns.clone());
    // It lies over the lines and not within them, so they would not hear a wheel that turns here.
    let hands_on = move |event: ScrollEvent| {
      if event.notched {
        let mut to = lock(&turned_to);
        *to = Some(to.unwrap_or(scroll.scroll_target().1) - event.delta_y);
        drop(to);
        turns.update(|turns| *turns += 1);
      } else {
        scroll.scroll_by(0.0, -event.delta_y);
      }
      event.prevent_default();
    };
    // Its shadow reaches further than it does.
    Column::new()
      .overflow_visible()
      .on_wheel(hands_on)
      .padding(Padding::new().bottom(Space::Md))
      .child(button.mount(ctx))
  }
}
