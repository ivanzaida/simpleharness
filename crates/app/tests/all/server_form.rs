use std::time::Duration;

use simpleharness::known::SignInTo;
use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::server::{Client, Field, Server, ServerPlace, ServerState, ServerStatus, Value};
use simpleharness_link::settings::{Change, ServerForm};
use simpleharness_link::told;
use simpleharness_link::told::Told;

use crate::servers::PRINTED;
use crate::support::screen::Screen;
use crate::support::stage::{Reach, SIGN_IN_PAGE, Stage};

const TOKEN: &str = "a-token-that-is-no-key";
const OTHER: &str = "one-more-of-these";
const SITE: &str = "https://mcp.sentry.dev/mcp";
const SECOND: Duration = Duration::from_secs(1);
const LESS: Duration = Duration::from_millis(999);
const AUTHORIZATION: &str = "value-header-1";

fn opens<'s>(stage: &'s Stage, server: Option<&str>) -> Screen<'s> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::Servers));
  let server = server.map(str::to_owned);
  screen.desk.dialogs.open(Dialog::Server { server });
  screen.settle();
  assert!(is_open(&screen));
  screen
}

fn is_open(screen: &Screen) -> bool {
  let open = screen.desk.dialogs.all().get_untracked();
  let is_open = open
    .iter()
    .any(|opened| matches!(opened.dialog(), Dialog::Server { .. }));
  assert_eq!(screen.is_there("server-form"), is_open);
  is_open
}

#[track_caller]
fn closes(screen: &mut Screen) {
  // Between two turns the dialog can be closed and still be drawn.
  screen.until("the dialog is closed", |screen| !screen.is_there("server-form"));
  assert!(!is_open(screen));
}

#[track_caller]
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char: char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  screen.text(id).replace(is_symbol, "").trim().to_owned()
}

#[track_caller]
pub fn clicks(screen: &mut Screen, id: &str) {
  for down in [200.0, -200.0] {
    for _ in 0..40 {
      if screen.in_view(id) {
        screen.click(id);
        screen.settle();
        return;
      }
      screen.scroll("server-form", down);
    }
  }
  panic!("{id} is nowhere in the dialog");
}

#[track_caller]
fn types(screen: &mut Screen, id: &str, text: &str) {
  clicks(screen, id);
  screen.key("Ctrl+A");
  match text {
    "" => screen.key("Delete"),
    text => screen.write(text),
  }
  screen.settle();
}

fn adds(screen: &mut Screen, id: &str, name: &str, value: &str, is_locked: bool) {
  let list = match id.starts_with("header") {
    true => "add-headers",
    false => "add-variables",
  };
  clicks(screen, list);
  assert_eq!(screen.focus(), Some(format!("name-{id}")));
  screen.write(name);
  types(screen, &format!("value-{id}"), value);
  if is_locked {
    clicks(screen, &format!("lock-{id}"));
  }
}

pub fn fills_in_sentry(screen: &mut Screen) {
  types(screen, "server-name", "Sentry");
  types(screen, "server-address", SITE);
  adds(screen, "header-1", "Authorization", TOKEN, true);
  adds(screen, "header-2", "X-Sentry-Org", "ferry-times", false);
}

pub fn fills_in_grafana(screen: &mut Screen) {
  types(screen, "server-name", "Grafana");
  clicks(screen, "server-runs-segment-2");
  types(screen, "server-command", "uvx mcp-grafana");
  adds(screen, "variable-1", "GRAFANA_SERVICE_ACCOUNT_TOKEN", TOKEN, true);
  adds(screen, "variable-2", "GRAFANA_URL", "http://localhost:3000", false);
}

fn tries_sentry(stage: &Stage) -> Screen<'_> {
  let mut screen = opens(stage, None);
  fills_in_sentry(&mut screen);
  clicks(&mut screen, "server-save");
  screen
}

pub fn fails(stage: &Stage, server: &str, why: Told) {
  let failed = ServerState::Failed {
    why,
    output: String::new(),
    again: true,
  };
  stage.change(|world| world.server(server, failed));
}

/// As the runner says it of Sentry with the two headers that are drawn: it names all of them.
pub fn unauthorized() -> Told {
  refused(&["Authorization", "X-Sentry-Org"])
}

fn refused(headers: &[&str]) -> Told {
  match headers {
    &[header] => told!("server.refused_with_header", code = "401", header),
    several => told!(
      "server.refused_with_headers",
      code = "401",
      headers = several.join("`, `")
    ),
  }
}

fn asked(stage: &Stage) -> Vec<String> {
  stage.asked(|ask| {
    Some(match ask {
      Ask::Change(Change::AddServer(form)) => format!("add {}", form.server.name),
      Ask::Change(Change::ChangeServer { server, form }) => format!("change {server} to {}", form.server.name),
      Ask::Change(Change::RemoveServer(server)) => format!("remove {server}"),
      Ask::Reconnect(server) => format!("reconnect {server}"),
      Ask::SignInToServer(server) => format!("sign in to {server}"),
      _ => return None,
    })
  })
}

fn sent(stage: &Stage) -> ServerForm {
  let mut forms = stage.asked(|ask| match ask {
    Ask::Change(Change::AddServer(form) | Change::ChangeServer { form, .. }) => Some(form.clone()),
    _ => None,
  });
  forms.pop().expect("a server was sent")
}

fn values(form: &ServerForm) -> Vec<(String, String)> {
  let fields = match &form.server.place {
    ServerPlace::Web { headers, .. } => headers,
    ServerPlace::Program { environment, .. } => environment,
  };
  let value = |value: &Value| match value {
    Value::Open(text) => format!("open {text}"),
    Value::Locked(name) => match form.typed.get(name) {
      Some(typed) => format!("typed {}", typed.reveal()),
      None => format!("kept {name}"),
    },
  };
  fields
    .iter()
    .map(|field| (field.name.clone(), value(&field.value)))
    .collect()
}

fn pair(name: &str, value: &str) -> (String, String) {
  (name.to_owned(), value.to_owned())
}

fn servers(stage: &Stage) -> Vec<String> {
  stage.world(|world| {
    world
      .settings
      .servers
      .iter()
      .map(|server| server.name.clone())
      .collect()
  })
}

pub fn postgres_as_drawn() -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| {
    let postgres = world
      .settings
      .servers
      .iter_mut()
      .find(|server| server.name == "Postgres");
    if let Some(ServerPlace::Program { environment, .. }) = postgres.map(|server| &mut server.place) {
      *environment = vec![
        Field {
          name: "DATABASE_URI".to_owned(),
          value: Value::Locked("server/postgres".to_owned()),
        },
        Field {
          name: "PGAPPNAME".to_owned(),
          value: Value::Open("simpleharness".to_owned()),
        },
      ];
    }
  });
  stage
}

fn with(server: Server) -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.servers.push(ServerStatus {
      name: server.name.clone(),
      state: ServerState::Connecting,
      signed_in: false,
    });
    world.settings.servers.push(server);
  });
  stage
}

fn sentry(headers: Vec<Field>, client: Option<Client>) -> Server {
  Server {
    name: "Sentry".to_owned(),
    on: true,
    place: ServerPlace::Web {
      url: SITE.parse().unwrap(),
      headers,
      client,
    },
    timeout: Duration::from_millis(90_500),
  }
}

fn locked(name: &str, kept: &str) -> Field {
  Field {
    name: name.to_owned(),
    value: Value::Locked(kept.to_owned()),
  }
}

fn client() -> Client {
  Client {
    id: "simpleharness".to_owned(),
    secret: Some("server/secret".to_owned()),
    scopes: vec!["tickets:read".to_owned(), "tickets:write".to_owned()],
  }
}

#[test]
fn server_form_adds_one_on_the_web_and_closes_when_it_is_connected() {
  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  assert_eq!(asked(&stage), ["add Sentry"]);
  let form = sent(&stage);
  let ServerPlace::Web { url, client, .. } = &form.server.place else {
    panic!("{form:?}");
  };
  assert_eq!((url.as_str(), client), (SITE, &None));
  assert_eq!((form.server.on, form.server.timeout), (true, Duration::from_secs(60)));
  assert_eq!(
    values(&form),
    [
      pair("Authorization", &format!("typed {TOKEN}")),
      pair("X-Sentry-Org", "open ferry-times"),
    ]
  );
  assert_eq!(says(&screen, "server-save"), "Connecting");
  assert!(servers(&stage).contains(&"Sentry".to_owned()));
  screen.wait(10 * SECOND);
  assert!(is_open(&screen));
  stage.change(|world| world.connects("Sentry"));
  closes(&mut screen);
  screen.settle();
  assert_eq!(asked(&stage), ["add Sentry"]);
}

