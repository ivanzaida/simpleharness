use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use simpleharness::chat::refused::{Refused, RefusedProps};
use simpleharness::chats::menu::{ChatMenu, ChatMenuProps};
use simpleharness::chats::rename::{NameField, NameFieldProps};
use simpleharness::desk::Desk;
use simpleharness::known::{OpenChat, Seen};
use simpleharness::place::{Dialog, NamedAt, Page as Settings, Pane, Place, Renaming};
use simpleharness_link::chat::{ChatId, Message, Now, Outcome};
use simpleharness_link::later::{Every, Times};
use simpleharness_link::messages::{Ask, Shown, TakenOut};
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::{self, Texts, Words};
use simpleharness_ui::menu::Handle;
use simpleharness_ui::message_box::{MessageBox, State};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::rows::{ChatRow, button};
use simpleharness_ui::sidebar::WIDTH;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::title_bar::{Title, TitleBar};
use simpleharness_ui::words::{Ago, split_path};

use crate::support::conversation::Conversation;
use crate::support::later::with;
use crate::support::scene::{
  self, CSV, DUPLICATES, FERRY_TIMES, Far, HEIC, LINKS, NOTES_SITE, PARSER, PHOTO_SORTER, ROUTES, SEARCH, claude, now,
  stands, time,
};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, Stage};
use crate::support::world::World;

const ALL: Dimension = Dimension::Pct(100.0);
const DAY: u64 = 24 * 60 * 60 * 1000;
const FULL: &str = "The chat cannot be saved: database or disk is full.";

const FARES: ChatId = 20;
const RENAME_PHOTOS: ChatId = 21;
const START_PAGE: ChatId = 22;

fn chat(id: ChatId, project: &str, title: &str, days: u64) -> Conversation {
  let mut chat = Conversation::new(id, project, title, now() - days * DAY);
  chat.listed.ended = Some(Outcome::Done);
  chat
}

fn with_archived() -> World {
  let mut world = scene::world_with(scene::csv(Far::Passed));
  for (id, project, title, days) in [
    (FARES, FERRY_TIMES, "Fares for bicycles", 21),
    (RENAME_PHOTOS, PHOTO_SORTER, "Rename photos by date", 22),
    (START_PAGE, NOTES_SITE, "Show photos on the start page", 42),
  ] {
    let mut archived = chat(id, project, title, days);
    archived.listed.put_away = true;
    world.chats.push(archived);
  }
  world
}

struct Page {
  desk: Desk,
  menu: Handle,
  message: MessageBox,
}

impl Component for Page {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let message = MessageBox {
      id: "message".into(),
      text: Signal::new(String::new()),
      hint: "Ask for a follow-up".to_owned(),
      suggestion: None,
      edits: None,
      pictures: Arc::default(),
      sees_no_pictures: false,
      state: State::Ready,
      delivery: Default::default(),
      agent_works: false,
      focus: desk.places.message_box().clone(),
      caret: Signal::new(None),
      names_files: true,
      names: Signal::new(None),
      agent: Arc::new(|_| Row::new().into()),
      on_press: Arc::new(|_| {}),
    };
    Self {
      desk,
      menu: Handle::new(ctx),
      message,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chats = self.desk.known.chats().get();
    let place = self.desk.places.now().get();
    let open = chats.iter().find(|shown| place == Place::Chat(shown.chat.id));
    let mut bar = TitleBar::<Dialog>::new("title-bar", Arc::new(|_| {}));
    let mut menu = None;
    if let Some(open) = open {
      let (chat, at) = (open.chat.id, NamedAt::TitleBar);
      let title = Title::of(&Words::of(ctx).chat_name(&open.chat))
        .in_project(split_path(&open.chat.project).0)
        .archived(open.chat.put_away)
        .menu(&self.menu);
      bar = bar.title(title).renaming(name_field(&self.desk, chat, at));
      let handle = self.menu.clone();
      menu = Some(ctx.mount_keyed::<ChatMenu>("title-menu", ChatMenuProps { chat, handle, at }));
    }
    let list = |id: &'static str, is_archived: bool| {
      let of_list = chats.iter().filter(move |shown| shown.chat.put_away == is_archived);
      let rows = of_list.map(|shown| Element::component_keyed::<ChatLine>(shown.chat.id.to_string(), shown.clone()));
      Column::new().id(id).width(WIDTH).padding_start(8.0).with_children(rows)
    };
    let chat = self.desk.known.shown().get();
    let refused = ctx.mount_keyed::<Refused>(&chat.identity.to_string(), RefusedProps { chat });
    let page = Column::new()
      .flex(1.0)
      .height(ALL)
      .background(Shade::Panel)
      .child(quiet("Elsewhere").id("elsewhere").on_click(|_| {}))
      .child(Row::new().flex(1.0))
      .child(refused)
      .child(Element::from(self.message.clone()));
    let sidebar = Column::new()
      .child(list("sidebar", false))
      .child(list("archive", true).padding_top(24.0));
    Column::new()
      .size(ALL, ALL)
      .background(Shade::Frame)
      .child(bar)
      .with_children(menu)
      .child(Row::new().flex(1.0).width(ALL).child(sidebar).child(page))
  }
}

/// Not with `ctx.mount`: what is given on to another component is drawn there as it was when it was given.
fn name_field(desk: &Desk, chat: ChatId, at: NamedAt) -> Option<Element> {
  let is_named = desk.places.renaming().get() == Some(Renaming { chat, at });
  is_named.then(|| Element::component::<NameField>(NameFieldProps { chat, at }))
}

