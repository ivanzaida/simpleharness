use simpleharness_ui::keys::BACK;
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};
use std::sync::Arc;
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness::desk::Desk;
use simpleharness::known::SignInTo;
use simpleharness::place::{Page, Pane, Place};
use simpleharness::side::details::{Details, DetailsProps};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::Begun;
use simpleharness_link::messages::{Ask, Reply, With};
use simpleharness_link::project::Surroundings;
use simpleharness_link::server::ServerState;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, HelperNews, Step, Usage};
use simpleharness_ui::message_box::{MessageBox, State};
use simpleharness_ui::theme::{Shade, Space};

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{
  self, CLAUDE, CODEX, CSV, DEEPSEEK, FERRY_TIMES, LINKS, NOTES_SITE, PARSER, claude, codex, csv_server_runs,
  deepseek_flash,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::World;

const SIZE: (u32, u32) = (320, 860);
const WIDE: f32 = 300.0;
const REST: Duration = Duration::from_millis(600);
const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

const HEADINGS: [&str; 5] = ["changes", "context", "helpers", "tasks", "servers"];
const FAILED: &str = "The server did not start: password authentication failed.";
const REQUEST: &str = "Write an AGENTS.md for this project: what it is, how to build and test it, and which rules to \
                       follow when changing it. Look at the code first, and ask me what you can’t find there.";

fn page(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::of(stage, SIZE, |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    let has_panes = desk.side.opened().get().is_open;
    let details = (!has_panes).then(|| {
      let key = format!("details-{}", chat.identity);
      ctx.mount_keyed::<Details>(&key, DetailsProps { chat, lie_over: false })
    });
    Row::new()
      .id("details")
      .width(WIDE)
      .height(SIZE.1 as f32)
      .background(Shade::Panel)
      .with_children(details)
      .into()
  });
  screen.open(CSV);
  screen.settle();
  screen
}

fn empty_chat() -> Conversation {
  Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0)
}

