use super::*;

const MANY: ChatId = 1000;
const OLDEST: ChatId = MANY + 119;

/// "photo-sorter" is folded, and most of its chats are behind "Show more".
fn with_many() -> Stage {
  let mut world = with_an_archive();
  world.chats.extend(many(PHOTO_SORTER, 120));
  Stage::with(world)
}

fn folded(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.settle();
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  assert!(!screen.is_there(&chat(HEIC)));
  screen
}

fn is_marked(screen: &mut Screen, id: &str) -> bool {
  screen.said(id, "a11y_selected").as_deref() == Some("true")
}

fn link(which: &str) -> String {
  format!("{}-show-{which}", project(PHOTO_SORTER))
}

#[test]
fn sidebar_shows_the_chat_that_is_opened_wherever_it_stands() {
  type Opens = fn(&mut Screen);
  let ways: [(&str, Opens); 3] = [
    ("search", |screen| {
      screen.key("Ctrl+K");
      screen.settle();
      screen.write("Chat 119");
      screen.settle();
      screen.click(&format!("search-chats-{OLDEST}"));
    }),
    ("back", |screen| {
      screen.open(OLDEST);
      screen.open(CSV);
      screen.settle();
      screen.click(&project(PHOTO_SORTER));
      screen.settle();
      assert!(!screen.is_there(&chat(OLDEST)));
      screen.desk.places.back();
    }),
    ("a notice", |screen| screen.desk.places.go(Place::Chat(OLDEST))),
  ];
  for (way, opens) in ways {
    let stage = with_many();
    let mut screen = folded(&stage);
    opens(&mut screen);
    screen.settle();
    assert_eq!(page(&screen), Place::Chat(OLDEST), "{way}");
    assert!(screen.in_view(&chat(OLDEST)), "{way}");
    assert!(is_marked(&mut screen, &chat(OLDEST)), "{way}");
    assert!(!is_marked(&mut screen, &project(PHOTO_SORTER)), "{way}");
    assert!(
      !screen.is_there(&chat(DUPLICATES)),
      "no longer than up to its row, {way}"
    );
    if way == "search" {
      screen.picture("sidebar-opened-from-the-search");
    }
  }
}

#[test]
fn sidebar_marks_the_folded_project_of_the_chat_that_is_shown() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(HEIC);
  screen.settle();
  assert!(!is_marked(&mut screen, &project(PHOTO_SORTER)));
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  assert!(!screen.is_there(&chat(HEIC)), "whoever folds it does not get it back");
  assert!(is_marked(&mut screen, &project(PHOTO_SORTER)));
  assert!(!is_marked(&mut screen, &project(FERRY_TIMES)));
  screen.picture("sidebar-folded-over-the-open-chat");

  stage.chat(HEIC, |chat| chat.said("And now?"));
  screen.settle();
  assert!(!screen.is_there(&chat(HEIC)), "news of it do not unfold it");

  screen.click("sidebar-settings");
  screen.settle();
  screen.desk.places.back();
  screen.settle();
  assert_eq!(page(&screen), Place::Chat(HEIC));
  assert!(!screen.is_there(&chat(HEIC)) && is_marked(&mut screen, &project(PHOTO_SORTER)));

  screen.open(CSV);
  screen.settle();
  assert!(!is_marked(&mut screen, &project(PHOTO_SORTER)));
  assert!(!screen.is_there(&chat(HEIC)));
}

#[test]
fn sidebar_begins_with_the_folded_project_marked() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(HEIC);
  screen.settle();
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  stage.block_on(screen.desk.known.leave());
  drop(screen);

  let mut screen = Screen::on(&stage);
  screen.settle();
  assert_eq!(page(&screen), Place::Chat(HEIC));
  assert!(!screen.is_there(&chat(HEIC)) && is_marked(&mut screen, &project(PHOTO_SORTER)));
  screen.desk.places.go(Place::Chat(HEIC));
  screen.settle();
  assert!(screen.in_view(&chat(HEIC)), "somebody asks for it");
}

