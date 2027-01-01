mod moving;
mod under_messages;

use std::time::Duration;

use serde_json::json;
use simpleharness::place::Pane;
use simpleharness_link::agent::{Limit, Model};
use simpleharness_link::chat::ChatId;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::turn::{Ended, HelperNews};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::Cost;
use url::Url;

use crate::support::conversation::{Conversation, who};
use crate::support::keeper::{MINI, connected};
use crate::support::scene::{self, CLAUDE, CSV, FERRY_TIMES, OPENROUTER, PARSER, PHOTO_SORTER, ROUTES};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::Stage;
use crate::support::world::World;

const HEARS_THE_WINDOW: [(&str, usize); 4] = [("Front", 1), ("Keep", 1), ("Measure", 1), ("ButtonsOfWindow", 1)];
const A_ROW: usize = 10;
const SERVER: u32 = 1;
const TESTS: u32 = 2;
const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: u64 = 60 * 60_000;

#[derive(Clone, Copy)]
struct Size {
  entries: usize,
  chats: usize,
  helpers: u32,
}

const FEW: Size = Size {
  entries: 10,
  chats: 0,
  helpers: 0,
};
/// More entries and chats than are built at once, so that still more of them cost the same to the last node.
const MORE_THAN_IN_VIEW: Size = Size {
  entries: 1_000,
  chats: 60,
  ..MANY
};
const MANY: Size = Size {
  entries: 5_000,
  chats: 200,
  helpers: 3,
};

fn runs(chat: &mut Conversation, task: u32, command: &str, background: bool) {
  let call = format!("call-{task}");
  chat.calls(
    &call,
    "run_command",
    json!({ "command": command, "background": background }),
  );
  chat.runs(Task {
    id: task,
    who: who("Codex"),
    call: call.clone(),
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background,
    begun: chat.at,
    state: TaskState::Running,
    from_terminal: false,
  });
  if background {
    chat.gives(&call, "Started.");
  }
}

fn at_work(entries: usize, helpers: u32) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  while chat.entries.len() < entries {
    chat.said("And this?");
    chat.begins(&scene::codex());
    chat.text("I look at it.");
    let number = chat.entries.len();
    for tool in ["read_file", "server__tool"] {
      chat.uses(
        &format!("{tool}-{number}"),
        tool,
        json!({"path": "src/import/csv.rs"}),
        "text",
      );
    }
    chat.text("That was all.");
    chat.ends(Ended::Done);
  }
  chat.said("Go on.");
  chat.begins(&scene::codex());
  for number in 1..=helpers {
    let (call, name) = (format!("helper-{number}"), format!("helper {number}"));
    chat.calls(&call, "delegate", json!({ "name": name }));
    let begun = HelperNews::Begun {
      by: scene::deepseek_flash(),
      name,
      task: "Look at the parser.".to_owned(),
      call,
      terms: Default::default(),
    };
    chat.helps(number, begun);
  }
  scene::changes_the_loop(&mut chat);
  runs(&mut chat, SERVER, "cargo run -- serve", true);
  chat.prints(SERVER, "Listening\n");
  chat.uses("asked", "server__tool", json!({"path": "a"}), "It is done");
  runs(&mut chat, TESTS, "cargo test", false);
  chat.prints(TESTS, "Compiling\n");
  chat.text("It begins");
  chat.ends_at(scene::now());
  chat
}

fn world(
  Size {
    entries,
    chats,
    helpers,
  }: Size,
) -> World {
  let mut world = scene::world_with(at_work(entries, helpers));
  world.chats.extend((0..chats).map(|number| {
    let at = scene::now() - 3 * HOUR - number as u64 * 60_000;
    let mut chat = Conversation::new(100 + number as ChatId, PHOTO_SORTER, &format!("Chat {number}"), at);
    chat.said("Do it");
    chat.begins(&scene::claude());
    chat.ends(Ended::Done);
    chat.ends_at(at);
    chat
  }));
  let models = (1..=300).map(|number| Model {
    id: format!("maker/model-{number}"),
    name: format!("maker/model-{number}"),
    efforts: Vec::new(),
    context_window: None,
    sees_pictures: None,
    limited_as: None,
  });
  world.models.insert(OPENROUTER.to_owned(), Ok(models.collect()));
  world
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  let more = format!("project-{PHOTO_SORTER}-show-more");
  while screen.is_there(&more) {
    screen.scroll("sidebar", 100_000.0);
    screen.click(&more);
    screen.settle();
  }
  screen.scroll("sidebar", -100_000.0);
  screen.leave();
  screen
}

