use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::details::{
  self, Changes, Context, Environment, Held, HeldFile, HeldFiles, Helpers, OnPress, Press, Server, ServerState,
  Servers, Tasks, card_if_any,
};
use simpleharness_ui::pane::{GoesOn, Helper, Stands, Task};
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};
use simpleharness_ui::screen::now;
use simpleharness_ui::step::State;

use crate::support::Screen;

const REST: Duration = Duration::from_millis(600);
const MINUTE: u64 = 60_000;
const WIDE: u32 = 300;

fn column<C: Into<Element>>(cards: impl IntoIterator<Item = C>) -> Element {
  details::column(cards.into_iter().map(|card| card_if_any(Some(card))))
}

#[derive(Clone)]
struct Pressed {
  all: Arc<Mutex<Vec<Press>>>,
  on_press: OnPress,
}

impl Pressed {
  fn new() -> Self {
    let all = Arc::new(Mutex::new(Vec::new()));
    let adds = all.clone();
    Self {
      all,
      on_press: Arc::new(move |press, _| adds.lock().unwrap().push(press)),
    }
  }

  fn take(&self) -> Vec<Press> {
    std::mem::take(&mut self.all.lock().unwrap())
  }
}

fn environment(pressed: &Pressed) -> Environment {
  Environment {
    computer: None,
    folder: r"E:\code\ferry-times".into(),
    trusted: 2,
    branch: Some("main".into()),
    worktree: None,
    instructions: Some(Arc::new(["AGENTS.md".to_owned()])),
    on_press: pressed.on_press.clone(),
  }
}

fn context(is_open: &Signal<bool>) -> Context {
  let held = |agent: &str, holds, fits| Held {
    agent: agent.to_owned(),
    holds,
    fits,
  };
  Context {
    chosen_agent_holds: 93_000,
    chosen_agent_fits: 272_000,
    agents: Arc::new([
      held("Claude Code", 220_000, Some(1_000_000)),
      held("Codex", 93_000, Some(272_000)),
      held("OpenRouter", 93_000, None),
    ]),
    is_open: is_open.clone(),
  }
}

fn helper(number: u32, name: &str, stands: Stands) -> Helper {
  Helper {
    number,
    name: name.into(),
    agent: "DeepSeek".into(),
    worktree: None,
    lines: None,
    stands,
    goes_on: GoesOn::No,
    awaits_answer: false,
  }
}

fn stands(state: State) -> Stands {
  match state {
    State::Running { since } => Stands::Works { since },
    State::LastSeen { since, at } => Stands::LastSeen { after: at - since },
    State::Done { after } => Stands::Done { after },
    State::Failed { .. } => Stands::Failed,
    State::Stopped { .. } => Stands::StoppedByYou,
  }
}

fn is_done(after: u64) -> Stands {
  Stands::Done { after: Some(after) }
}

fn helpers(pressed: &Pressed, helpers: Vec<Helper>, is_open: &Signal<bool>) -> Helpers {
  Helpers {
    helpers: helpers.into(),
    is_open: is_open.clone(),
    on_press: pressed.on_press.clone(),
  }
}

fn task(id: u32, command: &str, state: State) -> Task {
  Task {
    id,
    command: command.into(),
    agent: "Codex".into(),
    says: None,
    state,
    has_left_programs: false,
    is_stopping: false,
  }
}

fn tasks(pressed: &Pressed, tasks: Vec<Task>) -> Tasks {
  Tasks {
    tasks: tasks.into(),
    is_open: Signal::new(false),
    on_press: pressed.on_press.clone(),
  }
}

fn servers(pressed: &Pressed, servers: &[(&str, ServerState)]) -> Servers {
  let servers = servers.iter().map(|(name, state)| Server {
    name: (*name).into(),
    state: state.clone(),
  });
  Servers {
    servers: servers.collect(),
    is_open: Signal::new(false),
    on_press: pressed.on_press.clone(),
  }
}

fn alone<C: Into<Element> + Clone + Send + Sync + 'static>(card: C) -> Screen {
  Screen::of((WIDE, 600), move |_| {
    Column::new().width(288.0).id("card").child(card.clone()).into()
  })
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn done(after: u64) -> State {
  State::Done { after: Some(after) }
}

