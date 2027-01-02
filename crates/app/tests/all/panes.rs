mod at_once;

use std::sync::mpsc;
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::{Column, Text};
use lurq::node::dimension::Dimension;
use serde_json::{Value, json};
use simpleharness::chat::asking::{Asking, AskingProps};
use simpleharness::desk::Desk;
use simpleharness::place::{Page, Pane, Place, Proposal, Side};
use simpleharness::side::panes::{Panes, PanesProps};
use simpleharness_link::approval::{Approval, Decision, FileChange, Need, Part, Special};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{Question, Reply as Said, What};
use simpleharness_link::messages::Ask;
use simpleharness_link::project::{self, Contents};
use simpleharness_link::turn::{Ended, Step, ToolCall};
use simpleharness_link::visible::name_written_out;
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};

use crate::support::conversation::{Conversation, helper, who};
use crate::support::scene::{
  self, CSV, FERRY_TIMES, Far, PARSER, PHOTO_SORTER, ROUTES, asked, csv, csv_edit_asked, csv_server_runs,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

const SIZE: (u32, u32) = (520, 848);
const NARROW: (u32, u32) = (480, 708);
const ALL: Dimension = Dimension::Pct(100.0);

pub const CSV_RS: &str = "src/import/csv.rs";
const CSV_ROWS: &str = "tests/csv_rows.rs";

fn page(stage: &Stage, size: (u32, u32)) -> Screen<'_> {
  Screen::of(stage, size, |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    let is_open = desk.side.opened().get().is_open;
    let key = format!("panes-{}", chat.identity);
    let panes = is_open.then(|| ctx.mount_keyed::<Panes>(&key, PanesProps { chat }));
    Column::new().id("panes").size(ALL, ALL).with_children(panes).into()
  })
}

fn page_of<'s>(stage: &'s Stage, opens: &[Pane]) -> Screen<'s> {
  let mut screen = page(stage, SIZE);
  screen.open(CSV);
  for pane in opens {
    screen.desk.side.open(pane.clone());
  }
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn changes(file: Option<&str>) -> Pane {
  Pane::Changes {
    file: file.map(str::to_owned),
  }
}

pub fn file(path: &str) -> Pane {
  Pane::File { path: path.to_owned() }
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_open(screen: &Screen) -> bool {
  screen.desk.side.opened().get_untracked().is_open
}

fn tabs_to(screen: &mut Screen, id: &str) {
  screen.until(&format!("`{id}` is reached"), |screen| {
    screen.key("Tab");
    screen.focus().as_deref() == Some(id)
  });
}

fn is_chosen(screen: &mut Screen, id: &str) -> bool {
  screen.said(id, "a11y_selected").as_deref() == Some("true")
}

fn whole(text: &str) -> Option<Part<String>> {
  Some(Part::Whole(text.to_owned()))
}

pub fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
  FileChange {
    path: path.to_owned(),
    before: before.and_then(whole),
    after: after.and_then(whole),
  }
}

pub fn edited(path: &str, added: u64, removed: u64) -> Edited {
  Edited {
    path: path.to_owned(),
    from: None,
    how: How::Changed,
    lines: Some(Lines { added, removed }),
    who: who("Claude Code"),
  }
}

pub fn edits(chat: &mut Conversation, files: Vec<Edited>) {
  for (at, edited) in files.into_iter().enumerate() {
    let call = format!("edit-{at}");
    chat.calls(&call, "edit_file", json!({"path": edited.path}));
    if !chat.changes.iter().any(|change| change.path == edited.path) {
      let name = edited.path.clone();
      chat
        .changes
        .push(change(&edited.path, Some("one\n"), Some(&format!("{name}\n"))));
    }
    chat.edits(&call, edited);
    chat.gives(&call, "Done.");
  }
}

fn many(count: usize) -> Conversation {
  let mut chat = csv(Far::Found);
  let files = (1..=count).map(|at| edited(&format!("src/file{at}.rs"), 1, 1));
  edits(&mut chat, files.collect());
  chat
}

fn asks_to_change(changes: Vec<FileChange>, special: &[(&str, Special)]) -> Conversation {
  let mut chat = csv(Far::Found);
  proposes(&mut chat, changes, special);
  chat
}

fn proposes(chat: &mut Conversation, changes: Vec<FileChange>, special: &[(&str, Special)]) {
  let approval = to_change(changes, special);
  chat.step(Step::ToolCall(approval.call.clone()));
  chat.asks(who("Claude Code"), Question::Approval(approval));
}

fn to_change(changes: Vec<FileChange>, special: &[(&str, Special)]) -> Approval {
  let call = ToolCall {
    id: "p1".to_owned(),
    tool: "apply_patch".to_owned(),
    arguments: Value::Null,
  };
  let needs = changes.iter().map(|change| Need::Change {
    path: change.path.clone(),
    outside: false,
    special: special
      .iter()
      .find(|(path, _)| *path == change.path)
      .map(|(_, why)| why.clone()),
  });
  Approval {
    call,
    needs: needs.collect(),
    changes,
    offers: Vec::new(),
  }
}

fn page_that_asks(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::of(stage, SIZE, |ctx| {
    let chat = Desk::of(ctx).known.shown().get();
    let asking = ctx.mount::<Asking>(AskingProps { chat: chat.clone() });
    let panes = Column::new().flex(1.0).min_height(0.0);
    let panes = panes.child(ctx.mount::<Panes>(PanesProps { chat }));
    Column::new().size(ALL, ALL).child(panes).child(asking).into()
  });
  screen.open(CSV);
  screen.settle();
  screen
}

fn proposed(stage: &Stage) -> Pane {
  let question = stage.world(|world| asked(world.chat(CSV).unwrap()));
  Pane::Proposed { question }
}

fn shown(screen: &Screen) -> Option<Proposal> {
  screen.desk.side.shown().get_untracked()
}

pub fn puts(stage: &Stage, path: &str, contents: Contents) {
  stage.change(|world| {
    world.pages.retain(|page| page.path != path);
    world.pages.push(project::Page {
      path: path.to_owned(),
      contents,
    });
  });
}

pub fn text(text: &str) -> Contents {
  Contents::Text {
    text: text.to_owned(),
    missing: 0,
  }
}

fn opens_the_cut_line(screen: &mut Screen, id: &str) {
  screen.until("the change has the focus", |screen| {
    screen.key("Tab");
    screen.focus().as_deref() == Some("proposed-change")
  });
  screen.key("Home");
  screen.until(&format!("`{id}` is reached"), |screen| {
    screen.key("PageDown");
    screen.is_there(id)
  });
  screen.settle();
  screen.click(id);
  screen.settle();
}

fn does_something(stage: &Stage) {
  stage.chat(CSV, |chat| {
    let step = format!("s{}", chat.last());
    chat.uses(&step, "list_files", json!({"path": "."}), "Cargo.toml\n");
  });
}

fn is_file(ask: &Ask) -> bool {
  matches!(ask, Ask::File { .. })
}