struct ChatLine {
  desk: Desk,
  menu: Handle,
}

impl Component for ChatLine {
  type Props = Arc<Shown>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      menu: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Arc<Shown>>().clone();
    let (chat, at, handle) = (shown.chat.id, NamedAt::Sidebar, self.menu.clone());
    let words = Words::of(ctx);
    let more = self
      .menu
      .on(button(ctx, "ellipsis", "More"))
      .id(format!("more-{chat}"))
      .mount(ctx);
    let (places, opens) = (self.desk.places.clone(), self.menu.clone());
    let row = ChatRow {
      id: format!("chat-{chat}").into(),
      name: words.chat_name(&shown.chat).to_string(),
      mark: self.desk.known.mark(&shown),
      agent: None,
      next_message: None,
      age: words.ago(Ago::of(shown.chat.changed, now())).to_string(),
      is_selected: self.desk.places.now().get() == Place::Chat(chat),
      menu: Some(more),
      renaming: name_field(&self.desk, chat, at),
      on_click: Arc::new(move || places.go(Place::Chat(chat))),
      on_menu: Arc::new(move |point| opens.open_at(point)),
    };
    Column::new()
      .id(format!("row-{chat}"))
      .width(ALL)
      .child(row.with_open_menu(self.menu.is_open()))
      .child(ctx.mount_keyed::<ChatMenu>("menu", ChatMenuProps { chat, handle, at }))
  }
}

fn page(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::of(stage, SIZE, |ctx| ctx.mount::<Page>(()));
  screen.open(CSV);
  screen.settle();
  screen
}

fn searching<'s>(stage: &'s Stage, typed: &str) -> Screen<'s> {
  let mut screen = page(stage);
  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  if !typed.is_empty() {
    screen.write(typed);
  }
  screen
}

fn found(screen: &Screen) -> Vec<ChatId> {
  let ids = screen.ids("search-chats-");
  ids
    .iter()
    .filter_map(|id| id.strip_prefix("search-chats-")?.parse().ok())
    .collect()
}

fn listed(screen: &Screen, list: &str) -> Vec<ChatId> {
  let ids = screen.ids("");
  let from = ids.iter().position(|id| id == list).expect("the list is there");
  let is_list = |id: &String| id == "archive" || id == "elsewhere";
  let list = ids[from + 1..].iter().take_while(|id| !is_list(id));
  list.filter_map(|id| id.strip_prefix("row-")?.parse().ok()).collect()
}

fn dots(screen: &mut Screen, id: &str) -> Vec<Color> {
  let line = screen.bounds(id);
  let of_line = |quad: &Quad| (line.y..line.y + line.height).contains(&quad.y) && quad.x >= line.x;
  let small = screen.painted().into_iter().filter(of_line);
  small
    .filter_map(|quad| match quad.content {
      QuadContent::Rect { color, .. } if (quad.width, quad.height) == (8.0, 8.0) => Some(color),
      _ => None,
    })
    .collect()
}

/// Symbols are letters of a font of their own.
fn words(screen: &Screen, id: &str) -> String {
  let text = screen.text(id);
  let is_symbol = |letter: char| ('\u{E000}'..='\u{F8FF}').contains(&letter);
  let words = text.split(' ').filter(|word| !word.starts_with(is_symbol));
  words.collect::<Vec<_>>().join(" ")
}

fn place(screen: &Screen) -> Place {
  screen.desk.places.now().get_untracked()
}

fn renamed(stage: &Stage) -> Vec<(ChatId, String)> {
  stage.asked(|ask| match ask {
    Ask::Rename { chat, title } => Some((*chat, title.clone())),
    _ => None,
  })
}

fn put_away(stage: &Stage) -> Vec<(ChatId, bool)> {
  stage.asked(|ask| match ask {
    Ask::PutAway { chat, away } => Some((*chat, *away)),
    _ => None,
  })
}

fn deleted(stage: &Stage) -> Vec<ChatId> {
  stage.asked(|ask| match ask {
    Ask::Delete(chat) => Some(*chat),
    _ => None,
  })
}

fn refused(chat: &OpenChat) -> Option<String> {
  let refused = chat.refused.get_untracked()?;
  Some(refused.refusal.told.sentence)
}

fn loses_its_runner(screen: &mut Screen) {
  screen.stage.reach(Reach::Fails("It is gone.".to_owned()));
  screen.stage.crash();
  screen.until("the window knows", |screen| screen.desk.known.is_away());
}

fn finds_a_runner(screen: &mut Screen) {
  screen.stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
}

fn is_rename(ask: &Ask) -> bool {
  matches!(ask, Ask::Rename { .. })
}

fn is_put_away(ask: &Ask) -> bool {
  matches!(ask, Ask::PutAway { .. })
}

fn is_delete(ask: &Ask) -> bool {
  matches!(ask, Ask::Delete(_))
}

#[test]
fn search_begins_with_the_chats_used_last() {
  let stage = Stage::with(with_archived());
  let mut screen = searching(&stage, "");
  assert_eq!(screen.focus().as_deref(), Some("search-chats-field"));
  assert_eq!(found(&screen), [PARSER, ROUTES, HEIC, DUPLICATES, LINKS, SEARCH]);
  screen.key("Enter");
  screen.settle();
  assert_eq!(place(&screen), Place::Chat(PARSER), "Enter leads to the one before");
  assert!(!screen.is_there("search-chats"));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  assert_eq!(found(&screen)[..2], [CSV, ROUTES]);
}

