mod arrival_times;
mod states;

use std::fs;
use std::path::Path;

use simpleharness::known::SignInTo;
use simpleharness::place::{Dialog, Page, Pane, Place};
use simpleharness::web::Missing;
use simpleharness_link::settings::Project;
use simpleharness_link::turn::FailureKind;
use url::Url;

use self::arrival_times::arrival_times;
use crate::support::conversation::Conversation;
use crate::support::scene::{
  self, CLAUDE, CSV, FERRY_TIMES, Far, NORTHWIND, NOTES_SITE, PHOTO_SORTER, ROUTES, TEAM, csv, csv_server_runs,
};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::Stage;
use crate::{accounts, agents, browser, panes, server_form, servers};

const SIDE_PANE: [&str; 15] = [
  "details",
  "background-tasks-open",
  "servers-menu",
  "details-states",
  "changes-open",
  "file-open",
  "helper-open",
  "changes-many-files",
  "helper-finished",
  "changes-open-narrow",
  "context-numbers",
  "browser-open",
  "browser-new-page",
  "browser-page-not-reached",
  "browser-narrow",
];
const SETTINGS: [&str; 29] = [
  "settings-general",
  "settings-agents",
  "settings-mcp-servers",
  "settings-project",
  "settings-mcp-servers-failed",
  "settings-mcp-servers-empty",
  "settings-project-new",
  "settings-agents-first-start",
  "add-server",
  "add-server-connecting",
  "add-server-refused",
  "add-server-on-this-computer",
  "add-server-more-options",
  "edit-server",
  "add-account",
  "add-account-with-a-key",
  "add-account-waiting",
  "add-account-failed",
  "add-account-key-refused",
  "add-another-api",
  "agents-account-menu",
  "replace-account-key",
  "add-another-api-not-reached",
  "edit-api",
  "add-account-choosing-an-agent",
  "agents-account-renaming",
  "remove-account",
  "settings-mcp-servers-signing-in",
  "remove-server",
];
const NARROW: (u32, u32) = (1180, 760);
/// What stands in something that scrolls is not seen from outside of it, and has an entry of its own.
const PARTS: [&str; 12] = [
  "page",
  "place-of-sidebar",
  "place-of-details",
  "place-of-panes",
  "settings-page",
  "add-account",
  "add-api",
  "edit-api",
  "key-of",
  "remove-account",
  "server-form",
  "remove-server",
];

fn sources(path: &Path) -> String {
  if !path.is_dir() {
    return fs::read_to_string(path).unwrap();
  }
  let inside = fs::read_dir(path).unwrap();
  inside.map(|entry| sources(&entry.unwrap().path())).collect()
}

#[test]
fn drawn_rest_each_frame_has_one_picture_of_ours() {
  let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/all");
  let own = sources(&tests.join("drawn_rest.rs")) + &sources(&tests.join("drawn_rest"));
  let all = sources(&tests);
  let is_right = |name: &str| {
    let here = own.matches(&format!(", \"{name}\");")).count();
    here == 1 && !all.contains(&format!(".picture(\"{name}\")"))
  };
  let wrong: Vec<_> = SIDE_PANE
    .into_iter()
    .chain(SETTINGS)
    .filter(|name| !is_right(name))
    .collect();
  assert!(wrong.is_empty(), "nothing shows them, or more than one test: {wrong:?}");
}

#[track_caller]
fn looks(screen: &mut Screen<'_>, name: &str) {
  looks_at(screen, SIZE, name);
}

#[track_caller]
fn looks_at(screen: &mut Screen<'_>, drawn: (u32, u32), name: &str) {
  for (size, name) in [
    (drawn, name.to_owned()),
    ((900, 600), format!("{name}-900")),
    ((2560, 1440), format!("{name}-2560")),
  ] {
    takes(screen, size, &name);
    let there: Vec<_> = PARTS.into_iter().filter(|part| screen.is_there(part)).collect();
    for part in there {
      assert_eq!(screen.sticks_out_of(part), [""; 0], "{part} of {name}");
    }
  }
  screen.resize(drawn.0, drawn.1);
  screen.settle();
}