#[track_caller]
fn rendered(renders: &BTreeMap<&'static str, usize>, expected: &[(&str, usize)]) {
  let renders: Vec<_> = renders.iter().map(|(name, times)| (*name, *times)).collect();
  assert_eq!(renders, expected);
}

#[test]
fn details_say_what_was_pressed() {
  let pressed = Pressed::new();
  let cards = pressed.clone();
  let is_open = Signal::new(false);
  let mut screen = Screen::of((WIDE, 700), move |_| {
    let cards = &cards;
    column([
      Element::from(environment(cards)),
      Changes {
        lines: Lines { added: 23, removed: 1 },
        on_press: cards.on_press.clone(),
      }
      .into(),
      context(&is_open).into(),
      helpers(cards, vec![helper(12, "tests", is_done(74_000))], &is_open).into(),
      tasks(cards, vec![task(3, "cargo run -- serve", done(1000))]).into(),
      servers(cards, &[("Figma", ServerState::NeedsSignIn { why: None })]).into(),
    ])
  });
  screen.wait(TO_SEE_IT);
  for (id, press) in [
    ("project-folder", Press::Project),
    ("trusted-folders", Press::Project),
    ("instructions", Press::Instructions),
    ("changes", Press::Changes),
    ("helpers", Press::Helpers),
    ("helper-12", Press::Helper(12)),
    ("tasks", Press::Tasks),
    ("task-3", Press::Task(3)),
    ("servers", Press::Servers),
    ("server-Figma", Press::Servers),
    ("sign-in-Figma", Press::SignIn("Figma".into())),
  ] {
    screen.click(id);
    assert_eq!(pressed.take(), [press], "{id}");
  }
  assert_eq!(screen.said("branch", "a11y_role").as_deref(), Some("listitem"));
  screen.click("branch");
  assert_eq!(pressed.take(), []);
}

#[test]
fn details_are_used_with_the_keyboard() {
  let pressed = Pressed::new();
  let cards = pressed.clone();
  let mut screen = Screen::of((WIDE, 600), move |_| {
    let cards = &cards;
    column([
      Element::from(environment(cards)),
      context(&Signal::new(false)).into(),
      servers(
        cards,
        &[
          ("Figma", ServerState::NeedsSignIn { why: None }),
          ("GitHub", ServerState::Works),
        ],
      )
      .into(),
    ])
  });
  let mut way = Vec::new();
  for _ in 0..9 {
    screen.key("Tab");
    way.extend(screen.focus());
  }
  assert_eq!(
    way,
    [
      "project-folder",
      "trusted-folders",
      "instructions",
      "open-browser",
      "context",
      "servers",
      "server-Figma",
      "sign-in-Figma",
      "server-GitHub",
    ]
  );
  screen.key("Shift+Tab");
  screen.key("Enter");
  screen.key("Space");
  let sign_in = Press::SignIn("Figma".into());
  assert_eq!(pressed.take(), [sign_in.clone(), sign_in]);
  screen.key("Shift+Tab");
  screen.key("Enter");
  assert_eq!(pressed.take(), [Press::Servers]);
}

#[test]
fn details_move_no_row_while_somebody_is_in_the_card() {
  let pressed = Pressed::new();
  let running = State::Running { since: now() };
  let begin = [1, 2, 3, 4].map(|number| (number, running));
  let end = [(2, running), (3, running), (4, running), (1, done(MINUTE))];
  let shown = Signal::new(begin.to_vec());
  let is_open = Signal::new(false);
  let mut screen = {
    let (shown, pressed) = (shown.clone(), pressed.clone());
    Screen::of((WIDE, 600), move |_| {
      let all = shown.get().into_iter();
      let helping = all
        .clone()
        .map(|(number, state)| helper(number, "a part", stands(state)));
      let running = all.map(|(number, state)| task(number, "npm run dev", state));
      Column::new()
        .child(helpers(&pressed, helping.collect(), &is_open))
        .child(tasks(&pressed, running.collect()))
        .into()
    })
  };
  let shows = |screen: &mut Screen, now: &[(u32, State)]| {
    shown.set(now.to_vec());
    screen.settle();
  };
  for (card, heading) in [("helper", "helpers"), ("task", "tasks")] {
    let id = |number: u32| format!("{card}-{number}");
    let rows = |screen: &Screen| screen.ids(&format!("{card}-"));
    let (before, after) = ([1, 2, 3].map(id), [2, 3, 4].map(id));

    shows(&mut screen, &begin);
    screen.click(heading);
    while screen.focus() != Some(id(1)) {
      screen.key("Tab");
    }
    shows(&mut screen, &end);
    assert_eq!(rows(&screen), before);
    assert_eq!(screen.focus(), Some(id(1)));
    screen.key("Shift+Tab");
    screen.settle();
    assert_eq!(rows(&screen), after, "nobody is in it any more");

    shows(&mut screen, &begin);
    screen.hover(&id(1));
    shows(&mut screen, &end);
    assert_eq!(rows(&screen), before);
    screen.hover(heading);
    assert_eq!(rows(&screen), after);
  }
}