#[test]
fn panes_have_tabs_a_size_and_a_cross() {
  let stage = Stage::drawn();
  let mut screen = page_of(&stage, &[changes(None)]);
  assert_eq!(
    says(&screen, "panes").split(" csv.rs").next(),
    Some("Changes 2 files +23 −1")
  );
  let side = screen.desk.side.clone();
  screen.click("enlarge-panes");
  assert!(side.large().get_untracked());
  assert_eq!(screen.label("enlarge-panes"), "Make smaller");
  screen.click("enlarge-panes");
  assert!(!side.large().get_untracked());

  screen.desk.side.open(file(CSV_RS));
  screen.settle();
  let asked = screen.desk.places.message_box().get_untracked();
  screen.click(&format!("close-file-{CSV_RS}"));
  assert!(side.is_open(&changes(None)) && !screen.is_there("file-text"));
  assert_eq!(screen.desk.places.message_box().get_untracked(), asked);

  screen.click("close-panes");
  assert!(!is_open(&screen) && !screen.is_there("tab-changes"));
  assert_eq!(screen.desk.places.message_box().get_untracked(), asked + 1);
  side.bring_back();
  screen.settle();
  assert!(side.is_open(&changes(None)));
  screen.click("close-changes");
  assert!(!is_open(&screen) && side.opened().get_untracked().tabs.is_empty());
  assert_eq!(screen.desk.places.message_box().get_untracked(), asked + 2);
}

#[test]
fn panes_open_from_the_plus_what_there_is() {
  let stage = stage_with(csv_server_runs());
  let mut screen = page_of(&stage, &[changes(None)]);
  screen.click("add-to-panes");
  screen.settle();
  let menu = says(&screen, "choices-of-panes");
  assert_eq!(menu, "Changes +23 −1 Browser Helpers 1 Background tasks 1 running");
  assert!(says(&screen, "add-changes").contains("+23 −1"));
  screen.wait(TO_SEE_IT);
  screen.click("add-tasks");
  screen.settle();
  let tasks = Pane::Tasks { task: None };
  assert!(screen.desk.side.is_open(&tasks));
  screen.click("add-to-panes");
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("add-changes");
  screen.settle();
  let opened = screen.desk.side.opened().get_untracked();
  assert_eq!(
    (&*opened.tabs, opened.shown()),
    (&[changes(None), tasks][..], Some(&changes(None)))
  );
}

#[test]
fn panes_without_a_tab_show_the_list_of_the_plus() {
  let stage = stage_with(csv_server_runs());
  let mut screen = page_of(&stage, &[]);
  screen.desk.side.bring_back();
  screen.settle();
  let rows = ["choice-changes", "choice-browser", "choice-helpers", "choice-tasks"];
  assert_eq!(screen.ids("choice-"), rows);
  screen.wait(TO_SEE_IT);
  screen.click("choice-helpers");
  screen.settle();
  assert!(screen.desk.side.is_open(&Pane::Helpers { helper: None }));
  assert_eq!(screen.ids("choice-"), [""; 0]);
  drop(screen);

  let mut screen = Screen::on(&stage);
  screen.desk.new_chat();
  screen.desk.side.bring_back();
  screen.settle();
  assert_eq!(screen.ids("choice-"), ["choice-browser"], "all else is empty");
}

#[test]
fn panes_lead_the_focus_on_when_a_tab_goes() {
  let stage = Stage::drawn();
  let (csv, tasks) = (format!("tab-file-{CSV_RS}"), Pane::Tasks { task: None });
  let mut screen = page_of(&stage, &[changes(None), tasks, file(CSV_RS)]);
  tabs_to(&mut screen, &csv);
  screen.key("Delete");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("tab-tasks"));
  screen.key("Left");
  assert_eq!(screen.focus().as_deref(), Some("tab-changes"));
  screen.key("Enter");
  screen.settle();
  assert!(screen.desk.side.is_open(&changes(None)));
  tabs_to(&mut screen, "close-changes");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("tab-tasks"));
  let asked = screen.desk.places.message_box().get_untracked();
  screen.key("Delete");
  assert!(!is_open(&screen));
  assert_eq!(screen.desk.places.message_box().get_untracked(), asked + 1);
}

#[test]
fn panes_that_a_double_click_opens_unfold_nothing() {
  let mut chat = csv(Far::Passed);
  edits(&mut chat, vec![edited("src/import/mod.rs", 1, 1)]);
  let stage = stage_with(chat);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  let (x, y) = screen.bounds("changes").center();
  screen.click("changes");
  screen.wait(DOUBLE / 2);
  let lines = screen.ids("").into_iter().find(|id| id.contains("-unfold-"));
  let lines = lines.expect("the pane has lines that are folded");
  let row = screen.bounds(&lines);
  assert!((row.x..row.x + row.width).contains(&x) && (row.y..row.y + row.height).contains(&y));
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert!(screen.is_there(&lines));

  screen.wait(DOUBLE);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert!(!screen.is_there(&lines));
}

#[test]
fn panes_and_chats_do_not_open_for_a_double_click_that_closes_a_picture() {
  let mut chat = csv(Far::Passed);
  chat.said_with("It looks like this.", &[scene::picture_of(300, 200, [248, 249, 252])]);
  let stage = stage_with(chat);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let is_picture = |id: &String| id.ends_with("-picture-1");
  screen.until("the picture is there", |screen| {
    let picture = screen.ids("message-").into_iter().find(is_picture);
    picture.is_some_and(|picture| screen.said(&picture, "a11y_role").as_deref() == Some("button"))
  });
  let picture = screen.ids("message-").into_iter().find(is_picture).unwrap();
  for beneath in ["changes", "sidebar-new-chat"] {
    screen.settle();
    let (x, y) = screen.bounds(beneath).center();
    screen.click(&picture);
    screen.settle();
    assert!(screen.is_there("picture-over"), "over {beneath}");
    screen.click_at(x, y, MouseButton::Left, 1);
    assert!(!screen.is_there("picture-over"), "over {beneath}");
    screen.wait(DOUBLE / 2);
    screen.click_at(x, y, MouseButton::Left, 1);
    screen.settle();
    let place = screen.desk.places.now().get_untracked();
    assert_eq!((is_open(&screen), place), (false, Place::Chat(CSV)), "by {beneath}");
    screen.wait(DOUBLE);
  }
  screen.click("changes");
  assert!(is_open(&screen));
}

#[test]
fn panes_read_a_file_of_the_same_path_anew_in_another_project() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let new_in = |project: &str| Place::NewChat {
    project: Some(project.to_owned()),
  };
  let reads_in = |screen: &mut Screen<'_>, project: &str, says: &str| {
    puts(&stage, "README.md", text(says));
    screen.desk.places.go(new_in(project));
    if !screen.desk.side.is_open(&file("README.md")) {
      screen.desk.side.open(file("README.md"));
    }
    screen.until(says, |screen| screen.shows(says));
  };
  reads_in(&mut screen, FERRY_TIMES, "Boats");
  reads_in(&mut screen, PHOTO_SORTER, "Photos");
  reads_in(&mut screen, FERRY_TIMES, "Boats again");
}

#[test]
fn panes_leave_room_for_the_chat_in_the_window() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.desk.side.open(file(CSV_RS));
  screen.settle();
  let (chat, pane) = (screen.bounds("page"), screen.bounds("file-text"));
  assert!(chat.width > 440.0 && pane.width == 400.0, "{chat:?} {pane:?}");
  assert!(
    pane.height > 700.0 && screen.bounds("close-panes").y < 100.0,
    "{pane:?}"
  );
}

