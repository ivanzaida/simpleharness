use simpleharness_ui::presses::DOUBLE;
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness::known::SignInTo;
use simpleharness::place::{Dialog, Page, Place};
use simpleharness::settings::servers::ServersPage;
use simpleharness_link::messages::Ask;
use simpleharness_link::server::{Client, Field, Server, ServerPlace, ServerState, ServerStatus, Value};
use simpleharness_link::settings::Change;
use simpleharness_link::told::Told;
use url::Url;

use crate::support::screen::Screen;
use crate::support::stage::{SIGN_IN_PAGE, Stage};
use crate::support::world::World;

const GITHUB: &str = "GitHub";
const POSTGRES: &str = "Postgres";
const PLAYWRIGHT: &str = "Playwright";
const FIGMA: &str = "Figma";
pub const PRINTED: &str = "OperationalError: connection to server at \"db.internal\" (10.0.4.12), port 5432 failed:\n\
                       Connection timed out. Is the server running on that host?";
const NO_LONGER: &str = "Agents can no longer use its tools.";

fn place<'w>(world: &'w mut World, name: &str) -> &'w mut ServerPlace {
  let server = world.settings.servers.iter_mut().find(|server| server.name == name);
  &mut server.unwrap().place
}

/// As it is drawn: in the world of the drawings GitHub has a locked header instead, and with that no sign-in.
pub fn signs_in_to_github(stage: &Stage) {
  stage.change(|world| {
    let ServerPlace::Web { headers, .. } = place(world, GITHUB) else {
      panic!("GitHub is on the web");
    };
    headers.clear();
    is_signed_in(world, GITHUB);
  });
}

fn is_signed_in(world: &mut World, name: &str) {
  let status = world.servers.iter_mut().find(|status| status.name == name);
  status.unwrap().signed_in = true;
}

pub fn fails(stage: &Stage, name: &str, why: &str, printed: &str, again: bool) {
  let state = ServerState::Failed {
    why: Told::said(why),
    output: printed.to_owned(),
    again,
  };
  stage.change(|world| world.server(name, state));
}

pub fn on(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::Servers));
  screen.awaits_id("add-server");
  screen.settle();
  screen
}

fn page(ctx: &mut Ctx) -> Element {
  ctx.mount::<ServersPage>(())
}

fn dialog(screen: &Screen) -> Option<Dialog> {
  let open = screen.desk.dialogs.all().get_untracked();
  open.last().map(|opened| opened.dialog().clone())
}

fn row(screen: &mut Screen, id: &str) -> String {
  screen.turn();
  screen.text(id)
}

fn is_on(screen: &mut Screen, id: &str) -> bool {
  screen.said(&format!("switch-{id}"), "a11y_checked").as_deref() == Some("true")
}

fn on_the_web(name: &str, url: &str) -> Server {
  Server {
    name: name.to_owned(),
    on: true,
    place: ServerPlace::Web {
      url: Url::parse(url).unwrap(),
      headers: Vec::new(),
      client: None,
    },
    timeout: Duration::from_secs(60),
  }
}

fn add(world: &mut World, server: Server, state: ServerState) {
  world.servers.push(ServerStatus {
    name: server.name.clone(),
    state,
    signed_in: false,
  });
  world.settings.servers.push(server);
}

#[test]
fn servers_say_where_they_are_and_what_they_offer() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  let mut screen = on(&stage);
  for (id, says, is_switched_on) in [
    (
      "server-github",
      &["GitHub", "https://api.githubcopilot.com/mcp/", "18 tools"][..],
      true,
    ),
    (
      "server-postgres",
      &["uvx postgres-mcp --access-mode=restricted", "6 tools"],
      true,
    ),
    (
      "server-playwright",
      &[
        r"npx -y @playwright/mcp@latest --browser msedge --isolated --caps vision,pdf --output-dir E:\code\ferry-times\target\playwright",
      ],
      false,
    ),
    (
      "server-figma",
      &["https://mcp.figma.com/mcp", "Not signed in", "Sign in"],
      true,
    ),
  ] {
    let row = row(&mut screen, id);
    assert!(says.iter().all(|says| row.contains(says)), "{id}: {row}");
    assert_eq!(is_on(&mut screen, id), is_switched_on, "{id}");
  }
  assert!(!row(&mut screen, "server-playwright").contains("tools"));

  screen.click("server-github");
  screen.settle();
  assert!(screen.shows("list_commits") && !screen.shows("fork_repository"));
  assert_eq!(screen.label("tools-server-github"), "Show all 18 tools");
  screen.click("tools-server-github");
  screen.settle();
  assert!(screen.shows("fork_repository"));
}

