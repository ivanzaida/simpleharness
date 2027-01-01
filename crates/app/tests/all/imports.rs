use std::sync::Arc;
use std::time::Duration;

use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::import::{Found, Hurdle, Origin, Program};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::told::Told;

use crate::support::screen::Screen;
use crate::support::stage::Stage;

const SECOND: Duration = Duration::from_secs(1);
const BOX: &str = "message-text";

fn found(name: &str, place: &str, programs: &[Program]) -> Found {
  let origin = |program: &Program| Origin {
    program: *program,
    project: None,
  };
  Found {
    id: name.to_lowercase(),
    name: name.to_owned(),
    place: place.to_owned(),
    origins: programs.iter().map(origin).collect(),
    signs_in_again: false,
    hurdle: None,
  }
}

fn as_drawn() -> Vec<Found> {
  use Program::{ClaudeCode, Codex, Dsh};
  let mut figma = found("Linear", "mcp.linear.app", &[ClaudeCode]);
  figma.signs_in_again = true;
  let mut sentry = found("Sentry", "mcp.sentry.dev", &[Codex]);
  sentry.hurdle = Some(Hurdle::SameName);
  vec![
    found("Harbours", "api.harbours.example", &[ClaudeCode, Codex]),
    figma,
    found("Tides", "uvx tides-mcp", &[Codex]),
    found("Maps", "npx @maps/mcp", &[Codex, Dsh]),
    sentry,
  ]
}

fn stage(servers: Vec<Found>) -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| world.importable.servers = servers);
  stage
}

fn is_open(screen: &Screen) -> bool {
  let open = screen.desk.dialogs.all().get_untracked();
  open
    .iter()
    .any(|opened| matches!(opened.dialog(), Dialog::ImportServers { .. }))
}

#[track_caller]
fn opens(screen: &mut Screen) {
  screen.until("the window for the import", |screen| is_open(screen));
  screen.settle();
}

fn page<'s>(stage: &'s Stage) -> Screen<'s> {
  stage.change(|world| world.saw_import = true);
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::Servers));
  screen.awaits_id("add-server");
  screen.settle();
  screen
}

fn imported(stage: &Stage) -> Vec<Vec<String>> {
  stage.asked(|ask| match ask {
    Ask::Import(ids) => Some(ids.clone()),
    _ => None,
  })
}

fn looks(stage: &Stage) -> usize {
  let looks = stage.asked(|ask| matches!(ask, Ask::Importable { at_start: false }).then_some(()));
  looks.len()
}

fn is_ticked(screen: &mut Screen, id: &str) -> Option<String> {
  screen.said(&format!("import-{id}"), "a11y_checked")
}

#[test]
fn import_is_offered_once_when_the_app_starts() {
  let stage = stage(as_drawn());
  let mut screen = Screen::on(&stage);
  opens(&mut screen);
  screen.picture("import-servers");
  assert!(screen.shows("Import MCP servers?"));
  assert!(screen.shows("Import 4"));
  for (id, says) in [
    ("harbours", "Claude Code, Codex"),
    ("linear", "Claude Code, sign in again"),
    ("maps", "Codex, dsh"),
    ("sentry", "another one has this name"),
  ] {
    let row = screen.text(&format!("import-{id}"));
    assert!(row.contains(says), "{row}");
  }
  assert_eq!(is_ticked(&mut screen, "maps").as_deref(), Some("true"));
  assert_eq!(is_ticked(&mut screen, "sentry").as_deref(), Some("false"));
  assert!(stage.world(|world| world.saw_import), "whatever the answer");
  screen.key("Escape");
  screen.settle();
  assert!(!is_open(&screen));
  assert_eq!(imported(&stage), Vec::<Vec<String>>::new());

  let mut again = Screen::on(&stage);
  again.wait(20 * SECOND);
  again.settle();
  assert!(!is_open(&again));
}

#[test]
fn import_is_not_offered_where_nothing_is_found() {
  let stage = stage(Vec::new());
  let mut screen = Screen::on(&stage);
  screen.wait(20 * SECOND);
  screen.settle();
  assert!(!is_open(&screen));
  assert!(!stage.world(|world| world.saw_import));
}

#[test]
fn import_waits_until_no_other_dialog_is_open_and_nobody_writes() {
  let stage = stage(as_drawn());
  let held = stage.holds(|ask| matches!(ask, Ask::Importable { .. }));
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.desk.dialogs.open(Dialog::Search);
  held.go();
  screen.settle();
  for _ in 0..10 {
    screen.wait(SECOND);
    screen.settle();
  }
  assert!(!is_open(&screen));
  screen.desk.dialogs.close_all();
  screen.settle();
  screen.click(BOX);
  for _ in 0..10 {
    screen.write("a");
    screen.key("b");
    screen.wait(SECOND);
    screen.settle();
  }
  assert!(!is_open(&screen), "somebody writes");
  for _ in 0..8 {
    screen.wait(SECOND);
    screen.settle();
  }
  opens(&mut screen);
}