#[test]
fn panes_are_there_after_the_next_start() {
  let stage = Stage::drawn();
  let screen = page_of(&stage, &[file("src/error.rs"), changes(Some(CSV_ROWS))]);
  stage.block_on(screen.desk.known.leave());
  drop(screen);

  let mut screen = page_of(&stage, &[]);
  assert!(screen.is_there("tab-file-src/error.rs"));
  assert!(is_chosen(&mut screen, "changed-file-tests/csv_rows.rs"));
  screen.desk.new_chat();
  screen.settle();
  assert!(!is_open(&screen), "that is another one");
}

#[test]
fn panes_say_how_many_helpers_and_commands_run() {
  let stage = stage_with(csv(Far::Delegated));
  let (helpers, tasks) = (Pane::Helpers { helper: None }, Pane::Tasks { task: None });
  let screen = page_of(&stage, std::slice::from_ref(&helpers));
  assert!(says(&screen, "panes").starts_with("Helpers 1 running tests"));
  drop(screen);

  let stage = stage_with(csv_server_runs());
  let mut screen = page_of(&stage, &[helpers]);
  assert!(says(&screen, "panes").starts_with("Helpers 1 done tests"));
  screen.desk.side.open(tasks.clone());
  screen.settle();
  assert!(
    says(&screen, "panes").starts_with("Helpers Background tasks 1 running Starts the server"),
    "the tests ran in front"
  );
  stage.chat(CSV, |chat| chat.is_over(2, 0));
  screen.awaits("1 finished");
  screen.open(ROUTES);
  screen.desk.side.open(tasks);
  screen.settle();
  assert_eq!(
    says(&screen, "panes"),
    "Background tasks Nothing runs in the background"
  );
}

#[test]
fn panes_show_the_change_of_the_file_that_is_chosen() {
  let stage = stage_with(many(14));
  let mut screen = page_of(&stage, &[changes(None)]);
  assert!(is_chosen(&mut screen, "changed-file-src/file1.rs"));
  assert!(says(&screen, "chosen-change").contains("src/file1.rs"));

  screen.click("changed-file-src/file3.rs");
  screen.settle();
  assert!(is_chosen(&mut screen, "changed-file-src/file3.rs"));
  assert!(says(&screen, "chosen-change").contains("src/file3.rs"));
  assert!(screen.desk.side.shows(&changes(Some("src/file3.rs"))));

  screen.desk.side.open(changes(Some("src/file14.rs")));
  screen.settle();
  assert!(says(&screen, "chosen-change").contains("src/file14.rs"));
}

#[test]
fn panes_scroll_the_list_and_what_is_below_it_alone() {
  let mut chat = many(100);
  let lines: String = (1..=500).map(|line| format!("line {line}\n")).collect();
  chat.changes[0] = change("src/file1.rs", None, Some(&lines));
  let stage = stage_with(chat);
  let mut screen = page_of(&stage, &[changes(None)]);
  screen.click("more-changed-file");
  screen.leave();
  let (row, below) = (
    screen.bounds("changed-file-src/file1.rs"),
    screen.bounds("chosen-change"),
  );
  assert!(screen.shows("line 1 "));
  screen.scroll("changed-file-src/file3.rs", 400.0);
  screen.settle();
  assert!(screen.bounds("changed-file-src/file1.rs").y < row.y);
  assert_eq!(screen.bounds("chosen-change").y, below.y);
  assert!(screen.shows("line 1 "), "that stays where it was");

  let row = screen.bounds("changed-file-src/file1.rs");
  screen.scroll("chosen-change", 2000.0);
  screen.settle();
  assert!(!screen.shows("line 1 ") && screen.shows("line 100 "));
  assert_eq!(screen.bounds("changed-file-src/file1.rs").y, row.y);
}

#[test]
fn panes_scroll_with_the_wheel_held_down_and_open_nothing() {
  let mut chat = many(100);
  let lines: String = (1..=500).map(|line| format!("line {line}\n")).collect();
  chat.changes[0] = change("src/file1.rs", None, Some(&lines));
  let stage = stage_with(chat);
  puts(&stage, "src/long.rs", text(&lines));
  let mut screen = page_of(&stage, &[changes(None)]);
  screen.click("more-changed-file");
  screen.leave();
  let row = screen.bounds("changed-file-src/file1.rs");
  screen.drag_wheel("changed-file-src/file3.rs", (0.0, 60.0));
  let scrolled = screen.bounds("changed-file-src/file1.rs");
  assert!(scrolled.y < row.y && screen.shows("line 1 "));
  screen.press_wheel("chosen-change");
  screen.pull(0.0, 150.0);
  for _ in 0..10 {
    screen.turn();
  }
  screen.key("Esc");
  screen.release_wheel();
  screen.settle();
  assert!(!screen.shows("line 1 "));
  assert_eq!(screen.bounds("changed-file-src/file1.rs"), scrolled);
  assert!(is_chosen(&mut screen, "changed-file-src/file1.rs"));

  screen.desk.side.open(file("src/long.rs"));
  screen.awaits("line 1 ");
  screen.settle();
  screen.drag_wheel("file-text", (0.0, 150.0));
  assert!(!screen.shows("line 1 "));
}

#[test]
fn panes_say_of_each_file_who_changed_it_and_how() {
  let mut chat = csv(Far::Delegated);
  let moved = Edited {
    from: Some("src/formats/json.rs".to_owned()),
    who: who("Codex"),
    ..edited("src/import/json.rs", 0, 0)
  };
  let deleted = Edited {
    how: How::Deleted,
    who: helper("DeepSeek", "Claude Code", 1),
    ..edited("src/import/legacy.rs", 0, 61)
  };
  let gone = Edited {
    how: How::Deleted,
    who: who(""),
    lines: None,
    ..edited("src/missing.rs", 0, 0)
  };
  let other = Edited {
    how: How::Changed,
    who: who(""),
    lines: None,
    ..edited("src/external.rs", 0, 0)
  };
  edits(&mut chat, vec![moved, deleted, gone, other]);
  let stage = stage_with(chat);
  let mut screen = page_of(&stage, &[changes(None)]);
  for (path, row) in [
    ("src/missing.rs", "missing.rs · src, deleted"),
    ("src/external.rs", "external.rs · src"),
    (CSV_RS, "csv.rs · src/import, by Claude Code +1 −1"),
    (
      "src/import/json.rs",
      "json.rs · src/import, was in src/formats, by Codex",
    ),
    (
      "src/import/legacy.rs",
      "legacy.rs · src/import, deleted by DeepSeek, for Claude Code −61",
    ),
  ] {
    assert_eq!(says(&screen, &format!("changed-file-{path}")), row);
  }

  assert_eq!(
    stage
      .asked(|ask| matches!(ask, Ask::RefreshChanges(_)).then_some(()))
      .len(),
    1
  );
  screen.desk.side.open(changes(Some("src/formats/json.rs")));
  screen.settle();
  assert!(is_chosen(&mut screen, "changed-file-src/import/json.rs"));
  assert!(says(&screen, "chosen-change").contains("src/formats/json.rs"));
}