fn without_servers(chat: Conversation) -> World {
  let mut world = scene::world_with(chat);
  world.servers.clear();
  world
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cards(screen: &Screen<'_>) -> Vec<&'static str> {
  HEADINGS.into_iter().filter(|id| screen.is_there(id)).collect()
}

fn holds(chat: &mut Conversation, by: &Begun, holds: u64, fits: Option<u64>) {
  chat.begins(by);
  chat.step(Step::Context(holds));
  chat.step(Step::Usage(Usage {
    context_window: fits,
    ..Usage::default()
  }));
  chat.ends(Ended::Done);
}

fn helps(chat: &mut Conversation, number: u32, name: &str, ended: Option<Ended>) {
  let begun = HelperNews::Begun {
    by: deepseek_flash(),
    name: name.to_owned(),
    task: "Look at it.".to_owned(),
    call: format!("help-{number}"),
    terms: Default::default(),
  };
  chat.helps(number, begun);
  if let Some(ended) = ended {
    chat.helps(number, HelperNews::Ended(ended));
  }
}

fn failed() -> Ended {
  Ended::Failed(Failure {
    kind: FailureKind::Other,
    told: Told::said("DeepSeek did not answer."),
  })
}

fn command(id: u32, command: &str, begun: u64, state: TaskState) -> Task {
  Task {
    id,
    who: who("Codex"),
    call: format!("run-{id}"),
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background: true,
    begun,
    state,
    from_terminal: false,
  }
}

fn edited(path: &str, lines: Option<Lines>) -> Edited {
  Edited {
    path: path.to_owned(),
    from: None,
    how: How::Changed,
    lines,
    who: who("Codex"),
  }
}

fn failed_server() -> ServerState {
  ServerState::Failed {
    why: Told::said(FAILED),
    output: String::new(),
    again: false,
  }
}

fn goes_on_with(screen: &mut Screen<'_>, account: &str, model: Option<&str>) {
  let chat = screen.desk.known.shown().get_untracked();
  chat.chosen.set(Some(With {
    account: account.to_owned(),
    model: model.map(str::to_owned),
    effort: None,
  }));
  screen.settle();
}

fn is_reconnect(ask: &Ask) -> bool {
  matches!(ask, Ask::Reconnect(_))
}

fn reconnects(stage: &Stage) -> Vec<String> {
  stage.asked(|ask| match ask {
    Ask::Reconnect(name) => Some(name.clone()),
    _ => None,
  })
}

fn cards_rendered(screen: &mut Screen<'_>, change: impl FnOnce(&Stage)) -> Vec<&'static str> {
  let renders = screen.renders(|screen| {
    change(screen.stage);
    screen.settle();
  });
  let names = renders.into_keys();
  names
    // `Card` alone is what a row shows under the pointer.
    .filter(|name| name.ends_with("Card") && *name != "Card" || *name == "Details")
    .collect()
}

#[test]
fn details_have_a_card_only_for_what_there_is() {
  let stage = Stage::with(without_servers(empty_chat()));
  let mut screen = page(&stage);
  assert!(screen.is_there("project-folder"));
  assert_eq!(cards(&screen), [""; 0]);

  stage.change(|world| world.servers = scene::world().servers);
  screen.awaits_id("servers");
  let environment = screen.bounds("open-browser");
  let gap = screen.bounds("servers").y - environment.y - environment.height;

  stage.chat(CSV, |chat| chat.files.push(edited("src/main.rs", None)));
  screen.awaits_id("changes");
  assert_eq!(cards(&screen), ["changes", "servers"]);
  let changes = screen.bounds("changes");
  assert_eq!(changes.y - environment.y - environment.height, gap);
  assert_eq!(
    screen.bounds("servers").y - changes.y - changes.height,
    gap,
    "the cards that are not there leave a gap"
  );

  stage.chat(CSV, |chat| holds(chat, &codex(), 93_000, Some(272_000)));
  screen.awaits_id("context");
  stage.chat(CSV, |chat| helps(chat, 1, "tests", None));
  screen.awaits_id("helpers");
  stage.chat(CSV, |chat| {
    chat.runs(command(2, "cargo test", chat.at, TaskState::Running))
  });
  screen.awaits_id("tasks");
  assert_eq!(cards(&screen), HEADINGS);
  let places: Vec<_> = HEADINGS.iter().map(|id| screen.bounds(id).y).collect();
  assert!(places.is_sorted(), "{places:?}");

  stage.change(|world| {
    let servers = world.servers.iter_mut();
    servers.for_each(|server| server.state = ServerState::Off);
  });
  screen.until("the servers are off", |screen| !screen.is_there("servers"));
}

#[test]
fn details_open_what_stands_in_them() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = page(&stage);
  let begun = stage.world(|world| {
    let tasks = &world.chat(CSV).unwrap().tasks;
    tasks.iter().find(|task| task.id == 2).map(|task| task.begun)
  });
  assert!(begun.is_some());
  for (id, pane) in [
    (
      "instructions",
      Pane::File {
        path: "AGENTS.md".to_owned(),
      },
    ),
    ("changes", Pane::Changes { file: None }),
    ("helpers", Pane::Helpers { helper: None }),
    ("helper-1", Pane::Helpers { helper: Some(1) }),
    ("tasks", Pane::TASKS),
    ("task-2", Pane::of_task(2, begun)),
  ] {
    screen.wait(TO_SEE_IT);
    screen.click(id);
    let opened = screen.desk.side.opened().get_untracked();
    assert_eq!((&*opened.tabs, opened.is_open), (&[pane.clone()][..], true), "{id}");
    screen.desk.side.close(&pane);
    screen.settle();
  }
  let project = || Page::Project(FERRY_TIMES.to_owned());
  for (id, page) in [
    ("project-folder", project()),
    ("trusted-folders", project()),
    ("servers", Page::Servers),
    ("server-GitHub", Page::Servers),
  ] {
    screen.click(id);
    assert_eq!(screen.desk.places.now().get_untracked(), Place::Settings(page), "{id}");
    screen.open(CSV);
    screen.settle();
  }

  screen.click("branch");
  screen.settle();
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(CSV));
  assert!(!screen.desk.side.opened().get_untracked().is_open);
}

#[test]
fn details_open_no_page_of_a_project_that_was_removed() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = page(&stage);
  assert_eq!(says(&screen, "trusted-folders"), "2 trusted folders");
  stage.change(|world| world.settings.projects.retain(|project| project.folder != FERRY_TIMES));
  screen.until("no folder is trusted", |screen| !screen.is_there("trusted-folders"));
  screen.click("project-folder");
  screen.settle();
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(CSV));
}

