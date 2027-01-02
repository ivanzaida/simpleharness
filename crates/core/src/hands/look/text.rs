use std::collections::{BTreeSet, HashMap, HashSet};
use std::iter::once;
use std::ops::Range;

use super::super::Offer;
use super::cards::lines_near_each;
use super::tree::{Node, Tree, begins_with_a_kind};

/// Some 4,000 tokens.
const LONGEST: usize = 16_000;
/// What stands near a control can be out of sight, or cut out of a long list. What a line says in place of its number comes on
/// top.
const LONGEST_WITH_CARDS: usize = 20_000;
const ONLY_A_PICTURE: &str = "Only a picture shows it.\n";
const NO_WAY_TO_SEE: &str = "You cannot see it, so ask the user.\n";
/// Nobody may hold the number of a control without all that stands near it.
const SOME_LACK_THEIR_NUMBER: &str = "What has no number here has more near it than there is room for. Look inside the one that \
                                      is named behind it. If none is, wait for something that only its row or box has, such \
                                      as its name or a text in it, once that is in sight: `waitFor` with `control` shows all \
                                      of it with the numbers, or of more than forty lines the nearest. Of several with the \
                                      same name it takes the first.\n";
const OUT_OF_SIGHT: &str = " out of sight";
const MOST_GONE: usize = 5;
const LISTS: [&str; 3] = ["list", "table", "tree"];
/// The less is shown inside of each, the less a long list pushes out the buttons below it.
const MOST_INSIDE_AND_DEEPEST: [(usize, usize); 12] = [
  (usize::MAX, usize::MAX),
  (200, usize::MAX),
  (100, usize::MAX),
  (50, usize::MAX),
  (25, usize::MAX),
  (12, usize::MAX),
  (12, 10),
  (12, 7),
  (12, 5),
  (6, 4),
  (6, 3),
  (3, 2),
];

pub fn shown(tree: &Tree, inside: Option<usize>) -> Vec<bool> {
  let mut shown = vec![false; tree.nodes.len()];
  if let Some(inside) = inside {
    shown[inside..tree.nodes[inside].end].fill(true);
    return shown;
  }
  for at in (0..tree.nodes.len()).rev() {
    shown[at] |= at == 0 || tree.nodes[at].seen.is_some() || tree.nodes[at].is_always_told;
    if let Some(parent) = tree.nodes[at].parent.filter(|_| shown[at]) {
      shown[parent] = true;
    }
  }
  shown
}

pub fn look(tree: &Tree, inside: Option<usize>, shown: &[bool], sees: bool) -> String {
  let from = inside.unwrap_or(0);
  let mut text = String::new();
  if from == 0 {
    for title in &tree.dialogs_before {
      text += &format!("In front of it is another window of the app: {title:?}.\n");
    }
    if tree.is_minimized {
      text += if sees {
        "It is minimized, so there is no picture of it.\n"
      } else {
        "It is minimized.\n"
      };
    }
    if tree.is_silent {
      text += "The app tells nothing of what is in this window. ";
      text += if sees { ONLY_A_PICTURE } else { NO_WAY_TO_SEE };
    }
  }
  // No number may be named here: this comes out also where there is no room for the lines.
  if let Some(inside) = inside.filter(|inside| !tree.has_all_inside(*inside)) {
    let mut below = tree.nodes[inside + 1..tree.nodes[inside].end].iter();
    let how = match (below.any(|node| node.lacks_some_inside || node.is_unread), sees) {
      (true, true) => "Look inside those below that say so for more of it, or scroll and look with a picture.",
      (true, false) => "Look inside those below that say so for more of it.",
      (false, true) => "For more of it scroll, and look with a picture.",
      (false, false) => "For more of it scroll, and look again.",
    };
    text += &format!(
      "Some of what is inside it is missing: the app has too many controls, or tells of them too slowly. {how}\n"
    );
  } else if inside.is_none() && !tree.is_whole() {
    text += "Some of it is missing: the app has too many controls, or tells of them too slowly. To look `inside` the one that \
             you need shows more of it.\n";
  }
  if tree.nodes.is_empty() {
    return text;
  }
  let page = Page::filled(tree, inside.map(|control| LookedInside { control, sees }), shown);
  if (0..tree.nodes.len()).any(|at| page.asked[at] && !page.has_its_card(at)) {
    text += SOME_LACK_THEIR_NUMBER;
  }
  page.write(0, Some(shown), &mut text);
  text
}

#[derive(Clone, Copy)]
struct LookedInside {
  control: usize,
  sees: bool,
}

struct Page<'a> {
  tree: &'a Tree,
  near: Vec<Range<usize>>,
  looked_inside: Option<LookedInside>,
  lengths: Vec<usize>,
  asked: Vec<bool>,
  lines: Vec<bool>,
  at_least_named: Vec<bool>,
  length: usize,
  is_cut: bool,
}

