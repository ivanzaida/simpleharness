use std::collections::BTreeSet;
use std::iter::once;

use crate::hands::look::kinds::*;

use super::super::super::Trouble;
use super::super::tree::{Raw, Tree};
use super::tests::Scene;
use super::*;

const KINDS: [&str; 7] = ["window", "list item", "list", "group", "text", "field", "button"];
const PASSES: [&str; 2] = ["focused", "disabled"];
const LOOK_INSIDE: &str = ": look inside ";

/// The same numbers each time, so that what fails fails again.
struct Lot(u64);

impl Lot {
  fn below(&mut self, count: usize) -> usize {
    self.0 = self
      .0
      .wrapping_mul(6_364_136_223_846_793_005)
      .wrapping_add(1_442_695_040_888_963_407);
    (self.0 >> 33) as usize % count
  }

  fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
    all[self.below(all.len())]
  }
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
  deep: usize,
  number: Option<u32>,
  kind: &'static str,
  said: String,
}

impl Line {
  fn read(text: &str) -> Vec<Self> {
    text.lines().filter_map(Self::of).collect()
  }

  fn of(line: &str) -> Option<Self> {
    let rest = line.trim_start();
    let number = rest.split(' ').next()?.parse().ok();
    let rest = rest.trim_start_matches(|sign: char| sign.is_ascii_digit()).trim_start();
    let kind = KINDS.into_iter().find(|kind| rest.starts_with(&format!("{kind} ")))?;
    let (rest, _) = rest.rsplit_once(LOOK_INSIDE).unwrap_or((rest, ""));
    let rest = rest.trim_end_matches(" out of sight");
    let rest = rest.strip_suffix(" [set]").unwrap_or(rest);
    let (said, states) = rest.split_once(" (").unwrap_or((rest, ""));
    let states = states
      .trim_end_matches(')')
      .split(", ")
      .filter(|state| !PASSES.contains(state));
    let states = states.filter(|state| !state.starts_with("look "));
    Some(Self {
      deep: line.len() - line.trim_start().len(),
      number,
      kind,
      said: format!("{said} {}", states.collect::<Vec<_>>().join(", "))
        .trim_end()
        .into(),
    })
  }

  fn name(&self) -> String {
    let name = self.said.split(" = ").next().unwrap_or_default();
    let name = name.trim_end_matches("not read to its end").trim_end();
    without_digits(name.trim_end_matches("its value could not be read").trim_end())
  }
}

fn without_digits(text: &str) -> String {
  text.replace(|sign: char| sign.is_ascii_digit(), "")
}

fn above(lines: &[Line], at: usize) -> Vec<usize> {
  let mut found = Vec::new();
  let mut deep = lines[at].deep;
  for (before, line) in lines[..at].iter().enumerate().rev() {
    if line.deep < deep {
      deep = line.deep;
      found.push(before);
    }
  }
  found
}

fn end(lines: &[Line], at: usize) -> usize {
  let mut behind = lines[at + 1..].iter();
  at + 1
    + behind
      .position(|line| line.deep <= lines[at].deep)
      .unwrap_or(lines.len() - at - 1)
}

fn near_by_the_rule(lines: &[Line], at: usize) -> Range<usize> {
  let (above, own) = (above(lines, at), at..end(lines, at));
  let rows = once(at).chain(above.iter().copied());
  let mut rows = rows.filter(|at| lines[*at].kind == "list item");
  let innermost = rows.next();
  let row = rows.rfind(|row| end(lines, *row) - row <= 40).or(innermost);
  let is_beside = |other: usize| !own.contains(&other) && !above.contains(&other);
  let has_a_text = |around: &usize| {
    let mut all = *around..end(lines, *around);
    all.any(|other| is_beside(other) && ["text", "field", "list item"].contains(&lines[other].kind))
  };
  let from = row.or_else(|| above.iter().copied().find(has_a_text)).unwrap_or(0);
  let all = from..end(lines, from);
  match all.len() <= 40 {
    true => all,
    false => at.saturating_sub(5).max(all.start)..(at + 3).min(all.end),
  }
}

#[derive(Debug, PartialEq)]
struct Card {
  above: Vec<String>,
  lines: Vec<(usize, String)>,
  own: usize,
}