#[test]
fn details_add_up_the_lines_that_are_known() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = page(&stage);
  assert_eq!(says(&screen, "changes"), "Changes +23 −1");
  stage.chat(CSV, |chat| {
    chat.files.push(edited("logo.png", None));
    chat
      .files
      .push(edited("src/main.rs", Some(Lines { added: 4, removed: 2 })));
  });
  screen.until("they are there", |screen| says(screen, "changes") == "Changes +27 −3");
  stage.chat(CSV, |chat| chat.files = vec![edited("logo.png", None)]);
  screen.until("only the picture is left", |screen| {
    says(screen, "changes") == "Changes"
  });
}

#[test]
fn details_have_only_the_commands_that_run_in_the_background() {
  let mut chat = empty_chat();
  chat.runs(Task {
    background: false,
    ..command(1, "cargo test", scene::now(), TaskState::Running)
  });
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = page(&stage);
  assert!(!screen.is_there("tasks"));
  let begun = scene::now() - 3 * MINUTE;
  stage.chat(CSV, |chat| {
    chat.runs(command(2, "cargo run -- serve", begun, TaskState::Running));
    chat.runs(command(
      3,
      "npm run dev &",
      begun,
      TaskState::LeftRunning { code: 0, at: begun },
    ));
  });
  let says_it = Task {
    description: Some(" Builds the\n pages ".to_owned()),
    ..command(4, "cargo doc", begun, TaskState::Running)
  };
  stage.chat(CSV, |chat| chat.runs(says_it));
  screen.awaits_id("task-4");
  assert_eq!(says(&screen, "task-4"), "Builds the pages 3 min");
  assert_eq!(screen.ids("task-"), ["task-2", "task-3", "task-4"]);
  assert_eq!(says(&screen, "task-2"), "cargo run -- serve 3 min");
  assert_eq!(says(&screen, "task-3"), "npm run dev & Programs still run");
}

#[test]
fn details_say_that_nothing_goes_on_without_a_runner() {
  let mut chat = empty_chat();
  chat.begins(&codex());
  helps(&mut chat, 1, "review", None);
  let begun = scene::now() - 3 * MINUTE;
  chat.runs(command(2, "cargo run -- serve", begun, TaskState::Running));
  chat.runs(command(
    3,
    "npm run dev &",
    begun,
    TaskState::LeftRunning { code: 0, at: begun },
  ));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = page(&stage);
  assert_eq!(says(&screen, "task-3"), "npm run dev & Programs still run");
  stage.reach(Reach::Waits);
  stage.cut();
  screen.until("the runner is away", |screen| {
    screen.wait(Duration::from_secs(1));
    screen.desk.known.is_away()
  });
  screen.settle();
  for (row, name) in [
    ("helper-1", "review · DeepSeek broke off"),
    ("task-2", "cargo run -- serve Stopped"),
    ("task-3", "npm run dev & Stopped"),
  ] {
    assert_eq!(says(&screen, row), name);
  }
}

