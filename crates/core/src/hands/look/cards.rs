//! A number that stands beside something else is another number. So nobody works out what an agent was told when.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::iter::once;
use std::ops::Range;

use super::super::{Aim, Handle, Offer, Trouble};
use super::text;
use super::tree::{Node, Tree, is_row};
use crate::question::Who;

const FEW: usize = 40;
const BEFORE: usize = 5;
const BEHIND: usize = 2;
/// Whoever has more loses those that are not in the window which was read last. No number is given again for that.
const MOST_KNOWN: usize = 20_000;
const MOST_TEXT: usize = 32 * 1024 * 1024;
/// The error of a script has room for it.
const MOST_IN_A_REFUSAL: usize = 3_000;

/// What can only be pressed does not say whose it is, and neither does the name of a box beside it.
fn is_text(node: &Node) -> bool {
  matches!(
    node.kind,
    "text" | "field" | "combobox" | "document" | "list item" | "tree item" | "row" | "cell"
  )
}

pub fn lines_near_each(tree: &Tree) -> Vec<Range<usize>> {
  let near = lines_near(tree);
  (0..tree.nodes.len()).map(|at| near(at, 0)).collect()
}

// Only the scroll target's own card counts lines without its rows. A look still shows the actual rows.
fn lines_near(tree: &Tree) -> impl Fn(usize, usize) -> Range<usize> + '_ {
  let nodes = &tree.nodes;
  let mut texts_before = vec![0];
  for (at, node) in nodes.iter().enumerate() {
    texts_before.push(texts_before[at] + usize::from(is_text(node)));
  }
  let texts_in = move |at: usize| texts_before[nodes[at].end] - texts_before[at];
  let box_around = move |at: usize| {
    let mut not_beside_it = texts_in(at);
    let holds_another = |around: &usize| {
      not_beside_it += usize::from(is_text(&nodes[*around]));
      texts_in(*around) > not_beside_it
    };
    tree.above(at).find(holds_another).unwrap_or(0)
  };
  move |at, omitted| {
    let from = row_around(tree, at, omitted).unwrap_or_else(|| box_around(at));
    let end = nodes[from].end - omitted;
    match end - from <= FEW {
      true => from..end,
      false => from.max(at.saturating_sub(BEFORE))..end.min(at + BEHIND + 1),
    }
  }
}

/// A card can have a list in it. But a branch of a tree is no row of the one around it.
fn row_around(tree: &Tree, at: usize, omitted: usize) -> Option<usize> {
  let mut rows = once(at).chain(tree.above(at)).filter(|at| is_row(&tree.nodes[*at]));
  let is_branch = |row: &usize| tree.nodes[*row].kind == "tree item";
  let has_few_lines = |row: &usize| tree.nodes[*row].end - row - omitted <= FEW;
  let first = rows.next()?;
  let outer = rows.take_while(|row| !is_branch(&first) && !is_branch(row) && has_few_lines(row));
  Some(outer.last().unwrap_or(first))
}

pub(in crate::hands) fn scroll_only(kind: &str, offers: &[Offer]) -> bool {
  matches!(kind, "table" | "list" | "tree" | "pane" | "grid") && offers == [Offer::Scroll]
}