#[test]
fn search_begins_with_every_chat_where_none_is_open() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  for elsewhere in [
    Place::NewChat {
      project: Some(FERRY_TIMES.to_owned()),
    },
    Place::Settings(Settings::General),
  ] {
    screen.desk.places.go(elsewhere);
    screen.desk.dialogs.open(Dialog::Search);
    screen.settle();
    assert_eq!(found(&screen)[..2], [CSV, PARSER]);
    screen.key("Esc");
  }
}

#[test]
fn search_is_closed_by_esc_and_by_a_press_beside_it() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  let _pane = screen.desk.keys.listen("Esc", || unreachable!("it was for the search"));
  let closes: [Does; 3] = [
    |screen| screen.key("Esc"),
    |screen| screen.click_at(300.0, 600.0, MouseButton::Left, 1),
    |screen| screen.click_at(900.0, 20.0, MouseButton::Left, 1),
  ];
  for close in closes {
    screen.click("message-text");
    let before = screen.focus();
    screen.desk.dialogs.open(Dialog::Search);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("search-chats-field"));
    screen.write("photo");
    close(&mut screen);
    screen.settle();
    assert!(!screen.is_there("search-chats") && !screen.desk.dialogs.is_open());
    assert_eq!(place(&screen), Place::Chat(CSV));
    assert_eq!(screen.focus(), before);
  }
  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  assert_eq!(screen.value("search-chats-field"), "", "what was typed before is gone");
}

#[test]
fn search_opens_over_the_window_and_its_title_bar_closes_it() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("search-chats-field"));
  let panel = screen.bounds("search-chats");
  assert_eq!((panel.x, panel.y, panel.width), (488.0, 112.0, 560.0));
  screen.click_at(700.0, 18.0, MouseButton::Left, 1);
  screen.settle();
  assert!(!screen.is_there("search-chats"));
}

#[test]
fn search_finds_by_the_words_of_title_and_project() {
  let stage = Stage::with(with_archived());
  stage.change(|world| {
    world
      .chats
      .push(chat(30, FERRY_TIMES, "Telephoto lens: Größe, size", 0));
    world
      .chats
      .push(chat(31, r"E:\code\removed", "Photos of a project that is gone", 0));
  });
  let mut screen = searching(&stage, "");
  for (typed, expected) in [
    ("photo", &[HEIC, DUPLICATES, RENAME_PHOTOS, START_PAGE, 30][..]),
    ("PHOTO dates", &[HEIC]),
    ("dates photo", &[HEIC]),
    ("sorter", &[HEIC, DUPLICATES, RENAME_PHOTOS]),
    ("ferry csv", &[CSV]),
    ("  csv ", &[CSV]),
    ("GRÖSSE", &[]),
    ("größe", &[30]),
    ("imes", &[30, CSV, PARSER, ROUTES, FARES]),
    ("times ime", &[30, CSV, PARSER, ROUTES, FARES]),
    ("gone", &[]),
    ("code", &[]),
  ] {
    screen.key("Ctrl+A");
    screen.write(typed);
    assert_eq!(found(&screen), expected, "{typed}");
  }
}

#[test]
fn search_opens_what_the_arrow_keys_choose() {
  let stage = Stage::with(with_archived());
  let mut screen = searching(&stage, "photo");
  assert_eq!(found(&screen), [HEIC, DUPLICATES, RENAME_PHOTOS, START_PAGE]);
  for key in ["Down", "Down", "Up", "Enter"] {
    screen.key(key);
  }
  screen.settle();
  assert_eq!(place(&screen), Place::Chat(DUPLICATES));
  assert!(!screen.is_there("search-chats"));
}

#[test]
fn search_marks_archived_chats_and_opens_them() {
  let stage = Stage::with(with_archived());
  let mut screen = searching(&stage, "bicycles");
  assert_eq!(
    words(&screen, "search-chats-20"),
    "Fares for bicycles · ferry-times archived, 3w"
  );
  screen.click("search-chats-20");
  screen.settle();
  assert_eq!(place(&screen), Place::Chat(FARES));
  assert!(screen.text("title-bar").contains("archived"));
}

#[test]
fn search_says_when_there_is_nothing() {
  let stage = Stage::drawn();
  let mut screen = searching(&stage, "invoice");
  assert!(found(&screen).is_empty());
  assert!(screen.shows("No chat or project has these words in its name."));
  screen.key("Enter");
  assert!(screen.desk.dialogs.is_open());

  stage.change(|world| world.chats.retain(|chat| chat.listed.id == CSV));
  let mut screen = searching(&stage, "");
  assert!(screen.shows("No other chats yet"));
}

#[test]
fn search_speaks_the_language_of_the_window() {
  const GERMAN: Texts = Texts {
    language: "de",
    json_by_file: &[(
      "words",
      r#"{
        "ago": { "days": { "one": "{{count}} Tag", "other": "{{count}} Tage" } },
        "new_chat": "Neuer Chat"
      }"#,
    )],
  };
  let stage = Stage::drawn();
  stage.change(|world| world.chats.clear());
  let mut screen = Screen::of(&stage, SIZE, |ctx| ctx.mount::<Page>(()));
  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  stage.change(|world| world.chats.push(chat(40, FERRY_TIMES, "", 2)));
  screen.until("the new one is found", |screen| found(screen) == [40]);
  assert_eq!(words(&screen, "search-chats-40"), "New chat · ferry-times 2d");

  i18n::fall_back_on_english(screen.app(), |_| {});
  i18n::add(screen.app(), &GERMAN);
  i18n::speak(screen.app(), GERMAN.language);
  screen.settle();
  assert_eq!(words(&screen, "search-chats-40"), "Neuer Chat · ferry-times 2 Tage");
  screen.write("neuer");
  assert_eq!(found(&screen), [40]);
  screen.key("Ctrl+A");
  screen.write("new");
  assert_eq!(found(&screen), [0; 0]);
}