#[test]
fn panes_follow_a_change_that_an_agent_goes_on_changing() {
  let mut chat = csv(Far::Delegated);
  chat.calls("s1", "run_command", json!({"command": "cargo fmt"}));
  let stage = stage_with(chat);
  let mut screen = page_of(&stage, &[changes(Some(CSV_RS))]);
  assert!(!screen.shows("let mut line = first;"));

  let writes = |from: &str, to: &str| {
    stage.change(|world| {
      let chat = world.chat_mut(CSV).unwrap();
      let after = match &chat.changes[0].after {
        Some(Part::Whole(after)) => after.replace(from, to),
        _ => unreachable!("it is a text"),
      };
      chat.changes[0].after = whole(&after);
    });
  };
  writes("rows.push(", "all.push(");
  screen.settle();
  assert!(!screen.shows("all.push("), "nobody has said that it is another");
  stage.chat(CSV, |chat| chat.gives("s1", "Exit code 0 after 1.0 s."));
  screen.awaits("all.push(");

  writes("all.push(", "every.push(");
  stage.chat(CSV, |chat| {
    chat.as_helper(1, |chat| chat.gives("h3", "Made `tests/csv_rows.rs`. It has 22 lines."));
  });
  screen.awaits("every.push(");
  assert!(!screen.shows("all.push("));
}

#[test]
fn panes_ask_once_more_after_an_answer_that_was_on_its_way() {
  let stage = Stage::drawn();
  let mut screen = page_of(&stage, &[file("src/error.rs")]);
  let held = stage.holds_replies(is_file);
  does_something(&stage);
  screen.settle();
  puts(&stage, "src/error.rs", text("pub enum Other {}\n"));
  does_something(&stage);
  screen.settle();
  stage.forget_asked();
  held.go();
  screen.awaits("pub enum Other {}");
  assert_eq!(stage.asked(|ask| is_file(ask).then_some(())).len(), 1);
}

#[test]
fn panes_say_of_a_file_that_it_is_as_it_was_again() {
  let stage = Stage::drawn();
  let mut screen = page_of(&stage, &[changes(None)]);
  stage.chat(CSV, |chat| {
    chat.changes.remove(0);
    chat.files.remove(0);
    chat.uses("s1", "edit_file", json!({"path": CSV_RS}), "Done.");
  });
  screen.awaits("csv.rs is as it was again");
  screen.settle();
  screen.wait(TO_SEE_IT);
  assert_eq!(screen.ids("changed-file-"), ["changed-file-tests/csv_rows.rs"]);
  assert!(!is_chosen(&mut screen, "changed-file-tests/csv_rows.rs"));
  screen.click("changed-file-tests/csv_rows.rs");
  screen.settle();
  assert!(screen.shows("keeps_last_row_with_newline") && !screen.shows("as it was again"));
}

#[test]
fn panes_show_a_proposed_change_as_one() {
  let stage = stage_with(csv_edit_asked());
  let mut screen = page_of(&stage, &[proposed(&stage)]);
  assert_eq!(
    says(&screen, "proposed-file-0"),
    "csv.rs · src/import, not applied yet +1 −1"
  );
  assert!(says(&screen, "panes").starts_with("Changes 1 file +1 −1"));
  assert!(screen.shows("line.ends_with('\\n')"));
  let Pane::Proposed { question } = proposed(&stage) else {
    unreachable!("it is one")
  };
  let lines = Lines { added: 1, removed: 1 };
  assert_eq!(
    shown(&screen),
    Some(Proposal {
      question,
      lines,
      cut: false
    })
  );
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("tab-proposed"));

  let answer = Said::Decision(Decision::Allow { offer: None });
  stage.chat(CSV, |chat| chat.answered(question, answer));
  screen.settle();
  assert!(says(&screen, "proposed-file-0").contains("not applied yet"));
  stage.chat(CSV, |chat| {
    chat.edits("c3", edited(CSV_RS, 1, 1));
    chat.gives("c3", "Done.");
  });
  screen.settle();
  assert_eq!(
    says(&screen, "proposed-file-0"),
    "csv.rs · src/import, by Claude Code +1 −1"
  );
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.until("it is gone", |screen| !screen.is_there("close-proposed"));
  assert_eq!(shown(&screen), None);
}

#[test]
fn panes_have_a_tab_for_a_proposed_change_beside_the_others() {
  let mut chat = asks_to_change(vec![change("a.rs", None, Some("one\n"))], &[]);
  edits(&mut chat, vec![edited(CSV_RS, 1, 1), edited(CSV_ROWS, 2, 0)]);
  let stage = stage_with(chat);
  let mut screen = page_of(&stage, &[changes(None)]);
  assert_eq!(shown(&screen), None, "it is behind the one that was opened");
  screen.click("tab-proposed");
  screen.settle();
  screen.wait(TO_SEE_IT);
  assert!(shown(&screen).is_some() && !screen.is_there("changed-file-tests/csv_rows.rs"));
  screen.click("tab-changes");
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("changed-file-tests/csv_rows.rs");
  screen.settle();
  assert!(is_chosen(&mut screen, "changed-file-tests/csv_rows.rs"));
  assert!(shown(&screen).is_none() && screen.is_there("close-proposed"));
}

#[test]
fn panes_say_a_proposal_is_shown_only_while_it_is() {
  let stage = stage_with(csv_edit_asked());
  let mut screen = page_of(&stage, &[]);
  assert!(screen.is_there("close-proposed") && shown(&screen).is_some());
  screen.click("close-proposed");
  assert_eq!(shown(&screen), None);

  screen.desk.side.open(proposed(&stage));
  screen.settle();
  assert!(shown(&screen).is_some());
  screen.open(ROUTES);
  screen.settle();
  assert_eq!(shown(&screen), None);
}

#[test]
fn panes_tell_proposals_of_two_chats_apart_by_more_than_their_number() {
  let mut world = scene::world_with(asks_to_change(vec![change("a.rs", None, Some("one\n"))], &[]));
  let mut other = asks_to_change(vec![change("b.rs", None, Some("one\ntwo\n"))], &[]);
  other.listed.id = ROUTES;
  world.chats.retain(|chat| chat.listed.id != ROUTES);
  world.chats.push(other);
  let stage = Stage::with(world);
  let mut screen = page_of(&stage, &[proposed(&stage)]);
  let first = shown(&screen).unwrap();
  screen.open(ROUTES);
  screen.settle();
  screen.desk.side.open(proposed(&stage));
  screen.settle();
  for (chat, file, added) in [(CSV, "a.rs", 1), (ROUTES, "b.rs", 2), (CSV, "a.rs", 1)] {
    screen.open(chat);
    screen.settle();
    let now = shown(&screen).unwrap();
    assert_eq!((now.question, now.lines.added), (first.question, added));
    assert_eq!(screen.ids("proposed-file-"), ["proposed-file-0"]);
    assert!(says(&screen, "proposed-file-0").starts_with(file));
  }
}