fn scrolling_rows(tree: &Tree, at: usize) -> Vec<Range<usize>> {
  let mut rows = Vec::new();
  for child in tree.children(at) {
    let node = &tree.nodes[child];
    if is_row(node) {
      rows.push(child..node.end);
    } else if tree.nodes[at].kind == "pane"
      && matches!(node.kind, "table" | "list" | "tree" | "grid")
      && !node.offers.contains(&Offer::Scroll)
      && !node.lacks_some_inside
    {
      // On macOS the scroll area owns the bars, while the table inside it owns the visible rows. What a list there holds can
      // be of any kind.
      let is_one = |&i: &usize| node.kind == "list" || is_row(&tree.nodes[i]);
      for row in tree.children(child).filter(is_one) {
        rows.push(row..tree.nodes[row].end);
      }
    }
  }
  rows
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Card {
  scroller: Option<u32>,
  above: Vec<u32>,
  lines: Vec<u32>,
  own_line: usize,
}

#[derive(Default)]
struct Lines {
  ids: HashMap<String, u32>,
  last: u32,
  length: usize,
}

impl Lines {
  fn id(&mut self, line: String) -> u32 {
    *self.ids.entry(line).or_insert_with_key(|line| {
      self.last += 1;
      self.length += line.len();
      self.last
    })
  }
}

#[derive(Clone)]
pub struct Known {
  window: Handle,
  pub control: u32,
  kind: &'static str,
  id: Vec<i32>,
  pub needs_all_inside: u32,
  card: Card,
  controls_of_the_lines: Vec<u32>,
}

impl Known {
  fn has_only_got_more(&self, now: &Self) -> bool {
    let is_in = |was: &[u32], is: &[u32]| {
      let mut is = is.iter();
      was.iter().all(|line| is.any(|other| other == line))
    };
    let [was, is] = [self, now].map(|known| known.card.lines.split_at(known.card.own_line));
    self.card.scroller == now.card.scroller
      && self.card.above == now.card.above
      && was.1[0] == is.1[0]
      && is_in(was.0, is.0)
      && is_in(was.1, is.1)
  }

  /// If a line is there more often than it was, nobody knows which of them has come.
  fn had_the_line(&self, now: &Self, behind_its_own: usize) -> bool {
    let line = now.card.lines.get(now.card.own_line + behind_its_own);
    let times = |known: &Self| known.card.lines.iter().filter(|other| Some(*other) == line).count();
    line.is_some() && times(self) >= times(now)
  }

  fn has_the_id_of(&self, node: &Node) -> bool {
    !self.id.is_empty() && (self.kind, &self.id) == (node.kind, &node.id)
  }

  pub fn find_in(&self, tree: &Tree) -> Option<usize> {
    let mut by_id = (0..tree.nodes.len()).filter(|at| self.has_the_id_of(&tree.nodes[*at]));
    // Some apps give one ID to several.
    let only_one = || by_id.next().filter(|_| by_id.next().is_none());
    tree.find_control(self.control).or_else(only_one)
  }
}

#[derive(Default)]
struct Book {
  known: BTreeMap<u32, Known>,
  lines: Lines,
  writes_into: Option<Writing>,
}

struct Writing {
  field: Node,
  before: String,
  copy: Option<(u32, String)>,
}

// A closed dropdown can report its selection twice, once as a value and once as a text inside it.
fn copy_of_selection(tree: &Tree, at: usize) -> Option<(u32, String)> {
  let field = &tree.nodes[at];
  if field.kind != "combobox"
    || field.name.is_empty()
    || field.value.is_none()
    || field.is_unread
    || field.value_goes_on
  {
    return None;
  }
  let mut copies = tree.children(at).filter(|&child| {
    let node = &tree.nodes[child];
    node.kind == "text"
      && node.end == child + 1
      && node.name == field.name
      && node.value == field.value
      && !node.is_unread
      && !node.value_goes_on
      && !node.lacks_some_inside
      && node.lasting_states.is_empty()
  });
  let child = copies.next()?;
  copies
    .next()
    .is_none()
    .then(|| (tree.nodes[child].control, line(tree, child)))
}

/// Each agent has its own, for what one has written itself the other does not know.
#[derive(Default)]
pub struct Numbers {
  last: u32,
  of: Vec<(Who, Book)>,
}

impl Numbers {
  pub fn go_on_after(&mut self, last: u32) {
    self.last = self.last.max(last);
  }

  /// Windows gives the handle of a window that is gone to another one.
  pub fn forget_all_but(&mut self, is_there: impl Fn(Handle) -> bool) {
    for (_, book) in &mut self.of {
      let mut gone: HashSet<_> = book.known.values().map(|known| known.window).collect();
      gone.retain(|window| !is_there(*window));
      book.known.retain(|_, known| !gone.contains(&known.window));
    }
  }

  pub fn find(&self, who: &Who, window: Handle, number: u32) -> Result<&Known, Trouble> {
    let book = self.of.iter().find(|(other, _)| other == who);
    let known = book.and_then(|(_, book)| book.known.get(&number));
    known.filter(|known| known.window == window).ok_or_else(|| {
      Trouble::Refused(format!(
        "There is no control {number} in what you have seen of this window. Look at all of it."
      ))
    })
  }

  /// After something was written a control can have had several with the same card, and then `wanted` goes first.
  pub fn give(&mut self, who: &Who, window: Handle, tree: &mut Tree, wanted: Option<u32>) {
    let (last, book) = (&mut self.last, book_of(&mut self.of, who));
    let drawn = book.draws(window, tree);
    let mut with_card: HashMap<_, BTreeMap<u32, u32>> = HashMap::new();
    for (number, known) in book.known.iter().filter(|(_, known)| known.window == window) {
      let of_the_control = with_card.entry(&known.card).or_default().entry(known.control);
      let last = of_the_control.or_insert(*number);
      if Some(*last) != wanted {
        *last = *number;
      }
    }
    let own = |now: &Known| with_card.get(&now.card)?.get(&now.control).copied();
    let mut given: Vec<Option<u32>> = drawn.iter().map(own).collect();
    for at in 0..drawn.len() {
      let numbers = with_card.get(&drawn[at].card).filter(|_| given[at].is_none());
      // If several say the same, nobody knows which of them it was.
      let Some(number) = numbers
        .filter(|numbers| numbers.len() == 1)
        .and_then(|numbers| numbers.values().next())
      else {
        continue;
      };
      let old = &book.known[number];
      let lacking = drawn.iter().zip(&given).filter(|(_, number)| number.is_none());
      let is_the_only_one = lacking.filter(|(now, _)| now.card == old.card).take(2).count() == 1;
      if is_the_only_one && book.is_by_another_name_or_made_anew(old, tree, at) {
        given[at] = Some(*number);
      }
    }
    for ((node, now), number) in tree.nodes.iter_mut().zip(drawn).zip(given) {
      node.number = number.unwrap_or_else(|| {
        *last += 1;
        *last
      });
      book.known.insert(node.number, now);
    }
    book.keeps_what_there_is_room_for(tree);
  }

  pub fn aim(
    &mut self,
    who: &Who,
    window: Handle,
    number: u32,
    mut now: Tree,
    aimed: impl FnOnce(&Tree, usize) -> Aim,
  ) -> Result<Aim, Trouble> {
    self.give(who, window, &mut now, Some(number));
    let known = self.find(who, window, number)?;
    let nothing = format!("Nothing was done with {number}, for");
    let Some(at) = now.find(number).or_else(|| known.find_in(&now)) else {
      let why = match now.is_whole() {
        true => "it is gone",
        false => {
          "it is not in what could be read of this window: the app has too many controls, or tells of them too slowly. Look at \
           all of it, then inside what contains it"
        }
      };
      return Err(Trouble::Renumbered(format!("{nothing} {why}.")));
    };
    let book = book_of(&mut self.of, who);
    let is = now.nodes[at].number;
    let (then, card) = (&book.known[&number], &book.known[&is]);
    // Whoever has it on the card means what a click there does.
    let gets_its_click = if card.card.scroller.is_some() {
      // Its rows can have changed. A click or drag needs the number of the actual target.
      let middle = super::in_front_in_its_middle(&now, at);
      (middle != at).then_some(middle)
    } else {
      super::gets_its_click(&now, at).filter(|inside| !then.had_the_line(card, inside - at))
    };
    let aim = Aim {
      gets_its_click: gets_its_click.map(|inside| now.nodes[inside].line_without_its_number()),
      ..aimed(&now, at)
    };
    if is == number {
      return Ok(aim);
    }
    let is_only_more = then.has_only_got_more(card);
    let stands_there = match text::with_its_card(&now, at, MOST_IN_A_REFUSAL) {
      // What stands before a card comes out also where there is no room for the card.
      Some(card) => format!("This stands there:\n{card}So {number} is {is} now. If you still mean it, use {is}."),
      None => "There is no room here for all of it, so look at the window again.".into(),
    };
    let why = format!("{nothing} what stands near it is something else by now. {stands_there}");
    Err(match is_only_more && aim.is_in_sight && gets_its_click.is_none() {
      true => Trouble::LooksDifferent(why),
      false => Trouble::Renumbered(why),
    })
  }

  pub fn will_write(&mut self, who: &Who, tree: &Tree, control: Option<u32>) {
    let at = control.and_then(|control| tree.find_control(control));
    book_of(&mut self.of, who).writes_into = at.map(|at| Writing {
      field: tree.nodes[at].clone(),
      before: line(tree, at),
      copy: copy_of_selection(tree, at),
    });
  }

  pub fn has_written(&mut self, who: &Who, window: Handle, tree: &Tree, text: &str, replaces_all: bool) {
    let book = book_of(&mut self.of, who);
    if let Some(Writing { field, before, copy }) = book.writes_into.take()
      && let Some(at) = tree.find_control(field.control)
      && is_just_what_was_written(&field, &tree.nodes[at], text, replaces_all)
    {
      book.replace_line(window, field.control, before, line(tree, at));
      if replaces_all
        && let Some((control, old)) = copy
        && let Some((same, new)) = copy_of_selection(tree, at)
        && control == same
      {
        book.replace_line(window, control, old, new);
      }
    }
  }
}

impl Book {
  fn replace_line(&mut self, window: Handle, control: u32, before: String, now: String) {
    let [before, now] = [before, now].map(|line| self.lines.id(line));
    for known in self.known.values_mut().filter(|known| known.window == window) {
      let lines = known.card.lines.iter_mut().zip(&known.controls_of_the_lines);
      // Two rows can say the same, and only one of them was written into.
      for (line, _) in lines.filter(|(line, id)| (**line, **id) == (before, control)) {
        *line = now;
      }
    }
  }

  fn draws(&mut self, window: Handle, tree: &Tree) -> Vec<Known> {
    let all = || 0..tree.nodes.len();
    let lines: Vec<_> = all().map(|at| self.lines.id(line(tree, at))).collect();
    let names: Vec<_> = all().map(|at| self.lines.id(name(&tree.nodes[at]))).collect();
    let lines_near = lines_near(tree);
    let mut ids = HashSet::new();
    let mut repeated = HashSet::new();
    for node in &tree.nodes {
      if !node.id.is_empty() && !ids.insert(&node.id) {
        repeated.insert(&node.id);
      }
    }
    let known = all().map(|at| {
      let node = &tree.nodes[at];
      let scrolls = scroll_only(node.kind, &node.offers)
        && !node.id.is_empty()
        && !repeated.contains(&node.id)
        && !node.lacks_some_inside;
      let rows = if scrolls { scrolling_rows(tree, at) } else { Vec::new() };
      let omitted = rows.iter().map(Range::len).sum();
      let near = lines_near(at, omitted);
      let first = &tree.nodes[near.start];
      let above = tree.above(at).filter(|around| !near.contains(around));
      let has_all_of_it = first.end == near.end + omitted;
      let mut rows = rows.into_iter().peekable();
      let mut skipped = 0;
      let (card_lines, controls): (Vec<_>, Vec<_>) = near
        .clone()
        .map(|i| {
          while let Some(row) = rows.next_if(|row| row.start == i + skipped) {
            skipped += row.len();
          }
          let index = i + skipped;
          let beside = &tree.nodes[index];
          // Panes of a Mac have no names, so the line of another one would say how far that is scrolled.
          let line = match scrolls && scroll_only(beside.kind, &beside.offers) {
            true => self
              .lines
              .id("  ".repeat(tree.above(index).count()) + &beside.scroll_card()),
            false => lines[index],
          };
          (line, beside.control)
        })
        .unzip();
      Known {
        window,
        control: node.control,
        kind: node.kind,
        id: node.id.clone(),
        needs_all_inside: if has_all_of_it { first.control } else { node.control },
        card: Card {
          scroller: scrolls.then_some(node.control),
          above: above.map(|around| names[around]).collect(),
          lines: card_lines,
          own_line: at - near.start,
        },
        controls_of_the_lines: controls,
      }
    });
    known.collect()
  }

  /// A window counts in its title. And what an app makes anew has an ID that nobody has seen, while the old one is gone.
  fn is_by_another_name_or_made_anew(&self, old: &Known, tree: &Tree, at: usize) -> bool {
    let node = &tree.nodes[at];
    let is_known = |known: &Known| known.window == old.window && known.has_the_id_of(node);
    let is_made_anew = || tree.is_whole() && old.find_in(tree).is_none() && !self.known.values().any(is_known);
    tree.find_control(old.control).is_none() && (old.has_the_id_of(node) || is_made_anew())
  }

  fn keeps_what_there_is_room_for(&mut self, tree: &Tree) {
    if self.known.len() <= MOST_KNOWN && self.lines.length <= MOST_TEXT {
      return;
    }
    let there: HashSet<_> = tree.nodes.iter().map(|node| node.number).collect();
    self.known.retain(|number, _| there.contains(number));
    let cards = self.known.values().map(|known| &known.card);
    let used: HashSet<_> = cards.flat_map(|card| card.above.iter().chain(&card.lines)).collect();
    self.lines.ids.retain(|_, id| used.contains(id));
    self.lines.length = self.lines.ids.keys().map(String::len).sum();
  }
}

fn book_of<'a>(all: &'a mut Vec<(Who, Book)>, who: &Who) -> &'a mut Book {
  let at = all.iter().position(|(other, _)| other == who).unwrap_or_else(|| {
    all.push((who.clone(), Book::default()));
    all.len() - 1
  });
  &mut all[at].1
}