#[test]
fn search_goes_with_the_news() {
  let stage = Stage::drawn();
  stage.change(|world| world.chats.retain(|chat| chat.listed.id == CSV));
  let mut screen = searching(&stage, "");
  assert!(found(&screen).is_empty());
  stage.change(|world| {
    let mut other = chat(40, FERRY_TIMES, "Tides", 2);
    stands(&mut other, Now::Working, None);
    world.chats.push(other);
  });
  screen.until("the new one is found", |screen| found(screen) == [40]);
  assert_eq!(words(&screen, "search-chats-40"), "Tides · ferry-times 2d");
  stage.change(|world| {
    let other = world.chat_mut(40).unwrap();
    stands(other, Now::Idle, Some(Outcome::Done));
    other.listed.title = "Tides and winds".to_owned();
  });
  screen.until("its new name is there", |screen| screen.shows("Tides and winds"));
  let seen = screen.desk.known.remembered().seen.clone();
  for (all_before, expected) in [(0, &[Shade::Link.value(Theme::Dark)][..]), (now(), &[])] {
    let chats = BTreeMap::new();
    seen.set(Arc::new(Seen {
      all_before,
      chats,
      ..Seen::default()
    }));
    screen.settle();
    assert_eq!(dots(&mut screen, "search-chats-40"), expected);
  }
  stage.change(|world| world.settings.projects.retain(|project| project.folder != FERRY_TIMES));
  screen.until("those of a removed project are gone", |screen| found(screen).is_empty());
}

#[test]
fn search_shows_what_each_letter_finds_at_once() {
  let stage = Stage::drawn();
  stage.change(|world| {
    for id in 0..5_000 {
      let title = format!("Timetable of harbour {id}");
      world.chats.push(chat(1_000 + id, FERRY_TIMES, &title, id / 20));
    }
  });
  let mut screen = Screen::on(&stage);
  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  for typed in ["h", "a", "rbour 499"] {
    let began = Instant::now();
    screen.write(typed);
    let took = began.elapsed();
    assert!(took < Duration::from_secs(1), "{typed:?} took {took:?}");
    let drawn = found(&screen).len();
    assert!((10..40).contains(&drawn), "{drawn} are drawn");
  }
  screen.write("9");
  assert_eq!(found(&screen), [5_999]);
}

#[test]
fn search_opens_no_chat_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = searching(&stage, "photo");
  loses_its_runner(&mut screen);
  screen.click("search-chats-3");
  screen.key("Enter");
  screen.settle();
  assert_eq!(place(&screen), Place::Chat(CSV));
  screen.write(" dates");
  assert_eq!(found(&screen), [HEIC]);
  finds_a_runner(&mut screen);
  screen.key("Enter");
  screen.settle();
  assert_eq!(place(&screen), Place::Chat(HEIC));
}

type Does = fn(&mut Screen);

const OPENS: [(NamedAt, Does); 3] = [
  (NamedAt::TitleBar, |screen| screen.click("title-bar-name")),
  (NamedAt::Sidebar, |screen| screen.click("more-7")),
  (NamedAt::Sidebar, |screen| screen.right_click("chat-7")),
];

#[test]
fn search_menu_of_a_chat_is_the_same_wherever_it_is_opened() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  for (at, open) in OPENS {
    open(&mut screen);
    screen.settle();
    assert_eq!(words(&screen, "chat-menu"), "Rename R Archive A Delete D");
    assert_eq!(screen.bounds("chat-menu").width, 200.0);
    screen.click("chat-rename");
    screen.settle();
    let renaming = screen.desk.places.renaming().get_untracked();
    assert_eq!(renaming, Some(Renaming { chat: CSV, at }));
    assert!(!screen.is_there("chat-menu"));
    assert_eq!(screen.focus().as_deref(), Some("chat-name"));
    assert_eq!(screen.value("chat-name"), "Last CSV row missing");
    screen.key("Esc");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("message-text"));

    open(&mut screen);
    screen.click("chat-delete");
    screen.settle();
    assert!(screen.is_there("delete-chat"));
    screen.key("Esc");
    screen.settle();
  }
  screen.click("more-7");
  screen.settle();
  let (button, menu) = (screen.bounds("more-7"), screen.bounds("chat-menu"));
  assert_eq!((button.x - menu.x, menu.y - button.y - button.height), (8.0, 8.0));
}

#[test]
fn search_names_a_chat_where_its_name_stands() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  for (at, name, width) in [
    (NamedAt::TitleBar, "Blank lines in CSV files", 320.0),
    (NamedAt::Sidebar, "The last row of a CSV file", 220.0),
  ] {
    screen.desk.places.renaming().set(Some(Renaming { chat: CSV, at }));
    screen.settle();
    assert_eq!(screen.bounds("chat-name").width, width);
    assert_eq!(screen.sticks_out_of("row-7"), [""; 0]);
    screen.write(name);
    let held = stage.holds_news();
    screen.key("Enter");
    screen.until("it was asked", |_| !renamed(&stage).is_empty());
    screen.settle();
    assert_eq!(
      screen.value("chat-name"),
      name,
      "the old name does not come back meanwhile"
    );
    held.go();
    screen.until("the field is gone", |screen| !screen.is_there("chat-name"));
    assert!(screen.text("title-bar").contains(name) && screen.text("sidebar").contains(name));
    assert_eq!(renamed(&stage), [(CSV, name.to_owned())]);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("message-text"));
    stage.forget_asked();
  }
}

