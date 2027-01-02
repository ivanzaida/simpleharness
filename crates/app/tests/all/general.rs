use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Stack};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness::desk::Desk;
use simpleharness::frame::Frame;
use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::settings::{Account, AgentKind, Change, Notify, Project, Theme};
use simpleharness_link::told;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::keys::{BACK, FORWARD, IS_A_MAC};
use simpleharness_ui::presses::DOUBLE;

use crate::agents::{fails, not_installed, signed_out, stands};
use crate::support::scene::{
  CLAUDE, CODEX, CSV, DEEPSEEK, FERRY_TIMES, NORTHWIND, OLLAMA, OPENROUTER, PERSONAL, PHOTO_SORTER,
};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, Stage};
use crate::support::world::World;

const DATA: &str = r"E:\code\ferry-data";
const BY_HAND: &str = r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand";
const REFUSED: &str = "The settings can’t be saved, because the disk is full.";

fn page(stage: &Stage, page: Page) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(page));
  screen.settle();
  screen
}

fn of(project: &str) -> Page {
  Page::Project(project.to_owned())
}

fn now(screen: &Screen) -> Place {
  screen.desk.places.now().get_untracked()
}

fn asked(stage: &Stage) -> Vec<String> {
  stage.asked(|ask| match ask {
    Ask::Change(change) => Some(format!("{change:?}")),
    _ => None,
  })
}

/// Without its symbols, which are letters of a font.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |letter: &char| ('\u{e000}'..='\u{f8ff}').contains(letter);
  let text: String = screen.text(id).chars().filter(|letter| !is_symbol(letter)).collect();
  text.trim().to_owned()
}

fn all_work(world: &mut World) {
  world.standings.retain(|_, standing| standing.is_ok());
  world.models.retain(|_, models| models.is_ok());
}

fn picks(screen: &mut Screen, menu: &str, line: &str) {
  screen.click(menu);
  screen.settle();
  screen.click(line);
  screen.settle();
}

fn is_marked(screen: &mut Screen, id: &str) -> bool {
  ["a11y_selected", "a11y_checked"]
    .iter()
    .any(|name| screen.said(id, name).as_deref() == Some("true"))
}

fn goes(stage: &Stage, screen: &mut Screen) {
  stage.reach(Reach::Fails(
    "The file `simpleharness-runner.exe` is missing.".to_owned(),
  ));
  stage.crash();
  screen.until("the runner has gone", |screen| screen.desk.known.is_away());
  screen.settle();
}

#[test]
fn general_and_project_offer_the_last_account_above_the_accounts() {
  let stage = Stage::drawn();
  let last = |id: &str| simpleharness_link::messages::With {
    account: id.into(),
    model: None,
    effort: None,
  };
  stage.change(|world| {
    world.settings.general.last = Some(last(CODEX));
    world.settings.projects[0].last = Some(last(CLAUDE));
  });
  for (settings, who) in [(Page::General, "Codex, Work"), (of(FERRY_TIMES), "Claude Code, Work")] {
    let general = settings == Page::General;
    let mut screen = page(&stage, settings);
    screen.click("start-with");
    screen.settle();
    let title = "The last one you worked with";
    assert_eq!(says(&screen, "start-with-last"), format!("{title} {who}"));
    if !general {
      assert_eq!(says(&screen, "start-with-general"), "Same as General Codex, Work");
    }
    screen.key("Home");
    if !general {
      screen.key("Down");
    }
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("start-with-last"));
    screen.key("Enter");
    screen.until("last is saved", |_| {
      stage.world(|world| {
        if general {
          world.settings.general.start_with_last
        } else {
          world.settings.projects[0].start_with_last
        }
      })
    });
    screen.settle();
    assert_eq!(says(&screen, "start-with"), title);
    assert!(screen.shows(&format!("Now {who}")));
    screen.click("start-with");
    screen.settle();
    assert!(is_marked(&mut screen, "start-with-last"));
  }
}

#[test]
fn general_menu_shows_the_whole_account_of_the_last_one() {
  const LONG: &str = "Northwind client of the harbour office in the old town";
  let stage = Stage::drawn();
  let sent_with = |id: &str| {
    stage.change(|world| {
      let last = Some(simpleharness_link::messages::With {
        account: id.into(),
        model: None,
        effort: None,
      });
      world.settings.general.last = last.clone();
      world.settings.general.start_with = Some(id.into());
      world.settings.projects[0].last = last;
      let mut accounts = world.settings.accounts.iter_mut();
      accounts.find(|own| own.id == NORTHWIND).unwrap().name = LONG.into();
    });
  };
  for (id, name) in [(PERSONAL, "Personal"), (CLAUDE, "Work"), (NORTHWIND, LONG)] {
    for (settings, lines) in [
      (Page::General, &["start-with-last"][..]),
      (of(FERRY_TIMES), &["start-with-general", "start-with-last"]),
    ] {
      for size in [SIZE, (640, 800)] {
        sent_with(id);
        let mut screen = page(&stage, settings.clone());
        screen.resize(size.0, size.1);
        screen.settle();
        let agent = stage.world(|world| world.settings.account(id).unwrap().agent.name().to_owned());
        for line in lines {
          screen.click("start-with");
          screen.settle();
          for is_chosen in [false, true] {
            assert_eq!(screen.sticks_out_of("start-with-menu"), [""; 0], "{name} at {size:?}");
            let heard = screen.said(line, "a11y_description");
            assert_eq!(heard, Some(format!("{agent}, {name}")));
            // Two lines and more: the name of the account stands below, where it wraps and is never cut.
            assert!(screen.bounds(line).height > 40.0, "{line} for {name} at {size:?}");
            if is_chosen {
              assert!(is_marked(&mut screen, line));
            }
            let what = if is_chosen { "chosen" } else { "offered" };
            if id == PERSONAL {
              screen.picture(&format!("{line}-of-{}-{}-{what}", lines.len(), size.0));
            }
            if !is_chosen {
              screen.wait(DOUBLE);
              screen.click(line);
              screen.settle();
              screen.wait(DOUBLE);
              screen.click("start-with");
              screen.settle();
            }
          }
          screen.key("Esc");
          screen.settle();
          screen.wait(DOUBLE);
        }
      }
    }
  }
}

