use std::sync::Arc;
use std::time::Duration;

use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness::chat::under_box::{UnderBox, UnderBoxProps};
use simpleharness::desk::Desk;
use simpleharness::known::SignInTo;
use simpleharness::place::{Leads, Page, Place};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Now, Question};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::question::Choice;
use simpleharness_link::server::{Server, ServerState, ServerStatus};
use simpleharness_link::settings::{Change, Project, ServerForm};
use simpleharness_link::told::Told;
use simpleharness_link::turn::Step;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::message_box::{MessageBox, State, agent_picker};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::theme::Space;

use crate::support::conversation::who;
use crate::support::scene::{
  CLAUDE, CODEX, CSV, DEEPSEEK, FERRY_TIMES, NORTHWIND, NOTES_SITE, PARSER, PHOTO_SORTER, TEAM, codex,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::words;
use crate::support::world::refusal;

const ALL: Dimension = Dimension::Pct(100.0);
const BEGUN: (u32, u32) = (792, 600);
const NEW: (u32, u32) = (712, 600);
const NARROW: (u32, u32) = (352, 600);
const REST: Duration = Duration::from_millis(600);

const TEXT: &str = "message-text";
const REFUSED: &str = "The settings cannot be written: access is denied.";
const SECRET: &str = r"E:\secret";
const HARBOUR: &str = r"E:\code\harbour-map";

fn page(stage: &Stage, size: (u32, u32)) -> Screen<'_> {
  let text = Signal::new(String::new());
  let agent = Arc::new(|ctx: &mut _| agent_picker("Claude Code", "Opus 5.6 High", false).mount(ctx));
  let on_press = Arc::new(|_| {});
  let mut screen = Screen::of(stage, size, move |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    let is_new = chat.number.get().is_none();
    let message = MessageBox {
      id: "message".into(),
      text: text.clone(),
      hint: if is_new {
        "Describe a task"
      } else {
        "Ask for a follow-up"
      }
      .to_owned(),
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
      agent: agent.clone(),
      on_press: on_press.clone(),
    };
    let below = is_new.then(|| Row::new().flex(1.0));
    Column::new()
      .size(ALL, ALL)
      .padding(Space::Lg)
      .spacing(Space::Sm)
      .child(quiet("Elsewhere").id("elsewhere").on_click(|_| {}))
      .child(Row::new().flex(1.0))
      .child(Element::from(message))
      .child(ctx.mount::<UnderBox>(UnderBoxProps { chat }))
      .with_children(below)
      .into()
  });
  screen.settle();
  screen
}

fn begun(stage: &Stage) -> Screen<'_> {
  let mut screen = page(stage, BEGUN);
  screen.open(CSV);
  screen.settle();
  screen
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn row(screen: &Screen<'_>) -> [String; 4] {
  ["project", "account", "mode", "tools"].map(|part| says(screen, &format!("under-box-{part}")))
}

fn is_checked(screen: &mut Screen<'_>, id: &str) -> bool {
  screen.said(id, "a11y_checked").as_deref() == Some("true")
}

fn refused(screen: &Screen<'_>) -> Option<String> {
  let chat = screen.desk.known.shown().get_untracked();
  chat
    .refused
    .get_untracked()
    .map(|refused| refused.refusal.told.sentence)
}

fn is_switch(ask: &Ask) -> bool {
  matches!(ask, Ask::SwitchServer { .. })
}

fn switched(stage: &Stage) -> Vec<(String, bool)> {
  stage.asked(|ask| match ask {
    Ask::SwitchServer { server, on, .. } => Some((server.clone(), *on)),
    _ => None,
  })
}

fn modes(stage: &Stage) -> Vec<(ChatId, Mode)> {
  stage.asked(|ask| match ask {
    Ask::Mode { chat, mode } => Some((*chat, *mode)),
    _ => None,
  })
}

fn project(folder: &str) -> Place {
  Place::NewChat {
    project: Some(folder.to_owned()),
  }
}

fn figma() -> SignInTo {
  SignInTo::Server("Figma".to_owned())
}

fn failed() -> ServerState {
  ServerState::Failed {
    why: Told::said("The connection was refused."),
    output: String::new(),
    again: true,
  }
}

fn at_the_letter(screen: &mut Screen<'_>, server: &str) -> (f32, f32) {
  let line = screen.bounds(&format!("switch-server-{server}"));
  (line.x + 16.0, line.y + line.height / 2.0)
}

fn press_the_switch(screen: &mut Screen<'_>, server: &str) {
  let line = screen.bounds(&format!("switch-server-{server}"));
  let (x, y) = (line.x + line.width - 20.0, line.y + line.height / 2.0);
  screen.click_at(x, y, lurq::app::events::MouseButton::Left, 1);
  screen.settle();
}

#[test]
fn under_box_says_what_the_next_message_goes_with() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  assert_eq!(row(&screen), ["ferry-times", "Work", "Workspace write", "54 tools on"]);
  screen.picture("under-box-begun");
  screen.desk.places.go(Place::NewChat {
    project: Some(PHOTO_SORTER.to_owned()),
  });
  screen.until("the row is that of the new chat", |screen| {
    says(screen, "under-box-project") == "photo-sorter"
  });
  let now = screen.desk.known.shown().get_untracked();
  let with = now.goes_with().unwrap();
  let name = stage.world(|world| world.settings.account(&with.account).unwrap().name.clone());
  assert_eq!(says(&screen, "under-box-account"), name);
}