#[test]
fn servers_have_the_buttons_that_do_something_now() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  fails(&stage, POSTGRES, "The program has ended.", PRINTED, true);
  let mut screen = on(&stage);
  let ids = ["server-github", "server-postgres", "server-playwright", "server-figma"];
  for id in ids {
    screen.click(id);
  }
  screen.settle();
  let has = |screen: &Screen, press: &str| ids.map(|id| screen.is_there(&format!("{press}-{id}")));
  assert_eq!(has(&screen, "edit"), [true; 4]);
  assert_eq!(has(&screen, "remove"), [true; 4]);
  assert_eq!(has(&screen, "sign-out"), [true, false, false, false]);
  assert_eq!(has(&screen, "reconnect"), [true, true, false, true]);
  let (button, below) = (
    screen.bounds("reconnect-server-postgres"),
    screen.bounds("printed-server-postgres-copy"),
  );
  assert!(button.y < below.y, "that of a server that failed stands in its row");
}

#[test]
fn servers_are_switched_on_and_off() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  stage.forget_asked();
  let held = stage.holds(|ask| matches!(ask, Ask::Change(Change::SwitchServer { .. })));
  screen.click("switch-server-playwright");
  screen.click("switch-server-playwright");
  held.go();
  screen.settle();
  let turned = || {
    stage.asked(|ask| match ask {
      Ask::Change(Change::SwitchServer { server, on }) => Some((server.clone(), *on)),
      _ => None,
    })
  };
  assert_eq!(turned(), [(PLAYWRIGHT.to_owned(), true)]);
  assert!(is_on(&mut screen, "server-playwright"));
  assert!(row(&mut screen, "server-playwright").contains("Connecting"));
  stage.change(|world| world.connects(PLAYWRIGHT));
  screen.settle();
  assert!(row(&mut screen, "server-playwright").contains("4 tools"));

  screen.click("switch-server-playwright");
  screen.settle();
  assert!(!is_on(&mut screen, "server-playwright"));
  assert!(!row(&mut screen, "server-playwright").contains("tools"));

  let why = "The settings cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), why);
  screen.click("switch-server-github");
  screen.settle();
  assert!(is_on(&mut screen, "server-github") && screen.shows(why));
  stage.obeys();
  screen.click("switch-server-github");
  screen.settle();
  assert!(!is_on(&mut screen, "server-github") && !screen.shows(why));
}

#[test]
fn servers_that_failed_say_why_and_whether_they_are_tried_again() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  fails(
    &stage,
    POSTGRES,
    "The program has ended with the exit code 1.",
    PRINTED,
    true,
  );
  let mut screen = on(&stage);
  assert!(row(&mut screen, "server-postgres").contains("Can’t connect"));
  assert!(!screen.shows("exit code 1"));
  screen.click("server-postgres");
  screen.settle();
  assert!(screen.shows("The program has ended with the exit code 1. It is tried again by itself."));
  screen.click("printed-server-postgres-copy");
  assert_eq!(screen.copied().as_deref(), Some(PRINTED));

  let gone = "There is no program `uvx`. Check the command: it is a full path, or a name that is in the PATH.";
  fails(&stage, POSTGRES, gone, "", false);
  screen.settle();
  let says = "There is no program uvx. Check the command: it is a full path, or a name that is in the PATH. It waits \
              until you reconnect or change it.";
  assert!(screen.shows(says), "{}", screen.texts());
  assert!(!screen.is_there("printed-server-postgres-copy"));

  let nothing = "The server has nothing at this address (HTTP 404). Check it.";
  fails(&stage, GITHUB, nothing, "", false);
  screen.click("server-github");
  screen.settle();
  assert!(screen.shows(&format!("{nothing} It waits until you reconnect or change it.")));
  assert!(!screen.shows("What the server said"));
}