#[test]
fn general_sidebar_leads_to_each_page_and_back_to_the_chat() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  let photos = format!("settings-{PHOTO_SORTER}");
  let pages = [
    ("settings-agents", Page::Agents),
    ("settings-usage", Page::Usage),
    ("settings-servers", Page::Servers),
    ("settings-worktrees", Page::Worktrees),
    (&*photos, of(PHOTO_SORTER)),
    ("settings-general", Page::General),
  ];
  for (id, page) in pages {
    screen.click(id);
    screen.settle();
    assert_eq!(now(&screen), Place::Settings(page));
    let marked = screen.ids("settings-").into_iter();
    let marked: Vec<String> = marked.filter(|id| is_marked(&mut screen, id)).collect();
    assert_eq!(marked, [id]);
  }

  screen.desk.places.back();
  screen.settle();
  assert_eq!(screen.label("remove-from-list"), "Remove photo-sorter");
  assert!(is_marked(&mut screen, &photos));
  screen.desk.places.forward();
  screen.settle();
  assert!(screen.is_there("mode-read"));

  screen.click("settings-back");
  screen.settle();
  assert_eq!(now(&screen), Place::Chat(CSV));
  screen.desk.places.back();
  assert_eq!(now(&screen), Place::Settings(Page::General));
}

#[test]
fn general_double_click_on_the_way_back_begins_no_chat() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  let back = screen.bounds("settings-back");
  let (x, y) = back.center();
  screen.click("settings-back");
  screen.wait(DOUBLE / 2);
  let new_chat = screen.bounds("sidebar-new-chat");
  assert_eq!((new_chat.x, new_chat.y), (back.x, back.y));
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert_eq!(now(&screen), Place::Chat(CSV));

  screen.wait(DOUBLE);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert!(matches!(now(&screen), Place::NewChat { .. }));
}

#[test]
fn general_goes_back_to_a_new_chat_that_is_half_written() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let new = Place::NewChat {
    project: Some(PHOTO_SORTER.to_owned()),
  };
  screen.desk.places.go(new.clone());
  screen.settle();
  let shown = screen.desk.known.shown().get_untracked();
  shown.draft.text.set("Read the dates of".to_owned());
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  screen.click("settings-back");
  screen.settle();
  assert_eq!(now(&screen), new);
  let shown = screen.desk.known.shown().get_untracked();
  assert_eq!(shown.draft.text.get_untracked(), "Read the dates of");
}

#[test]
fn general_goes_back_to_what_is_left_of_the_project() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.desk.places.go(Place::Settings(Page::General));
  stage.change(|world| world.settings.projects.retain(|project| project.folder != FERRY_TIMES));
  screen.settle();
  assert!(!screen.is_there(&format!("settings-{FERRY_TIMES}")));
  screen.click("settings-back");
  let first = Place::NewChat {
    project: Some(PHOTO_SORTER.to_owned()),
  };
  assert_eq!(now(&screen), first);

  screen.desk.places.go(Place::Settings(Page::General));
  stage.change(|world| world.settings.projects.clear());
  screen.settle();
  screen.click("settings-back");
  assert_eq!(now(&screen), Place::NewChat { project: None });
}

#[test]
fn general_changes_count_at_once() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  assert_eq!(says(&screen, "start-with"), "Claude Code, Work");

  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  screen.click("start-with");
  screen.settle();
  assert!(is_marked(&mut screen, &format!("start-with-{CLAUDE}")));
  screen.click(&format!("start-with-{CODEX}"));
  screen.click("mode-read");
  picks(&mut screen, "theme", "theme-light");
  assert_eq!(says(&screen, "start-with"), "Codex, Work");
  assert!(is_marked(&mut screen, "mode-read") && !is_marked(&mut screen, "mode-write"));
  assert_eq!(says(&screen, "theme"), "Light");
  assert!(!screen.is_light(), "the runner does not know it yet");

  screen.click("mode-autopilot");
  picks(&mut screen, "theme", "theme-dark");
  held.go();
  screen.until("the runner has all of it", |screen| screen.is_light());
  screen.settle();
  let general = stage.world(|world| world.settings.general.clone());
  assert_eq!(general.start_with.as_deref(), Some(CODEX));
  assert_eq!(general.theme, Theme::Light, "a line that is off chooses nothing");
  assert_eq!(says(&screen, "start-with"), "Codex, Work");

  screen.until("the runner has the last press", |_| {
    stage.world(|world| world.settings.general.mode) == Mode::Autopilot
  });
  screen.settle();
  assert!(is_marked(&mut screen, "mode-autopilot"));
  stage.forget_asked();
  screen.key("Esc");
  screen.click("mode-autopilot");
  screen.settle();
  assert!(asked(&stage).is_empty(), "it is so already");
}

#[test]
fn general_mode_that_was_pressed_last_counts() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  let mode = || stage.world(|world| world.settings.general.mode);
  let modes = |modes: &[Mode]| -> Vec<String> { modes.iter().map(|mode| format!("Mode({mode:?})")).collect() };

  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  for id in ["mode-autopilot", "mode-read", "mode-write", "mode-write"] {
    screen.click(id);
    screen.settle();
    assert!(is_marked(&mut screen, id));
  }
  assert_eq!(asked(&stage), modes(&[Mode::Autopilot]));
  held.go();
  screen.until("the last one was asked for", |_| asked(&stage).len() == 2);
  screen.settle();
  assert_eq!(asked(&stage), modes(&[Mode::Autopilot, Mode::Write]));
  assert_eq!(mode(), Mode::Write);
  assert!(is_marked(&mut screen, "mode-write"));

  let silent = stage.holds_news();
  screen.click("mode-autopilot");
  screen.until("the runner has it", |_| mode() == Mode::Autopilot);
  screen.click("mode-write");
  screen.settle();
  assert!(is_marked(&mut screen, "mode-write"));
  silent.go();
  screen.until("the runner has the last one", |_| mode() == Mode::Write);
  screen.settle();
  assert!(is_marked(&mut screen, "mode-write"));
}

#[test]
fn general_refusal_goes_with_the_press_that_came_after_it() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  stage.refuses(|ask| matches!(ask, Ask::Change(Change::Mode(Mode::Autopilot))), REFUSED);
  for (first, last, is_refused) in [
    ("mode-autopilot", "mode-read", false),
    ("mode-write", "mode-autopilot", true),
  ] {
    stage.forget_asked();
    let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
    screen.click(first);
    screen.click(last);
    held.go();
    screen.until("the last one was asked for", |_| asked(&stage).len() == 2);
    screen.settle();
    assert_eq!(screen.shows(REFUSED), is_refused, "{last}");
    assert_eq!(is_marked(&mut screen, last), !is_refused, "{last}");
    assert!(!is_refused || is_marked(&mut screen, first), "{first}");
  }
}

