use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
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
use simpleharness::place::{Page, Place};
use simpleharness_link::approval::{Decision, Mode};
use simpleharness_link::changes::{Edited, How};
use simpleharness_link::chat::{ChatId, Goes, Message, Next, Now, Outcome, Reply as Said, What};
use simpleharness_link::messages::{Ask, Messages, News, Reply, Shown, With};
use simpleharness_link::server::{Server, ServerPlace, ServerState, ServerStatus};
use simpleharness_link::settings::{AgentKind, Change, NewAccount, Project, ServerForm, Theme, Typed};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews, Image, Step, ToolCall};
use simpleharness_link::window::Link as RunnerLink;
use simpleharness_ui::controls::{input, quiet, scroll};
use simpleharness_ui::copy::copy;
use simpleharness_ui::rows::row;
use url::Url;

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CSV, DEEPSEEK, FERRY_TIMES, Far, NORTHWIND, PARSER, TEAM};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, SIGN_IN_PAGE, Stage};
use crate::support::world::{Answer, World};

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
  screen.desk.places.in_front().set(false);
  screen.settle();
  assert!(!screen.desk.places.in_front().get_untracked());
}

fn renamed(ask: &Ask) -> Option<String> {
  match ask {
    Ask::Rename { title, .. } => Some(title.clone()),
    _ => None,
  }
}

fn rename(title: &str) -> Ask {
  rename_to(CSV, title)
}

fn rename_to(chat: ChatId, title: &str) -> Ask {
  Ask::Rename {
    chat,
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
  assert_eq!(refused.told.sentence, "This name is too long.");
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
fn stage_is_there_after_an_ask_that_it_does_not_answer() {
  let stage = Stage::drawn();
  let line = Line::to(&stage);
  let before = stage.world(|world| world.chat(CSV).unwrap().listed.title.clone());
  let title = || stage.world(|world| world.chat(CSV).unwrap().listed.title.clone());
  let is_renamed = |ask: &Ask| renamed(ask).is_some();
  stage.breaks(is_renamed);
  assert_eq!(line.asks(rename("One")), ["no answer"]);
  assert_eq!(title(), before);
  stage.obeys();
  stage.breaks_once_done(is_renamed);
  assert_eq!(line.asks(rename("Two")), ["no answer"]);
  assert_eq!(title(), "Two");
  stage.obeys();
  assert_eq!(line.asks(rename("Three")), ["answer"]);
  assert_eq!(title(), "Three");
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
  assert!(
    refused.told.sentence.contains("is not there"),
    "{}",
    refused.told.sentence
  );

  stage.change(|world| world.settings.general.theme = Theme::Light);
  stage.reach(Reach::Works);
  desk.known.try_again();
  stage.until("it is there again, with all it knows", || {
    connection() == Connection::There && desk.known.settings().get_untracked().general.theme == Theme::Light
  });
}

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
        .is_some_and(|why| why.told.sentence == "Figma did not let you in.")
    })
  });
}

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
  screen.until("it is light", |screen| screen.is_light());
  stage.tells(&News::Settings(scene::world().settings));
  screen.until("it is dark again", |screen| !screen.is_light());
}

#[test]
fn stage_waits_for_what_a_press_has_asked() {
  let stage = Stage::drawn();
  let mut screen = Screen::of(&stage, (300, 100), |ctx| {
    let desk = Desk::of(ctx);
    let ask = move |_| {
      let known = desk.known.clone();
      let name = format!("{}!", title(&desk, CSV));
      desk.spawn(async move { drop(known.ask(rename(&name)).await) });
    };
    quiet("Ask").id("ask").on_click(ask).into()
  });
  let mut name = title(&screen.desk, CSV);
  for _ in 0..20 {
    screen.click("ask");
    screen.settle();
    name.push('!');
    assert_eq!(title(&screen.desk, CSV), name);
  }
}

#[test]
fn stage_waits_for_what_is_gathered_or_blocks() {
  let stage = Stage::new();
  for _ in 0..10 {
    let (gathered, blocked) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (clock, both) = (stage.clock.clone(), (gathered.clone(), blocked.clone()));
    stage.runtime().spawn(async move {
      clock.gather().await;
      both.0.store(true, Ordering::Relaxed);
      let blocks = tokio::task::spawn_blocking(|| thread::sleep(Duration::from_millis(30)));
      blocks.await.unwrap();
      both.1.store(true, Ordering::Relaxed);
    });
    stage.settle();
    assert!(gathered.load(Ordering::Relaxed) && blocked.load(Ordering::Relaxed));
  }
}

#[test]
fn stage_waits_for_what_a_busy_thread_gathers_once_more() {
  let stage = Stage::new();
  for busy in [0, 1, 2, 3, 5, 10, 20, 40].repeat(3) {
    let gathered = Arc::new(AtomicUsize::new(0));
    let (clock, count) = (stage.clock.clone(), gathered.clone());
    stage.runtime().spawn(async move {
      for _ in 0..3 {
        clock.gather().await;
        thread::sleep(Duration::from_millis(busy));
        count.fetch_add(1, Ordering::Relaxed);
      }
    });
    stage.settle();
    assert_eq!(gathered.load(Ordering::Relaxed), 3, "each time it works for {busy} ms");
  }
}

struct Titles;

impl Component for Titles {
  type Props = ();

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chats = Desk::of(ctx).known.chats().get();
    let titles = chats.iter().map(|shown| Text::new(&shown.chat.title).into());
    Column::new().with_children(titles.collect::<Vec<Element>>())
  }
}