#[test]
fn panes_are_not_heard_any_more_once_another_one_proposes() {
  let side = Side::default();
  let says = |cut| {
    Some(Proposal {
      question: 1,
      lines: Lines { added: 1, removed: 0 },
      cut,
    })
  };
  let first = side.proposes();
  first.shows(says(false));
  assert_eq!(side.shown().get_untracked(), says(false));
  let second = side.proposes();
  assert_eq!(side.shown().get_untracked(), None);
  first.shows(says(false));
  assert_eq!(side.shown().get_untracked(), None);
  second.shows(says(true));
  first.shows(None);
  first.ends();
  assert_eq!(side.shown().get_untracked(), says(true));
  second.ends();
  second.shows(says(true));
  assert_eq!(side.shown().get_untracked(), None);
}

#[test]
fn panes_forget_a_proposal_that_another_page_hides() {
  let stage = stage_with(csv_edit_asked());
  let mut screen = Screen::of(&stage, SIZE, |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    match desk.places.now().get() {
      Place::Chat(_) => ctx.mount_keyed::<Panes>("panes", PanesProps { chat }),
      _ => Text::new("Settings").into(),
    }
  });
  screen.open(CSV);
  screen.desk.side.open(proposed(&stage));
  screen.settle();
  assert!(shown(&screen).is_some());
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  assert_eq!(shown(&screen), None);
  screen.desk.places.back();
  screen.settle();
  assert!(shown(&screen).is_some());
}

#[test]
fn panes_show_first_what_has_to_be_looked_at() {
  let long = "x".repeat(10_000);
  let mut files: Vec<FileChange> = (1..=8)
    .map(|at| change(&format!("src/file{at}.rs"), Some("one\n"), Some("two\nthree\n")))
    .collect();
  files.insert(4, change("package.json", None, Some("{}\n")));
  files.insert(
    6,
    change("dist/app.js", Some("old\n"), Some(&format!("{long}\n{long}\n"))),
  );
  let special = [("package.json", Special::Runs("package.json".to_owned()))];
  let stage = stage_with(asks_to_change(files, &special));
  let mut screen = page_of(&stage, &[proposed(&stage)]);
  let rows = screen.ids("proposed-file-");
  assert_eq!(rows.len(), 10, "none of them is hidden");
  assert_eq!(
    [&rows[0], &rows[1], &rows[2]].map(|row| says(&screen, row)),
    [
      "package.json · not applied yet +1",
      "app.js · dist, not applied yet +2 −1",
      "file1.rs · src, not applied yet +2 −1"
    ]
  );
  assert!(is_chosen(&mut screen, &rows[0]));
  assert!(says(&screen, "proposed-change").contains("New file"));
  let now = shown(&screen).unwrap();
  let lines = Lines { added: 19, removed: 9 };
  assert!(now.cut && now.lines == lines, "{now:?}");

  screen.click(&rows[1]);
  screen.settle();
  opens_the_cut_line(&mut screen, "proposed-change-whole-added-1");
  assert!(shown(&screen).unwrap().cut, "there is another one");
  screen.wait(DOUBLE);
  opens_the_cut_line(&mut screen, "proposed-change-whole-added-2");
  assert!(!shown(&screen).unwrap().cut);
  assert_eq!(screen.ids("proposed-file-"), rows, "nothing moves under the pointer");
  screen.click(&rows[2]);
  screen.settle();
  assert!(!shown(&screen).unwrap().cut, "it stays open");
}

#[test]
fn panes_say_nothing_of_a_proposal_before_all_of_it_is_compared() {
  let stage = stage_with(csv(Far::Found));
  let mut screen = page_of(&stage, &[]);
  let (go, wait) = mpsc::channel::<()>();
  // There is only one thread for this in a test.
  stage.runtime().spawn_blocking(move || wait.recv());
  stage.chat(CSV, |chat| {
    let files = ["a.rs", "b.rs"].map(|path| change(path, Some("one\n"), Some("two\n")));
    proposes(chat, files.into(), &[]);
  });
  screen.awaits("2 files");
  assert_eq!(says(&screen, "panes"), "Changes 2 files");
  stage.wait(Duration::from_millis(300));
  screen.awaits("Comparing the files");
  assert_eq!(shown(&screen), None);
  drop(go);
  screen.awaits_id("proposed-file-1");
  assert_eq!(shown(&screen).unwrap().lines, Lines { added: 2, removed: 2 });
}

#[test]
fn panes_let_a_change_be_allowed_once_each_cut_line_was_opened() {
  let too_large = FileChange {
    before: Some(Part::LeftOut { bytes: 12_000_000 }),
    ..change("data/sailings.json", None, Some("[]\n"))
  };
  let long = change("dist/app.js", None, Some(&"x".repeat(10_000)));
  let stage = stage_with(asks_to_change(vec![too_large, long], &[]));
  let mut screen = page_that_asks(&stage);
  let allows = |screen: &mut Screen| {
    // The row takes no press at once: it can be meant for what was there before.
    screen.wait(Duration::from_millis(500));
    screen.click("approval-allow");
    screen.settle();
    stage.asked(|ask| matches!(ask, Ask::Answer { .. }).then_some(())).len()
  };
  assert_eq!(allows(&mut screen), 0);

  assert_eq!(
    screen.ids("proposed-file-"),
    ["proposed-file-1", "proposed-file-0"],
    "a cut line has to be opened"
  );
  opens_the_cut_line(&mut screen, "proposed-change-whole-added-1");
  screen.click("proposed-file-0");
  screen.settle();
  assert!(screen.shows("12 MB"));
  assert_eq!(shown(&screen).unwrap().lines, Lines { added: 1, removed: 0 });
  assert_eq!(allows(&mut screen), 1);
}

#[test]
fn panes_let_each_of_two_files_be_looked_at_whose_paths_read_the_same() {
  let paths = ["E:\\shared\\a\u{200b}.rs", r"E:\shared\a\u{200B}.rs"];
  let as_told = paths.map(name_written_out);
  let (same, apart) = ([paths[1], paths[1]], [&*as_told[0], &*as_told[1]]);
  for ([one, other], rows) in [
    (same, [r"a\u{200B}.rs · E:\shared", r"a\u{200B}.rs · E:\shared"]),
    (apart, [r"a\u{200B}.rs · E:\shared", r"u{200B}.rs · E:\shared\a"]),
  ] {
    let long = "x".repeat(10_000);
    let files = vec![change(one, None, Some("one\n")), change(other, None, Some(&long))];
    let stage = stage_with(asks_to_change(files, &[]));
    let mut screen = page_of(&stage, &[proposed(&stage)]);
    let ids = ["proposed-file-0", "proposed-file-1"];
    assert_eq!(
      ids.map(|id| says(&screen, id)),
      rows.map(|row| format!("{row}, not applied yet +1"))
    );
    assert!(is_chosen(&mut screen, ids[1]) && !is_chosen(&mut screen, ids[0]));
    assert!(shown(&screen).unwrap().cut);
    opens_the_cut_line(&mut screen, "proposed-change-whole-added-1");
    assert!(!shown(&screen).unwrap().cut);
    screen.wait(TO_SEE_IT);
    screen.click(ids[0]);
    screen.settle();
    assert!(is_chosen(&mut screen, ids[0]) && !is_chosen(&mut screen, ids[1]));
    assert!(says(&screen, "proposed-change").contains("one") && !screen.shows("xxx"));
  }
}