#[test]
fn general_shows_what_was_chosen_until_the_settings_have_it() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  let silent = stage.holds_news();
  screen.click("mode-autopilot");
  screen.until("the runner has it", |_| {
    stage.world(|world| world.settings.general.mode) == Mode::Autopilot
  });
  assert!(is_marked(&mut screen, "mode-autopilot"));
  silent.go();
  screen.until("the window has it", |screen| {
    let settings = screen.desk.known.settings().get_untracked();
    settings.general.mode == Mode::Autopilot
  });
  screen.settle();
  assert!(is_marked(&mut screen, "mode-autopilot"));

  stage.change(|world| world.settings.general.mode = Mode::Write);
  screen.settle();
  assert!(is_marked(&mut screen, "mode-write"));
}

#[test]
fn general_choice_is_still_there_when_the_page_is_opened_again() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  let goes = |screen: &mut Screen, page: Page| {
    screen.desk.places.go(Place::Settings(page));
    screen.settle();
  };
  let mode = || stage.world(|world| world.settings.general.mode);
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  screen.click("mode-autopilot");
  goes(&mut screen, Page::Agents);
  goes(&mut screen, Page::General);
  assert_eq!(mode(), Mode::Write);
  assert!(is_marked(&mut screen, "mode-autopilot"));
  screen.click("mode-read");
  screen.settle();
  assert!(is_marked(&mut screen, "mode-read"));
  held.go();
  screen.until("the runner has the last one", |_| mode() == Mode::Read);
  screen.settle();
  assert!(is_marked(&mut screen, "mode-read"));

  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), REFUSED);
  screen.click("mode-autopilot");
  goes(&mut screen, Page::Agents);
  held.go();
  screen.settle();
  goes(&mut screen, Page::General);
  assert!(screen.shows(REFUSED), "nobody has read it yet");
  assert!(is_marked(&mut screen, "mode-read"));
  goes(&mut screen, Page::Agents);
  goes(&mut screen, Page::General);
  assert!(!screen.shows(REFUSED));
}

#[test]
fn general_says_when_windows_tells_something() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  let texts = screen.texts();
  let places = [
    "Mode for new chats",
    "Notifications",
    "Notify me",
    "Not about the chat",
    "Web search",
    "Look",
  ];
  let places = places.map(|text| texts.find(text).unwrap_or_else(|| panic!("no {text}: {texts}")));
  assert!(places.is_sorted(), "{texts}");
  assert_eq!(says(&screen, "notify"), "When an agent is done or needs me");
  for (line, says_now, notify) in [
    ("notify-only-needs", "Only when an agent needs me", Notify::OnlyNeeds),
    ("notify-never", "Never", Notify::Never),
    (
      "notify-done-or-needs",
      "When an agent is done or needs me",
      Notify::DoneOrNeeds,
    ),
  ] {
    picks(&mut screen, "notify", line);
    assert_eq!(says(&screen, "notify"), says_now);
    assert_eq!(stage.world(|world| world.settings.general.notify), notify);
    screen.click("notify");
    screen.settle();
    assert!(is_marked(&mut screen, line));
    screen.key("Esc");
    screen.settle();
  }
}

#[test]
fn general_lets_agents_use_programs_only_when_switched_on() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  let is_on = |screen: &mut Screen<'_>| screen.said("programs", "a11y_checked").as_deref() == Some("true");
  let sent = |stage: &Stage| {
    stage.asked(|ask| match ask {
      Ask::Change(Change::Programs(on)) => Some(*on),
      _ => None,
    })
  };
  assert!(!is_on(&mut screen));
  assert!(screen.shows("Let agents use programs"));
  let (title, note) = match IS_A_MAC {
    true => (
      "Programs on this Mac",
      " Before the first one macOS wants your yes too.",
    ),
    false => ("Programs on this PC", ""),
  };
  assert!(screen.shows(title));
  let asks = "They ask before each program, once for each chat. In Autopilot they don’t ask.";
  assert!(screen.shows(&format!("{asks}{note}")));

  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  screen.click("programs");
  screen.settle();
  assert!(is_on(&mut screen), "it counts before the runner has answered");
  assert_eq!(sent(&stage), [true]);
  held.go();
  screen.until("the runner has it on", |_| {
    stage.world(|world| world.settings.general.programs)
  });
  screen.settle();
  assert!(is_on(&mut screen));

  stage.forget_asked();
  screen.click("programs");
  screen.until("the runner has it off", |_| {
    !stage.world(|world| world.settings.general.programs)
  });
  screen.settle();
  assert!(!is_on(&mut screen));
  assert_eq!(sent(&stage), [false]);

  stage.refuses(|ask| matches!(ask, Ask::Change(Change::Programs(_))), REFUSED);
  screen.click("programs");
  screen.awaits(REFUSED);
  assert!(!is_on(&mut screen));
}

#[test]
fn general_takes_back_what_is_refused_and_says_why() {
  let stage = Stage::drawn();
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), REFUSED);
  let of_project = [
    ("start-with", "start-with-codex-work", "Same as General"),
    ("mode", "mode-read", "Same as General"),
  ];
  let of_general = [
    ("start-with", "start-with-codex-work", "Claude Code, Work"),
    ("notify", "notify-never", "When an agent is done or needs me"),
    ("theme", "theme-light", "Dark"),
  ];
  for (settings, menus) in [(Page::General, &of_general[..]), (of(FERRY_TIMES), &of_project[..])] {
    for &(menu, line, before) in menus {
      let mut screen = page(&stage, settings.clone());
      picks(&mut screen, menu, line);
      assert!(screen.shows(REFUSED), "{menu}: {}", screen.texts());
      assert_eq!(says(&screen, menu), before);
    }
  }
  let mut screen = page(&stage, Page::General);
  screen.click("mode-autopilot");
  screen.settle();
  assert!(screen.shows(REFUSED));
  assert!(is_marked(&mut screen, "mode-write"));
  let (why, note) = ("the disk is full", "The workspace is the project folder");
  let texts = screen.texts();
  assert!(texts.find(why) < texts.find(note), "{texts}");

  screen.click("mode-write");
  screen.settle();
  assert!(!screen.shows(REFUSED), "what it is already cannot be refused");
  screen.click("mode-autopilot");
  screen.settle();
  stage.obeys();
  screen.click("mode-autopilot");
  screen.settle();
  assert!(!screen.shows(REFUSED));
  assert!(is_marked(&mut screen, "mode-autopilot"));
}