#[test]
fn stage_counts_what_news_render() {
  let stage = Stage::drawn();
  let mut screen = Screen::of(&stage, (500, 300), |ctx| ctx.mount::<Titles>(()));
  let renames = |title: &'static str| {
    move |screen: &mut Screen| {
      screen
        .stage
        .change(|world| world.chat_mut(CSV).unwrap().listed.title = title.to_owned());
    }
  };
  for title in ["One", "Two", "Three"] {
    assert_eq!(screen.renders(renames(title)), [("Titles", 1)].into());
    assert!(screen.shows(title));
    assert_eq!(screen.renders(renames(title)), BTreeMap::new(), "nothing is new");
  }
}

#[test]
fn stage_knows_what_one_has_to_scroll_to() {
  let stage = Stage::new();
  let mut screen = Screen::of(&stage, (300, 200), |_| {
    let lines = (0..30).map(|at| Text::new(&format!("Line {at}")).id(format!("line-{at}")).into());
    let lines = Column::new().with_children(lines.collect::<Vec<Element>>());
    scroll(lines).id("lines").height(100.0).into()
  });
  assert!(screen.is_there("line-29") && screen.shows("Line 29"));
  assert!(screen.in_view("line-0") && !screen.in_view("line-29"));
  screen.scroll("lines", 10_000.0);
  assert!(!screen.in_view("line-0") && screen.in_view("line-29"));
}

const CHAT: ChatId = 1;

const AFTER_A_CRASH: u64 = 1 << 32;

fn small() -> Stage {
  let mut world = World::first();
  world.settings.projects.push(Project {
    folder: FERRY_TIMES.to_owned(),
    ..Project::default()
  });
  world
    .chats
    .push(Conversation::new(CHAT, FERRY_TIMES, "A chat", scene::now()));
  Stage::with(world)
}

#[derive(Clone, Debug)]
enum Note {
  Answer(Answer),
  NoAnswer,
  News(News),
}

struct Line<'a> {
  stage: &'a Stage,
  link: RunnerLink<Messages>,
  notes: Arc<Mutex<Vec<Note>>>,
}

impl<'a> Line<'a> {
  fn to(stage: &'a Stage) -> Self {
    let (link, mut heard) = stage.line();
    let notes = Arc::new(Mutex::new(Vec::new()));
    let noted = notes.clone();
    stage.runtime().spawn(async move {
      while let Ok(news) = heard.next().await {
        noted.lock().unwrap().push(Note::News(news));
      }
    });
    Self { stage, link, notes }
  }

  fn sends(&self, ask: Ask) {
    let (link, notes) = (self.link.clone(), self.notes.clone());
    self.stage.runtime().spawn(async move {
      let answer = link.ask(ask).await;
      notes.lock().unwrap().push(answer.map_or(Note::NoAnswer, Note::Answer));
    });
  }

  fn hears(&self) -> Vec<Note> {
    self.stage.settle();
    std::mem::take(&mut self.notes.lock().unwrap())
  }

  fn heard(&self) -> Vec<String> {
    let says_nothing = |note: &&Note| {
      let Note::News(News::Next { next, .. }) = note else {
        return false;
      };
      matches!(next, Next::Waiting { entries, waiting, .. } if entries.is_empty() && waiting.is_empty())
    };
    let hears = self.hears();
    hears.iter().filter(|note| !says_nothing(note)).map(short).collect()
  }

  fn asks(&self, ask: Ask) -> Vec<String> {
    self.sends(ask);
    self.heard()
  }

  fn answer(&self, ask: Ask) -> Answer {
    self.sends(ask);
    let answer = self.hears().into_iter().find_map(|note| match note {
      Note::Answer(answer) => Some(answer),
      _ => None,
    });
    answer.expect("the runner answers at once")
  }

  fn refused(&self, ask: Ask) -> String {
    self.answer(ask).unwrap_err().told.sentence
  }
}

fn short(note: &Note) -> String {
  let news = match note {
    Note::Answer(Ok(_)) => return "answer".to_owned(),
    Note::Answer(Err(refusal)) => return format!("refused: {}", refusal.told.sentence),
    Note::NoAnswer => return "no answer".to_owned(),
    Note::News(news) => news,
  };
  match news {
    News::Settings(_) => "settings".to_owned(),
    News::Servers(_) => "servers".to_owned(),
    News::Limits(_) => "limits".to_owned(),
    News::Usage(_) => "usage".to_owned(),
    News::Update(_) => "update".to_owned(),
    News::Storage(_) => "storage".to_owned(),
    News::Crash(_) => "crash".to_owned(),
    News::Terminal { .. } => "terminal".to_owned(),
    News::Chats(_) => "chats".to_owned(),
    News::Chat(shown) => format!("chat {}", shown.chat.id),
    News::Held(_) => "held".to_owned(),
    News::NotRead(_) => "not read".to_owned(),
    News::WorktreesChanged => "worktrees".to_owned(),
    News::Origins(_) => "origins".to_owned(),
    News::Notice { chat, .. } => format!("notice of {chat}"),
    News::Gone(chat) => format!("chat {chat} is gone"),
    News::Next { look, next, .. } => match next {
      Next::Back(number) => format!("{look}: back to {number}"),
      Next::Entries(entries) | Next::Waiting { entries, .. } => {
        let numbers = entries.iter().map(|entry| entry.number.to_string());
        let waiting = match next {
          Next::Waiting { waiting, .. } => &waiting[..],
          _ => &[],
        };
        let waiting = waiting.iter().map(|waiting| match &waiting.goes {
          Goes::Now => format!("{} goes now", waiting.number),
          Goes::Unread | Goes::AfterStep => format!("{} waits", waiting.number),
          Goes::AfterTurn(agent) => format!("{} waits for {agent}", waiting.number),
          Goes::NotSent(_) => format!("{} is not sent", waiting.number),
        });
        let all: Vec<String> = numbers.chain(waiting).collect();
        format!("{look}: {}", all.join(" "))
      }
    },
    News::Tasks { look, .. } => format!("{look}: tasks"),
    News::Changes { look, .. } => format!("{look}: changes"),
    News::Lost { look, .. } => format!("{look}: lost"),
    News::SignInAt { page, .. } => format!("shows {page}"),
    News::BrowserCameBack { path, .. } => format!("came back to {path}"),
    News::InPage { call, .. } => format!("{call}: in a page"),
    News::LeavePage(call) => format!("{call}: leaves the page"),
    News::FromScript { chat, .. } => format!("{chat}: from a command"),
  }
}

