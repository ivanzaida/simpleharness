use super::*;

const FIRST: ChatId = 1000;
const ALL: ChatId = 120;
const LAST: ChatId = FIRST + ALL - 1;

fn with_all_shown(stage: &Stage) -> Screen<'_> {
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

fn scrolls_past_all_that_is_built(screen: &mut Screen) {
  screen.settle();
  screen.scroll("sidebar", 1600.0);
  screen.settle();
}

#[test]
fn sidebar_builds_no_rows_that_are_far_out_of_view() {
  let stage = only_many();
  let mut screen = with_all_shown(&stage);
  let height = |screen: &mut Screen| screen.bounds(&chat(LAST)).y - screen.bounds(&chat(FIRST)).y;
  assert_eq!(height(&mut screen), 32.0 * (ALL - 1) as f32);
  for _ in 0..2 {
    let rows = rows(&screen);
    assert!(rows.len() <= 40, "{rows:?}");
    scrolls_past_all_that_is_built(&mut screen);
  }
  assert_eq!(rows_to_the_end(&mut screen).len(), 1 + ALL as usize);
}

fn missing_in_view(screen: &mut Screen) -> Vec<ChatId> {
  let ids = screen.ids("chat-");
  let built: BTreeSet<ChatId> = ids.iter().filter_map(|id| id["chat-".len()..].parse().ok()).collect();
  let Some((first, last)) = built.first().zip(built.last()) else {
    return Vec::new();
  };
  let top = screen.bounds(&chat(*first)).y;
  let view = screen.bounds("sidebar-add").y + 30.0..screen.bounds("sidebar-settings").y;
  let is_in_view = |id: &ChatId| view.contains(&(top + 32.0 * (id - first) as f32 + 16.0));
  let in_view = (*first..=*last).filter(is_in_view);
  in_view.filter(|id| !built.contains(id)).collect()
}

#[test]
fn sidebar_lacks_no_row_in_any_frame_of_a_jump_to_a_chat_far_down() {
  type Begins = fn(&Stage) -> Screen<'_>;
  let ways: [(&str, Begins); 3] = [
    ("all are shown", with_all_shown),
    ("the first ten are shown", |stage| Screen::on(stage)),
    ("folded", |stage| {
      let mut screen = Screen::on(stage);
      screen.settle();
      screen.click(&project(FERRY_TIMES));
      screen
    }),
  ];
  for (way, begins) in ways {
    let stage = only_many();
    let mut screen = begins(&stage);
    // Under the pointer lurq lays out once more, and that would hide it.
    screen.leave();
    screen.settle();
    for far in [FIRST + 80, FIRST + 20, LAST] {
      screen.desk.places.go(Place::Chat(far));
      for frame in 0..6 {
        screen.turn();
        assert_eq!(missing_in_view(&mut screen), [0; 0], "{way}, {far}, frame {frame}");
      }
      assert!(screen.in_view(&chat(far)), "{way}, {far}");
      screen.settle();
    }
  }
}

#[test]
fn sidebar_keeps_a_half_written_name_out_of_view() {
  let stage = only_many();
  let mut screen = with_all_shown(&stage);
  let third = chat(FIRST + 2);
  screen.right_click(&third);
  screen.settle();
  screen.click("chat-rename");
  screen.settle();
  screen.write("Half a na");
  scrolls_past_all_that_is_built(&mut screen);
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
  let mut screen = with_all_shown(&stage);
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
    scrolls_past_all_that_is_built(&mut screen);
    assert!(!screen.in_view(&chat(FIRST)) && !screen.is_there(&chat(FIRST + 5)));
    screen.hold(key, times);
    screen.settle();
    assert!(screen.focus() == Some(chat(id)) && screen.in_view(&chat(id)), "{key}");
  }
}