#[test]
fn server_form_adds_one_with_a_client_that_was_registered() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  types(&mut screen, "server-name", "  Sentry ");
  types(&mut screen, "server-address", SITE);
  clicks(&mut screen, "server-more");
  types(&mut screen, "server-client-id", "simpleharness");
  types(&mut screen, "value-client-secret", TOKEN);
  types(&mut screen, "server-scopes", " tickets:read   tickets:write ");
  types(&mut screen, "server-time", "2 seconds");
  clicks(&mut screen, "server-save");
  let form = sent(&stage);
  assert_eq!(form.server.name, "Sentry");
  assert_eq!(form.server.timeout, 2 * SECOND);
  let ServerPlace::Web { client: Some(own), .. } = &form.server.place else {
    panic!("{form:?}");
  };
  assert_eq!((&own.id, &own.scopes), (&client().id, &client().scopes));
  let secret = own.secret.as_ref().and_then(|name| form.typed.get(name));
  assert_eq!(secret.map(|typed| typed.reveal()), Some(TOKEN));
}

#[test]
fn server_form_adds_one_on_this_computer() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_grafana(&mut screen);
  types(
    &mut screen,
    "server-command",
    r#""C:\Program Files\uv\uvx.exe" mcp-grafana --log "a b""#,
  );
  types(&mut screen, "server-folder", r"E:\code");
  clicks(&mut screen, "server-save");
  let form = sent(&stage);
  let ServerPlace::Program {
    command,
    arguments,
    folder,
    ..
  } = &form.server.place
  else {
    panic!("{form:?}");
  };
  assert_eq!(command, r"C:\Program Files\uv\uvx.exe");
  assert_eq!(arguments, &["mcp-grafana", "--log", "a b"]);
  assert_eq!(folder.as_deref(), Some(r"E:\code"));
  assert_eq!(
    values(&form),
    [
      pair("GRAFANA_SERVICE_ACCOUNT_TOKEN", &format!("typed {TOKEN}")),
      pair("GRAFANA_URL", "open http://localhost:3000"),
    ]
  );
}

#[test]
fn server_form_keeps_what_was_typed_when_the_server_runs_elsewhere() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  fills_in_grafana(&mut screen);
  assert!(!screen.is_there("server-address") && !screen.is_there("name-header-1"));
  clicks(&mut screen, "server-runs-segment");
  assert_eq!(screen.value("server-address"), SITE);
  assert_eq!(screen.value("name-header-1"), "Authorization");
  assert_eq!(screen.value("value-header-2"), "ferry-times");
  assert!(!screen.is_there("server-command"));
  assert_eq!(screen.focus().as_deref(), Some("server-runs-segment"));
  for (key, chosen, last) in [
    ("Right", "server-runs-segment-2", "name-variable-2"),
    ("Left", "server-runs-segment", "name-header-2"),
    ("Right", "server-runs-segment-2", "name-variable-2"),
  ] {
    screen.key(key);
    screen.settle();
    assert!(screen.is_there(last));
    assert_eq!(
      screen.focus().as_deref(),
      Some(chosen),
      "the headers and variables are not new"
    );
  }
  assert_eq!(screen.value("server-command"), "uvx mcp-grafana");
  assert_eq!(screen.value("value-variable-2"), "http://localhost:3000");
  clicks(&mut screen, "server-save");
  let form = sent(&stage);
  assert_eq!(values(&form)[0].1, format!("typed {TOKEN}"));
}

#[test]
fn server_form_sends_nothing_if_nothing_was_changed() {
  for server in ["GitHub", "Postgres", "Playwright", "Figma"] {
    let stage = postgres_as_drawn();
    let mut screen = opens(&stage, Some(server));
    assert!(screen.shows(&format!("Edit {server}")));
    clicks(&mut screen, "server-save");
    assert!(!is_open(&screen), "{server}");
    assert_eq!(asked(&stage), [""; 0], "{server}");
  }
}

#[test]
fn server_form_changes_only_what_was_typed() {
  let before = sentry(vec![locked("Authorization", "server/one")], Some(client()));
  let stage = with(before.clone());
  let mut screen = opens(&stage, Some("Sentry"));
  types(&mut screen, "server-name", "Errors");
  clicks(&mut screen, "server-save");
  assert_eq!(asked(&stage), ["change Sentry to Errors"]);
  let form = sent(&stage);
  assert!(form.typed.is_empty());
  let renamed = Server {
    name: "Errors".to_owned(),
    ..before
  };
  assert_eq!(form.server, renamed);
  stage.change(|world| world.connects("Errors"));
  closes(&mut screen);
  assert_eq!(asked(&stage), ["change Sentry to Errors"]);

  let stage = postgres_as_drawn();
  let mut screen = opens(&stage, Some("Postgres"));
  assert_eq!(
    screen.value("server-command"),
    "uvx postgres-mcp --access-mode=restricted"
  );
  clicks(&mut screen, "remove-variable-2");
  assert!(screen.focus().is_some(), "the focus went with the button");
  clicks(&mut screen, "server-save");
  assert_eq!(values(&sent(&stage)), [pair("DATABASE_URI", "kept server/postgres")]);
}

#[test]
fn server_form_only_replaces_a_value_that_is_saved() {
  let stage = postgres_as_drawn();
  let mut screen = opens(&stage, Some("Postgres"));
  assert_eq!(screen.text("saved-variable-1"), "Saved");
  assert!(!screen.is_there("value-variable-1") && !screen.is_there("lock-variable-1"));
  clicks(&mut screen, "replace-variable-1");
  assert_eq!(screen.focus().as_deref(), Some("value-variable-1"));
  clicks(&mut screen, "server-save");
  assert!(screen.shows("Type the value. Only an open one can be empty."));
  assert_eq!(asked(&stage), [""; 0]);
  types(&mut screen, "value-variable-1", TOKEN);
  assert!(!screen.shows("Type the value."));
  clicks(&mut screen, "server-save");
  assert_eq!(
    values(&sent(&stage))[0],
    pair("DATABASE_URI", &format!("typed {TOKEN}"))
  );
}

#[test]
fn server_form_wants_locked_values_again_for_another_site() {
  const AGAIN: &str = "Type it again: it was saved for mcp.sentry.dev.";
  let stage = with(sentry(vec![locked("Authorization", "server/one")], Some(client())));
  let mut screen = opens(&stage, Some("Sentry"));
  clicks(&mut screen, "server-more");
  for same in [
    "https://mcp.sentry.dev/another",
    "https://mcp.sentry.dev:443/mcp?team=1",
    "https://MCP.sentry.dev",
  ] {
    types(&mut screen, "server-address", same);
    assert!(!screen.shows("Type it again"), "{same}");
  }
  for (other, says) in [
    ("https://mcp.sentry.de/mcp", AGAIN),
    ("https://mcp.sentry.dev:8443/mcp", AGAIN),
    (
      "http://mcp.sentry.dev/mcp",
      "Type it again: it was saved for https://mcp.sentry.dev.",
    ),
  ] {
    types(&mut screen, "server-address", other);
    assert_eq!(screen.texts().matches(says).count(), 2, "{other}");
  }
  types(&mut screen, "server-address", "https://mcp.sentry.de/mcp");
  clicks(&mut screen, "server-save");
  assert_eq!(asked(&stage), [""; 0]);
  clicks(&mut screen, "replace-header-1");
  screen.write(TOKEN);
  screen.settle();
  assert_eq!(screen.texts().matches(AGAIN).count(), 1);
  clicks(&mut screen, "replace-client-secret");
  screen.write(OTHER);
  screen.settle();
  assert!(!screen.shows("Type it again"));
  clicks(&mut screen, "server-save");
  let form = sent(&stage);
  assert_eq!(values(&form), [pair("Authorization", &format!("typed {TOKEN}"))]);
  assert_eq!(form.typed.len(), 2);
  assert!(is_open(&screen) && says(&screen, "server-save") == "Connecting");
}

#[test]
fn server_form_wants_locked_values_again_for_another_command_or_folder() {
  const AGAIN: &str = "Type it again: it was saved for another command or folder.";
  let stage = postgres_as_drawn();
  let mut screen = opens(&stage, Some("Postgres"));
  for (field, other) in [
    ("server-command", "uv postgres-mcp --access-mode=restricted"),
    ("server-command", "uvx postgres-mcp --access-mode=unrestricted"),
    ("server-command", "uvx postgres-mcp"),
    ("server-folder", r"E:\code"),
  ] {
    let before = screen.value(field);
    types(&mut screen, field, other);
    assert!(screen.shows(AGAIN), "{other}");
    types(&mut screen, field, &before);
    assert!(!screen.shows(AGAIN), "{before}");
  }
  types(
    &mut screen,
    "server-command",
    "uvx   \"postgres-mcp\" --access-mode=restricted ",
  );
  assert!(!screen.shows(AGAIN));
  types(&mut screen, "server-folder", r"E:\code");
  clicks(&mut screen, "server-save");
  assert_eq!(asked(&stage), [""; 0]);
}

