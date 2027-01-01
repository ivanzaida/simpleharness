use simpleharness::place::Pane;
use simpleharness_link::messages::Ask;
use simpleharness_ui::keys::{BACK, FORWARD};

use super::*;

const MANY: ChatId = 1000;
const OLDEST: ChatId = MANY + 119;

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
  let of_project = |screen: &mut Screen| {
    let rows = rows_to_the_end(screen);
    let numbers = rows
      .iter()
      .filter_map(|id| id.strip_prefix("chat-")?.parse::<ChatId>().ok());
    numbers.filter(|id| *id >= MANY).count()
  };
  assert!(!screen.is_there(&less));
  assert_eq!(of_project(&mut screen), 9, "and the one with a photo's name");
  screen.click(&more);
  screen.settle();
  assert!(of_project(&mut screen) > 100 && screen.is_there(&less));
  screen.scroll(&project(PHOTO_SORTER), 100_000.0);
  screen.settle();
  assert!(!screen.in_view(&project(PHOTO_SORTER)) && screen.in_view(&less));
  assert_eq!(says(&screen, &less), "Show less");
  screen.click(&less);
  screen.settle();
  assert!(screen.in_view(&project(PHOTO_SORTER)) && !screen.is_there(&less));
  assert_eq!(screen.focus(), Some(more.clone()));
  assert_eq!(of_project(&mut screen), 9);

  screen.click(&more);
  screen.settle();
  screen.open(MANY + 30);
  screen.settle();
  screen.scroll("sidebar", 100_000.0);
  screen.click(&less);
  screen.settle();
  assert!(screen.is_there(&chat(MANY + 30)), "the one that is shown stays");
  assert!(!screen.is_there(&chat(MANY + 31)));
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

  shows_the_archive(&mut screen);
  stage.chat(PARSER, |chat| chat.said("And now?"));
  screen.settle();
  assert!(
    screen.shows("Archived chats") && !screen.is_there(&chat(PARSER)),
    "whoever looks through the archive is not led away"
  );
}

#[test]
fn sidebar_stays_with_the_chats_when_the_one_that_is_shown_is_archived() {
  let stage = with_many();
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.open(CSV);
  screen.settle();
  let held = stage.holds_replies(|ask| matches!(ask, Ask::PutAway { .. }));
  screen.right_click(&chat(CSV));
  screen.settle();
  screen.click("chat-archive");
  screen.until("the news are there", |screen| !screen.is_there(&chat(CSV)));
  screen.settle();
  assert_eq!(page(&screen), Place::Chat(CSV), "the answer is not");
  assert!(screen.shows("Projects") && !screen.shows("Archived chats"));
  held.go();
  screen.until("the answer is there", |screen| page(screen) != Place::Chat(CSV));
  screen.settle();
  assert!(screen.shows("Projects") && !screen.shows("Archived chats"));
  assert!(screen.in_view(&chat(PARSER)) && !screen.is_there(&chat(CSV)));

  screen.open(CSV);
  screen.settle();
  assert!(screen.shows("Archived chats") && screen.in_view(&chat(CSV)));
  stage.chat(CSV, |chat| {
    chat.listed.put_away = false;
    chat.said("And now?");
  });
  screen.settle();
  assert!(
    screen.shows("Projects") && screen.in_view(&chat(CSV)),
    "a message brings it back"
  );
}

#[test]
fn sidebar_scrolls_to_the_chat_once_there_is_room_for_it_again() {
  let stage = with_many();
  let mut screen = Screen::on(&stage);
  let side = screen.desk.side.clone();
  let opens = |screen: &mut Screen| {
    screen.click("title-bar-sidebar");
    screen.settle();
  };
  screen.resize(800, 760);
  screen.open(OLDEST);
  screen.settle();
  opens(&mut screen);
  assert!(
    screen.in_view(&chat(OLDEST)),
    "it was opened while there was no sidebar"
  );

  screen.open(CSV);
  screen.settle();
  opens(&mut screen);
  for (way, id) in [(BACK, OLDEST), (FORWARD, CSV)] {
    screen.key(way);
    screen.settle();
    assert!(page(&screen) == Place::Chat(id) && !screen.is_there(&chat(id)), "{way}");
    opens(&mut screen);
    assert!(screen.in_view(&chat(id)), "{way}");
  }

  screen.resize(1000, 760);
  screen.open(OLDEST);
  side.open(Pane::Changes { file: None });
  screen.open(CSV);
  screen.settle();
  assert!(screen.in_view(&chat(CSV)) && !screen.in_view(&chat(OLDEST)));
  screen.key(BACK);
  screen.settle();
  assert!(!screen.is_there(&chat(OLDEST)), "its pane has taken the room");
  side.close(&Pane::Changes { file: None });
  screen.settle();
  assert!(screen.in_view(&chat(OLDEST)));
}

#[test]
fn sidebar_over_the_page_shows_the_open_chat_each_time_it_opens() {
  const SMALL: (u32, u32) = (720, 480);
  const LOW: ChatId = MANY + 20;
  struct Meanwhile {
    what: &'static str,
    begins: ((u32, u32), ChatId),
    ends: ChatId,
    does: fn(&mut Screen),
  }
  let all = [
    Meanwhile {
      what: "nothing",
      begins: (SMALL, OLDEST),
      ends: OLDEST,
      does: |_| {},
    },
    Meanwhile {
      what: "another chat was found",
      begins: (SMALL, OLDEST),
      ends: MANY + 60,
      does: |screen| {
        screen.key("Ctrl+K");
        screen.settle();
        screen.write("Chat 60");
        screen.settle();
        screen.click(&format!("search-chats-{}", MANY + 60));
      },
    },
    Meanwhile {
      what: "one far above was opened",
      begins: (SMALL, OLDEST),
      ends: CSV,
      does: |screen| screen.open(CSV),
    },
    Meanwhile {
      what: "the settings were shown",
      begins: (SMALL, OLDEST),
      ends: OLDEST,
      does: |screen| {
        screen.key("Ctrl+,");
        screen.settle();
        screen.key(BACK);
      },
    },
    Meanwhile {
      what: "the window was made lower",
      begins: ((800, 900), LOW),
      ends: LOW,
      does: |screen| screen.resize(SMALL.0, SMALL.1),
    },
    Meanwhile {
      what: "the sidebar lost its place",
      begins: ((1536, 900), LOW),
      ends: LOW,
      does: |screen| screen.resize(SMALL.0, SMALL.1),
    },
  ];
  for Meanwhile {
    what,
    begins: ((width, height), first),
    ends,
    does,
  } in all
  {
    let stage = with_many();
    let mut screen = Screen::on(&stage);
    screen.resize(width, height);
    screen.open(first);
    screen.settle();
    if !screen.is_there("sidebar") {
      screen.click("title-bar-sidebar");
      screen.settle();
      assert!(screen.in_view(&chat(first)), "before {what}");
      screen.click("title-bar-sidebar");
      screen.settle();
    }
    does(&mut screen);
    screen.settle();
    for time in 1..=3 {
      assert!(!screen.is_there("sidebar"), "{what}");
      screen.click("title-bar-sidebar");
      screen.settle();
      assert_eq!(page(&screen), Place::Chat(ends), "{what}");
      assert!(screen.in_view(&chat(ends)), "{what}, time {time}");
      screen.scroll("sidebar", if time == 1 { -100_000.0 } else { 100_000.0 });
      screen.settle();
      screen.click("title-bar-sidebar");
      screen.settle();
    }
  }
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