#[test]
fn servers_say_why_they_failed_until_it_is_known_how_the_next_try_goes() {
  let stage = Stage::drawn();
  let why = "The program has ended with the exit code 1.";
  fails(&stage, POSTGRES, why, PRINTED, true);
  let mut screen = on(&stage);
  screen.click("server-postgres");
  screen.settle();
  let now = |state: ServerState| stage.change(|world| world.server(POSTGRES, state));
  for _ in 0..2 {
    now(ServerState::Connecting);
    screen.settle();
    assert!(row(&mut screen, "server-postgres").contains("Connecting"));
    assert!(screen.shows(why) && !screen.shows("It is tried again by itself."));
    screen.click("printed-server-postgres-copy");
    assert_eq!(screen.copied().as_deref(), Some(PRINTED));
  }
  screen.picture("settings-mcp-servers-tried-again");
  let other = "The server does not answer.";
  fails(&stage, POSTGRES, other, "", false);
  screen.settle();
  assert!(screen.shows(other) && !screen.shows(why));
  assert!(!screen.is_there("printed-server-postgres-copy"));

  now(ServerState::Connecting);
  screen.settle();
  assert!(screen.shows(other));
  stage.change(|world| world.connects(POSTGRES));
  screen.settle();
  now(ServerState::Connecting);
  screen.settle();
  assert!(!screen.shows(other), "it has worked since");
}

#[test]
fn servers_say_which_tools_are_left_out_and_why() {
  let stage = Stage::drawn();
  let reasons = [
    "One tool is left out: its name or its arguments contain a locked value.",
    "3 tools are left out: their names have characters that nobody can see.",
  ];
  stage.change(|world| {
    let tools = world.tools[FIGMA].clone();
    let left_out = reasons.map(Told::said).into();
    world.server(POSTGRES, ServerState::Ready { tools, left_out });
  });
  let mut screen = on(&stage);
  screen.click("server-postgres");
  screen.settle();
  assert!(screen.shows("4 tools") && screen.shows(&reasons.join(" ")));
}

#[test]
fn servers_wait_for_the_browser_and_can_be_cancelled() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  let mut screen = on(&stage);
  let figma = SignInTo::Server(FIGMA.to_owned());
  screen.click("server-github");
  screen.click("sign-in-server-figma");
  screen.settle();
  assert_eq!(stage.shown(), [SIGN_IN_PAGE]);
  let says = row(&mut screen, "server-figma");
  assert!(
    says.contains("Waiting for your browser") && says.contains("Cancel"),
    "{says}"
  );
  screen.click("cancel-server-figma");
  screen.settle();
  assert!(screen.is_there("cancel-server-figma"), "a double click is one press");
  screen.wait(DOUBLE);
  screen.click("cancel-server-figma");
  screen.settle();
  let cancelled = |ask: &Ask| matches!(ask, Ask::CancelSignInToServer(server) if server == FIGMA).then_some(());
  assert_eq!(stage.asked(cancelled).len(), 1);
  assert!(row(&mut screen, "server-figma").contains("Not signed in"));
  assert!(!screen.shows("The sign-in was cancelled."));

  screen.wait(DOUBLE);
  screen.click("sign-in-server-figma");
  screen.settle();
  let why = "The sign-in at mcp.figma.com took longer than five minutes.";
  stage.sign_in_fails(&figma, why);
  screen.settle();
  assert!(row(&mut screen, "server-figma").contains("Not signed in") && !screen.shows(why));
  screen.click("server-figma");
  screen.settle();
  assert!(screen.shows(why));

  screen.click("sign-in-server-figma");
  screen.settle();
  assert!(!screen.shows(why));
  stage.signs_in(&figma);
  screen.settle();
  assert!(row(&mut screen, "server-figma").contains("4 tools"));
  assert!(screen.is_there("sign-out-server-figma"));
}

#[test]
fn servers_that_are_switched_off_can_still_be_waited_for_in_the_browser() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  screen.click("sign-in-server-figma");
  screen.click("switch-server-figma");
  screen.settle();
  assert!(!is_on(&mut screen, "server-figma"));
  assert!(row(&mut screen, "server-figma").contains("Waiting for your browser"));
  screen.click("cancel-server-figma");
  screen.settle();
  assert!(!row(&mut screen, "server-figma").contains("signed in"));
}