fn open(after: u64, look: u64) -> Ask {
  Ask::Open {
    chat: CHAT,
    after,
    look,
  }
}

fn close(look: u64) -> Ask {
  Ask::Close { chat: CHAT, look }
}

fn with(account: &str) -> With {
  With {
    account: account.to_owned(),
    model: None,
    effort: None,
  }
}

fn say(text: &str) -> Ask {
  Ask::Say {
    thinking_since: None,
    chat: CHAT,
    message: Message {
      text: text.to_owned(),
      images: Vec::new(),
      command: None,
      device: None,
    },
    with: with("codex"),
    place: None,
  }
}

fn try_again() -> Ask {
  Ask::TryAgain {
    chat: CHAT,
    with: with("codex"),
  }
}

fn answers(question: u64, reply: Said) -> Ask {
  Ask::Answer {
    chat: CHAT,
    question,
    reply,
  }
}

fn allow() -> Said {
  Said::Decision(Decision::Allow { offer: None })
}

fn task(id: u32, background: bool) -> Task {
  Task {
    id,
    who: who("Codex"),
    call: format!("c{id}"),
    command: "cargo test".to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background,
    begun: scene::now(),
    state: TaskState::Running,
    from_terminal: false,
  }
}

fn call() -> ToolCall {
  ToolCall {
    id: "c1".to_owned(),
    tool: "run_command".to_owned(),
    arguments: serde_json::json!({"command": "cargo test"}),
  }
}

fn helper_begins() -> HelperNews {
  HelperNews::Begun {
    by: scene::deepseek_flash(),
    name: "tests".to_owned(),
    task: "Write tests.".to_owned(),
    call: "d1".to_owned(),
    terms: Default::default(),
  }
}

const ASKED: u64 = 4;

fn in_the_middle(chat: &mut Conversation) {
  chat.said("Go.");
  chat.begins(&scene::codex());
  chat.helps(1, helper_begins());
  chat.runs(task(1, false));
  chat.runs(task(2, true));
  chat.prints(2, "It listens.\n");
  let question = chat.asks(who("Codex"), scene::runs(call(), "cargo test", false));
  assert_eq!(question, ASKED);
}

#[test]
fn stage_answers_before_it_tells() {
  let stage = small();
  let line = Line::to(&stage);
  assert_eq!(
    line.asks(Ask::Follow),
    [
      "answer", "terminal", "settings", "servers", "held", "not read", "origins", "limits", "usage", "update", "crash",
      "chats"
    ]
  );
  assert_eq!(
    line.asks(Ask::Change(Change::Theme(Theme::Light))),
    ["answer", "settings"]
  );
  let begin = Ask::Begin {
    project: FERRY_TIMES.to_owned(),
    mode: Some(Mode::Read),
    servers: Default::default(),
  };
  assert_eq!(line.asks(begin), ["answer", "chat 2"]);
  assert_eq!(line.asks(open(0, 1)), ["answer", "1: tasks", "1: changes"]);
}

#[test]
fn stage_answers_after_an_open_chat_and_before_the_list() {
  let stage = small();
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  line.asks(open(0, 1));
  assert_eq!(line.asks(say("Go.")), ["1: 1 2", "answer", "chat 1", "chat 1"]);
  assert_eq!(line.asks(Ask::Stop(CHAT)), ["1: 3", "answer", "chat 1", "chat 1"]);
  assert_eq!(line.asks(try_again()), ["1: 4", "answer", "chat 1", "chat 1"]);
  assert_eq!(line.asks(Ask::StopAll), ["1: 5", "answer", "chat 1", "chat 1"]);

  stage.chat(CHAT, |chat| chat.runs(task(1, true)));
  assert_eq!(line.heard(), ["1: tasks", "chat 1"]);
  assert_eq!(line.asks(Ask::StopAll), ["1: tasks", "answer", "chat 1"]);

  line.asks(say("Go on."));
  let remove = Ask::Change(Change::RemoveProject(FERRY_TIMES.to_owned()));
  assert_eq!(line.asks(remove), ["settings", "1: 8", "answer", "chat 1", "chat 1"]);
}

#[test]
fn stage_tells_the_list_at_once_and_again_when_it_is_saved() {
  let stage = small();
  stage.chat(CHAT, |chat| chat.listed.title.clear());
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  let rows = || {
    let rows = line.hears().into_iter().filter_map(|note| match note {
      Note::News(News::Chat(Shown { chat, .. })) => Some((chat.now, chat.ended, chat.changed, chat.title)),
      _ => None,
    });
    rows.collect::<Vec<_>>()
  };
  let row = |now, ended, minutes: u64, title: &str| (now, ended, scene::now() + minutes * 60_000, title.to_owned());
  let minute = Duration::from_secs(60);

  stage.wait(minute);
  line.sends(say("Go."));
  assert_eq!(
    rows(),
    [row(Now::Working, None, 0, ""), row(Now::Working, None, 1, "Go.")]
  );
  stage.wait(minute);
  stage.chat(CHAT, |chat| {
    chat.asks(who("Codex"), scene::runs(call(), "cargo test", false));
  });
  // When a question is saved, the real runner does not tell the list again.
  assert_eq!(rows(), [row(Now::Waiting, None, 1, "Go.")]);
  stage.wait(minute);
  stage.chat(CHAT, |chat| chat.ends(Ended::Done));
  let done = Some(Outcome::Done);
  assert_eq!(rows(), [row(Now::Idle, done, 2, "Go."), row(Now::Idle, done, 3, "Go.")]);
}