impl Card {
  /// `None` if there are not as many lines.
  fn of(lines: &[Line], at: usize, before: usize, count: usize) -> Option<Self> {
    let start = at.checked_sub(before)?;
    let said = |line: &Line| match line.deep {
      0 => (0, without_digits(&line.said)),
      deep => (deep, line.said.clone()),
    };
    let above = above(lines, at).into_iter().filter(|around| *around < start);
    Some(Self {
      above: above.map(|around| lines[around].name()).collect(),
      lines: lines.get(start..start + count)?.iter().map(said).collect(),
      own: before,
    })
  }
}

struct Reader {
  cards: HashMap<u32, Card>,
  sent_to: BTreeSet<u32>,
  controls: HashMap<u32, Vec<i32>>,
}

impl Reader {
  fn reads(&mut self, scene: &mut Scene, text: &str) {
    let (tree, now) = seen(scene);
    let lines = Line::read(text);
    for number in numbers_before_the_first_card(text) {
      assert!(self.cards.contains_key(&number), "{number} in\n{text}");
    }
    for (own, line) in lines.iter().enumerate() {
      let Some(number) = line.number else {
        continue;
      };
      let at = tree.find_control(scene.control(number)).unwrap();
      self.controls.insert(number, tree.nodes[at].id.clone());
      let near = near_by_the_rule(&now, at);
      let card = Card::of(&lines, own, at - near.start, near.len());
      assert_eq!(
        card,
        Card::of(&now, at, at - near.start, near.len()),
        "{number} in\n{text}"
      );
      self.cards.insert(number, card.unwrap());
    }
    self.sent_to = text
      .lines()
      .filter_map(|line| line.rsplit_once(LOOK_INSIDE)?.1.parse().ok())
      .collect();
    let numbers: Vec<_> = lines.iter().filter_map(|line| line.number).collect();
    assert!(self.sent_to.iter().all(|number| numbers.contains(number)), "{text}");
  }

  fn is_to_go_through(&self, number: u32, tree: &Tree, now: &[Line]) -> bool {
    let at = tree.nodes.iter().position(|node| node.id == self.controls[&number]);
    at.is_some_and(|at| {
      let near = near_by_the_rule(now, at);
      Card::of(now, at, at - near.start, near.len()).as_ref() == Some(&self.cards[&number])
    })
  }

  fn has_written(&mut self, before: &str, now: &str) {
    let lines = self.cards.values_mut().flat_map(|card| &mut card.lines);
    for (_, line) in lines.filter(|(_, line)| line == before) {
      *line = now.into();
    }
  }
}

/// That much can come out of a text for which there is no room. What an app says is in quotes.
fn numbers_before_the_first_card(text: &str) -> Vec<u32> {
  if text::numbered(text).next().is_none() {
    return Vec::new();
  }
  let ours = text::what_fits(text, text.len() - 1).split('"').step_by(2);
  let numbers = ours.flat_map(|part| part.split(|sign: char| !sign.is_ascii_digit()));
  numbers.filter_map(|number| number.parse().ok()).collect()
}

fn seen(scene: &mut Scene) -> (Tree, Vec<Line>) {
  let tree = scene.tree();
  let deep = |at: usize| "  ".repeat(tree.above(at).count());
  let lines = tree.nodes.iter().enumerate();
  let lines = lines.map(|(at, node)| Line::of(&format!("{}{}", deep(at), node.line())).unwrap());
  let lines = lines.collect();
  (tree, lines)
}