#[test]
fn servers_are_connected_anew_and_signed_out_of() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  let mut screen = on(&stage);
  screen.click("server-github");
  screen.settle();
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Reconnect(_)));
  screen.click("reconnect-server-github");
  screen.click("reconnect-server-github");
  screen.settle();
  held.go();
  screen.settle();
  assert_eq!(
    stage.asked(|ask| match ask {
      Ask::Reconnect(server) => Some(server.clone()),
      _ => None,
    }),
    [GITHUB]
  );
  assert!(row(&mut screen, "server-github").contains("Connecting"));

  // What takes long at the server keeps nobody from switching it off.
  let held = stage.holds(|ask| matches!(ask, Ask::SignOutOfServer(_)));
  screen.click("sign-out-server-github");
  screen.click("switch-server-github");
  screen.settle();
  assert!(!is_on(&mut screen, "server-github"));
  drop(held);
  screen.settle();
  assert!(!screen.is_there("sign-out-server-github"));
}

#[test]
fn servers_signed_out_of_no_longer_say_how_a_sign_in_ended() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let wants_more = || stage.change(|world| is_signed_in(world, FIGMA));
  wants_more();
  screen.click("server-figma");
  screen.click("sign-in-server-figma");
  screen.settle();
  let why = "mcp.figma.com now sends you to https://sign-in.example to sign in, where your client is not registered. If \
             that is right, sign out and enter the new client.";
  stage.sign_in_fails(&SignInTo::Server(FIGMA.to_owned()), why);
  screen.settle();
  assert!(screen.shows(why));
  screen.click("sign-out-server-figma");
  screen.settle();
  assert!(!screen.is_there("sign-out-server-figma") && !screen.shows(why));

  wants_more();
  screen.settle();
  screen.click("sign-in-server-figma");
  screen.settle();
  assert!(row(&mut screen, "server-figma").contains("Waiting for your browser"));
  let held = stage.holds_replies(|ask| matches!(ask, Ask::SignOutOfServer(_)));
  screen.click("sign-out-server-figma");
  screen.settle();
  assert!(!screen.shows("Waiting for your browser") && !screen.shows("The sign-in was cancelled."));
  held.go();
  screen.settle();
  assert!(row(&mut screen, "server-figma").contains("Not signed in"));
  assert!(!screen.shows("The sign-in was cancelled."));
}

#[test]
fn servers_say_in_their_row_what_was_refused() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  let mut screen = on(&stage);
  screen.click("server-github");
  let why = "The server does not take the sign-in back.";
  stage.refuses(|ask| matches!(ask, Ask::SignOutOfServer(_)), why);
  screen.click("sign-out-server-github");
  screen.settle();
  assert!(screen.shows(why) && screen.is_there("sign-out-server-github"));
  screen.click("reconnect-server-github");
  screen.settle();
  assert!(!screen.shows(why), "what is pressed next is another matter");
}

#[test]
fn servers_open_the_dialogs_for_adding_and_changing() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  screen.click("add-server");
  assert_eq!(dialog(&screen), Some(Dialog::Server { server: None }));
  screen.desk.dialogs.close_all();
  screen.settle();
  screen.click("server-postgres");
  screen.click("edit-server-postgres");
  let server = Some(POSTGRES.to_owned());
  assert_eq!(dialog(&screen), Some(Dialog::Server { server }));
}