#[test]
fn stage_answers_first_while_it_tells_something_else() {
  let stage = small();
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  for at in 0..400 {
    stage.change(|world| world.settings.general.delegation = !world.settings.general.delegation);
    let (link, notes) = (line.link.clone(), line.notes.clone());
    let title = at.to_string();
    stage.runtime().spawn(async move {
      let answer = link.ask(rename_to(CHAT, &title)).await.unwrap();
      assert_eq!(answer, Ok(Reply::Done));
      notes
        .lock()
        .unwrap()
        .push(Note::Answer(Ok(Reply::Changed(Some(title)))));
    });
  }
  let mut answered = BTreeSet::new();
  for note in line.hears() {
    match note {
      Note::Answer(Ok(Reply::Changed(Some(title)))) => _ = answered.insert(title),
      Note::News(News::Chat(shown)) => {
        let title = &shown.chat.title;
        assert!(answered.contains(title), "the news of {title} came before the answer");
      }
      _ => {}
    }
  }
  assert_eq!(answered.len(), 400);
}

#[test]
fn stage_tells_an_open_chat_in_order() {
  let stage = small();
  let line = Line::to(&stage);
  let long = "x".repeat(400_000);
  stage.chat(CHAT, |chat| {
    for _ in 0..5 {
      chat.said(&long);
    }
  });
  assert_eq!(
    line.asks(open(0, 1)),
    ["answer", "1: tasks", "1: changes", "1: 1 2 3", "1: 4 5"]
  );
  stage.chat(CHAT, |chat| {
    chat.said("Go.");
    chat.runs(task(1, true));
    chat.edits(
      "c1",
      Edited {
        path: "src/main.rs".to_owned(),
        who: who("Codex"),
        from: None,
        how: How::Changed,
        lines: None,
      },
    );
  });
  assert_eq!(line.heard(), ["1: tasks", "1: changes", "1: 6 7"]);
}

#[test]
fn stage_keeps_news_or_answers_back() {
  let stage = small();
  let line = Line::to(&stage);
  line.asks(open(0, 1));
  let news = stage.holds_news();
  assert_eq!(line.asks(say("Go.")), ["answer"]);
  news.go();
  assert_eq!(line.heard(), ["1: 1 2"]);

  let answers = stage.holds_replies(|ask| matches!(ask, Ask::Stop(_)));
  assert_eq!(line.asks(Ask::Stop(CHAT)), ["1: 3"]);
  answers.go();
  assert_eq!(line.heard(), ["answer"]);
}

#[test]
fn stage_ends_what_was_open_when_it_crashes() {
  let stage = small();
  let line = Line::to(&stage);
  stage.chat(CHAT, in_the_middle);
  line.asks(open(0, 1));
  let output = Ask::Output {
    chat: CHAT,
    task: 2,
    begun: None,
    from: 12,
  };
  assert_eq!(line.asks(output.clone()), [""; 0], "it waits for more");
  let before = stage.world(|world| world.chat(CHAT).unwrap().listed.changed);
  stage.wait(Duration::from_secs(60));
  stage.crash();
  assert_eq!(line.heard(), ["no answer"]);

  stage.world(|world| {
    let chat = world.chat(CHAT).unwrap();
    let new: Vec<_> = chat.entries[4..].iter().map(|entry| entry.what.clone()).collect();
    let ends = Ended::Interrupted;
    let helper = Helped {
      helper: 1,
      what: HelperNews::Ended(ends.clone()),
    };
    assert_eq!(
      new,
      [
        What::Withdrawn { question: ASKED },
        What::Helped(helper),
        What::Ended(ends)
      ]
    );
    let listed = &chat.listed;
    assert_eq!((listed.now, listed.ended), (Now::Idle, Some(Outcome::Interrupted)));
    assert_eq!(listed.changed, before, "nobody has done anything in it since");
    assert!(chat.tasks.is_empty() && chat.printed.is_empty());
  });
  let line = Line::to(&stage);
  assert_eq!(line.answer(output), Ok(Reply::Output(None)));
  assert_eq!(
    line.refused(answers(ASKED, allow())),
    "This question no longer waits for an answer."
  );
}

#[test]
fn stage_has_much_higher_numbers_after_a_crash() {
  let stage = small();
  stage.chat(CHAT, |chat| {
    chat.said("Go.");
    chat.begins(&scene::codex());
    chat.text("I look at it.");
  });
  let line = Line::to(&stage);
  assert_eq!(line.asks(open(0, 1)), ["answer", "1: tasks", "1: changes", "1: 1 2 15"]);

  stage.crash_losing(CHAT, 8);
  let line = Line::to(&stage);
  let ended = AFTER_A_CRASH + 1;
  let new = format!("1: {ended}");
  assert_eq!(
    line.asks(open(15, 1)),
    ["answer", "1: tasks", "1: changes", "1: back to 8", &new]
  );
  let text = stage.world(|world| world.chat(CHAT).unwrap().entries[2].what.clone());
  assert_eq!(text, What::Step(Step::Text("I look".to_owned())));

  stage.crash();
  let line = Line::to(&stage);
  assert_eq!(line.asks(open(ended, 1)), ["answer", "1: tasks", "1: changes"]);
  assert_eq!(
    line.asks(open(5, 2)),
    ["answer", "2: tasks", "2: changes", &format!("2: 8 {ended}")],
    "it has the beginning of a text"
  );
  let (first, second) = (2 * AFTER_A_CRASH + 1, 2 * AFTER_A_CRASH + 2);
  assert_eq!(line.asks(say("Go on.")), [&format!("2: {first} {second}"), "answer"]);
}

