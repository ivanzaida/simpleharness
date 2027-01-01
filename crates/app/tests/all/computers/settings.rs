use simpleharness::place::{Dialog, Page, Place};
use simpleharness::way::Computer;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Change;

use super::{BOT, FERRY_THERE, chat_on, mini_pc, offline, stop, this_pc};
use crate::support::keeper::MINI;
use crate::support::scene::{self, CLAUDE, CODEX, FERRY_TIMES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::usage::{asked, quotas};

/// Both with accounts of the same ids, as they have them if they were set up alike.
fn two() -> (Stage, Stage) {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  for of in [&stage, &mini] {
    of.change(|world| world.quotas = quotas());
  }
  let drawn = scene::world();
  mini.change(|world| {
    world.settings.accounts = drawn.settings.accounts.clone();
    world
      .settings
      .accounts
      .retain(|own| [CLAUDE, CODEX].contains(&&*own.id));
    world.settings.servers = drawn.settings.servers.clone();
    world.settings.servers.truncate(2);
    world.servers = drawn.servers;
    world.servers.truncate(2);
  });
  (stage, mini)
}

fn goes_to(screen: &mut Screen, page: Page) {
  screen.desk.places.go(Place::Settings(page));
  screen.awaits_id("settings-page");
  screen.settle();
}

fn y(screen: &mut Screen, id: &str) -> f32 {
  screen.bounds(id).y
}

#[test]
fn computers_have_a_part_each_on_the_pages_of_what_is_theirs() {
  let (stage, mini) = two();
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  for (page, here, there, picture) in [
    (Page::Agents, CODEX, format!("{CODEX}-on-1"), "computers-agents"),
    (
      Page::Usage,
      "usage-codex-work",
      "usage-codex-work-on-1".into(),
      "computers-usage",
    ),
    (
      Page::Servers,
      "server-postgres",
      "server-postgres-on-1".into(),
      "computers-servers",
    ),
  ] {
    goes_to(&mut screen, page.clone());
    screen.awaits_id(&there);
    screen.settle();
    assert!(y(&mut screen, here) < y(&mut screen, &there), "{page:?}");
    let shown = screen.text("settings-page");
    let (this, other) = (shown.find("This "), shown.find("Mini PC"));
    assert!(this.is_some() && this < other, "{shown}");
    screen.picture(picture);
  }
  assert!(screen.shows("tools on every computer, always on"));
  mini.change(|world| world.settings.general.programs = true);
  screen.awaits(if cfg!(target_os = "macos") {
    "tools on This Mac, always on"
  } else {
    "tools on This PC, always on"
  });
}

#[test]
fn computers_hear_what_is_done_to_their_own_part() {
  let (stage, mini) = two();
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Servers);
  screen.click("switch-server-postgres-on-1");
  let turns = |ask: &Ask| match ask {
    Ask::Change(Change::SwitchServer { server, on }) => Some((server.clone(), *on)),
    _ => None,
  };
  screen.until("it was asked there", |_| {
    mini.asked(turns) == [("Postgres".to_owned(), false)]
  });
  assert_eq!(stage.asked(turns), []);

  goes_to(&mut screen, Page::Agents);
  screen.click("agents-add-on-1");
  let open = screen.desk.dialogs.all().get_untracked();
  let dialogs: Vec<_> = open.iter().map(|opened| opened.dialog().clone()).collect();
  assert_eq!(dialogs, [Dialog::AddAccount { agent: None }]);
  screen.key("Escape");
  screen.until("it is closed", |screen| !screen.desk.dialogs.is_open());
  screen.settle();

  stage.forget_asked();
  mini.forget_asked();
  goes_to(&mut screen, Page::Usage);
  let begins = |stage: &Stage| asked(stage).len();
  screen.until("both are asked", |_| begins(&stage) > 2 && begins(&mini) == 2);
  screen.settle();
  // lurq learns where the bar of a page that scrolls is only when it draws, and takes presses there until then.
  screen.painted();
  screen.click("refresh-usage");
  let again = |stage: &Stage| asked(stage).iter().filter(|(_, again)| *again).count();
  screen.until("both are asked again", |_| again(&stage) > 2 && again(&mini) == 2);
}

#[test]
fn computers_that_are_offline_have_their_part_dimmed_and_hold_up_no_other() {
  let (stage, mini) = two();
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Servers);
  assert!(!screen.is_dimmed("server-postgres-on-1"));
  offline(&mini);
  screen.awaits("Offline since");
  screen.settle();
  assert!(screen.is_dimmed("server-postgres-on-1") && !screen.is_dimmed("server-postgres"));
  assert!(!screen.shows("It connects by itself."));
  screen.click("add-server-on-1");
  assert!(!screen.desk.dialogs.is_open());
  screen.click("add-server");
  assert!(screen.desk.dialogs.is_open());
  screen.key("Escape");
  screen.settle();
  for (page, picture) in [
    (Page::Usage, "computers-usage-offline"),
    (Page::Agents, "computers-agents-offline"),
  ] {
    goes_to(&mut screen, page);
    screen.picture(picture);
  }
}

#[test]
fn computers_that_were_not_seen_yet_say_when_their_part_comes() {
  let (stage, mini) = two();
  offline(&mini);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Servers);
  screen.awaits("Its servers will show here once it’s back. It connects by itself.");
  screen.settle();
  assert!(!screen.is_there("server-postgres-on-1"));
  screen.picture("computers-servers-not-seen");
}

#[test]
fn computers_share_the_settings_but_for_those_of_a_project() {
  let (stage, mini) = two();
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  let there = computers.of_untracked(Computer(1)).unwrap();
  there.places.go(Place::Settings(Page::Usage));
  screen.awaits_id("refresh-usage");
  screen.settle();
  assert_eq!(stop(&computers).at, Computer::THIS);
  let (ours, theirs) = (format!("settings-{FERRY_TIMES}"), format!("settings-{MINI}:{BOT}"));
  assert!(!screen.text(&ours).contains("Mini PC"));
  assert!(screen.text(&theirs).contains("Mini PC"));
  assert!(screen.is_there(&format!("settings-{MINI}:{FERRY_THERE}")));

  screen.click(&theirs);
  let page = Place::Settings(Page::Project(BOT.into()));
  screen.until("its page is there", |_| stop(&computers).place == page);
  assert_eq!(stop(&computers).at, Computer(1));
  screen.settle();
  assert_eq!(screen.said(&theirs, "a11y_selected").as_deref(), Some("true"));
  screen.picture("computers-project-of-another");
  screen.click("settings-usage");
  screen.awaits_id("refresh-usage");
  screen.settle();
  screen.click("settings-back");
  screen.until("the chat is back", |_| stop(&computers) == chat_on(1, 7));
}
