use std::time::Duration;

use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::chat::{Now, Outcome};
use simpleharness_link::import::{Found, Origin, Program};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::settings::{Change, KeptSecret};
use simpleharness_link::storage::{Stands, Storage, Target};
use simpleharness_link::told::Told;
use simpleharness_ui::motion::{FOLDS, LINE_GROWS, OPENS};
use simpleharness_ui::screen;

use crate::support::scene::{CSV, DUPLICATES, FERRY_TIMES, LINKS, OLLAMA, OPENROUTER, PARSER, SEARCH, stands};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const WHY: &str = "The settings cannot be saved: the disk is full.";
const DATA: &str = r"E:\code\ferry-data";

fn page(stage: &Stage, page: Page) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(page));
  screen.settle();
  screen
}

fn shows(stage: &Stage, dialog: Dialog) -> Screen<'_> {
  let mut screen = page(stage, Page::General);
  screen.desk.dialogs.open(dialog);
  screen.settle();
  screen
}

fn top(id: &'static str) -> impl Fn(&mut screen::Screen) -> f32 {
  move |screen| screen.bounds(id).y
}

/// A dialog stands in the middle, and with its height all in it moves.
fn between(above: &'static str, below: &'static str) -> impl Fn(&mut screen::Screen) -> f32 {
  move |screen| screen.bounds(below).y - screen.bounds(above).y
}

fn secret(id: &str) -> KeptSecret {
  KeptSecret {
    id: id.to_owned(),
    key: format!("secret/{id}"),
    name: id.to_uppercase(),
    purpose: String::new(),
    project: None,
    used: None,
  }
}

#[test]
fn moving_rows_of_a_refusal_open_and_fold() {
  let stage = Stage::drawn();
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), WHY);
  let mut general = page(&stage, Page::General);
  general.glides(OPENS, top("notify"), |screen| screen.click("mode-autopilot"));
  assert!(general.shows(WHY));
  general.glides(FOLDS, top("notify"), |screen| screen.click("mode-write"));
  assert!(!general.shows(WHY));
}

#[test]
fn moving_rows_of_trusted_folders_and_secrets_open_and_fold() {
  let stage = Stage::drawn();
  let mut project = page(&stage, Page::Project(FERRY_TIMES.to_owned()));
  let below = top("add-secret");
  project.glides(FOLDS, &below, |screen| screen.click(&format!("remove-folder-{DATA}")));
  stage.picks(DATA);
  project.glides(OPENS, &below, |screen| screen.click("add-folder"));

  let high = |screen: &mut screen::Screen| screen.bounds("secrets").height;
  let add = |id: &str| stage.change(|world| world.settings.secrets.push(secret(id)));
  project.glides(OPENS, high, |_| {
    add("one");
    add("two");
  });
  project.glides(FOLDS, high, |_| {
    stage.change(|world| world.settings.secrets.truncate(1))
  });
}

#[test]
fn moving_rows_of_accounts_and_servers_fold() {
  let stage = Stage::drawn();
  let mut agents = page(&stage, Page::Agents);
  let is_gone = |account: &str| {
    stage.change(|world| world.settings.accounts.retain(|own| own.id != account));
  };
  agents.glides(FOLDS, top("delegation"), |_| is_gone(OPENROUTER));
  agents.glides(FOLDS, top("delegation"), |_| is_gone(OLLAMA));

  let mut servers = page(&stage, Page::Servers);
  servers.glides(FOLDS, top("server-postgres"), |_| {
    stage.change(|world| {
      world.settings.servers.remove(0);
      world.servers.remove(0);
    });
  });
}

#[test]
fn moving_rows_of_the_form_for_a_command_open_and_fold() {
  let stage = Stage::drawn();
  let mut general = page(&stage, Page::General);
  let high = |screen: &mut screen::Screen| screen.bounds("commands").height;
  general.resize(1536, 2400);
  general.settle();
  general.glides(OPENS, high, |screen| screen.click("new-command"));
  general.glides(FOLDS, high, |screen| screen.click("cancel-command"));
}

#[test]
fn moving_rows_of_an_account_that_is_added_open_and_fold() {
  let stage = Stage::drawn();
  let mut screen = shows(&stage, Dialog::AddAccount { agent: None });
  let high = between("account-name", "account-add");
  for (agent, lasts) in [("add-another-api", OPENS), ("add-to-DeepSeek", FOLDS)] {
    screen.click("account-agent");
    screen.settle();
    screen.glides(lasts, &high, |screen| screen.click(agent));
  }

  let mut screen = shows(
    &stage,
    Dialog::EditApi {
      name: "OpenRouter".to_owned(),
    },
  );
  screen.click("api-address");
  screen.key("Ctrl+A");
  screen.write("nowhere");
  let high = |screen: &mut screen::Screen| screen.bounds("edit-api").height;
  screen.glides(LINE_GROWS, high, |screen| screen.click("api-save"));
}