#[test]
fn stage_works_on_while_the_line_is_cut() {
  let stage = small();
  stage.chat(CHAT, in_the_middle);
  let line = Line::to(&stage);
  line.asks(open(0, 1));
  stage.cut();
  assert_eq!(line.asks(Ask::Follow), ["no answer"]);
  stage.chat(CHAT, |chat| {
    chat.answered(ASKED, allow());
    chat.is_over(1, 0);
  });
  let line = Line::to(&stage);
  assert_eq!(line.asks(open(ASKED, 2)), ["answer", "2: tasks", "2: changes", "2: 5"]);
  stage.world(|world| {
    let chat = world.chat(CHAT).unwrap();
    assert_eq!((chat.listed.now, chat.shown().commands), (Now::Working, 1));
  });
}

#[test]
fn stage_does_nothing_that_it_was_asked_before_a_crash() {
  let stage = small();
  let line = Line::to(&stage);
  let is_rename = |ask: &Ask| renamed(ask).is_some();
  let rename = |title| rename_to(CHAT, title);
  let held = stage.holds(is_rename);
  assert_eq!(line.asks(rename("One")), [""; 0]);
  stage.crash();
  held.go();
  assert_eq!(line.heard(), ["no answer"]);

  let line = Line::to(&stage);
  let held = stage.holds_replies(is_rename);
  assert_eq!(line.asks(rename("Two")), [""; 0]);
  stage.crash();
  held.go();
  assert_eq!(line.heard(), ["no answer"]);
  assert_eq!(stage.asked(renamed), ["One", "Two"]);
  stage.world(|world| assert_eq!(world.chat(CHAT).unwrap().listed.title, "Two"));
}

#[test]
fn stage_refuses_what_a_chat_cannot_do() {
  const GONE: &str = "This chat is no longer there.";
  const WORKS: &str = "An agent is still working in this chat. Stop it or wait until it is done.";
  const OVER: &str = "This question no longer waits for an answer.";
  let stage = small();
  let line = Line::to(&stage);
  assert_eq!(line.refused(rename("X")), GONE);
  assert_eq!(line.refused(Ask::Stop(CSV)), GONE);
  let stop = Ask::StopTask { chat: CSV, task: 1 };
  assert_eq!(line.answer(stop), Ok(Reply::Done));
  assert_eq!(
    line.refused(try_again()),
    "Nobody has said anything in this chat yet, so there is nothing to try again."
  );
  assert_eq!(
    line.refused(say(" \n\u{200b}")),
    "There is nothing in this message. Write something or add a picture."
  );
  stage.change(|world| world.settings.accounts.remove(1));
  assert_eq!(
    line.refused(say("Go.")),
    "This account is no longer there. Take another one."
  );
  let begun = Ask::TryAgain {
    chat: CHAT,
    with: with("claude-code"),
  };
  stage.change(|world| world.settings.accounts = World::first().settings.accounts);

  assert_eq!(line.answer(say("Go.")), Ok(Reply::Done));
  assert_eq!(line.refused(begun.clone()), WORKS);
  assert_eq!(line.refused(answers(2, allow())), OVER);
  let question = stage.chat(CHAT, |chat| {
    chat.asks(who("Codex"), scene::runs(call(), "cargo test", false))
  });
  let takes = |offer| Said::Decision(Decision::Allow { offer: Some(offer) });
  for wrong in [Said::Picked(Vec::new()), takes(9)] {
    assert_eq!(
      line.refused(answers(question, wrong)),
      "This is no answer to that question."
    );
  }
  assert_eq!(line.answer(answers(question, takes(0))), Ok(Reply::Done));
  assert_eq!(line.refused(answers(question, allow())), OVER);

  stage.chat(CHAT, |chat| chat.ends(Ended::Done));
  assert_eq!(
    line.refused(begun.clone()),
    "The last message has its answer, so there is nothing to try again."
  );
  let failure = Failure {
    kind: FailureKind::Other,
    told: Told::said("It broke off."),
  };
  stage.chat(CHAT, |chat| {
    chat.said("Once more.");
    chat.begins(&scene::codex());
    chat.ends(Ended::Failed(failure));
  });
  assert_eq!(line.answer(begun), Ok(Reply::Done));
}

#[test]
fn stage_refuses_what_is_no_picture() {
  let stage = small();
  let line = Line::to(&stage);
  let broken = Image {
    bytes: b"no picture"[..].into(),
    ..scene::picture()
  };
  let says = |images: Vec<Image>| {
    let Ask::Say {
      thinking_since,
      chat,
      mut message,
      with,
      place,
    } = say("")
    else {
      unreachable!()
    };
    message.images = images;
    line.answer(Ask::Say {
      thinking_since,
      chat,
      message,
      with,
      place,
    })
  };
  let refusal = says(vec![scene::picture(), broken]).unwrap_err();
  assert_eq!(refusal.kind, FailureKind::Picture(1));
  assert_eq!(
    refusal.told.sentence,
    "Picture 2 of 2 cannot be sent: it is broken, or neither PNG, JPEG, GIF nor WebP. Nothing of the message was taken. \
     Send it again without this picture, or with another copy of it."
  );
  assert_eq!(says(vec![scene::picture(), scene::photo()]), Ok(Reply::Done));
}