#[test]
fn sidebar_shows_less_again() {
  let stage = with_many();
  let mut screen = Screen::on(&stage);
  screen.settle();
  let (more, less) = (link("more"), link("less"));
  let of_project = |screen: &Screen| {
    let ids = screen.ids("chat-");
    let numbers = ids
      .iter()
      .filter_map(|id| id.strip_prefix("chat-")?.parse::<ChatId>().ok());
    numbers.filter(|id| *id >= MANY).count()
  };
  assert!(!screen.is_there(&less));
  assert_eq!(of_project(&screen), 9, "and the one with a photo's name");
  screen.click(&more);
  screen.settle();
  assert!(of_project(&screen) > 100 && screen.is_there(&less));
  screen.scroll(&project(PHOTO_SORTER), 100_000.0);
  screen.settle();
  assert!(!screen.in_view(&project(PHOTO_SORTER)) && screen.in_view(&less));
  assert_eq!(says(&screen, &less), "Show less");
  screen.click(&less);
  screen.settle();
  assert_eq!(of_project(&screen), 9);
  assert!(screen.in_view(&project(PHOTO_SORTER)) && !screen.is_there(&less));
  assert_eq!(screen.focus(), Some(more.clone()));

  // The chat that is shown stays in the list.
  screen.click(&more);
  screen.settle();
  screen.open(MANY + 30);
  screen.settle();
  screen.click(&less);
  screen.settle();
  assert!(screen.is_there(&chat(MANY + 30)) && !screen.is_there(&chat(MANY + 31)));
  assert!(screen.is_there(&more) && !screen.is_there(&less));
}

#[test]
fn sidebar_goes_to_the_list_in_which_the_chat_stands() {
  let stage = with_many();
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.open(SUMMER);
  screen.settle();
  assert!(screen.shows("Archived chats"));
  assert!(screen.in_view(&chat(SUMMER)) && is_marked(&mut screen, &chat(SUMMER)));
  screen.click(&project(FERRY_TIMES));
  screen.settle();
  assert!(!screen.is_there(&chat(SUMMER)) && is_marked(&mut screen, &project(FERRY_TIMES)));

  screen.desk.places.go(Place::Chat(SUMMER));
  screen.settle();
  assert!(screen.in_view(&chat(SUMMER)));
  screen.open(PARSER);
  screen.settle();
  assert!(screen.shows("Projects") && screen.in_view(&chat(PARSER)));

  // Looking through the archive leads nowhere by itself.
  shows_the_archive(&mut screen);
  stage.chat(PARSER, |chat| chat.said("And now?"));
  screen.settle();
  assert!(screen.shows("Archived chats") && !screen.is_there(&chat(PARSER)));
}

#[test]
fn sidebar_does_not_run_after_the_chat_that_is_shown() {
  let stage = with_many();
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.open(CSV);
  screen.settle();
  screen.click(&link("more"));
  screen.settle();
  screen.scroll(&project(PHOTO_SORTER), 100_000.0);
  screen.settle();
  assert!(!screen.in_view(&chat(CSV)));
  stage.wait(Duration::from_secs(1));
  stage.chat(CSV, |chat| chat.said("And now?"));
  stage.chat(ROUTES, |chat| chat.said("And there?"));
  screen.settle();
  assert!(!screen.in_view(&chat(CSV)), "its place in the list is another one");
}

#[test]
fn sidebar_renders_no_other_row_when_a_chat_is_opened() {
  let stage = with_many();
  let mut screen = alone(&stage);
  screen.open(CSV);
  screen.settle();
  let rendered = screen.renders(|screen| screen.open(PARSER));
  assert_eq!((rendered["ListedChat"], rendered["SidebarRow"]), (2, 2), "{rendered:?}");
  assert!(!rendered.contains_key("ListedProject"), "{rendered:?}");
  assert!(!rendered.contains_key("ChatsOfProject"), "{rendered:?}");
}