#[test]
fn general_project_says_what_same_as_general_is_now() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  assert!(screen.shows("Now Claude Code, Work") && screen.shows("Now Workspace write"));
  stage.change(|world| {
    world.settings.general.start_with = Some(CODEX.to_owned());
    world.settings.general.mode = Mode::Read;
  });
  screen.settle();
  assert!(screen.shows("Now Codex, Work") && screen.shows("Now Workspace read"));
  screen.click("start-with");
  screen.settle();
  assert_eq!(says(&screen, "start-with-general"), "Same as General Codex, Work");
  assert!(is_marked(&mut screen, "start-with-general"));

  screen.click(&format!("start-with-{CLAUDE}"));
  screen.settle();
  assert_eq!(says(&screen, "start-with"), "Claude Code, Work");
  picks(&mut screen, "mode", "mode-autopilot");
  assert_eq!(says(&screen, "mode"), "Autopilot");
  assert!(!screen.shows("Now "));
  let project = stage
    .world(|world| world.settings.project(FERRY_TIMES).cloned())
    .unwrap();
  assert_eq!(project.start_with.as_deref(), Some(CLAUDE));
  assert_eq!(project.mode, Some(Mode::Autopilot));

  screen.click("mode");
  screen.settle();
  assert_eq!(says(&screen, "mode-general"), "Same as General Workspace read");
  screen.click("mode-general");
  picks(&mut screen, "start-with", "start-with-general");
  assert_eq!(says(&screen, "start-with"), "Same as General");
  assert!(screen.shows("Now Codex, Work") && screen.shows("Now Workspace read"));
  let project = stage
    .world(|world| world.settings.project(FERRY_TIMES).cloned())
    .unwrap();
  assert_eq!((project.start_with, project.mode), (None, None));
}

#[test]
fn general_menu_has_every_account_of_every_agent() {
  let stage = Stage::drawn();
  stage.change(all_work);
  for settings in [Page::General, of(PHOTO_SORTER)] {
    let mut screen = page(&stage, settings.clone());
    screen.click("start-with");
    screen.settle();
    for account in stage.world(|world| world.settings.accounts.clone()) {
      let line = says(&screen, &format!("start-with-{}", account.id));
      assert_eq!(line, format!("{} {}", account.agent.name(), account.name));
    }
    assert_eq!(screen.is_there("start-with-general"), settings != Page::General);
  }
}

#[test]
fn general_leads_to_the_agents_without_an_account() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.accounts.clear());
  for settings in [Page::General, of(FERRY_TIMES)] {
    let mut screen = page(&stage, settings);
    assert!(screen.shows("No account yet"));
    screen.click("add-account");
    assert_eq!(now(&screen), Place::Settings(Page::Agents));
  }
}

#[test]
fn general_trusted_folder_goes_at_once() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  let cross = format!("remove-folder-{DATA}");
  assert_eq!(screen.label(&cross), format!("Remove {DATA}"));
  screen.click(&cross);
  screen.settle();
  assert!(!screen.shows(DATA) && screen.shows(BY_HAND));
  assert_eq!(screen.focus(), Some(format!("remove-folder-{BY_HAND}")));
  held.go();
  screen.settle();
  let trusted = || stage.world(|world| world.settings.project(FERRY_TIMES).unwrap().trusted.clone());
  screen.until("the runner has it", |_| trusted() == [BY_HAND]);

  stage.refuses(|ask| matches!(ask, Ask::Change(_)), REFUSED);
  screen.key("Enter");
  screen.settle();
  assert!(screen.shows(BY_HAND) && screen.shows(REFUSED));
  assert_eq!(trusted(), [BY_HAND]);

  stage.obeys();
  screen.wait(DOUBLE);
  screen.click(&format!("remove-folder-{BY_HAND}"));
  screen.settle();
  assert!(!screen.shows(BY_HAND) && !screen.shows(REFUSED));
  assert!(screen.shows("No trusted folders yet."));
  assert_eq!(screen.bounds("trusted-folders").width, 800.0);
  assert!(!screen.shows("Agents treat these like"));
  assert_eq!(screen.focus().as_deref(), Some("add-folder"));
}

#[test]
fn general_mode_is_chosen_by_a_press_and_not_by_an_arrow_key() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  assert!(is_marked(&mut screen, "mode-write"));
  screen.click("start-with");
  screen.key("Esc");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("start-with"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("mode-write"));
  screen.key("Down");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("mode-autopilot"));
  assert!(asked(&stage).is_empty() && is_marked(&mut screen, "mode-write"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("suggest-next"));
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("mode-write"));
  for (arrow, press, mode) in [
    ("Down", "Space", "mode-autopilot"),
    ("Down", "Enter", "mode-read"),
    ("Up", "Enter", "mode-autopilot"),
  ] {
    screen.key(arrow);
    assert_eq!(screen.focus().as_deref(), Some(mode));
    screen.key(press);
    screen.settle();
    assert!(is_marked(&mut screen, mode), "{mode}");
  }
  let role = screen.said("mode-write", "a11y_role");
  assert_eq!(role.as_deref(), Some("radio"));

  stage.change(|world| {
    let mut projects = world.settings.projects.iter_mut();
    let project = projects.find(|project| project.folder == FERRY_TIMES).unwrap();
    project.mode = Some(Mode::Write);
  });
  let mut screen = page(&stage, of(FERRY_TIMES));
  screen.click("mode");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("mode-write"));
  let before = asked(&stage);
  screen.key("Down");
  screen.key("Esc");
  screen.settle();
  assert_eq!(
    (asked(&stage), says(&screen, "mode")),
    (before, "Workspace write".to_owned())
  );
}