#[test]
fn details_name_the_instructions_or_offer_to_add_them() {
  let pressed = Pressed::new();
  let with = |instructions: Option<&[&str]>| Environment {
    instructions: instructions.map(|names| names.iter().map(|name| (*name).to_owned()).collect()),
    ..environment(&pressed)
  };
  let unknown = alone(with(None));
  assert_eq!(says(&unknown, "instructions"), "Instructions");
  assert!(!unknown.is_there("add-instructions"));

  let mut none = alone(with(Some(&[])));
  assert_eq!(says(&none, "instructions"), "Instructions Add");
  none.click("instructions");
  assert_eq!(pressed.take(), []);
  none.click("add-instructions");
  assert_eq!(pressed.take(), [Press::AddInstructions]);

  let one = alone(with(Some(&["CLAUDE.md"])));
  assert_eq!(says(&one, "instructions"), "Instructions · CLAUDE.md");

  let mut several = alone(with(Some(&["AGENTS.md", r"E:\code\AGENTS.md", r"E:\code\style.md"])));
  assert_eq!(says(&several, "instructions"), "Instructions · AGENTS.md, 2 more");
  let all = "AGENTS.md\nE:\\code\\AGENTS.md\nE:\\code\\style.md";
  assert!(!several.shows(all));
  several.hover("instructions");
  several.wait(REST);
  several.wait(REST);
  assert!(several.shows(all));
  several.picture("details-all-instructions");
  several.leave();
  several.wait(REST);
  // It fades out, and nothing but what the pointer comes to asks for a frame here.
  several.hover("project-folder");
  assert!(!several.shows(all));
  while several.focus().as_deref() != Some("instructions") {
    several.key("Tab");
  }
  several.wait(REST);
  assert!(several.shows(all));

  let hebrew = alone(with(Some(&["הנחיות.md", "AGENTS.md"])));
  assert_eq!(
    says(&hebrew, "instructions"),
    "Instructions · \u{200e}הנחיות.md, 1 more"
  );
}

#[test]
fn details_show_all_of_a_long_command() {
  let command = format!("cargo test{} --test arrivals", " --test csv_rows".repeat(240));
  let card = tasks(&Pressed::new(), vec![task(1, &command, done(1000))]);
  let mut screen = alone(card);
  assert_eq!(says(&screen, "task-1"), format!("{}… 1 s", &command[..600]));
  screen.hover("task-1");
  screen.wait(REST);
  screen.wait(REST);
  assert!(screen.shows(&command));
  screen.picture("details-long-command");
}

#[test]
fn details_leave_out_what_is_not_there() {
  let pressed = Pressed::new();
  let screen = alone(Environment {
    trusted: 0,
    branch: None,
    ..environment(&pressed)
  });
  assert_eq!(
    says(&screen, "card"),
    r"Environment ferry-times · E:\code Instructions · AGENTS.md Browser Open"
  );
  let one = alone(Environment {
    trusted: 1,
    ..environment(&pressed)
  });
  assert_eq!(says(&one, "trusted-folders"), "1 trusted folder");
  let drive = alone(Environment {
    folder: r"E:\".into(),
    ..environment(&pressed)
  });
  assert_eq!(says(&drive, "project-folder"), "E:");
}