#[test]
fn servers_that_are_ticked_are_imported() {
  let stage = stage(as_drawn());
  let mut screen = page(&stage);
  // lurq 0.91 learns only by painting where a page that scrolls lies, and takes a press on the button for one on its bar.
  screen.resize(1536, 1200);
  screen.settle();
  assert!(screen.shows("5 more in Claude Code, Codex and dsh"));
  screen.picture("servers-to-import");
  screen.click("import-servers");
  opens(&mut screen);
  for id in ["import-harbours", "import-sentry"] {
    screen.click(id);
    screen.settle();
  }
  assert!(screen.shows("Import 4"));
  screen.click("import");
  screen.until("it is closed", |screen| !is_open(screen));
  assert_eq!(imported(&stage), [["linear", "maps", "sentry", "tides"]]);
  screen.awaits("1 more in Claude Code and Codex");
  assert!(screen.is_there("server-maps"));
  screen.settle();
  screen.click("import-servers");
  opens(&mut screen);
  screen.click("import-harbours");
  screen.settle();
  assert!(screen.is_dimmed("import"), "nothing is ticked");
  screen.click("import-harbours");
  screen.settle();
  screen.click("import");
  screen.until("nothing is left", |screen| !screen.is_there("import-servers"));
}

#[test]
fn import_that_was_opened_by_hand_is_not_offered_again() {
  let stage = stage(as_drawn());
  let held = stage.holds(|ask| matches!(ask, Ask::Importable { .. }));
  let mut screen = Screen::on(&stage);
  screen.click(BOX);
  screen.write("a");
  screen.key("b");
  held.go();
  screen.settle();
  assert!(!is_open(&screen), "somebody writes");
  let found = Arc::new(stage.world(|world| world.importable.clone()));
  screen.desk.dialogs.open(Dialog::ImportServers { found });
  opens(&mut screen);
  screen.click("not-now");
  screen.settle();
  // As if the runner had not heard that it was seen.
  stage.change(|world| world.saw_import = false);
  for _ in 0..20 {
    screen.wait(SECOND);
    screen.settle();
  }
  assert!(!is_open(&screen));
}

#[test]
fn import_that_waited_shows_what_is_there_by_then() {
  let stage = stage(as_drawn());
  let held = stage.holds(|ask| matches!(ask, Ask::Importable { .. }));
  let mut screen = Screen::on(&stage);
  screen.click(BOX);
  screen.write("a");
  screen.key("b");
  held.go();
  screen.settle();
  assert!(!is_open(&screen), "somebody writes");
  stage.change(|world| world.saw_import = true);
  for _ in 0..20 {
    screen.wait(SECOND);
    screen.settle();
  }
  assert!(!is_open(&screen), "another window has shown it");
}

#[test]
fn only_the_row_that_is_ticked_is_drawn_again() {
  let stage = stage(as_drawn());
  let mut screen = page(&stage);
  screen.click("import-servers");
  opens(&mut screen);
  screen.hover("import-tides");
  screen.settle();
  let renders = screen.renders(|screen| {
    screen.click("import-tides");
    screen.settle();
  });
  let of = |name: &str| {
    let mut all = renders.iter().filter(|(own, _)| own.ends_with(name));
    all.next().map_or(0, |(_, many)| *many)
  };
  assert_eq!((of("Line"), of("List"), of("Bottom")), (1, 0, 1), "{renders:?}");
}

#[test]
fn nothing_is_imported_by_not_now_and_the_cross() {
  for way in ["not-now", "dialog-close"] {
    let stage = stage(as_drawn());
    let mut screen = page(&stage);
    screen.click("import-servers");
    opens(&mut screen);
    screen.click(way);
    screen.settle();
    assert!(!is_open(&screen), "{way}");
    assert_eq!(imported(&stage).len(), 0, "{way}");
    assert_eq!(stage.world(|world| world.importable.servers.len()), 5);
  }
}

#[test]
fn page_leads_to_the_reason_if_none_can_be_imported() {
  let mut old = found("Old", "old.example", &[Program::Codex]);
  old.hurdle = Some(Hurdle::Kind);
  let stage = stage(vec![old]);
  let mut screen = page(&stage);
  assert!(screen.shows("1 server in your other programs can’t be imported"));
  screen.click("import-servers");
  opens(&mut screen);
  assert!(screen.shows("this kind isn’t supported"));
  assert!(screen.is_dimmed("import"));
}