#[test]
fn search_is_done_naming_even_if_the_runner_makes_the_old_name_of_it() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  let named = screen.desk.places.renaming().clone();
  named.set(Some(Renaming {
    chat: CSV,
    at: NamedAt::TitleBar,
  }));
  screen.settle();
  screen.write("Last  CSV row missing");
  screen.key("Enter");
  screen.until("it was asked", |_| !renamed(&stage).is_empty());
  screen.wait(Duration::from_secs(1));
  screen.until("the field is gone", |screen| !screen.is_there("chat-name"));
}

#[test]
fn search_saves_a_name_when_its_field_is_left_and_not_with_esc() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  let _pane = screen
    .desk
    .keys
    .listen("Esc", || unreachable!("it was for the field alone"));
  screen.desk.side.open(Pane::Changes { file: None });
  let names = |screen: &mut Screen| {
    screen.click("more-7");
    screen.click("chat-rename");
    screen.settle();
  };
  names(&mut screen);
  screen.write("Nobody wants this");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("chat-name"));
  assert!(screen.desk.side.is_open(&Pane::Changes { file: None }));
  assert_eq!(renamed(&stage), []);

  for unchanged in ["", "Last CSV row missing"] {
    names(&mut screen);
    screen.key("Backspace");
    screen.write(unchanged);
    screen.click("elsewhere");
    screen.settle();
    assert!(!screen.is_there("chat-name"), "{unchanged:?} is as good as Esc");
    assert_eq!(screen.focus().as_deref(), Some("elsewhere"));
    assert_eq!(renamed(&stage), []);
  }

  names(&mut screen);
  screen.write("Rows");
  screen.click("elsewhere");
  screen.until("it has its name", |screen| screen.text("title-bar").contains("Rows"));
  screen.settle();
  assert!(!screen.is_there("chat-name"));
  assert_eq!(
    screen.focus().as_deref(),
    Some("elsewhere"),
    "the focus is left where it went"
  );
}

#[test]
fn search_says_below_the_field_why_a_name_is_refused() {
  let stage = Stage::drawn();
  stage.refuses(is_rename, FULL);
  let mut screen = page(&stage);
  for (_, open) in OPENS {
    open(&mut screen);
    screen.click("chat-rename");
    screen.settle();
    assert!(!screen.shows(FULL));
    screen.write("Blank lines in CSV files");
    screen.key("Enter");
    screen.until("it is refused", |screen| screen.shows(FULL));
    assert_eq!(screen.value("chat-name"), "Blank lines in CSV files");
    assert_eq!(screen.focus().as_deref(), Some("chat-name"));
    screen.click("elsewhere");
    screen.settle();
    assert!(screen.shows(FULL), "it stays, with what was typed");
    screen.click("chat-name");
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("chat-name") && !screen.shows(FULL));
  }
  assert_eq!(renamed(&stage).len(), 3);
  assert!(screen.text("title-bar").contains("Last CSV row missing"));
}

#[test]
fn search_is_done_naming_when_another_chat_is_opened() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  screen.click("title-bar-name");
  screen.click("chat-rename");
  screen.settle();
  screen.write("Rows");
  screen.click("chat-6");
  screen.settle();
  assert_eq!(place(&screen), Place::Chat(PARSER));
  assert_eq!(renamed(&stage), [(CSV, "Rows".to_owned())]);
  screen.until("the row has the name", |screen| screen.text("chat-7").contains("Rows"));
  screen.click("chat-7");
  screen.settle();
  assert!(!screen.is_there("chat-name"));
}

#[test]
fn search_says_in_the_chat_why_a_name_was_refused_after_it_was_left() {
  let stage = Stage::drawn();
  stage.refuses(is_rename, FULL);
  let mut screen = page(&stage);
  for is_read in [false, true] {
    let csv = screen.desk.known.shown().get_untracked();
    screen.click("title-bar-name");
    screen.click("chat-rename");
    screen.settle();
    screen.write("Rows");
    if is_read {
      screen.key("Enter");
      screen.until("the field says it", |screen| screen.shows(FULL));
      assert_eq!(refused(&csv), None);
    }
    screen.click("chat-6");
    screen.until("the chat says why", |_| refused(&csv).is_some());
    assert_eq!(refused(&csv).as_deref(), Some(FULL));
    let parser = screen.desk.known.shown().get_untracked();
    assert_eq!((place(&screen), refused(&parser)), (Place::Chat(PARSER), None));
    screen.open(CSV);
    assert!(screen.desk.known.shown().get_untracked() == csv, "there it is read");
    csv.refused.set(None);
  }
}

#[test]
fn search_does_not_say_again_what_was_read_below_the_field() {
  let stage = Stage::drawn();
  stage.refuses(is_rename, FULL);
  let mut screen = page(&stage);
  let csv = screen.desk.known.shown().get_untracked();
  screen.click("title-bar-name");
  screen.click("chat-rename");
  screen.settle();
  screen.write("Rows");
  screen.key("Enter");
  screen.until("it is refused", |screen| screen.shows(FULL));
  stage.obeys();
  let held = stage.holds(is_rename);
  screen.write("Rows and lines");
  screen.key("Enter");
  screen.until("it is asked again", |_| renamed(&stage).len() == 2);
  screen.click("chat-6");
  screen.settle();
  held.go();
  screen.until("it is named", |screen| screen.text("chat-7").contains("Rows and lines"));
  assert_eq!(refused(&csv), None, "the second try went well");

  screen.open(CSV);
  stage.refuses(is_rename, FULL);
  screen.click("title-bar-name");
  screen.click("chat-rename");
  screen.settle();
  screen.write("Lines");
  screen.key("Enter");
  screen.until("it is refused", |screen| screen.shows(FULL));
  screen.key("Esc");
  screen.settle();
  assert_eq!(refused(&csv), None);
}

