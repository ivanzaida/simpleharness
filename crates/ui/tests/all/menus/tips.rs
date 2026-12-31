use lurq::core::{ElementRef, Signal};
use lurq::ui::MenuKeys;
use simpleharness_ui::controls::{spinner, tipped};
use simpleharness_ui::menu::{Line, item, search};

use super::{Heard, LONG, REST, opens_at};
use crate::support::Screen;

const LINES: usize = 5;

fn whole(at: usize) -> String {
  format!("{at} {LONG}")
}

/// Whoever opens it finds the pointer on none of its lines.
fn long_lines(left: f32, size: (u32, u32), is_searched: bool) -> (Screen, Heard) {
  let heard = Heard::default();
  let (text, keys) = (Signal::new(String::new()), MenuKeys::new(ElementRef::new()));
  let hears = heard.clone();
  let (mut screen, _) = opens_at((left, 200.0), size, move |_, menu| {
    let lines = (0..LINES).map(|at| {
      let line = item(&whole(at)).id(format!("line-{at}")).keeps_open(true);
      let line = line.on_select(hears.hears(&format!("line-{at}")));
      if at == 2 { line.beside("· 12") } else { line }
    });
    let menu = menu.items(lines);
    match is_searched {
      true => menu.keeps_focus(&keys).child(search("Find", &text, &keys)),
      false => menu,
    }
  });
  screen.click("opens");
  screen.settle();
  (screen, heard)
}

#[track_caller]
fn stands_clear_of_the_menu(screen: &mut Screen) {
  let menu = screen.bounds("menu");
  let width = screen.window().info().logical_width();
  let painted = screen.painted();
  let tip = painted.last().map(|tip| (tip.x, tip.y, tip.width, tip.height)).unwrap();
  let is_beside = tip.0 >= menu.x + menu.width || tip.0 + tip.2 <= menu.x;
  let is_below_or_above = tip.1 >= menu.y + menu.height || tip.1 + tip.3 <= menu.y;
  assert!(is_beside || is_below_or_above, "{menu:?} has over it {tip:?}");
  assert!(tip.0 >= 0.0 && tip.0 + tip.2 <= width, "{tip:?}");
}

#[test]
fn menus_lay_no_tip_over_the_line_that_is_pressed_next() {
  for (what, left, size, is_searched) in [
    ("right", 40.0, (700, 600), false),
    ("left", 400.0, (700, 600), false),
    ("narrow", 100.0, (500, 600), false),
    ("search", 40.0, (700, 600), true),
  ] {
    let (mut screen, heard) = long_lines(left, size, is_searched);
    for (from, to) in (1..LINES).flat_map(|at| [(at - 1, at), (at, at - 1)]) {
      screen.leave();
      let line = screen.bounds(&format!("line-{from}"));
      screen.hover_at(line.x + 60.0, line.y + line.height / 2.0);
      screen.wait(REST);
      assert_eq!(screen.texts().matches(&whole(from)).count(), 2, "{what} {from}");
      stands_clear_of_the_menu(&mut screen);
      if (from, to) == (1, 2) {
        screen.picture(&format!("menus-tip-{what}"));
      }
      screen.click(&format!("line-{to}"));
      screen.settle();
      assert_eq!(heard.take(), [format!("line-{to}")], "{what}, after {from}");
    }
  }
}

#[test]
fn menus_keep_a_tip_in_a_window_that_got_narrower_or_wider_since_it_was_made() {
  for (first, now) in [((900, 600), (500, 600)), ((500, 600), (900, 600))] {
    let (mut screen, _) = long_lines(100.0, first, false);
    screen.key("Escape");
    screen.settle();
    screen.resize(now.0, now.1);
    screen.settle();
    screen.click("opens");
    screen.settle();
    screen.leave();
    screen.hover("line-1");
    screen.wait(REST);
    assert_eq!(screen.texts().matches(&whole(1)).count(), 2);
    stands_clear_of_the_menu(&mut screen);
    let (menu, tip) = (screen.bounds("menu"), screen.painted().last().map(|tip| tip.x).unwrap());
    let is_beside = tip >= menu.x + menu.width;
    assert_eq!(is_beside, now.0 == 900, "{first:?} to {now:?}");
  }
}

#[test]
fn menus_say_a_long_name_to_the_keyboard_as_well() {
  let (mut screen, _) = long_lines(40.0, (700, 600), false);
  screen.key("Down");
  screen.key("Up");
  screen.wait(REST);
  assert_eq!(screen.focus().as_deref(), Some("line-0"));
  assert_eq!(screen.texts().matches(&whole(0)).count(), 2);
  stands_clear_of_the_menu(&mut screen);
}

#[test]
fn menus_lay_the_tip_of_a_button_or_a_sign_in_them_beside_them() {
  let heard = Heard::default();
  let hears = heard.clone();
  let (mut screen, _) = opens_at((40.0, 40.0), (700, 600), move |ctx, menu| {
    let waits = tipped("Waiting for your browser", spinner());
    let back = menu.back(ctx, "back", "Codex", [], hears.hears("back"));
    let first = item("Figma")
      .id("figma")
      .switch(true)
      .leading(waits)
      .helps("Cancel", || {});
    let second = item("Linear")
      .id("linear")
      .keeps_open(true)
      .on_select(hears.hears("linear"));
    back.items([
      second.clone().id("postgres").on_select(hears.hears("postgres")),
      first,
      second,
    ])
  });
  screen.click("opens");
  screen.settle();
  for (rests_on, says, next) in [
    ("figma", "Waiting for your browser", "postgres"),
    ("figma", "Waiting for your browser", "linear"),
    ("back", "Back from Codex", "postgres"),
  ] {
    screen.leave();
    screen.wait(REST);
    let place = screen.bounds(rests_on);
    screen.hover_at(place.x + 16.0, place.y + place.height / 2.0);
    screen.wait(REST);
    assert!(screen.shows(says), "{rests_on} {place:?}");
    stands_clear_of_the_menu(&mut screen);
    screen.click(next);
    screen.settle();
    let said = heard.take();
    assert!(
      said.contains(&next.to_owned()) && !said.contains(&"back".to_owned()),
      "{said:?}"
    );
  }
}