#[test]
fn stage_refuses_settings_like_the_real_runner() {
  let stage = Stage::drawn();
  let line = Line::to(&stage);
  let change = |change| line.refused(Ask::Change(change));
  let own = NewAccount {
    name: "Second".to_owned(),
    agent: AgentKind::Codex { own_folder: true },
    key: None,
    model: None,
    effort: None,
  };
  let same = NewAccount {
    name: "WORK".to_owned(),
    ..own.clone()
  };
  assert_eq!(
    change(Change::AddAccount(same)),
    "Codex has an account `WORK` already. Take another name, to tell them apart."
  );
  let of_this_computer = NewAccount {
    agent: AgentKind::Codex { own_folder: false },
    ..own
  };
  assert_eq!(
    change(Change::AddAccount(of_this_computer)),
    "The sign-in of Codex on this computer is in the list already, as `Work`."
  );
  let elsewhere = Change::Api {
    name: "DeepSeek".to_owned(),
    address: Url::parse("https://example.com/v1").unwrap(),
    images: false,
  };
  assert_eq!(
    change(elsewhere),
    "DeepSeek has keys that were typed in for another address: `Main`, `Team`. Take them away first, and type them in \
     again for the new one."
  );
  let mut github = stage.world(|world| world.settings.server("GitHub").unwrap().clone());
  if let ServerPlace::Web { url, .. } = &mut github.place {
    *url = Url::parse("https://example.com/mcp").unwrap();
  }
  let form = ServerForm {
    server: github,
    typed: BTreeMap::new(),
  };
  let server = "GitHub".to_owned();
  let refused = change(Change::ChangeServer { server, form });
  assert!(
    refused.starts_with("The locked values were typed in for another address or command"),
    "{refused}"
  );
}

#[test]
fn stage_hears_looks_in_any_order() {
  let stage = small();
  stage.chat(CHAT, |chat| chat.said("Go."));
  let line = Line::to(&stage);
  let says = |text: &'static str| stage.chat(CHAT, |chat| chat.said(text));
  assert_eq!(line.asks(open(1, 2)), ["answer", "2: tasks", "2: changes"]);
  assert_eq!(line.asks(open(0, 1)), ["answer"], "an earlier one comes too late");
  assert_eq!(line.asks(close(1)), ["answer"]);
  says("One.");
  assert_eq!(line.heard(), ["2: 2"]);

  assert_eq!(line.asks(close(4)), ["answer"]);
  assert_eq!(line.asks(open(0, 4)), ["answer"], "it was closed before it was open");
  says("Two.");
  assert_eq!(line.heard(), [""; 0]);
  assert_eq!(line.asks(open(2, 5)), ["answer", "5: tasks", "5: changes", "5: 3"]);
}

#[test]
fn stage_tells_that_an_open_chat_is_gone() {
  let stage = small();
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  stage.chat(CHAT, in_the_middle);
  line.asks(open(ASKED, 1));
  assert_eq!(
    line.asks(Ask::Delete(CHAT)),
    [
      "answer",
      "1: tasks",
      "1: 5 6 7",
      "chat 1",
      "chat 1",
      "1: lost",
      "chat 1 is gone"
    ]
  );
  assert_eq!(line.asks(open(0, 2)), ["refused: This chat is no longer there."]);
}

#[test]
fn stage_gives_nothing_twice() {
  let stage = small();
  let line = Line::to(&stage);
  let begin = || Ask::Begin {
    project: FERRY_TIMES.to_owned(),
    mode: None,
    servers: Default::default(),
  };
  assert_eq!(line.answer(begin()), Ok(Reply::Begun(2)));
  line.asks(Ask::Delete(2));
  assert_eq!(line.answer(begin()), Ok(Reply::Begun(3)));
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != 3));
  assert_eq!(line.answer(begin()), Ok(Reply::Begun(4)));

  let add = || {
    let new = NewAccount {
      name: "Second".to_owned(),
      agent: AgentKind::Codex { own_folder: true },
      key: None,
      model: None,
      effort: None,
    };
    match line.answer(Ask::Change(Change::AddAccount(new))) {
      Ok(Reply::Changed(Some(id))) => id,
      other => panic!("{other:?}"),
    }
  };
  let first = add();
  match line.answer(Ask::Standing(first.clone())) {
    Ok(Reply::Standing(checked)) => assert_eq!(checked.standing.unwrap_err().kind, FailureKind::SignedOut),
    other => panic!("{other:?}"),
  }
  line.asks(Ask::Change(Change::RemoveAccount(first.clone())));
  assert_ne!(add(), first);
}

#[test]
fn stage_takes_another_key() {
  let stage = Stage::drawn();
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  let key = |world: &World| world.settings.account(TEAM).unwrap().key.clone();
  let before = stage.world(key);
  stage.change(|world| world.limits[0].account = TEAM.to_owned());
  let refused = line.answer(Ask::Models(TEAM.to_owned())).unwrap_err();
  assert_eq!(refused.kind, FailureKind::KeyRefused);

  let change = Change::AccountKey {
    account: TEAM.to_owned(),
    key: Some(Typed::new("another")),
  };
  assert_eq!(line.asks(Ask::Change(change)), ["answer", "settings", "limits"]);
  let after = stage.world(key);
  assert!(after.is_some() && after != before);
  assert!(stage.world(|world| world.limits.is_empty()));
  let models = |account: &str| line.answer(Ask::Models(account.to_owned())).unwrap();
  assert_eq!(models(TEAM), models(DEEPSEEK));
}

#[test]
fn stage_lets_one_window_sign_in_at_a_time() {
  let stage = Stage::drawn();
  let (one, other) = (Line::to(&stage), Line::to(&stage));
  let shows: &str = &format!("shows {SIGN_IN_PAGE}");
  let sign_in = || Ask::SignIn(NORTHWIND.to_owned());
  assert_eq!(one.asks(sign_in()), [shows]);
  assert_eq!(other.asks(sign_in()), [shows]);
  assert_eq!(one.heard(), ["refused: The sign-in was cancelled."]);
  let mut cancelled = other.asks(Ask::CancelSignIn(NORTHWIND.to_owned()));
  cancelled.sort();
  assert_eq!(cancelled, ["answer", "refused: The sign-in was cancelled."]);
  let nobody = catch_unwind(AssertUnwindSafe(|| {
    stage.signs_in(&SignInTo::Account(NORTHWIND.to_owned()));
  }));
  assert!(nobody.is_err());

  assert_eq!(one.asks(sign_in()), [shows]);
  stage.signs_in(&SignInTo::Account(NORTHWIND.to_owned()));
  assert_eq!(one.heard(), ["answer"]);
  assert!(matches!(
    one.answer(Ask::Standing(NORTHWIND.to_owned())),
    Ok(Reply::Standing(checked)) if checked.standing.is_ok()
  ));
  assert!(one.answer(Ask::Models(NORTHWIND.to_owned())).is_ok());
}