#[test]
fn panes_and_the_approval_give_a_proposed_file_its_own_name() {
  let name = name_written_out("src/csv\u{202e}sr.rs");
  let stage = stage_with(asks_to_change(vec![change(&name, Some("one\n"), Some("two\n"))], &[]));
  let mut screen = page_that_asks(&stage);
  assert_eq!(
    says(&screen, "proposed-file-0"),
    r"csv\u{202E}sr.rs · src, not applied yet +1 −1"
  );
  assert_eq!(screen.label("proposed-change"), r"src/csv\u{202E}sr.rs");
  assert_eq!(says(&screen, "approval-body"), r"Edit csv\u{202E}sr.rs +1 −1");
}

#[test]
fn panes_give_the_focus_back_when_what_they_propose_is_answered() {
  let long = change("dist/app.js", None, Some(&"x".repeat(10_000)));
  let stage = stage_with(asks_to_change(vec![long], &[]));
  let Pane::Proposed { question } = proposed(&stage) else {
    unreachable!("it is one")
  };
  let mut screen = page_that_asks(&stage);
  let asked = |screen: &Screen| screen.desk.places.message_box().get_untracked();
  let before = asked(&screen);
  opens_the_cut_line(&mut screen, "proposed-change-whole-added-1");
  assert_eq!(screen.focus().as_deref(), Some("proposed-change"));
  screen.wait(Duration::from_millis(500));
  screen.key("Ctrl+Enter");
  screen.until_gone("approval");
  screen.settle();
  assert!(screen.is_there("close-proposed"));
  assert_eq!(asked(&screen), before + 1, "nothing in the pane hears what they type");
  drop(screen);

  let long = change("dist/app.js", None, Some(&"x".repeat(10_000)));
  let stage = stage_with(asks_to_change(vec![long], &[]));
  let mut screen = page_that_asks(&stage);
  let before = asked(&screen);
  opens_the_cut_line(&mut screen, "proposed-change-whole-added-1");
  stage.chat(CSV, |chat| chat.add(What::Withdrawn { question }));
  screen.until("it is withdrawn", |screen| !screen.is_there("approval"));
  screen.settle();
  assert_eq!(asked(&screen), before, "what they type may be meant for something else");
}

#[test]
fn panes_show_a_file_with_its_numbers() {
  let stage = Stage::drawn();
  let absolute = format!(r"{FERRY_TIMES}\src\import\csv.rs");
  let mut screen = page_of(&stage, &[file(&absolute)]);
  assert_eq!(stage.asked(|ask| is_file(ask).then_some(())).len(), 1);
  let text = says(&screen, "panes");
  assert!(
    text.starts_with("csv.rs src/import 1 //! Reads timetable files in CSV form. 2 3 use std::io::BufRead;"),
    "{text}"
  );
  screen.click("file-text");
  screen.write("Nobody can write here");
  screen.settle();
  assert_eq!(says(&screen, "panes"), text);
  assert_eq!(screen.label("file-text"), CSV_RS);
}

#[test]
fn panes_say_what_a_file_is_and_how_much_of_it_is_missing() {
  let stage = Stage::drawn();
  puts(
    &stage,
    "logo.png",
    Contents::Picture(scene::picture_of(1600, 900, [90, 160, 220])),
  );
  puts(&stage, "data/ferries.sqlite", Contents::Other { bytes: 4_200_000 });
  let long = Contents::Text {
    text: "one\n".to_owned(),
    missing: 3_400_000,
  };
  puts(&stage, "log.txt", long);
  let mut screen = page_of(&stage, &[file("logo.png")]);
  screen.awaits_id("file-picture-pixels");
  screen.settle();
  let (around, picture) = (screen.bounds("panes"), screen.bounds("file-picture-pixels"));
  let ends = around.x + around.width - picture.x - picture.width;
  assert_eq!((picture.x - around.x, ends), (12.0, 12.0));
  assert_eq!(says(&screen, "panes"), "logo.png");
  screen.picture("panes-picture");

  screen.desk.side.open(file("data/ferries.sqlite"));
  screen.settle();
  assert_eq!(
    says(&screen, "panes"),
    "logo.png ferries.sqlite data ferries.sqlite can’t be shown as text or as a picture. It is 4.2 MB large."
  );
  screen.desk.side.open(file("log.txt"));
  screen.settle();
  assert_eq!(
    says(&screen, "panes"),
    "logo.png ferries.sqlite log.txt 1 one … 3.4 MB more"
  );
}

#[test]
fn panes_read_a_file_again_where_somebody_reads_it() {
  let stage = Stage::drawn();
  let lines = |end: &str| (1..=1000).map(|line| format!("line {line}\n")).collect::<String>() + end;
  puts(&stage, "long.txt", text(&lines("the end\n")));
  let mut screen = page_of(&stage, &[file("long.txt")]);
  screen.scroll("file-text", 5000.0);
  screen.settle();
  let read = screen.text("file-text");
  assert!(read.contains("line 251") && !read.contains("line 1\n"), "{read}");

  puts(&stage, "long.txt", text(&lines("another end\n")));
  does_something(&stage);
  screen.settle();
  assert_eq!(screen.text("file-text"), read);
  screen.click("file-text");
  screen.key("End");
  screen.settle();
  assert!(screen.shows("another end"));

  screen.key("Home");
  screen.settle();
  let in_front = screen.desk.places.in_front().clone();
  in_front.set(false);
  puts(&stage, "long.txt", text("Somebody else has written this\n"));
  screen.settle();
  assert!(!screen.shows("Somebody else"));
  in_front.set(true);
  screen.awaits("Somebody else has written this");
}

#[test]
fn panes_are_scrolled_as_before_after_they_were_behind_or_put_away() {
  let stage = Stage::drawn();
  let lines: String = (1..=1000).map(|line| format!("line {line}\n")).collect();
  puts(&stage, "long.txt", text(&lines));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  side.open(file("long.txt"));
  screen.awaits("line 1");
  screen.scroll("file-text", 5000.0);
  screen.settle();
  let read = screen.text("file-text");
  assert!(read.contains("line 251") && !read.contains("line 1\n"), "{read}");

  side.put_away();
  screen.settle();
  assert!(!screen.is_there("file-text"));
  side.bring_back();
  screen.settle();
  assert_eq!(screen.text("file-text"), read);

  side.open(changes(None));
  screen.settle();
  stage.forget_asked();
  puts(&stage, "long.txt", text(&format!("{lines}another end\n")));
  does_something(&stage);
  screen.settle();
  let asked = || stage.asked(|ask| is_file(ask).then_some(())).len();
  assert_eq!(asked(), 0, "nobody sees it");
  side.goes_to(file("long.txt"));
  screen.until("it is read again", |_| asked() == 1);
  screen.settle();
  assert_eq!(screen.text("file-text"), read);
  screen.click("file-text");
  screen.key("End");
  screen.settle();
  assert!(screen.shows("another end"));

  side.close(&file("long.txt"));
  screen.settle();
  side.open(file("long.txt"));
  screen.awaits("line 1");
  assert!(!screen.shows("another end"), "a closed one begins anew");
}

type Leaves = fn(&Desk);