impl<'a> Page<'a> {
  fn of(tree: &'a Tree, looked_inside: Option<LookedInside>) -> Self {
    let mut page = Self {
      tree,
      near: lines_near_each(tree),
      looked_inside,
      lengths: Vec::new(),
      asked: Vec::new(),
      lines: Vec::new(),
      at_least_named: Vec::new(),
      length: 0,
      is_cut: false,
    };
    let length = |at: usize| page.deep(at).len() + page.said(at).len() + 1;
    page.lengths = (0..tree.nodes.len()).map(length).collect();
    page.clear();
    page
  }

  fn filled(tree: &'a Tree, looked_inside: Option<LookedInside>, shown: &[bool]) -> Self {
    let mut page = Self::of(tree, looked_inside);
    let mut best = None;
    for how_much in MOST_INSIDE_AND_DEEPEST {
      page.fill(how_much, shown);
      if page.is_cut {
        continue;
      }
      // Where there is no room for all cards, less of the window can be more that can be used.
      let have = (0..tree.nodes.len()).filter(|at| page.has_its_card(*at)).count();
      if best.is_none_or(|(most, _)| have > most) {
        best = Some((have, how_much));
      }
      if (0..tree.nodes.len()).all(|at| page.has_its_card(at) || !page.asked[at]) {
        break;
      }
    }
    let least = MOST_INSIDE_AND_DEEPEST[MOST_INSIDE_AND_DEEPEST.len() - 1];
    page.fill(best.map_or(least, |(_, how_much)| how_much), shown);
    page
  }

  fn from(&self) -> usize {
    self.looked_inside.map_or(0, |inside| inside.control)
  }

  fn clear(&mut self) {
    let none = vec![false; self.tree.nodes.len()];
    (self.asked, self.lines, self.at_least_named) = (none.clone(), none.clone(), none);
    (self.length, self.is_cut) = (0, false);
  }

  fn fill(&mut self, (most, deepest): (usize, usize), shown: &[bool]) {
    self.clear();
    let from = self.from();
    // Whoever looks inside a control wants to use it, so it has its number however long the lines near it are.
    self.takes_all_or_none(self.near[from].clone(), usize::MAX);
    self.ask_for(from, most.min(self.tree.nodes.len()), deepest, shown);
    let mut asked: Vec<_> = (0..self.tree.nodes.len()).filter(|at| self.asked[*at]).collect();
    // To those for which no room is left one gets by looking inside what they stand in, so that comes first.
    asked.sort_by_cached_key(|at| self.tree.above(*at).count());
    for at in asked {
      self.takes_all_or_none(self.near[at].clone(), LONGEST_WITH_CARDS);
    }
  }

  fn deep(&self, at: usize) -> String {
    "  ".repeat(self.tree.above(at).count())
  }

  fn said(&self, at: usize) -> String {
    let node = &self.tree.nodes[at];
    let said = match self.looked_inside {
      Some(LookedInside { control, sees }) if control == at => node.line_when_looked_inside(sees),
      _ => node.line(),
    };
    said + out_of_sight(node)
  }

  fn has_its_card(&self, at: usize) -> bool {
    self.near[at].clone().all(|line| self.lines[line])
  }

  /// What was looked at always has one.
  fn nearest_with_a_number(&self, at: usize) -> usize {
    let mut around = once(at).chain(self.tree.above(at));
    around.find(|at| self.has_its_card(*at)).unwrap_or(self.from())
  }

  fn takes_all_or_none(&mut self, those: Range<usize>, room: usize) -> bool {
    let mut length = self.length;
    let is_new = |at: &usize| !self.lines[*at];
    // All that those stand in, and that is none of them, contains the first one.
    let above = self.tree.above(those.start).filter(|at| !self.at_least_named[*at]);
    for at in those.clone().filter(is_new).chain(above) {
      length += self.lengths[at];
      if length > room {
        return false;
      }
    }
    self.length = length;
    for at in self.tree.above(those.start) {
      self.at_least_named[at] = true;
    }
    self.lines[those.clone()].fill(true);
    self.at_least_named[those].fill(true);
    true
  }

  fn ask_for(&mut self, at: usize, most: usize, deepest: usize, shown: &[bool]) {
    if !self.takes_all_or_none(at..at + 1, LONGEST) {
      self.is_cut = true;
      return;
    }
    self.asked[at] = true;
    let fit = if deepest > 0 { most } else { 0 };
    let children = self.tree.children(at).filter(|child| shown[*child]);
    for child in children.take(fit).collect::<Vec<_>>() {
      self.ask_for(child, most, deepest.saturating_sub(1), shown);
    }
  }