#[test]
fn stage_connects_a_server_after_its_sign_in() {
  let stage = Stage::drawn();
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  let figma = "Figma".to_owned();
  line.asks(Ask::SignInToServer(figma.clone()));
  stage.signs_in(&SignInTo::Server(figma.clone()));
  let states = line.hears().into_iter().filter_map(|note| match note {
    Note::News(News::Servers(servers)) => {
      let own = servers.into_iter().find(|server| server.name == figma)?;
      Some((own.signed_in, own.state))
    }
    _ => None,
  });
  let states: Vec<_> = states.collect();
  assert!(
    matches!(
      &states[..],
      [(true, ServerState::Connecting), (true, ServerState::Ready { tools, .. })] if !tools.is_empty()
    ),
    "{states:?}"
  );
  assert_eq!(
    line.asks(Ask::SignOutOfServer(figma.clone())),
    ["answer", "servers", "servers"]
  );
  stage.world(|world| {
    let own = world.servers.iter().find(|server| server.name == figma).unwrap();
    assert_eq!((own.signed_in, &own.state), (false, &ServerState::NeedsSignIn));
  });
}

#[test]
fn stage_shares_a_sign_in_between_servers_at_one_address() {
  let stage = Stage::drawn();
  let line = Line::to(&stage);
  let figma = stage.world(|world| world.settings.server("Figma").unwrap().clone());
  let add = |name: &str| {
    let server = Server {
      name: name.to_owned(),
      on: false,
      ..figma.clone()
    };
    let form = ServerForm {
      server,
      typed: BTreeMap::new(),
    };
    assert_eq!(
      line.answer(Ask::Change(Change::AddServer(form))),
      Ok(Reply::Changed(None))
    );
  };
  let is_signed_in = |name: &str| {
    let is_it = |server: &ServerStatus| server.name == name && server.signed_in;
    stage.world(|world| world.servers.iter().any(is_it))
  };
  add("Second");
  assert!(!is_signed_in("Second"));
  line.asks(Ask::SignInToServer("Figma".to_owned()));
  stage.signs_in(&SignInTo::Server("Figma".to_owned()));
  assert_eq!(line.heard(), ["answer"]);
  add("Third");
  assert!(is_signed_in("Second") && is_signed_in("Third"));
  assert_eq!(line.answer(Ask::SignOutOfServer("Third".to_owned())), Ok(Reply::Done));
  assert!(!is_signed_in("Figma") && !is_signed_in("Second"));
}

#[test]
fn stage_names_a_chat_by_its_first_message() {
  let long = "Look at the way in which the window is told about a change of the settings, and make it simpler.";
  for (said, title) in [
    ("\n  Fix the login  \nIt is broken.", "Fix the login"),
    (long, "Look at the way in which the window is told about a change…"),
    ("\u{200b}\u{202e}\nFix\u{a0}the\u{2028}login", "Fix the login"),
  ] {
    let mut chat = Conversation::new(CHAT, FERRY_TIMES, "", 0);
    chat.said(said);
    chat.said("Another one");
    assert_eq!(chat.listed.title, title);
  }
}

#[test]
fn stage_stops_what_belongs_to_the_turn() {
  let stage = small();
  let line = Line::to(&stage);
  stage.chat(CHAT, in_the_middle);
  line.asks(Ask::Stop(CHAT));
  stage.world(|world| {
    let chat = world.chat(CHAT).unwrap();
    let new: Vec<_> = chat.entries[4..].iter().map(|entry| entry.what.clone()).collect();
    let helper = Helped {
      helper: 1,
      what: HelperNews::Ended(Ended::Stopped),
    };
    assert_eq!(
      new,
      [
        What::Withdrawn { question: ASKED },
        What::Ended(Ended::Stopped),
        What::Helped(helper)
      ]
    );
    let states: Vec<_> = chat.tasks.iter().map(|task| task.state.is_over()).collect();
    assert_eq!((states, chat.shown().commands), (vec![true, false], 1));
    assert_eq!(chat.listed.now, Now::Idle);
  });
  line.asks(Ask::StopAll);
  assert_eq!(stage.world(|world| world.chat(CHAT).unwrap().shown().commands), 0);
}

#[test]
fn stage_stops_the_chats_of_a_project_that_is_removed() {
  let stage = small();
  let line = Line::to(&stage);
  stage.chat(CHAT, in_the_middle);
  line.asks(Ask::Follow);
  let remove = Ask::Change(Change::RemoveProject(FERRY_TIMES.to_owned()));
  assert_eq!(line.asks(remove), ["settings", "answer", "chat 1", "chat 1"]);
  stage.world(|world| {
    let shown = world.chat(CHAT).unwrap().shown();
    assert_eq!((shown.chat.now, shown.commands), (Now::Idle, 0));
  });
  let refused = format!("The project of this chat was removed: `{FERRY_TIMES}`. Add the folder again to go on here.");
  assert_eq!(line.refused(say("Go on.")), refused);
  assert_eq!(line.refused(try_again()), refused);
}

#[test]
fn stage_refuses_held_pictures_that_are_stopped() {
  const STOPPED: &str =
    "refused: The message was stopped before it was in the chat. Send it again if you want an answer.";
  let stage = small();
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  let held = stage.holds(|ask| matches!(ask, Ask::Say { .. }));
  let mut look = say("Look.");
  if let Ask::Say { message, .. } = &mut look {
    message.images.push(scene::picture());
  }
  assert_eq!(line.asks(look.clone()), [""; 0]);
  let mut heard = line.asks(Ask::Stop(CHAT));
  heard.sort();
  assert_eq!(heard, ["answer", STOPPED]);

  assert_eq!(line.asks(look), [""; 0]);
  let remove = Ask::Change(Change::RemoveProject(FERRY_TIMES.to_owned()));
  assert_eq!(line.asks(remove), ["settings", STOPPED, "answer"]);
  held.go();
  line.heard();
  assert_eq!(stage.world(|world| world.chat(CHAT).unwrap().last()), 0);
}