type Does<'d> = &'d dyn Fn(&Stage, &mut Screen);

fn costs(sizes: [Size; 2], before: Does, does: Does) -> [Cost; 2] {
  sizes.map(|size| {
    let stage = Stage::with(world(size));
    let mut screen = opened(&stage);
    before(&stage, &mut screen);
    screen.cost(|screen| does(&stage, screen))
  })
}

#[track_caller]
fn both<const N: usize>(costs: [Cost; 2], renders: [(&'static str, usize); N], most_passes: usize, most_laid_out: u32) {
  for cost in costs {
    assert_eq!(cost.renders, renders.into());
    at_most(&cost, most_passes, most_laid_out);
  }
}

#[track_caller]
fn at_most(cost: &Cost, passes: usize, laid_out: u32) {
  assert!(cost.passes <= passes && cost.nodes_laid_out <= laid_out, "{cost:?}");
}

#[track_caller]
fn the_same([some, many]: [Cost; 2]) -> Cost {
  assert_eq!(
    (some.renders, some.nodes_laid_out),
    (many.renders.clone(), many.nodes_laid_out)
  );
  // At the edge of what a list builds one more row can stand in the one than in the other.
  assert!(some.nodes_in_tree.abs_diff(many.nodes_in_tree) < A_ROW, "{many:?}");
  many
}

fn nothing(_: &Stage, _: &mut Screen) {}

fn press_step(screen: &mut Screen, says: &str) {
  let steps = screen.ids("step-").into_iter();
  let step = steps.filter(|id| screen.text(id).contains(says)).last();
  let step = step.unwrap_or_else(|| panic!("no step says {says}: {}", screen.outline()));
  screen.click(&step);
}

#[test]
fn quick_a_letter_renders_nothing() {
  let begins = |_: &Stage, screen: &mut Screen| {
    screen.click("message-text");
    screen.write("a");
  };
  let writes = |_: &Stage, screen: &mut Screen| screen.write("b");
  both(costs([FEW, MANY], &begins, &writes), [], 2, 8);
}

#[test]
fn quick_200_chats_are_no_more_to_go_through_than_fit_into_the_sidebar() {
  let sizes = [Size { chats: 0, ..MANY }, MANY];
  let moves = |_: &Stage, screen: &mut Screen| screen.hover("message-text");
  let [none, many] = costs(sizes, &nothing, &moves).map(|cost| cost.nodes_in_tree);
  // 21 rows of 19.
  assert!(none > 0 && many <= none + 400, "{none} without them, {many} with them");
}

#[test]
fn quick_200_chats_of_another_computer_cost_a_page_nothing() {
  let costs = [false, true].map(|with_another| {
    let stage = Stage::with(world(MANY));
    let mini = Stage::beside(&stage, "Mini PC", world(Size { entries: 10, ..MANY }));
    stage.keeper.change(|stands| {
      *stands = connected();
      stands.devices.retain(|device| device.id == MINI && with_another);
    });
    let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
    screen.open(CSV);
    screen.settle();
    screen.click("message-text");
    screen.write("a");
    screen.settle();
    let names_one = |id: &String| id.ends_with("-computer");
    assert_eq!(screen.ids("chat-1-").iter().any(names_one), with_another);
    [
      screen.cost(|screen| screen.write("b")),
      screen.cost(|screen| {
        stage.chat(CSV, |chat| chat.text(" and goes on"));
        screen.settle();
      }),
      screen.cost(|_| mini.chat(CSV, |chat| chat.text(" and goes on"))),
    ]
  });
  let [alone, beside] = costs.map(|costs| costs.map(|cost| cost.renders));
  assert_eq!(alone, beside);
}

#[test]
fn quick_a_piece_of_a_reply_renders_that_reply() {
  let writes = |stage: &Stage, _: &mut Screen| stage.chat(CSV, |chat| chat.text(" and goes on"));
  // lurq renders a `Markdown` twice for each new text, and what it grows in with the row.
  let renders = [("LineRow", 1), ("Growing", 1), ("ReplyText", 1), ("Markdown", 2)];
  both(costs([FEW, MANY], &nothing, &writes), renders, 3, 6);
}

#[test]
fn quick_a_piece_that_nobody_sees_draws_nothing() {
  let costs = costs([MORE_THAN_IN_VIEW, MANY], &nothing, &|stage, _| {
    stage.chat(CSV, |chat| chat.as_helper(1, |chat| chat.text("I look at it.")));
    stage.chat(PARSER, |chat| chat.text("The summer timetable is a table."));
  });
  both(costs, [], 0, 0);
}

#[test]
fn quick_a_command_that_prints_renders_its_step() {
  let prints = |stage: &Stage, screen: &mut Screen| {
    stage.chat(CSV, |chat| chat.prints(TESTS, "running 3 tests\n"));
    screen.settle();
  };
  let opens = |stage: &Stage, screen: &mut Screen| {
    screen.wait(SECOND);
    screen.click("at-work");
    screen.settle();
    // After a press the list renders once more by itself. With the fourth line no row leaves the edge of the list, which would
    // lay it out once more.
    (0..3).for_each(|_| prints(stage, screen));
  };
  let renders = [
    ("LineRow", 1),
    ("AtWorkLine", 1),
    ("Printing", 1),
    ("OutputView", 2),
    ("CopyButton", 1),
    ("TooltipHost", 1),
    ("Lines", 1),
    ("StepLine", 1),
    ("VirtualizedMountList", 3),
    // What is handed to it is made anew with each piece, the button that copies as well.
    ("Unfolding", 1),
    ("CopyButton", 1),
    ("TooltipHost", 1),
  ];
  both(costs([FEW, MANY], &opens, &prints), renders, 4, 53);
}

#[test]
fn quick_a_step_that_opens_renders_no_more_in_a_long_chat() {
  let opens = |_: &Stage, screen: &mut Screen| press_step(screen, "server tool");
  let without_the_row_at_the_edge = |mut cost: Cost| {
    assert!(cost.renders.remove("LineRow").is_none_or(|rows| rows == 1), "{cost:?}");
    cost
  };
  let costs = costs([MORE_THAN_IN_VIEW, MANY], &nothing, &opens);
  let cost = the_same(costs.map(without_the_row_at_the_edge));
  // Its frames on the way are counted as well, and those in which the button to the end fades in.
  at_most(&cost, 8, 191);
  assert!(!cost.renders.contains_key("Lines"), "{cost:?}");
}

#[test]
fn quick_another_chat_renders_no_more_if_it_is_long() {
  let leaves = |_: &Stage, screen: &mut Screen| screen.open(ROUTES);
  let opens = |_: &Stage, screen: &mut Screen| screen.open(CSV);
  let cost = the_same(costs([MORE_THAN_IN_VIEW, MANY], &leaves, &opens));
  at_most(&cost, 3, 867);
  assert_eq!(cost.renders["ListedChat"], 2, "{cost:?}");
  assert!(cost.renders["LineRow"] <= 38, "{cost:?}");
  assert!(cost.renders.values().sum::<usize>() <= 376, "{cost:?}");
}

#[test]
fn quick_scrolling_renders_no_more_in_a_long_chat() {
  let scrolls = |_: &Stage, screen: &mut Screen| (0..20).for_each(|_| screen.scroll("lines", -300.0));
  let [some, cost] = costs([MORE_THAN_IN_VIEW, MANY], &nothing, &scrolls);
  let names: Vec<_> = some.renders.keys().collect();
  assert_eq!(names, cost.renders.keys().collect::<Vec<_>>());
  // A step of the wheel can end just before a row in the one, and just behind it in the other.
  let is_as_many = |name: &&str| some.renders[*name].abs_diff(cost.renders[*name]) <= 2;
  assert!(names.iter().all(|name| is_as_many(name)), "{some:?} and {cost:?}");
  // The row more that can stand at the edge of what a list builds is in one of them laid out within the list.
  assert!(
    some.nodes_laid_out.abs_diff(cost.nodes_laid_out) <= 1,
    "{some:?} and {cost:?}"
  );
  // The first turn of the wheel also has the button to the end fade in.
  at_most(&cost, 25, 2_986);
  assert!(cost.renders["LineRow"] <= 24, "{cost:?}");
  // Each time the pointer comes from one reply to another, and the rows under both of them come and go.
  assert!(cost.renders["UnderRow"] <= 24 + 2 * 20, "{cost:?}");
}

#[test]
fn quick_scrolling_the_sidebar_renders_the_rows_that_come() {
  let scrolls = |_: &Stage, screen: &mut Screen| (0..20).for_each(|_| screen.scroll("sidebar", 100.0));
  let cost = the_same(costs([Size { chats: 500, ..MANY }, MANY], &nothing, &scrolls));
  at_most(&cost, 25, 1_765);
  // 2,000 are 63 rows, and it goes on four rows at a time.
  assert!(cost.renders["ListedChat"] <= 64, "{cost:?}");
  assert!(cost.renders["ChatsOfProject"] <= 20, "{cost:?}");
}

#[test]
fn quick_the_pointer_over_the_sidebar_renders_nothing() {
  let rests = |_: &Stage, screen: &mut Screen| screen.hover(&format!("chat-{PARSER}"));
  let moves = |_: &Stage, screen: &mut Screen| {
    screen.hover(&format!("chat-{ROUTES}"));
    screen.hover(&format!("project-{PHOTO_SORTER}"));
  };
  both(costs([FEW, MANY], &rests, &moves), [], 6, 5);
}

#[test]
fn quick_a_second_renders_what_counts_it() {
  let waits = |_: &Stage, screen: &mut Screen| screen.wait(SECOND);
  // By then the line at work tells of the command and how long that runs.
  let has_waited = |_: &Stage, screen: &mut Screen| screen.wait(6 * SECOND);
  for cost in costs([FEW, MANY], &has_waited, &waits) {
    // On a busy computer not all that count hear of the second in time for the same frame.
    assert!(cost.renders.keys().eq(&["Counting"]), "{cost:?}");
    assert!(cost.renders["Counting"] <= 5, "{cost:?}");
    at_most(&cost, 5, 190);
  }
}

#[test]
fn quick_a_search_among_300_models_renders_the_menu() {
  let opens = |_: &Stage, screen: &mut Screen| {
    screen.click("agent");
    // Over the menu the pointer would take the keys to its own line.
    screen.leave();
    screen.write("m");
    screen.settle();
    assert_eq!(screen.ids("found-").len(), 100);
  };
  let writes = |_: &Stage, screen: &mut Screen| {
    screen.write("o");
    assert_eq!(screen.ids("found-").len(), 100);
  };
  // Kinds of components, not how many render: the last three do in each of the 50 lines.
  let renders = ["Offers", "Floats", "TooltipHost", "Drawn", "HearsFirst"].map(|name| (name, 1));
  both(costs([FEW, MANY], &opens, &writes), renders, 2, 1_780);
}

#[test]
fn quick_a_new_chat_in_the_sidebar_renders_its_own_row() {
  let begins = |stage: &Stage, _: &mut Screen| {
    stage.change(|world| {
      let mut chat = Conversation::new(90, FERRY_TIMES, "Something new", scene::now());
      chat.said("Do it");
      chat.begins(&scene::claude());
      world.chats.push(chat);
    });
  };
  let renders = [
    ("ChatsOfProject", 1),
    ("Reaching", 1),
    ("Placed", 1),
    // Of the project, whose slot it is in, and of the row.
    ("Unfolding", 2),
    ("ListedChat", 1),
    ("SidebarRow", 1),
    ("AtWork", 1),
    ("TooltipHost", 2),
    ("Drawn", 1),
  ];
  both(costs([FEW, MANY], &nothing, &begins), renders, 5, 101);
}

fn all_ends(stage: &Stage, screen: &mut Screen) {
  stage.chat(CSV, |chat| {
    chat.is_over(SERVER, 0);
    chat.is_over(TESTS, 0);
    chat.ends(Ended::Done);
  });
  stage.chat(PARSER, |chat| chat.ends(Ended::Done));
  screen.settle();
  // Until then Send is dimmed.
  screen.wait(DOUBLE);
}

#[test]
fn quick_a_command_that_begins_to_run_renders_the_line_at_work_only_when_it_says_another_thing() {
  let begins = |stage: &Stage, screen: &mut Screen| {
    stage.chat(CSV, |chat| {
      chat.gives("call-2", "Exit code 0 after 1.0 s.");
      runs(chat, 3, "cargo clippy", false);
    });
    screen.settle();
  };
  let waits = |_: &Stage, screen: &mut Screen| (0..40).for_each(|_| screen.wait(SECOND / 4));
  for cost in costs([FEW, MANY], &begins, &waits) {
    // It names the command, and later counts how long that runs.
    assert!(cost.renders["AtWorkLine"] <= 2, "{cost:?}");
    assert!(!cost.renders.contains_key("Lines"), "{cost:?}");
    assert!(!cost.renders.contains_key("LineRow"), "{cost:?}");
  }
}

#[test]
fn quick_a_minute_renders_the_chats_whose_age_changes() {
  let stage = Stage::with(world(MANY));
  let mut screen = opened(&stage);
  all_ends(&stage, &mut screen);
  let rows = |screen: &Screen| {
    let rows = screen.ids("chat-").into_iter().filter(|id| !id.contains("-more"));
    rows.map(|id| screen.text(&id)).collect::<Vec<_>>()
  };
  let times = |screen: &Screen| {
    let times = screen.ids("under-").into_iter().filter(|id| id.ends_with("-when"));
    times.map(|id| screen.text(&id)).collect::<Vec<_>>()
  };
  let times_before = times(&screen);
  let before = rows(&screen);
  let cost = screen.cost(|screen| screen.wait(MINUTE));
  let after = rows(&screen);
  let changed = before.iter().zip(&after).filter(|(before, after)| before != after);
  let changed = changed.count();
  assert!(
    before.len() > 20 && (1..10).contains(&changed),
    "{changed} of {after:?}"
  );
  let passed = times_before
    .iter()
    .zip(times(&screen))
    .filter(|(before, after)| *before != after);
  let passed = passed.count();
  assert!(passed > 0, "{times_before:?}");
  let renders = [
    ("ListedChat", changed),
    ("SidebarRow", changed),
    ("TooltipHost", changed + passed),
    ("When", passed),
  ];
  assert_eq!(cost.renders, renders.into());
  at_most(&cost, 3, 61);
}

#[test]
fn quick_a_ring_turns_without_a_render_and_at_rest_nothing_is_drawn() {
  let stage = Stage::with(world(MANY));
  let mut screen = opened(&stage);
  screen.wait(6 * SECOND);
  screen.hold_still();
  let mut drawn = 0;
  let cost = screen.cost(|screen| drawn = screen.draws_in(SECOND));
  assert!(cost.renders.keys().eq(&["Counting"]), "{cost:?}");
  assert!(cost.renders["Counting"] <= 5 && cost.nodes_laid_out <= 260, "{cost:?}");
  assert!((20..=63).contains(&drawn), "{drawn}");
  all_ends(&stage, &mut screen);
  screen.rest();
  assert_eq!(screen.draws_in(SECOND), 0);
}

#[test]
fn quick_a_menu_renders_alone() {
  let opens = |_: &Stage, screen: &mut Screen| screen.click("under-box-mode");
  let renders = [
    ("ModeMenu", 1),
    ("Floats", 1),
    ("GoesBackWhenClosed", 1),
    ("Line", 1),
    ("HearsFirst", 1),
    ("Begins", 1),
    ("TooltipHost", 1),
  ];
  both(costs([FEW, MANY], &nothing, &opens), renders, 7, 160);
  let closes = |_: &Stage, screen: &mut Screen| screen.key("Esc");
  let renders = [("ModeMenu", 1), ("Floats", 1), ("Line", 1), ("TooltipHost", 2)];
  both(costs([FEW, MANY], &opens, &closes), renders, 3, 5);
}

#[test]
fn quick_a_pane_renders_of_the_chat_only_the_step_that_opens_it() {
  // The pane says which model the helper has. If that were not known yet, the answer could come after the pane was built, and
  // render the row with the helper's name once more.
  let knows = |_: &Stage, screen: &mut Screen| {
    screen.desk.known.models(&scene::deepseek_flash().account);
    screen.settle();
  };
  let opens = |_: &Stage, screen: &mut Screen| screen.desk.side.open(Pane::Helpers { helper: Some(1) });
  let cost = the_same(costs([MORE_THAN_IN_VIEW, MANY], &knows, &opens));
  at_most(&cost, 5, 821);
  // One is that of the step in the chat, and five are in the pane: the task, the name of the helper, its line at work, the
  // space below it and the room for lines that get shorter.
  assert_eq!(cost.renders["LineRow"], 6, "{cost:?}");
  // `StepLine` is there twice, in the app and in `ui`, and draws the line at work as well.
  assert_eq!(cost.renders["StepLine"], 3, "{cost:?}");
  assert!(cost.renders.values().sum::<usize>() <= 123, "{cost:?}");

  let opens = |_: &Stage, screen: &mut Screen| screen.desk.side.open(Pane::Changes { file: None });
  for cost in costs([MORE_THAN_IN_VIEW, MANY], &nothing, &opens) {
    let of_the_chat = ["Transcript", "Lines", "LineRow", "StepLine", "MessageBox"];
    let rendered = of_the_chat.into_iter().find(|name| cost.renders.contains_key(name));
    assert_eq!(rendered, None, "{cost:?}");
    // What has changed, how it is compared and its colours come one after the other, and on a busy computer each has a pass
    // of its own.
    at_most(&cost, 12, 742);
  }
}

#[test]
fn quick_a_narrower_window_renders_only_what_the_room_changes() {
  let a_little = |_: &Stage, screen: &mut Screen| screen.resize(SIZE.0 - 10, SIZE.1);
  both(costs([FEW, MANY], &nothing, &a_little), HEARS_THE_WINDOW, 2, 216);

  let much = |_: &Stage, screen: &mut Screen| {
    screen.resize(1000, SIZE.1);
    screen.settle();
    assert!(!screen.is_there("place-of-details"));
  };
  let [few, many] = costs([FEW, MANY], &nothing, &much);
  let but_what_each_third_row_has = |cost: &Cost| {
    let mut renders = cost.renders.clone();
    renders.remove("BehindTheBox");
    renders
  };
  assert_eq!(but_what_each_third_row_has(&few), but_what_each_third_row_has(&many));
  assert!(many.renders.values().sum::<usize>() <= 35, "{many:?}");
  at_most(&many, 3, 456);
}

#[test]
fn quick_the_edge_of_the_pane_renders_no_more_in_a_long_chat_as_it_is_dragged() {
  let holds = |_: &Stage, screen: &mut Screen| {
    screen.desk.show_beside(&Url::parse("http://localhost:8080/").unwrap());
    screen.settle();
    assert!(screen.is_there("browser-page"));
    let (x, y) = screen.bounds("edge-of-panes").center();
    screen.hold_down("edge-of-panes");
    screen.hover_at(x - 20.0, y);
    screen.settle();
  };
  let drags = |_: &Stage, screen: &mut Screen| {
    let (x, y) = screen.bounds("edge-of-panes").center();
    screen.hover_at(x - 10.0, y);
  };
  let cost = the_same(costs([MORE_THAN_IN_VIEW, MANY], &holds, &drags));
  for of_the_chat in [
    "Transcript",
    "Lines",
    "LineRow",
    "StepLine",
    "MessageBox",
    "Details",
    "Sidebar",
  ] {
    assert!(!cost.renders.contains_key(of_the_chat), "{of_the_chat}: {cost:?}");
  }
}

#[test]
fn quick_a_window_that_is_moved_renders_only_what_asks_where_it_is() {
  let moves = |_: &Stage, screen: &mut Screen| screen.move_to(20, 30);
  both(costs([FEW, MANY], &nothing, &moves), HEARS_THE_WINDOW, 2, 81);
}

#[test]
fn quick_the_limits_of_an_account_draw_nothing() {
  let come = |stage: &Stage, _: &mut Screen| {
    stage.change(|world| {
      world.limits.push(Limit {
        account: CLAUDE.to_owned(),
        model: None,
        ran_as: Vec::new(),
        until: Some(scene::now() + 5 * HOUR),
      });
    });
  };
  both(costs([FEW, MANY], &nothing, &come), [], 0, 0);
}