fn takes(screen: &mut Screen<'_>, size: (u32, u32), name: &str) {
  screen.resize(size.0, size.1);
  screen.settle();
  screen.picture(name);
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn click(screen: &mut Screen<'_>, id: &str) {
  screen.click(id);
  screen.settle();
}

#[test]
fn drawn_rest_the_details() {
  let stage = stage_with(csv_server_runs());
  let mut screen = opened(&stage);
  looks(&mut screen, "details");
  click(&mut screen, "context");
  screen.leave();
  looks(&mut screen, "context-numbers");

  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  click(&mut screen, "title-bar-details");
  click(&mut screen, "under-box-tools");
  screen.leave();
  looks(&mut screen, "servers-menu");
}

fn presses(screen: &mut Screen<'_>, step: &str) {
  let is_step = |id: &String| !id["step-".len()..].trim_end_matches("-more").contains('-');
  let mut found = None;
  screen.until(&format!("a step says “{step}”"), |screen| {
    let mut steps = screen.ids("step-").into_iter().filter(is_step);
    found = steps.find(|id| screen.text(id).contains(step));
    found.is_some()
  });
  screen.click(&found.unwrap());
  screen.settle();
}

#[test]
fn drawn_rest_the_panes() {
  let shows = |chat: Conversation, size: (u32, u32), opens: &dyn Fn(&mut Screen<'_>), name: &str| {
    let stage = stage_with(chat);
    let mut screen = Screen::on(&stage);
    screen.resize(size.0, size.1);
    screen.open(CSV);
    screen.settle();
    opens(&mut screen);
    screen.leave();
    screen.awaits_id("place-of-panes");
    looks_at(&mut screen, size, name);
  };
  let changes = |screen: &mut Screen<'_>| {
    screen.desk.side.open(Pane::Changes { file: None });
    screen.settle();
  };
  let reads = |screen: &mut Screen<'_>| {
    presses(screen, "3 files");
    screen.desk.side.open(panes::file(panes::CSV_RS));
    screen.settle();
  };
  shows(csv(Far::Fixed), SIZE, &changes, "changes-open");
  shows(csv(Far::Fixed), NARROW, &changes, "changes-open-narrow");
  shows(csv(Far::Passed), SIZE, &reads, "file-open");
  let step = |says: &'static str| move |screen: &mut Screen<'_>| presses(screen, says);
  shows(csv(Far::Delegated), SIZE, &step("Delegating"), "helper-open");
  shows(csv(Far::Fixed), SIZE, &step("Delegated"), "helper-finished");
  let tasks = step("Starts the server");
  shows(csv_server_runs(), SIZE, &tasks, "background-tasks-open");
  let several = |screen: &mut Screen<'_>| {
    let paths = ["src/import/arrivals_and_departures.rs", panes::CSV_RS];
    let files = paths.map(panes::file);
    let [changes, tasks] = [Pane::Changes { file: None }, Pane::Tasks { task: None }];
    for pane in [changes.clone(), tasks].into_iter().chain(files).chain([changes]) {
      screen.desk.side.open(pane);
    }
    screen.settle();
  };
  shows(csv_server_runs(), SIZE, &several, "side-pane-several-tabs");
  let empty = |screen: &mut Screen<'_>| click(screen, "title-bar-panes");
  shows(csv_server_runs(), SIZE, &empty, "side-pane-empty");

  let mut world = scene::world_with(arrival_times());
  let other = world.chats.iter_mut().find(|chat| chat.listed.id == ROUTES);
  other.unwrap().listed.title = "Last CSV row missing".to_owned();
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  presses(&mut screen, "14 files");
  screen.leave();
  looks(&mut screen, "changes-many-files");
}