#[test]
fn server_form_keeps_what_is_locked_in_a_command_and_in_an_address() {
  let stage = postgres_as_drawn();
  stage.change(|world| {
    for server in &mut world.settings.servers {
      match &mut server.place {
        ServerPlace::Web { url, .. } => url.set_query(Some("api_key=(locked:0a)")),
        ServerPlace::Program { arguments, .. } => arguments.push("--token=(locked:0b)".into()),
      }
    }
  });
  let mut screen = opens(&stage, Some("Postgres"));
  let before = screen.value("server-command");
  assert!(before.ends_with("--token=(locked:0b)"), "{before}");
  types(&mut screen, "server-command", &format!("{before} --more"));
  assert!(screen.shows("it was saved for another command or folder."));
  types(&mut screen, "server-command", &before);
  assert!(!screen.shows("it was saved for"));

  let mut screen = opens(&stage, Some("GitHub"));
  let before = screen.value("server-address");
  assert!(before.ends_with("api_key=(locked:0a)"), "{before}");
  types(
    &mut screen,
    "server-address",
    "https://other.example/?api_key=(locked:0a)",
  );
  assert!(screen.shows("it was saved for api.githubcopilot.com."));
  types(&mut screen, "server-address", &format!("{before}&page=1"));
  assert!(!screen.shows("it was saved for"));
}

#[test]
fn server_form_wants_locked_values_again_after_a_move() {
  let stage = postgres_as_drawn();
  let mut screen = opens(&stage, Some("Postgres"));
  clicks(&mut screen, "server-runs-segment");
  types(&mut screen, "server-address", "https://postgres.example.com/mcp");
  assert!(!screen.shows("Type it again"));
  clicks(&mut screen, "server-save");
  assert_eq!(values(&sent(&stage)), []);
  fails(&stage, "Postgres", told!("server.silent"));
  screen.awaits("The server cannot be reached: it does not answer.");
  clicks(&mut screen, "server-runs-segment-2");
  assert!(screen.shows("Type it again: the value that was saved is gone."));
  clicks(&mut screen, "server-save");
  assert_eq!(asked(&stage), ["change Postgres to Postgres"]);
}

#[test]
fn server_form_tries_again_with_the_server_that_is_there_already() {
  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  fails(&stage, "Sentry", unauthorized());
  screen.awaits("mcp.sentry.dev refused this value (401 Unauthorized).");
  assert_eq!(says(&screen, "server-save"), "Try again");
  assert_eq!(screen.said(AUTHORIZATION, "a11y_invalid").as_deref(), Some("true"));
  assert!(!screen.shows("Your changes are saved"));
  types(&mut screen, AUTHORIZATION, OTHER);
  assert!(!screen.shows("refused this value"), "it is another value now");
  types(&mut screen, "server-name", "Errors");
  clicks(&mut screen, "server-save");
  assert_eq!(asked(&stage), ["add Sentry", "change Sentry to Errors"]);
  assert_eq!(
    values(&sent(&stage))[0],
    pair("Authorization", &format!("typed {OTHER}"))
  );
  fails(&stage, "Errors", unauthorized());
  screen.awaits("mcp.sentry.dev refused this value (401 Unauthorized).");
  clicks(&mut screen, "server-save");
  assert_eq!(asked(&stage).last().unwrap(), "change Errors to Errors");
  clicks(&mut screen, "server-cancel");
  assert!(!is_open(&screen));
  assert_eq!(asked(&stage).last().unwrap(), "remove Errors");
  assert!(!servers(&stage).contains(&"Errors".to_owned()));
}

#[test]
fn server_form_tries_again_what_has_not_changed() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  types(&mut screen, "server-name", "Sentry");
  types(&mut screen, "server-address", SITE);
  clicks(&mut screen, "server-save");
  fails(&stage, "Sentry", told!("server.silent"));
  screen.awaits("The server cannot be reached: it does not answer.");
  clicks(&mut screen, "server-save");
  assert_eq!(
    asked(&stage),
    ["add Sentry", "change Sentry to Sentry", "reconnect Sentry"]
  );
  assert_eq!(says(&screen, "server-save"), "Connecting");
  stage.change(|world| world.connects("Sentry"));
  closes(&mut screen);
}

#[test]
fn server_form_removes_what_was_only_tried_however_it_is_closed() {
  let cancel: fn(&mut Screen) = |screen| screen.click("server-cancel");
  let escape: fn(&mut Screen) = |screen| screen.key("Esc");
  let another: fn(&mut Screen) = |screen| screen.desk.dialogs.open(Dialog::Search);
  for closes in [cancel, escape, another] {
    let stage = Stage::drawn();
    let mut screen = tries_sentry(&stage);
    closes(&mut screen);
    screen.settle();
    assert_eq!(asked(&stage), ["add Sentry", "remove Sentry"]);

    let stage = Stage::drawn();
    let mut screen = tries_sentry(&stage);
    fails(&stage, "Sentry", unauthorized());
    screen.awaits("refused this value");
    closes(&mut screen);
    screen.settle();
    assert_eq!(asked(&stage), ["add Sentry", "remove Sentry"]);

    let stage = Stage::drawn();
    let held = stage.holds(|ask| matches!(ask, Ask::Change(Change::AddServer(_))));
    let mut screen = opens(&stage, None);
    fills_in_sentry(&mut screen);
    screen.click("server-save");
    screen.until("it is asked for", |_| !asked(&stage).is_empty());
    closes(&mut screen);
    screen.turn();
    assert_eq!(asked(&stage), ["add Sentry"], "it is not there yet");
    held.go();
    screen.until("it is removed", |_| asked(&stage).len() == 2);
    screen.settle();
    assert_eq!(asked(&stage), ["add Sentry", "remove Sentry"]);
    assert!(!servers(&stage).contains(&"Sentry".to_owned()));
  }
}

#[test]
fn server_form_removes_it_by_its_last_name() {
  for is_refused in [false, true] {
    let stage = Stage::drawn();
    let mut screen = tries_sentry(&stage);
    fails(&stage, "Sentry", unauthorized());
    screen.awaits("refused this value");
    types(&mut screen, "server-name", "Errors");
    let held = stage.holds(|ask| matches!(ask, Ask::Change(Change::ChangeServer { .. })));
    if is_refused {
      stage.refuses(|ask| matches!(ask, Ask::Change(Change::ChangeServer { .. })), "No.");
    }
    screen.click("server-save");
    screen.until("it is asked for", |_| asked(&stage).len() == 2);
    screen.key("Esc");
    screen.turn();
    held.go();
    let last = if is_refused { "remove Sentry" } else { "remove Errors" };
    screen.until("it is removed", |_| asked(&stage).len() == 3);
    assert_eq!(asked(&stage).last().unwrap(), last);
  }
}

#[test]
fn server_form_adds_nothing_when_nobody_has_tried() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  screen.key("Esc");
  screen.settle();
  assert!(!is_open(&screen));
  assert_eq!(asked(&stage), [""; 0]);
}

#[test]
fn server_form_says_what_the_runner_refuses() {
  let stage = Stage::drawn();
  stage.refuses(
    |ask| matches!(ask, Ask::Change(Change::AddServer(_))),
    "There is a server `Sentry` already. Take another name.",
  );
  let mut screen = tries_sentry(&stage);
  assert!(screen.shows("There is a server Sentry already. Take another name."));
  assert!(screen.in_view("server-refused"));
  assert_eq!(says(&screen, "server-save"), "Add server");
  stage.obeys();
  clicks(&mut screen, "server-save");
  assert!(!screen.shows("There is a server"));
  screen.key("Esc");
  screen.settle();
  assert_eq!(asked(&stage), ["add Sentry", "add Sentry", "remove Sentry"]);
}

#[test]
fn server_form_takes_news_that_come_after_the_reply() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  let news = stage.holds_news();
  clicks(&mut screen, "server-save");
  screen.wait(5 * SECOND);
  assert_eq!(says(&screen, "server-save"), "Connecting");
  fails(&stage, "Sentry", unauthorized());
  news.go();
  screen.awaits("refused this value");

  let news = stage.holds_news();
  clicks(&mut screen, "server-save");
  screen.wait(LESS);
  assert_eq!(says(&screen, "server-save"), "Connecting");
  assert!(!screen.shows("refused this value"), "it is from before");
  stage.change(|world| world.connects("Sentry"));
  news.go();
  closes(&mut screen);
}

