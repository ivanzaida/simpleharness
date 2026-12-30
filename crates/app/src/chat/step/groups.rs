use std::collections::HashSet;
use std::sync::Arc;

use simpleharness_ui::signals::set;

use crate::chat::at_work::{is_unfolded, unfolds};
use crate::known::{Fold, OpenChat};
use crate::story::{AtWork, Key, Line, Opens, Says, Step, Told};

pub(crate) fn keep_open(chat: &OpenChat, told: &Told) {
  let (lines, work) = (chat.lines.get_untracked(), chat.work.get_untracked());
  let thought = chat.thinking.get_untracked().map(|thought| Key::Entry(thought.first));
  let is_asked = |helper: Option<u32>| told.asked.iter().any(|asked| asked.who.helper == helper);
  let of = Whose { chat, helper: None };
  let now = Stands::of(&told.lines, &told.work);
  of.regroup(&Stands::of(&lines, &work), &now, thought, is_asked(None));
  let helpers = chat.helpers.get_untracked();
  if Arc::ptr_eq(&helpers, &told.helpers) {
    return;
  }
  for next in told.helpers.iter() {
    if let Some(old) = helpers.iter().find(|old| old.number == next.number) {
      let helper = Some(next.number);
      let (old, now) = (Stands::of(&old.lines, &old.work), Stands::of(&next.lines, &next.work));
      Whose { chat, helper }.regroup(&old, &now, None, is_asked(helper));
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
  /// `thought` had no line yet, as the steps that ran: they can join a group at once.
  fn regroup(&self, old: &Stands, new: &Stands, thought: Option<Key>, is_asked: bool) {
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
    if !has_steps(come) && !has_steps(at_work) {
      return;
    }
    let mut keep = HashSet::new();
    let ran = old.work.filter(|_| was_unfolded).into_iter();
    let ran = ran.flat_map(|work| work.running.iter()).map(|line| line.key);
    let live = thought.into_iter().chain(ran);
    keep.extend(live.filter(|key| chat.fold(*key).get_untracked() == Fold::Open));
    collect(chat, gone, false, &mut keep);
    if was_unfolded {
      collect(chat, was_at_work, !at_work.is_empty(), &mut keep);
    }
    if let Some(work) = new.work.filter(|_| was_at_work.is_empty() && !at_work.is_empty()) {
      self.goes_into_the_line_at_work(gone, work);
    }
    if !keep.is_empty() {
      for line in come {
        restore(chat, line, &keep, false);
      }
      for line in at_work {
        restore(chat, line, &keep, true);
      }
    }
    // Unlike a text, a question or a summary says nothing of these steps, and whoever reads them goes on.
    let sums_up = |line: &Arc<Line>| matches!(line.says, Says::SummedUp { .. } | Says::Compacts(_));
    if was_unfolded && at_work.is_empty() && (is_asked || come.iter().any(sums_up)) {
      let read = was_at_work.first().map(|line| entry_in(line));
      let group = come.iter().find(|line| read.is_some_and(|key| has(line, key)));
      if let Some(group) = group.filter(|line| matches!(line.key, Key::Several(_))) {
        open(chat, group.key, false);
      }
    }
  }

  /// They had a line of their own while a question was open.
  fn goes_into_the_line_at_work(&self, gone: &[Arc<Line>], work: &AtWork) {
    let is_there = |line: &&Arc<Line>| {
      let key = entry_in(line);
      matches!(line.says, Says::Step(_)) && work.made.lines.iter().any(|made| has(made, key))
    };
    let (mut had_a_line, mut was_open) = (false, false);
    for line in gone.iter().filter(is_there) {
      let fold = self.chat.fold(line.key);
      had_a_line = true;
      was_open |= match step_of(line).is_some_and(|step| step.opens.is_below()) {
        true => fold.get_untracked() == Fold::Open,
        false => is_unfolded(self.chat, self.helper, work),
      };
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

fn entry_in(line: &Line) -> Key {
  match &line.says {
    Says::Step(Step {
      opens: Opens::Steps(inside),
      ..
    }) => inside.first().map_or(line.key, |line| entry_in(line)),
    _ => line.key,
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

fn collect(chat: &OpenChat, lines: &[Arc<Line>], in_group: bool, keep: &mut HashSet<Key>) {
  for line in lines {
    if let Says::Script(run) = &line.says {
      collect(chat, &run.steps, false, keep);
    } else if in_group && matches!(line.key, Key::Entry(_)) {
      // A visible file link has no fold of its own when a new subgroup forms around it.
      keep.insert(line.key);
    } else if is_open(chat, line) {
      // Else what the list at work has opened by itself would open the line above a text.
      let counts = in_group || !has_opened_itself(chat, line.key);
      if counts {
        keep.insert(line.key);
      }
      if let Says::Step(Step {
        opens: Opens::Steps(children),
        ..
      }) = &line.says
      {
        collect(chat, children, counts, keep);
      }
    }
  }
}

fn restore(chat: &OpenChat, line: &Line, keep: &HashSet<Key>, is_at_work: bool) {
  if let Says::Script(run) = &line.says {
    for step in run.steps.iter() {
      restore(chat, step, keep, is_at_work);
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
        open(chat, step.key, is_at_work && !has_one_opened(chat, calls));
      }
    } else {
      reveal(step);
    }
  }
  if reveal_group {
    open(chat, line.key, is_at_work && !has_one_opened(chat, steps));
  }
}

fn open(chat: &OpenChat, key: Key, by_itself: bool) {
  let fold = chat.fold(key);
  if fold.get_untracked() != Fold::Open {
    fold.set(Fold::Open);
    set(&chat.own(key), ByItself(by_itself));
  }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct ByItself(bool);

fn has_opened_itself(chat: &OpenChat, key: Key) -> bool {
  chat.own::<ByItself>(key).get_untracked() == ByItself(true)
}

pub(super) fn is_pressed(chat: &OpenChat, key: Key) {
  set(&chat.own(key), ByItself(false));
}

fn step_of(line: &Line) -> Option<&Step> {
  match &line.says {
    Says::Step(step) => Some(step),
    _ => None,
  }
}

fn is_open(chat: &OpenChat, line: &Line) -> bool {
  let can_open = match &line.says {
    Says::Step(step) => step.opens.is_below(),
    says => matches!(says, Says::Thought(_)),
  };
  can_open && chat.fold(line.key).get_untracked() == Fold::Open
}

fn has_one_opened(chat: &OpenChat, lines: &[Arc<Line>]) -> bool {
  let is_opened = |line: &Arc<Line>| is_open(chat, line) && !has_opened_itself(chat, line.key);
  lines.iter().any(is_opened)
}