#[test]
fn under_box_says_before_anything_is_sent_that_an_account_cannot_work() {
  for (account, says_so, leads_to) in [
    (NORTHWIND, "Northwind client · Signed out", "sign-in"),
    (TEAM, "Team · Key refused", "replace-key"),
  ] {
    let stage = Stage::drawn();
    stage.change(|world| world.settings.general.start_with = Some(account.to_owned()));
    let mut screen = Screen::on(&stage);
    screen.settle();
    assert_eq!(says(&screen, "under-box-account"), says_so);
    screen.picture(&format!("under-box-{leads_to}-before-sending"));

    screen.click("under-box-account");
    screen.settle();
    screen.click(&format!("account-{account}"));
    screen.settle();
    assert!(!screen.is_there("account-menu"));
    assert!(screen.is_there("agent-menu") && screen.is_there(leads_to), "{account}");
    screen.key("Esc");
    screen.settle();

    let chat = screen.desk.known.shown().get_untracked();
    chat.chosen.set(Some(With {
      account: CLAUDE.to_owned(),
      model: None,
      effort: None,
    }));
    screen.settle();
    assert_eq!(says(&screen, "under-box-account"), "Work");
  }
}

#[test]
fn under_box_keeps_the_last_account_even_when_signed_out() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let general = &mut world.settings.general;
    general.start_with_last = true;
    general.last = Some(With {
      account: NORTHWIND.to_owned(),
      model: Some("gpt-6.3-astra".into()),
      effort: Some("medium".into()),
    });
  });
  let mut screen = Screen::on(&stage);
  screen.settle();
  assert_eq!(says(&screen, "under-box-account"), "Northwind client · Signed out");
}

#[test]
fn under_box_has_no_account_where_there_is_none() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.accounts.clear());
  let screen = page(&stage, NEW);
  assert!(!screen.is_there("under-box-account"));
  assert_eq!(says(&screen, "under-box-project"), "ferry-times");
}

#[test]
fn under_box_counts_the_tools_of_servers_that_are_on_and_ready() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let mut counts = |change: fn(&mut crate::support::world::World), many: &str| {
    stage.change(change);
    screen.settle();
    assert_eq!(says(&screen, "under-box-tools"), many);
  };
  counts(|world| world.server("GitHub", ServerState::Connecting), "36 tools on");
  counts(|world| world.server("Postgres", failed()), "30 tools on");
  counts(|world| world.connects("GitHub"), "48 tools on");
  counts(|world| world.connects("Figma"), "52 tools on");
  counts(
    |world| {
      let mut servers = world.settings.servers.iter_mut();
      servers.find(|server| server.name == "GitHub").unwrap().on = false;
    },
    "34 tools on",
  );
}

#[test]
fn under_box_takes_a_new_chat_to_another_project() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, NEW);
  assert_eq!(
    screen.desk.places.now().get_untracked(),
    Place::NewChat { project: None }
  );
  assert_eq!(says(&screen, "under-box-project"), "ferry-times");
  screen.picture("under-box-new-chat");
  for (folder, name) in [(PHOTO_SORTER, "photo-sorter"), (NOTES_SITE, "notes-site")] {
    screen.click("under-box-project");
    screen.click(&format!("choose-project-{folder}"));
    screen.settle();
    assert_eq!(screen.desk.places.now().get_untracked(), project(folder));
    assert_eq!(says(&screen, "under-box-project"), name);
    assert!(!screen.is_there("choose-new-project"), "the menu is closed");
  }
  assert_eq!(
    screen.desk.places.leads().get_untracked(),
    Leads::default(),
    "it is the same page"
  );

  screen.click("under-box-project");
  let ticked: Vec<bool> = [FERRY_TIMES, PHOTO_SORTER, NOTES_SITE]
    .map(|folder| is_checked(&mut screen, &format!("choose-project-{folder}")))
    .into();
  assert_eq!(ticked, [false, false, true]);
}

#[test]
fn under_box_lists_projects_with_their_folders() {
  let stage = Stage::drawn();
  let photos = r"D:\Kim\photos\photo-sorter";
  stage.change(|world| world.settings.projects[1].folder = photos.to_owned());
  let mut screen = page(&stage, NEW);
  screen.click("under-box-project");
  let lines = [
    (FERRY_TIMES, r"ferry-times · E:\code"),
    (photos, r"photo-sorter · D:\Kim\photos"),
    (NOTES_SITE, r"notes-site · E:\code"),
  ];
  for (folder, line) in lines {
    assert_eq!(says(&screen, &format!("choose-project-{folder}")), line);
  }
  assert_eq!(says(&screen, "choose-new-project"), "Add project");
  let (menu, button) = (screen.bounds("project-menu"), screen.bounds("under-box-project"));
  assert_eq!(
    (menu.x, menu.y, menu.width),
    (button.x - 8.0, button.y + button.height + 4.0, 280.0)
  );
}

#[test]
fn under_box_takes_the_next_project_while_the_tip_of_the_last_one_shows() {
  let stage = Stage::drawn();
  let folder = |at: usize| format!(r"D:\of-the-harbour-office-with-all-winters\timetables\number-{at}");
  stage.change(|world| {
    for (at, project) in world.settings.projects.iter_mut().enumerate() {
      project.folder = folder(at);
    }
  });
  for size in [NEW, (420, 600)] {
    let mut screen = page(&stage, size);
    for (from, to) in [(0, 1), (1, 2), (2, 1), (1, 0)] {
      screen.click("under-box-project");
      screen.leave();
      screen.wait(REST);
      let line = screen.bounds(&format!("choose-project-{}", folder(from)));
      screen.hover_at(line.x + 140.0, line.center().1);
      screen.wait(REST);
      let said = screen.texts().matches("with-all-winters").count();
      assert!(said > 3, "{from} says nothing");
      screen.click(&format!("choose-project-{}", folder(to)));
      screen.settle();
      assert_eq!(
        screen.desk.places.now().get_untracked(),
        project(&folder(to)),
        "{size:?}: after {from}"
      );
    }
  }
}

#[test]
fn under_box_begins_with_a_project_when_there_is_none() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.projects.clear());
  let mut screen = page(&stage, NEW);
  assert_eq!(says(&screen, "under-box-project"), "Add project");
  screen.click("under-box-project");
  assert_eq!(says(&screen, "project-menu"), "Add project");
}

