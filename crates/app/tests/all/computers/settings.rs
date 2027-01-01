use simpleharness::place::{Dialog, Page, Place};
use simpleharness::way::Computer;
use simpleharness_link::approval::Mode;
use simpleharness_link::install::{Install, Installed, Program};
use simpleharness_link::messages::{Ask, News, Reply};
use simpleharness_link::settings::{Change, General, Notify, Theme};
use simpleharness_link::sign_in::SignInTo;
use simpleharness_link::turn::FailureKind;
use url::Url;

use super::{BOT, FERRY_THERE, chat_on, mini_pc, offline, stop, this_pc};
use crate::agents::{fails, not_installed, signed_out};
use crate::support::keeper::MINI;
use crate::support::scene::{self, CLAUDE, CODEX, FERRY_TIMES};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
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
  screen.awaits("Add account on Mini PC");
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

fn installs(ask: &Ask) -> Option<Install> {
  match ask {
    Ask::Install(install) => Some(*install),
    _ => None,
  }
}

#[test]
fn computers_install_an_agent_there_once_its_command_was_seen() {
  let (stage, mini) = two();
  mini.change(|world| world.standings.insert(CODEX.to_owned(), Err(not_installed())));
  mini.answers(|ask| {
    installs(ask)?;
    Some(Ok(Reply::Installed(Installed {
      has_worked: false,
      is_late: false,
      output: "No network here.".to_owned(),
    })))
  });
  let held = mini.holds(|ask| installs(ask).is_some());
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Agents);
  screen.awaits_id("install-agent-Codex-on-1");
  screen.settle();
  screen.click("install-agent-Codex-on-1");
  screen.awaits("irm https://chatgpt.com/codex/install.ps1 | iex");
  screen.settle();
  assert!(screen.shows("Install Codex on Mini PC?"));
  assert_eq!(mini.asked(installs), [], "nothing runs before it was pressed");
  screen.picture("computers-install");

  screen.click("agent-install-there");
  screen.awaits("It goes on if you close this.");
  assert!(screen.text("settings-page").contains("Installing…"));
  held.go();
  screen.awaits("No network here.");
  screen.settle();
  assert!(screen.shows("Codex could not be installed on Mini PC."));
  assert_eq!(screen.sticks_out_of("agent-install"), [""; 0]);
  screen.picture("computers-install-failed");

  mini.obeys();
  mini.answers(|ask| {
    installs(ask)?;
    Some(Ok(Reply::Installed(Installed {
      has_worked: true,
      is_late: false,
      output: String::new(),
    })))
  });
  mini.change(|world| world.standings.insert(CODEX.to_owned(), Err(signed_out())));
  screen.click("agent-install-there");
  screen.until("it is closed", |screen| !screen.desk.dialogs.is_open());
  screen.awaits_id(&format!("sign-in-{CODEX}-on-1"));
  let install = Install {
    program: Program::Codex,
    is_update: false,
  };
  assert_eq!(mini.asked(installs), [install, install]);
  assert_eq!(stage.asked(installs), []);
}

const COMES_BACK: &str = "https://sign-in.example/?redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback";

fn signed_out_there() -> (Stage, Stage) {
  let (stage, mini) = two();
  mini.change(|world| {
    world.standings.insert(CODEX.to_owned(), Err(signed_out()));
    world.sign_in_page = Some(Url::parse(COMES_BACK).unwrap());
  });
  (stage, mini)
}

#[test]
fn computers_are_signed_in_to_with_the_browser_of_this_one() {
  let (stage, mini) = signed_out_there();
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Agents);
  let sign_in = format!("sign-in-{CODEX}-on-1");
  screen.awaits_id(&sign_in);
  screen.settle();
  screen.click(&sign_in);
  screen.until("the page is open here", |_| stage.shown() == [COMES_BACK]);
  let receives = |ask: &Ask| matches!(ask, Ask::Receive(1455)).then_some(());
  assert_eq!(stage.asked(receives).len(), 1, "before the page is there");

  let path = "/auth/callback?code=of-this-sign-in";
  stage.tells(&News::BrowserCameBack {
    reception: 1455,
    visit: 9,
    path: path.to_owned(),
  });
  screen.until("the browser has its page", |_| {
    let shown = stage.asked(|ask| match ask {
      Ask::ShowBrowser { visit: 9, page } => page.clone(),
      _ => None,
    });
    shown.iter().any(|page| page.text == "You are signed in")
  });
  let came = mini.asked(|ask| match ask {
    Ask::BrowserCameBack { port, path } => Some((*port, path.clone())),
    _ => None,
  });
  assert_eq!(came, [(1455, path.to_owned())]);

  let stops = |ask: &Ask| matches!(ask, Ask::StopReceiving(1455)).then_some(());
  assert_eq!(stage.asked(stops), []);
  mini.signs_in(&SignInTo::Account(CODEX.to_owned()));
  screen.until("nobody listens any more", |_| stage.asked(stops).len() == 1);
}

