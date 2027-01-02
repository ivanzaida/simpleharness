use std::mem;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use simpleharness_link::settings::General;
use simpleharness_link::tools::on;
use simpleharness_ui::accounts::Said;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{FOLDS, OPENS};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::servers::{On, Press, ServerDetails, ServerRow, built_in_tools, card};
use simpleharness_ui::theme::Shade;

use crate::accounts::{ink_before, ink_below};
use crate::controls::{Paper, both, rgb};
use crate::support::Screen;

const SETTINGS: (u32, u32) = (800, 700);
const REST: Duration = Duration::from_secs(1);
const THREE_LINES_OF_TOOLS: f32 = 80.0;
const PRINTED: &str = "OperationalError: port 5432 failed:\nConnection timed out.";

struct Shown {
  screen: Screen,
  servers: Arc<[Signal<ServerRow>]>,
  pressed: Arc<Mutex<Vec<String>>>,
}

impl Shown {
  fn of(size: (u32, u32), servers: impl IntoIterator<Item = ServerRow>) -> Self {
    let pressed = Arc::<Mutex<Vec<String>>>::default();
    let servers = servers.into_iter().map(|server| {
      let (pressed, id) = (pressed.clone(), server.id.clone());
      Signal::new(ServerRow {
        on_press: Arc::new(move |press| pressed.lock().unwrap().push(format!("{press:?} {id}"))),
        ..server
      })
    });
    let servers: Arc<[Signal<ServerRow>]> = servers.collect();
    let shown = servers.clone();
    let mut screen = Screen::of(size, move |ctx| {
      let servers = shown.iter().map(|server| {
        let server = server.get();
        (server.id.clone(), server)
      });
      Column::new()
        .id("all")
        .child(card(&Words::of(ctx), servers, None))
        .into()
    });
    screen.settle();
    Self {
      screen,
      servers,
      pressed,
    }
  }

  fn change(&mut self, at: usize, change: impl FnOnce(&mut ServerRow)) {
    self.servers[at].update(change);
    self.screen.settle();
  }

  fn pressed(&self) -> Vec<String> {
    mem::take(&mut self.pressed.lock().unwrap())
  }
}

fn server(id: &str, name: &str, place: &str) -> ServerRow {
  ServerRow {
    id: id.into(),
    name: name.to_owned(),
    place: place.to_owned(),
    said: None,
    helps: None,
    is_on: true,
    begins_open: false,
    details: ServerDetails::default(),
    busy: None,
    refused: None,
    row: ElementRef::new(),
    removes: ElementRef::new(),
    on_press: Arc::new(|_| {}),
  }
}

fn tools(many: usize) -> ServerDetails {
  ServerDetails {
    tools: (1..=many).map(|at| format!("tool_{at:02}")).collect(),
    ..ServerDetails::default()
  }
}

fn github() -> ServerRow {
  ServerRow {
    said: Some(Said::quiet("18 tools")),
    details: ServerDetails {
      can_reconnect: true,
      can_sign_out: true,
      ..tools(18)
    },
    ..server("github", "GitHub", "https://api.githubcopilot.com/mcp/")
  }
}

fn postgres() -> ServerRow {
  ServerRow {
    said: Some(Said::trouble("Can’t connect")),
    helps: Some(Press::Reconnect),
    details: ServerDetails {
      trouble: Some("The server ended before it was ready. It is started again by itself.".to_owned()),
      printed: PRINTED.into(),
      ..ServerDetails::default()
    },
    ..server("postgres", "Postgres", "uvx postgres-mcp --access-mode=restricted")
  }
}

fn figma() -> ServerRow {
  ServerRow {
    said: Some(Said::trouble("Not signed in")),
    helps: Some(Press::SignIn),
    ..server("figma", "Figma", "https://mcp.figma.com/mcp")
  }
}