#[test]
fn under_box_says_above_the_message_why_a_folder_is_no_project() {
  let stage = Stage::drawn();
  let why = "The folder can’t be read: access is denied.";
  stage.change(|world| world.folders.insert(SECRET.to_owned(), Err(refusal(why))));
  let mut screen = Screen::on(&stage);
  screen.settle();
  let adds = |screen: &mut Screen, folder: &str| {
    stage.picks(folder);
    screen.click("under-box-project");
    screen.click("choose-new-project");
    screen.settle();
  };
  let added = || stage.asked(|ask| matches!(ask, Ask::Change(Change::AddProject(_))).then_some(()));

  adds(&mut screen, SECRET);
  screen.awaits(why);
  assert_eq!(refused(&screen).as_deref(), Some(why));
  assert!(screen.bounds("refused-close").y < screen.bounds("message").y);
  assert!(added().is_empty());

  stage.refuses(|ask| matches!(ask, Ask::Change(_)), REFUSED);
  adds(&mut screen, HARBOUR);
  screen.awaits(REFUSED);
  assert_eq!(added().len(), 1);
  assert_eq!(says(&screen, "under-box-project"), "ferry-times");

  stage.obeys();
  adds(&mut screen, HARBOUR);
  assert_eq!(screen.desk.places.now().get_untracked(), project(HARBOUR));
  assert_eq!(says(&screen, "under-box-project"), "harbour-map");
  assert_eq!(refused(&screen), None, "another one was taken");

  adds(&mut screen, SECRET);
  screen.awaits(why);
  screen.click("under-box-project");
  screen.click(&format!("choose-project-{FERRY_TIMES}"));
  screen.settle();
  assert!(!screen.is_there("refused-close"));
}

#[test]
fn under_box_only_shows_the_project_once_the_chat_has_begun() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-project");
  screen.settle();
  assert!(!screen.is_there("choose-new-project"));
  let label = screen.text("under-box-project");
  assert!(!label.contains('\u{e06d}'), "it has an arrow: {label}");

  screen.desk.places.go(project(FERRY_TIMES));
  screen.settle();
  let chat = screen.desk.known.shown().get_untracked();
  chat.draft.text.set("Sort the photos.".to_owned());
  let held = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
  chat.send();
  screen.settle();
  screen.click("under-box-project");
  screen.settle();
  assert!(
    !screen.is_there("choose-new-project"),
    "the first message is on its way with this project"
  );
  held.go();
}

#[test]
fn under_box_changes_the_mode_of_a_chat_at_once() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, BEGUN);
  screen.open(PARSER);
  screen.settle();
  assert_eq!(
    stage.world(|world| world.chat(PARSER).unwrap().listed.now),
    Now::Working
  );
  assert_eq!(says(&screen, "under-box-mode"), "Workspace write");
  for (id, mode) in [
    ("autopilot", Mode::Autopilot),
    ("read", Mode::Read),
    ("write", Mode::Write),
  ] {
    screen.click("under-box-mode");
    screen.click(&format!("choose-mode-{id}"));
    screen.settle();
    assert_eq!(says(&screen, "under-box-mode"), *words().mode(mode));
    assert_eq!(modes(&stage).last(), Some(&(PARSER, mode)));
    if mode == Mode::Autopilot {
      screen.picture("under-box-autopilot");
    }
  }
  assert_eq!(refused(&screen), None);
}

#[test]
fn under_box_says_what_each_mode_means() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-mode");
  for (id, mode) in [
    ("read", Mode::Read),
    ("write", Mode::Write),
    ("autopilot", Mode::Autopilot),
  ] {
    let line = says(&screen, &format!("choose-mode-{id}"));
    assert_eq!(line, format!("{} {}", words().mode(mode), words().mode_says(mode)));
    assert_eq!(
      is_checked(&mut screen, &format!("choose-mode-{id}")),
      mode == Mode::Write
    );
  }
  let (menu, button) = (screen.bounds("mode-menu"), screen.bounds("under-box-mode"));
  assert_eq!(
    (menu.x, menu.y + menu.height, menu.width),
    (button.x - 8.0, button.y - 4.0, 372.0)
  );
}

#[test]
fn under_box_keeps_the_mode_that_the_runner_does_not_change() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  stage.refuses(|ask| matches!(ask, Ask::Mode { .. }), REFUSED);
  screen.click("under-box-mode");
  screen.click("choose-mode-autopilot");
  screen.settle();
  assert_eq!(says(&screen, "under-box-mode"), "Workspace write");
  assert_eq!(refused(&screen).as_deref(), Some(REFUSED));
  stage.obeys();
  screen.click("under-box-mode");
  screen.click("choose-mode-autopilot");
  screen.settle();
  assert_eq!(says(&screen, "under-box-mode"), "Autopilot");
  assert_eq!(refused(&screen), None);
}

#[test]
fn under_box_waits_for_one_mode_before_it_takes_another() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let held = stage.holds(|ask| matches!(ask, Ask::Mode { .. }));
  screen.click("under-box-mode");
  screen.click("choose-mode-autopilot");
  screen.click("under-box-mode");
  screen.click("choose-mode-read");
  screen.settle();
  assert_eq!(
    says(&screen, "under-box-mode"),
    "Workspace write",
    "it says what the runner goes by"
  );
  held.go();
  screen.until("the runner has changed it", |screen| {
    says(screen, "under-box-mode") == "Autopilot"
  });
  assert_eq!(modes(&stage), [(CSV, Mode::Autopilot)]);
}

#[test]
fn under_box_begins_a_new_chat_in_its_mode() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.projects[1].mode = Some(Mode::Read));
  let mut screen = page(&stage, NEW);
  screen.click("under-box-project");
  screen.click(&format!("choose-project-{PHOTO_SORTER}"));
  screen.settle();
  assert_eq!(
    says(&screen, "under-box-mode"),
    "Workspace read",
    "this project begins so"
  );
  screen.click("under-box-mode");
  screen.click("choose-mode-autopilot");
  screen.settle();
  assert_eq!(says(&screen, "under-box-mode"), "Autopilot");
  assert_eq!(modes(&stage), []);

  let chat = screen.desk.known.shown().get_untracked();
  chat.draft.text.set("Sort the photos.".to_owned());
  chat.send();
  screen.until("the chat has begun", |_| chat.number.get_untracked().is_some());
  let begun = stage.asked(|ask| match ask {
    Ask::Begin { project, mode, .. } => Some((project.clone(), *mode)),
    _ => None,
  });
  assert_eq!(begun, [(PHOTO_SORTER.to_owned(), Some(Mode::Autopilot))]);
  screen.settle();
  assert_eq!(says(&screen, "under-box-mode"), "Autopilot");
}