#[test]
fn servers_are_removed_after_a_question() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  let mut screen = on(&stage);
  screen.click("server-github");
  screen.click("remove-server-github");
  screen.settle();
  let asks = screen.text("remove-server");
  for says in [
    "Remove this server?",
    "GitHub",
    "· api.githubcopilot.com",
    "18 tools",
    "Agents can no longer use its tools. Your sign-in to it is deleted from this computer.",
  ] {
    assert!(asks.contains(says), "“{says}” is not in “{asks}”");
  }
  assert_eq!(screen.focus().as_deref(), Some("cancel"));
  screen.key("Enter");
  screen.settle();
  assert!(dialog(&screen).is_none() && screen.is_there("server-github"));
  assert_eq!(screen.focus().as_deref(), Some("remove-server-github"));

  screen.key("Enter");
  screen.settle();
  let why = "The sign-in to GitHub cannot be removed, so the server stays as it is. Try again.";
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), why);
  screen.key("Shift+Tab");
  screen.key("Enter");
  screen.settle();
  assert!(screen.text("remove-server").contains(why));
  stage.obeys();
  screen.key("Enter");
  screen.settle();
  assert!(dialog(&screen).is_none() && !screen.is_there("server-github"));
  assert_eq!(stage.world(|world| world.settings.servers.len()), 3);
  let next = stage.world(|world| world.settings.servers[0].name.to_lowercase());
  assert_eq!(screen.focus(), Some(format!("server-{next}")));
}

#[test]
fn servers_give_the_focus_to_the_next_one_once_one_is_removed() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let servers: Vec<_> = stage.world(|world| {
    let servers = world.settings.servers.iter();
    servers.map(|server| server.name.to_lowercase()).collect()
  });
  let opens = |screen: &mut Screen, server: &str| {
    screen.click(&format!("server-{server}"));
    screen.settle();
  };
  let removes = |screen: &mut Screen, server: &str| {
    screen.click(&format!("remove-server-{server}"));
    screen.settle();
    screen.click("remove");
    screen.until("it is gone", |screen| {
      !screen.is_there(&format!("server-{server}")) && dialog(screen).is_none()
    });
    screen.settle();
  };
  opens(&mut screen, &servers[1]);
  opens(&mut screen, &servers[0]);
  removes(&mut screen, &servers[0]);
  assert_eq!(screen.focus(), Some(format!("remove-server-{}", servers[1])));
  screen.key("Enter");
  screen.settle();
  screen.click("remove");
  screen.until("the question has closed", |screen| dialog(screen).is_none());
  screen.settle();
  assert_eq!(screen.focus(), Some(format!("server-{}", servers[2])), "it is closed");
  let last = servers.last().unwrap();
  opens(&mut screen, last);
  removes(&mut screen, last);
  assert_eq!(screen.focus().as_deref(), Some("add-server"));
}

#[test]
fn servers_say_what_goes_with_them() {
  let stage = Stage::drawn();
  signs_in_to_github(&stage);
  let locked = |name: &str| Field {
    name: name.to_owned(),
    value: Value::Locked(format!("server/{name}")),
  };
  let mut screen = on(&stage);
  let mut says = |change: &dyn Fn(&mut World), server: &str| {
    stage.change(|world| change(world));
    screen.desk.dialogs.open(Dialog::RemoveServer {
      server: server.to_owned(),
    });
    screen.settle();
    let text = screen.text("remove-server");
    let (_, says) = text.split_once(NO_LONGER).unwrap();
    says.split("Remove").next().unwrap().trim().to_owned()
  };
  assert_eq!(says(&|_| {}, POSTGRES), "");
  let one = |world: &mut World| {
    let ServerPlace::Program { environment, .. } = place(world, POSTGRES) else {
      panic!("it is a program");
    };
    *environment = vec![locked("DATABASE_URI")];
  };
  assert_eq!(says(&one, POSTGRES), "Its locked value is deleted from this computer.");
  let two = |world: &mut World| {
    let ServerPlace::Web { headers, client, .. } = place(world, FIGMA) else {
      panic!("it is on the web");
    };
    *headers = vec![locked("X-Team")];
    *client = Some(Client {
      id: "simpleharness".to_owned(),
      secret: Some("server/secret".to_owned()),
      scopes: Vec::new(),
    });
  };
  assert_eq!(says(&two, FIGMA), "Its locked values are deleted from this computer.");
  let both = |world: &mut World| is_signed_in(world, FIGMA);
  assert_eq!(
    says(&both, FIGMA),
    "Your sign-in to it and its locked values are deleted from this computer."
  );
  let shared = |world: &mut World| {
    let same = on_the_web("GitHub at work", "https://api.githubcopilot.com/mcp/");
    add(world, same, ServerState::Connecting);
  };
  assert_eq!(says(&shared, GITHUB), "", "another server keeps the sign-in");
}