const TO_ANOTHER_PAGE: [Leaves; 2] = [
  |desk| desk.places.go(Place::Chat(PARSER)),
  |desk| desk.places.go(Place::Settings(Page::General)),
];

#[test]
fn panes_are_scrolled_as_before_after_another_chat_or_the_settings() {
  let line = |at: usize| match at % 3 {
    0 => format!("line {at} {}\n", "that is too long for the pane ".repeat(at % 7)),
    _ => format!("line {at}\n"),
  };
  let lines = |from: usize, to: usize| (from..=to).map(line).collect::<String>();
  let changed = |at: usize| {
    if at.is_multiple_of(40) {
      format!("new {at}\n")
    } else {
      line(at)
    }
  };
  let mut chat = many(100);
  let after: String = (1..=1000).map(changed).collect();
  chat.changes[0] = change("src/file1.rs", Some(&lines(1, 1000)), Some(&after));
  let stage = stage_with(chat);
  puts(&stage, "long.txt", text(&lines(1, 1000)));
  puts(&stage, "other.txt", text(&lines(2001, 3000)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let desk = screen.desk.clone();
  let goes_to = |screen: &mut Screen<'_>, pane: Pane, id: &str| {
    desk.side.open(pane);
    screen.awaits_id(id);
    screen.settle();
  };

  goes_to(&mut screen, changes(Some("src/file1.rs")), "chosen-change");
  screen.wait(TO_SEE_IT);
  screen.click("more-changed-file");
  screen.settle();
  screen.scroll("changed-file-src/file3.rs", 600.0);
  let folded = screen.ids("chosen-change-unfold-");
  screen.wait(TO_SEE_IT);
  screen.click(&folded[1]);
  screen.settle();
  for _ in 0..8 {
    screen.scroll("chosen-change", 400.0);
    screen.settle();
  }
  let list = screen.bounds("changed-file-src/file1.rs").y;
  let change = screen.stands_in("chosen-change");
  goes_to(&mut screen, file("long.txt"), "file-text");
  for _ in 0..12 {
    screen.scroll("file-text", 500.0);
    screen.settle();
  }
  let long = screen.stands_in("file-text");
  goes_to(&mut screen, file("other.txt"), "file-text");
  screen.scroll("file-text", 2000.0);
  screen.settle();
  let other = screen.stands_in("file-text");
  assert!(!long.is_empty() && !other.is_empty() && long != other);

  for leaves in TO_ANOTHER_PAGE {
    leaves(&desk);
    screen.settle();
    assert!(!screen.is_there("file-text"));
    desk.places.go(Place::Chat(CSV));
    assert_eq!(screen.stands_at_first_in("file-text"), other);
    screen.settle();
    assert_eq!(screen.stands_in("file-text"), other);
    desk.side.goes_to(file("long.txt"));
    screen.turn();
    assert_eq!(screen.stands_at_first_in("file-text"), long);
    desk.side.goes_to(changes(Some("src/file1.rs")));
    assert_eq!(screen.stands_at_first_in("chosen-change"), change);
    assert_eq!(screen.bounds("changed-file-src/file1.rs").y, list);
    screen.settle();
    assert_eq!(screen.stands_in("chosen-change"), change);
    goes_to(&mut screen, file("other.txt"), "file-text");
  }

  desk.places.go(Place::Chat(PARSER));
  screen.settle();
  puts(&stage, "other.txt", text(&lines(2001, 2050)));
  desk.places.go(Place::Chat(CSV));
  screen.until("it is read again", |screen| {
    !screen.text("file-text").contains("line 2060")
  });
  screen.settle();
  let end = screen.stands_in("file-text");
  assert!(end.iter().any(|(_, text)| text.starts_with("line 2050")), "{end:?}");

  desk.side.close(&file("long.txt"));
  desk.places.go(Place::Chat(PARSER));
  screen.settle();
  desk.places.go(Place::Chat(CSV));
  goes_to(&mut screen, file("long.txt"), "file-text");
  screen.awaits("line 1");
  let anew = screen.stands_in("file-text");
  assert!(anew.iter().any(|(_, text)| text == "line 1"), "{anew:?}");
}

#[test]
fn panes_keep_the_chosen_file_of_a_proposal_that_is_not_in_sight() {
  let files = ["a.rs", "b.rs"].map(|path| change(path, None, Some("one\n")));
  let stage = stage_with(asks_to_change(files.into(), &[]));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let (side, proposed) = (screen.desk.side.clone(), proposed(&stage));
  screen.until("all of it is shown", |screen| shown(screen).is_some());
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("proposed-file-1");
  screen.settle();
  assert!(is_chosen(&mut screen, "proposed-file-1"));
  let desk = screen.desk.clone();
  let hides: [Leaves; 2] = [|desk| desk.side.put_away(), |desk| desk.side.open(changes(None))];
  for hides in hides.into_iter().chain(TO_ANOTHER_PAGE) {
    hides(&desk);
    screen.settle();
    assert_eq!(shown(&screen), None);
    screen.open(CSV);
    side.open(proposed.clone());
    screen.settle();
    assert!(shown(&screen).is_some() && is_chosen(&mut screen, "proposed-file-1"));
  }
}

#[test]
fn panes_keep_the_place_in_a_proposal_when_the_window_has_let_go_of_the_chat() {
  let lines: String = (1..=400).map(|at| format!("line {at}\n")).collect();
  let files = ["a.rs", "b.rs"].map(|path| change(path, None, Some(&lines)));
  let mut world = scene::world_with(asks_to_change(files.into(), &[]));
  let others = scene::with_many_others(&mut world);
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.until("all of it is shown", |screen| shown(screen).is_some());
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("proposed-file-1");
  screen.settle();
  screen.scroll("proposed-change", 2000.0);
  screen.settle();
  let before = screen.stands_in("proposed-change");
  assert!(!before.is_empty() && before.iter().all(|(_, text)| text != "line 1"));

  let goes_away_and_back = |screen: &mut Screen<'_>, meanwhile: &dyn Fn()| {
    let was = screen.desk.known.shown().get_untracked().identity;
    others.iter().for_each(|id| screen.open(*id));
    meanwhile();
    screen.open(CSV);
    let now = screen.desk.known.shown().get_untracked().identity;
    assert_ne!(now, was, "the window has let go of it");
    screen.until("all of it is shown", |screen| shown(screen).is_some());
    screen.settle();
  };
  goes_away_and_back(&mut screen, &|| {});
  assert!(is_chosen(&mut screen, "proposed-file-1"));
  assert_eq!(screen.stands_in("proposed-change"), before);

  goes_away_and_back(&mut screen, &|| {
    stage.chat(CSV, |chat| {
      let question = asked(chat);
      let entry = chat.entries.iter_mut().find(|entry| entry.number == question);
      let other = to_change(vec![change("other.rs", None, Some("another\n"))], &[]);
      if let What::Asked { question, .. } = &mut entry.expect("it is asked").what {
        *question = Question::Approval(other);
      }
    });
  });
  assert!(screen.shows("another") && !screen.is_there("proposed-file-1"));
  assert_eq!(shown(&screen).map(|shown| shown.lines.added), Some(1));
}

