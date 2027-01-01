use std::sync::Arc;

use lurq::app::theme::Theme;
use lurq::core::Signal;
use simpleharness_ui::motion::{LEAST, Shown};

use super::lines::{Item, lent_to_the_row_before};
use super::reading::Reading;
use super::under::BETWEEN_BLOCKS;
use crate::known::OpenChat;
use crate::story::{Key, Plan, Says};

pub struct LeavingPlan {
  pub number: u64,
  pub key: Key,
  pub plan: Plan,
  pub is_open: bool,
  pub above: f32,
  pub below: f32,
  pub from: Shown,
  pub on_gone: Arc<dyn Fn() + Send + Sync>,
  behind: Option<String>,
}

#[derive(Clone)]
struct PlanAtWork {
  key: Key,
  plan: Plan,
  above: f32,
  below: f32,
  behind: Option<String>,
}

#[derive(Default)]
struct Before {
  plan: Option<PlanAtWork>,
  text: Option<Key>,
  works: bool,
  untold: Option<BelowReply>,
}

struct BelowReply {
  reply: Key,
  room: f32,
}

pub struct Changes {
  before: Option<Before>,
  leaves: Option<Arc<LeavingPlan>>,
  gone: Signal<u64>,
  so_far: u64,
}

impl Default for Changes {
  fn default() -> Self {
    Self {
      before: None,
      leaves: None,
      gone: Signal::new(0),
      so_far: 0,
    }
  }
}

impl Changes {
  /// Comes after all rows know the room that they lend each other, for what comes and goes here has its own with it.
  pub fn follow(&mut self, chat: &OpenChat, reading: &Reading, theme: &Theme, items: &mut Vec<Item>) {
    let gone = self.gone.get();
    let mut now = Before {
      plan: plan_at_work(items),
      text: last_text(items),
      works: items.iter().rev().any(|item| matches!(item, Item::AtWork { .. })),
      untold: untold_below_its_reply(items),
    };
    let moves = !reading.is_away().get_untracked() && !theme.reduced_motion();
    if self.leaves.as_ref().is_some_and(|leaves| leaves.number <= gone) || !moves {
      self.leaves = None;
    }
    if let Some(before) = self.before.take().filter(|_| moves) {
      if let Some(text) = now.text.filter(|text| is_later(*text, before.text)) {
        reading.row_opens(text);
      }
      match (&before.plan, &now.plan) {
        (None, Some(plan)) => reading.row_opens(plan.key),
        (Some(plan), None) => self.leaves = self.leaves(chat, reading, plan, items),
        _ => {}
      }
      if let Some((name, from)) = before.untold.and_then(|untold| row_that_parts(items, &untold)) {
        reading.under_opens(name, from);
      }
      if before.works && !now.works {
        match in_place_of_the_work(items) {
          Some(name) => reading.work_goes(name),
          // It is told of its end before the lines are.
          None => now.works = true,
        }
      }
    }
    self.before = Some(now);
    if let Some(leaves) = &self.leaves {
      let at = place_of(items, leaves.behind.as_deref());
      items.insert(at, Item::LeavingPlan(leaves.clone()));
    }
  }

  fn leaves(
    &mut self,
    chat: &OpenChat,
    reading: &Reading,
    plan: &PlanAtWork,
    items: &[Item],
  ) -> Option<Arc<LeavingPlan>> {
    let high = reading.row_in_view(plan.key)?;
    if items.iter().any(|item| item.key() == Some(plan.key)) {
      reading.row_opens(plan.key);
    }
    self.so_far += 1;
    let (number, gone) = (self.so_far, self.gone.clone());
    Some(Arc::new(LeavingPlan {
      number,
      key: plan.key,
      plan: plan.plan.clone(),
      is_open: crate::chat::plan::stood_open(chat, plan.key),
      above: plan.above,
      below: plan.below,
      from: Shown {
        high,
        seen: reading.plan_seen().get().seen,
      },
      on_gone: Arc::new(move || gone.set(number)),
      behind: plan.behind.clone(),
    }))
  }
}

fn is_later(text: Key, before: Option<Key>) -> bool {
  match (text, before) {
    (Key::Entry(now), Some(Key::Entry(before))) => now > before,
    (_, before) => before.is_none(),
  }
}

fn plan_at_work(items: &[Item]) -> Option<PlanAtWork> {
  items.iter().enumerate().rev().find_map(|(at, item)| match item {
    Item::Line { line, above, below, .. } => match &line.says {
      Says::Plan(plan) if plan.works => Some(PlanAtWork {
        key: line.row(),
        plan: plan.clone(),
        above: *above,
        below: *below,
        behind: at.checked_sub(1).map(|before| items[before].name()),
      }),
      _ => None,
    },
    _ => None,
  })
}

fn last_text(items: &[Item]) -> Option<Key> {
  items.iter().rev().find_map(|item| match item {
    Item::Line { line, .. } if matches!(line.says, Says::Text(_)) => Some(line.row()),
    _ => None,
  })
}

fn untold_below_its_reply(items: &[Item]) -> Option<BelowReply> {
  items.iter().enumerate().skip(1).find_map(|(at, item)| match item {
    Item::Line { line, above, .. } if matches!(line.key, Key::Untold(_)) => Some(BelowReply {
      reply: items[at - 1].part()?.of,
      room: above + lent_to_the_row_before(items, at),
    }),
    _ => None,
  })
}

/// With how much of it was there already, as the room between the two.
fn row_that_parts(items: &[Item], before: &BelowReply) -> Option<(String, f32)> {
  let at = items.iter().rposition(|item| match item {
    Item::Under { under, .. } => under.head.key == before.reply,
    _ => false,
  })?;
  let Some(Item::Line { line, above, .. }) = items.get(at + 1) else {
    return None;
  };
  let from = before.room - lent_to_the_row_before(items, at) - above;
  let is_parted = matches!(line.says, Says::Woken(_)) && before.room < BETWEEN_BLOCKS;
  is_parted.then(|| (items[at].name(), from.max(LEAST)))
}

fn is_foot(item: &Item) -> bool {
  match item {
    Item::Line { line, .. } => matches!(line.says, Says::End(_)),
    Item::AtWork { .. } | Item::Under { .. } | Item::Unread(..) | Item::Bottom(_) | Item::RoomBehindTheBox { .. } => {
      true
    }
    Item::Thought { .. } | Item::FoldsAboveTheWork { .. } | Item::LeavingPlan(_) | Item::RoomAbove(_) => false,
  }
}

fn place_of(items: &[Item], behind: Option<&str>) -> usize {
  let own = behind.and_then(|behind| items.iter().rposition(|item| item.name() == behind));
  let at_the_foot = || items.iter().rposition(|item| !is_foot(item));
  own.or_else(at_the_foot).map_or(0, |at| at + 1)
}

fn in_place_of_the_work(items: &[Item]) -> Option<String> {
  let last = items
    .iter()
    .rev()
    .find(|item| !matches!(item, Item::Bottom(_) | Item::RoomBehindTheBox { .. }))?;
  let is_it = match last {
    Item::Under { under, .. } => matches!(under.head.says, Says::Agent { .. }),
    Item::Line { line, .. } => matches!(line.says, Says::End(_)),
    _ => false,
  };
  is_it.then(|| last.name())
}