#[test]
fn server_form_takes_what_is_there_if_nothing_changes_for_a_second() {
  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  fails(&stage, "Sentry", unauthorized());
  screen.awaits("refused this value");
  stage.answers(|ask| {
    let is_tried = matches!(ask, Ask::Change(Change::ChangeServer { .. }) | Ask::Reconnect(_));
    is_tried.then_some(Ok(Reply::Done))
  });
  clicks(&mut screen, "server-save");
  screen.wait(LESS);
  assert_eq!(says(&screen, "server-save"), "Connecting");
  screen.wait(SECOND - LESS);
  screen.awaits("refused this value");
  assert_eq!(says(&screen, "server-save"), "Try again");

  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  let reply = stage.holds_replies(|ask| matches!(ask, Ask::Change(_)));
  screen.click("server-save");
  screen.until("it is added", |_| servers(&stage).contains(&"Sentry".to_owned()));
  stage.change(|world| world.connects("Sentry"));
  let known = screen.desk.known.servers().clone();
  screen.until("the news is there before the reply", |_| {
    let is_ready = |own: &ServerStatus| own.name == "Sentry" && matches!(own.state, ServerState::Ready { .. });
    known.with_untracked(|all| all.iter().any(is_ready))
  });
  reply.go();
  screen.settle();
  assert!(is_open(&screen));
  screen.wait(SECOND);
  assert!(!is_open(&screen));
  assert_eq!(asked(&stage), ["add Sentry"]);
}

#[test]
fn server_form_stops_waiting_with_the_first_failure_and_closes_if_it_works_after_all() {
  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  stage.change(|world| world.server("GitHub", ServerState::NeedsSignIn));
  screen.settle();
  assert_eq!(says(&screen, "server-save"), "Connecting", "that was another server");
  fails(&stage, "Sentry", told!("server.cannot_answer", code = "503"));
  screen.awaits("The server cannot answer now (HTTP 503).");
  stage.change(|world| world.server("Sentry", ServerState::Connecting));
  screen.settle();
  assert_eq!(says(&screen, "server-save"), "Try again");
  fails(&stage, "Sentry", told!("server.silent"));
  screen.settle();
  assert!(screen.shows("The server cannot answer now (HTTP 503)."));
  stage.change(|world| world.connects("Sentry"));
  closes(&mut screen);
  screen.settle();
  assert_eq!(asked(&stage), ["add Sentry"]);
}

#[test]
fn server_form_says_at_which_field_a_server_on_the_web_has_failed() {
  const KEY: (&str, &str, bool) = ("Authorization", TOKEN, true);
  const ORG: (&str, &str, bool) = ("X-Sentry-Org", "ferry-times", false);
  const TEAM: (&str, &str, bool) = ("X-Team", "timetables", false);
  const GATEWAY: (&str, &str, bool) = ("X-Gateway-Key", OTHER, true);
  const UNAUTHORIZED: &str = "mcp.sentry.dev refused this value (401 Unauthorized).";
  let said = |what: Told| told!("server.and_says", what, said = "`Authorization` is no header of mine.");
  for (headers, why, ids, says) in [
    (
      &[KEY][..],
      refused(&["Authorization"]),
      &[AUTHORIZATION][..],
      UNAUTHORIZED,
    ),
    (&[KEY, ORG], unauthorized(), &[AUTHORIZATION], UNAUTHORIZED),
    (&[KEY, ORG], said(unauthorized()), &[AUTHORIZATION], UNAUTHORIZED),
    (
      &[GATEWAY, ("authorization", "Bearer 1", false)],
      refused(&["X-Gateway-Key", "authorization"]),
      &["value-header-2"],
      UNAUTHORIZED,
    ),
    (
      &[TEAM, GATEWAY],
      refused(&["X-Team", "X-Gateway-Key"]),
      &["value-header-2"],
      UNAUTHORIZED,
    ),
    (
      &[TEAM, ORG],
      refused(&["X-Team", "X-Sentry-Org"]),
      &["server-address"],
      "The server refused the connection (HTTP 401). Check the headers X-Team, X-Sentry-Org.",
    ),
    (
      &[KEY],
      told!("server.refused_with_header", code = "403", header = "Authorization"),
      &[AUTHORIZATION],
      "mcp.sentry.dev refused this value (403 Forbidden).",
    ),
    (
      &[KEY, ORG],
      told!("server.header_needs", name = "X-Sentry-Org", needed = "SENTRY_ORG"),
      &["value-header-2"],
      "The header X-Sentry-Org needs the variable SENTRY_ORG, which is not set.",
    ),
    (
      &[KEY, ORG],
      told!("server.header_gone", name = "Authorization"),
      &[AUTHORIZATION],
      "The locked value of the header Authorization is gone. Set it again.",
    ),
    (
      &[KEY, ORG],
      told!("server.reserved_header", header = "x-sentry-org"),
      &["name-header-2"],
      "The header x-sentry-org belongs to MCP itself and cannot be set. Take it out.",
    ),
    (
      &[KEY, ORG],
      told!("server.no_header_name", header = "X-Sentry-Org"),
      &["name-header-2"],
      "X-Sentry-Org cannot be the name of a header. Correct it.",
    ),
    (
      &[KEY, ORG],
      told!("server.no_header_value", header = "Authorization"),
      &[AUTHORIZATION],
      "The value of the header Authorization has a character that no header can have. Set it again.",
    ),
    (
      &[KEY, ORG],
      told!("server.nothing_there", code = "404"),
      &["server-address"],
      "The server has nothing at this address (HTTP 404). Check it.",
    ),
    (
      &[KEY, ORG],
      said(told!("server.request_refused", code = "500")),
      &["server-address"],
      "The server refused the request (HTTP 500). It says: Authorization is no header of mine.",
    ),
    (
      &[],
      told!("server.refused_without_key", code = "403"),
      &["server-address"],
      "The server refused the connection (HTTP 403). It wants a sign-in or a key.",
    ),
  ] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, None);
    types(&mut screen, "server-name", "Sentry");
    types(&mut screen, "server-address", SITE);
    for (at, (name, value, is_locked)) in headers.iter().enumerate() {
      adds(&mut screen, &format!("header-{}", at + 1), name, value, *is_locked);
    }
    clicks(&mut screen, "server-save");
    let key = why.key.clone();
    fails(&stage, "Sentry", why);
    screen.awaits(says);
    assert_eq!(are_wrong(&mut screen), ids, "{key}");
    assert_eq!(screen.focus().as_deref(), Some(ids[0]), "{key}");
    assert_eq!(screen.texts().matches(says).count(), 1, "{key}");
  }
}

#[test]
fn server_form_leads_to_a_refused_value_only_once() {
  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  fails(&stage, "Sentry", unauthorized());
  screen.awaits("refused this value");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(AUTHORIZATION));

  clicks(&mut screen, "server-runs-segment");
  for (key, chosen) in [("Right", "server-runs-segment-2"), ("Left", "server-runs-segment")] {
    screen.key(key);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(chosen));
  }
  assert!(screen.is_there(AUTHORIZATION));

  clicks(&mut screen, "server-save");
  fails(&stage, "Sentry", unauthorized());
  screen.until("it is refused again", |screen| {
    screen.focus().as_deref() == Some(AUTHORIZATION)
  });
}

#[test]
fn server_form_keeps_the_focus_when_a_saved_value_is_refused() {
  let stage = with(sentry(vec![locked("Authorization", "server/one")], Some(client())));
  let mut screen = opens(&stage, Some("Sentry"));
  types(&mut screen, "server-name", "Errors");
  clicks(&mut screen, "server-save");
  assert_eq!(screen.focus().as_deref(), Some("server-save"));
  fails(&stage, "Errors", refused(&["Authorization"]));
  screen.awaits("refused this value");
  assert!(screen.in_view("replace-header-1"));
  assert!(screen.focus().is_some(), "it is nowhere");
}

#[test]
fn server_form_says_at_which_field_a_server_on_this_computer_has_failed() {
  for (why, id, says) in [
    (
      told!("server.no_program", program = "uvx"),
      "server-command",
      "There is no program uvx. Check the command: it is a full path, or a name that is in the PATH.",
    ),
    (
      told!("server.ended_with", code = "1"),
      "server-command",
      "The program has ended with the exit code 1.",
    ),
    (
      told!("server.no_folder", folder = ".."),
      "server-folder",
      "The folder to start in, .., does not exist. Give its full path.",
    ),
    (
      told!("server.no_home"),
      "server-folder",
      "Windows does not say where your user folder is. Name a folder to start in.",
    ),
    (
      told!("server.no_home_on_a_mac"),
      "server-folder",
      "This Mac does not say where your user folder is. Name a folder to start in.",
    ),
    (
      told!("server.variable_needs", name = "GRAFANA_URL", needed = "GRAFANA_PORT"),
      "value-variable-2",
      "The variable GRAFANA_URL needs the variable GRAFANA_PORT, which is not set.",
    ),
    (
      told!(
        "server.variable_not_read",
        name = "GRAFANA_SERVICE_ACCOUNT_TOKEN",
        why = "it is busy"
      ),
      "value-variable-1",
      "The locked value of the variable GRAFANA_SERVICE_ACCOUNT_TOKEN cannot be read: it is busy.",
    ),
  ] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, None);
    fills_in_grafana(&mut screen);
    clicks(&mut screen, "server-save");
    fails(&stage, "Grafana", why);
    screen.awaits(says);
    assert_eq!(are_wrong(&mut screen), [id]);
    assert!(screen.in_view(id), "{id}");
  }
}