#[test]
fn panes_say_that_a_file_is_gone() {
  let stage = Stage::drawn();
  let mut screen = page_of(&stage, &[file("src/error.rs")]);
  let says_gone = "It may have been moved, renamed or deleted.";
  stage.change(|world| world.pages.retain(|page| page.path != "src/error.rs"));
  does_something(&stage);
  screen.awaits(says_gone);
  assert!(says(&screen, "panes").starts_with("error.rs src"));
  assert!(!screen.is_there("file-text"));

  puts(&stage, "src/error.rs", text("It is back\n"));
  does_something(&stage);
  screen.awaits("It is back");
  assert!(!screen.shows(says_gone));
}

#[test]
fn panes_say_what_the_runner_refuses() {
  let stage = Stage::drawn();
  stage.refuses(
    |ask| matches!(ask, Ask::FileChange { .. }),
    "The chat could not be read: the disk is full.",
  );
  let mut screen = page_of(&stage, &[changes(None)]);
  assert!(screen.shows("The chat could not be read: the disk is full."));
  assert!(screen.is_there("changed-file-src/import/csv.rs"));
  stage.obeys();
  screen.click("changed-file-tests/csv_rows.rs");
  screen.settle();
  assert!(screen.shows("keeps_last_row_with_newline") && !screen.shows("the disk is full"));
}

#[test]
fn panes_keep_what_they_show_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = page_of(&stage, &[file("src/error.rs")]);
  let text = says(&screen, "panes");
  let held = stage.holds(is_file);
  does_something(&stage);
  screen.settle();
  stage.reach(Reach::Waits);
  stage.crash();
  screen.settle();
  assert_eq!(says(&screen, "panes"), text, "the answer never comes");
  screen.wait(Duration::from_secs(1));
  assert_eq!(says(&screen, "panes"), text);

  screen.desk.side.open(file(CSV_RS));
  screen.settle();
  assert_eq!(
    says(&screen, "panes"),
    "error.rs csv.rs src/import The runner, which does the work, is not there."
  );
  held.go();
  puts(&stage, CSV_RS, self::text("It is new\n"));
  stage.reach(Reach::Works);
  screen.awaits("It is new");
  assert!(!screen.shows("The runner"));
}

#[test]
fn panes_hold_long_and_strange_names() {
  let deep = format!("{}ferries.csv", "timetables/checked-by-hand/".repeat(9));
  let wide = format!("src/{}.rs", "departures_and_arrivals_of_".repeat(9));
  let names = [
    &*deep,
    &*wide,
    "תחבורה/לוחות-זמנים/מעבורות.csv",
    "notes/\u{202e}fdp.timetable.exe",
  ];
  let mut chat = csv(Far::Found);
  edits(&mut chat, names.iter().map(|name| edited(name, 1, 1)).collect());
  let stage = stage_with(chat);
  let mut screen = page(&stage, NARROW);
  screen.open(CSV);
  for name in names {
    screen.desk.side.open(changes(Some(name)));
    screen.settle();
    let hides = screen.texts().contains('\u{202e}') || screen.label("chosen-change").contains('\u{202e}');
    let out = screen.sticks_out_of("panes");
    assert!(!hides && out.is_empty(), "{name}: {out:#?}");

    stage.chat(CSV, |chat| chat.changes.retain(|change| change.path != name));
    does_something(&stage);
    screen.awaits("is as it was again");
    let out = screen.sticks_out_of("panes");
    assert!(out.is_empty(), "{name}: {out:#?}");

    puts(&stage, name, Contents::Other { bytes: 12 });
    screen.desk.side.open(file(name));
    screen.settle();
    let hides = screen.texts().contains('\u{202e}');
    let out = screen.sticks_out_of("panes");
    assert!(!hides && out.is_empty(), "{name}: {out:#?}");
  }

  stage.chat(CSV, |chat| {
    let files = names.map(|name| change(&name_written_out(name), None, Some("one\n")));
    proposes(chat, files.into(), &[]);
  });
  screen.desk.side.open(proposed(&stage));
  screen.settle();
  screen.wait(TO_SEE_IT);
  for (at, name) in names.iter().enumerate() {
    screen.click(&format!("proposed-file-{at}"));
    screen.settle();
    assert_eq!(screen.label("proposed-change"), name_written_out(name));
    let hides = screen.texts().contains('\u{202e}');
    let out = screen.sticks_out_of("panes");
    assert!(!hides && out.is_empty(), "{name}: {out:#?}");
  }
}

#[test]
fn panes_give_the_focus_to_the_tab_of_what_takes_the_place_of_another_one() {
  let stage = stage_with(many(8));
  let mut screen = page_of(&stage, &[changes(None)]);
  tabs_to(&mut screen, "changed-file-src/file1.rs");
  screen.desk.side.open(changes(Some("src/file2.rs")));
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("changed-file-src/file1.rs"),
    "it is still the same"
  );
  screen.desk.side.open(file(CSV_RS));
  screen.settle();
  assert_eq!(screen.focus(), Some(format!("tab-file-{CSV_RS}")));
  tabs_to(&mut screen, "enlarge-panes");
  screen.desk.side.open(changes(None));
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("enlarge-panes"),
    "that is there for all"
  );
}

#[test]
fn panes_can_be_used_with_the_keyboard_alone() {
  let stage = stage_with(many(8));
  let mut screen = page_of(&stage, &[changes(None)]);
  let mut stops = Vec::new();
  for _ in 0..13 {
    screen.key("Tab");
    stops.extend(screen.focus());
  }
  let mut all = vec![
    "tab-changes".to_owned(),
    "close-changes".into(),
    "add-to-panes".into(),
    "enlarge-panes".into(),
    "close-panes".into(),
  ];
  all.extend((1..=6).map(|at| format!("changed-file-src/file{at}.rs")));
  all.extend(["more-changed-file".to_owned(), "chosen-change".to_owned()]);
  assert_eq!(stops, all);
  screen.key("Shift+Tab");
  screen.key("Shift+Tab");
  screen.wait(TO_SEE_IT);
  screen.key("Enter");
  screen.settle();
  assert!(is_chosen(&mut screen, "changed-file-src/file6.rs"));
  assert_eq!(screen.focus().as_deref(), Some("changed-file-src/file6.rs"));
}

#[test]
fn panes_render_only_what_changed() {
  let mut chat = many(8);
  chat.changes[1].after = whole("two\n");
  let stage = stage_with(chat);
  let mut screen = page_of(&stage, &[changes(None)]);
  let rendered = screen.renders(|screen| {
    stage.chat(CSV, |chat| chat.text("I’ll look at the other importers now."));
    does_something(&stage);
    screen.settle();
  });
  assert_eq!(rendered.values().sum::<usize>(), 0, "nothing has changed: {rendered:?}");

  screen.wait(TO_SEE_IT);
  let rendered = screen.renders(|screen| screen.click("changed-file-src/file2.rs"));
  assert!(!rendered.contains_key("OneTab"), "{rendered:?}");
  assert_eq!(rendered.get("Changes"), Some(&1), "{rendered:?}");

  screen.desk.side.open(file(CSV_RS));
  screen.settle();
  let rendered = screen.renders(|screen| {
    screen.desk.side.open(file("src/error.rs"));
    screen.settle();
  });
  assert!(!rendered.contains_key("Changes"), "it is behind: {rendered:?}");
}