#[test]
fn under_box_shows_the_servers_and_their_tools() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-tools");
  assert_eq!(says(&screen, "built-in-tools"), "Built-in tools · 30 always on");
  for (server, line, is_on) in [
    ("GitHub", "G GitHub · 18", true),
    ("Postgres", "P Postgres · 6", true),
    ("Playwright", "P Playwright", false),
    ("Figma", "F Figma Sign in", true),
  ] {
    let id = format!("switch-server-{server}");
    assert_eq!(says(&screen, &id), line);
    assert_eq!(is_checked(&mut screen, &id), is_on, "{server}");
  }
  let (menu, row) = (screen.bounds("servers-menu"), screen.bounds("under-box"));
  assert_eq!(
    (menu.x + menu.width, menu.y + menu.height, menu.width),
    (row.x + row.width, row.y - 8.0, 284.0)
  );

  screen.click("manage-servers");
  screen.settle();
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Settings(Page::Servers));
}

#[test]
fn under_box_has_its_own_tools_without_any_server() {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.settings.servers.clear();
    world.servers.clear();
  });
  let mut screen = begun(&stage);
  assert_eq!(says(&screen, "under-box-tools"), "30 tools on");
  screen.click("under-box-tools");
  assert_eq!(
    says(&screen, "servers-menu"),
    "Built-in tools · 30 always on Manage servers"
  );
  let (own, manage) = (screen.bounds("built-in-tools"), screen.bounds("manage-servers"));
  let between = manage.y - (own.y + own.height);
  assert!(between < own.height, "{between} are between the two lines");
}

#[test]
fn under_box_counts_programs_only_while_they_are_on() {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.settings.servers.clear();
    world.servers.clear();
  });
  let mut screen = begun(&stage);
  assert_eq!(says(&screen, "under-box-tools"), "30 tools on");
  stage.change(|world| world.settings.general.programs = true);
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), "31 tools on");
  screen.click("under-box-tools");
  assert!(screen.shows("Built-in tools") && screen.shows("31 always on") && screen.shows("Manage servers"));
}

#[test]
fn under_box_switches_servers_on_and_off() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-tools");
  let letter = says(&screen, "switch-server-Playwright");
  let held = stage.holds(is_switch);
  screen.click("switch-server-Playwright");
  screen.click("switch-server-Playwright");
  screen.settle();
  assert!(
    is_checked(&mut screen, "switch-server-Playwright"),
    "it is on before the runner answers"
  );
  assert_eq!(switched(&stage), [("Playwright".to_owned(), true)]);
  assert_eq!(letter, "P Playwright");
  assert_eq!(
    says(&screen, "switch-server-Playwright"),
    "Playwright",
    "the ring stands in place of its letter"
  );
  held.go();
  screen.settle();
  assert_eq!(says(&screen, "switch-server-Playwright"), "Playwright");
  assert_eq!(says(&screen, "under-box-tools"), "54 tools on");
  screen.picture("under-box-connecting");

  stage.change(|world| world.connects("Playwright"));
  screen.settle();
  let tools = stage.world(|world| world.tools["Playwright"].len());
  assert_eq!(
    says(&screen, "switch-server-Playwright"),
    format!("P Playwright · {tools}")
  );
  assert_eq!(says(&screen, "under-box-tools"), format!("{} tools on", 54 + tools));

  for _ in 0..2 {
    let was = is_checked(&mut screen, "switch-server-GitHub");
    screen.click("switch-server-GitHub");
    screen.settle();
    assert_eq!(is_checked(&mut screen, "switch-server-GitHub"), !was);
  }
  assert_eq!(switched(&stage).len(), 3);
}

#[test]
fn under_box_shows_a_turned_switch_until_the_settings_say_it() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-tools");
  let news = stage.holds_news();
  screen.click("switch-server-GitHub");
  screen.settle();
  assert!(!is_checked(&mut screen, "switch-server-GitHub"));
  screen.wait(Duration::from_millis(500));
  assert!(
    !is_checked(&mut screen, "switch-server-GitHub"),
    "the answer came before the news"
  );
  news.go();
  screen.settle();
  assert!(!is_checked(&mut screen, "switch-server-GitHub"));
  assert_eq!(says(&screen, "switch-server-GitHub"), "G GitHub");
}

#[test]
fn under_box_turns_a_switch_back_that_the_runner_refuses() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  stage.refuses(is_switch, REFUSED);
  screen.click("under-box-tools");
  screen.click("switch-server-GitHub");
  screen.settle();
  assert!(is_checked(&mut screen, "switch-server-GitHub"));
  assert_eq!(says(&screen, "switch-server-GitHub"), "G GitHub · 18");
  assert_eq!(refused(&screen).as_deref(), Some(REFUSED));
  assert_eq!(says(&screen, "under-box-tools"), "54 tools on");
  stage.obeys();
  screen.key("Esc");
  screen.click("under-box-mode");
  screen.click("choose-mode-autopilot");
  screen.settle();
  assert_eq!(says(&screen, "under-box-mode"), "Autopilot");
  assert_eq!(refused(&screen).as_deref(), Some(REFUSED), "it was no mode");
  screen.click("under-box-tools");
  screen.click("switch-server-GitHub");
  screen.settle();
  assert!(!is_checked(&mut screen, "switch-server-GitHub"));
  assert_eq!(refused(&screen), None);
}

fn is_reconnect(ask: &Ask) -> bool {
  matches!(ask, Ask::Reconnect(_))
}

fn reconnected(stage: &Stage) -> usize {
  stage.asked(|ask| is_reconnect(ask).then_some(())).len()
}