#[test]
fn search_says_of_which_chat_it_is_refused_where_another_one_is_open() {
  let stage = Stage::drawn();
  stage.chat(ROUTES, |chat| chat.listed.title = "Speed up `route_search`".to_owned());
  let mut screen = page(&stage);
  let csv = screen.desk.known.shown().get_untracked();
  let about = format!("About “Speed up `route_search`”: {FULL}");
  stage.refuses(|ask| is_rename(ask) || is_put_away(ask) || is_delete(ask), FULL);
  let asks: [Does; 3] = [
    |screen| {
      screen.click("chat-rename");
      screen.settle();
      screen.write("Routes");
      screen.key("Enter");
      let renaming = screen.desk.places.renaming().clone();
      renaming.set(None);
    },
    |screen| {
      screen.click("chat-archive");
      screen.key("Esc");
    },
    |screen| {
      screen.click("chat-delete");
      screen.settle();
      screen.click("delete");
      screen.key("Esc");
    },
  ];
  for asks in asks {
    let held = stage.holds(|ask| is_rename(ask) || is_put_away(ask) || is_delete(ask));
    screen.click("more-5");
    asks(&mut screen);
    screen.settle();
    assert!(!screen.is_there("chat-menu") && !screen.is_there("chat-name") && !screen.is_there("delete-chat"));
    assert_eq!(refused(&csv), None);
    held.go();
    screen.until("the open chat says it", |screen| screen.shows(&about));
    screen.click("refused-close");
    screen.settle();
    assert_eq!(refused(&csv), None);
  }

  let held = stage.holds(is_put_away);
  screen.click("title-bar-name");
  screen.click("chat-archive");
  screen.key("Esc");
  held.go();
  screen.until("the chat says it", |screen| screen.shows(FULL));
  assert!(!screen.shows("About"), "of itself it need not say which");
}

#[test]
fn search_puts_a_chat_away_and_brings_it_back() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  screen.open(ROUTES);
  screen.open(CSV);
  let held = stage.holds(is_put_away);
  screen.click("title-bar-name");
  screen.click("chat-archive");
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("chat-menu"), "it waits for the answer");
  assert_eq!(place(&screen), Place::Chat(CSV));
  held.go();
  screen.until("it is archived", |screen| listed(screen, "archive") == [CSV]);
  assert_eq!(put_away(&stage), [(CSV, true)], "pressed twice, asked once");
  assert!(!listed(&screen, "sidebar").contains(&CSV));
  assert!(!screen.is_there("chat-menu"));
  assert_eq!(place(&screen), Place::Chat(ROUTES), "back where one was before");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  screen.right_click("chat-7");
  screen.settle();
  assert_eq!(words(&screen, "chat-menu"), "Rename R Bring back A Delete D");
  screen.click("chat-bring-back");
  screen.until("it is back", |screen| listed(screen, "archive").is_empty());
  assert_eq!(put_away(&stage), [(CSV, true), (CSV, false)]);
  assert_eq!(place(&screen), Place::Chat(ROUTES));
  assert!(!screen.is_there("chat-menu"));
}

#[test]
fn search_menu_stays_as_it_was_until_the_runner_has_answered() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  for (id, away, list, says) in [
    ("chat-archive", true, "archive", "Rename R Archive A Delete D"),
    ("chat-bring-back", false, "sidebar", "Rename R Bring back A Delete D"),
  ] {
    screen.click("title-bar-name");
    screen.settle();
    let held = stage.holds_replies(is_put_away);
    screen.click(id);
    screen.until("the news are there", |screen| listed(screen, list).contains(&CSV));
    screen.settle();
    assert_eq!(words(&screen, "chat-menu"), says);
    held.go();
    screen.until("it is answered", |screen| {
      !screen.is_there("chat-menu") && (place(screen) == Place::Chat(CSV)) != away
    });
    screen.open(CSV);
  }
}

#[test]
fn search_menu_says_why_a_chat_cannot_be_archived() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  let mut screen = page(&stage);
  screen.click("title-bar-name");
  screen.settle();
  for (stand, says) in [
    (Now::Idle, "Rename R Archive a command runs Delete D"),
    (Now::Working, "Rename R Archive still working Delete D"),
    (Now::Waiting, "Rename R Archive waits for you Delete D"),
  ] {
    stage.chat(CSV, |chat| stands(chat, stand, None));
    screen.until("the menu says so", |screen| words(screen, "chat-menu") == says);
    assert_eq!(screen.sticks_out_of("chat-menu"), [""; 0]);
    screen.click("chat-archive");
    screen.settle();
    screen.key("A");
    screen.settle();
    assert_eq!(put_away(&stage), []);
    assert!(screen.is_there("chat-menu"));
  }
}

#[test]
fn search_menu_says_what_the_runner_refuses() {
  let stage = Stage::drawn();
  stage.refuses(is_put_away, FULL);
  let mut screen = page(&stage);
  for (_, open) in OPENS {
    open(&mut screen);
    screen.settle();
    assert!(!screen.shows(FULL), "what was refused before is not said again");
    screen.click("chat-archive");
    screen.until("it is refused", |screen| screen.shows(FULL));
    assert_eq!(
      words(&screen, "chat-menu"),
      format!("Rename R Archive A {FULL} Delete D")
    );
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("chat-menu"));
  }
  assert_eq!(place(&screen), Place::Chat(CSV));
}