#[test]
fn servers_removed_elsewhere_close_the_question() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  screen.click("server-postgres");
  screen.click("remove-server-postgres");
  screen.settle();
  assert!(screen.is_there("remove-server"));
  stage.change(|world| {
    world.settings.servers.retain(|server| server.name != POSTGRES);
    world.servers.retain(|server| server.name != POSTGRES);
  });
  screen.settle();
  assert!(dialog(&screen).is_none() && !screen.is_there("server-postgres"));
}

#[test]
fn servers_leave_no_failed_sign_in_to_the_next_of_their_name() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let why = "The sign-in at mcp.figma.com was refused.";
  screen.click("sign-in-server-figma");
  screen.settle();
  stage.sign_in_fails(&SignInTo::Server(FIGMA.to_owned()), why);
  screen.click("server-figma");
  screen.settle();
  assert!(screen.shows(why));
  screen.click("remove-server-figma");
  screen.settle();
  screen.click("remove");
  screen.settle();
  assert!(!screen.is_there("server-figma"));
  stage.change(|world| {
    add(
      world,
      on_the_web(FIGMA, "https://mcp.figma.com/mcp"),
      ServerState::NeedsSignIn,
    );
  });
  screen.settle();
  screen.click("server-figma");
  screen.settle();
  assert!(screen.is_there("edit-server-figma") && !screen.shows(why));
}

#[test]
fn servers_none_leave_what_is_built_in() {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.settings.servers.clear();
    world.servers.clear();
  });
  let mut screen = on(&stage);
  assert!(screen.shows("No servers yet.") && screen.shows("30 tools, always on"));
  for (group, tool) in [
    ("Don’t ask", "read_file"),
    ("Ask in Workspace read", "apply_patch"),
    ("Ask except in Autopilot", "run_command"),
  ] {
    assert!(screen.shows(group) && screen.shows(tool), "{group}: {tool}");
  }

  stage.change(|world| {
    add(
      world,
      on_the_web("Sentry", "https://mcp.sentry.dev/mcp"),
      ServerState::Connecting,
    )
  });
  screen.settle();
  assert!(screen.is_there("server-sentry") && !screen.shows("No servers yet."));
}

#[test]
fn servers_built_in_tools_go_by_the_programs_switch() {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.settings.servers.clear();
    world.servers.clear();
  });
  let mut screen = on(&stage);
  assert!(screen.shows("29 tools, always on") && !screen.shows("computer"));
  stage.change(|world| world.settings.general.programs = true);
  screen.settle();
  assert!(screen.shows("30 tools, always on") && screen.shows("computer"));
}

#[test]
fn servers_that_change_render_only_their_row() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  screen.click("server-github");
  let of = |renders: &std::collections::BTreeMap<&'static str, usize>, name: &str| {
    let of = renders.iter().filter(|(component, _)| {
      let component = component.rsplit("::").next();
      component == Some(name)
    });
    of.map(|(_, times)| times).sum::<usize>()
  };
  let renders = screen.renders(|screen| {
    fails(&stage, POSTGRES, "The program has ended.", PRINTED, true);
    screen.settle();
  });
  assert!(screen.shows("Can’t connect"));
  for (component, times) in [("ServersPage", 0), ("ServersCard", 0), ("ServerLine", 1), ("Server", 1)] {
    assert_eq!(of(&renders, component), times, "{component}: {renders:?}");
  }
}

#[test]
fn servers_stay_open_when_one_before_them_goes() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  screen.click("server-postgres");
  screen.settle();
  stage.change(|world| {
    world.settings.servers.remove(0);
    world.servers.remove(0);
  });
  screen.settle();
  assert_eq!(screen.said("server-postgres", "a11y_expanded").as_deref(), Some("true"));
  assert!(screen.shows("list_schemas"));
}