#[test]
fn under_box_connects_a_server_anew_and_leaves_its_switch() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-tools");
  stage.change(|world| world.server("Postgres", failed()));
  screen.settle();
  let (line, figma) = ("switch-server-Postgres", "switch-server-Figma");
  assert_eq!(says(&screen, line), "P Postgres Reconnect");
  let ends = |screen: &mut Screen<'_>, id: &str| {
    let words = screen.bounds(&format!("{id}-detail"));
    words.x + words.width
  };
  assert_eq!(ends(&mut screen, line), ends(&mut screen, figma));
  screen.leave();
  screen.wait(REST);
  screen.hover(line);
  screen.wait(REST);
  assert!(screen.shows("The connection was refused."));
  screen.picture("under-box-reconnect");
  screen.leave();

  let held = stage.holds(is_reconnect);
  screen.click(line);
  screen.click(line);
  screen.settle();
  assert_eq!(reconnected(&stage), 1, "a double click is one press");
  assert_eq!(
    says(&screen, line),
    "Postgres",
    "the ring stands in place of its letter"
  );
  assert_eq!(switched(&stage), []);
  assert!(is_checked(&mut screen, line));
  held.go();
  screen.settle();
  let failed_again = ServerState::Failed {
    why: Told::said("It ended at once."),
    output: String::new(),
    again: true,
  };
  stage.change(|world| world.server("Postgres", failed_again));
  screen.settle();
  assert_eq!(says(&screen, line), "P Postgres Reconnect");

  screen.wait(DOUBLE);
  stage.refuses(is_reconnect, REFUSED);
  screen.key("Enter");
  screen.settle();
  assert_eq!(reconnected(&stage), 2);
  assert_eq!(refused(&screen).as_deref(), Some(REFUSED));
  assert_eq!(says(&screen, line), "P Postgres Reconnect");

  stage.obeys();
  press_the_switch(&mut screen, "Postgres");
  assert_eq!(switched(&stage), [("Postgres".to_owned(), false)]);
  assert_eq!(says(&screen, line), "P Postgres");
  assert_eq!(reconnected(&stage), 2);
}

#[test]
fn under_box_leaves_a_server_on_that_is_pressed_again_while_it_connects() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  stage.change(|world| world.server("Postgres", failed()));
  screen.settle();
  screen.click("under-box-tools");
  let line = "switch-server-Postgres";
  while screen.focus().as_deref() != Some(line) {
    screen.key("Down");
  }
  let held = stage.holds(is_reconnect);
  screen.key("Enter");
  screen.settle();
  let presses_again = |screen: &mut Screen<'_>, when: &str| {
    for with_enter in [true, false] {
      screen.wait(DOUBLE);
      match with_enter {
        true => screen.key("Enter"),
        false => screen.click(line),
      }
      screen.settle();
      assert_eq!(switched(&stage), [], "{when}, with Enter: {with_enter}");
      assert!(is_checked(screen, line));
      assert_eq!(says(screen, line), "Postgres");
    }
  };
  presses_again(&mut screen, "before the answer");
  held.go();
  screen.settle();
  presses_again(&mut screen, "after the answer");
  screen.wait(Duration::from_secs(2));
  presses_again(&mut screen, "while it takes long");
  screen.picture("under-box-reconnecting");
  assert_eq!(reconnected(&stage), 1);

  screen.key("Space");
  screen.settle();
  assert_eq!(switched(&stage), [("Postgres".to_owned(), false)]);
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.settle();
  assert_eq!(
    switched(&stage).len(),
    2,
    "a server that is off is turned by its whole line"
  );
  stage.change(|world| world.connects("Postgres"));
  screen.settle();
  screen.wait(DOUBLE);
  screen.click(line);
  screen.settle();
  assert_eq!(switched(&stage).len(), 3, "and so is one that works");
}

#[test]
fn under_box_signs_in_to_a_server() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let sign_ins = || {
    stage.asked(|ask| match ask {
      Ask::SignInToServer(_) => Some("sign in"),
      Ask::CancelSignInToServer(_) => Some("cancel"),
      _ => None,
    })
  };
  screen.click("under-box-tools");
  screen.click("switch-server-Figma");
  screen.click("switch-server-Figma");
  screen.settle();
  assert_eq!(sign_ins(), ["sign in"], "a double click is one press");
  assert_eq!(switched(&stage), [], "only the switch itself turns it");
  assert_eq!(says(&screen, "switch-server-Figma"), "Figma Cancel");

  let (x, y) = at_the_letter(&mut screen, "Figma");
  screen.hover_at(x, y);
  screen.wait(REST);
  assert!(screen.shows("Waiting for your browser"));
  screen.picture("under-box-signing-in");
  screen.leave();

  screen.click("switch-server-Figma");
  screen.settle();
  assert_eq!(sign_ins(), ["sign in", "cancel"]);
  assert_eq!(says(&screen, "switch-server-Figma"), "F Figma Sign in");

  screen.wait(DOUBLE);
  screen.click("switch-server-Figma");
  screen.settle();
  stage.sign_in_fails(&figma(), "Figma did not let you in: `access_denied`.");
  screen.settle();
  assert_eq!(says(&screen, "switch-server-Figma"), "F Figma Sign in");
  assert!(says(&screen, "servers-menu").contains("Figma did not let you in: access_denied."));
  screen.picture("under-box-sign-in-refused");

  screen.click("switch-server-Figma");
  screen.settle();
  assert!(!screen.shows("did not let you in"));
  stage.signs_in(&figma());
  screen.settle();
  assert_eq!(says(&screen, "switch-server-Figma"), "F Figma · 4");
  assert_eq!(says(&screen, "under-box-tools"), "58 tools on");
}

#[test]
fn under_box_turns_a_server_that_wants_a_sign_in() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-tools");
  press_the_switch(&mut screen, "Figma");
  assert_eq!(switched(&stage), [("Figma".to_owned(), false)]);
  assert_eq!(says(&screen, "switch-server-Figma"), "F Figma");
  assert!(!is_checked(&mut screen, "switch-server-Figma"));
  press_the_switch(&mut screen, "Figma");
  stage.change(|world| world.server("Figma", ServerState::NeedsSignIn));
  screen.settle();
  assert_eq!(says(&screen, "switch-server-Figma"), "F Figma Sign in");
}