  /// `shown` only for a look, which says of what it was asked for how much is not there.
  fn write(&self, at: usize, shown: Option<&[bool]>, text: &mut String) {
    if !self.at_least_named[at] {
      return;
    }
    let deep = self.deep(at);
    *text += &format!("{deep}{}\n", self.line(at));
    for child in self.tree.children(at) {
      self.write(child, shown, text);
    }
    if let Some(shown) = shown.filter(|_| self.asked[at]) {
      for note in self.left_out(at, shown) {
        *text += &format!("{deep}  {note}\n");
      }
    }
  }

  fn line(&self, at: usize) -> String {
    let node = &self.tree.nodes[at];
    if !self.lines[at] {
      return node.named();
    }
    if self.has_its_card(at) {
      return self.said(at);
    }
    let said = node.line_without_its_number() + out_of_sight(node);
    let around = Some(at)
      .filter(|at| self.asked[*at])
      .map(|at| self.nearest_with_a_number(at));
    match around.filter(|around| *around != self.from()) {
      Some(around) => format!("{said}: look inside {}", self.tree.nodes[around].number),
      None => said,
    }
  }

  fn left_out(&self, at: usize, shown: &[bool]) -> Vec<String> {
    let around = self.nearest_with_a_number(at);
    let number = self.tree.nodes[around].number;
    let children = self.tree.children(at).filter(|child| shown[*child]);
    let cut_out = children.filter(|child| !self.lines[*child]);
    let (in_sight, beyond): (Vec<_>, Vec<_>) = cut_out.partition(|child| self.tree.nodes[*child].seen.is_some());
    let notes = match self.looked_inside.is_some() && around == self.from() {
      // `waitFor` takes nothing that is out of sight.
      true => [
        (
          in_sight.len(),
          "more, wait for one by its name: `waitFor` with `control` takes the first in sight that has it".into(),
        ),
        (
          beyond.len(),
          format!("more out of sight, scroll {number} and look at the whole window to see them"),
        ),
      ],
      false => {
        let holds_rows = holds_rows(&self.tree.nodes[at]);
        let out_of_sight = match at == self.from() || holds_rows {
          true => self.out_of_sight(at, holds_rows, shown),
          false => 0,
        };
        [
          (in_sight.len() + beyond.len(), format!("more, look inside {number}")),
          (out_of_sight, format!("more out of sight, look inside {number}")),
        ]
      }
    };
    let notes = notes.into_iter().filter(|(count, _)| *count > 0);
    notes.map(|(count, note)| format!("... {count} {note}")).collect()
  }

  /// Without those that something else inside it has scrolled away.
  fn out_of_sight(&self, at: usize, are_rows: bool, shown: &[bool]) -> usize {
    let children = self
      .tree
      .children(at)
      .filter(|child| shown[*child] || !self.lines[*child]);
    let count = children.map(|child| {
      let node = &self.tree.nodes[child];
      match shown[child] {
        false => usize::from(is_drawn_once_it_is_in_sight(node, are_rows)),
        true if holds_rows(node) => 0,
        true => self.out_of_sight(child, are_rows, shown),
      }
    });
    count.sum()
  }
}

fn out_of_sight(node: &Node) -> &'static str {
  if node.seen.is_none() { OUT_OF_SIGHT } else { "" }
}

pub fn with_its_card(tree: &Tree, at: usize, room: usize) -> Option<String> {
  let (text, left_out) = with_their_cards(tree, &[at], room);
  (left_out == 0).then_some(text)
}

pub fn with_their_cards(tree: &Tree, those: &[usize], room: usize) -> (String, usize) {
  let mut page = Page::of(tree, None);
  for at in those {
    page.asked[*at] = page.takes_all_or_none(page.near[*at].clone(), room);
  }
  let left_out = those.iter().filter(|at| !page.asked[**at]).count();
  let mut text = String::new();
  if page.length > 0 {
    page.write(0, None, &mut text);
  }
  (text, left_out)
}

