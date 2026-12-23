//! What the other tests stand on: a runner that is none, and a window that nobody sees.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::app::events::{ClipboardContent, FileDropEvent};
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::Link;
use simpleharness::desk::Desk;
use simpleharness::known::{Connection, SignInTo};
use simpleharness::parts::controls::{input, quiet, scroll};
use simpleharness::parts::copy::copy;
use simpleharness::parts::rows::row;
use simpleharness::place::{Page, Place};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, News, Reply};
use simpleharness_link::settings::{Change, Theme};
use simpleharness_link::turn::Ended;

use crate::support::scene::{self, CSV, FERRY_TIMES, Far, NORTHWIND, PARSER};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, SIGN_IN_PAGE, Stage};

#[test]
fn stage_has_a_window_that_fills_itself() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let page = screen.bounds("page");
  assert_eq!(
    (page.y, page.height),
    (44.0, 848.0),
    "it is below the title bar, with a margin"
  );
  assert_eq!(page.x + page.width, SIZE.0 as f32 - 8.0);
  screen.resize(900, 600);
  let page = screen.bounds("page");
  assert_eq!((page.x + page.width, page.y + page.height), (892.0, 592.0));
  screen.resize(SIZE.0, SIZE.1);
  screen.picture("window");
}

#[test]
fn stage_has_a_window_that_is_in_front() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  assert!(screen.desk.places.in_front().get_untracked());
  // Another program comes before it, until a test says something else.
  screen.desk.places.in_front().set(false);
  screen.settle();
  assert!(!screen.desk.places.in_front().get_untracked());
}

/// The chats that are asked for something in this way.
fn renamed(ask: &Ask) -> Option<String> {
  match ask {
    Ask::Rename { title, .. } => Some(title.clone()),
    _ => None,
  }
}

fn rename(title: &str) -> Ask {
  Ask::Rename {
    chat: CSV,
    title: title.to_owned(),
  }
}

fn title(desk: &Desk, id: ChatId) -> String {
  let chats = desk.known.chats().get_untracked();
  let own = chats.iter().find(|shown| shown.chat.id == id);
  own.map(|shown| shown.chat.title.clone()).unwrap_or_default()
}

#[test]
fn stage_answers_what_the_window_asks() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  assert_eq!(desk.known.chats().get_untracked().len(), 7);
  assert_eq!(desk.known.servers().get_untracked().len(), 4);

  assert_eq!(stage.block_on(desk.known.ask(rename("Another name"))), Ok(Reply::Done));
  assert_eq!(stage.asked(renamed), ["Another name"]);
  stage.until("the window is told", || title(&desk, CSV) == "Another name");

  let theme = Ask::Change(Change::Theme(Theme::Light));
  assert_eq!(stage.block_on(desk.known.ask(theme)), Ok(Reply::Changed(None)));
  stage.until("the settings are told", || {
    desk.known.settings().get_untracked().general.theme == Theme::Light
  });
}

#[test]
fn stage_answers_what_a_test_has_laid_down() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let is_rename = |ask: &Ask| renamed(ask).is_some();
  stage.refuses(is_rename, "This name is too long.");
  let refused = stage.block_on(desk.known.ask(rename("X"))).unwrap_err();
  assert_eq!(refused.sentence, "This name is too long.");
  stage.answers(move |ask| is_rename(ask).then_some(Ok(Reply::Changed(None))));
  assert_eq!(stage.block_on(desk.known.ask(rename("X"))), Ok(Reply::Changed(None)));
  stage.obeys();
  assert_eq!(stage.block_on(desk.known.ask(rename("X"))), Ok(Reply::Done));

  let held = stage.holds(is_rename);
  let asking = {
    let known = desk.known.clone();
    stage.runtime().spawn(async move { known.ask(rename("Y")).await })
  };
  stage.until("it was asked", || {
    stage.asked(renamed).last().is_some_and(|title| title == "Y")
  });
  stage.settle();
  assert!(!asking.is_finished());
  held.go();
  assert_eq!(stage.block_on(asking).unwrap(), Ok(Reply::Done));
}