#[test]
fn details_begin_with_what_runs_or_has_failed() {
  let mut chat = empty_chat();
  let ends = [
    Some(Ended::Done),
    Some(Ended::Stopped),
    Some(failed()),
    None,
    Some(Ended::Done),
    None,
  ];
  chat.begins(&codex());
  for (number, ended) in (1..).zip(ends) {
    helps(&mut chat, number, &format!("part {number}"), ended);
  }
  let (begun, at) = (scene::now() - 2 * MINUTE, scene::now() - MINUTE);
  let ends = [
    TaskState::Ended { code: 0, at },
    TaskState::Ended { code: 1, at },
    TaskState::Stopped { at },
    TaskState::Running,
  ];
  for (id, state) in (1..).zip(ends) {
    chat.runs(command(id, &format!("step {id}"), begun, state));
  }
  let mut world = scene::world_with(chat);
  world.server("Postgres", failed_server());
  let stage = Stage::with(world);
  let mut screen = page(&stage);

  assert_eq!(screen.ids("helper-"), ["helper-4", "helper-6", "helper-3"]);
  assert_eq!(screen.ids("task-"), ["task-4", "task-2", "task-1"]);
  assert_eq!(says(&screen, "task-2"), "step 2 Failed");
  assert_eq!(says(&screen, "task-1"), "step 1 1 min");
  let servers = |screen: &Screen<'_>| {
    let mut servers = screen.ids("server-");
    servers.retain(|id| !id.ends_with("-says"));
    servers
  };
  assert_eq!(servers(&screen), ["server-Figma", "server-Postgres", "server-GitHub"]);
  assert!(!screen.is_there("more-servers"), "Playwright is off");

  screen.click("more-helpers");
  let all = [4, 6, 3, 1, 2, 5].map(|number| format!("helper-{number}"));
  assert_eq!(screen.ids("helper-"), all);
  screen.click("more-tasks");
  assert_eq!(screen.ids("task-"), ["task-4", "task-2", "task-1", "task-3"]);
  assert_eq!(says(&screen, "task-3"), "step 3 Stopped");
}

#[test]
fn details_say_how_full_the_conversation_of_the_chosen_agent_is() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  stage.change(|world| {
    let models = world.models.get_mut(CODEX).unwrap().as_mut().unwrap();
    models[1].context_window = Some(100_000);
    models[2].context_window = None;
  });
  let mut screen = page(&stage);
  assert_eq!(says(&screen, "context"), "Context 34%", "of the agent that worked last");

  goes_on_with(&mut screen, CLAUDE, None);
  assert_eq!(says(&screen, "context"), "Context 22%");
  goes_on_with(&mut screen, CLAUDE, Some("claude-haiku-5-5"));
  assert_eq!(
    says(&screen, "context"),
    "Context 22%",
    "nobody says how much fits into Haiku"
  );
  goes_on_with(&mut screen, CODEX, Some("gpt-6.2-astra"));
  assert_eq!(
    says(&screen, "context"),
    "Context 93%",
    "less fits into the other model"
  );
  goes_on_with(&mut screen, CODEX, Some("gpt-6.2-sol"));
  assert_eq!(says(&screen, "context"), "Context 34%");
  goes_on_with(&mut screen, DEEPSEEK, None);
  assert!(!screen.is_there("context"), "DeepSeek has no conversation here");
}

#[test]
fn details_trust_the_agent_more_than_the_list_of_its_models() {
  let mut chat = empty_chat();
  holds(&mut chat, &codex(), 93_000, Some(186_000));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = page(&stage);
  assert_eq!(says(&screen, "context"), "Context 50%");
  goes_on_with(&mut screen, CODEX, None);
  assert_eq!(
    says(&screen, "context"),
    "Context 50%",
    "it is the model of the account"
  );
}

#[test]
fn details_take_how_much_fits_from_the_list_if_the_agent_does_not_say_it() {
  let mut chat = empty_chat();
  holds(&mut chat, &claude(), 93_000, None);
  holds(&mut chat, &codex(), 93_000, None);
  let stage = Stage::with(scene::world_with(chat));
  let held = stage.holds(|ask| matches!(ask, Ask::Models(_)));
  let mut screen = page(&stage);
  assert!(!screen.is_there("context"), "it is not known yet");
  held.go();
  screen.awaits_id("context");
  assert_eq!(says(&screen, "context"), "Context 34%");
  screen.click("context");
  assert_eq!(says(&screen, "context-Claude Code"), "Claude Code 93k");
  assert_eq!(says(&screen, "context-Codex"), "Codex 93k of 272k · 34%");
  screen.picture("details-context-unknown");

  goes_on_with(&mut screen, CLAUDE, None);
  assert!(!screen.is_there("context"));
}

#[test]
fn details_keep_the_agents_in_their_order_while_they_take_turns() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = page(&stage);
  screen.click("context");
  let order = ["context-Claude Code", "context-Codex"];
  assert_eq!(screen.ids("context-"), order);
  stage.chat(CSV, |chat| holds(chat, &claude(), 250_000, Some(1_000_000)));
  screen.until("Claude Code has worked", |screen| {
    says(screen, "context") == "Context 25%"
  });
  assert_eq!(screen.ids("context-"), order);
}