#[test]
fn search_menu_can_do_nothing_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  screen.click("title-bar-name");
  screen.settle();
  loses_its_runner(&mut screen);
  for id in ["chat-rename", "chat-archive", "chat-delete"] {
    screen.click(id);
    screen.settle();
  }
  for key in ["R", "A", "D"] {
    screen.key(key);
    screen.settle();
  }
  assert!(screen.is_there("chat-menu") && !screen.desk.dialogs.is_open());
  assert_eq!(screen.desk.places.renaming().get_untracked(), None);
  assert_eq!(put_away(&stage), []);
}

#[test]
fn search_menu_of_a_chat_hears_a_letter_for_each_line() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  let opens = |screen: &mut Screen, open: Does| {
    screen.wait(DOUBLE);
    open(screen);
    screen.settle();
    assert!(screen.is_there("chat-menu"));
  };
  for (_, open) in OPENS {
    opens(&mut screen, open);
    screen.key("R");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("chat-name"));
    assert_eq!(
      screen.value("chat-name"),
      "Last CSV row missing",
      "the letter is not written there"
    );
    screen.key("Esc");
    screen.settle();

    opens(&mut screen, open);
    screen.key("D");
    screen.settle();
    assert!(screen.is_there("delete-chat"));
    screen.key("Esc");
    screen.settle();
  }
  for away in [true, false] {
    opens(&mut screen, |screen| screen.right_click("chat-7"));
    screen.key("A");
    screen.until("it is put there", |screen| {
      listed(screen, "archive").contains(&CSV) == away
    });
    screen.until("the menu is closed", |screen| !screen.is_there("chat-menu"));
  }
  assert_eq!(put_away(&stage), [(CSV, true), (CSV, false)]);
}

fn asks_to_delete<'s>(stage: &'s Stage, chat: ChatId) -> Screen<'s> {
  let mut screen = page(stage);
  screen.right_click(&format!("chat-{chat}"));
  screen.click("chat-delete");
  screen.settle();
  screen
}

#[test]
fn search_asks_before_it_deletes_what_fits_the_chat() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  let gone = "gone for good. The files it changed stay as they are.";
  for (chat, stand, says) in [
    (
      ROUTES,
      None,
      "Speed up route search · ferry-times 2h All that was said in it is",
    ),
    (
      PARSER,
      None,
      "Winter timetable parser · ferry-times working The agent in it is stopped, and all that was said is",
    ),
    (
      PARSER,
      Some(Now::Waiting),
      "Winter timetable parser · ferry-times waits for you The agent in it is stopped, and all that was said is",
    ),
    (
      CSV,
      None,
      "Last CSV row missing · ferry-times 1 command The command in it is stopped, and all that was said is",
    ),
  ] {
    if let Some(stand) = stand {
      stage.chat(chat, |chat| stands(chat, stand, None));
    }
    let mut screen = asks_to_delete(&stage, chat);
    let said = words(&screen, "delete-chat");
    let expected = format!("Delete this chat? {says} {gone} Delete Cancel");
    assert_eq!(said, expected);
    assert_eq!(screen.focus().as_deref(), Some("cancel"));
    screen.key("Enter");
    screen.settle();
    assert!(!screen.is_there("delete-chat"));
    assert!(deleted(&stage).is_empty(), "Enter alone deletes nothing");
  }
}

#[test]
fn search_says_how_many_commands_stop_with_a_chat() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  stage.chat(CSV, |chat| {
    let mut second = chat.tasks.last().expect("the server runs").clone();
    second.id += 1;
    chat.runs(second);
  });
  let mut screen = asks_to_delete(&stage, CSV);
  assert!(screen.shows("2 commands"));
  assert!(screen.shows("The commands in it are stopped, and all that was said is gone for good."));
}

#[test]
fn search_deletes_the_open_chat_and_goes_back() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  screen.open(ROUTES);
  screen.open(CSV);
  screen.click("title-bar-name");
  screen.click("chat-delete");
  screen.settle();
  let held = stage.holds(is_delete);
  screen.click("delete");
  screen.click("delete");
  screen.settle();
  assert!(screen.is_there("delete-chat"), "it waits for the answer");
  held.go();
  screen.until("it is deleted", |screen| !screen.is_there("delete-chat"));
  screen.settle();
  assert_eq!(deleted(&stage), [CSV]);
  assert_eq!(place(&screen), Place::Chat(ROUTES));
  assert!(!listed(&screen, "sidebar").contains(&CSV));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn search_hears_in_the_question_nothing_of_the_double_click_that_led_to_it() {
  for button in ["delete", "cancel"] {
    let stage = Stage::drawn();
    let mut screen = asks_to_delete(&stage, CSV);
    let (x, y) = screen.bounds(button).center();
    let press = |screen: &mut Screen| {
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
    };
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("delete-chat"));
    screen.wait(DOUBLE);
    press(&mut screen);
    screen.desk.dialogs.open(Dialog::DeleteChat { chat: CSV });
    screen.settle();
    screen.wait(DOUBLE / 2);
    press(&mut screen);
    assert!(screen.is_there("delete-chat"), "{button}");
    assert_eq!(deleted(&stage), [0; 0], "{button}");

    screen.wait(DOUBLE);
    press(&mut screen);
    screen.until("it is closed", |screen| !screen.is_there("delete-chat"));
  }
}