fn line(tree: &Tree, at: usize) -> String {
  let said = tree.nodes[at].on_a_card();
  let said = if at == 0 { with_one_sign_for_digits(&said) } else { said };
  "  ".repeat(tree.above(at).count()) + &said
}

fn name(node: &Node) -> String {
  with_one_sign_for_digits(&format!("in {} {:?}", node.kind, node.name))
}

/// A player counts in the title, and `9:59` has one digit less than what follows it. What is given ends with a quote or a
/// bracket, so no digit is lost there.
fn with_one_sign_for_digits(text: &str) -> String {
  let parts = text.split(char::is_numeric).filter(|part| !part.is_empty());
  parts.collect::<Vec<_>>().join("0")
}

fn is_just_what_was_written(was: &Node, now: &Node, text: &str, replaces_all: bool) -> bool {
  let but_for_the_value = |node: &Node| (node.lasting_states.clone(), node.lacks_some_inside);
  let [over, now_there] = [was, now].map(|node| with_plain_ends(node.value.as_deref().unwrap_or_default()));
  let text = with_plain_ends(text);
  let is_there = match replaces_all {
    true => now_there == text,
    false => !text.is_empty() && now_there == text || is_put_into(&over, &text, &now_there),
  };
  is_there && !now.is_unread && !now.value_goes_on && but_for_the_value(was) == but_for_the_value(now)
}

/// Each app ends its lines in its own way.
fn with_plain_ends(text: &str) -> String {
  text.replace("\r\n", "\n").replace('\r', "\n")
}

fn is_put_into(text: &str, typed: &str, value: &str) -> bool {
  let signs = text.bytes().zip(value.bytes());
  let same = signs.take_while(|(one, other)| one == other).count();
  let is_there = |at: usize| {
    let (before, behind) = (text.get(..at), text.get(at..));
    before.is_some() && value.get(at..).and_then(|rest| rest.strip_prefix(typed)) == behind
  };
  value.len() == text.len() + typed.len() && (0..=same).any(is_there)
}

#[cfg(test)]
mod by_lot;
#[cfg(test)]
mod tests;