pub(in crate::hands) fn difference(before: &str, now: &str, tree: &Tree) -> Option<String> {
  let root = now.lines().next()?;
  if before.lines().next()? != root || !root.starts_with(|c: char| c.is_ascii_digit()) {
    return None;
  }
  let shorter = |text: String| (text.len() + 64 < now.len()).then_some(text);
  if now == before {
    return shorter(format!("{} [controls unchanged]", tree.nodes.first()?.named()));
  }
  // A control without a number, as most in the menus of a Mac, goes with the number before it, and so does a gap. A warning
  // is said again with all there is.
  fn lines(text: &str) -> Option<Vec<(u32, Vec<&str>)>> {
    let mut numbered: Vec<(u32, Vec<&str>)> = Vec::new();
    for line in text.lines() {
      let said = line.trim_start();
      match said.split_once(' ').and_then(|(number, _)| number.parse().ok()) {
        Some(number) => numbered.push((number, vec![line])),
        None if begins_with_a_kind(said) || said.starts_with("... ") => numbered.last_mut()?.1.push(line),
        None => return None,
      }
    }
    Some(numbered)
  }
  let was = lines(before)?;
  let is = lines(now)?;
  let old: HashMap<_, _> = was.iter().map(|(n, lines)| (*n, lines)).collect();
  let current: HashSet<_> = is.iter().map(|(n, _)| *n).collect();
  let retained = was.iter().map(|(n, _)| n).filter(|n| current.contains(n));
  if !retained.eq(is.iter().map(|(n, _)| n).filter(|n| old.contains_key(n))) {
    return None;
  }
  let mut gone: Vec<_> = was
    .iter()
    .filter(|(n, _)| !current.contains(n))
    .map(|(n, _)| n.to_string())
    .collect();
  let changed: HashMap<_, _> = is
    .iter()
    .filter(|(n, lines)| old.get(n) != Some(&lines))
    .map(|(n, lines)| (*n, lines))
    .collect();
  // Nobody could tell which one without a number has come, gone or moved.
  let is_gone_with_others = |(n, lines): &(u32, Vec<&str>)| !current.contains(n) && lines.len() > 1;
  let has_others = |(n, lines): (&u32, &&Vec<&str>)| old.get(n).is_some_and(|old| old.len() != lines.len());
  if was.iter().any(is_gone_with_others) || changed.iter().any(has_others) {
    return None;
  }
  let at: Vec<_> = tree
    .nodes
    .iter()
    .enumerate()
    .filter_map(|(at, node)| changed.contains_key(&node.number).then_some(at))
    .collect();
  if at.len() != changed.len() {
    return None;
  }
  for (number, lines) in &is {
    let was = old
      .get(number)
      .into_iter()
      .flat_map(|old| old.iter().zip(lines).skip(1));
    gone.extend(
      was
        .filter(|(was, line)| was != line)
        .map(|(was, _)| was.trim().to_owned()),
    );
  }
  let mut text = String::from("[Changes since last look, with context]");
  if !gone.is_empty() {
    text += &format!("\nNo longer listed: {}", gone.join(", "));
  }
  if at.is_empty() {
    text += &format!("\n{}", tree.nodes.first()?.named());
  } else {
    let (cards, left) = with_their_cards(tree, &at, now.len());
    let told: HashSet<_> = cards.lines().collect();
    let is_plain = |line: &str| {
      told.contains(line)
        && !before.lines().any(|other| other == line)
        && now.lines().filter(|other| *other == line).count() == 1
    };
    let is_untold = |(n, lines): (&u32, &&Vec<&str>)| {
      let was = |at: usize| old.get(n).map(|old| old[at]);
      (1..lines.len()).any(|at| was(at) != Some(lines[at]) && !is_plain(lines[at]))
    };
    if left > 0 || changed.iter().any(is_untold) {
      return None;
    }
    text.push('\n');
    text += cards.trim_end();
  }
  shorter(text)
}

pub fn changes(then: &Tree, now: &Tree, in_this_answer: &HashMap<u32, String>, room: usize) -> String {
  report(then, now, in_this_answer, room).0
}

pub(in crate::hands) fn report(
  then: &Tree,
  now: &Tree,
  in_this_answer: &HashMap<u32, String>,
  room: usize,
) -> (String, bool) {
  let [was_shown, is_shown] = [then, now].map(|tree| shown(tree, None));
  let before = then.nodes.iter().zip(&was_shown).filter(|(_, was_shown)| **was_shown);
  let mut before: HashMap<u32, String> = before.map(|(node, _)| (node.number, node.line())).collect();
  before.extend(in_this_answer.iter().map(|(number, line)| (*number, line.clone())));
  let in_sight = || (0..now.nodes.len()).filter(|at| is_shown[*at]);
  let new: Vec<_> = in_sight()
    .filter(|at| !before.contains_key(&now.nodes[*at].number))
    .collect();
  let (mut text, left_out) = with_their_cards(now, &new, room);
  if left_out > 0 {
    text += &format!("... and {left_out} more have a new number. Look at the window to see them.\n");
  }
  let known: HashSet<u32> = then.nodes.iter().map(|node| node.number).collect();
  let hidden = now.nodes.iter().zip(&is_shown).filter(|(_, is_shown)| !**is_shown);
  let hidden = hidden.filter(|(node, _)| !known.contains(&node.number) && !in_this_answer.contains_key(&node.number));
  if let count @ 1.. = hidden.count() {
    text += &format!("Out of sight there are new numbers as well: {count}.\n");
  }
  let is_new_title = |title: &&String| !then.dialogs_before.contains(title);
  for title in now.dialogs_before.iter().filter(is_new_title) {
    text += &format!("In front of it is another window of the app now: {title:?}.\n");
  }
  if now.is_minimized && !then.is_minimized {
    text += "It is minimized now.\n";
  }
  text += &gone(then, now, &was_shown);
  for node in in_sight().map(|at| &now.nodes[at]) {
    let line = node.line();
    let is_other = |before: &String| but_for_the_focus(before) != but_for_the_focus(&line);
    if !before.get(&node.number).is_some_and(is_other) {
      continue;
    }
    let actions = node.actions();
    let changed = !before[&node.number].ends_with(actions);
    let hint = if changed { actions } else { "" };
    let line = format!(
      "With the same number as before: {}{hint}\n",
      node.line_without_its_number()
    );
    if text.len() + line.len() > room {
      return (text + "... and more that has the same number as before.\n", false);
    }
    text += &line;
  }
  (text, left_out == 0)
}

