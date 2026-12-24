use super::*;

const FIRST: ChatId = 1000;
const ALL: ChatId = 120;
const LAST: ChatId = FIRST + ALL - 1;

/// All in one project, and all shown.
fn with_all(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.settle();
  let more = format!("{}-show-more", project(FERRY_TIMES));
  while screen.is_there(&more) {
    screen.scroll("sidebar", 100_000.0);
    screen.click(&more);
    screen.settle();
  }
  screen.scroll("sidebar", -100_000.0);
  screen.settle();
  screen
}

fn only_many() -> Stage {
  let mut world = scene::world();
  world.chats.clear();
  world.settings.projects.retain(|own| own.folder == FERRY_TIMES);
  world.chats.extend(many(FERRY_TIMES, ALL));
  Stage::with(world)
}

/// Out of view and out of what is built beside it.
fn scrolls_away(screen: &mut Screen) {
  screen.settle();
  screen.scroll("sidebar", 1600.0);
  screen.settle();
}

#[test]
fn sidebar_builds_no_rows_that_are_far_out_of_view() {
  let stage = only_many();
  let mut screen = with_all(&stage);
  let height = |screen: &mut Screen| screen.bounds(&chat(LAST)).y - screen.bounds(&chat(FIRST)).y;
  assert_eq!(height(&mut screen), 32.0 * (ALL - 1) as f32);
  for _ in 0..2 {
    let rows = rows(&screen);
    assert!(rows.len() <= 40, "{rows:?}");
    scrolls_away(&mut screen);
  }
  assert_eq!(rows_to_the_end(&mut screen).len(), 1 + ALL as usize);
}

#[test]
fn sidebar_keeps_a_half_written_name_out_of_view() {
  let stage = only_many();
  let mut screen = with_all(&stage);
  let third = chat(FIRST + 2);
  screen.right_click(&third);
  screen.settle();
  screen.click("chat-rename");
  screen.settle();
  screen.write("Half a na");
  scrolls_away(&mut screen);
  assert_eq!(screen.value("chat-name"), "Half a na");
  assert!(!screen.in_view("chat-name"));
  screen.write("me");
  screen.key("Enter");
  screen.until("it is saved", |screen| !screen.is_there("chat-name"));
  assert!(!screen.is_there(&third), "nothing holds it any longer");
  screen.scroll("sidebar", -100_000.0);
  assert!(screen.text(&third).contains("Half a name"));
}

#[test]
fn sidebar_goes_on_with_tab_from_a_row_out_of_view() {
  let stage = only_many();
  let mut screen = with_all(&stage);
  screen.click("sidebar-add");
  screen.key("Tab");
  assert_eq!(screen.focus(), Some(project(FERRY_TIMES)));
  // After the heading come its two buttons, and after each chat its own.
  for (key, times, id) in [
    ("Tab", 3, FIRST),
    ("Tab", 2, FIRST + 1),
    ("Tab", 2, FIRST + 2),
    ("Shift+Tab", 2, FIRST + 1),
  ] {
    scrolls_away(&mut screen);
    assert!(!screen.in_view(&chat(FIRST)) && !screen.is_there(&chat(FIRST + 5)));
    screen.hold(key, times);
    screen.settle();
    assert!(screen.focus() == Some(chat(id)) && screen.in_view(&chat(id)), "{key}");
  }
}