#[test]
fn search_says_in_the_question_why_a_chat_cannot_be_deleted() {
  let stage = Stage::drawn();
  stage.refuses(is_delete, FULL);
  let mut screen = asks_to_delete(&stage, CSV);
  screen.click("delete");
  screen.until("it is refused", |screen| screen.shows(FULL));
  assert!(screen.is_there("delete-chat"));
  assert_eq!(screen.focus().as_deref(), Some("delete"));
  assert_eq!(place(&screen), Place::Chat(CSV));
  stage.obeys();
  screen.click("delete");
  screen.until("it is deleted", |screen| !screen.is_there("delete-chat"));
}

#[test]
fn search_deletes_nothing_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = asks_to_delete(&stage, PARSER);
  assert!(screen.shows("The agent in it is stopped"));
  loses_its_runner(&mut screen);
  screen.click("delete");
  screen.settle();
  assert!(deleted(&stage).is_empty());
  assert_eq!(
    words(&screen, "delete-chat"),
    "Delete this chat? Winter timetable parser · ferry-times 4m All that was said in it is gone for good. The files it changed \
     stay as they are. Delete Cancel"
  );
  finds_a_runner(&mut screen);
  screen.click("delete");
  screen.until("it is deleted", |screen| !screen.is_there("delete-chat"));
  assert_eq!(deleted(&stage), [PARSER]);
}

#[test]
fn search_question_stays_as_it_was_until_the_runner_has_answered() {
  let stage = Stage::drawn();
  let mut screen = asks_to_delete(&stage, PARSER);
  let before = words(&screen, "delete-chat");
  let held = stage.holds(is_delete);
  stage.refuses(is_delete, FULL);
  screen.click("delete");
  stage.chat(PARSER, |chat| stands(chat, Now::Idle, Some(Outcome::Stopped)));
  screen.until("the news are there", |screen| {
    let chats = screen.desk.known.chats().get_untracked();
    chats
      .iter()
      .any(|shown| shown.chat.id == PARSER && shown.chat.now == Now::Idle)
  });
  screen.settle();
  assert_eq!(words(&screen, "delete-chat"), before);
  held.go();
  screen.until("it is refused", |screen| screen.shows(FULL));
  assert!(screen.shows("All that was said in it is gone for good.") && !screen.shows("The agent in it"));
}

#[test]
fn search_asks_nothing_more_about_a_chat_that_is_gone() {
  let stage = Stage::drawn();
  let mut screen = asks_to_delete(&stage, ROUTES);
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != ROUTES));
  screen.until("the question is gone", |screen| !screen.desk.dialogs.is_open());
  assert!(deleted(&stage).is_empty());
}

#[test]
fn search_and_menus_render_only_for_what_they_show() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  let changed = screen.renders(|screen| {
    stage.chat(ROUTES, |chat| chat.listed.title = "Routes".to_owned());
    screen.until("the row says so", |screen| screen.shows("Routes"));
  });
  assert_eq!(changed.get("ChatMenu"), None, "{changed:?}");
  screen.click("title-bar-name");
  screen.click("chat-delete");
  let elsewhere = screen.renders(|screen| {
    stage.chat(ROUTES, |chat| chat.listed.title = "Quick routes".to_owned());
    screen.until("the row says so", |screen| screen.shows("Quick routes"));
  });
  assert_eq!(elsewhere.get("DeleteChat"), None, "{elsewhere:?}");
}

#[test]
fn search_looks_as_drawn() {
  let stage = Stage::with(with_archived());
  let mut screen = page(&stage);
  stage.refuses(|_| true, FULL);
  screen.click("more-7");
  screen.click("chat-rename");
  screen.settle();
  screen.picture("chat-renaming-in-its-row");
  screen.key("Esc");
  screen.click("more-7");
  screen.click("chat-archive");
  screen.until("it is refused", |screen| screen.shows(FULL));
  screen.picture("chat-menu-refused");
  screen.key("Esc");
  screen.click("more-6");
  screen.settle();
  screen.picture("chat-menu-busy");
  screen.key("Esc");
  for (chat, name) in [(ROUTES, "delete-chat"), (PARSER, "delete-chat-working")] {
    screen.desk.dialogs.open(Dialog::DeleteChat { chat });
    screen.settle();
    screen.click("delete");
    screen.until("it is refused", |screen| screen.shows(FULL));
    screen.picture(&format!("{name}-refused"));
    screen.desk.dialogs.close_all();
    screen.settle();
  }
  screen.desk.dialogs.open(Dialog::DeleteChat { chat: PARSER });
  loses_its_runner(&mut screen);
  screen.settle();
  screen.picture("delete-chat-without-a-runner");
  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  screen.write("photo");
  screen.picture("search-chats-without-a-runner");
}

#[test]
fn search_says_that_planned_messages_go_with_a_chat() {
  let stage = Stage::drawn();
  stage.chat(ROUTES, |chat| {
    let times = Times {
      next: time("2026-03-13 09:00"),
      every: Some(Every::Weekday),
      clock: "09:00".to_owned(),
      end: None,
    };
    let taken = TakenOut {
      message: Message::default(),
      with: with(&claude()),
      times: None,
    };
    chat.is_planned(taken, claude(), times, None)
  });
  let mut screen = asks_to_delete(&stage, ROUTES);
  let says =
    "All that was said in it is gone for good. The files it changed stay as they are. Its planned messages go with it.";
  assert!(words(&screen, "delete-chat").contains(says));
  screen.leave();
  screen.picture("delete-chat-with-planned");
}