#[test]
fn servers_that_cannot_be_imported_say_why_and_take_no_press() {
  let hinder = |name: &str, hurdle| Found {
    hurdle: Some(hurdle),
    ..found(name, "", &[Program::Codex])
  };
  let mut servers = as_drawn();
  servers.truncate(1);
  servers.push(hinder("Old", Hurdle::Kind));
  servers.push(hinder("Broken", Hurdle::Unreadable));
  servers.push(hinder("Needs", Hurdle::Needs("HARBOUR".to_owned())));
  let stage = stage(servers);
  let mut screen = page(&stage);
  assert!(screen.shows("1 more in Claude Code and Codex"));
  screen.click("import-servers");
  opens(&mut screen);
  for (id, why) in [
    ("import-old", "this kind isn’t supported"),
    ("import-broken", "can’t be read"),
    ("import-needs", "needs the variable HARBOUR"),
  ] {
    assert!(screen.text(id).contains(why));
    screen.click(id);
    screen.settle();
  }
  assert!(screen.shows("Import 1"));
}

#[test]
fn page_tells_what_cannot_be_read() {
  let stage = Stage::drawn();
  let why = "`config.toml` of Codex cannot be read, so its servers are missing here.";
  stage.change(|world| world.importable.unread = vec![Told::said(why)]);
  let mut screen = page(&stage);
  assert!(screen.shows("of Codex cannot be read"));
  assert!(!screen.is_there("import-servers"));
}

#[test]
fn files_are_read_when_the_page_opens_and_not_all_the_time() {
  let stage = stage(as_drawn());
  let mut screen = page(&stage);
  screen.wait(600 * SECOND);
  screen.settle();
  assert_eq!(looks(&stage), 1);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  screen.desk.places.go(Place::Settings(Page::Servers));
  screen.awaits_id("import-servers");
  assert_eq!(looks(&stage), 2);
}

#[test]
fn window_stays_with_the_reason_if_a_server_was_not_imported() {
  let stage = stage(as_drawn());
  let mut screen = page(&stage);
  screen.click("import-servers");
  opens(&mut screen);
  screen.click("import-linear");
  screen.settle();
  stage.change(|world| {
    world.importable.servers.truncate(2);
    let new = found("New", "npx new", &[Program::Codex]);
    world.importable.servers.push(new);
  });
  stage.answers(|ask| match ask {
    Ask::Import(_) => Some(Ok(Reply::Imported(vec![Told::said(
      "`Harbours` was not imported: it is so.",
    )]))),
    _ => None,
  });
  screen.click("import");
  screen.awaits("was not imported: it is so.");
  screen.settle();
  assert!(is_open(&screen));
  assert!(screen.shows("Import 1"), "the list is read anew");
  assert!(!screen.is_there("import-maps"));
  assert_eq!(is_ticked(&mut screen, "harbours").as_deref(), Some("true"));
  assert_eq!(
    is_ticked(&mut screen, "linear").as_deref(),
    Some("false"),
    "it was left out"
  );
  assert_eq!(is_ticked(&mut screen, "new").as_deref(), Some("false"));
}

#[test]
fn long_list_scrolls_between_its_title_and_its_buttons() {
  let many = (1..=60).map(|number| found(&format!("Harbour {number}"), "npx harbour", &[Program::Codex]));
  let stage = stage(many.collect());
  let mut screen = Screen::on(&stage);
  opens(&mut screen);
  screen.picture("import-many-servers");
  assert!(screen.in_view("import") && !screen.in_view("import-harbour 60"));
  screen.scroll("import-harbour 1", 3000.0);
  screen.settle();
  assert!(screen.in_view("import") && screen.in_view("import-harbour 60"));
}

#[test]
fn secrets_in_an_address_and_a_command_are_not_shown() {
  use simpleharness_link::server::ServerPlace;

  let stage = Stage::drawn();
  stage.change(|world| {
    for server in &mut world.settings.servers {
      match &mut server.place {
        ServerPlace::Web { url, .. } => url.set_query(Some("api_key=made-up-key")),
        ServerPlace::Program { arguments, .. } => arguments.push("--token=made-up-key".to_owned()),
      }
    }
  });
  let mut screen = page(&stage);
  assert!(screen.shows("***"));
  assert!(!screen.texts().contains("made-up-key"));
  for server in stage.world(|world| world.settings.servers.clone()) {
    screen.desk.dialogs.open(Dialog::RemoveServer { server: server.name });
    screen.settle();
    assert!(!screen.texts().contains("made-up-key"));
  }
}