#[test]
fn stage_plays_an_agent() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  desk.places.go(Place::Chat(PARSER));
  let chat = desk.known.shown().get_untracked();
  let commands = || chat.listed.get_untracked().map(|listed| listed.commands);
  stage.until("the chat is listed", || commands() == Some(0));
  stage.chat(PARSER, |chat| {
    chat.gives("w1", "1\tuse lopdf;");
    chat.text("The PDF has one table for each page.");
    chat.ends(Ended::Done);
  });
  stage.until("it is over", || {
    let listed = chat.listed.get_untracked().unwrap();
    listed.chat.ended.is_some() && listed.chat.changed == stage.clock.now()
  });
}

#[test]
fn stage_loses_its_runner_and_finds_it_again() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let connection = || desk.known.connection().get_untracked();
  assert_eq!(connection(), Connection::There);
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  stage.until("it is gone", || matches!(connection(), Connection::Gone { .. }));
  let refused = stage.block_on(desk.known.ask(rename("X"))).unwrap_err();
  assert!(refused.sentence.contains("is not there"), "{}", refused.sentence);

  // What happened meanwhile is there afterwards.
  stage.change(|world| world.settings.general.theme = Theme::Light);
  stage.reach(Reach::Works);
  desk.known.try_again();
  stage.until("it is there again, with all it knows", || {
    connection() == Connection::There && desk.known.settings().get_untracked().general.theme == Theme::Light
  });
}

/// The task that carries the connection must not keep a window that is gone.
#[test]
fn stage_lets_a_window_go() {
  for how in [Reach::Works, Reach::Fails("no".to_owned())] {
    let stage = Stage::drawn();
    stage.reach(how);
    let desk = stage.desk();
    stage.until("it has been tried", || {
      desk.known.connection().get_untracked() != Connection::Starting
    });
    stage.settle();
    let settings = Arc::downgrade(&desk.known.settings().get_untracked());
    drop(desk);
    stage.until("nothing of the window is left", || settings.strong_count() == 0);
  }
}

#[test]
fn stage_signs_in_in_the_browser() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let account = SignInTo::Account(NORTHWIND.to_owned());
  desk.known.sign_in(account.clone());
  stage.until("the browser shows the page", || stage.shown() == [SIGN_IN_PAGE]);
  assert!(desk.known.sign_in_of(&account).is_some());
  stage.signs_in(&account);
  stage.until("it is done", || desk.known.sign_in_of(&account).is_none());

  let server = SignInTo::Server("Figma".to_owned());
  desk.known.sign_in(server.clone());
  stage.until("the browser shows it again", || stage.shown().len() == 2);
  stage.sign_in_fails(&server, "Figma did not let you in.");
  stage.until("it says so", || {
    let signing_in = desk.known.sign_in_of(&server);
    signing_in.is_some_and(|it| {
      it.refused
        .is_some_and(|why| why.sentence == "Figma did not let you in.")
    })
  });
}

/// What the hand of a person has done.
#[derive(Clone)]
struct Done(Signal<Vec<String>>);

impl Done {
  fn new() -> Self {
    Self(Signal::new(Vec::new()))
  }

  fn note(&self, what: &str) {
    self.0.update(|all| all.push(what.to_owned()));
  }

  fn take(&self) -> Vec<String> {
    let done = self.0.get_untracked();
    self.0.set(Vec::new());
    done
  }
}

#[test]
fn stage_presses_as_a_hand_does() {
  let (stage, done) = (Stage::new(), Done::new());
  let noted = done.clone();
  let mut screen = Screen::of(&stage, (500, 200), move |_| {
    let note = |what: &'static str| {
      let done = noted.clone();
      move |_| done.note(what)
    };
    let rows = (0..30).map(|at| {
      let done = noted.clone();
      let name = format!("Row {at}");
      row(&name)
        .id(format!("row-{at}"))
        .on_click(move |_| done.note(&name))
        .on_menu(note("menu"))
    });
    let covered = lurq::components::Stack::new()
      .child(quiet("Below").id("below").on_click(note("below")))
      .child(Column::new().size(200.0, 32.0).on_click(note("above")));
    Column::new()
      .size(lurq::node::dimension::Dimension::Pct(100.0), 200.0)
      .child(covered)
      .child(quiet("Off").id("off").disabled(true).on_click(note("off")))
      .child(scroll(Column::new().with_children(rows)).id("rows").height(100.0))
      .into()
  });
  screen.click("row-0");
  screen.right_click("row-1");
  // One that is far below comes into view first.
  screen.click("row-29");
  assert_eq!(done.take(), ["Row 0", "menu", "Row 29"]);
  screen.click("off");
  assert_eq!(done.take(), [""; 0]);
  screen.click("below");
  assert_eq!(done.take(), ["above"], "what lies over it gets the press");
  let before = screen.bounds("row-29").y;
  screen.scroll("rows", -200.0);
  assert_eq!(screen.bounds("row-29").y, before + 200.0);
  let missing = catch_unwind(AssertUnwindSafe(|| screen.click("nothing")));
  let said = missing.unwrap_err();
  let said = said.downcast_ref::<String>().unwrap();
  assert!(
    said.contains("there is no `nothing`") && said.contains("row-29"),
    "{said}"
  );
}