#[test]
fn details_name_the_instructions() {
  let mut world = scene::world();
  let around = world.surroundings.get_mut(FERRY_TIMES).unwrap();
  around.branch = None;
  around.instructions = vec!["docs/CLAUDE.md".to_owned(), r"E:\code\AGENTS.md".to_owned()];
  let stage = Stage::with(world);
  let held = stage.holds(|ask| matches!(ask, Ask::Surroundings(_)));
  let mut screen = page(&stage);
  assert_eq!(says(&screen, "instructions"), "Instructions", "nobody has looked yet");
  assert!(!screen.is_there("add-instructions"));
  held.go();
  screen.until("they are there", |screen| {
    says(screen, "instructions") == "Instructions · CLAUDE.md, 1 more"
  });
  assert!(!screen.is_there("branch"));
  screen.hover("instructions");
  screen.wait(REST);
  screen.wait(REST);
  assert!(screen.shows("docs/CLAUDE.md\nE:\\code\\AGENTS.md"));
  screen.click("instructions");
  let first = Pane::File {
    path: "docs/CLAUDE.md".to_owned(),
  };
  assert!(screen.desk.side.is_open(&first));
}

fn notes_without_instructions() -> Stage {
  let mut world = scene::world();
  let around = Surroundings {
    branch: Some("main".to_owned()),
    instructions: Vec::new(),
  };
  world.surroundings.insert(NOTES_SITE.to_owned(), around);
  let chat = world.chat_mut(LINKS).unwrap();
  chat.files = vec![edited("footer.css", Some(Lines { added: 4, removed: 2 }))];
  let at = chat.at;
  holds(chat, &claude(), 90_000, Some(1_000_000));
  chat.ends_at(at);
  Stage::with(world)
}

fn page_with_the_box(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::of(stage, (900, 500), |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    let message = MessageBox {
      id: "message".into(),
      text: chat.draft.text.clone(),
      hint: "Reply to Claude Code".to_owned(),
      suggestion: None,
      edits: None,
      pictures: Arc::default(),
      sees_no_pictures: false,
      state: State::Ready,
      delivery: Default::default(),
      agent_works: false,
      focus: desk.places.message_box().clone(),
      caret: Signal::new(None),
      names_files: true,
      names: Signal::new(None),
      agent: Arc::new(|_| Row::new().into()),
      on_press: Arc::new(|_| {}),
    };
    let key = format!("details-{}", chat.identity);
    let details = ctx.mount_keyed::<Details>(&key, DetailsProps { chat, lie_over: false });
    let left = Column::new().flex(1.0).padding(Space::Lg).child(Element::from(message));
    let right = Column::new().width(WIDE).height(500.0).child(details);
    Row::new()
      .width(900.0)
      .background(Shade::Panel)
      .child(left)
      .child(right)
      .into()
  });
  screen.open(LINKS);
  screen.awaits_id("add-instructions");
  screen
}

#[test]
fn details_ask_for_instructions_in_the_message_box() {
  let stage = notes_without_instructions();
  let mut screen = page_with_the_box(&stage);
  screen.click("servers");
  screen.open(LINKS);
  screen.click("context");
  assert_eq!(screen.focus().as_deref(), Some("context"));
  stage.forget_asked();
  screen.click("add-instructions");
  screen.settle();
  assert_eq!(screen.value("message-text"), REQUEST);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  screen.click("add-instructions");
  screen.settle();
  assert_eq!(screen.value("message-text"), REQUEST, "it stands there already");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  let text = screen.desk.known.shown().get_untracked().draft.text.clone();
  for (before, after) in [
    (" \n", REQUEST.to_owned()),
    ("Fix the footer.", format!("Fix the footer.\n\n{REQUEST}")),
    ("Fix the footer.\n", format!("Fix the footer.\n\n{REQUEST}")),
    ("Fix the footer.\n\n", format!("Fix the footer.\n\n{REQUEST}")),
    (&format!("{REQUEST} Soon."), format!("{REQUEST} Soon.")),
  ] {
    text.set(before.to_owned());
    screen.settle();
    screen.click("add-instructions");
    screen.settle();
    assert_eq!(text.get_untracked(), after, "after {before:?}");
  }
  let says_something = |ask: &Ask| matches!(ask, Ask::Say { .. } | Ask::Begin { .. }).then_some(());
  assert_eq!(stage.asked(says_something), [], "nothing is sent");
}