#[test]
fn servers_have_the_measures_of_the_drawing() {
  let mut shown = Shown::of(SETTINGS, [github(), postgres(), figma()]);
  let screen = &mut shown.screen;
  for (id, top) in [("github", 0.0), ("postgres", 59.0), ("figma", 118.0)] {
    let row = screen.bounds(id);
    assert!((row.height - 59.0).abs() < 1.0, "{id} is {} high", row.height);
    assert!((row.y - top).abs() < 1.5, "{id} is at {}", row.y);
    assert_eq!((row.x, row.width), (0.0, 800.0), "{id}");
  }
  let switch = screen.bounds("switch-figma");
  assert_eq!((switch.x, switch.width, switch.height), (756.0, 28.0, 16.0));
  let button = screen.bounds("sign-in-figma");
  assert_eq!((button.x + button.width, button.height), (744.0, 28.0));
  screen.click("github");
  screen.settle();
  let all = screen.bounds("tools-github");
  let row = screen.bounds("github");
  assert_eq!((all.x, all.height), (40.0, 28.0));
  assert!(
    (all.y - (row.y + row.height) - THREE_LINES_OF_TOOLS).abs() < 1.5,
    "{all:?} below {row:?}"
  );
  let order = ["tools", "edit", "reconnect", "sign-out", "remove"].map(|press| format!("{press}-github"));
  for pair in order.windows(2) {
    let (one, next) = (screen.bounds(&pair[0]), screen.bounds(&pair[1]));
    assert_eq!((next.x, next.y), (one.x + one.width + 8.0, one.y), "{pair:?}");
  }
}