#[test]
fn stage_types_copies_and_drops() {
  let (stage, done) = (Stage::new(), Done::new());
  let (text, other) = (Signal::new(String::new()), Signal::new(String::new()));
  let (field, noted) = (text.clone(), done.clone());
  let mut screen = Screen::of(&stage, (500, 300), move |_| {
    let done = noted.clone();
    let dropped = move |event: FileDropEvent| {
      done.note(&format!("{:?}", event.paths));
    };
    Column::new()
      .child(input("Message", &field).id("message"))
      .child(input("Other", &other).id("other"))
      .child(copy("copy", "cargo test".into()))
      .child(Column::new().size(200.0, 60.0).on_file_drop(dropped).id("drop"))
      .into()
  });
  screen.click("message");
  screen.write("Fix the ");
  screen.paste(ClipboardContent::text("import"));
  assert_eq!(text.get_untracked(), "Fix the import");
  assert_eq!(screen.value("message"), "Fix the import");
  screen.key("Ctrl+A");
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some("Fix the import"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("other"));
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("message"));

  screen.click("copy");
  assert_eq!(screen.copied().as_deref(), Some("cargo test"));
  assert_eq!(screen.label("copy"), "Copied");
  screen.wait(Duration::from_secs(1));
  assert_eq!(screen.label("copy"), "Copied");
  screen.wait(Duration::from_secs(1));
  assert_eq!(
    screen.label("copy"),
    "Copy",
    "the timers go with the clock of the stage"
  );

  assert!(screen.drop_files("drop", ["C:/pictures/page.png".into()]));
  let dropped = done.take();
  assert!(dropped.len() == 1 && dropped[0].contains("page.png"), "{dropped:?}");
  assert!(!screen.drop_files("message", ["C:/pictures/page.png".into()]));
}

#[test]
fn stage_shows_no_page_in_the_real_browser() {
  let stage = Stage::new();
  let mut screen = Screen::of(&stage, (500, 200), |_| {
    Link::new("The page").href("https://example.com/page").id("page").into()
  });
  screen.click("page");
  assert_eq!(stage.shown(), ["https://example.com/page"]);
}

/// A list with a line that counts: each row is a component of its own.
struct List;

#[derive(Clone)]
struct ListProps {
  rows: Vec<Signal<u32>>,
  title: Signal<u32>,
}

impl PartialEq for ListProps {
  fn eq(&self, other: &Self) -> bool {
    self.title.id() == other.title.id()
  }
}

impl Component for List {
  type Props = ListProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ListProps { rows, title } = ctx.props::<ListProps>().clone();
    let heading = Text::new(&format!("Title {}", title.get()));
    let rows = rows.into_iter().enumerate();
    let rows = rows.map(|(at, row)| ctx.mount_keyed::<Count>(&at.to_string(), CountProps(at, row)));
    let rows: Vec<Element> = rows.collect();
    Column::new().child(heading).with_children(rows)
  }
}

struct Count;

#[derive(Clone)]
struct CountProps(usize, Signal<u32>);

impl PartialEq for CountProps {
  fn eq(&self, other: &Self) -> bool {
    self.0 == other.0 && self.1.id() == other.1.id()
  }
}

impl Component for Count {
  type Props = CountProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let CountProps(at, count) = ctx.props::<CountProps>().clone();
    let own = count.clone();
    quiet(&format!("Count {}", count.get()))
      .id(format!("count-{at}"))
      .on_click(move |_| own.update(|count| *count += 1))
  }
}