#[test]
fn general_menu_of_the_accounts_opens_on_the_chosen_one() {
  let stage = Stage::drawn();
  stage.change(all_work);
  let last = stage.world(|world| world.settings.accounts.last().unwrap().clone());
  stage.change(|world| world.settings.general.start_with = Some(last.id.clone()));
  let mut screen = page(&stage, Page::General);
  screen.click("start-with");
  screen.settle();
  let line = format!("start-with-{}", last.id);
  assert_eq!(screen.focus().as_deref(), Some(&*line));
  for account in stage.world(|world| world.settings.accounts.clone()) {
    let line = format!("start-with-{}", account.id);
    let heard = ["a11y_name", "a11y_description"].map(|of| screen.said(&line, of).unwrap());
    assert_eq!(heard, [account.agent.name(), &*account.name]);
  }
}

#[test]
fn general_menu_of_the_accounts_says_which_cannot_work_now() {
  let stage = Stage::drawn();
  let key_refused = || fails(FailureKind::KeyRefused, "The key is not accepted.");
  stage.change(|world| {
    stands(world, PERSONAL, Err(signed_out()));
    stands(world, NORTHWIND, Err(not_installed()));
    stands(world, DEEPSEEK, Err(key_refused()));
    stands(world, OLLAMA, Err(key_refused()));
    stands(world, OPENROUTER, Err(fails(FailureKind::Other, "It is not reached.")));
    assert!(world.settings.account(OLLAMA).unwrap().key.is_none());
  });
  for settings in [Page::General, of(FERRY_TIMES)] {
    let mut screen = page(&stage, settings.clone());
    screen.click("start-with");
    screen.awaits("Not installed");
    screen.settle();
    for (account, name, says) in [
      (PERSONAL, "Claude Code, Personal", "Signed out"),
      (NORTHWIND, "Codex, Northwind client", "Not installed"),
      (DEEPSEEK, "DeepSeek, Main", "Key refused"),
      (OLLAMA, "Ollama in the studio, Main", "No key"),
      (CLAUDE, "Claude Code", "Work"),
      (OPENROUTER, "OpenRouter", "Main"),
    ] {
      let line = format!("start-with-{account}");
      let heard = ["a11y_name", "a11y_description"].map(|of| screen.said(&line, of).unwrap());
      assert_eq!(heard, [name, says]);
    }
    let name = match settings {
      Page::General => "settings-general-start-with-troubles",
      _ => "settings-project-start-with-troubles",
    };
    screen.picture(name);
    screen.click(&format!("start-with-{PERSONAL}"));
    screen.settle();
    assert_eq!(says(&screen, "start-with"), "Claude Code, Personal");
  }
  let settings = stage.world(|world| world.settings.clone());
  assert_eq!(settings.general.start_with.as_deref(), Some(PERSONAL));
  let project = settings.project(FERRY_TIMES).unwrap();
  assert_eq!(project.start_with.as_deref(), Some(PERSONAL));
}

#[test]
fn general_menu_of_the_accounts_looks_again_for_what_was_not_installed() {
  for settings in [Page::General, of(FERRY_TIMES)] {
    let stage = Stage::drawn();
    stage.change(|world| {
      all_work(world);
      stands(world, CODEX, Err(not_installed()));
    });
    let mut screen = page(&stage, settings);
    let line = format!("start-with-{CODEX}");
    screen.click("start-with");
    screen.awaits("Not installed");
    screen.settle();
    assert_eq!(screen.said(&line, "a11y_description").as_deref(), Some("Not installed"));
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there(&line));

    stage.change(all_work);
    stage.forget_asked();
    screen.click("start-with");
    screen.until("it was found", |screen| {
      screen.said(&line, "a11y_description").as_deref() == Some("Work")
    });
    screen.settle();
    assert!(!screen.shows("Not installed"));
    let looked_for = stage.asked(|ask| match ask {
      Ask::Standing(account) => Some(account.clone()),
      _ => None,
    });
    assert_eq!(looked_for, [CODEX], "the others work");
  }
}

#[test]
fn general_web_search_can_be_given_to_an_account_that_can() {
  let stage = Stage::drawn();
  stage.change(|world| {
    all_work(world);
    stands(world, PERSONAL, Err(signed_out()));
  });
  let mut screen = page(&stage, Page::General);
  assert_eq!(says(&screen, "search-with"), "Automatic");
  assert!(screen.shows("With the account that asks, or the first one that is signed in"));
  screen.click("search-with");
  screen.awaits("Signed out");
  screen.settle();
  assert!(is_marked(&mut screen, "search-with-automatic"));
  for account in stage.world(|world| world.settings.accounts.clone()) {
    let line = format!("search-with-{}", account.id);
    assert_eq!(screen.is_there(&line), account.agent.can_search(), "{line}");
  }
  let line = format!("search-with-{PERSONAL}");
  let heard = ["a11y_name", "a11y_description"].map(|of| screen.said(&line, of).unwrap());
  assert_eq!(heard, ["Claude Code, Personal", "Signed out"]);
  screen.picture("settings-general-search-with");

  screen.click(&format!("search-with-{CODEX}"));
  screen.settle();
  let chosen = || stage.world(|world| world.settings.general.search_with.clone());
  assert_eq!(
    (says(&screen, "search-with"), chosen()),
    ("Codex, Work".into(), Some(CODEX.into()))
  );
  assert_eq!(says(&screen, "start-with"), "Claude Code, Work");
  assert!(screen.shows("Another account takes over while this one can’t"));
  screen.click("search-with");
  screen.settle();
  assert!(is_marked(&mut screen, &format!("search-with-{CODEX}")));
  screen.click("search-with-automatic");
  screen.settle();
  assert_eq!((says(&screen, "search-with"), chosen()), ("Automatic".into(), None));

  stage.refuses(|ask| matches!(ask, Ask::Change(_)), REFUSED);
  picks(&mut screen, "search-with", &format!("search-with-{CLAUDE}"));
  assert!(screen.shows(REFUSED));
  assert_eq!(says(&screen, "search-with"), "Automatic");
}

#[test]
fn general_web_search_leads_to_the_agents_if_no_account_can() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.accounts.retain(|account| !account.agent.can_search()));
  let mut screen = page(&stage, Page::General);
  assert!(screen.shows("Needs an account of Claude Code or Codex") && !screen.shows("No account yet"));
  screen.click("add-search-account");
  screen.settle();
  assert_eq!(now(&screen), Place::Settings(Page::Agents));
}