fn window(lot: &mut Lot, is_large: bool) -> Scene {
  let mut lines = vec![
    ("", UIA_WindowControlTypeId, "Shop 1"),
    (" ", UIA_GroupControlTypeId, "Order 12"),
    ("  ", UIA_GroupControlTypeId, "Choice"),
    ("   ", UIA_TextControlTypeId, "Take it?"),
    ("   ", UIA_ButtonControlTypeId, "Yes"),
    ("   ", UIA_ButtonControlTypeId, "No"),
    ("  ", UIA_ButtonControlTypeId, "Remove"),
    (" ", UIA_ListControlTypeId, "Files"),
  ];
  for name in ["a.txt", "b.txt", "c.txt"] {
    lines.push(("  ", UIA_ListItemControlTypeId, name));
    lines.push(("   ", UIA_TextControlTypeId, "3 KB"));
    lines.push(("   ", UIA_ButtonControlTypeId, "Delete"));
  }
  if lot.below(2) == 0 {
    lines.push(("  ", UIA_ListItemControlTypeId, "d.txt"));
    for _ in 0..12 {
      lines.extend([("   ", UIA_TextControlTypeId, "3 KB"); 3]);
      lines.push(("   ", UIA_ButtonControlTypeId, "Delete"));
    }
  }
  for name in ["Name", "Town"] {
    lines.push((" ", UIA_EditControlTypeId, name));
  }
  lines.push((" ", UIA_ButtonControlTypeId, "Send"));
  if is_large {
    lines.push((" ", UIA_GroupControlTypeId, "Guests"));
    for at in 0..36 {
      if at % 6 == 0 {
        lines.push(("  ", UIA_GroupControlTypeId, "Section"));
      }
      lines.push(("   ", UIA_GroupControlTypeId, "Guest"));
      lines.extend(
        [(
          "    ",
          UIA_TextControlTypeId,
          "A text with as many as forty letters 123",
        ); 8],
      );
      lines.extend([("    ", UIA_ButtonControlTypeId, "Change"); 9]);
    }
  }
  if lot.below(2) == 0 {
    for part in 0..4 {
      lines.extend([(" ", UIA_TextControlTypeId, "Some words"); 6]);
      lines.push((" ", UIA_ButtonControlTypeId, ["Pay", "Help", "Back", "On"][part]));
    }
  }
  lines.push((" ", UIA_TextControlTypeId, "12:00"));
  Scene::of(&lines).all_in_sight()
}

fn is(kind: UIA_CONTROLTYPE_ID, scene: &Scene) -> Vec<usize> {
  let raws = scene.raws.iter().enumerate();
  raws.filter(|(_, raw)| raw.kind == kind.0).map(|(at, _)| at).collect()
}

fn changes(scene: &mut Scene, lot: &mut Lot, counted: &mut u32) {
  *counted += 1;
  let any = lot.below(scene.raws.len());
  match lot.below(10) {
    0 => scene.raws[0].name = format!("Shop {counted}"),
    1 => scene.raws[0].name = ["Shop 1", "Store 1"][lot.below(2)].into(),
    2 => scene.raws[1].name = [format!("Order {counted}"), "Cart".into()][lot.below(2)].clone(),
    3 => {
      let text = lot.one_of(&is(UIA_TextControlTypeId, scene));
      scene.raws[text].name = ["3 KB".into(), format!("{counted} KB")][lot.below(2)].clone();
    }
    4 => {
      let field = lot.one_of(&is(UIA_EditControlTypeId, scene));
      let value = ["Ada", "Eve"][lot.below(2)];
      (scene.raws[field].value, scene.raws[field].is_unread) = (Some(value.into()), false);
    }
    5 => {
      let field = lot.one_of(&is(UIA_EditControlTypeId, scene));
      (scene.raws[field].value, scene.raws[field].is_unread) = (None, true);
    }
    6 => {
      let rows = is(UIA_ListItemControlTypeId, scene);
      let [one, other] = [lot.one_of(&rows), lot.one_of(&rows)];
      let name = scene.raws[one].name.clone();
      scene.raws[one].name = std::mem::replace(&mut scene.raws[other].name, name);
    }
    7 => {
      let row = lot.one_of(&is(UIA_ListItemControlTypeId, scene));
      scene.raws[row].name = format!("{counted}.txt");
    }
    8 => scene.raws[any].has_focus ^= true,
    _ => scene.raws[any].lacks_some_inside ^= true,
  }
}

fn last_one_comes_or_goes(scene: &mut Scene, away: &mut Option<Raw>) {
  match away.take() {
    Some(raw) => scene.raws.push(raw),
    None => *away = scene.raws.pop(),
  }
}

