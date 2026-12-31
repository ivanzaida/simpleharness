use std::collections::HashSet;
use std::sync::Arc;

use simpleharness_ui::signals::set;

use crate::chat::at_work::{is_unfolded, unfolds};
use crate::chat::step::bare::{InView, was_bare};
use crate::chat::step::output::forget;
use crate::chat::step::thought::{Beside, beside, goes_beside};
use crate::known::{Fold, OpenChat};
use crate::story::{AtWork, Key, Line, Opens, Says, Step, Told, line_of_thought};

pub(crate) fn keep_open(chat: &OpenChat, told: &Told) {
  let (lines, work) = (chat.lines.get_untracked(), chat.work.get_untracked());
  let thought = chat.thinking.get_untracked().map(|thought| thought.first);
  let of = Whose { chat, helper: None };
  let now = Stands::of(&told.lines, &told.work);
  of.regroup(&Stands::of(&lines, &work), &now, thought);
  let helpers = chat.helpers.get_untracked();
  if Arc::ptr_eq(&helpers, &told.helpers) {
    return;
  }
  for next in told.helpers.iter() {
    if let Some(old) = helpers.iter().find(|old| old.number == next.number) {
      let helper = Some(next.number);
      let (old, now) = (Stands::of(&old.lines, &old.work), Stands::of(&next.lines, &next.work));
      Whose { chat, helper }.regroup(&old, &now, None);
    }
  }
}

struct Whose<'c> {
  chat: &'c OpenChat,
  helper: Option<u32>,
}

struct Stands<'s> {
  lines: &'s Arc<[Arc<Line>]>,
  work: Option<&'s Arc<AtWork>>,
}

impl<'s> Stands<'s> {
  fn of(lines: &'s Arc<[Arc<Line>]>, work: &'s Option<Arc<AtWork>>) -> Self {
    Self {
      lines,
      work: work.as_ref(),
    }
  }

  fn at_work(&self) -> &'s [Arc<Line>] {
    self.work.map_or(&[], |work| &work.made.lines)
  }
}

impl Whose<'_> {
  /// `thought` had no line yet, as the steps that ran: they can join a group at once. A thought opens no group, for with it
  /// all steps would be open that one has not opened.
  fn regroup(&self, old: &Stands, new: &Stands, thought: Option<u64>) {
    let (chat, was_at_work, at_work) = (self.chat, old.at_work(), new.at_work());
    let is_same = std::ptr::eq(was_at_work, at_work) || was_at_work.is_empty() && at_work.is_empty();
    if Arc::ptr_eq(old.lines, new.lines) && is_same {
      return;
    }
    let was_unfolded = old.work.is_some_and(|work| is_unfolded(chat, self.helper, work));
    let same = |(a, b): &(&Arc<Line>, &Arc<Line>)| Arc::ptr_eq(a, b);
    let start = old.lines.iter().zip(new.lines.iter()).take_while(same).count();
    let (gone, come) = (&old.lines[start..], &new.lines[start..]);
    let end = gone.iter().rev().zip(come.iter().rev()).take_while(same).count();
    let (gone, come) = (&gone[..gone.len() - end], &come[..come.len() - end]);
    let has_steps = |lines: &[Arc<Line>]| {
      let mut lines = lines.iter();
      lines.any(|line| matches!(line.says, Says::Step(_) | Says::Script(_)))
    };
    let leaves = old
      .work
      .filter(|old| new.work.is_none_or(|new| new.behind != old.behind));
    if let Some(work) = leaves {
      let steps = work.made.lines.iter().chain(work.running.iter());
      let Beside(stay) = beside(chat).get_untracked();
      steps.for_each(|line| fold(chat, line, &stay));
      unfolds(chat, self.helper, work, false);
    }
    let was_unfolded = was_unfolded && leaves.is_none();
    if !has_steps(come) && !has_steps(at_work) {
      return;
    }
    let seen_at_work = old.work.filter(|_| was_unfolded).into_iter();
    let seen_at_work = seen_at_work.flat_map(|work| work.made.lines.iter().chain(work.running.iter()));
    let in_view = InView::of(chat, gone.iter(), seen_at_work);
    let mut keep = HashSet::new();
    let ran = old.work.filter(|_| was_unfolded).into_iter();
    let ran = ran.flat_map(|work| work.running.iter()).map(|line| line.key);
    keep.extend(ran.filter(|key| chat.fold(*key).get_untracked() == Fold::Open));
    let thoughts = gone.iter().filter_map(|line| match &line.says {
      Says::Thought(thought) => Some(thought.first),
      _ => None,
    });
    let thoughts = thoughts.chain(thought).filter(|_| self.helper.is_none());
    for first in thoughts.filter(|first| chat.fold(Key::Entry(*first)).get_untracked() == Fold::Open) {
      let in_group = line_of_thought(come, first).is_some() && come.iter().all(|line| line.key != Key::Entry(first));
      if in_group || line_of_thought(at_work, first).is_some() {
        goes_beside(chat, first);
      }
    }
    collect(chat, gone, false, &mut keep);
    if was_unfolded {
      collect(chat, was_at_work, true, &mut keep);
    }
    if let Some(work) = new.work.filter(|_| was_at_work.is_empty() && !at_work.is_empty()) {
      self.goes_into_the_line_at_work(gone, work);
    }
    if !keep.is_empty() {
      for line in come.iter().chain(at_work) {
        restore(chat, line, &keep);
      }
    }
    come.iter().chain(at_work).for_each(|line| in_view.stay(chat, line));
  }

  /// They had a line of their own while a question was open.
  fn goes_into_the_line_at_work(&self, gone: &[Arc<Line>], work: &AtWork) {
    let is_there = |line: &&Arc<Line>| matches!(line.says, Says::Step(_)) && has_any(&work.made.lines, line);
    let (mut had_a_line, mut was_open) = (false, false);
    for line in gone.iter().filter(is_there) {
      let fold = self.chat.fold(line.key);
      had_a_line = true;
      was_open |= is_open(self.chat, line) || was_bare(self.chat, line);
      // Or the line that they get after the next text would open by itself.
      if matches!(line.key, Key::Several(_)) {
        set(&fold, Fold::AsItBegins);
      }
    }
    if had_a_line {
      unfolds(self.chat, self.helper, work, was_open);
    }
  }
}