#[test]
fn general_trusted_folder_is_there_once_it_was_picked() {
  const HARBOUR: &str = r"E:\code\harbour-map";
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  let trusted = || stage.world(|world| world.settings.project(FERRY_TIMES).unwrap().trusted.clone());
  let picks = |screen: &mut Screen, folder: &str| {
    stage.picks(folder);
    screen.click("add-folder");
    screen.settle();
  };
  picks(&mut screen, HARBOUR);
  assert_eq!(trusted(), [DATA, BY_HAND, HARBOUR]);
  assert!(screen.is_there(&format!("remove-folder-{HARBOUR}")));
  assert_eq!(now(&screen), Place::Settings(of(FERRY_TIMES)));

  let inside = format!(r"{FERRY_TIMES}\data");
  picks(&mut screen, &inside);
  let why = r"E:\code\ferry-times\data is in the project already, so agents can use it anyway.";
  assert!(screen.text("trusted-folders").contains(HARBOUR) && screen.shows(why));
  assert_eq!(trusted().len(), 3);

  stage.change(|world| {
    let as_on_disk = Folder {
      path: HARBOUR.to_owned(),
      kind: FolderKind::Ordinary,
    };
    world.folders.insert(HARBOUR.to_lowercase(), Ok(as_on_disk));
  });
  stage.forget_asked();
  let once_more = r"E:\code\harbour-map is trusted already.";
  picks(&mut screen, &HARBOUR.to_lowercase());
  assert!(screen.shows(once_more) && !screen.shows(why));
  assert!(asked(&stage).is_empty());
  screen.picture("settings-project-trusted-already");

  let drive = Folder {
    path: r"F:\".to_owned(),
    kind: FolderKind::Drive,
  };
  stage.change(|world| world.folders.insert(r"F:\".to_owned(), Ok(drive)));
  picks(&mut screen, r"F:\");
  let open = screen.desk.dialogs.all().get_untracked();
  let Some(Dialog::Folder { trusted_by, .. }) = open.last().map(|opened| opened.dialog()) else {
    panic!("nobody asks before a whole drive is trusted")
  };
  assert_eq!(trusted_by.as_deref(), Some(FERRY_TIMES));
  assert!(!screen.shows(once_more));
  assert_eq!(trusted().len(), 3);

  stage.picks(HARBOUR);
  screen.click("folder-another");
  screen.settle();
  assert!(screen.is_there("folder-question") && screen.shows(once_more));
}

#[test]
fn general_page_of_a_project_says_that_its_folder_is_gone_until_it_is_back() {
  let stage = Stage::drawn();
  let gone = Refusal {
    kind: FailureKind::Other,
    told: told!("project.folder_gone", folder = FERRY_TIMES),
  };
  let says = gone.told.to_string().replace('`', "");
  let is_look = |ask: &Ask| matches!(ask, Ask::Surroundings(project) if project == FERRY_TIMES);
  stage.answers(move |ask| is_look(ask).then(|| Err(gone.clone())));
  let mut screen = page(&stage, of(FERRY_TIMES));
  screen.awaits(&says);
  screen.settle();
  assert!(screen.shows(DATA) && screen.shows(BY_HAND));
  assert_eq!(screen.sticks_out_of("settings-page"), [""; 0]);
  screen.picture("settings-project-folder-gone");
  screen.click(&format!("remove-folder-{DATA}"));
  screen.until("the runner has it", |_| {
    stage.world(|world| world.settings.project(FERRY_TIMES).unwrap().trusted == [BY_HAND])
  });
  screen.settle();
  assert!(!screen.shows(DATA) && screen.shows(&says));

  screen.click("remove-from-list");
  screen.settle();
  screen.key("Esc");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("remove-from-list"));
  let in_front = screen.desk.places.in_front().clone();
  in_front.set(false);
  let held = stage.holds(is_look);
  in_front.set(true);
  screen.settle();
  assert!(screen.shows(&says), "it stays until there is an answer");
  held.go();
  stage.obeys();
  in_front.set(false);
  in_front.set(true);
  screen.until("it is back", |screen| !screen.shows(&says));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("remove-from-list"));

  screen.desk.places.go(Place::Settings(of(PHOTO_SORTER)));
  screen.settle();
  assert!(!screen.shows("no longer there"));
}

#[test]
fn general_page_of_a_project_says_that_its_folder_cannot_be_opened() {
  for told in [
    told!("project.not_opened", folder = FERRY_TIMES, why = "no access"),
    told!("project.not_opened_on_a_mac", folder = FERRY_TIMES, why = "no access"),
  ] {
    let stage = Stage::drawn();
    let says = told.to_string().replace('`', "");
    let refusal = Refusal {
      kind: FailureKind::Other,
      told,
    };
    stage.answers(move |ask| matches!(ask, Ask::Surroundings(_)).then(|| Err(refusal.clone())));
    page(&stage, of(FERRY_TIMES)).awaits(&says);
  }
}

#[test]
fn general_asks_before_a_project_goes() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  screen.click("remove-from-list");
  screen.settle();
  assert!(screen.is_there("remove-project"));
  assert!(asked(&stage).is_empty());
}

#[test]
fn general_page_of_a_project_that_is_gone_says_so() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  stage.change(|world| world.settings.projects.clear());
  screen.settle();
  assert!(screen.shows("This project is not in the list any more."));
  assert!(!screen.is_there("remove-from-list") && !screen.is_there("start-with"));
}

#[test]
fn general_pages_stand_in_the_middle_and_scroll() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  for settings in [
    of(FERRY_TIMES),
    Page::General,
    Page::Agents,
    Page::Usage,
    Page::Servers,
    Page::Worktrees,
  ] {
    screen.desk.places.go(Place::Settings(settings));
    screen.settle();
    let (panel, column) = (screen.bounds("page"), screen.bounds("settings-page"));
    assert_eq!(column.width, 800.0);
    let left = column.x - panel.x;
    let right = panel.x + panel.width - column.x - column.width;
    assert!((left - right).abs() <= 1.0, "{left} and {right}");
    assert_eq!(column.y - panel.y, 32.0);
  }

  screen.resize(900, 420);
  screen.desk.places.go(Place::Settings(of(FERRY_TIMES)));
  screen.settle();
  let (panel, column) = (screen.bounds("page"), screen.bounds("settings-page"));
  assert_eq!(column.width, (panel.width - 48.0).min(800.0));
  assert!(!screen.in_view("remove-from-list"));
  // The middle of the page itself is below the window.
  screen.scroll("add-folder", 1000.0);
  screen.settle();
  assert!(screen.in_view("remove-from-list"));
  let (panel, column) = (screen.bounds("page"), screen.bounds("settings-page"));
  assert_eq!(column.y + column.height, panel.y + panel.height - 32.0);

  screen.desk.places.go(Place::Settings(of(PHOTO_SORTER)));
  screen.settle();
  assert_eq!(
    screen.bounds("settings-page").y - panel.y,
    32.0,
    "another page begins at its top"
  );
}