#[test]
fn cards_let_an_act_through_if_and_only_if_the_agent_has_read_what_stands_there_now() {
  let mut counts = [0; 5];
  for seed in 0..43 {
    let is_large = seed >= 40;
    let mut lot = Lot(seed);
    let mut scene = window(&mut lot, is_large);
    let mut reader = Reader {
      cards: HashMap::new(),
      sent_to: BTreeSet::new(),
      controls: HashMap::new(),
    };
    let (mut counted, mut away) = (1, None);
    let text = scene.look();
    reader.reads(&mut scene, &text);
    for step in 0..60 {
      for _ in 0..lot.below(3) {
        changes(&mut scene, &mut lot, &mut counted);
      }
      if lot.below(6) == 0 {
        last_one_comes_or_goes(&mut scene, &mut away);
      }
      if lot.below(3) == 0 {
        scene.read_and_tell_nobody();
      }
      let mut known: Vec<u32> = reader.cards.keys().copied().collect();
      known.sort_unstable();
      let (tree, now) = seen(&mut scene);
      let fields = is(UIA_EditControlTypeId, &scene)
        .into_iter()
        .map(|at| &scene.raws[at].id);
      let fields: Vec<_> = fields.collect();
      let is_ready =
        |number: &u32| fields.contains(&&reader.controls[number]) && reader.is_to_go_through(*number, &tree, &now);
      let ready: Vec<u32> = known.iter().copied().filter(is_ready).collect();
      let number = match lot.below(4) {
        0 if !ready.is_empty() => lot.one_of(&ready),
        1 | 2 => lot.one_of(&known[known.len().saturating_sub(40)..]),
        _ => lot.one_of(&known),
      };
      let at = tree.nodes.iter().position(|node| node.id == reader.controls[&number]);
      let sent_to: Vec<u32> = reader.sent_to.iter().copied().collect();
      match lot.below(if is_large { 4 } else { 6 }) {
        _ if !sent_to.is_empty() => {
          let number = lot.one_of(&sent_to);
          if tree.nodes.iter().any(|node| node.id == reader.controls[&number]) {
            let text = scene.look_inside(number);
            assert!(!text.contains(&format!("{LOOK_INSIDE}{number}\n")), "{text}");
            reader.reads(&mut scene, &text);
          }
          counts[4] += 1;
        }
        0 => {
          let text = scene.look();
          reader.reads(&mut scene, &text);
        }
        1 if at.is_some() => {
          let text = scene.look_inside(number);
          reader.reads(&mut scene, &text);
        }
        2 => {
          let text = scene.answer(100 + lot.below(3000));
          reader.reads(&mut scene, &text);
        }
        _ => {
          let is_right = reader.is_to_go_through(number, &tree, &now);
          let went = scene.act(number);
          let case = format!(
            "seed {seed}, step {step}: {number}, {went:?}\nread: {:#?}",
            reader.cards[&number]
          );
          assert_eq!(went.is_ok(), is_right, "{case}");
          counts[usize::from(is_right)] += 1;
          match (went, at) {
            (Ok(()), Some(at)) if now[at].kind == "field" => {
              let (replaces_all, value) = (lot.below(2) == 0, ["Ada", "Bo"][lot.below(2)]);
              let over = tree.nodes[at].value.as_deref().unwrap_or_default();
              let becomes = if replaces_all {
                value.into()
              } else {
                format!("{over}{value}")
              };
              scene.writes(tree.nodes[at].control, value, replaces_all, &becomes);
              reader.has_written(&now[at].said, &seen(&mut scene).1[at].said);
              counts[2] += 1;
            }
            (Err(Trouble::Renumbered(why) | Trouble::LooksDifferent(why)), Some(at)) => {
              reader.reads(&mut scene, &why);
              let new = scene.read_and_tell_nobody().nodes[at].number;
              assert!(reader.is_to_go_through(new, &tree, &now), "{case}");
              assert_eq!(scene.act(new), Ok(()), "{case}");
              counts[3] += 1;
            }
            (Err(why), Some(_)) => panic!("{why}: {case}"),
            _ => {}
          }
        }
      }
    }
  }
  // Each of them has to have happened often, or this shows nothing.
  assert!(counts.iter().all(|count| *count > 20), "{counts:?}");
}