#[test]
fn details_ask_for_instructions_after_the_message_that_is_on_its_way() {
  for is_taken in [true, false] {
    let stage = notes_without_instructions();
    let mut screen = page_with_the_box(&stage);
    let is_message = |ask: &Ask| matches!(ask, Ask::Say { .. });
    if !is_taken {
      stage.refuses(is_message, "The agent is busy.");
    }
    let held = stage.holds(is_message);
    let chat = screen.desk.known.shown().get_untracked();
    chat.draft.text.set("Fix the footer.".to_owned());
    chat.send();
    screen.settle();
    for _ in 0..2 {
      screen.click("add-instructions");
      screen.settle();
      assert_eq!(chat.draft.text.get_untracked(), "Fix the footer.");
    }
    held.go();
    let expected = match is_taken {
      true => REQUEST.to_owned(),
      false => format!("Fix the footer.\n\n{REQUEST}"),
    };
    screen.until("the request is there", |_| chat.draft.text.get_untracked() == expected);
    screen.settle();
    assert_eq!(chat.draft.text.get_untracked(), expected);
  }
}

#[test]
fn details_sign_in_to_a_server() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = page(&stage);
  let figma = SignInTo::Server("Figma".to_owned());
  assert_eq!(says(&screen, "server-Figma"), "F Figma Sign in");
  screen.click("sign-in-Figma");
  screen.awaits_id("cancel-Figma");
  assert_eq!(says(&screen, "server-Figma-says"), "Waiting for your browser");
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(CSV));

  screen.click("cancel-Figma");
  screen.settle();
  assert!(screen.is_there("cancel-Figma"), "a double click is one press");
  screen.wait(DOUBLE);
  screen.click("cancel-Figma");
  screen.awaits_id("sign-in-Figma");
  assert!(!screen.is_there("server-Figma-says"));

  screen.wait(DOUBLE);
  screen.click("sign-in-Figma");
  screen.awaits_id("cancel-Figma");
  stage.sign_in_fails(&figma, "`Figma` did not let you in.");
  screen.awaits_id("sign-in-Figma");
  assert_eq!(says(&screen, "server-Figma-says"), "Figma did not let you in.");

  screen.click("sign-in-Figma");
  screen.awaits_id("cancel-Figma");
  stage.signs_in(&figma);
  screen.until("it is signed in", |screen| {
    !screen.is_there("cancel-Figma") && !screen.is_there("sign-in-Figma")
  });
  stage.change(|world| world.connects("Figma"));
  screen.until("it comes last", |screen| {
    screen.ids("server-") == ["server-GitHub", "server-Postgres", "server-Figma"]
  });
}

fn with_failed_server() -> Stage {
  let mut world = scene::world_with(csv_server_runs());
  world.server("Postgres", failed_server());
  Stage::with(world)
}

#[test]
fn details_reconnect_a_server() {
  let stage = with_failed_server();
  let mut screen = page(&stage);
  assert_eq!(says(&screen, "server-Postgres"), "P Postgres Reconnect");
  assert!(
    !screen.is_there("server-Postgres-says"),
    "its page in the settings says why"
  );

  let held = stage.holds(is_reconnect);
  let (x, y) = screen.bounds("reconnect-Postgres").center();
  screen.click("reconnect-Postgres");
  screen.until("it is on its way", |screen| !screen.is_there("reconnect-Postgres"));
  assert_eq!(says(&screen, "server-Postgres"), "P Postgres");
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert_eq!(
    screen.desk.places.now().get_untracked(),
    Place::Chat(CSV),
    "a double click is one press"
  );
  held.go();
  screen.settle();
  assert!(!screen.is_there("reconnect-Postgres"), "it connects");
  stage.change(|world| world.server("Postgres", failed_server()));
  screen.awaits_id("reconnect-Postgres");
  assert_eq!(says(&screen, "server-Postgres-says"), FAILED, "it did not help");

  screen.click("reconnect-Postgres");
  screen.until("it is on its way", |screen| !screen.is_there("reconnect-Postgres"));
  screen.settle();
  stage.change(|world| world.connects("Postgres"));
  screen.until("it works", |screen| {
    screen.ids("server-").last().unwrap() == "server-Postgres"
  });
  assert_eq!(reconnects(&stage), ["Postgres", "Postgres"]);
}