#[test]
fn server_form_shows_what_a_program_printed_until_it_is_tried_again() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_grafana(&mut screen);
  clicks(&mut screen, "server-save");
  let failed = |output: &str| ServerState::Failed {
    why: told!("server.ended_with", code = "3"),
    output: output.to_owned(),
    again: true,
  };
  stage.change(|world| world.server("Grafana", failed(PRINTED)));
  screen.awaits("The program has ended with the exit code 3.");
  screen.settle();
  assert!(screen.shows("What the server said") && screen.text("server-printed").contains("Is the server running"));
  assert!(screen.in_view("server-command") && screen.in_view("server-printed"));
  assert_eq!(screen.sticks_out_of("server-form"), [""; 0]);
  screen.picture("server-form-printed");
  clicks(&mut screen, "server-printed-copy");
  screen.until("it is copied", |screen| screen.copied().as_deref() == Some(PRINTED));

  types(&mut screen, "server-command", "uvx mcp-grafana --debug");
  assert!(screen.is_there("server-printed"), "one looks at it while one types");
  clicks(&mut screen, "server-save");
  assert!(!screen.is_there("server-printed"));
  stage.change(|world| world.server("Grafana", failed("")));
  screen.awaits("The program has ended with the exit code 3.");
  screen.settle();
  assert!(!screen.is_there("server-printed"), "it has said nothing");
}

fn are_wrong(screen: &mut Screen) -> Vec<String> {
  let ids = ["server-", "name-", "value-", "saved-"].map(|begin| screen.ids(begin));
  let mut wrong = Vec::new();
  for id in ids.concat() {
    if screen.said(&id, "a11y_invalid").as_deref() == Some("true") {
      wrong.push(id);
    }
  }
  wrong
}

#[test]
fn server_form_opens_the_browser_if_the_server_wants_a_sign_in() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  types(&mut screen, "server-name", "Sentry");
  types(&mut screen, "server-address", SITE);
  clicks(&mut screen, "server-save");
  stage.change(|world| world.server("Sentry", ServerState::NeedsSignIn));
  closes(&mut screen);
  screen.until("the browser is open", |_| stage.shown() == [SIGN_IN_PAGE]);
  assert_eq!(asked(&stage), ["add Sentry", "sign in to Sentry"]);
  assert!(servers(&stage).contains(&"Sentry".to_owned()));
  stage.signs_in(&SignInTo::Server("Sentry".to_owned()));
  screen.settle();
  assert_eq!(asked(&stage), ["add Sentry", "sign in to Sentry"]);
}

#[test]
fn server_form_leaves_a_changed_server_changed_if_it_does_not_connect() {
  const STAYS: &str = "Your changes are saved, but Postgres doesn’t connect.";
  let stage = postgres_as_drawn();
  let mut screen = opens(&stage, Some("Postgres"));
  clicks(&mut screen, "server-more");
  types(&mut screen, "server-time", "5");
  clicks(&mut screen, "server-save");
  assert!(!screen.shows(STAYS));
  fails(&stage, "Postgres", told!("server.no_program", program = "uvx"));
  screen.awaits(STAYS);
  assert!(screen.in_view("server-stays") && screen.in_view("server-command"));
  screen.picture("edit-server-refused");
  assert_eq!(are_wrong(&mut screen), ["server-command"]);
  assert_eq!(says(&screen, "server-cancel"), "Close");
  assert_eq!(says(&screen, "server-save"), "Try again");
  clicks(&mut screen, "server-save");
  assert!(!screen.shows(STAYS));
  fails(&stage, "Postgres", told!("server.no_program", program = "uvx"));
  screen.wait(SECOND);
  screen.awaits(STAYS);
  clicks(&mut screen, "server-cancel");
  assert!(!is_open(&screen));
  assert_eq!(
    asked(&stage),
    [
      "change Postgres to Postgres",
      "change Postgres to Postgres",
      "reconnect Postgres"
    ]
  );
  let time = stage.world(|world| world.settings.server("Postgres").unwrap().timeout);
  assert_eq!(time, 5 * SECOND);
}

#[test]
fn server_form_says_that_changes_are_saved_only_of_those_that_are() {
  const STAYS: &str = "Your changes are saved, but Sentry doesn’t connect.";
  let stage = with(sentry(vec![locked("Authorization", "server/one")], None));
  let mut screen = opens(&stage, Some("Sentry"));
  clicks(&mut screen, "replace-header-1");
  screen.write(TOKEN);
  clicks(&mut screen, "server-save");
  fails(&stage, "Sentry", refused(&["Authorization"]));
  screen.awaits(STAYS);
  assert_eq!(says(&screen, "server-cancel"), "Close");
  for (field, other) in [
    ("server-address", "https://mcp.sentry.dev/another"),
    ("server-address", ""),
    ("server-name", "Errors"),
    (AUTHORIZATION, OTHER),
  ] {
    let before = screen.value(field);
    types(&mut screen, field, other);
    assert!(!screen.shows("Your changes are saved"), "{field}");
    assert_eq!(says(&screen, "server-cancel"), "Cancel", "{field}");
    types(&mut screen, field, &before);
    assert!(screen.shows(STAYS), "{field}");
    assert_eq!(says(&screen, "server-cancel"), "Close", "{field}");
  }
  types(&mut screen, AUTHORIZATION, OTHER);
  clicks(&mut screen, "server-save");
  fails(&stage, "Sentry", refused(&["Authorization"]));
  screen.awaits(STAYS);
  assert_eq!(asked(&stage), ["change Sentry to Sentry", "change Sentry to Sentry"]);
}

fn signs_in_to_figma_in_vain(screen: &mut Screen, why: &str) {
  screen.click("sign-in-server-figma");
  screen.settle();
  screen.stage.sign_in_fails(&SignInTo::Server("Figma".to_owned()), why);
  if !screen.is_there("edit-server-figma") {
    screen.click("server-figma");
  }
  screen.awaits(why);
}

#[test]
fn server_form_takes_back_why_a_sign_in_has_failed_once_the_server_is_changed() {
  const WHY: &str = "Figma does not know this client.";
  let figma = || Some("Figma".to_owned());
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::Servers));
  screen.awaits_id("add-server");
  signs_in_to_figma_in_vain(&mut screen, WHY);
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  screen.desk.dialogs.open(Dialog::Server { server: figma() });
  screen.settle();
  clicks(&mut screen, "server-more");
  types(&mut screen, "server-time", "90");
  screen.click("server-save");
  screen.until("it is asked for", |_| !asked(&stage).is_empty());
  screen.key("Esc");
  screen.settle();
  assert!(screen.shows(WHY), "nothing is changed yet");
  held.go();
  screen.until("it is changed", |screen| !screen.shows(WHY));
  stage.change(|world| world.server("Figma", ServerState::NeedsSignIn));
  screen.awaits_id("sign-in-server-figma");
  assert!(!screen.shows(WHY));

  signs_in_to_figma_in_vain(&mut screen, WHY);
  screen.desk.dialogs.open(Dialog::Server { server: figma() });
  screen.settle();
  types(&mut screen, "server-name", "Design");
  clicks(&mut screen, "server-save");
  stage.change(|world| world.server("Design", ServerState::NeedsSignIn));
  closes(&mut screen);
  screen.awaits("Waiting for your browser");
  assert_eq!(
    screen.desk.known.sign_in_of(&SignInTo::Server("Figma".to_owned())),
    None
  );
}

#[test]
fn server_form_ends_a_sign_in_that_was_under_way() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::Servers));
  screen.awaits_id("add-server");
  screen.click("sign-in-server-figma");
  screen.awaits("Waiting for your browser");
  screen.click("server-figma");
  let server = Some("Figma".to_owned());
  screen.desk.dialogs.open(Dialog::Server { server });
  screen.settle();
  clicks(&mut screen, "server-more");
  types(&mut screen, "server-time", "90");
  clicks(&mut screen, "server-save");
  assert!(!screen.shows("Waiting for your browser"));
  screen.key("Esc");
  stage.change(|world| world.server("Figma", ServerState::NeedsSignIn));
  screen.awaits_id("sign-in-server-figma");
  assert!(!screen.shows("The sign-in was cancelled."));
}

fn takes_the_runner_away(screen: &mut Screen) {
  screen.stage.reach(Reach::Fails("Access is denied.".to_owned()));
  screen.stage.crash();
  screen.until("the runner is away", |screen| screen.desk.known.is_away());
  screen.settle();
}