#[test]
fn details_open_the_numbers_of_each_agent() {
  let is_open = Signal::new(false);
  let mut screen = alone(context(&is_open));
  assert_eq!(says(&screen, "card"), "Context 34%");
  assert_eq!(screen.said("context", "a11y_expanded").as_deref(), Some("false"));
  assert_eq!(screen.label("context"), "Context, 34% full");

  let heading = screen.bounds("context");
  let bar = heading.x + heading.width - 12.0;
  screen.click_at(bar, heading.y + heading.height / 2.0, MouseButton::Left, 1);
  assert_eq!(screen.said("context", "a11y_expanded").as_deref(), Some("true"));
  assert_eq!(says(&screen, "context-Claude Code"), "Claude Code 220k of 1M · 22%");
  assert_eq!(says(&screen, "context-Codex"), "Codex 93k of 272k · 34%");
  assert_eq!(says(&screen, "context-OpenRouter"), "OpenRouter 93k");

  screen.key("Enter");
  assert!(!is_open.get_untracked());
  assert_eq!(says(&screen, "card"), "Context 34%");
  screen.key("Space");
  assert!(is_open.get_untracked());
}

#[test]
fn details_show_three_of_a_hundred_and_then_all() {
  let (pressed, is_open) = (Pressed::new(), Signal::new(false));
  let hundred = (1..=100).map(|number| helper(number, &format!("route {number}"), is_done(1000)));
  let card = helpers(&pressed, hundred.collect(), &is_open);
  let mut screen = Screen::of((WIDE, 600), move |_| column([card.clone()]));
  let rows = |screen: &Screen| screen.ids("helper-").len();
  assert_eq!(rows(&screen), 3);
  assert_eq!(says(&screen, "more-helpers"), "Show more · 97");
  screen.click("more-helpers");
  assert_eq!(rows(&screen), 100);
  assert!(!screen.in_view("helper-100"));
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("helper-100"));
  assert!(screen.in_view("helper-100"));
  screen.key("Tab");
  assert_eq!(says(&screen, "more-helpers"), "Show less");
  screen.key("Enter");
  assert_eq!(rows(&screen), 3);
  assert_eq!(screen.focus().as_deref(), Some("more-helpers"));
}

#[test]
fn details_hear_a_press_on_the_whole_of_each_row_beside_the_bar() {
  let pressed = Pressed::new();
  let all: Vec<_> = (1..=100)
    .map(|number| helper(number, &format!("route {number}"), is_done(1000)))
    .collect();
  let card = helpers(&pressed, all, &Signal::new(true));
  let first = servers(&pressed, &[("Figma", ServerState::NeedsSignIn { why: None })]);
  let mut screen = Screen::of((WIDE, 600), move |_| {
    column([Element::from(first.clone()), card.clone().into()])
  });
  let bar = screen.bar_beside("servers");
  let rows = [
    ("servers", Press::Servers),
    ("sign-in-Figma", Press::SignIn("Figma".into())),
  ];
  for from_edge in [0.5, 2.0, 4.0] {
    for (id, expected) in &rows {
      let place = screen.bounds(id);
      screen.click_at(
        place.x + place.width - from_edge,
        place.center().1,
        MouseButton::Left,
        1,
      );
      screen.wait(DOUBLE);
      assert_eq!(
        pressed.take(),
        std::slice::from_ref(expected),
        "{from_edge} from the edge of {id}"
      );
    }
  }
  screen.picture("details-bar");
  screen.drag((bar.x + 2.0, bar.y + 10.0), (bar.x + 2.0, 600.0));
  screen.settle();
  assert!(screen.in_view("helper-100") && !screen.in_view("servers"));
}

#[test]
fn details_scroll_with_the_wheel_held_down_and_open_nothing() {
  let pressed = Pressed::new();
  let hundred = (1..=100).map(|number| helper(number, &format!("route {number}"), is_done(1000)));
  let card = helpers(&pressed, hundred.collect(), &Signal::new(true));
  let mut screen = Screen::of((WIDE, 600), move |_| column([card.clone()]));
  screen.drag_wheel("helper-3", (0.0, 60.0));
  assert!(!screen.in_view("helper-1"));
  screen.drag_wheel("helper-20", (0.0, -200.0));
  assert!(screen.in_view("helper-1"));
  assert!(pressed.take().is_empty());
}