#[test]
fn details_wait_for_what_a_reconnected_server_says() {
  let stage = with_failed_server();
  let mut screen = page(&stage);
  // As when the news that it connects and the news that it has failed again come at once.
  stage.answers(|ask| is_reconnect(ask).then_some(Ok(Reply::Done)));
  screen.click("reconnect-Postgres");
  screen.settle();
  assert!(!screen.is_there("reconnect-Postgres"));
  screen.wait(Duration::from_secs(1));
  screen.awaits_id("reconnect-Postgres");
  assert_eq!(says(&screen, "server-Postgres-says"), FAILED);
}

#[test]
fn details_say_why_a_server_was_not_reconnected() {
  let stage = with_failed_server();
  let mut screen = page(&stage);
  stage.refuses(is_reconnect, "`Postgres` is no longer there.");
  screen.click("reconnect-Postgres");
  screen.awaits_id("server-Postgres-says");
  assert_eq!(says(&screen, "server-Postgres-says"), "Postgres is no longer there.");
  screen.picture("details-server-refused");
  stage.change(|world| world.connects("Figma"));
  screen.until("Figma works", |screen| !screen.is_there("sign-in-Figma"));
  assert_eq!(says(&screen, "server-Postgres-says"), "Postgres is no longer there.");
  stage.change(|world| world.connects("Postgres"));
  screen.until("it works", |screen| !screen.is_there("reconnect-Postgres"));
  assert!(!screen.is_there("server-Postgres-says"));
}

#[test]
fn details_reconnect_a_server_with_the_keyboard() {
  let stage = with_failed_server();
  let mut screen = page(&stage);
  while screen.focus().as_deref() != Some("reconnect-Postgres") {
    screen.key("Tab");
  }
  screen.key("Enter");
  screen.until("it is on its way", |screen| !screen.is_there("reconnect-Postgres"));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("server-Postgres"));
}

#[test]
fn details_are_as_they_were_after_a_pane() {
  let mut chat = csv_server_runs();
  let done = || Some(Ended::Done);
  (2..=5).for_each(|number| helps(&mut chat, number, &format!("part {number}"), done()));
  let mut world = scene::world_with(chat);
  world.server("Postgres", failed_server());
  let stage = Stage::with(world);
  stage.refuses(is_reconnect, "It is not there.");
  let mut screen = page(&stage);
  screen.resize(1400, 900);
  screen.click("context");
  screen.click("more-helpers");
  screen.click("reconnect-Postgres");
  screen.awaits_id("server-Postgres-says");
  screen.click("changes");
  screen.settle();
  assert!(!screen.is_there("context"));
  screen.desk.side.close(&Pane::Changes { file: None });
  screen.settle();
  assert!(screen.is_there("context-Codex"));
  assert_eq!(screen.ids("helper-").len(), 5);
  assert_eq!(says(&screen, "server-Postgres-says"), "It is not there.");
}

#[test]
fn details_are_scrolled_as_before_after_the_settings() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = Screen::on(&stage);
  screen.resize(1536, 480);
  screen.open(CSV);
  screen.settle();
  let stood = screen.bounds("changes").y;
  screen.scroll("place-of-details", 120.0);
  screen.settle();
  let read = screen.bounds("changes").y;
  assert!(read < stood - 100.0, "{read} after {stood}");
  screen.key("Ctrl+,");
  screen.settle();
  assert!(!screen.is_there("place-of-details"));
  screen.key(BACK);
  screen.settle();
  assert_eq!(screen.bounds("changes").y, read);
}