#[test]
fn stage_stops_a_held_message_in_the_chat() {
  let stage = small();
  let line = Line::to(&stage);
  line.asks(Ask::Follow);
  line.asks(open(0, 1));
  let begins = |ask: &Ask| match ask {
    Ask::Say { message, .. } => message.text == "Go.",
    ask => matches!(ask, Ask::TryAgain { .. }),
  };
  let _held = stage.holds(begins);
  assert_eq!(line.asks(say("Go.")), [""; 0]);
  line.sends(Ask::Stop(CHAT));
  let heard = line.asks(say("Go on."));
  let told = |entries: &str| [entries.to_owned(), "answer".into(), "chat 1".into(), "chat 1".into()];
  assert_eq!(
    heard,
    [told("1: 1 2"), told("1: 3"), told("1: 4 5")].concat(),
    "what comes after the stop waits for it"
  );
  line.asks(Ask::Stop(CHAT));
  assert_eq!(line.asks(try_again()), [""; 0]);
  assert_eq!(line.asks(Ask::Stop(CHAT)), [told("1: 7"), told("1: 8")].concat());
  stage.world(|world| {
    let entries = &world.chat(CHAT).unwrap().entries;
    let ends = entries.iter().filter(|entry| entry.what == What::Ended(Ended::Stopped));
    assert_eq!(ends.map(|entry| entry.number).collect::<Vec<_>>(), [3, 6, 8]);
  });

  let removed =
    format!("refused: The project of this chat was removed: `{FERRY_TIMES}`. Add the folder again to go on here.");
  for (stop, says) in [
    (Ask::StopAll, "answer"),
    (Ask::Delete(CHAT), "answer"),
    (
      Ask::Change(Change::RemoveProject(FERRY_TIMES.to_owned())),
      removed.as_str(),
    ),
  ] {
    let stage = small();
    let line = Line::to(&stage);
    let _held = stage.holds(begins);
    assert_eq!(line.asks(say("Go.")), [""; 0]);
    assert_eq!(line.asks(stop), [says, "answer"]);
    let is_idle = |chat: &Conversation| chat.listed.now == Now::Idle;
    assert!(stage.world(|world| world.chats.iter().all(is_idle)));
  }
}

#[test]
fn stage_keeps_messages_that_wait_as_the_real_runner_does() {
  let stage = small();
  let line = Line::to(&stage);
  line.asks(open(0, 1));
  line.asks(say("Go."));
  let of_claude = |text: &str| match say(text) {
    Ask::Say {
      chat, message, place, ..
    } => Ask::Say {
      thinking_since: None,
      chat,
      message,
      with: with("claude-code"),
      place,
    },
    other => other,
  };
  let Ask::Say {
    chat,
    message,
    with: account,
    place,
    thinking_since,
  } = say("One.")
  else {
    unreachable!()
  };
  assert_eq!(
    line.asks(Ask::Steer {
      chat,
      message,
      with: account,
      place,
      thinking_since
    }),
    ["1: 1 waits", "answer"]
  );
  assert_eq!(line.asks(of_claude("Two.")), ["1: 1 waits 2 waits for Codex", "answer"]);
  assert_eq!(
    line.asks(say("Three.")),
    ["1: 1 waits 2 waits for Codex 3 waits for Claude Code", "answer"]
  );
  let take_out = |waiting| Ask::TakeOut { chat: CHAT, waiting };
  let Ok(Reply::TookOut(Some(taken))) = line.answer(take_out(1)) else {
    panic!("it waits");
  };
  assert_eq!((&*taken.message.text, &taken.with), ("One.", &with("codex")));
  assert_eq!(line.answer(take_out(1)), Ok(Reply::TookOut(None)));
  let put_back = Ask::PutBack {
    chat: CHAT,
    waiting: 1,
    message: taken.message,
    with: taken.with,
    once: Some(1),
  };
  for told in [true, false] {
    let news = told.then(|| "1: 1 waits 2 waits for Codex 3 waits for Claude Code".to_owned());
    let expected: Vec<String> = news.into_iter().chain(["answer".to_owned()]).collect();
    assert_eq!(line.asks(put_back.clone()), expected, "a second time it does nothing");
  }
  let send_now = |waiting| Ask::SendNow { chat: CHAT, waiting };
  assert_eq!(
    line.asks(send_now(3)),
    ["answer", "1: 1 waits 3 waits 2 waits for Codex"]
  );
  stage.chat(CHAT, Conversation::takes_what_is_for_it);
  assert_eq!(line.heard(), ["1: 3 4 2 waits for Codex"]);
  stage.chat(CHAT, |chat| chat.ends(Ended::Done));
  assert_eq!(line.heard(), ["1: 5 6 7"], "it begins the next turn");

  line.asks(say("Four."));
  line.asks(take_out(4));
  assert_eq!(line.asks(Ask::Stop(CHAT)), ["1: 8", "answer"]);
  line.asks(Ask::PutBack {
    chat: CHAT,
    waiting: 4,
    message: Message {
      text: "Four.".to_owned(),
      images: Vec::new(),
      command: None,
      device: None,
    },
    with: with("codex"),
    once: Some(2),
  });
  assert_eq!(line.asks(open(8, 2)).pop().unwrap(), "2: 4 is not sent");
  assert_eq!(line.asks(send_now(4)).pop().unwrap(), "2: 9 10");
}