fn but_for_the_focus(line: &str) -> String {
  line.replace(" (focused)", "").replace("(focused, ", "(")
}

fn gone(then: &Tree, now: &Tree, was_shown: &[bool]) -> String {
  let gone = then.absent_in(now).into_iter();
  let gone = gone.filter(|absent| was_shown[absent.at] && !absent.is_doubtful_here && !absent.is_unread_there);
  // In some lists an ID only says which row it is, so the last one goes whichever is taken away.
  let count = |tree: &Tree, said: &Node| {
    let nodes = tree.nodes.iter();
    nodes
      .filter(|node| (node.kind, &node.name) == (said.kind, &said.name))
      .count()
  };
  let gone = gone.map(|absent| absent.at);
  let gone = gone.filter(|at| count(then, &then.nodes[*at]) > count(now, &then.nodes[*at]));
  let gone: BTreeSet<usize> = gone.collect();
  let is_inside_another = |at: &usize| then.nodes[*at].parent.is_some_and(|parent| gone.contains(&parent));
  let outermost = gone.iter().filter(|at| !is_inside_another(at));
  let names: Vec<_> = outermost.map(|at| then.nodes[*at].named()).collect();
  let more = match names.len().saturating_sub(MOST_GONE) {
    0 => String::new(),
    more => format!(" and {more} more"),
  };
  match names.is_empty() {
    true => String::new(),
    false => format!("Gone: {}{more}.\n", names[..names.len().min(MOST_GONE)].join(", ")),
  }
}

/// What has no size is not drawn at all, but in a list it can be a row that waits for its turn.
fn is_drawn_once_it_is_in_sight(node: &Node, is_row: bool) -> bool {
  is_row || node.place.width > 0 && node.place.height > 0
}

pub fn can_come_into_sight(tree: &Tree, at: usize) -> bool {
  let node = &tree.nodes[at];
  let is_row = node.parent.is_some_and(|parent| holds_rows(&tree.nodes[parent]));
  is_drawn_once_it_is_in_sight(node, is_row)
}

/// Windows Forms does not say of its tables that they scroll.
fn holds_rows(node: &Node) -> bool {
  node.offers.contains(&Offer::Scroll) || LISTS.contains(&node.kind)
}

pub fn only_the_pixels_differ(sees: bool) -> String {
  let how = if sees { ONLY_A_PICTURE } else { NO_WAY_TO_SEE };
  format!("No control has a new number, but the window looks different. {how}")
}

/// A part of a look would have numbers without all that stands near them. A script can have put it into a list or an object, or
/// begun its lines in another way.
pub fn what_fits(text: &str, room: usize) -> &str {
  if text.len() <= room {
    return text;
  }
  let end = first_number(text).unwrap_or(text.len());
  text[..end.min(text.floor_char_boundary(room))].trim_end()
}

fn first_number(text: &str) -> Option<usize> {
  text.match_indices(' ').find_map(|(space, _)| {
    let before = &text[..space];
    let number = before.trim_end_matches(|sign: char| sign.is_ascii_digit()).len();
    (number < space && begins_with_a_kind(&text[space + 1..])).then_some(number)
  })
}

pub fn numbered(text: &str) -> impl Iterator<Item = (u32, &str)> {
  let lines = text.lines().map(str::trim_start);
  lines.filter_map(|line| Some((line.split(' ').next()?.parse().ok()?, line)))
}

/// A look can have cut them in another way.
pub fn usual_lines(tree: &Tree, text: &str) -> impl Iterator<Item = (u32, String)> {
  let numbers: HashSet<_> = numbered(text).map(|(number, _)| number).collect();
  let nodes = tree.nodes.iter().filter(move |node| numbers.contains(&node.number));
  nodes.map(|node| (node.number, node.line()))
}

pub fn even_if_out_of_sight(line: &str) -> &str {
  line.strip_suffix(OUT_OF_SIGHT).unwrap_or(line)
}

#[cfg(test)]
mod tests {
  use crate::hands::look::kinds::*;

  use super::super::tree::tests::{raws, tree};
  use super::super::tree::{Controls, Raw};
  use super::*;