#[test]
fn moving_rows_of_the_server_form_open_and_fold() {
  let stage = Stage::drawn();
  let mut screen = shows(&stage, Dialog::Server { server: None });
  let all = between("server-name", "server-save");
  screen.glides(OPENS, &all, |screen| screen.click("server-more"));
  assert!(screen.in_view("server-time"));
  assert_eq!(screen.turned("server-more"), 90.0);
  screen.glides(FOLDS, &all, |screen| screen.click("server-more"));
  assert_eq!(screen.turned("server-more"), 0.0);
  let pairs = between("add-headers", "server-more");
  screen.glides(OPENS, &pairs, |screen| screen.click("add-headers"));
  screen.glides(FOLDS, &pairs, |screen| screen.click("remove-header-1"));
}

#[test]
fn moving_rows_below_a_wrong_name_are_there_once_it_is_said() {
  let stage = Stage::drawn();
  let mut screen = shows(&stage, Dialog::Server { server: None });
  screen.click("add-headers");
  screen.write("X Y");
  screen.click("add-headers");
  screen.write("X-Other");
  screen.settle();
  let next = between("name-header-1", "name-header-2");
  screen.glides(OPENS, &next, |screen| screen.click("server-save"));
  screen.click("name-header-1");
  screen.key("Ctrl+A");
  screen.glides(FOLDS, &next, |screen| screen.write("X"));

  screen.click("name-header-1");
  screen.write(" Y");
  screen.click("server-save");
  screen.after(Duration::ZERO);
  screen.after(OPENS / 2);
  let half = next(&mut screen);
  screen.click("name-header-1");
  screen.key("Ctrl+A");
  screen.write("X");
  screen.after(Duration::ZERO);
  assert_eq!(next(&mut screen), half, "it turns round from where it is");
  screen.after(FOLDS);
  screen.after(Duration::ZERO);
  let ends = next(&mut screen);
  screen.rest();
  assert_eq!(next(&mut screen), ends);
}

#[test]
fn moving_rows_that_make_the_server_form_scroll_push_no_field_at_once() {
  const STEP: Duration = Duration::from_millis(4);
  let stage = Stage::drawn();
  let mut screen = shows(&stage, Dialog::Server { server: None });
  screen.resize(1536, 900);
  screen.settle();
  screen.hold_still();
  let first = between("server-form", "server-name");
  let steps = |screen: &mut Screen, id: &str| {
    let from = first(screen);
    screen.click(id);
    screen.after(Duration::ZERO);
    let (mut before, mut most) = (from, 0.0_f32);
    for _ in 0..100 {
      let now = first(screen);
      most = most.max((now - before).abs());
      before = now;
      screen.after(STEP);
    }
    (most, before - from)
  };
  let mut has_moved = 0.0_f32;
  for _ in 0..6 {
    let (most, moved) = steps(&mut screen, "add-headers");
    assert!(most <= 6.0, "{most} at once");
    has_moved = has_moved.max(moved.abs());
  }
  assert!(has_moved > 10.0, "it has begun to scroll");
  for at in (1..=6).rev() {
    let (most, _) = steps(&mut screen, &format!("remove-header-{at}"));
    assert!(most <= 6.0, "{most} at once");
  }
}

#[test]
fn moving_rows_lose_nothing_that_is_typed_or_pressed_on_their_way() {
  let stage = Stage::drawn();
  let mut screen = shows(&stage, Dialog::Server { server: None });
  screen.hold_still();
  screen.click("add-headers");
  assert_eq!(screen.focus().as_deref(), Some("name-header-1"));
  screen.write("X-Team");
  screen.after(OPENS / 4);
  screen.click("add-headers");
  screen.write("X-Other");
  screen.rest();
  let names = ["name-header-1", "name-header-2"].map(|id| screen.value(id));
  assert_eq!(names, ["X-Team", "X-Other"]);
  for _ in 0..3 {
    screen.click("server-more");
    screen.after(OPENS / 4);
  }
  screen.rest();
  assert!(screen.is_there("server-time"));
}

#[test]
fn moving_rows_that_reach_below_the_edge_take_the_view_along() {
  let stage = Stage::drawn();
  let mut screen = shows(&stage, Dialog::Server { server: None });
  screen.resize(1200, 520);
  screen.settle();
  screen.hold_still();
  screen.scroll("server-form", 400.0);
  screen.rest();
  let mut before = screen.bounds("server-more").y;
  let begins = before;
  screen.click("server-more");
  for _ in 0..16 {
    screen.after(Duration::from_millis(16));
    let now = screen.bounds("server-more").y;
    assert!(now <= before, "{now} after {before}");
    before = now;
  }
  assert!(before < begins, "it goes up to make room");
  assert!(screen.in_view("server-more") && screen.in_view("server-client-id"));
}

#[test]
fn moving_rows_of_what_is_wrong_open_and_fold() {
  let stage = Stage::drawn();
  let mut screen = shows(
    &stage,
    Dialog::RemoveServer {
      server: "GitHub".to_owned(),
    },
  );
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), WHY);
  let high = |screen: &mut screen::Screen| screen.bounds("remove-server").height;
  screen.glides(OPENS, high, |screen| screen.click("remove"));
  assert!(screen.shows(WHY));
}