#[test]
fn general_pages_scroll_with_the_wheel_held_down() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  screen.resize(900, 300);
  for settings in [of(FERRY_TIMES), Page::General, Page::Agents, Page::Usage, Page::Servers] {
    screen.desk.places.go(Place::Settings(settings.clone()));
    screen.settle();
    let (panel, top) = (screen.bounds("page"), screen.bounds("settings-page").y);
    screen.press_wheel_at(panel.center().0, panel.center().1);
    screen.pull(0.0, 100.0);
    for _ in 0..40 {
      screen.turn();
    }
    screen.release_wheel();
    let column = screen.bounds("settings-page");
    assert!(column.y < top, "{settings:?}");
    assert_eq!(
      column.y + column.height,
      panel.y + panel.height - 32.0,
      "{settings:?} is at its end"
    );
    assert_eq!(now(&screen), Place::Settings(settings));
  }
  assert!(asked(&stage).is_empty());
}

#[test]
fn general_is_dimmed_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.desk.places.go(Place::Settings(of(FERRY_TIMES)));
  screen.settle();
  screen.click("mode");
  screen.settle();
  assert!(screen.is_there("mode-read"));
  goes(&stage, &mut screen);
  assert!(!screen.is_there("mode-read"), "the menu lies over what is dimmed");

  stage.forget_asked();
  let folder = format!("remove-folder-{DATA}");
  for id in [
    "mode",
    "start-with",
    "add-folder",
    "remove-from-list",
    &folder,
    "settings-general",
  ] {
    screen.click(id);
    screen.settle();
  }
  assert!(!screen.is_there("mode-read") && !screen.is_there(&format!("start-with-{CLAUDE}")));
  assert!(screen.shows(DATA));
  assert_eq!(now(&screen), Place::Settings(of(FERRY_TIMES)));
  assert!(!screen.is_there("remove-project"));
  for _ in 0..4 {
    screen.key("Tab");
    let focus = screen.focus();
    assert!(
      focus
        .as_deref()
        .is_none_or(|id| ["add-folder", "mode", "start-with"].iter().all(|other| id != *other)),
      "{focus:?}"
    );
  }

  screen.click("settings-back");
  assert_eq!(now(&screen), Place::Chat(CSV));
  assert!(asked(&stage).is_empty());

  screen.desk.places.back();
  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  picks(&mut screen, "mode", "mode-read");
  assert_eq!(says(&screen, "mode"), "Workspace read");
}

fn tabs_to(screen: &mut Screen, id: &str) {
  for _ in 0..100 {
    screen.key("Tab");
    if screen.focus().as_deref() == Some(id) {
      return;
    }
  }
  panic!("Tab does not come to {id}");
}

#[test]
fn general_page_that_is_opened_has_the_focus_in_the_sidebar() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  let has_focus = |screen: &mut Screen, id: &str| {
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(id));
  };
  screen.key("Ctrl+,");
  has_focus(&mut screen, "settings-general");
  screen.key(BACK);
  has_focus(&mut screen, "message-text");
  screen.key(FORWARD);
  has_focus(&mut screen, "settings-general");
  screen.key("Shift+Tab");
  screen.key("Enter");
  has_focus(&mut screen, "message-text");

  tabs_to(&mut screen, "sidebar-settings");
  screen.key("Enter");
  has_focus(&mut screen, "settings-general");
  screen.key(BACK);
  has_focus(&mut screen, "message-text");

  tabs_to(&mut screen, &format!("project-{PHOTO_SORTER}-more"));
  screen.key("Enter");
  screen.settle();
  screen.key("Down");
  screen.key("Enter");
  has_focus(&mut screen, &format!("settings-{PHOTO_SORTER}"));
}

#[test]
fn general_page_keeps_the_focus_where_no_step_is_taken() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.key("Ctrl+,");
  screen.settle();
  let stays = |screen: &mut Screen, key: &str, id: &str| {
    screen.key(key);
    screen.settle();
    assert_eq!(now(screen), Place::Settings(Page::General), "{key}");
    assert_eq!(screen.focus().as_deref(), Some(id), "{key}");
  };
  tabs_to(&mut screen, "start-with");
  stays(&mut screen, FORWARD, "start-with");

  tabs_to(&mut screen, "settings-back");
  goes(&stage, &mut screen);
  stays(&mut screen, BACK, "settings-back");
}

#[test]
fn general_page_after_that_of_a_removed_project_has_the_focus_in_the_sidebar() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::Agents);
  screen.desk.places.go(Place::Settings(of(PHOTO_SORTER)));
  screen.settle();
  tabs_to(&mut screen, "remove-from-list");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("remove"));
  screen.key("Enter");
  screen.settle();
  assert_eq!(now(&screen), Place::Settings(Page::Agents));
  assert_eq!(screen.focus().as_deref(), Some("settings-agents"));
}

#[derive(Clone)]
struct Act {
  begins: Signal<bool>,
  does: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Act {
  fn eq(&self, other: &Self) -> bool {
    self.begins.id() == other.begins.id()
  }
}

struct ActsWhileDrawn;

impl Component for ActsWhileDrawn {
  type Props = Act;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Act { begins, does } = ctx.props::<Act>().clone();
    if begins.get() {
      does();
    }
    Column::new()
  }
}