#[test]
fn under_box_is_dimmed_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  screen.click("under-box-tools");
  assert!(screen.is_there("manage-servers"));
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  screen.until("the runner is gone", |screen| screen.desk.known.is_away());
  screen.settle();
  assert!(!screen.is_there("manage-servers"), "the menu is closed");
  for part in ["project", "account", "mode", "tools"] {
    screen.click(&format!("under-box-{part}"));
    screen.settle();
  }
  assert!(!screen.is_there("manage-servers") && !screen.is_there("choose-mode-read"));
  assert_eq!(row(&screen), ["ferry-times", "Work", "Workspace write", "54 tools on"]);
  screen.click("elsewhere");
  screen.key("Tab");
  let mut passed = Vec::new();
  for _ in 0..8 {
    passed.extend(screen.focus());
    screen.key("Tab");
  }
  assert!(!passed.iter().any(|id| id.starts_with("under-box")), "{passed:?}");
  screen.picture("under-box-without-a-runner");

  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("the runner is back", |screen| !screen.desk.known.is_away());
  screen.settle();
  assert!(!screen.is_there("manage-servers"));
  screen.click("under-box-tools");
  assert!(screen.is_there("manage-servers"));
}

#[test]
fn under_box_can_be_used_with_the_keys_alone() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, NEW);
  let to = |screen: &mut Screen<'_>, id: &str| {
    for _ in 0..12 {
      if screen.focus().as_deref() == Some(id) {
        return;
      }
      screen.key("Tab");
    }
    panic!("Tab does not come to {id}");
  };
  to(&mut screen, "under-box-project");
  screen.key("Enter");
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert_eq!(says(&screen, "under-box-project"), "photo-sorter");
  assert_eq!(screen.focus().as_deref(), Some(TEXT));

  to(&mut screen, "under-box-mode");
  screen.key("Space");
  screen.key("Down");
  screen.key("Space");
  screen.settle();
  assert_eq!(says(&screen, "under-box-mode"), "Autopilot");

  to(&mut screen, "under-box-tools");
  screen.key("Enter");
  assert_eq!(screen.focus().as_deref(), Some("switch-server-GitHub"));
  screen.key("Space");
  screen.settle();
  assert!(!is_checked(&mut screen, "switch-server-GitHub"));
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("manage-servers"));
  assert_eq!(screen.focus().as_deref(), Some("under-box-tools"));
}

#[test]
fn under_box_lets_one_write_at_once_after_a_choice() {
  let stage = Stage::drawn();
  for (is_new, button, line) in [
    (true, "under-box-project", format!("choose-project-{PHOTO_SORTER}")),
    (true, "under-box-project", format!("choose-project-{FERRY_TIMES}")),
    (true, "under-box-mode", "choose-mode-autopilot".to_owned()),
    (false, "under-box-mode", "choose-mode-read".to_owned()),
    (false, "under-box-mode", "choose-mode-write".to_owned()),
    (false, "under-box-account", format!("account-{CODEX}")),
  ] {
    let mut screen = if is_new { page(&stage, NEW) } else { begun(&stage) };
    screen.click("elsewhere");
    screen.click(button);
    screen.click(&line);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(TEXT), "{line}");

    screen.click(button);
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there(&line));
    assert_eq!(screen.focus().as_deref(), Some(button));
  }
}

#[test]
fn under_box_lets_one_write_once_its_servers_are_closed() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let opens = |screen: &mut Screen<'_>| {
    screen.click("elsewhere");
    screen.click("under-box-tools");
  };
  let closes = |screen: &mut Screen<'_>| {
    screen.click("elsewhere");
    screen.settle();
    assert!(!screen.is_there("manage-servers"));
    screen.focus()
  };
  opens(&mut screen);
  screen.click("switch-server-GitHub");
  screen.settle();
  assert!(screen.is_there("manage-servers"), "one can turn more than one");
  assert_eq!(closes(&mut screen).as_deref(), Some(TEXT));
  opens(&mut screen);
  assert_eq!(closes(&mut screen).as_deref(), Some("elsewhere"), "nothing was turned");
  opens(&mut screen);
  screen.click("switch-server-GitHub");
  screen.key("Esc");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("under-box-tools"));
}

#[test]
fn under_box_leaves_the_focus_with_a_question() {
  let stage = Stage::drawn();
  stage.chat(CSV, |chat| {
    let choice = Choice {
      question: "What should the log file be called?".to_owned(),
      options: Vec::new(),
      several: false,
    };
    chat.said("Go on.");
    chat.begins(&codex());
    chat.asks(who("Codex"), Question::Choices(vec![choice]));
  });
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  let chooses = |screen: &mut Screen<'_>, button: &str, line: &str| {
    screen.click(button);
    screen.click(line);
    screen.settle();
    screen.focus()
  };
  screen.click("question-words");
  let words = screen.focus();
  assert_ne!(words.as_deref(), Some(TEXT));
  assert_eq!(chooses(&mut screen, "under-box-mode", "choose-mode-read"), words);
  let used = With {
    account: DEEPSEEK.to_owned(),
    model: Some("deepseek-flash".to_owned()),
    effort: None,
  };
  screen.desk.known.remembered().used.set([used].into());
  let line = format!("used-{DEEPSEEK}-deepseek-flash");
  assert_eq!(chooses(&mut screen, "agent", &line), words);
}

#[test]
fn under_box_opens_its_menus_on_the_line_that_is_ticked() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, NEW);
  screen.click("under-box-mode");
  assert_eq!(screen.focus().as_deref(), Some("choose-mode-write"));
  screen.key("Up");
  screen.key("Enter");
  screen.settle();
  assert_eq!(says(&screen, "under-box-mode"), "Workspace read");
  screen.click("under-box-project");
  screen.click(&format!("choose-project-{NOTES_SITE}"));
  screen.settle();
  screen.click("under-box-project");
  assert_eq!(screen.focus(), Some(format!("choose-project-{NOTES_SITE}")));
}