fn moves_the_data() -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.storage = Some(Storage {
      folder: r"D:\apps\data".into(),
      size: Some(1),
      stands: Stands::AtRest,
    });
    world.room_there = Some(Target {
      folder: r"E:\data".into(),
      free: 3,
      size: 1,
    });
  });
  stage
}

#[test]
fn moving_rows_of_what_the_data_wait_for_open_and_fold() {
  let stage = moves_the_data();
  for chat in [CSV, PARSER, DUPLICATES, LINKS, SEARCH] {
    stage.chat(chat, |chat| {
      stands(chat, Now::Waiting, None);
      chat.tasks.clear();
    });
  }
  let mut screen = shows(&stage, Dialog::MoveDataWaits { to: r"E:\data".into() });
  let high = |screen: &mut screen::Screen| screen.bounds("move-waits").height;
  let done = |chat| stage.chat(chat, |chat| stands(chat, Now::Idle, Some(Outcome::Done)));
  screen.glides(OPENS, high, |screen| screen.click("move-more"));
  screen.glides(FOLDS, high, |_| done(PARSER));
  screen.glides(FOLDS, high, |_| {
    [CSV, DUPLICATES, LINKS, SEARCH].into_iter().for_each(done)
  });
}

#[test]
fn moving_rows_of_the_window_for_the_data_open_when_it_is_refused() {
  let stage = moves_the_data();
  for chat in [CSV, PARSER] {
    stage.chat(chat, |chat| {
      stands(chat, Now::Idle, Some(Outcome::Done));
      chat.tasks.clear();
    });
  }
  stage.refuses(|ask| matches!(ask, Ask::MoveData { .. }), WHY);
  let target = stage.world(|world| world.room_there.clone().unwrap());
  let mut screen = shows(&stage, Dialog::MoveData { target });
  let high = |screen: &mut screen::Screen| screen.bounds("move").height;
  screen.glides(OPENS, high, |screen| screen.click("move-begin"));
  assert!(screen.shows(WHY));
}

#[test]
fn moving_rows_of_an_import_open_and_fold() {
  let stage = Stage::drawn();
  let found = |name: &str| Found {
    id: name.to_lowercase(),
    name: name.to_owned(),
    place: "npx one".to_owned(),
    origins: vec![Origin {
      program: Program::Codex,
      project: None,
    }],
    signs_in_again: false,
    hurdle: None,
  };
  stage.change(|world| {
    world.saw_import = true;
    world.importable.servers = ["One", "Two", "Three"].map(found).into();
  });
  let mut screen = page(&stage, Page::Servers);
  screen.awaits_id("import-servers");
  screen.click("import-servers");
  screen.awaits_id("import-dialog");
  screen.settle();
  stage.answers(|ask| match ask {
    Ask::Import(_) => Some(Ok(Reply::Imported(vec![Told::said("`One` was not imported.")]))),
    _ => None,
  });
  let list = between("import-one", "import");
  screen.glides(OPENS, &list, |screen| {
    screen.click("import");
    screen.awaits("was not imported.");
  });
  stage.change(|world| world.importable.servers.truncate(1));
  screen.glides(FOLDS, &list, |screen| {
    screen.click("import");
    screen.until("the list is read anew", |screen| !screen.is_there("import-two"));
  });
}

#[test]
fn moving_rows_are_there_at_once_with_less_motion() {
  let stage = Stage::drawn();
  stage.refuses(|ask| matches!(ask, Ask::Change(Change::Mode(_))), WHY);
  let mut screen = page(&stage, Page::General);
  screen.hold_still();
  screen.reduce_motion();
  let before = screen.bounds("notify").y;
  screen.click("mode-autopilot");
  screen.settle();
  let after = screen.bounds("notify").y;
  assert!(after > before && screen.shows(WHY));
  assert_eq!(screen.draws_in(Duration::from_secs(1)), 0);
  assert_eq!(screen.bounds("notify").y, after);
}

#[test]
fn moving_rows_do_not_keep_a_dialog_that_is_closed() {
  let letters = |screen: &Screen| {
    let list = screen.drawn();
    let is_hidden = |order| {
      let mut layers = list.layers.iter();
      layers.any(|layer| layer.opacity == 0.0 && (layer.start_order..layer.end_order).contains(&order))
    };
    list.glyphs.iter().filter(|glyph| !is_hidden(glyph.order)).count()
  };
  let server = || "GitHub".to_owned();
  let stage = Stage::drawn();
  for dialog in [
    Dialog::Server { server: None },
    Dialog::Server { server: Some(server()) },
    Dialog::RemoveServer { server: server() },
    Dialog::AddAccount { agent: None },
  ] {
    let mut screen = page(&stage, Page::General);
    screen.hold_still();
    let of_the_page = letters(&screen);
    screen.desk.dialogs.open(dialog.clone());
    screen.settle();
    screen.rest();
    assert!(letters(&screen) > of_the_page, "{dialog:?}");
    screen.key("Esc");
    for _ in 0..12 {
      screen.after(Duration::from_millis(16));
      assert_eq!(letters(&screen), of_the_page, "{dialog:?}");
    }
  }
}