fn brings_a_runner(screen: &mut Screen) {
  screen.stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("a runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
}

#[test]
fn server_form_asks_nothing_of_a_runner_that_is_not_there() {
  let begins: fn(&mut Screen) = |_| {};
  let fails_first: fn(&mut Screen) = |screen| {
    clicks(screen, "server-save");
    fails(screen.stage, "Sentry", told!("server.no_program", program = "uvx"));
    screen.awaits("There is no program uvx.");
  };
  for (server, does, button) in [
    (None, begins, "Add server"),
    (Some("Postgres"), begins, "Save"),
    (Some("Postgres"), fails_first, "Try again"),
  ] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, server);
    if server.is_none() {
      types(&mut screen, "server-address", SITE);
    }
    types(&mut screen, "server-name", "Sentry");
    does(&mut screen);
    takes_the_runner_away(&mut screen);
    stage.forget_asked();
    assert_eq!(says(&screen, "server-save"), button);
    screen.click("server-name");
    screen.key("Enter");
    screen.click("server-save");
    screen.settle();
    assert_ne!(screen.focus().as_deref(), Some("server-save"), "{button} is dimmed");
    assert!(!screen.shows("is not there"), "{button}");
    assert_eq!(asked(&stage), [""; 0], "{button}");
    brings_a_runner(&mut screen);
    stage.forget_asked();
    clicks(&mut screen, "server-save");
    assert!(!asked(&stage).is_empty(), "{button}");
    assert_eq!(says(&screen, "server-save"), "Connecting", "{button}");
  }
}

#[test]
fn server_form_removes_what_was_only_tried_once_there_is_a_runner_again() {
  let adding = |ask: &Ask| matches!(ask, Ask::Change(Change::AddServer(_)));
  let has_sentry = |stage: &Stage| servers(stage).contains(&"Sentry".to_owned());

  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  takes_the_runner_away(&mut screen);
  assert_eq!(says(&screen, "server-save"), "Connecting");
  screen.click("server-cancel");
  screen.settle();
  assert!(!is_open(&screen) && has_sentry(&stage));
  brings_a_runner(&mut screen);
  screen.until("it is removed", |_| !has_sentry(&stage));

  for closes_first in [true, false] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, None);
    fills_in_sentry(&mut screen);
    let _held = stage.holds_replies(adding);
    screen.click("server-save");
    screen.until("it is added", |_| has_sentry(&stage));
    if closes_first {
      screen.key("Esc");
      screen.turn();
    }
    takes_the_runner_away(&mut screen);
    if !closes_first {
      screen.awaits("The runner, which does the work, has stopped.");
      screen.key("Esc");
    }
    screen.settle();
    assert!(!is_open(&screen) && has_sentry(&stage));
    brings_a_runner(&mut screen);
    screen.until("it is removed", |_| !has_sentry(&stage));
  }
}

#[test]
fn server_form_never_removes_a_server_that_was_there_before() {
  for is_heard in [true, false] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, Some("Postgres"));
    types(&mut screen, "server-name", "Tables");
    let changes = |ask: &Ask| matches!(ask, Ask::Change(_));
    let _held = match is_heard {
      true => stage.holds_replies(changes),
      false => stage.holds(changes),
    };
    screen.click("server-save");
    screen.until("it is asked for", |_| !asked(&stage).is_empty());
    let name = if is_heard { "Tables" } else { "Postgres" };
    screen.until("it has its name", |_| servers(&stage).contains(&name.to_owned()));
    takes_the_runner_away(&mut screen);
    screen.awaits("The runner, which does the work, has stopped.");
    screen.key("Esc");
    brings_a_runner(&mut screen);
    assert_eq!(asked(&stage), ["change Postgres to Tables"]);
    assert!(servers(&stage).contains(&name.to_owned()));
  }
}

#[test]
fn server_form_finds_out_from_the_next_runner_whether_a_server_was_added() {
  let changes = |ask: &Ask| matches!(ask, Ask::Change(_));
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  let held = stage.holds_replies(changes);
  screen.click("server-save");
  screen.until("it is added", |_| servers(&stage).contains(&"Sentry".to_owned()));
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("it has gone", |screen| !screen.desk.known.is_there());
  held.go();
  screen.settle();
  assert_eq!(says(&screen, "server-save"), "Connecting");
  assert!(!screen.shows("has stopped"));
  stage.reach(Reach::Works);
  screen.until("the next runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  fails(&stage, "Sentry", unauthorized());
  screen.awaits("refused this value");

  types(&mut screen, "server-name", "Errors");
  let held = stage.holds_replies(changes);
  screen.click("server-save");
  screen.until("it is changed", |_| servers(&stage).contains(&"Errors".to_owned()));
  takes_the_runner_away(&mut screen);
  held.go();
  screen.awaits("The runner, which does the work, has stopped.");
  assert_eq!(says(&screen, "server-save"), "Try again");
  brings_a_runner(&mut screen);
  screen.until("it goes on", |screen| says(screen, "server-save") == "Connecting");
  fails(&stage, "Errors", unauthorized());
  screen.awaits("refused this value");
  clicks(&mut screen, "server-save");
  assert_eq!(
    asked(&stage),
    ["add Sentry", "change Sentry to Errors", "change Errors to Errors"]
  );
  stage.change(|world| world.connects("Errors"));
  closes(&mut screen);
  screen.settle();
  assert!(servers(&stage).contains(&"Errors".to_owned()));
}

#[test]
fn server_form_finds_out_what_a_runner_has_done_that_gives_no_answer() {
  const NO_ANSWER: &str = "This PC has no answer to this: a fault in simpleharness kept it from answering.";
  let adding = |ask: &Ask| matches!(ask, Ask::Change(Change::AddServer(_)));
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  stage.breaks(adding);
  clicks(&mut screen, "server-save");
  screen.wait(LESS);
  assert_eq!(says(&screen, "server-save"), "Connecting");
  assert!(!screen.shows(NO_ANSWER), "the news of it can still come");
  screen.wait(SECOND - LESS);
  assert!(screen.shows(NO_ANSWER), "{}", screen.texts());
  assert_eq!(says(&screen, "server-save"), "Add server");
  assert!(screen.desk.known.is_there());
  screen.picture("server-form-no-answer");

  stage.obeys();
  stage.breaks_once_done(adding);
  clicks(&mut screen, "server-save");
  assert!(servers(&stage).contains(&"Sentry".to_owned()));
  screen.wait(SECOND);
  assert_eq!(says(&screen, "server-save"), "Connecting");
  assert!(!screen.shows(NO_ANSWER));
  stage.change(|world| world.connects("Sentry"));
  closes(&mut screen);
  assert_eq!(asked(&stage), ["add Sentry", "add Sentry"]);
}

#[test]
fn server_form_says_that_the_runner_has_stopped_if_the_next_one_knows_nothing() {
  const STOPPED: &str = "The runner, which does the work, has stopped.";
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  screen.click("server-save");
  screen.until("it is asked for", |_| !asked(&stage).is_empty());
  stage.crash();
  held.go();
  screen.awaits(STOPPED);
  screen.until("a runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  assert_eq!(says(&screen, "server-save"), "Add server");
  assert!(!servers(&stage).contains(&"Sentry".to_owned()));
  clicks(&mut screen, "server-save");
  assert!(!screen.shows(STOPPED));
  assert_eq!(asked(&stage), ["add Sentry", "add Sentry"]);
  screen.key("Esc");
  screen.settle();
  assert_eq!(asked(&stage).last().unwrap(), "remove Sentry");
}

#[test]
fn server_form_only_saves_one_that_is_switched_off() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, Some("Playwright"));
  types(&mut screen, "server-command", "npx -y @playwright/mcp@1.0");
  let reply = stage.holds_replies(|ask| matches!(ask, Ask::Change(_)));
  screen.click("server-save");
  screen.until("it is asked for", |_| !asked(&stage).is_empty());
  screen.turn();
  assert_eq!(says(&screen, "server-save"), "Save");
  assert!(is_open(&screen));
  reply.go();
  closes(&mut screen);
  assert!(!sent(&stage).server.on);
}