#[test]
fn under_box_brings_the_ticked_line_into_view() {
  let stage = Stage::drawn();
  many(&stage, "harbour-office");
  let mut screen = page(&stage, NEW);
  let last = stage.world(|world| world.settings.projects.last().unwrap().folder.clone());
  let now = screen.desk.places.now().get_untracked();
  screen.desk.places.becomes(&now, &project(&last));
  screen.settle();
  screen.click("under-box-project");
  screen.settle();
  let line = format!("choose-project-{last}");
  assert_eq!(screen.focus().as_ref(), Some(&line));
  let (line, menu) = (screen.bounds(&line), screen.bounds("project-menu"));
  assert!(
    menu.y <= line.y && line.y + line.height <= menu.y + menu.height,
    "{line:?} in {menu:?}"
  );
}

fn many(stage: &Stage, long: &str) {
  stage.change(|world| {
    let own = (0..100).map(|number| Project {
      folder: format!(r"E:\{long}\{number}-{long}"),
      ..Project::default()
    });
    world.settings.projects.extend(own);
    let first = world.settings.servers[1].clone();
    for number in 0..100 {
      let name = format!("{number}-{long}");
      world.settings.servers.push(Server {
        name: name.clone(),
        ..first.clone()
      });
      let state = match number % 4 {
        0 => ServerState::Connecting,
        1 => failed(),
        2 => ServerState::NeedsSignIn,
        _ => ServerState::Ready {
          tools: Vec::new(),
          left_out: Vec::new(),
        },
      };
      world.servers.push(ServerStatus {
        name,
        state,
        signed_in: false,
      });
    }
  });
}

#[test]
fn under_box_has_room_for_long_names_and_many_of_them() {
  for long in ["harbour-office-".repeat(14), "مواعيد-العبارات-".repeat(12)] {
    let stage = Stage::drawn();
    many(&stage, &long);
    let folder = format!(r"E:\{long}\0-{long}");
    for size in [NEW, NARROW] {
      let mut screen = page(&stage, size);
      screen.desk.places.go(project(&folder));
      screen.settle();
      for (button, menu, last) in [
        ("under-box-project", "project-menu", "choose-new-project"),
        ("under-box-tools", "servers-menu", "manage-servers"),
      ] {
        screen.click(button);
        screen.settle();
        assert!(screen.in_view(last), "{last} at {size:?}");
        for id in [menu, "under-box"] {
          let out = screen.sticks_out_of(id);
          assert!(out.is_empty(), "{id} at {size:?}: {out:#?}");
        }
        let menu = screen.bounds(menu);
        assert!(menu.width <= 320.0, "{menu:?}");
        assert!(
          menu.x >= 0.0 && menu.x + menu.width <= size.0 as f32,
          "{menu:?} at {size:?}"
        );
        assert!(
          menu.y >= 0.0 && menu.y + menu.height <= size.1 as f32,
          "{menu:?} at {size:?}"
        );
        screen.picture(&format!("under-box-many-{button}-{}", size.0));
        screen.key("Esc");
        screen.settle();
      }
    }
  }
}

#[test]
fn under_box_writes_out_what_a_name_hides() {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.settings.projects[0].folder = "E:\\co\u{200b}de\\ferry\u{202e}semit".to_owned();
    world.settings.servers[0].name = "Git\u{202e}buH".to_owned();
    world.servers[0].name = "Git\u{202e}buH".to_owned();
  });
  let mut screen = page(&stage, NEW);
  screen.click("under-box-project");
  assert!(says(&screen, "project-menu").contains(r"ferry\u{202E}semit · E:\co\u{200B}de"));
  assert!(!screen.texts().contains(['\u{202e}', '\u{200b}']));
  screen.click("under-box-tools");
  screen.settle();
  assert!(says(&screen, "servers-menu").contains(r"Git\u{202E}buH · 18"));
  assert!(!screen.texts().contains(['\u{202e}', '\u{200b}']));
}

#[test]
fn under_box_renders_only_with_what_it_shows() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let own = [
    "UnderBox",
    "OfChat",
    "ProjectMenu",
    "ModeMenu",
    "ServersMenu",
    "AccountMenu",
  ];
  let count = |renders: std::collections::BTreeMap<&'static str, usize>| {
    own.map(|name| renders.get(name).copied().unwrap_or_default())
  };
  let renders = screen.renders(|screen| {
    screen.stage.chat(CSV, |chat| {
      chat.said("Go on.");
      chat.begins(&crate::support::scene::codex());
      _ = chat.step(Step::Context(95_000));
      chat.text("Meanwhile.");
    });
    screen.settle();
  });
  assert_eq!(count(renders), [0; 6], "an agent works");
  let renders = screen.renders(|screen| {
    screen
      .stage
      .change(|world| world.server("Figma", ServerState::Connecting));
    screen.settle();
  });
  assert_eq!(count(renders), [0; 6], "a server without tools");
  let renders = screen.renders(|screen| {
    screen.stage.change(|world| world.connects("Figma"));
    screen.settle();
  });
  assert_eq!(count(renders), [0, 1, 0, 0, 0, 0], "it has tools");
  let renders = screen.renders(|screen| screen.click("under-box-tools"));
  assert_eq!(count(renders), [0, 0, 0, 0, 1, 0], "its menu opens");
}

fn switches_for_all(stage: &Stage, server: &str, on: bool) {
  let server = server.to_owned();
  let switched = stage.change(|world| world.set(Change::SwitchServer { server, on }));
  assert_eq!(switched, Ok(None));
}

fn presses(screen: &mut Screen<'_>, server: &str) {
  screen.click("under-box-tools");
  press_the_switch(screen, server);
  screen.key("Esc");
  screen.settle();
}

