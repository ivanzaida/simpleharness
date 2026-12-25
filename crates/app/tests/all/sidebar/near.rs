use super::*;

const FIRST: ChatId = 1000;
const ALL: ChatId = 120;
const LAST: ChatId = FIRST + ALL - 1;
const IDS_OF_A_LIST: ChatId = 1000;
const LISTED: ChatId = 0;
const ARCHIVED: ChatId = 10 * IDS_OF_A_LIST;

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
  let view = screen.bounds("sidebar-add").y + 30.0..screen.bounds("sidebar-settings").y;
  let mut missing = Vec::new();
  for list in built.iter().map(|id| id / IDS_OF_A_LIST).collect::<BTreeSet<_>>() {
    let mut own = built.range(list * IDS_OF_A_LIST..(list + 1) * IDS_OF_A_LIST);
    let first = *own.next().expect("one of it is built");
    let last = own.next_back().copied().unwrap_or(first);
    let top = screen.bounds(&chat(first)).y;
    let is_in_view = |id: &ChatId| view.contains(&(top + 32.0 * (id - first) as f32 + 16.0));
    let in_view = (first..=last).filter(is_in_view);
    missing.extend(in_view.filter(|id| !built.contains(id)));
  }
  missing
}

/// Under the pointer lurq lays out once more, and that would hide what is missing.
fn leaves(screen: &mut Screen) {
  screen.leave();
  screen.settle();
}

#[track_caller]
fn jumps_and_lacks_nothing(screen: &mut Screen, to: ChatId, way: &str) {
  screen.desk.places.go(Place::Chat(to));
  lacks_nothing(screen, &format!("{way}, {to}"));
  assert!(screen.in_view(&chat(to)), "{way}, {to}");
  screen.settle();
}

#[track_caller]
fn lacks_nothing(screen: &mut Screen, way: &str) {
  for frame in 0..6 {
    screen.turn();
    assert_eq!(missing_in_view(screen), [0; 0], "{way}, frame {frame}");
  }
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
    leaves(&mut screen);
    for far in [FIRST + 80, FIRST + 20, LAST] {
      jumps_and_lacks_nothing(&mut screen, far, way);
    }
  }
}

fn folder(number: ChatId) -> String {
  format!(r"E:\code\project-{number}")
}

fn several_projects() -> Stage {
  let mut world = scene::world();
  world.chats.clear();
  world.settings.projects = (1..=6).map(|number| with_nothing(folder(number))).collect();
  for number in 1..=6 {
    let listed = if number == 4 { 60 } else { 10 };
    for (first, chats, put_away) in [(LISTED, listed, false), (ARCHIVED, 10, true)] {
      world.chats.extend((0..chats).map(|at| {
        let id = first + number * IDS_OF_A_LIST + at;
        let mut chat = done(id, &folder(number), &format!("Chat {id}"), DAY + at * MINUTE);
        chat.listed.put_away = put_away;
        chat
      }));
    }
  }
  Stage::with(world)
}

#[test]
fn sidebar_lacks_no_row_in_any_frame_of_a_jump_into_another_project() {
  for folds in ["nothing", "the one it goes to", "the others"] {
    let stage = several_projects();
    let mut screen = Screen::on(&stage);
    leaves(&mut screen);
    for (project, at) in [(6, 0), (1, 9), (5, 3), (2, 0), (4, 45), (3, 1), (6, 9), (4, 2), (1, 0)] {
      let to = project * IDS_OF_A_LIST + at;
      let folded = (1..=6).filter(|number| match folds {
        "nothing" => false,
        "the others" => number % 2 != project % 2,
        _ => *number == project,
      });
      let remembered = screen.desk.known.remembered().clone();
      remembered.folded.set(Arc::new(folded.map(folder).collect()));
      screen.settle();
      jumps_and_lacks_nothing(&mut screen, LISTED + to, folds);
      if at < 10 {
        jumps_and_lacks_nothing(&mut screen, ARCHIVED + (7 - project) * IDS_OF_A_LIST + at, folds);
      }
    }
  }
}

#[test]
fn sidebar_lacks_no_row_in_the_frame_in_which_a_project_shows_less() {
  let stage = several_projects();
  let mut screen = Screen::on(&stage);
  let (more, less) = (
    format!("{}-show-more", project(&folder(4))),
    format!("{}-show-less", project(&folder(4))),
  );
  for id in [&more, &less] {
    goes_to(&mut screen, id);
    leaves(&mut screen);
    screen.key("Enter");
    assert_eq!(missing_in_view(&mut screen), [0; 0], "{id}");
    lacks_nothing(&mut screen, id);
  }
  assert!(screen.in_view(&project(&folder(4))) && screen.in_view(&chat(5000)));
  assert_eq!(screen.focus(), Some(more));
}

#[test]
fn sidebar_lacks_no_row_in_the_frame_in_which_the_focus_is_led_back_into_view() {
  for (gone, next, far) in [(1003, 1004, 1500.0), (6005, 6006, -100_000.0)] {
    let stage = several_projects();
    let mut screen = Screen::on(&stage);
    goes_to(&mut screen, &chat(gone));
    screen.scroll("sidebar", far);
    leaves(&mut screen);
    assert!(!screen.in_view(&chat(gone)));
    stage.change(|world| world.chats.retain(|chat| chat.listed.id != gone));
    screen.until("the focus is led on", |screen| {
      let missing = missing_in_view(screen);
      assert!(missing.is_empty() || missing == [gone], "{missing:?}");
      screen.focus() == Some(chat(next))
    });
    assert!(screen.in_view(&chat(next)));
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