#[test]
fn server_form_says_what_is_missing_before_it_sends_anything() {
  type Does = fn(&mut Screen);
  let on_the_web: [(Does, &str, &str); 18] = [
    (
      |it| types(it, "server-name", " "),
      "server-name",
      "Give the server a name.",
    ),
    (
      |it| types(it, "server-name", "Harness"),
      "server-name",
      "The agents know simpleharness’s own tools as Harness. Take another name.",
    ),
    (
      |it| types(it, "server-name", "github"),
      "server-name",
      "There is a server github already. Take another name.",
    ),
    (
      |it| types(it, "server-address", ""),
      "server-address",
      "Type the address of the server.",
    ),
    (
      |it| types(it, "server-address", "mcp.sentry.dev/mcp"),
      "server-address",
      "The address has to begin with https:// or http://.",
    ),
    (
      |it| types(it, "server-address", "localhost:3000/mcp"),
      "server-address",
      "The address has to begin with https:// or http://.",
    ),
    (
      |it| types(it, "server-address", "https://mcp sentry/"),
      "server-address",
      "This is no address. One looks like https://example.com/mcp.",
    ),
    (
      |it| types(it, "server-address", "https://ada:lovelace@mcp.sentry.dev/"),
      "server-address",
      "The address has a name or a password in it. Take it out, and give it as a locked header.",
    ),
    (
      |it| types(it, "name-header-1", ""),
      "name-header-1",
      "Give the header a name, or remove it.",
    ),
    (
      |it| types(it, "name-header-1", "X Sentry:"),
      "name-header-1",
      "The name of a header has only letters, digits and a few signs such as “-”, and no spaces.",
    ),
    (
      |it| types(it, "name-header-1", "x-sentry-org"),
      "name-header-2",
      "This header is here twice.",
    ),
    (
      |it| types(it, AUTHORIZATION, ""),
      AUTHORIZATION,
      "Type the value. Only an open one can be empty.",
    ),
    (
      |it| types(it, "value-header-2", "Fähre"),
      "value-header-2",
      "This value has a character that no header can have.",
    ),
    (
      |it| types(it, "server-scopes", "tickets:read"),
      "server-client-id",
      "Type the ID of the client that the secret or the scopes are for.",
    ),
    (
      |it| types(it, "value-client-secret", TOKEN),
      "server-client-id",
      "Type the ID of the client that the secret or the scopes are for.",
    ),
    (
      |it| types(it, "server-time", "two minutes"),
      "server-time",
      "Type a number of seconds, such as 60.",
    ),
    (
      |it| types(it, "server-time", "0 seconds"),
      "server-time",
      "A call needs some time. Give it a second at least.",
    ),
    (
      |it| types(it, "server-time", "86,401 seconds"),
      "server-time",
      "A call can take 24 hours at most. That is 86,400 seconds.",
    ),
  ];
  for (does, id, says) in on_the_web {
    says_before_it_sends(fills_in_sentry, does, id, says);
  }
  let here: [(Does, &str, &str); 6] = [
    (
      |it| types(it, "server-command", ""),
      "server-command",
      "Type the command that starts the server.",
    ),
    (
      |it| types(it, "server-command", "uvx \"mcp-grafana"),
      "server-command",
      "A quote is not closed.",
    ),
    (
      |it| types(it, "name-variable-2", ""),
      "name-variable-2",
      "Give the variable a name, or remove it.",
    ),
    (
      |it| types(it, "name-variable-2", "GRAFANA=URL"),
      "name-variable-2",
      "The name of a variable has no “=” in it.",
    ),
    (
      |it| types(it, "name-variable-2", "grafana_service_account_token"),
      "name-variable-2",
      "This variable is here twice.",
    ),
    (
      |it| types(it, "value-variable-1", ""),
      "value-variable-1",
      "Type the value. Only an open one can be empty.",
    ),
  ];
  for (does, id, says) in here {
    says_before_it_sends(fills_in_grafana, does, id, says);
  }
}

#[track_caller]
fn says_before_it_sends(fills: fn(&mut Screen), does: fn(&mut Screen), id: &str, says: &str) {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills(&mut screen);
  clicks(&mut screen, "server-more");
  does(&mut screen);
  assert!(!screen.shows(says), "{says} is said before anything is pressed");
  clicks(&mut screen, "server-more");
  screen.click("server-save");
  screen.settle();
  assert!(screen.shows(says), "{says}");
  assert_eq!(are_wrong(&mut screen), [id]);
  assert!(screen.in_view(id), "nobody sees {id}");
  assert_eq!(asked(&stage), [""; 0]);
  assert!(is_open(&screen));
}

#[test]
fn server_form_takes_back_what_was_mended() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  clicks(&mut screen, "server-save");
  assert_eq!(are_wrong(&mut screen), ["server-name", "server-address"]);
  assert_eq!(screen.focus().as_deref(), Some("server-name"));
  screen.write("Sentry");
  screen.settle();
  assert_eq!(are_wrong(&mut screen), ["server-address"]);
  clicks(&mut screen, "add-headers");
  assert_eq!(
    are_wrong(&mut screen),
    ["server-address"],
    "nobody has said yet that it is done"
  );
  clicks(&mut screen, "remove-header-1");
  types(&mut screen, "server-address", SITE);
  assert_eq!(are_wrong(&mut screen), [""; 0]);
  screen.key("Enter");
  screen.settle();
  assert_eq!(asked(&stage), ["add Sentry"]);
}

#[test]
fn server_form_reads_the_time_limit_as_one_writes_it() {
  for (typed, seconds) in [
    ("90", 90),
    ("1 second", 1),
    ("1 seconds", 1),
    (" 120 Seconds ", 120),
    ("1,200 seconds", 1200),
    ("1200", 1200),
    ("86,400", 86_400),
  ] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, Some("Figma"));
    clicks(&mut screen, "server-more");
    assert_eq!(screen.value("server-time"), "60 seconds");
    types(&mut screen, "server-time", typed);
    clicks(&mut screen, "server-save");
    assert_eq!(sent(&stage).server.timeout, seconds * SECOND, "{typed}");
  }
  for (typed, says) in [
    ("", "Type a number"),
    ("1,2", "Type a number"),
    ("1.5", "Type a number"),
    ("-5", "Type a number"),
    ("60 minutes", "Type a number"),
    ("99999999999999999999", "24 hours at most"),
  ] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, Some("Figma"));
    clicks(&mut screen, "server-more");
    types(&mut screen, "server-time", typed);
    clicks(&mut screen, "server-save");
    assert_eq!(are_wrong(&mut screen), ["server-time"], "{typed}");
    assert!(screen.shows(says), "{typed}");
  }
}

#[test]
fn server_form_says_that_a_time_limit_of_before_is_not_taken_any_more() {
  for (timeout, says) in [
    (SECOND / 2, "Give it a second at least."),
    (100_000 * SECOND, "A call can take 24 hours at most."),
  ] {
    let stage = Stage::drawn();
    stage.change(|world| {
      let mut servers = world.settings.servers.iter_mut();
      servers.find(|server| server.name == "Figma").unwrap().timeout = timeout;
    });
    let mut screen = opens(&stage, Some("Figma"));
    types(&mut screen, "server-name", "Drawings");
    clicks(&mut screen, "server-save");
    assert_eq!(are_wrong(&mut screen), ["server-time"], "{timeout:?}");
    assert!(screen.shows(says), "{timeout:?}");
    assert_eq!(asked(&stage), [""; 0]);
  }
}

#[test]
fn server_form_shows_what_more_options_have_opened() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  let fields = [
    "server-more",
    "server-client-id",
    "value-client-secret",
    "server-scopes",
    "server-time",
  ];
  for header in 1..=4 {
    clicks(&mut screen, "add-headers");
    types(&mut screen, &format!("name-header-{header}"), &format!("X-{header}"));
  }
  clicks(&mut screen, "server-more");
  for id in fields {
    assert!(screen.in_view(id), "{id}");
  }
  screen.picture("add-server-more-options-opened");
  clicks(&mut screen, "server-more");
  assert!(!screen.is_there("server-time") && screen.in_view("server-more"));

  screen.resize(1200, 420);
  screen.settle();
  clicks(&mut screen, "server-more");
  assert!(screen.in_view("server-more") && !screen.in_view("server-time"));
}

#[test]
fn server_form_gives_the_focus_to_the_next_pair_once_one_is_removed() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  for _ in 0..3 {
    clicks(&mut screen, "add-headers");
  }
  clicks(&mut screen, "remove-header-1");
  assert_eq!(screen.focus().as_deref(), Some("remove-header-2"));
  screen.key("Tab");
  clicks(&mut screen, "remove-header-3");
  assert!(screen.is_there("name-header-2") && !screen.is_there("name-header-3"));
  assert_eq!(screen.focus().as_deref(), Some("add-headers"));
}

#[test]
fn server_form_takes_a_client_out_again() {
  let stage = with(sentry(Vec::new(), Some(client())));
  let mut screen = opens(&stage, Some("Sentry"));
  clicks(&mut screen, "server-more");
  assert_eq!(screen.value("server-client-id"), "simpleharness");
  assert_eq!(screen.value("server-scopes"), "tickets:read tickets:write");
  types(&mut screen, "server-client-id", "");
  types(&mut screen, "server-scopes", "");
  clicks(&mut screen, "server-save");
  assert_eq!(are_wrong(&mut screen), ["server-client-id"]);
  clicks(&mut screen, "replace-client-secret");
  clicks(&mut screen, "server-save");
  let form = sent(&stage);
  assert!(
    matches!(form.server.place, ServerPlace::Web { client: None, .. }),
    "{form:?}"
  );
}