#[test]
fn stage_counts_what_is_rendered() {
  let stage = Stage::new();
  let rows: Vec<_> = (0..5).map(Signal::new).collect();
  let props = ListProps {
    rows: rows.clone(),
    title: Signal::new(1),
  };
  let given = props.clone();
  let mut screen = Screen::of(&stage, (500, 300), move |ctx| ctx.mount::<List>(given.clone()));

  assert_eq!(screen.renders(|_| {}), BTreeMap::new());
  assert_eq!(screen.renders(|screen| screen.click("count-3")), [("Count", 1)].into());
  assert!(screen.shows("Count 4 Count 4"));

  // From elsewhere, as news of the runner come: each one counts.
  let three = rows[..3].to_vec();
  let elsewhere = stage.runtime();
  let told = screen.renders(|_| {
    let told = elsewhere.spawn(async move { three.iter().for_each(|row| row.set(70)) });
    elsewhere.block_on(told).unwrap();
  });
  assert_eq!(told, [("Count", 3)].into());

  let title = props.title.clone();
  let told = screen.renders(|_| title.set(2));
  assert_eq!(told, [("List", 1)].into(), "the rows are as they were");
}

/// Something that waits as a component of lurq does.
struct Waits {
  over: Signal<bool>,
  _timer: Timeout,
}

impl Component for Waits {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let over = ctx.signal(false);
    let timer = {
      let over = over.clone();
      ctx.create_timeout(Duration::from_secs(5), move || over.set(true))
    };
    timer.start();
    Self { over, _timer: timer }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Text::new(if self.over.get() { "over" } else { "waits" })
  }
}

#[test]
fn stage_moves_the_timers_with_its_clock() {
  let stage = Stage::new();
  let mut screen = Screen::of(&stage, (300, 100), |ctx| ctx.mount::<Waits>(()));
  assert!(screen.shows("waits"));
  screen.wait(Duration::from_secs(4));
  assert!(screen.shows("waits"));
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("over"));
}

#[test]
fn stage_says_what_was_there_when_it_waits_in_vain() {
  let stage = Stage::new();
  let mut screen = Screen::of(&stage, (300, 100), |_| Text::new("Something else").id("other").into());
  let looks = AtomicUsize::new(0);
  let failed = catch_unwind(AssertUnwindSafe(|| {
    screen.until_within(Duration::from_millis(50), "the page is there", |_| {
      looks.fetch_add(1, Ordering::Relaxed);
      false
    });
  }));
  let said = failed.unwrap_err();
  let said = said.downcast_ref::<String>().unwrap();
  assert!(
    said.contains("the page is there") && said.contains("Something else"),
    "{said}"
  );
  assert!(looks.load(Ordering::Relaxed) > 1);
}

/// The runner asks for nothing that the stage does not know.
#[test]
fn stage_has_the_chat_of_the_drawings_at_every_stage() {
  for far in [
    Far::Found,
    Far::Delegated,
    Far::Fixed,
    Far::Asked,
    Far::Runs,
    Far::Passed,
  ] {
    let stage = Stage::with(scene::world_with(scene::csv(far)));
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    let project = screen.desk.known.shown().get_untracked().project.get_untracked();
    assert_eq!(project.as_deref(), Some(FERRY_TIMES));
  }
  for chat in [
    scene::csv_edit_asked(),
    scene::csv_server_runs(),
    scene::csv_issue_opened(),
  ] {
    let last = chat.last();
    let stage = Stage::with(scene::world_with(chat));
    let desk = stage.desk();
    desk.places.go(Place::Chat(CSV));
    let open = Ask::Open {
      chat: CSV,
      after: 0,
      look: 90,
    };
    assert_eq!(stage.block_on(desk.known.ask(open)), Ok(Reply::Opened(last)));
  }
}

#[test]
fn stage_is_dark_or_light_as_it_is_set() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.turn();
  stage.change(|world| world.settings.general.theme = Theme::Light);
  screen.until("the settings are here", |screen| {
    screen.desk.known.settings().get_untracked().general.theme == Theme::Light
  });
  assert!(screen.is_light());
  stage.tells(&News::Settings(scene::world().settings));
  screen.until("they are dark again", |screen| !screen.is_light());
}