  fn rows(count: usize) -> Tree {
    rows_with_some_in_sight(count, 0..count)
  }

  fn rows_with_some_in_sight(count: usize, in_sight: Range<usize>) -> Tree {
    let names: Vec<_> = (0..count).map(|row| format!("Row {row}")).collect();
    let mut all = vec![
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_ListControlTypeId, "Rows"),
    ];
    all.extend(names.iter().map(|name| ("  ", UIA_ListItemControlTypeId, &**name)));
    all.push((" ", UIA_ButtonControlTypeId, "Save"));
    let mut raws = raws(&all);
    let place = raws[0].place;
    for raw in &mut raws {
      raw.place = place;
    }
    for row in (0..count).filter(|row| !in_sight.contains(row)) {
      raws[2 + row].is_offscreen = true;
    }
    tree(raws, &mut Controls::default())
  }

  fn whole(tree: &Tree) -> String {
    look(tree, None, &shown(tree, None), true)
  }

  #[test]
  fn look_keeps_reordering_and_missing_numbers_visible() {
    let tree = rows(50);
    let now = whole(&tree);
    let mut lines: Vec<_> = now.lines().collect();
    lines.swap(10, 11);
    assert!(difference(&lines.join("\n"), &now, &tree).is_none());
    let before = format!("{now}    999 list item \"Earlier\"\n");
    let short = difference(&before, &now, &tree).unwrap();
    assert!(short.contains("No longer listed: 999"), "{short}");
    let focused = now.replace("\"Row 20\"", "\"Row 20\" (focused)");
    assert!(difference(&focused, &now, &tree).unwrap().contains("Row 20"));
    assert!(difference(&now, &format!("{now}... more"), &tree).is_none());
  }

  #[test]
  fn look_shows_only_changes_also_beside_menus_without_numbers() {
    let items: Vec<_> = (0..50).map(|item| format!("Command {item}")).collect();
    let mut all = vec![
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_CheckBoxControlTypeId, "Gift"),
      (" ", UIA_MenuBarControlTypeId, ""),
    ];
    for menu in ["File", "Edit", "View"] {
      all.push(("  ", UIA_MenuItemControlTypeId, menu));
      all.extend(items.iter().map(|item| ("   ", UIA_MenuItemControlTypeId, &**item)));
    }
    let mut raws = raws(&all);
    for raw in &mut raws[2..] {
      (raw.is_of_the_menu_bar, raw.place) = (true, Default::default());
    }
    let mut controls = Controls::default();
    let mut seen = |raws: &[Raw]| {
      let tree = tree(raws.to_vec(), &mut controls);
      (whole(&tree), tree)
    };
    let (before, _) = seen(&raws);
    assert!(
      before.contains("\n    menu item \"Command 0\" out of sight\n"),
      "{before}"
    );
    raws[1].ticked = Some(ToggleState_On.0);
    let (ticked, tree) = seen(&raws);
    let short = difference(&before, &ticked, &tree).unwrap();
    assert!(
      short.contains("\"Gift\" (ticked)") && !short.contains("View"),
      "{short}"
    );
    let [gap, warned] = [
      "... 32 more out of sight, look inside 2",
      "Part of the window gave no answer.",
    ];
    let with = |text: &str, note: &str| format!("{text}{note}\n");
    assert_eq!(
      difference(&with(&before, gap), &with(&ticked, gap), &tree).unwrap(),
      short
    );
    let fewer = gap.replace("32", "31");
    assert!(difference(&with(&before, gap), &with(&ticked, &fewer), &tree).is_none());
    assert!(difference(&with(&before, warned), &with(&ticked, warned), &tree).is_none());

    raws[4].is_enabled = false;
    let (disabled, tree) = seen(&raws);
    let short = difference(&ticked, &disabled, &tree).unwrap();
    assert!(short.contains("\"Command 0\" (disabled)"), "{short}");

    raws[4].name = "Recent".into();
    let (renamed, tree) = seen(&raws);
    let short = difference(&disabled, &renamed, &tree).unwrap();
    assert!(
      short.contains("No longer listed: menu item \"Command 0\" (disabled)"),
      "{short}"
    );
    assert!(short.contains("\"Recent\" (disabled)"), "{short}");
    raws[5].name = "Recent".into();
    let (one, _) = seen(&raws);
    (raws[4].is_enabled, raws[5].is_enabled) = (true, false);
    let (moved, tree) = seen(&raws);
    assert!(difference(&one, &moved, &tree).is_none());
    let swapped = ticked.replace("Command 0\"", "Command x\"");
    let swapped = swapped
      .replace("Command 1\"", "Command 0\"")
      .replace("Command x\"", "Command 1\"");
    assert!(difference(&ticked, &swapped, &tree).is_none());
    let view = ticked.lines().find(|line| line.contains("View")).unwrap();
    let view = view.trim_start().split_once(' ').unwrap().0;
    let other = ticked.replace(&format!(" {view} menu item"), " 998 menu item");
    assert!(difference(&other, &ticked, &tree).is_none());
    let lines = disabled.lines().filter(|line| !line.contains("(disabled)"));
    let without = lines.collect::<Vec<_>>().join("\n");
    assert!(difference(&disabled, &without, &tree).is_none());
  }

  #[test]
  fn look_cuts_long_lists_before_anything_else() {
    let few = whole(&rows(20));
    assert_eq!(few.lines().count(), 23);
    assert!(!few.contains("more"), "{few}");
    let tree = rows(3000);
    let many = whole(&tree);
    assert!(many.len() <= LONGEST_WITH_CARDS, "{}", many.len());
    assert!(many.contains("\"Row 199\"") && !many.contains("\"Row 200\""), "{many}");
    // What stands below the list is still there, with the five lines before it.
    assert!(
      many.contains("\"Row 2995\"") && many.contains("... 2795 more, look inside 2\n"),
      "{many}"
    );
    assert!(many.ends_with(" button \"Save\"\n"), "{many}");
    let list = Some(1);
    let inside = look(&tree, list, &shown(&tree, list), true);
    assert!(inside.len() <= LONGEST && !inside.contains("Save"));
  }

  #[test]
  fn look_inside_something_leads_to_each_part_that_it_leaves_out() {
    let left_out = |tree: &Tree, inside: usize| {
      let text = look(tree, Some(inside), &shown(tree, Some(inside)), true);
      let notes = text.lines().filter_map(|line| line.trim_start().strip_prefix("... "));
      notes.map(str::to_owned).collect::<Vec<_>>()
    };
    let beyond = |count: usize, number: u32| {
      format!("{count} more out of sight, scroll {number} and look at the whole window to see them")
    };
    let here = |count: usize| {
      format!("{count} more, wait for one by its name: `waitFor` with `control` takes the first in sight that has it")
    };
    assert_eq!(left_out(&rows(3000), 1), [here(2800)]);
    let scrolled = |in_sight| left_out(&rows_with_some_in_sight(3000, in_sight), 1);
    assert_eq!(scrolled(0..100), [beyond(2800, 2)]);
    assert_eq!(scrolled(1000..1300), [here(300), beyond(2500, 2)]);

    // It does not scroll itself, but what it stands in does.
    let names: Vec<_> = (0..2000).map(|at| format!("Link {at}")).collect();
    let mut lines = vec![
      ("", UIA_WindowControlTypeId, "Mail"),
      (" ", UIA_PaneControlTypeId, "Page"),
      ("  ", UIA_GroupControlTypeId, "Contacts"),
    ];
    lines.extend(names.iter().map(|name| ("   ", UIA_HyperlinkControlTypeId, &**name)));
    let mut raws = raws(&lines);
    raws[1].offers = vec![Offer::Scroll];
    let place = raws[0].place;
    for (at, raw) in raws.iter_mut().enumerate() {
      (raw.place, raw.is_offscreen) = (place, at > 30);
    }
    let tree = tree(raws, &mut Controls::default());
    assert_eq!(tree.nodes[2].name, "Contacts");
    // With the last of the 200 come the two behind it.
    assert_eq!(left_out(&tree, 2), [beyond(1798, tree.nodes[2].number)]);
  }

  #[test]
  fn look_says_what_is_gone_and_what_is_as_before_but_for_its_state() {
    let named = |names: &[&str]| {
      let mut all = vec![
        ("", UIA_WindowControlTypeId, "Notes"),
        (" ", UIA_ListControlTypeId, "Rows"),
      ];
      all.extend(names.iter().map(|name| ("  ", UIA_ListItemControlTypeId, *name)));
      raws(&all)
    };
    let mut controls = Controls::default();
    let mut raws = named(&["a.txt", "b.txt", "c.txt"]);
    let all = tree(raws.clone(), &mut controls);
    let none = HashMap::new();
    let with_the_last_chosen = {
      raws[4].is_chosen = true;
      tree(raws.clone(), &mut controls)
    };
    assert_eq!(
      changes(&all, &with_the_last_chosen, &none, 1000),
      "With the same number as before: list item \"c.txt\" (chosen)\n"
    );
    // Whoever has seen the line in the same answer has heard of it.
    let row = &with_the_last_chosen.nodes[4];
    let in_this_answer = [(row.number, row.line())].into();
    assert_eq!(changes(&all, &with_the_last_chosen, &in_this_answer, 1000), "");
    let without_the_second = tree([&raws[..3], &raws[4..]].concat(), &mut controls);
    let said = changes(&with_the_last_chosen, &without_the_second, &none, 1000);
    assert_eq!(said, "Gone: list item \"b.txt\".\n");
    let shorter = tree(named(&["a.txt", "c.txt"]), &mut controls);
    let said = changes(&all, &shorter, &none, 1000);
    assert!(
      said.contains(" list item \"c.txt\"\n") && !said.contains("Gone"),
      "{said}"
    );
    raws[4].is_offscreen = true;
    raws[4].name = "d.txt".into();
    let out_of_sight = tree(raws, &mut controls);
    assert_eq!(
      changes(&all, &out_of_sight, &none, 1000),
      "Out of sight there are new numbers as well: 1.\n"
    );
  }

  #[test]
  fn look_says_what_it_does_not_know() {
    let mut tree = rows(0);
    tree.nodes[0].lacks_some_inside = true;
    tree.is_silent = true;
    let text = whole(&tree);
    assert!(
      text.contains("Some of it is missing") && text.contains("Only a picture shows it"),
      "{text}"
    );
  }

  #[test]
  fn look_tells_of_pictures_only_to_whoever_sees_them() {
    let mut silent = rows(0);
    silent.is_silent = true;
    silent.is_minimized = true;
    let mut unread = rows(3);
    unread.nodes[1].lacks_some_inside = true;
    unread.nodes[2].is_unread = true;
    let mut cut = rows(3);
    cut.nodes[1].lacks_some_inside = true;
    for (tree, inside) in [(&silent, None), (&unread, Some(1)), (&unread, Some(2)), (&cut, Some(1))] {
      let said = [true, false].map(|sees| look(tree, inside, &shown(tree, inside), sees));
      assert_eq!(
        said.each_ref().map(|said| said.contains("picture")),
        [true, false],
        "{said:?}"
      );
    }
    let differs = [true, false].map(|sees| only_the_pixels_differ(sees).contains("picture"));
    assert_eq!(differs, [true, false]);
  }

  #[test]
  fn look_is_cut_before_its_first_number_wherever_a_script_has_put_it() {
    let seen = whole(&rows(3));
    let lines: Vec<_> = seen.lines().collect();
    let in_an_object = serde_json::json!({ "seen": seen }).to_string();
    let quoted = lines.iter().map(|line| format!("> {}\n", line.trim_start()));
    for (text, kept) in [
      (seen.clone(), ""),
      (format!("No Save:\n{seen}"), "No Save:"),
      (in_an_object.clone(), "{\"seen\":\""),
      (serde_json::json!([in_an_object]).to_string(), "[\"{\\\"seen\\\":\\\""),
      (serde_json::json!(lines).to_string(), "[\""),
      (format!("3 lists:\n{}", quoted.collect::<String>()), "3 lists:\n>"),
    ] {
      assert_eq!(what_fits(&text, text.len()), text);
      for room in kept.len() + 1..text.len() {
        assert_eq!(what_fits(&text, room), kept, "{room}");
      }
    }
    assert_eq!(what_fits("12 жж", 5), "12 ж");
    assert_eq!(what_fits("The rest of 12 buttons", 20), "The rest of 12 butto");
  }

  #[test]
  fn look_says_what_is_missing_inside_a_control() {
    let text = |tree: &Tree, inside| look(tree, inside, &shown(tree, inside), true);
    assert!(!text(&rows(3), Some(1)).contains("missing"));
    let mut tree = rows(3);
    tree.nodes[1].lacks_some_inside = true;
    let whole = text(&tree, None);
    assert!(
      whole.starts_with("Some of it is missing") && whole.contains("`inside`"),
      "{whole}"
    );
    assert!(whole.contains("2 list \"Rows\" (not read to its end)\n"), "{whole}");
    let list = text(&tree, Some(1));
    assert!(list.starts_with("Some of what is inside it is missing"), "{list}");
    // All that is below is there, so to look inside that would show nothing more.
    assert!(!list.contains("Look inside"), "{list}");
    tree.nodes[3].lacks_some_inside = true;
    let row = text(&tree, Some(1));
    assert!(
      row.contains("Look inside those below that say so") && row.contains("\"Row 1\" (not read to its end)"),
      "{row}"
    );
  }

  #[test]
  fn look_inside_a_long_field_does_not_send_there_again() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_EditControlTypeId, "Text"),
    ]);
    raws[1].value = Some("word ".repeat(2000));
    let tree = tree(raws, &mut Controls::default());
    let field = Some(1);
    assert!(whole(&tree).contains("(10000 characters, look inside 2 for more)"));
    let inside = look(&tree, field, &shown(&tree, field), true);
    assert!(
      inside.len() > 5000 && inside.len() <= LONGEST_WITH_CARDS,
      "{}",
      inside.len()
    );
    assert!(!inside.contains("look inside"), "{inside}");
    assert!(
      inside.contains("for the rest scroll 2 and look with a picture"),
      "{inside}"
    );
  }
}