#[test]
fn servers_fit_with_names_and_addresses_that_are_long_or_strange() {
  let stage = Stage::drawn();
  let long = "The timetables of all harbours ".repeat(7).trim().to_owned();
  let strange = "read\u{202e}elif\nof all".to_owned();
  stage.change(|world| {
    let address = format!("https://{}.example.com:8443/mcp", "timetables-".repeat(21));
    add(world, on_the_web(&long, &address), ServerState::NeedsSignIn);
    add(
      world,
      on_the_web("שעות המעבורת", "https://xn--4dbrk0ce.example/mcp"),
      ServerState::Connecting,
    );
    let mut server = on_the_web(&strange, "https://example.com/mcp");
    server.place = ServerPlace::Program {
      command: "py".to_owned(),
      arguments: vec!["-c".to_owned(), format!("print(1)\n{}", "print('a')\n".repeat(400))],
      folder: None,
      environment: Vec::new(),
    };
    add(world, server, ServerState::Connecting);
    for many in 0..100 {
      let name = format!("Harbour {many}");
      add(
        world,
        on_the_web(&name, "https://example.com/mcp"),
        ServerState::Connecting,
      );
    }
  });
  for width in [396, 800] {
    let mut screen = Screen::of(&stage, (width, 9000), page);
    screen.settle();
    assert!(screen.is_there("server-harbour 99"), "{width}");
    for name in [&long, &strange] {
      screen.click(&format!("server-{}", name.to_lowercase()));
    }
    screen.settle();
    assert!(screen.shows("read\\u{202E}elif") && !screen.texts().contains('\u{202e}'));
    let out: Vec<_> = ["add-server", "switch-server-github", "switch-server-harbour 99"]
      .into_iter()
      .filter(|id| {
        let bounds = screen.bounds(id);
        bounds.x < 0.0 || bounds.x + bounds.width > width as f32
      })
      .collect();
    assert!(out.is_empty(), "{width}: {out:?}");
  }

  let mut screen = on(&stage);
  for server in [&long, &strange] {
    screen.desk.dialogs.open(Dialog::RemoveServer {
      server: (*server).clone(),
    });
    screen.settle();
    assert_eq!(screen.sticks_out_of("remove-server"), [""; 0]);
    assert!(!screen.text("remove-server").contains('\u{202e}'));
  }
}

#[test]
fn servers_need_only_the_keyboard() {
  let stage = Stage::drawn();
  let mut screen = Screen::of(&stage, (800, 900), page);
  screen.settle();
  let goes = |screen: &mut Screen, keys: &[&str], to: &str| {
    keys.iter().for_each(|key| screen.key(key));
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(to), "{keys:?}");
  };
  goes(&mut screen, &["Tab"], "add-server");
  goes(&mut screen, &["Tab"], "server-github");
  goes(&mut screen, &["Tab"], "switch-server-github");
  goes(&mut screen, &["Tab", "Enter"], "server-postgres");
  for id in ["switch", "edit", "reconnect", "remove"] {
    goes(&mut screen, &["Tab"], &format!("{id}-server-postgres"));
  }
  for id in [
    "server-playwright",
    "switch-server-playwright",
    "server-figma",
    "sign-in-server-figma",
  ] {
    goes(&mut screen, &["Tab"], id);
  }
  goes(&mut screen, &["Enter"], "server-figma");
  goes(&mut screen, &["Tab"], "cancel-server-figma");
  goes(&mut screen, &["Space"], "sign-in-server-figma");
  goes(&mut screen, &["Tab"], "switch-server-figma");
  screen.key("Space");
  screen.settle();
  assert!(!is_on(&mut screen, "server-figma"));
}

#[test]
fn servers_are_not_switched_off_by_a_second_enter_after_reconnect() {
  let stage = Stage::drawn();
  fails(&stage, POSTGRES, "The server has ended.", "", false);
  let mut screen = on(&stage);
  while screen.focus().as_deref() != Some("reconnect-server-postgres") {
    screen.key("Tab");
  }
  screen.key("Enter");
  stage.change(|world| world.server(POSTGRES, ServerState::Connecting));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("server-postgres"));
  fails(&stage, POSTGRES, "The server has ended.", "", false);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("reconnect-server-postgres"));
  screen.key("Enter");
  stage.change(|world| world.server(POSTGRES, ServerState::Connecting));
  screen.settle();
  screen.key("Enter");
  screen.settle();
  assert!(is_on(&mut screen, "server-postgres"));
}