/// Without the agents, who are not in these pages yet.
#[test]
fn drawn_rest_the_browser() {
  let stage = stage_with(csv_server_runs());
  let mut screen = opened(&stage);
  let opens = |screen: &mut Screen<'_>, address: &str, title: &str| {
    screen.desk.show_beside(&Url::parse(address).unwrap());
    stage.web().last().is_called(title);
    stage.web().last().can_go(true, false);
    screen.settle();
  };
  opens(&mut screen, "http://localhost:8080", "Ferry times");
  looks(&mut screen, "browser-open");
  stage.web().last().is_missing(Missing::NoAnswer);
  looks(&mut screen, "browser-page-not-reached");
  stage.web().last().has_come();
  browser::adds_a_page(&mut screen);
  looks(&mut screen, "browser-new-page");
  for (address, title) in [
    (
      "https://north-harbours.example/timetable",
      "Harbour and Skerry Island, timetable",
    ),
    ("https://harbour-office.example/berths", "Berths in January"),
    ("https://docs.rs/csv", "csv - Rust"),
    ("https://parcels.north-harbours.example", "Parcels"),
  ] {
    opens(&mut screen, address, title);
  }
  looks_at(&mut screen, NARROW, "browser-narrow");
}

fn at_page(stage: &Stage, page: Page) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(page));
  screen.settle();
  screen
}

#[test]
fn drawn_rest_the_settings_of_the_window_and_of_projects() {
  let stage = Stage::drawn();
  looks(&mut at_page(&stage, Page::General), "settings-general");
  let of = |folder: &str| Page::Project(folder.to_owned());
  looks(&mut at_page(&stage, of(FERRY_TIMES)), "settings-project");
  looks(&mut at_page(&stage, of(NOTES_SITE)), "settings-project-new");
}

#[test]
fn drawn_rest_the_agents() {
  let stage = agents::as_drawn();
  looks(&mut agents::on(&stage), "settings-agents");

  let mut screen = agents::on(&stage);
  agents::opens_the_menu(&mut screen, TEAM);
  screen.hover(&format!("key-{TEAM}"));
  looks(&mut screen, "agents-account-menu");

  let mut screen = agents::on(&stage);
  agents::opens_the_menu(&mut screen, NORTHWIND);
  click(&mut screen, &format!("rename-{NORTHWIND}"));
  screen.leave();
  looks(&mut screen, "agents-account-renaming");

  let mut screen = agents::on(&stage);
  agents::opens_the_menu(&mut screen, CLAUDE);
  click(&mut screen, &format!("remove-{CLAUDE}"));
  screen.awaits("Remove this account?");
  screen.leave();
  looks(&mut screen, "remove-account");

  let stage = Stage::new();
  stage.change(|world| {
    let project = |folder: &str| Project {
      folder: folder.to_owned(),
      ..Project::default()
    };
    world.settings.projects = [FERRY_TIMES, PHOTO_SORTER, NOTES_SITE].map(project).into();
    agents::stands(world, "claude-code", Err(agents::signed_out()));
    agents::stands(world, "codex", Err(agents::not_installed()));
  });
  looks(&mut agents::on(&stage), "settings-agents-first-start");
}

fn freelance(stage: &Stage) -> Screen<'_> {
  let mut screen = accounts::drawn(stage, Dialog::AddAccount { agent: None });
  accounts::types(&mut screen, "account-name", "Freelance");
  screen.leave();
  screen
}

#[test]
fn drawn_rest_accounts_with_a_sign_in() {
  let stage = agents::as_drawn();
  looks(&mut freelance(&stage), "add-account");

  let mut screen = freelance(&stage);
  click(&mut screen, "account-add");
  screen.leave();
  looks(&mut screen, "add-account-waiting");
  stage.sign_in_fails(
    &SignInTo::Account(accounts::newest(&stage).id),
    "Claude Code did not finish its sign-in: the page was closed.",
  );
  screen.awaits_id("account-refused");
  looks(&mut screen, "add-account-failed");
}

fn northwind(stage: &Stage) -> Screen<'_> {
  let mut screen = accounts::drawn(stage, accounts::add_to("DeepSeek"));
  accounts::types(&mut screen, "account-name", "Northwind client");
  accounts::types(&mut screen, "account-key", accounts::KEY);
  screen.leave();
  screen
}