#[test]
fn general_page_has_the_focus_in_the_sidebar_when_it_changes_while_the_window_is_drawn() {
  let stage = Stage::drawn();
  let begins = Signal::new(false);
  let draws = {
    let begins = begins.clone();
    move |ctx: &mut Ctx| {
      let desk = Desk::of(ctx);
      let does = {
        let places = desk.places.clone();
        Arc::new(move || places.forget(|place| *place == Place::Settings(of(PHOTO_SORTER))))
      };
      let act = Act {
        begins: begins.clone(),
        does,
      };
      Stack::new()
        .child(Element::component::<Frame>(desk.into()))
        .child(Element::component::<ActsWhileDrawn>(act))
        .into()
    }
  };
  let mut screen = Screen::of(&stage, SIZE, draws);
  for page in [Page::Agents, of(PHOTO_SORTER)] {
    screen.desk.places.go(Place::Settings(page));
    screen.settle();
  }
  tabs_to(&mut screen, "remove-from-list");
  begins.set(true);
  screen.settle();
  assert_eq!(now(&screen), Place::Settings(Page::Agents));
  assert_eq!(screen.focus().as_deref(), Some("settings-agents"));
}

#[test]
fn general_change_that_a_runner_took_with_it_is_taken_back() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  let _held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  screen.click("mode-autopilot");
  screen.settle();
  assert!(is_marked(&mut screen, "mode-autopilot"));
  goes(&stage, &mut screen);
  assert!(is_marked(&mut screen, "mode-write"));
}

#[test]
fn general_works_by_the_keyboard_alone() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, of(FERRY_TIMES));
  let folders = [DATA, BY_HAND].map(|folder| format!("remove-folder-{folder}"));
  let order = [
    "add-folder",
    &folders[0],
    &folders[1],
    "add-secret",
    "start-with",
    "mode",
    "commands-folder",
    "new-command",
    "remove-from-list",
  ];
  for _ in 0..30 {
    screen.key("Tab");
    if screen.focus().as_deref() == Some(order[0]) {
      break;
    }
  }
  for id in &order[1..] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(*id));
  }
  for _ in 0..3 {
    screen.key("Shift+Tab");
  }
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("mode-read"));
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert_ne!(says(&screen, "mode"), "Same as General");
  assert_eq!(screen.focus().as_deref(), Some("mode"));
  screen.key("Enter");
  screen.settle();
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("mode-read"));
  assert_eq!(screen.focus().as_deref(), Some("mode"));
}

#[test]
fn general_holds_long_and_strange_names() {
  let long = "Timetables of the winter ".repeat(8);
  let folder = format!(r"E:\{}", "northwind-ferries".repeat(14));
  let stage = Stage::drawn();
  stage.change(|world| {
    let settings = &mut world.settings;
    settings.accounts[1].name.clone_from(&long);
    settings.projects[0].start_with = Some(CLAUDE.to_owned());
    settings.projects[0].trusted.push(folder.clone());
    settings.projects[0]
      .trusted
      .push("E:\\code\\\u{202e}gpj.exe".to_owned());
    settings.projects[0].trusted.push(r"E:\קוד\זמני-מעבורות".to_owned());
    settings.projects.push(Project {
      folder: folder.clone(),
      ..Project::default()
    });
  });
  for settings in [Page::General, of(FERRY_TIMES), of(&folder)] {
    let mut screen = page(&stage, settings.clone());
    for size in [(1536, 900), (900, 600)] {
      screen.resize(size.0, size.1);
      screen.settle();
      let out = screen.sticks_out_of("settings-page");
      assert!(out.is_empty(), "{settings:?} at {size:?}: {out:#?}");
    }
    if settings == of(FERRY_TIMES) {
      screen.picture("settings-project-long-names");
    }
    screen.click("start-with");
    screen.settle();
    let menu = screen.bounds("start-with-menu");
    assert!(menu.x >= 0.0 && menu.x + menu.width <= 900.0, "{menu:?}");
  }
  let mut screen = page(&stage, of(FERRY_TIMES));
  assert!(screen.shows(r"E:\code\\u{202E}gpj.exe") && screen.shows(r"E:\קוד\זמני-מעבורות"));
}

#[test]
fn general_holds_a_hundred_of_each() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let settings = &mut world.settings;
    settings.accounts.extend((0..100).map(|number| Account {
      id: format!("codex-{number}"),
      name: format!("Customer {number}"),
      agent: AgentKind::Codex { own_folder: true },
      key: None,
      model: None,
      effort: None,
    }));
    let trusted = &mut settings.projects[0].trusted;
    trusted.extend((0..100).map(|number| format!(r"E:\code\ferry-data-{number}")));
  });
  let mut screen = page(&stage, of(FERRY_TIMES));
  assert!(!screen.in_view("remove-from-list"));
  picks(&mut screen, "start-with", "start-with-codex-99");
  assert_eq!(says(&screen, "start-with"), "Codex, Customer 99");
  screen.click("start-with");
  screen.settle();
  let menu = screen.bounds("start-with-menu");
  assert!(menu.y >= 0.0 && menu.y + menu.height <= 900.0, "{menu:?}");
}

#[test]
fn general_renders_only_the_section_that_changes() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, Page::General);
  let renders = screen.renders(|screen| {
    screen.click("mode-read");
    screen.settle();
  });
  assert!(renders.contains_key("Modes"), "{renders:?}");
  let still = [
    "Settings",
    "GeneralPage",
    "NewChats",
    "Look",
    "SettingsSidebar",
    "Drawn",
    "Link",
  ];
  assert!(still.iter().all(|name| !renders.contains_key(name)), "{renders:?}");

  screen.desk.places.go(Place::Settings(of(FERRY_TIMES)));
  screen.settle();
  let renders = screen.renders(|screen| {
    screen.click(&format!("remove-folder-{DATA}"));
    screen.settle();
  });
  let still = [
    "Settings",
    "ProjectPage",
    "NewChats",
    "SettingsSidebar",
    "Drawn",
    "Link",
  ];
  assert!(still.iter().all(|name| !renders.contains_key(name)), "{renders:?}");
}

#[test]
fn general_looks_right_with_a_menu_and_with_a_refusal() {
  let stage = Stage::drawn();
  for (settings, menu, name) in [
    (Page::General, "theme", "settings-general-theme"),
    (Page::General, "notify", "settings-notifications-menu"),
    (of(FERRY_TIMES), "start-with", "settings-project-start-with"),
    (of(FERRY_TIMES), "mode", "settings-project-mode"),
  ] {
    let mut screen = page(&stage, settings);
    screen.click(menu);
    screen.settle();
    screen.picture(name);
  }
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), REFUSED);
  let mut screen = page(&stage, of(FERRY_TIMES));
  picks(&mut screen, "mode", "mode-read");
  screen.click(&format!("remove-folder-{DATA}"));
  screen.settle();
  screen.picture("settings-project-refused");
}