#[test]
fn server_form_does_not_drop_a_client_secret_without_a_word() {
  const EMPTY: &str = "Type the new secret, or take out the client ID and the scopes as well.";
  let stage = with(sentry(Vec::new(), Some(client())));
  let mut screen = opens(&stage, Some("Sentry"));
  clicks(&mut screen, "server-more");
  clicks(&mut screen, "replace-client-secret");
  types(&mut screen, "server-scopes", "tickets:read");
  assert!(!screen.shows(EMPTY));
  clicks(&mut screen, "server-save");
  assert!(screen.shows(EMPTY));
  assert_eq!(are_wrong(&mut screen), ["value-client-secret"]);
  assert_eq!(asked(&stage), [""; 0]);
  types(&mut screen, "value-client-secret", TOKEN);
  assert!(!screen.shows(EMPTY));
  clicks(&mut screen, "server-save");
  assert_eq!(sent(&stage).typed.len(), 1);

  let public = Client {
    secret: None,
    ..client()
  };
  let stage = with(sentry(Vec::new(), Some(public)));
  let mut screen = opens(&stage, Some("Sentry"));
  clicks(&mut screen, "server-more");
  types(&mut screen, "server-scopes", "tickets:read");
  clicks(&mut screen, "server-save");
  assert_eq!(asked(&stage), ["change Sentry to Sentry"], "it never had one");
}

#[test]
fn server_form_never_shows_a_locked_value_and_keeps_it_until_it_closes() {
  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  fails(&stage, "Sentry", unauthorized());
  screen.awaits("refused this value");
  assert_eq!(screen.value(AUTHORIZATION), TOKEN);
  clicks(&mut screen, AUTHORIZATION);
  for keys in [["Ctrl+A", "Ctrl+C"], ["Ctrl+A", "Ctrl+X"]] {
    keys.into_iter().for_each(|key| screen.key(key));
    assert_eq!(screen.copied(), None);
  }
  assert_eq!(screen.value(AUTHORIZATION), TOKEN);
  assert_eq!(screen.text(AUTHORIZATION), TOKEN, "the field reads as what it hides");
  assert_eq!(screen.texts().matches(TOKEN).count(), 1);
  for id in [AUTHORIZATION, "header-1", "lock-header-1", "server-form"] {
    for what in ["name", "description", "value", "valuetext"] {
      let said = screen.said(id, &format!("a11y_{what}")).unwrap_or_default();
      assert!(!said.contains(TOKEN), "{what} of {id}");
    }
  }
  assert!(!format!("{:?}", stage.asked(|ask| Some(ask.clone()))).contains(TOKEN));
}

#[test]
fn server_form_can_be_closed_but_not_changed_while_it_connects() {
  let stage = Stage::drawn();
  let mut screen = tries_sentry(&stage);
  for id in ["server-name", "server-address", "name-header-1", AUTHORIZATION] {
    screen.click(id);
    screen.write("other");
    screen.settle();
  }
  for id in ["server-runs-segment-2", "add-headers", "remove-header-2", "server-save"] {
    screen.click(id);
    screen.settle();
  }
  assert_eq!(screen.value("server-name"), "Sentry");
  assert_eq!(screen.value("server-address"), SITE);
  assert_eq!(screen.value("name-header-1"), "Authorization");
  assert_eq!(screen.value(AUTHORIZATION), TOKEN);
  assert!(screen.is_there("remove-header-2") && !screen.is_there("header-3"));
  assert_eq!(asked(&stage), ["add Sentry"]);
  screen.click("server-cancel");
  screen.settle();
  assert!(!is_open(&screen));
}

#[test]
fn server_form_is_filled_in_with_the_keyboard() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  assert_eq!(screen.focus().as_deref(), Some("server-name"));
  screen.write("Sentry");
  for id in ["server-runs-segment", "server-address"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.write(SITE);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("add-headers"));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("name-header-1"));
  screen.write("X-Team");
  for id in ["value-header-1", "lock-header-1", "remove-header-1"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.ids("name-"), [""; 0]);
  assert_eq!(screen.focus().as_deref(), Some("add-headers"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("server-more"));
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("server-client-id"));
  for id in [
    "server-client-id",
    "value-client-secret",
    "server-scopes",
    "server-time",
  ] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
    assert!(screen.in_view(id), "{id}");
  }
  for id in ["server-cancel", "server-save"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.key("Enter");
  screen.settle();
  assert_eq!(asked(&stage), ["add Sentry"]);
  fails(&stage, "Sentry", told!("server.silent"));
  screen.awaits("it does not answer");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("server-address"));
}

#[test]
fn server_form_holds_many_and_long_ones() {
  let long = "TIMETABLES_OF_ALL_HARBOURS_".repeat(10);
  let headers = (0..100).map(|at| Field {
    name: format!("X-{at}"),
    value: Value::Open("ferry-times ".repeat(300)),
  });
  let mut server = sentry(headers.collect(), None);
  server.name = long.clone();
  let stage = with(server);
  let mut screen = opens(&stage, Some(&long));
  assert_eq!(screen.sticks_out_of("server-form"), [""; 0]);
  assert!(screen.in_view("server-save"));
  types(&mut screen, "name-header-100", "X Y");
  screen.click("server-save");
  screen.settle();
  assert!(screen.in_view("name-header-100"));
  types(
    &mut screen,
    "server-address",
    "https://an.unusually.long.address.example.com/".repeat(20).as_str(),
  );
  assert_eq!(screen.sticks_out_of("server-form"), [""; 0]);
}

#[test]
fn server_form_renders_nothing_for_what_is_typed() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  screen.click("server-address");
  screen.settle();
  let renders = screen.renders(|screen| {
    screen.write("/another");
    screen.settle();
  });
  assert!(!renders.keys().any(|name| name.contains("ServerForm")), "{renders:?}");
}

#[test]
fn server_form_is_that_of_the_drawing() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  fills_in_sentry(&mut screen);
  measures(
    &mut screen,
    &[
      ("server-form", 488.0, 151.0, 560.0, 598.0),
      ("server-name", 512.0, 243.0, 512.0, 36.0),
      ("server-runs", 512.0, 319.0, 512.0, 36.0),
      ("server-address", 512.0, 395.0, 512.0, 36.0),
      ("header-1", 512.0, 509.0, 512.0, 36.0),
      ("header-2", 512.0, 553.0, 512.0, 36.0),
      ("server-more", 512.0, 649.0, 512.0, 28.0),
    ],
  );
}

pub fn has_all_options(screen: &mut Screen) {
  types(screen, "server-name", "Tickets");
  types(screen, "server-address", "https://tickets.example.com/mcp");
  adds(screen, "header-1", "X-Team", "timetables", false);
  adds(screen, "header-2", "X-Region", "eu-north", false);
  adds(screen, "header-3", "X-Gateway-Key", TOKEN, true);
  clicks(screen, "server-more");
  types(screen, "server-client-id", "simpleharness");
  types(screen, "value-client-secret", "a-secret-of-some");
  types(screen, "server-scopes", "tickets:read tickets:write");
  clicks(screen, "server-time");
  screen.scroll("server-form", 2000.0);
  screen.settle();
  screen.leave();
}

#[test]
fn server_form_is_that_of_the_drawing_with_all_options() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, None);
  has_all_options(&mut screen);
  measures(
    &mut screen,
    &[
      ("server-form", 488.0, 100.0, 560.0, 700.0),
      ("server-client-id", 512.0, 497.0, 248.0, 36.0),
      ("value-client-secret", 776.0, 497.0, 248.0, 36.0),
      ("server-scopes", 512.0, 573.0, 512.0, 36.0),
      ("server-time", 512.0, 675.0, 512.0, 36.0),
    ],
  );
}

#[test]
fn server_form_is_that_of_the_drawing_on_this_computer() {
  let stage = postgres_as_drawn();
  let mut screen = opens(&stage, Some("Postgres"));
  measures(
    &mut screen,
    &[
      ("server-form", 488.0, 100.0, 560.0, 700.0),
      ("server-command", 512.0, 344.0, 512.0, 36.0),
      ("server-folder", 512.0, 446.0, 512.0, 36.0),
      ("variable-1", 512.0, 560.0, 512.0, 36.0),
      ("variable-2", 512.0, 604.0, 512.0, 36.0),
      ("server-more", 512.0, 700.0, 512.0, 28.0),
    ],
  );
}

#[track_caller]
fn measures(screen: &mut Screen, drawn: &[(&str, f32, f32, f32, f32)]) {
  let own: Vec<_> = drawn
    .iter()
    .map(|(id, ..)| {
      let bounds = screen.bounds(id);
      (*id, bounds.x, bounds.y, bounds.width, bounds.height)
    })
    .collect();
  assert_eq!(own, drawn);
}