#[test]
fn details_say_how_long_and_how_it_ended() {
  let (pressed, begun) = (Pressed::new(), now());
  let states = vec![
    helper(1, "tests", Stands::Failed),
    helper(2, "review", Stands::StoppedByYou),
    helper(3, "docs", is_done(125_000)),
  ];
  let mut screen = {
    let pressed = pressed.clone();
    Screen::of((WIDE, 600), move |_| {
      let has_left = Task {
        has_left_programs: true,
        ..task(3, "npm run dev &", State::Running { since: begun })
      };
      let runs = |id, command: &str, before| task(id, command, State::Running { since: begun - before });
      let commands = vec![
        runs(1, "cargo run -- serve", 3 * MINUTE + 40_000),
        runs(2, "cargo test", 58_000),
        has_left,
      ];
      Column::new()
        .child(helpers(&pressed, states.clone(), &Signal::new(false)))
        .child(tasks(&pressed, commands))
        .into()
    })
  };
  assert_eq!(says(&screen, "helper-1"), "tests · DeepSeek failed");
  assert_eq!(says(&screen, "helper-2"), "review · DeepSeek stopped by you");
  assert_eq!(says(&screen, "helper-3"), "docs · DeepSeek 2 min 5 s");
  assert_eq!(says(&screen, "task-1"), "cargo run -- serve 3 min");
  assert_eq!(says(&screen, "task-2"), "cargo test 58 s");
  assert_eq!(says(&screen, "task-3"), "npm run dev & Programs still run");
  // Else the rows can begin to count after the second has passed.
  screen.settle();
  screen.wait(Duration::from_secs(1));
  assert_eq!(says(&screen, "task-2"), "cargo test 59 s");
  screen.wait(Duration::from_secs(1));
  assert_eq!(says(&screen, "task-2"), "cargo test 1 min");
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(15)));
  rendered(&renders, &[]);
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(4)));
  assert_eq!(says(&screen, "task-1"), "cargo run -- serve 4 min");
  assert_eq!(renders.len(), 1, "only the row: {renders:?}");
}

#[test]
fn details_help_a_server() {
  let pressed = Pressed::new();
  let why = "There is no folder Is it `here` or `there`.";
  let card = servers(
    &pressed,
    &[
      ("Figma", ServerState::NeedsSignIn { why: None }),
      ("Linear", ServerState::WaitsForBrowser),
      ("Postgres", ServerState::Failed { why: Some(why.into()) }),
      ("GitHub", ServerState::Works),
    ],
  );
  let mut screen = alone(card);
  assert_eq!(says(&screen, "server-Figma"), "F Figma Sign in");
  assert_eq!(says(&screen, "server-Linear"), "L Linear Cancel");
  assert_eq!(says(&screen, "server-Linear-says"), "Waiting for your browser");
  assert_eq!(says(&screen, "server-Postgres"), "P Postgres Reconnect");
  assert_eq!(says(&screen, "server-Postgres-says"), why);
  assert!(!screen.is_there("server-Figma-says"));
  assert_eq!(says(&screen, "more-servers"), "Show more · 1");
  for (id, press) in [
    ("cancel-Linear", Press::Cancel("Linear".into())),
    ("reconnect-Postgres", Press::Reconnect("Postgres".into())),
  ] {
    screen.click(id);
    assert_eq!(pressed.take(), [press], "{id}");
  }
  let (row, help) = (screen.bounds("server-Figma"), screen.bounds("sign-in-Figma"));
  let word = screen.bounds("sign-in-Figma-label");
  assert_eq!(
    row.x + row.width - 8.0,
    word.x + word.width,
    "it ends where a note does"
  );
  assert_eq!(help.height, row.height, "one can hit it");
  assert_eq!(
    (word.x - help.x, help.x + help.width - word.x - word.width),
    (8.0, 8.0),
    "the ring of the focus does not touch the word"
  );
  while screen.focus().as_deref() != Some("sign-in-Figma") {
    screen.key("Tab");
  }
  screen.picture("details-help-in-focus");
}

