use std::collections::HashSet;
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_ui::signals::set;

use crate::known::{Fold, OpenChat};
use crate::story::{Key, Line, Opens, Says, Step};

/// When the steps of a group get its line above them. Until then they stay where one reads them.
#[derive(Clone, Copy, Default, PartialEq)]
enum LineComes {
  #[default]
  AtOnce,
  OnceTheyAreFolded,
  OnceOpenedAgain,
}

fn line_comes(chat: &OpenChat, group: Key) -> Signal<LineComes> {
  chat.own(group)
}

/// Whoever draws with it renders again when it changes.
pub fn is_bare(chat: &OpenChat, line: &Line) -> bool {
  bare(chat, line, &|comes| comes.get(), &|fold| fold.get())
}

pub fn was_bare(chat: &OpenChat, line: &Line) -> bool {
  bare(chat, line, &|comes| comes.get_untracked(), &|fold| fold.get_untracked())
}

fn bare(
  chat: &OpenChat,
  line: &Line,
  comes: &dyn Fn(Signal<LineComes>) -> LineComes,
  fold: &dyn Fn(Signal<Fold>) -> Fold,
) -> bool {
  let Some(inside) = steps_in(line) else { return false };
  match comes(line_comes(chat, line.key)) {
    LineComes::AtOnce => false,
    LineComes::OnceOpenedAgain => true,
    LineComes::OnceTheyAreFolded => inside
      .iter()
      .any(|step| fold(chat.fold(step.key)) == Fold::Open || bare(chat, step, comes, fold)),
  }
}

pub fn gets_its_line(chat: &OpenChat, line: &Line) {
  for line in [line]
    .into_iter()
    .chain(steps_in(line).into_iter().flatten().map(|line| &**line))
  {
    if steps_in(line).is_some() {
      set(&line_comes(chat, line.key), LineComes::AtOnce);
    }
  }
}

fn steps_in(line: &Line) -> Option<&[Arc<Line>]> {
  match &line.says {
    Says::Step(Step {
      opens: Opens::Steps(inside),
      ..
    }) => Some(inside),
    _ => None,
  }
}

fn reads_output(line: &Line) -> bool {
  matches!((line.key, &line.says), (Key::Entry(_), Says::Step(step)) if step.did.reads_output())
}

/// The readings of an output that one had in view with no line of a run above them.
#[derive(Default)]
pub struct InView {
  open_by_themselves: HashSet<Key>,
  open: HashSet<Key>,
  side_by_side: Vec<HashSet<Key>>,
}

impl InView {
  pub fn of<'l>(
    chat: &OpenChat,
    lines: impl Iterator<Item = &'l Arc<Line>>,
    at_work: impl Iterator<Item = &'l Arc<Line>>,
  ) -> Self {
    let mut seen = Self::default();
    for line in lines {
      let by_themselves = steps_in(line).is_none() || was_bare(chat, line);
      let inside = match steps_in(line) {
        None => std::slice::from_ref(line),
        Some(inside) if by_themselves || chat.fold(line.key).get_untracked() == Fold::Open => inside,
        Some(_) => continue,
      };
      let direct = inside.iter().filter(|line| reads_output(line)).map(|line| line.key);
      seen.side_by_side.push(direct.collect());
      let open = open_readings(chat, inside.iter());
      if by_themselves {
        seen.open_by_themselves.extend(&open);
      }
      seen.open.extend(open);
    }
    seen.open.extend(open_readings(chat, at_work));
    seen
  }

  pub fn stay(&self, chat: &OpenChat, line: &Line) {
    let Some(inside) = steps_in(line) else { return };
    inside.iter().for_each(|line| self.stay(chat, line));
    if was_bare(chat, line) {
      return;
    }
    let within = inside
      .iter()
      .flat_map(|line| steps_in(line).unwrap_or(std::slice::from_ref(line)));
    let keys: HashSet<Key> = within.map(|line| line.key).collect();
    let is_run = matches!(line.key, Key::Repeated(_));
    let open = if is_run { &self.open } else { &self.open_by_themselves };
    let mut side_by_side = self.side_by_side.iter();
    let comes = if is_run && side_by_side.any(|seen| seen.intersection(&keys).nth(1).is_some()) {
      LineComes::OnceOpenedAgain
    } else if !open.is_disjoint(&keys) {
      LineComes::OnceTheyAreFolded
    } else {
      LineComes::AtOnce
    };
    set(&line_comes(chat, line.key), comes);
    if comes == LineComes::OnceTheyAreFolded {
      set(&chat.fold(line.key), Fold::AsItBegins);
    }
  }
}

fn open_readings<'l>(chat: &OpenChat, lines: impl Iterator<Item = &'l Arc<Line>>) -> Vec<Key> {
  let mut open = Vec::new();
  for line in lines {
    match steps_in(line) {
      Some(inside) if was_bare(chat, line) => open.extend(open_readings(chat, inside.iter())),
      None if reads_output(line) && chat.fold(line.key).get_untracked() == Fold::Open => open.push(line.key),
      _ => {}
    }
  }
  open
}