/// A thought in it can stay outside of the line at work.
pub fn has_any(lines: &[Arc<Line>], of: &Line) -> bool {
  match &of.says {
    Says::Step(Step {
      opens: Opens::Steps(inside),
      ..
    }) => inside.iter().any(|line| has_any(lines, line)),
    _ => lines.iter().any(|line| has(line, of.key)),
  }
}

fn has(line: &Line, key: Key) -> bool {
  let inside = match &line.says {
    Says::Step(Step {
      opens: Opens::Steps(inside),
      ..
    }) => &inside[..],
    _ => &[],
  };
  line.key == key || inside.iter().any(|line| has(line, key))
}

fn fold(chat: &OpenChat, line: &Line, stay: &[u64]) {
  let stays = matches!(&line.says, Says::Thought(thought) if stay.contains(&thought.first));
  if !stays && is_open(chat, line) {
    forget(chat, line.key);
    chat.fold(line.key).set(Fold::AsItBegins);
  }
  if let Says::Step(Step {
    opens: Opens::Steps(inside),
    ..
  }) = &line.says
  {
    inside.iter().for_each(|line| fold(chat, line, stay));
  }
}

fn collect(chat: &OpenChat, lines: &[Arc<Line>], in_group: bool, keep: &mut HashSet<Key>) {
  for line in lines {
    if let Says::Script(run) = &line.says {
      collect(chat, &run.steps, false, keep);
    } else if in_group && matches!(line.key, Key::Entry(_)) {
      // A visible file link has no fold of its own when a new subgroup forms around it.
      keep.insert(line.key);
    } else if matches!(line.says, Says::Step(_)) && is_open(chat, line) {
      keep.insert(line.key);
      if let Says::Step(Step {
        opens: Opens::Steps(children),
        ..
      }) = &line.says
      {
        collect(chat, children, true, keep);
      }
    }
  }
}

fn restore(chat: &OpenChat, line: &Line, keep: &HashSet<Key>) {
  if let Says::Script(run) = &line.says {
    for step in run.steps.iter() {
      restore(chat, step, keep);
    }
    return;
  }
  let Says::Step(Step {
    opens: Opens::Steps(steps),
    ..
  }) = &line.says
  else {
    return;
  };
  let mut reveal_group = false;
  let mut reveal = |step: &Arc<Line>| {
    let Key::Entry(n) = step.key else { return false };
    // An open summary carries over to its replacement, without unfolding the first tool in it.
    let inside = keep.contains(&step.key) || keep.contains(&Key::Repeated(n));
    reveal_group |= inside || keep.contains(&Key::Several(n));
    inside
  };
  for step in steps.iter() {
    if let Says::Step(Step {
      opens: Opens::Steps(calls),
      ..
    }) = &step.says
    {
      if calls.iter().any(&mut reveal) {
        open(chat, step.key);
      }
    } else {
      reveal(step);
    }
  }
  if reveal_group {
    open(chat, line.key);
  }
}

fn open(chat: &OpenChat, key: Key) {
  let fold = chat.fold(key);
  if fold.get_untracked() != Fold::Open {
    fold.set(Fold::Open);
  }
}

fn is_open(chat: &OpenChat, line: &Line) -> bool {
  let can_open = match &line.says {
    Says::Step(step) => step.opens.is_below(),
    says => matches!(says, Says::Thought(_)),
  };
  can_open && chat.fold(line.key).get_untracked() == Fold::Open
}