#[test]
fn details_take_the_room_there_is_up_to_the_width_they_are_drawn_with() {
  for (room, card) in [(900, 288.0), (WIDE, 288.0), (240, 228.0)] {
    let pressed = Pressed::new();
    let mut screen = Screen::of((room, 600), move |_| {
      let long = Environment {
        branch: Some("ada/".repeat(60).into()),
        ..environment(&pressed)
      };
      Row::new().width(room as f32).height(600.0).child(column([long])).into()
    });
    assert_eq!(screen.bounds("branch").width, card - 8.0, "in {room}");
  }
}

#[test]
fn details_keep_the_focus_while_a_server_is_helped() {
  let pressed = Pressed::new();
  let state = Signal::new(ServerState::NeedsSignIn { why: None });
  let mut screen = {
    let state = state.clone();
    Screen::of((WIDE, 600), move |_| {
      let servers = servers(&pressed, &[("GitHub", ServerState::Works), ("Figma", state.get())]);
      Column::new().child(servers).into()
    })
  };
  while screen.focus().as_deref() != Some("sign-in-Figma") {
    screen.key("Tab");
  }
  for (now, focus) in [
    (ServerState::WaitsForBrowser, "cancel-Figma"),
    (ServerState::Failed { why: None }, "reconnect-Figma"),
    (ServerState::Connects, "server-Figma"),
    (ServerState::Failed { why: None }, "server-Figma"),
    (ServerState::Works, "server-Figma"),
  ] {
    state.set(now.clone());
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(focus), "{now:?}");
  }
}

#[test]
fn details_render_only_the_card_that_changed() {
  let pressed = Pressed::new();
  let (added, is_open) = (Signal::new(1), Signal::new(false));
  let mut screen = {
    let (added, is_open, pressed) = (added.clone(), is_open.clone(), pressed.clone());
    let begun = now();
    Screen::of((WIDE, 600), move |_| {
      let pressed = &pressed;
      let works = Stands::Works { since: begun };
      column([
        Element::from(environment(pressed)),
        Changes {
          lines: Lines {
            added: added.get(),
            removed: 1,
          },
          on_press: pressed.on_press.clone(),
        }
        .into(),
        context(&is_open).into(),
        helpers(
          pressed,
          vec![helper(1, "tests", works), helper(2, "docs", is_done(1))],
          &is_open,
        )
        .into(),
        Servers {
          is_open: is_open.clone(),
          ..servers(pressed, &[("GitHub", ServerState::Works)])
        }
        .into(),
      ])
    })
  };
  let renders = screen.renders(|_| added.set(2));
  let cards = renders.keys().filter(|name| name.contains("Card"));
  assert_eq!(cards.collect::<Vec<_>>(), [&"ChangesCard"], "{renders:?}");
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(1)));
  assert!(!renders.keys().any(|name| name.contains("Card")), "{renders:?}");
  assert_eq!(renders.values().sum::<usize>(), 1, "one row counts: {renders:?}");
}

#[test]
fn details_keep_their_measures_with_names_of_any_length() {
  let pressed = Pressed::new();
  let folder = format!(r"E:\code\{}\{}", "harbours".repeat(15), "ferry-times-".repeat(11));
  assert!(folder.len() > 250);
  let command = format!("cargo test{}", " --test csv_rows\n".repeat(250));
  assert!(command.len() > 4000);
  let since = now() - 75_000;
  let hebrew = "בדיקות לשורה האחרונה של כל קובץ ולכל המסלולים בנמל";
  let mut screen = {
    let pressed = pressed.clone();
    Screen::of((WIDE, 900), move |_| {
      let pressed = &pressed;
      column([
        Element::from(Environment {
          folder: folder.as_str().into(),
          branch: Some("ada/".repeat(60).into()),
          instructions: Some(Arc::new(["AGENTS".repeat(40)])),
          ..environment(pressed)
        }),
        helpers(
          pressed,
          vec![
            helper(1, &"route ".repeat(40), Stands::Works { since }),
            helper(2, hebrew, is_done(1000)),
          ],
          &Signal::new(false),
        )
        .into(),
        tasks(pressed, vec![task(1, &command, State::Running { since })]).into(),
        servers(
          pressed,
          &[
            (&*"figma".repeat(30), ServerState::NeedsSignIn { why: None }),
            (hebrew, ServerState::WaitsForBrowser),
          ],
        )
        .into(),
      ])
      .id("details")
    })
  };
  let out = screen.sticks_out_of("details");
  assert!(out.is_empty(), "{out:#?}");
  let ids = [
    "project-folder",
    "branch",
    "instructions",
    "helper-1",
    "helper-2",
    "task-1",
  ];
  for id in ids {
    assert_eq!(screen.bounds(id).height, 28.0, "{id}");
  }
  let sign_in = format!("sign-in-{}", "figma".repeat(30));
  assert_eq!(says(&screen, &sign_in), "Sign in");
  let (row, help) = (screen.bounds("project-folder"), screen.bounds(&sign_in));
  assert_eq!(help.x + help.width, row.x + row.width);
  assert!(says(&screen, "task-1").ends_with("1 min"));
  screen.picture("details-long-names");
  screen.hover("branch");
  screen.wait(REST);
  screen.picture("details-long-names-whole");
}