#[test]
fn under_box_switches_a_server_for_the_chat_that_is_shown_alone() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  presses(&mut screen, "GitHub");
  let asked = stage.asked(|ask| match ask {
    Ask::SwitchServer { chat, server, on } => Some((*chat, server.clone(), *on)),
    Ask::Change(change) => panic!("{change:?} is for all chats"),
    _ => None,
  });
  assert_eq!(asked, [(CSV, "GitHub".to_owned(), false)]);
  assert_eq!(says(&screen, "under-box-tools"), "36 tools on");

  screen.open(PARSER);
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), "54 tools on");
  presses(&mut screen, "Postgres");
  assert_eq!(says(&screen, "under-box-tools"), "48 tools on");
  screen.open(CSV);
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), "36 tools on");

  stage.chat(CSV, |chat| _ = chat.listed.servers.insert("Postgres".to_owned(), false));
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), "30 tools on");

  for server in ["GitHub", "Postgres"] {
    switches_for_all(&stage, server, true);
  }
  screen.settle();
  for chat in [CSV, PARSER] {
    screen.open(chat);
    screen.settle();
    assert_eq!(says(&screen, "under-box-tools"), "54 tools on");
  }
}

#[test]
fn under_box_switches_servers_of_a_chat_before_it_begins() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, NEW);
  let connected = || {
    stage.asked(|ask| match ask {
      Ask::ServersOfNewChat(servers) => Some(servers.join(" ")),
      _ => None,
    })
  };
  presses(&mut screen, "GitHub");
  assert_eq!(connected(), [""; 0], "one that is off needs no connection");
  presses(&mut screen, "Playwright");
  assert_eq!(connected(), ["Playwright"]);
  assert_eq!(switched(&stage), []);
  stage.change(|world| world.connects("Playwright"));
  screen.settle();
  let tools = stage.world(|world| world.tools["Playwright"].len());
  let own = format!("{} tools on", 36 + tools);
  assert_eq!(says(&screen, "under-box-tools"), own);

  screen.open(CSV);
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), "54 tools on");
  assert_eq!(connected(), ["Playwright", ""], "nobody has it on that is shown");
  screen.desk.places.go(project(FERRY_TIMES));
  screen.settle();
  assert_eq!(connected().last().unwrap(), "Playwright");
  stage.change(|world| world.connects("Playwright"));
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), own);

  let chat = screen.desk.known.shown().get_untracked();
  chat.draft.text.set("Look at it in the browser.".to_owned());
  chat.send();
  screen.until("the chat has begun", |_| chat.number.get_untracked().is_some());
  let begun = stage.asked(|ask| match ask {
    Ask::Begin { servers, .. } => Some(servers.clone()),
    _ => None,
  });
  let servers = [("GitHub", false), ("Playwright", true)].map(|(name, on)| (name.to_owned(), on));
  assert_eq!(begun, [servers.into()]);
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), own);
  assert_eq!(connected().last().unwrap(), "");

  screen.desk.places.go(project(FERRY_TIMES));
  screen.settle();
  assert_eq!(
    says(&screen, "under-box-tools"),
    "54 tools on",
    "the next one begins without them"
  );
}

#[test]
fn under_box_of_a_chat_before_it_begins_follows_a_switch_for_all() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, NEW);
  presses(&mut screen, "GitHub");
  presses(&mut screen, "Postgres");
  assert_eq!(says(&screen, "under-box-tools"), "30 tools on");
  for on in [false, true] {
    switches_for_all(&stage, "GitHub", on);
    screen.settle();
  }
  stage.change(|world| world.connects("GitHub"));
  screen.settle();
  assert_eq!(says(&screen, "under-box-tools"), "48 tools on");
}

fn renames(stage: &Stage, server: &str, name: &str, on: bool) {
  let old = stage.world(|world| world.settings.server(server).unwrap().clone());
  let form = ServerForm {
    server: Server {
      name: name.to_owned(),
      on,
      ..old
    },
    typed: Default::default(),
  };
  let server = server.to_owned();
  let changed = stage.change(|world| world.set(Change::ChangeServer { server, form }));
  assert_eq!(changed, Ok(None));
}

fn begins_with(stage: &Stage, screen: &mut Screen<'_>) -> Vec<Vec<(String, bool)>> {
  let chat = screen.desk.known.shown().get_untracked();
  chat.send();
  screen.until("the chat has begun", |_| chat.number.get_untracked().is_some());
  stage.asked(|ask| match ask {
    Ask::Begin { servers, .. } => Some(servers.clone().into_iter().collect()),
    _ => None,
  })
}

#[test]
fn under_box_has_the_switches_of_a_draft_again_after_a_restart() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, NEW);
  presses(&mut screen, "GitHub");
  presses(&mut screen, "Postgres");
  presses(&mut screen, "Playwright");
  let draft = screen.desk.known.shown().get_untracked();
  draft.draft.text.set("For later".to_owned());
  screen.settle();
  stage.block_on(screen.desk.known.leave());
  drop((draft, screen));
  // Another window leaves both as they were.
  for on in [false, true] {
    switches_for_all(&stage, "Postgres", on);
    switches_for_all(&stage, "Playwright", on);
  }
  switches_for_all(&stage, "Playwright", false);
  renames(&stage, "GitHub", "Code", true);

  let mut screen = page(&stage, NEW);
  screen.until("the draft is there again", |screen| {
    let draft = screen.desk.known.shown().get_untracked();
    draft.draft.text.get_untracked() == "For later"
  });
  assert_eq!(begins_with(&stage, &mut screen), [[("Code".to_owned(), false)]]);
}

#[test]
fn under_box_keeps_the_switch_of_a_draft_when_its_server_gets_another_name() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, NEW);
  presses(&mut screen, "GitHub");
  presses(&mut screen, "Postgres");
  renames(&stage, "GitHub", "Code", true);
  screen.settle();
  renames(&stage, "Postgres", "Tables", false);
  screen.settle();
  switches_for_all(&stage, "Tables", true);
  screen.settle();
  let draft = screen.desk.known.shown().get_untracked();
  draft.draft.text.set("Look.".to_owned());
  assert_eq!(begins_with(&stage, &mut screen), [[("Code".to_owned(), false)]]);
}