#[test]
fn drawn_rest_accounts_with_a_key() {
  let stage = agents::as_drawn();
  let mut screen = accounts::drawn(&stage, accounts::add_to("DeepSeek"));
  click(&mut screen, "account-agent");
  screen.hover("add-to-DeepSeek");
  looks(&mut screen, "add-account-choosing-an-agent");

  looks(&mut northwind(&stage), "add-account-with-a-key");

  let mut screen = accounts::drawn(&stage, accounts::key_of(TEAM));
  accounts::types(&mut screen, "key", accounts::KEY);
  screen.leave();
  looks(&mut screen, "replace-account-key");

  let sentence = "DeepSeek does not accept the key (401).";
  accounts::new_ones_are(&stage, FailureKind::KeyRefused, sentence);
  let mut screen = northwind(&stage);
  click(&mut screen, "account-add");
  screen.awaits("Is all of it there?");
  screen.leave();
  looks(&mut screen, "add-account-key-refused");
}

#[test]
fn drawn_rest_accounts_with_another_api() {
  let stage = accounts::drawn_without_ollama();
  let mut screen = accounts::drawn(&stage, Dialog::AddApi);
  accounts::has_an_api_filled_in(&mut screen);
  screen.leave();
  looks(&mut screen, "add-another-api");

  accounts::new_ones_are(&stage, FailureKind::Other, accounts::NO_ANSWER);
  click(&mut screen, "account-add");
  screen.awaits(accounts::NO_ANSWER);
  screen.leave();
  looks(&mut screen, "add-another-api-not-reached");

  let stage = agents::as_drawn();
  let mut screen = accounts::drawn(&stage, accounts::edit("OpenRouter"));
  click(&mut screen, "api-sees");
  accounts::types(&mut screen, "api-address", "https://eu.openrouter.ai/api/v1");
  screen.leave();
  looks(&mut screen, "edit-api");
}

#[test]
fn drawn_rest_the_servers() {
  let stage = Stage::drawn();
  servers::signs_in_to_github(&stage);
  let mut screen = servers::on(&stage);
  click(&mut screen, "server-github");
  screen.leave();
  looks(&mut screen, "settings-mcp-servers");

  click(&mut screen, "remove-server-github");
  screen.leave();
  looks(&mut screen, "remove-server");

  let mut screen = servers::on(&stage);
  click(&mut screen, "server-github");
  click(&mut screen, "sign-in-server-figma");
  screen.leave();
  looks(&mut screen, "settings-mcp-servers-signing-in");

  let why = "The program has ended with the exit code 1.";
  servers::fails(&stage, "Postgres", why, servers::PRINTED, true);
  let mut screen = servers::on(&stage);
  click(&mut screen, "server-postgres");
  screen.leave();
  looks(&mut screen, "settings-mcp-servers-failed");

  let stage = Stage::drawn();
  stage.change(|world| {
    world.settings.servers.clear();
    world.servers.clear();
  });
  looks(&mut servers::on(&stage), "settings-mcp-servers-empty");
}

fn dialog_of<'s>(stage: &'s Stage, server: Option<&str>) -> Screen<'s> {
  servers::signs_in_to_github(stage);
  let mut screen = servers::on(stage);
  click(&mut screen, "server-github");
  let server = server.map(str::to_owned);
  screen.desk.dialogs.open(Dialog::Server { server });
  screen.settle();
  screen
}

#[test]
fn drawn_rest_the_dialog_of_a_server() {
  let stage = Stage::drawn();
  let mut screen = dialog_of(&stage, None);
  server_form::fills_in_sentry(&mut screen);
  screen.leave();
  looks(&mut screen, "add-server");
  server_form::clicks(&mut screen, "server-save");
  screen.leave();
  looks(&mut screen, "add-server-connecting");
  server_form::fails(&stage, "Sentry", server_form::unauthorized());
  screen.awaits("refused this value");
  screen.leave();
  looks(&mut screen, "add-server-refused");

  let stage = Stage::drawn();
  let mut screen = dialog_of(&stage, None);
  server_form::fills_in_grafana(&mut screen);
  screen.leave();
  looks(&mut screen, "add-server-on-this-computer");

  let stage = Stage::drawn();
  let mut screen = dialog_of(&stage, None);
  server_form::has_all_options(&mut screen);
  looks(&mut screen, "add-server-more-options");

  let stage = server_form::postgres_as_drawn();
  let mut screen = dialog_of(&stage, Some("Postgres"));
  screen.leave();
  looks(&mut screen, "edit-server");
}