#[test]
fn details_write_out_what_hides() {
  let pressed = Pressed::new();
  let hides = "ferry\u{202e}exe.times";
  let written = "ferry\\u{202E}exe.times";
  let mut screen = {
    let pressed = pressed.clone();
    Screen::of((WIDE, 900), move |_| {
      let pressed = &pressed;
      let state = ServerState::Failed {
        why: Some(hides.into()),
      };
      column([
        Element::from(Environment {
          folder: format!("E:\\{hides}\\{hides}").into(),
          branch: Some(hides.into()),
          instructions: Some(Arc::new([hides.to_owned()])),
          ..environment(pressed)
        }),
        helpers(pressed, vec![helper(1, hides, is_done(1))], &Signal::new(false)).into(),
        tasks(pressed, vec![task(1, hides, done(1))]).into(),
        servers(pressed, &[(hides, state)]).into(),
      ])
    })
  };
  let texts = screen.texts();
  assert!(!texts.contains('\u{202e}'), "{texts}");
  assert_eq!(texts.matches(written).count(), 8, "{texts}");
}

#[test]
fn details_held_files_show_three_and_say_which_one_was_pressed() {
  let (pressed, is_open) = (Pressed::new(), Signal::new(false));
  let on_press = pressed.on_press.clone();
  let files: Arc<[HeldFile]> = (1..=5)
    .map(|id| HeldFile {
      id,
      name: format!("feed-{id}.rs").into(),
      holder: "Read the winter timetable and write its tests".into(),
    })
    .collect();
  let mut screen = Screen::of((WIDE, 400), move |_| {
    let card = HeldFiles {
      files: files.clone(),
      is_open: is_open.clone(),
      on_press: on_press.clone(),
    };
    Column::new().id("card").child(card).into()
  });
  screen.settle();
  assert!(screen.shows("Held files"));
  let rows = |screen: &Screen| screen.ids("held-").into_iter().filter(|id| id != "held-").count();
  assert_eq!(rows(&screen), 3);
  assert_eq!(screen.sticks_out_of("card"), Vec::<String>::new());
  screen.click("more-held");
  screen.settle();
  assert_eq!(rows(&screen), 5);
  screen.click("held-5");
  assert_eq!(pressed.take(), [Press::Held(5)]);
}

#[test]
fn details_say_of_a_helper_where_it_works_in_place_of_its_agent() {
  let of = |number, name: &str, branch: Option<&str>| Helper {
    worktree: branch.map(Into::into),
    ..helper(number, name, is_done(1000))
  };
  let all = vec![
    of(1, "Error texts", Some("error-texts")),
    of(2, "tests", Some("quoted-commas")),
    of(3, "docs", None),
    of(4, "routes", Some("")),
  ];
  let mut screen = alone(helpers(&Pressed::new(), all, &Signal::new(true)));
  for (row, expected) in [
    ("helper-1", "Error texts · worktree"),
    ("helper-2", "tests · quoted-commas"),
    ("helper-3", "docs · DeepSeek"),
    ("helper-4", "routes · worktree"),
  ] {
    assert!(says(&screen, row).starts_with(expected), "{}", says(&screen, row));
  }
  assert!(screen.label("helper-2").contains("DeepSeek, quoted-commas"));
}