#[test]
fn servers_open_and_show_all_their_tools() {
  let mut shown = Shown::of(SETTINGS, [github(), figma()]);
  let screen = &mut shown.screen;
  assert_eq!(screen.said("github", "a11y_expanded").as_deref(), Some("false"));
  assert!(!screen.shows("tool_01") && !screen.is_there("remove-github"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("github"));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.said("github", "a11y_expanded").as_deref(), Some("true"));
  assert!(screen.shows("tool_09") && !screen.shows("tool_10"));
  assert_eq!(screen.label("tools-github"), "Show all 18 tools");
  for id in ["switch-github", "tools-github"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.key("Enter");
  screen.settle();
  assert!(screen.shows("tool_18"));
  assert_eq!(screen.label("tools-github"), "Show less");
  assert_eq!(screen.focus().as_deref(), Some("tools-github"));
  screen.click("tools-github");
  screen.settle();
  assert!(!screen.shows("tool_18"));
  screen.click("github");
  screen.settle();
  assert!(!screen.shows("tool_01"));
}

#[test]
fn servers_with_few_tools_or_none_have_no_button_for_all() {
  let few = ServerRow {
    details: tools(9),
    begins_open: true,
    ..server("few", "Postgres", "uvx postgres-mcp")
  };
  let off = ServerRow {
    is_on: false,
    begins_open: true,
    ..server("off", "Playwright", "npx -y @playwright/mcp@latest")
  };
  let screen = Shown::of(SETTINGS, [few, off]).screen;
  assert_eq!(screen.ids("tools-"), [""; 0]);
  for id in ["edit-few", "remove-few", "edit-off", "remove-off"] {
    assert!(screen.is_there(id), "{id}");
  }
  assert!(!screen.is_there("reconnect-few") && !screen.is_there("sign-out-few"));
}

#[test]
fn servers_that_failed_say_why_and_what_they_said() {
  let mut on_the_web = figma();
  on_the_web.details.trouble = Some("The sign-in took longer than five minutes.".to_owned());
  let mut shown = Shown::of(SETTINGS, [postgres(), on_the_web]);
  let screen = &mut shown.screen;
  screen.click("postgres");
  screen.settle();
  assert!(screen.shows("It is started again by itself."));
  assert!(screen.shows("What the server said") && screen.shows("Connection timed out."));
  let again = screen.ids("reconnect-");
  let again = again.iter().filter(|id| !id.ends_with("-label")).count();
  assert_eq!(again, 1, "it stands in the row alone");
  screen.click("printed-postgres-copy");
  assert_eq!(screen.copied().as_deref(), Some(PRINTED));
  screen.click("postgres");
  screen.click("figma");
  screen.settle();
  assert!(screen.shows("The sign-in took longer than five minutes."));
  assert!(!screen.shows("What the server said"));
  shown.change(0, |server| server.details.printed = "Another end".into());
  shown.screen.click("postgres");
  shown.screen.settle();
  assert!(shown.screen.shows("Another end") && !shown.screen.shows("Connection timed out."));
  shown.change(0, |server| server.details.printed = "The last end".into());
  assert!(shown.screen.shows("The last end"));
}

#[test]
fn servers_are_orange_only_where_something_is_wrong() {
  for (said, shade) in [
    (Said::quiet("6 tools"), Shade::Soft),
    (Said::waits("Connecting"), Shade::Soft),
    (Said::trouble("Can’t connect"), Shade::Attention),
  ] {
    let opened = ServerRow {
      said: Some(said),
      begins_open: true,
      ..postgres()
    };
    let refused = ServerRow {
      refused: Some("The runner has stopped.".to_owned()),
      ..figma()
    };
    let mut paper = Paper(Shown::of(SETTINGS, [opened, refused]).screen);
    paper.hold_still();
    for theme in both() {
      paper.theme.set(theme);
      paper.rest();
      assert_eq!(
        ink_before(&mut paper, "reconnect-postgres"),
        rgb(shade, theme),
        "{theme:?}"
      );
      for row in ["postgres", "figma"] {
        assert_eq!(
          ink_below(&mut paper, row),
          rgb(Shade::Attention, theme),
          "{row} {theme:?}"
        );
      }
    }
  }
}

#[test]
fn servers_say_what_is_pressed_without_opening() {
  let mut shown = Shown::of(SETTINGS, [github(), figma()]);
  for (press, id) in [
    (Press::SignIn, "sign-in-figma"),
    (Press::Cancel, "cancel-figma"),
    (Press::Reconnect, "reconnect-figma"),
  ] {
    shown.change(1, |server| (server.helps, server.busy) = (Some(press), None));
    shown.screen.wait(DOUBLE);
    shown.screen.click(id);
    assert_eq!(shown.pressed(), [format!("{press:?} figma")]);
    shown.change(1, |server| server.busy = Some(press));
    shown.screen.click(id);
    assert_eq!(shown.pressed(), [""; 0], "{id} is busy");
  }
  shown.screen.click("switch-figma");
  assert_eq!(shown.pressed(), ["Switch(false) figma"]);
  shown.change(1, |server| server.is_on = false);
  shown.screen.click("switch-figma");
  assert_eq!(shown.pressed(), ["Switch(true) figma"]);
  assert_eq!(shown.screen.said("figma", "a11y_expanded").as_deref(), Some("false"));
  shown.screen.click("github");
  shown.screen.settle();
  for id in ["edit", "reconnect", "sign-out", "remove"] {
    shown.screen.click(&format!("{id}-github"));
  }
  assert_eq!(
    shown.pressed(),
    ["Edit github", "Reconnect github", "SignOut github", "Remove github"]
  );
  assert_eq!(shown.screen.said("github", "a11y_expanded").as_deref(), Some("true"));
}

fn connects(server: &mut ServerRow) {
  server.said = Some(Said::waits("Connecting"));
  (server.helps, server.busy) = (None, None);
  server.details.can_reconnect = true;
}

fn fails(server: &mut ServerRow) {
  server.said = Some(Said::trouble("Can’t connect"));
  (server.helps, server.busy) = (Some(Press::Reconnect), None);
  server.details.can_reconnect = false;
}

fn waits_for_browser(server: &mut ServerRow) {
  server.said = Some(Said::waits("Waiting for your browser"));
  (server.helps, server.busy) = (Some(Press::Cancel), None);
}

fn is_signed_out(server: &mut ServerRow) {
  server.said = Some(Said::trouble("Not signed in"));
  (server.helps, server.busy) = (Some(Press::SignIn), None);
  server.details.can_sign_out = false;
}

type Change = fn(&mut ServerRow);

impl Shown {
  #[track_caller]
  fn tabs_to(&mut self, id: &str) {
    for _ in 0..20 {
      self.screen.key("Tab");
      if self.screen.focus().as_deref() == Some(id) {
        return;
      }
    }
    panic!("Tab does not come to {id}");
  }

  #[track_caller]
  fn leads(&mut self, steps: &[(Change, &str)]) {
    for (at, (change, focus)) in steps.iter().enumerate() {
      self.change(0, change);
      assert_eq!(self.screen.focus().as_deref(), Some(*focus), "step {at}");
    }
  }

  fn shows_the_focus(&self) -> bool {
    let row = self.servers[0].get_untracked().row;
    row.focus_visible_signal().get_untracked()
  }
}

#[test]
fn servers_keep_the_focus_where_a_second_enter_does_no_harm() {
  let mut shown = Shown::of(SETTINGS, [postgres(), github()]);
  shown.tabs_to("reconnect-postgres");
  shown.leads(&[
    (|server| server.busy = Some(Press::Reconnect), "reconnect-postgres"),
    (connects, "postgres"),
    (fails, "reconnect-postgres"),
    (connects, "postgres"),
  ]);
  assert!(shown.shows_the_focus());
  shown.leads(&[(is_signed_out, "postgres")]);

  shown.tabs_to("sign-in-postgres");
  shown.leads(&[
    (waits_for_browser, "postgres"),
    (is_signed_out, "sign-in-postgres"),
    (waits_for_browser, "postgres"),
  ]);
  shown.tabs_to("cancel-postgres");
  shown.leads(&[(is_signed_out, "sign-in-postgres"), (waits_for_browser, "postgres")]);
  shown.tabs_to("cancel-postgres");
  shown.leads(&[(connects, "postgres"), (fails, "postgres")]);
}

#[test]
fn servers_keep_the_focus_on_what_is_pressed_below_the_row() {
  let mut shown = Shown::of(SETTINGS, [github(), figma()]);
  shown.screen.click("github");
  shown.screen.settle();
  shown.tabs_to("reconnect-github");
  shown.leads(&[
    (
      |server| server.refused = Some("The runner has stopped.".to_owned()),
      "reconnect-github",
    ),
    (|server| server.refused = None, "reconnect-github"),
    (connects, "reconnect-github"),
    (|server| server.details.tools = Arc::default(), "reconnect-github"),
    (fails, "reconnect-github"),
    (connects, "reconnect-github"),
  ]);
  shown.tabs_to("sign-out-github");
  shown.leads(&[(is_signed_out, "github")]);
}

#[test]
fn servers_leave_the_focus_on_a_row_that_was_opened_meanwhile() {
  let mut shown = Shown::of(SETTINGS, [postgres()]);
  shown.tabs_to("reconnect-postgres");
  shown.leads(&[(connects, "postgres")]);
  shown.screen.key("Enter");
  shown.screen.settle();
  assert!(
    shown.screen.is_there("reconnect-postgres"),
    "it stands below the row now"
  );
  assert_eq!(shown.screen.focus().as_deref(), Some("postgres"));
}

#[test]
fn servers_keep_the_focus_of_the_pointer_without_showing_it() {
  let mut shown = Shown::of(SETTINGS, [postgres()]);
  shown.screen.click("reconnect-postgres");
  shown.leads(&[(connects, "postgres")]);
  assert!(!shown.shows_the_focus());
}

#[test]
fn servers_leave_the_focus_on_the_switch_as_the_button_beside_it_comes_and_goes() {
  let mut shown = Shown::of(SETTINGS, [postgres()]);
  shown.tabs_to("switch-postgres");
  let is_off = |server: &mut ServerRow| (server.helps, server.is_on, server.said) = (None, false, None);
  shown.leads(&[(is_off, "switch-postgres"), (fails, "switch-postgres")]);
}

#[test]
fn servers_that_change_render_alone() {
  let mut shown = Shown::of(SETTINGS, [github(), postgres(), figma()]);
  let changed = shown.servers[1].clone();
  let renders = shown.screen.renders(|screen| {
    changed.update(|server| server.said = Some(Said::quiet("6 tools")));
    screen.settle();
  });
  assert!(shown.screen.shows("6 tools"));
  assert_eq!(renders.get("Server"), Some(&1), "{renders:?}");
  let renders = shown.screen.renders(|screen| {
    screen.click("github");
    screen.settle();
  });
  assert!(shown.screen.shows("tool_01"));
  assert_eq!(renders.get("Server"), Some(&1), "{renders:?}");
}

#[test]
fn servers_refused_presses_are_said_in_the_row() {
  let why = "The runner, which does the work, has stopped.";
  let mut shown = Shown::of(SETTINGS, [figma(), github()]);
  shown.change(0, |server| server.refused = Some(why.to_owned()));
  assert!(shown.screen.shows(why));
  let (one, next) = (shown.screen.bounds("figma"), shown.screen.bounds("github"));
  assert!(next.y > one.y + one.height + 16.0, "{next:?} is not below what is said");
}

#[test]
fn servers_fit_into_the_smallest_window_with_all_that_is_long() {
  let name = "The timetables of all harbours ".repeat(7);
  let address = format!("https://{}.example.com/mcp", "timetables-".repeat(21));
  assert!(name.len() > 200 && address.len() >= 250);
  let mut many: Vec<String> = (1..40)
    .map(|at| format!("read_the_timetable_of_harbour_{at:02}"))
    .collect();
  many.push("tool_of_the_harbour_office_".repeat(10));
  let long = ServerRow {
    said: Some(Said::quiet("40 tools")),
    begins_open: true,
    refused: Some(name.clone()),
    details: ServerDetails {
      tools: many.into(),
      left_out: Some(name.clone()),
      trouble: Some(address.clone()),
      printed: address.as_str().into(),
      can_reconnect: true,
      can_sign_out: true,
    },
    ..server("long", &name, &address)
  };
  let waits = ServerRow {
    said: Some(Said::waits("Waiting for your browser")),
    helps: Some(Press::Cancel),
    ..server("waits", &name, &address)
  };
  for width in [396, 440, 800] {
    let mut shown = Shown::of((width, 1600), [long.clone(), waits.clone()]);
    let screen = &mut shown.screen;
    screen.click("tools-long");
    screen.settle();
    assert!(screen.shows("harbour_39"));
    assert_eq!(screen.sticks_out_of("all"), [""; 0], "{width}");
    for id in ["switch-long", "switch-waits"] {
      let switch = screen.bounds(id);
      assert_eq!((switch.x + switch.width, switch.width), (width as f32 - 16.0, 28.0));
    }
  }
}

#[test]
fn servers_names_and_addresses_are_whole_under_the_pointer() {
  let name = "The timetables of all harbours ".repeat(7).trim().to_owned();
  let address = format!("https://{}.example.com/mcp", "timetables-".repeat(21));
  let mut screen = Shown::of(SETTINGS, [server("long", &name, &address)]).screen;
  let row = screen.bounds("long");
  for (text, down) in [(&name, 20.0), (&address, 40.0)] {
    assert_eq!(screen.texts().matches(&**text).count(), 1);
    screen.click_at(60.0, row.y + down, MouseButton::Left, 0);
    screen.wait(REST);
    assert_eq!(screen.texts().matches(&**text).count(), 2);
  }
}

#[test]
fn servers_write_out_what_a_stranger_hides() {
  let hidden = "read\u{202e}elif\nof all";
  let strange = ServerRow {
    begins_open: true,
    details: ServerDetails {
      tools: Arc::new([hidden.to_owned()]),
      left_out: Some(hidden.to_owned()),
      trouble: Some(hidden.to_owned()),
      ..ServerDetails::default()
    },
    ..server("strange", hidden, hidden)
  };
  let mut screen = Shown::of(SETTINGS, [strange]).screen;
  let texts = screen.texts();
  assert_eq!(texts.matches("read\\u{202E}elif").count(), 5, "{texts}");
  assert!(!texts.contains('\u{202e}'));
  assert_eq!(screen.label("strange"), "read\\u{202E}elif of all");
}

#[test]
fn servers_built_in_tools_stand_by_when_they_ask() {
  let tools: Vec<_> = on(&General::default()).collect();
  let screen = Screen::of(SETTINGS, {
    let tools = tools.clone();
    move |ctx| {
      let tools = built_in_tools(&Words::of(ctx), &On::TheOnlyOne, &tools);
      Column::new().id("all").child(tools).into()
    }
  });
  let shown = screen.text("all");
  assert!(shown.contains("34 tools, always on"));
  let groups = ["Don’t ask", "Ask in Workspace read", "Ask except in Autopilot"];
  let begins = groups.map(|group| shown.find(group).unwrap());
  assert!(begins.is_sorted(), "{shown}");
  for (tool, group) in [
    ("find_tools", 0),
    ("apply_patch", 1),
    ("run_command", 2),
    ("schedule", 2),
    ("call_tool", 2),
  ] {
    let at = shown.find(tool).unwrap();
    assert_eq!(begins.iter().rposition(|begin| *begin < at), Some(group), "{tool}");
  }
  assert!(tools.iter().all(|tool| shown.contains(tool.name)));
  assert!(!shown.contains("computer"));

  let tools: Vec<_> = on(&General {
    programs: true,
    ..General::default()
  })
  .collect();
  let screen = Screen::of(SETTINGS, move |ctx| {
    let tools = built_in_tools(&Words::of(ctx), &On::Every, &tools);
    Column::new().id("all").child(tools).into()
  });
  let shown = screen.text("all");
  assert!(shown.contains("35 tools on every computer, always on"));
  assert!(shown.contains("computer"));
}

#[test]
fn servers_none_are_said_too() {
  let mut screen = Shown::of(SETTINGS, []).screen;
  assert!(screen.shows("No servers yet."));
  let high = screen.bounds("all").height;
  assert!((high - 52.0).abs() < 1.0, "{high}");
}

#[test]
fn servers_buttons_name_whose_they_are_and_look_as_before() {
  let mut shown = Shown::of(SETTINGS, [github(), postgres(), figma()]);
  for server in ["github", "postgres"] {
    shown.screen.click(server);
  }
  shown.screen.settle();
  for (id, spoken, seen) in [
    ("edit-github", "Edit GitHub", "Edit"),
    ("reconnect-github", "Reconnect GitHub", "Reconnect"),
    ("sign-out-github", "Sign out of GitHub", "Sign out"),
    ("remove-postgres", "Remove Postgres", "Remove"),
    ("reconnect-postgres", "Reconnect Postgres", "Reconnect"),
    ("sign-in-figma", "Sign in to Figma", "Sign in"),
  ] {
    assert_eq!((&*shown.screen.label(id), &*shown.screen.text(id)), (spoken, seen));
  }
  assert_eq!(shown.screen.label("switch-figma"), "Figma");
  shown.change(1, |server| server.busy = Some(Press::Reconnect));
  assert_eq!(shown.screen.label("reconnect-postgres"), "Reconnect Postgres");
}

#[test]
fn servers_open_and_fold_without_a_jump() {
  let mut shown = Shown::of(SETTINGS, [github(), figma()]);
  let below = |screen: &mut simpleharness_ui::screen::Screen| screen.bounds("figma").y;
  shown.screen.glides(OPENS, below, |screen| screen.click("github"));
  shown.screen.glides(OPENS, below, |screen| screen.click("tools-github"));
  shown.screen.glides(FOLDS, below, |screen| screen.click("github"));
  let github = shown.servers[0].clone();
  let refuses = |why: Option<&str>| github.update(|server| server.refused = why.map(str::to_owned));
  shown
    .screen
    .glides(OPENS, below, |_| refuses(Some("It is not taken back.")));
  shown.screen.glides(FOLDS, below, |_| refuses(None));
}

#[test]
fn servers_turn_round_from_where_they_are_and_so_does_their_arrow() {
  let mut shown = Shown::of(SETTINGS, [github(), figma()]);
  let screen = &mut shown.screen;
  screen.hold_still();
  let folded = screen.bounds("figma").y;
  assert_eq!(screen.turned("github"), 0.0);
  screen.click("github");
  screen.after(Duration::ZERO);
  screen.after(OPENS / 2);
  let (half, turned) = (screen.bounds("figma").y, screen.turned("github"));
  assert!(half > folded && turned > 1.0 && turned < 89.0, "{half} {turned}");
  screen.click("github");
  screen.after(Duration::ZERO);
  assert_eq!(screen.bounds("figma").y, half);
  assert!((screen.turned("github") - turned).abs() < 1.0);
  screen.after(OPENS);
  assert_eq!((screen.bounds("figma").y, screen.turned("github")), (folded, 0.0));
}

#[test]
fn servers_hide_nothing_whatever_they_are_called() {
  let names = ["last-lines", "none-yet"];
  let mut screen = Screen::of(SETTINGS, move |ctx| {
    let servers = names.map(|name| (name.into(), server(name, name, "npx one")));
    let last = Column::new().child(quiet("Import").id("import"));
    card(&Words::of(ctx), servers, Some(last)).into()
  });
  screen.settle();
  for id in names.into_iter().chain(["import"]) {
    assert!(screen.is_there(id) && screen.bounds(id).height > 0.0, "{id}");
  }
}

#[test]
fn servers_open_at_once_with_less_motion() {
  let mut shown = Shown::of(SETTINGS, [github(), figma()]);
  shown.screen.click("github");
  shown.screen.settle();
  let open = shown.screen.bounds("figma").y;
  shown.screen.click("github");
  shown.screen.hold_still();
  shown.screen.reduce_motion();
  shown.screen.click("github");
  assert_eq!(shown.screen.bounds("figma").y, open);
  assert_eq!(shown.screen.turned("github"), 90.0);
}