#[test]
fn details_render_only_the_card_that_changed() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = page(&stage);
  let mut after =
    |change: &dyn Fn(&mut Conversation)| cards_rendered(&mut screen, |stage| stage.chat(CSV, |chat| change(chat)));
  let changed = edited("a.rs", Some(Lines { added: 1, removed: 0 }));
  assert_eq!(after(&|chat| chat.files.push(changed.clone())), ["ChangesCard"]);
  assert_eq!(after(&|chat| chat.is_over(2, 0)), ["TasksCard"]);
  assert_eq!(
    after(&|chat| holds(chat, &codex(), 100_000, Some(272_000))),
    ["ContextCard"]
  );
  assert_eq!(after(&|chat| helps(chat, 2, "review", None)), ["HelpersCard"]);
  let works = |chat: &mut Conversation| chat.as_helper(2, |chat| chat.text("I look at it."));
  assert_eq!(after(&works), [""; 0]);

  let connects = |stage: &Stage| stage.change(|world| world.connects("Figma"));
  assert_eq!(cards_rendered(&mut screen, connects), ["ServersCard"]);
  let draft = screen.desk.known.shown().get_untracked().draft.text.clone();
  assert_eq!(
    cards_rendered(&mut screen, |_| draft.set("Thank you".to_owned())),
    [""; 0]
  );
}

#[test]
fn details_hold_what_is_long_and_strange() {
  let mut chat = csv_server_runs();
  let long = "timetable-import-of-the-harbour-office-".repeat(30);
  let strange = "שלום \u{202e}gnp.exe\u{2066}\nsecond line";
  helps(&mut chat, 2, &long, None);
  helps(&mut chat, 3, strange, None);
  (4..=100).for_each(|number| helps(&mut chat, number, &format!("part {number}"), Some(Ended::Done)));
  chat.runs(command(9, &long, scene::now(), TaskState::Running));
  chat.runs(command(10, strange, scene::now(), TaskState::Running));
  let mut world = scene::world_with(chat);
  let around = world.surroundings.get_mut(FERRY_TIMES).unwrap();
  around.branch = Some(format!("{strange}{long}"));
  around.instructions = vec![format!("{long}.md"), strange.to_owned()];
  let failed = ServerState::Failed {
    why: Told::said(format!("{strange} {long}")),
    output: String::new(),
    again: false,
  };
  world.server("Postgres", failed.clone());
  let stage = Stage::with(world);
  let mut screen = page(&stage);
  screen.click("reconnect-Postgres");
  screen.until("it is on its way", |screen| !screen.is_there("reconnect-Postgres"));
  screen.settle();
  stage.change(|world| world.server("Postgres", failed));
  screen.awaits_id("server-Postgres-says");
  assert_eq!(screen.sticks_out_of("details"), [""; 0]);
  assert!(!screen.shows("\u{202e}"));
  screen.click("more-helpers");
  assert_eq!(screen.ids("helper-").len(), 100);
  assert_eq!(screen.sticks_out_of("details"), [""; 0]);
  screen.picture("details-long");
}

#[test]
fn details_stand_where_they_are_drawn() {
  let stage = Stage::with(scene::world_with(csv_server_runs()));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  let folder = screen.bounds("project-folder");
  assert_eq!((folder.x, folder.y, folder.width), (1232.0, 88.0, 280.0));
}

#[test]
fn details_name_the_servers_that_are_on_in_this_chat() {
  let stage = Stage::drawn();
  let mut screen = page(&stage);
  assert!(screen.is_there("server-GitHub"));
  stage.chat(PARSER, |chat| {
    _ = chat.listed.servers.insert("GitHub".to_owned(), false)
  });
  screen.settle();
  assert!(screen.is_there("server-GitHub"));
  stage.chat(CSV, |chat| _ = chat.listed.servers.insert("GitHub".to_owned(), false));
  screen.until("it is off here", |screen| !screen.is_there("server-GitHub"));
  screen.open(PARSER);
  screen.settle();
  stage.chat(PARSER, |chat| chat.listed.servers.clear());
  screen.until("it is on there", |screen| screen.is_there("server-GitHub"));
}
