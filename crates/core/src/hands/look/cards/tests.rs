use crate::hands::look::kinds::*;

use super::super::super::{Offer, Point, Target, act::require_full_card};
use super::super::tree::tests::{raws, tree};
use super::super::tree::{Controls, Raw};
use super::*;

const WINDOW: Handle = Handle(1);
const ROOM: usize = 6_000;
const AGENT: &str = "agent";

pub struct Scene {
  pub raws: Vec<Raw>,
  numbers: Numbers,
  controls: Controls,
  before: HashMap<String, Tree>,
}

fn who(agent: &str) -> Who {
  Who {
    agent: agent.into(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

impl Scene {
  pub fn of(lines: &[(&str, UIA_CONTROLTYPE_ID, &str)]) -> Self {
    let mut raws = raws(lines);
    for raw in &mut raws {
      if raw.kind == UIA_EditControlTypeId.0 {
        raw.value = Some(String::new());
        raw.offers = vec![Offer::Set];
      }
    }
    Self {
      raws,
      numbers: Numbers::default(),
      controls: Controls::default(),
      before: HashMap::new(),
    }
  }

  pub fn all_in_sight(mut self) -> Self {
    let place = self.raws[0].place;
    for raw in &mut self.raws {
      raw.place = place;
    }
    self
  }

  pub fn tree(&mut self) -> Tree {
    tree(self.raws.clone(), &mut self.controls)
  }

  fn raw(&mut self, name: &str) -> &mut Raw {
    self.raws.iter_mut().find(|raw| raw.name == name).unwrap()
  }

  fn renames(&mut self, name: &str, new: &str) {
    self.raw(name).name = new.into();
  }

  fn says(&mut self, field: &str, value: Option<&str>) {
    let raw = self.raw(field);
    (raw.value, raw.is_unread) = (value.map(str::to_owned), value.is_none());
  }

  fn removes(&mut self, name: &str) -> Vec<Raw> {
    let from = self.raws.iter().position(|raw| raw.name == name).unwrap();
    let count = 1
      + self.raws[from + 1..]
        .iter()
        .take_while(|raw| raw.parent >= Some(from))
        .count();
    let gone = self.raws.drain(from..from + count).collect();
    for raw in &mut self.raws[from..] {
      raw.parent = raw
        .parent
        .map(|parent| if parent > from { parent - count } else { parent });
    }
    gone
  }

  pub fn control(&self, number: u32) -> u32 {
    self.numbers.find(&who(AGENT), WINDOW, number).unwrap().control
  }

  fn numbered_for(&mut self, agent: &str) -> Tree {
    let mut tree = self.tree();
    self.numbers.give(&who(agent), WINDOW, &mut tree, None);
    tree
  }

  pub fn read_and_tell_nobody(&mut self) -> Tree {
    self.numbered_for(AGENT)
  }

  fn look_at(&mut self, agent: &str, inside: Option<u32>) -> String {
    let now = self.tree();
    let known = inside.map(|number| self.numbers.find(&who(agent), WINDOW, number).unwrap());
    let inside = known.map(|known| known.find_in(&now).unwrap());
    let now = self.numbered_for(agent);
    let text = text::look(&now, inside, &text::shown(&now, inside), true);
    self.before.entry(agent.into()).or_insert(now);
    text
  }

  pub fn look(&mut self) -> String {
    self.look_at(AGENT, None)
  }

  pub fn look_inside(&mut self, number: u32) -> String {
    self.look_at(AGENT, Some(number))
  }

  fn aims(&mut self, agent: &str, number: u32) -> Result<Aim, Trouble> {
    let now = self.tree();
    let aimed = |tree: &Tree, at: usize| Aim {
      element: None,
      control: Some(tree.nodes[at].as_control()),
      which: Some(tree.nodes[at].control),
      handle: WINDOW,
      point: Point::default(),
      is_in_sight: true,
      gets_its_click: None,
    };
    self.numbers.aim(&who(agent), WINDOW, number, now, aimed)
  }

  pub fn act(&mut self, number: u32) -> Result<(), Trouble> {
    self.aims(AGENT, number).map(drop)
  }

  #[track_caller]
  fn new_number_after_refusal(&mut self, number: u32) -> (u32, String) {
    let why = match self.act(number).unwrap_err() {
      Trouble::Renumbered(why) | Trouble::LooksDifferent(why) => why,
      other => panic!("{other:?}"),
    };
    let new = why
      .split(" is ")
      .nth(2)
      .and_then(|rest| rest.split(' ').next()?.parse().ok());
    (new.unwrap_or_else(|| panic!("{why}")), why)
  }

  pub fn writes(&mut self, control: u32, text: &str, replaces_all: bool, becomes: &str) {
    let now = self.tree();
    self.numbers.will_write(&who(AGENT), &now, Some(control));
    let id = now.nodes[now.find_control(control).unwrap()].id.clone();
    let raw = self.raws.iter_mut().find(|raw| raw.id == id).unwrap();
    (raw.value, raw.is_unread) = (Some(becomes.into()), false);
    let now = self.tree();
    self.numbers.has_written(&who(AGENT), WINDOW, &now, text, replaces_all);
  }

  fn sets(&mut self, number: u32, value: &str) {
    self.act(number).unwrap();
    self.writes(self.control(number), value, true, value);
  }

  pub fn answer(&mut self, room: usize) -> String {
    let now = self.read_and_tell_nobody();
    let text = text::changes(&self.before[AGENT], &now, &HashMap::new(), room);
    self.before.insert(AGENT.into(), now);
    text
  }
}

#[track_caller]
fn number(said: &str, name: &str) -> u32 {
  first_number_behind(said, "", name)
}

#[track_caller]
fn first_number_behind(said: &str, line: &str, name: &str) -> u32 {
  let (_, rest) = said.split_once(line).unwrap_or_else(|| panic!("no {line}: {said}"));
  let mut lines = text::numbered(rest).filter(|(_, line)| line.contains(&format!(" {name:?}")));
  lines.next().unwrap_or_else(|| panic!("no {name}: {said}")).0
}

#[test]
fn cards_let_a_form_be_filled_in_and_sent_with_the_numbers_of_one_look() {
  let names = ["Name", "Town", "Boat", "Length", "Telephone", "From", "To", "Notes"];
  let mut lines = vec![
    ("", UIA_WindowControlTypeId, "Berth"),
    (" ", UIA_TextControlTypeId, "Fill in all of it."),
  ];
  lines.extend(names.map(|name| (" ", UIA_EditControlTypeId, name)));
  lines.push((" ", UIA_ButtonControlTypeId, "Send"));
  let mut scene = Scene::of(&lines);
  let seen = scene.look();
  for name in names {
    scene.sets(number(&seen, name), &format!("the {name}"));
  }
  scene.act(number(&seen, "Send")).unwrap();
  // Of what it has written itself it hears, but the numbers are the old ones.
  let said = scene.answer(ROOM);
  assert!(
    said.contains("With the same number as before: field \"Boat\" = \"the Boat\"\n")
      && text::numbered(&said).count() == 0,
    "{said}"
  );

  let notes = scene.control(number(&seen, "Notes"));
  scene.writes(notes, " and more", false, "the Notes and more");
  scene.act(number(&seen, "Send")).unwrap();
  // The app has made something else of it.
  scene.writes(notes, "\r\nand", false, "the Notes and more\nand");
  scene.act(number(&seen, "Send")).unwrap();
  scene.writes(notes, "?", false, "The notes and more\nand?");
  let (_, why) = scene.new_number_after_refusal(number(&seen, "Send"));
  assert!(why.contains("\"The notes and more\\nand?\""), "{why}");

  for (old, new, allowed) in [("Red", "Blue", true), ("Other", "Blue", false), ("Red", "Other", false)] {
    let mut scene = Scene::of(&[
      ("", UIA_WindowControlTypeId, "Options"),
      (" ", UIA_ComboBoxControlTypeId, "Colour"),
      ("  ", UIA_TextControlTypeId, "Colour"),
      ("  ", UIA_ButtonControlTypeId, "Open"),
      (" ", UIA_CheckBoxControlTypeId, "Print"),
    ]);
    scene.says("Colour", Some("Red"));
    scene.raws[2].value = Some(old.into());
    let seen = scene.look();
    let colour = scene.control(number(&seen, "Colour"));
    let print = number(&seen, "Print");
    let before = scene.tree();
    scene.numbers.will_write(&who(AGENT), &before, Some(colour));
    scene.says("Colour", Some("Blue"));
    scene.raws[2].value = Some(new.into());
    let after = scene.tree();
    scene.numbers.has_written(&who(AGENT), WINDOW, &after, "Blue", true);
    if allowed {
      scene.act(print).unwrap();
      assert_eq!(number(&scene.look(), "Print"), print);
    } else {
      scene.new_number_after_refusal(print);
    }
  }
}

const FILES: [(&str, UIA_CONTROLTYPE_ID, &str); 8] = [
  ("", UIA_WindowControlTypeId, "Files"),
  (" ", UIA_ListControlTypeId, "All"),
  ("  ", UIA_ListItemControlTypeId, "a.txt"),
  ("   ", UIA_ButtonControlTypeId, "Delete"),
  ("  ", UIA_ListItemControlTypeId, "b.txt"),
  ("   ", UIA_ButtonControlTypeId, "Delete"),
  (" ", UIA_TextControlTypeId, "2 files"),
  (" ", UIA_ButtonControlTypeId, "Delete all"),
];

#[test]
fn cards_refuse_a_row_that_has_changed_places_with_another() {
  let mut scene = Scene::of(&FILES);
  let seen = scene.look();
  let [a, b] = ["a.txt", "b.txt"].map(|row| first_number_behind(&seen, row, "Delete"));
  let all = number(&seen, "Delete all");
  scene.raws.swap(2, 4);
  scene.raws.swap(3, 5);
  (scene.raws[3].parent, scene.raws[5].parent) = (Some(2), Some(4));
  assert_eq!([scene.act(a), scene.act(b)], [Ok(()), Ok(())]);

  // Here the controls stay, and only what they say has changed places.
  scene.renames("a.txt", "c.txt");
  scene.renames("b.txt", "a.txt");
  scene.renames("c.txt", "b.txt");
  let (now, why) = scene.new_number_after_refusal(a);
  assert!(why.contains("list item \"b.txt\"\n") && !why.contains("a.txt"), "{why}");
  scene.act(now).unwrap();
  // Now the list says the same as at first.
  scene.act(all).unwrap();
}

#[test]
fn cards_refuse_a_row_that_stands_for_another_file_while_the_list_is_scrolled() {
  let mut scene = Scene::of(&FILES).all_in_sight();
  scene.raws[1].name.clear();
  scene.raws[1].offers = vec![Offer::Scroll];
  scene.raws[1].scrolled = Some((None, Some(100.0)));
  let seen = scene.look();
  let list = scene.numbered_for(AGENT).nodes[1].number;
  assert!(
    seen.contains(&format!("{list} list (scrolls, at 100 %) [scroll]")),
    "{seen}"
  );
  let [a, b] = ["a.txt", "b.txt"].map(|row| first_number_behind(&seen, row, "Delete"));
  scene.raws[1].scrolled = Some((None, Some(0.0)));
  scene.renames("a.txt", "c.txt");
  scene.renames("b.txt", "d.txt");
  assert!(scene.aims(AGENT, list).unwrap().gets_its_click.is_some());
  assert!(
    scene
      .look_inside(list)
      .contains(&format!("{list} list (scrolls, at 0 %) [scroll]"))
  );
  let (c, why) = scene.new_number_after_refusal(a);
  assert!(why.contains("list item \"c.txt\"\n"), "{why}");
  scene.new_number_after_refusal(b);
  scene.renames("c.txt", "a.txt");
  scene.renames("d.txt", "b.txt");
  assert_eq!([scene.act(a), scene.act(b)], [Ok(()), Ok(())]);
  assert_eq!(scene.new_number_after_refusal(c).0, a);

  // The other one was there before, so it is not the first one made anew.
  scene.removes("a.txt");
  scene.renames("b.txt", "a.txt");
  let why = scene.act(a).unwrap_err().to_string();
  assert!(why.contains("it is gone"), "{why}");
  scene.act(list).unwrap();
  scene.renames("2 files", "Another folder");
  scene.new_number_after_refusal(list);
  scene.renames("Another folder", "2 files");
  scene.raws[1].id = vec![500];
  assert!(scene.act(list).is_err());
}

#[test]
fn cards_do_not_let_a_scroll_number_select_a_different_row_by_the_same_name() {
  let mut scene = Scene::of(&GUESTS).all_in_sight();
  scene.raws[1].offers = vec![Offer::Scroll];
  scene.raws[3].value = Some("Ada".into());
  scene.raws[6].value = Some("Eve".into());
  let seen = scene.look();
  let [list, row] = ["All", "Guest"].map(|name| number(&seen, name));
  scene.removes("Guest");
  let aim = scene.aims(AGENT, list).unwrap();
  assert!(matches!(
    require_full_card(Target::Control(list), &aim),
    Err(Trouble::Refused(why)) if why.contains("scroll")
  ));
  assert!(scene.act(row).is_err());

  scene.raws[1].offers.push(Offer::Set);
  let ordinary = number(&scene.look(), "All");
  assert_ne!(ordinary, list);
  require_full_card(Target::Control(ordinary), &scene.aims(AGENT, ordinary).unwrap()).unwrap();
  scene.says("Name", Some("Ada"));
  assert!(scene.act(ordinary).is_err());
}

#[test]
fn cards_keep_the_scroll_area_as_its_nested_rows_cross_forty_lines() {
  for (container, row, cell) in [
    (
      UIA_DataGridControlTypeId,
      UIA_DataItemControlTypeId,
      UIA_CustomControlTypeId,
    ),
    (UIA_TreeControlTypeId, UIA_TreeItemControlTypeId, UIA_EditControlTypeId),
    (UIA_ListControlTypeId, UIA_ListItemControlTypeId, UIA_EditControlTypeId),
    // As the lists of a Mac.
    (UIA_ListControlTypeId, UIA_GroupControlTypeId, UIA_EditControlTypeId),
  ] {
    let visible = |count| {
      let mut lines = vec![
        ("", UIA_WindowControlTypeId, "Orders"),
        (" ", UIA_PaneControlTypeId, "Scroll area"),
        ("  ", container, "Open orders"),
      ];
      for _ in 0..count {
        lines.push(("   ", row, "Order"));
        lines.push(("    ", cell, "Quantity"));
      }
      lines.push((" ", UIA_TextControlTypeId, "This week"));
      let mut scene = Scene::of(&lines).all_in_sight();
      scene.raws[1].offers = vec![Offer::Scroll];
      scene.raws[1].scrolled = Some((None, Some(0.0)));
      scene
    };
    let mut scene = visible(18);
    assert_eq!(scene.tree().nodes.len(), FEW);
    let seen = scene.look();
    let [pane, order, quantity] = ["Scroll area", "Order", "Quantity"].map(|name| number(&seen, name));
    scene.raws = visible(19).raws;
    scene.raws[1].scrolled = Some((None, Some(50.0)));
    scene.renames("Order", "Next order");
    scene.act(pane).unwrap();
    assert_eq!(number(&scene.look(), "Scroll area"), pane);
    assert!(scene.act(order).is_err());
    assert!(scene.act(quantity).is_err());
    for name in ["Open orders", "This week"] {
      scene.renames(name, "Other");
      assert!(scene.act(pane).is_err());
      scene.renames("Other", name);
    }
    scene.raws = visible(18).raws;
    scene.act(pane).unwrap();
    scene.raws[2].offers = vec![Offer::Scroll];
    let outer = number(&scene.look(), "Scroll area");
    scene.renames("Order", "Next order");
    assert!(scene.act(outer).is_err());
    scene.raws = visible(18).raws;
    scene.raws[2].id = scene.raws[1].id.clone();
    assert!(scene.act(pane).is_err());
  }
}

#[test]
fn cards_keep_a_scroll_area_while_one_without_a_name_scrolls_beside_it() {
  let mut scene = Scene::of(&[
    ("", UIA_WindowControlTypeId, "Files"),
    (" ", UIA_PaneControlTypeId, ""),
    ("  ", UIA_ListControlTypeId, "Places"),
    ("   ", UIA_ListItemControlTypeId, "Desktop"),
    (" ", UIA_PaneControlTypeId, ""),
    ("  ", UIA_ListControlTypeId, "Documents"),
    ("   ", UIA_ListItemControlTypeId, "a.txt"),
  ])
  .all_in_sight();
  for pane in [1, 4] {
    scene.raws[pane].offers = vec![Offer::Scroll];
    scene.raws[pane].scrolled = Some((None, Some(0.0)));
  }
  scene.look();
  let tree = scene.numbered_for(AGENT);
  let [places, documents, file] = [1, 4, 6].map(|at| tree.nodes[at].number);
  scene.raws[4].scrolled = Some((None, Some(50.0)));
  scene.act(places).unwrap();
  scene.raws[4].is_enabled = false;
  assert!(scene.act(places).is_err());
  scene.raws[4].is_enabled = true;
  scene.renames("a.txt", "b.txt");
  scene.act(documents).unwrap();
  assert!(scene.act(file).is_err());
}

const QUESTION: [(&str, UIA_CONTROLTYPE_ID, &str); 5] = [
  ("", UIA_WindowControlTypeId, "Shop"),
  (" ", UIA_TextControlTypeId, "Delete one file?"),
  (" ", UIA_EditControlTypeId, "Which"),
  (" ", UIA_ButtonControlTypeId, "Yes"),
  (" ", UIA_ButtonControlTypeId, "No"),
];

#[test]
fn cards_say_of_a_value_that_it_was_not_read() {
  let mut scene = Scene::of(&QUESTION);
  scene.says("Which", None);
  let seen = scene.look();
  assert!(seen.contains("its value could not be read"), "{seen}");
  let unread = number(&seen, "Yes");
  scene.act(unread).unwrap();
  scene.says("Which", Some("a.txt"));
  let (read, why) = scene.new_number_after_refusal(unread);
  assert!(why.contains("field \"Which\" = \"a.txt\""), "{why}");
  scene.act(read).unwrap();
  scene.says("Which", None);
  assert_eq!(scene.new_number_after_refusal(read).0, unread);
}

#[test]
fn cards_say_of_every_kind_that_it_was_not_read_to_its_end() {
  let mut scene = Scene::of(&QUESTION);
  scene.raws[3].lacks_some_inside = true;
  let seen = scene.look();
  assert!(seen.contains("button \"Yes\" (not read to its end)\n"), "{seen}");
  let yes = number(&seen, "Yes");
  scene.act(yes).unwrap();
  scene.raws[3].lacks_some_inside = false;
  let (_, why) = scene.new_number_after_refusal(yes);
  assert!(why.contains("button \"Yes\"\n"), "{why}");
}

#[test]
fn cards_refuse_the_same_button_under_another_question() {
  let mut scene = Scene::of(&QUESTION);
  let yes = number(&scene.look(), "Yes");
  scene.renames("Delete one file?", "Delete all files?");
  let (now, why) = scene.new_number_after_refusal(yes);
  assert!(
    why.contains("\n  ")
      && why.contains("text \"Delete all files?\"\n")
      && why.contains(&format!("{now} button \"Yes\"\n")),
    "{why}"
  );
  scene.act(now).unwrap();
}

#[test]
fn cards_have_all_of_a_box_of_forty_lines_and_of_a_larger_one_what_is_nearest() {
  let of = |count: usize| {
    let names: Vec<_> = (0..count).map(|at| format!("Line {at}")).collect();
    let mut lines = vec![
      ("", UIA_WindowControlTypeId, "Shop"),
      (" ", UIA_TextControlTypeId, "Far"),
      (" ", UIA_GroupControlTypeId, "Options"),
    ];
    lines.extend(names.iter().map(|name| ("  ", UIA_TextControlTypeId, &**name)));
    lines[13] = ("  ", UIA_ButtonControlTypeId, "Use");
    Scene::of(&lines)
  };
  let is_refused = |count: usize, line: usize| {
    let mut scene = of(count);
    let r#use = number(&scene.look(), "Use");
    scene.renames(&format!("Line {line}"), "Other");
    scene.act(r#use).is_err()
  };
  // The button stands in place of line 10, and the box itself is a line as well.
  for line in [0, 9, 11, 38] {
    assert!(is_refused(39, line), "{line}");
  }
  let near: Vec<_> = (0..40).filter(|line| *line != 10 && is_refused(40, *line)).collect();
  assert_eq!(near, [5, 6, 7, 8, 9, 11, 12]);
  for (name, new, is_near) in [
    ("Far", "Farther", false),
    ("Options", "Other", true),
    ("Shop", "Store", true),
  ] {
    let mut scene = of(40);
    let r#use = number(&scene.look(), "Use");
    scene.renames(name, new);
    assert_eq!(scene.act(r#use).is_err(), is_near, "{name}");
  }
}

#[test]
fn cards_are_new_with_a_clock_beside_a_button_and_not_with_one_far_from_it() {
  let mut scene = Scene::of(&QUESTION);
  scene.renames("Delete one file?", "12:00");
  let mut yes = number(&scene.look(), "Yes");
  for (now, next) in [("12:00", "12:01"), ("12:01", "12:02")] {
    scene.renames(now, next);
    let (new, why) = scene.new_number_after_refusal(yes);
    assert!(why.contains(next), "{why}");
    scene.act(new).unwrap();
    yes = new;
  }

  let names: Vec<_> = (0..45).map(|at| format!("Line {at}")).collect();
  let mut lines = vec![
    ("", UIA_WindowControlTypeId, "Shop"),
    (" ", UIA_TextControlTypeId, "12:00"),
  ];
  lines.extend(names.iter().map(|name| (" ", UIA_TextControlTypeId, &**name)));
  lines.push((" ", UIA_ButtonControlTypeId, "Pay"));
  let mut scene = Scene::of(&lines);
  let pay = number(&scene.look(), "Pay");
  scene.renames("12:00", "12:01");
  scene.act(pay).unwrap();
  let said = scene.answer(ROOM);
  assert!(said.contains("text \"12:01\"\n") && !said.contains("Pay"), "{said}");
}

#[test]
fn cards_go_whole_into_an_answer_or_not_at_all() {
  let mut lines = QUESTION.to_vec();
  lines.extend(FILES[1..6].iter().copied());
  let mut scene = Scene::of(&lines);
  scene.look();
  scene.renames("Delete one file?", "Delete all files?");
  scene.renames("a.txt", "c.txt");
  let said = scene.answer(150);
  // Of the window all lines are near what is directly in it, and for them there is no room.
  let delete = first_number_behind(&said, "c.txt", "Delete");
  assert!(
    !said.contains("Yes") && said.contains("\n... and 6 more have a new number."),
    "{said}"
  );
  scene.act(delete).unwrap();
  assert_eq!(said.lines().next(), Some("window \"Shop\""));
  assert_eq!(scene.answer(150), "");
}

#[test]
fn cards_are_the_same_for_a_control_that_was_gone_or_is_made_anew() {
  let mut scene = Scene::of(&QUESTION);
  let seen = scene.look();
  let yes = number(&seen, "Yes");
  let gone = scene.removes("Yes");
  let why = scene.act(yes).unwrap_err().to_string();
  assert!(why.contains("it is gone"), "{why}");
  scene.raws.insert(3, gone[0].clone());
  scene.act(yes).unwrap();
  for raw in &mut scene.raws[1..] {
    raw.id[0] += 100;
  }
  assert_eq!(
    text::numbered(&scene.look()).collect::<Vec<_>>(),
    text::numbered(&seen).collect::<Vec<_>>()
  );
  scene.act(yes).unwrap();

  // Where not all was read, the old one can still be there.
  let mut scene = Scene::of(&FILES);
  let first = first_number_behind(&scene.look(), "a.txt", "Delete");
  scene.raws[7].lacks_some_inside = true;
  scene.act(first).unwrap();
  for raw in &mut scene.raws[2..4] {
    raw.id[0] += 100;
  }
  scene.act(first).unwrap_err();

  // Of two that say the same nobody knows then which is which.
  let mut scene = Scene::of(&FILES);
  scene.renames("b.txt", "a.txt");
  let seen = scene.look();
  let first = first_number_behind(&seen, "a.txt", "Delete");
  for raw in &mut scene.raws[2..6] {
    raw.id[0] += 100;
  }
  assert!(scene.act(first).is_err());
}

#[test]
fn cards_do_not_count_with_a_player_that_counts_in_the_title() {
  let mut scene = Scene::of(&QUESTION);
  scene.renames("Shop", "9:59 of 12:10, Song 2");
  let yes = number(&scene.look(), "Yes");
  scene.renames("9:59 of 12:10, Song 2", "10:00 of 12:10, Song 2");
  scene.act(yes).unwrap();
  assert_eq!(text::numbered(&scene.answer(ROOM)).count(), 0);
  scene.renames("10:00 of 12:10, Song 2", "0:01 of 4:20, Other song");
  scene.new_number_after_refusal(yes);
}

#[test]
fn cards_of_one_agent_know_nothing_of_what_another_has_written() {
  let mut scene = Scene::of(&QUESTION);
  let [mine, theirs] = [AGENT, "other"].map(|agent| scene.look_at(agent, None));
  let [yes, their_yes] = [&mine, &theirs].map(|seen| number(seen, "Yes"));
  assert!(matches!(scene.aims("other", yes), Err(Trouble::Refused(_))));
  scene.sets(number(&mine, "Which"), "a.txt");
  scene.act(yes).unwrap();
  let refused = scene.aims("other", their_yes).unwrap_err().to_string();
  assert!(refused.contains("\"a.txt\""), "{refused}");
}

#[test]
fn cards_leave_out_what_only_passes_unless_the_line_says_nothing_else() {
  let mut lines = QUESTION.to_vec();
  lines.push((" ", UIA_CheckBoxControlTypeId, "All"));
  lines.push((" ", UIA_CheckBoxControlTypeId, ""));
  let mut scene = Scene::of(&lines);
  for at in [5, 6] {
    scene.raws[at].ticked = Some(ToggleState_Off.0);
  }
  let yes = number(&scene.look(), "Yes");
  scene.raws[1].is_offscreen = true;
  scene.raws[3].has_focus = true;
  scene.raws[4].is_enabled = false;
  (scene.raws[5].ticked, scene.raws[5].is_chosen) = (Some(ToggleState_On.0), true);
  scene.act(yes).unwrap();
  let says = |lines: [&str; 2]| {
    lines
      .map(|line| format!("With the same number as before: {line}\n"))
      .concat()
  };
  assert_eq!(
    scene.answer(ROOM),
    says(["button \"No\" (disabled)", "checkbox \"All\" (ticked, chosen)"])
  );
  scene.raws[3].has_focus = false;
  scene.raws[4].is_enabled = true;
  scene.raws[5].is_chosen = false;
  assert_eq!(scene.answer(ROOM), says(["button \"No\"", "checkbox \"All\" (ticked)"]));
  scene.raws[6].ticked = Some(ToggleState_On.0);
  let (_, why) = scene.new_number_after_refusal(yes);
  // It is near all the same, and so it is there.
  assert!(why.contains("text \"Delete one file?\" out of sight\n"), "{why}");
}

#[test]
fn cards_tell_what_has_only_got_more_lines_from_all_else() {
  let with_more = |more: &[(&'static str, UIA_CONTROLTYPE_ID, &'static str)]| {
    let mut scene = Scene::of(&QUESTION);
    let yes = number(&scene.look(), "Yes");
    let mut lines = QUESTION.to_vec();
    lines.extend(more);
    scene.raws = Scene::of(&lines).raws;
    (scene, yes)
  };
  let (mut scene, yes) = with_more(&[(" ", UIA_ToolTipControlTypeId, "Deletes it for good")]);
  assert!(matches!(scene.act(yes), Err(Trouble::LooksDifferent(_))));
  scene.renames("Delete one file?", "Delete all files?");
  assert!(matches!(scene.act(yes), Err(Trouble::Renumbered(_))));
  scene.raws.pop();
  assert!(matches!(scene.act(yes), Err(Trouble::Renumbered(_))));
}

#[test]
fn cards_have_all_of_a_long_text_also_where_a_line_is_cut() {
  let mut scene = Scene::of(&QUESTION);
  let long = |middle: &str| format!("{}{middle}{}", "a".repeat(400), "z".repeat(400));
  scene.says("Which", Some(&long("1m1")));
  let seen = scene.look();
  assert!(
    seen.contains("(803 characters, look inside") && !seen.contains("1m1"),
    "{seen}"
  );
  scene.says("Which", Some(&long("2m2")));
  scene.new_number_after_refusal(number(&seen, "Yes"));
}

#[test]
fn cards_stand_with_what_a_look_inside_something_shows() {
  let mut lines = FILES.to_vec();
  lines.insert(6, (" ", UIA_GroupControlTypeId, "Rest"));
  let names: Vec<_> = (0..40).map(|at| format!("Line {at}")).collect();
  lines.extend(names.iter().map(|name| (" ", UIA_TextControlTypeId, &**name)));
  let mut scene = Scene::of(&lines);
  let seen = scene.look();
  let said = scene.look_inside(first_number_behind(&seen, "b.txt", "Delete"));
  // The names of what it stands in, its row, and nothing else. What is only there for its sake has no number unless all that
  // stands near that is there too.
  let numbers: Vec<_> = text::numbered(&seen).map(|(number, _)| number).collect();
  assert_eq!(
    said,
    format!(
      "window \"Files\"\n  list \"All\"\n    {} list item \"b.txt\"\n      {} button \"Delete\"\n",
      numbers[4], numbers[5]
    )
  );
  let said = scene.look_inside(number(&seen, "Line 20"));
  let lines: Vec<_> = said.lines().map(str::trim_start).collect();
  assert_eq!(
    (lines.len(), lines[1], lines[7]),
    (9, "text \"Line 15\"", "text \"Line 21\"")
  );
  assert_eq!(text::numbered(&said).count(), 1, "{said}");
}

fn numbers_that_a_look_leads_to(scene: &mut Scene) -> HashSet<u32> {
  let (mut found, mut looked_inside) = (HashSet::new(), HashSet::new());
  let mut texts = vec![scene.look()];
  while let Some(text) = texts.pop() {
    let numbers: HashSet<_> = text::numbered(&text).map(|(number, _)| number).collect();
    for named in text
      .lines()
      .filter_map(|line| line.rsplit_once("look inside ")?.1.parse().ok())
    {
      assert!(numbers.contains(&named), "{named} in\n{text}");
      if looked_inside.insert(named) {
        texts.push(scene.look_inside(named));
      }
    }
    found.extend(numbers);
  }
  found
}

#[test]
fn cards_give_no_number_for_which_a_look_has_no_room_and_lead_to_it() {
  let mut lines = vec![("", UIA_WindowControlTypeId, "Guests")];
  for _ in 0..6 {
    lines.push((" ", UIA_GroupControlTypeId, "Section"));
    for _ in 0..6 {
      lines.push(("  ", UIA_GroupControlTypeId, "Guest"));
      lines.extend([("   ", UIA_TextControlTypeId, "A text with as many as forty letters 123"); 8]);
      lines.extend([("   ", UIA_ButtonControlTypeId, "Change"); 8]);
      lines.push(("   ", UIA_ButtonControlTypeId, "Delete"));
    }
  }
  let mut scene = Scene::of(&lines).all_in_sight();
  let seen = scene.look();
  let at_once = text::numbered(&seen).count();
  assert!(
    at_once > 150 && seen.starts_with("What has no number here has more near it"),
    "{at_once} {seen}"
  );
  let all: HashSet<_> = scene
    .read_and_tell_nobody()
    .nodes
    .iter()
    .map(|node| node.number)
    .collect();
  let found = numbers_that_a_look_leads_to(&mut scene);
  assert_eq!(found, all);
  for number in found.into_iter().filter(|number| number % 50 == 0) {
    scene.act(number).unwrap();
  }
}

#[test]
fn cards_send_nobody_to_look_inside_the_same_again() {
  let names: Vec<_> = (0..12).map(|row| format!("Guest {row}")).collect();
  let long = "a word ".repeat(16);
  let mut lines = vec![
    ("", UIA_WindowControlTypeId, "Table"),
    (" ", UIA_ListControlTypeId, "All"),
  ];
  for (row, name) in names.iter().enumerate() {
    lines.push(("  ", UIA_ListItemControlTypeId, name));
    lines.extend(
      [("   ", UIA_TextControlTypeId, if row < 8 { "Word" } else { &*long }); 38][..if row < 8 { 8 } else { 38 }]
        .iter(),
    );
    lines.push(("   ", UIA_ButtonControlTypeId, "Delete"));
  }
  let mut scene = Scene::of(&lines).all_in_sight();
  let seen = scene.look();
  let list = number(&seen, "All");
  let sends_there = format!(": look inside {list}\n");
  assert!(
    seen.contains(&format!("    list item \"Guest 11\"{sends_there}")),
    "{seen}"
  );
  let inside = scene.look_inside(list);
  assert!(
    inside.contains("    list item \"Guest 11\"\n") && !inside.contains(&sends_there),
    "{inside}"
  );
  assert!(
    inside.contains("wait for something that only its row or box has") && inside.contains("it takes the first"),
    "{inside}"
  );
  // What `waitFor` shows of a row has the numbers of all in it.
  let now = scene.read_and_tell_nobody();
  let row = now.nodes.iter().position(|node| node.name == "Guest 11").unwrap();
  let card = text::with_its_card(&now, row, usize::MAX).unwrap();
  assert_eq!(text::numbered(&card).count(), 40, "{card}");
  scene.act(number(&card, "Delete")).unwrap();
}

#[test]
fn cards_show_as_much_of_a_row_of_thousands_as_there_is_room_for_and_each_with_its_number() {
  let names: Vec<_> = (0..2000).map(|at| format!("Button {at}")).collect();
  let mut lines = FILES[..3].to_vec();
  lines.extend(names.iter().map(|name| ("   ", UIA_ButtonControlTypeId, &**name)));
  lines.push((" ", UIA_ButtonControlTypeId, "Delete all"));
  let mut scene = Scene::of(&lines).all_in_sight();
  let seen = scene.look();
  let row = number(&seen, "a.txt");
  for text in [&seen, &scene.look_inside(row)] {
    assert!(text::numbered(text).count() > 200, "{text}");
    assert!(!text.contains("What has no number here"), "{text}");
  }
  // It does not scroll, and all that is in it is in sight.
  let inside = scene.look_inside(row);
  assert!(
    inside.contains(" more, wait for one by its name: `waitFor` with `control`") && !inside.contains("scroll"),
    "{inside}"
  );
  let far = "Button 1500";
  assert!(!inside.contains(far), "{inside}");
  let now = scene.read_and_tell_nobody();
  let at = now.nodes.iter().position(|node| node.name == far).unwrap();
  let card = text::with_its_card(&now, at, usize::MAX).unwrap();
  scene.act(number(&card, far)).unwrap();
  let button = number(&seen, "Button 100");
  scene.act(button).unwrap();
  let inside = scene.look_inside(button);
  assert!(
    inside.contains("list item \"a.txt\"\n") && text::numbered(&inside).count() == 1,
    "{inside}"
  );
  for (name, is_near) in [
    ("Button 94", false),
    ("Button 95", true),
    ("Button 102", true),
    ("Button 103", false),
  ] {
    scene.renames(name, "Other");
    assert_eq!(scene.act(button).is_err(), is_near, "{name}");
    scene.renames("Other", name);
  }
  scene.renames("a.txt", "b.txt");
  scene.new_number_after_refusal(button);
}

#[test]
fn cards_have_all_of_a_row_of_forty_lines_also_in_a_larger_one() {
  let of = |count: usize| {
    let mut lines = vec![
      ("", UIA_WindowControlTypeId, "Board"),
      (" ", UIA_ListControlTypeId, "Columns"),
      ("  ", UIA_ListItemControlTypeId, "Open"),
      ("   ", UIA_ListControlTypeId, "Tasks"),
    ];
    for name in ["First", "Second"] {
      lines.push(("    ", UIA_ListItemControlTypeId, ""));
      lines.push(("     ", UIA_TextControlTypeId, name));
      lines.extend([("     ", UIA_TextControlTypeId, "Words"); 40][..count - 3].iter());
      lines.push(("     ", UIA_ButtonControlTypeId, "Delete"));
    }
    Scene::of(&lines).all_in_sight()
  };
  // With another one in a column, and alone if it has more than forty lines itself.
  for (count, near) in [
    (19, [true, true]),
    (20, [false, true]),
    (40, [false, true]),
    (41, [false, false]),
  ] {
    let is_refused = |name: &str| {
      let mut scene = of(count);
      let delete = scene
        .read_and_tell_nobody()
        .nodes
        .iter()
        .rfind(|node| node.name == "Delete")
        .unwrap()
        .number;
      scene.renames(name, "Third");
      scene.act(delete).is_err()
    };
    assert_eq!(["First", "Second"].map(is_refused), near, "{count}");
  }
}

#[test]
fn cards_leave_the_number_out_of_a_refusal_that_has_no_room_for_them() {
  let mut scene = Scene::of(&QUESTION);
  for at in 0..30 {
    let mut raw = scene.raws[1].clone();
    (raw.id, raw.name) = (vec![100 + at], format!("{at} {}", "long ".repeat(50)));
    scene.raws.push(raw);
  }
  let yes = number(&scene.look(), "Yes");
  scene.renames("Delete one file?", "Delete all files?");
  let why = scene.act(yes).unwrap_err().to_string();
  let new = scene.read_and_tell_nobody().nodes[3].number;
  assert!(
    why.contains("no room here for all of it") && !why.contains(&new.to_string()) && text::numbered(&why).count() == 0,
    "{why}"
  );
  assert_eq!(number(&scene.look(), "Yes"), new);
  scene.act(new).unwrap();
}

#[test]
fn cards_say_which_part_of_a_control_the_agent_has_not_read() {
  let names: Vec<_> = (0..45).map(|at| format!("Line {at}")).collect();
  let mut lines = vec![("", UIA_WindowControlTypeId, "Shop")];
  lines.extend(names.iter().map(|name| (" ", UIA_TextControlTypeId, &**name)));
  lines.splice(
    20..20,
    [
      (" ", UIA_HyperlinkControlTypeId, "Shoe"),
      ("  ", UIA_TextControlTypeId, "Leather"),
      ("  ", UIA_TextControlTypeId, "In stock"),
    ],
  );
  let buy = |around: &Raw, parent: usize| Raw {
    parent: Some(parent),
    id: vec![100],
    kind: UIA_ButtonControlTypeId.0,
    name: "Buy now".into(),
    offers: vec![Offer::Press],
    ..around.clone()
  };
  let mut scene = Scene::of(&lines);
  let shoe = number(&scene.look(), "Shoe");
  assert_eq!(scene.aims(AGENT, shoe).unwrap().gets_its_click, None);
  scene.raws.insert(23, buy(&scene.raws[20], 20));
  scene.read_and_tell_nobody();
  let gets_it = scene.aims(AGENT, shoe).unwrap().gets_its_click;
  assert_eq!(gets_it.as_deref(), Some("button \"Buy now\""));

  // In a row it stands on the card.
  let mut scene = Scene::of(&FILES[..3]);
  let before = number(&scene.look(), "a.txt");
  scene.raws.push(buy(&scene.raws[2], 2));
  assert!(matches!(scene.act(before), Err(Trouble::Renumbered(_))));
  let row = number(&scene.look(), "a.txt");
  assert_eq!(scene.aims(AGENT, row).unwrap().gets_its_click, None);
}

const GUESTS: [(&str, UIA_CONTROLTYPE_ID, &str); 8] = [
  ("", UIA_WindowControlTypeId, "Guests"),
  (" ", UIA_ListControlTypeId, "All"),
  ("  ", UIA_ListItemControlTypeId, "Guest"),
  ("   ", UIA_EditControlTypeId, "Name"),
  ("   ", UIA_ButtonControlTypeId, "Save"),
  ("  ", UIA_ListItemControlTypeId, "Guest"),
  ("   ", UIA_EditControlTypeId, "Name"),
  ("   ", UIA_ButtonControlTypeId, "Save"),
];

#[test]
fn cards_know_which_of_two_rows_was_written_into_that_said_the_same() {
  let mut scene = Scene::of(&GUESTS);
  scene.look();
  let [field, save, other] = [3, 4, 7].map(|at| scene.read_and_tell_nobody().nodes[at].number);
  scene.sets(field, "Ada");
  scene.act(save).unwrap();
  scene.act(other).unwrap();
  // Nobody has written this.
  scene.raws[6].value = Some("Ada".into());
  scene.act(save).unwrap();
  scene.new_number_after_refusal(other);
}

#[test]
fn cards_begin_behind_the_numbers_of_a_program_before() {
  let mut scene = Scene::of(&QUESTION);
  scene.numbers.go_on_after(1000);
  assert_eq!(number(&scene.look(), "Shop"), 1001);
}