#[test]
fn computers_say_why_the_browser_cannot_come_back_to_this_one() {
  let (stage, mini) = signed_out_there();
  stage.refuses(|ask| matches!(ask, Ask::Receive(_)), "The port is taken.");
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Agents);
  let sign_in = format!("sign-in-{CODEX}-on-1");
  screen.awaits_id(&sign_in);
  screen.settle();
  screen.click(&sign_in);
  screen.awaits("The port is taken.");
  screen.settle();
  assert!(screen.shows("The port is taken."), "it stays");
  assert!(screen.is_there(&sign_in));
  assert_eq!(stage.shown(), [""; 0]);
  let cancels = mini.asked(|ask| matches!(ask, Ask::CancelSignIn(_)).then_some(()));
  assert_eq!(cancels.len(), 1);
}

#[test]
fn computers_get_a_key_that_is_typed_here_once() {
  const KEY: &str = "sk-typed-on-this-computer";
  let (stage, mini) = two();
  let deepseek = scene::world().settings.accounts;
  let deepseek = deepseek.into_iter().find(|own| own.agent.name() == "DeepSeek").unwrap();
  let id = deepseek.id.clone();
  mini.change(|world| {
    world
      .settings
      .accounts
      .push(simpleharness_link::settings::Account { key: None, ..deepseek });
    world
      .standings
      .insert(id.clone(), Err(fails(FailureKind::KeyRefused, "There is no key.")));
  });
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Agents);
  let add = format!("add-key-{id}-on-1");
  screen.awaits_id(&add);
  screen.settle();
  screen.painted();
  screen.click(&add);
  screen.awaits("Add key on Mini PC");
  screen.settle();
  screen.click("key");
  screen.write(KEY);
  mini.change(|world| world.standings.remove(&id));
  let keys = |ask: &Ask| match ask {
    Ask::Change(Change::AccountKey { key: Some(key), .. }) => Some(key.reveal().to_owned()),
    _ => None,
  };
  screen.key("Enter");
  screen.until("it has it", |_| !mini.asked(keys).is_empty());
  screen.until("it is closed", |screen| !screen.desk.dialogs.is_open());
  screen.wait(std::time::Duration::from_secs(5));
  assert_eq!(mini.asked(keys), [KEY]);
  let here = stage.asked(|ask| Some(serde_json::to_string(ask).unwrap()));
  assert!(!here.iter().any(|ask| ask.contains(KEY)), "not even to be kept");
}

fn general(stage: &Stage) -> General {
  stage.world(|world| world.settings.general.clone())
}

fn changes(stage: &Stage) -> Vec<String> {
  stage.asked(|ask| match ask {
    Ask::Change(change) => Some(format!("{change:?}")),
    _ => None,
  })
}

#[test]
fn computers_take_over_what_holds_for_all_and_nothing_else() {
  let (stage, mini) = two();
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Agents);
  screen.click("delegation");
  screen.until("it is off there", |_| !general(&mini).delegation);
  goes_to(&mut screen, Page::General);
  screen.click("mode-read");
  screen.click("suggest-next");
  screen.scroll("settings-page", 400.0);
  screen.settle();
  screen.click("programs");
  screen.until("it is on here", |_| general(&stage).programs);
  for (menu, line) in [("notify", "notify-never"), ("theme", "theme-light")] {
    screen.click(menu);
    screen.settle();
    screen.click(line);
    screen.settle();
  }
  screen.until("the last one is there", |_| {
    let there = general(&mini);
    there.theme == Theme::Light && there.notify == Notify::Never && !there.suggest_next
  });
  assert_eq!(general(&mini).mode, Mode::Read);
  assert!(!general(&mini).programs);
  assert_eq!(changes(&mini).len(), 5);
}

#[test]
fn computers_that_are_offline_take_over_the_last_choice_once_they_are_back() {
  let (stage, mini) = two();
  offline(&mini);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::General);
  screen.click("mode-read");
  screen.until("it is kept", |_| general(&stage).mode == Mode::Read);
  screen.settle();
  screen.click("mode-write");
  screen.until("it is kept", |_| general(&stage).mode == Mode::Write);
  screen.settle();
  // The window is closed before the computer was there even once.
  stage.block_on(computers.leave());
  drop((screen, computers));
  assert!(changes(&mini).is_empty());

  mini.reach(Reach::Works);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.until("it has it", |_| general(&mini).mode == Mode::Write);
  assert_eq!(changes(&mini).len(), 1);
  screen.settle();
  stage.block_on(computers.leave());
  drop((screen, computers));

  // Chosen there since, and not undone by the next window here.
  mini.change(|world| world.settings.general.mode = Mode::Autopilot);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  goes_to(&mut screen, Page::Servers);
  screen.awaits_id("server-postgres-on-1");
  screen.settle();
  assert_eq!(general(&mini).mode, Mode::Autopilot);
}
