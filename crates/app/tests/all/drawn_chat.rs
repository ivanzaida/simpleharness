mod chats;
mod sight;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use simpleharness::closing;
use simpleharness::place::Dialog;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Now};
use simpleharness_link::messages::Ask;
use simpleharness_link::project::{Folder, FolderKind, Surroundings};
use simpleharness_link::settings::Theme;
use simpleharness_ui::theme::Shade;

use self::sight::Area;
use crate::agent_menu::{GATEWAY, OPUS, gateway, limit, used_last, with};
use crate::agents::only_claude_is_signed_in;
use crate::going_back::both_files;
use crate::message_box::{GONE, LOST, both, has};
use crate::naming::finds_what_is_drawn;
use crate::sidebar::{BY_DATE, FARES, with_an_archive};
use crate::support::conversation::Conversation;
use crate::support::scene::{
  self, CLAUDE, CODEX, CSV, DUPLICATES, FERRY_TIMES, Far, LINKS, NORTHWIND, NOTES_SITE, PARSER, PERSONAL, PHOTO_SORTER,
  ROUTES, SEARCH, TEAM, csv, stands, world, world_with,
};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, Stage};
use crate::support::usage;
use crate::support::world::World;

const FRAMES_OF_CHAT: [&str; 76] = [
  "approval-needed",
  "agent-menu",
  "agent-working",
  "tests-passed",
  "approval-long-command",
  "model-search",
  "agent-models",
  "command-running",
  "tool-call",
  "new-chat",
  "mode-menu",
  "approval-other-folder",
  "autopilot",
  "approval-server-tool",
  "approval-edit",
  "tests-failed",
  "approval-web-page",
  "approval-web-search",
  "question",
  "question-several",
  "question-answered",
  "plan-working",
  "plan-done",
  "plan-to-approve",
  "plan-start-choices",
  "plan-started",
  "model-not-answering",
  "turn-failed",
  "turn-at-the-limit",
  "runner-starting-again",
  "turn-interrupted",
  "runner-not-started",
  "closing-while-working",
  "project-whole-user-folder",
  "question-long",
  "project-whole-drive",
  "runner-not-started-in-a-chat",
  "search-chats",
  "search-nothing-found",
  "chat-menu",
  "chat-renaming",
  "delete-chat",
  "sidebar-filter",
  "archived-chats",
  "project-menu",
  "remove-project",
  "account-menu",
  "choosing-a-project",
  "agent-menu-account",
  "agent-menu-effort",
  "agent-menu-typed-model",
  "agent-menu-signed-out",
  "agent-menu-at-the-limit",
  "pictures-attached",
  "picture-refused",
  "pictures-in-a-chat",
  "picture-open",
  "first-start",
  "refused-in-a-chat",
  "asking-for-instructions",
  "scrolled-up",
  "delete-chat-working",
  "search-chats-opened",
  "archived-chats-none",
  "agent-menu-model-at-the-limit",
  "agent-menu-key-refused",
  "pictures-being-prepared",
  "chat-renaming-refused",
  "remove-project-working",
  "code-in-a-reply",
  "chat-in-the-light-theme",
  "naming-a-file",
  "file-named",
  "going-back",
  "slash-menu",
  "slash-skill-chosen",
];

const REVIEW: &str = "Run the tests and review the change.";
const DENIED: &str =
  r"C:\Users\Kim\AppData\Local\Programs\simpleharness\simpleharness-runner.exe: Access is denied. (os error 5)";
const MISSING: &str = r"C:\Users\Kim\AppData\Local\Programs\simpleharness\simpleharness-runner.exe: The system cannot find the file specified. (os error 2)";

#[test]
fn drawn_each_frame_of_the_page_has_a_picture_of_ours() {
  let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/all/drawn_chat.rs");
  let tests = fs::read_to_string(tests).unwrap();
  let takes = |name: &str| tests.contains(&format!("looks(&mut screen, \"{name}\")"));
  let missing: Vec<_> = FRAMES_OF_CHAT.into_iter().filter(|name| !takes(name)).collect();
  assert!(missing.is_empty(), "nothing shows {missing:?}");
}

const SHADES_IN_FRAMES: [(&str, Area, Shade); 17] = [
  ("agent-working", Area::at(628.0, 68.0, 480.0, 58.0), Shade::Raised),
  ("tests-passed", Area::at(839.0, 385.0, 269.0, 37.0), Shade::Raised),
  (
    "approval-long-command",
    Area::at(862.0, 544.0, 260.0, 96.0),
    Shade::Raised,
  ),
  ("mode-menu", Area::at(545.0, 658.0, 372.0, 198.0), Shade::Raised),
  ("naming-a-file", Area::at(368.0, 581.0, 400.0, 186.0), Shade::Raised),
  ("slash-menu", Area::at(368.0, 289.0, 560.0, 478.0), Shade::Raised),
  ("mode-menu", Area::at(557.0, 865.0, 14.0, 14.0), Shade::Soft),
  ("account-menu", Area::at(477.0, 865.0, 14.0, 14.0), Shade::Soft),
  ("agent-menu", Area::at(794.0, 514.0, 16.0, 16.0), Shade::Soft),
  ("agent-menu-effort", Area::at(922.0, 610.0, 160.0, 156.0), Shade::Raised),
  ("remove-project", Area::at(528.0, 324.0, 480.0, 252.0), Shade::Panel),
  ("remove-project", Area::at(552.0, 392.0, 432.0, 36.0), Shade::Raised),
  (
    "remove-project-working",
    Area::at(552.0, 367.0, 432.0, 66.0),
    Shade::Raised,
  ),
  ("runner-not-started", Area::at(558.0, 406.0, 680.0, 84.0), Shade::Raised),
  ("going-back", Area::at(528.0, 262.0, 480.0, 376.0), Shade::Panel),
  ("going-back", Area::at(552.0, 330.0, 432.0, 36.0), Shade::Raised),
  ("going-back", Area::at(552.0, 438.0, 432.0, 92.0), Shade::Raised),
];

#[track_caller]
fn looks(screen: &mut Screen<'_>, name: &str) {
  screen.settle();
  screen.picture(name);
  for (_, area, shade) in SHADES_IN_FRAMES.iter().filter(|(frame, ..)| *frame == name) {
    let colours = sight::colours(screen, *area);
    assert!(
      colours.contains(&shade.value(Theme::Dark)),
      "{name}: {shade:?} is not at {area:?}, but {colours:?}"
    );
  }
  is_whole(screen, name, SIZE);
  for size in [(900, 600), (2560, 1440)] {
    screen.resize(size.0, size.1);
    screen.settle();
    let name = format!("{name}-{}", size.0);
    screen.picture(&name);
    is_whole(screen, &name, size);
  }
  screen.resize(SIZE.0, SIZE.1);
  screen.settle();
}

#[track_caller]
fn is_whole(screen: &Screen<'_>, name: &str, size: (u32, u32)) {
  let spoilt = sight::spoilt(screen, size);
  assert!(spoilt.is_empty(), "{name}: {spoilt:#?}");
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(world_with(chat))
}

fn opened(stage: &Stage, chat: ChatId) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(chat);
  screen.settle();
  screen
}

fn click(screen: &mut Screen<'_>, id: &str) {
  screen.click(id);
  screen.settle();
}

fn line_that_says(screen: &Screen<'_>, begin: &str, says: &str) -> String {
  let is_numbered = |id: &str| id[begin.len()..].parse::<u64>().is_ok();
  let ids = screen.ids(begin);
  let found = ids
    .into_iter()
    .find(|id| is_numbered(id) && screen.text(id).contains(says));
  found.unwrap_or_else(|| panic!("no `{begin}` says “{says}”:\n{}", screen.outline()))
}

fn open_line(screen: &mut Screen<'_>, begin: &str, says: &str) {
  let line = line_that_says(screen, begin, says);
  click(screen, &line);
  screen.leave();
}

#[test]
fn drawn_a_turn_from_its_begin_to_its_end() {
  let stage = stage_with(csv(Far::Delegated));
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "agent-working");

  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "tests-passed");

  let stage = stage_with(chats::tests_run());
  let mut screen = opened(&stage, CSV);
  screen.wait(Duration::from_millis(500));
  screen.awaits("Running cargo test");
  click(&mut screen, "at-work");
  screen.leave();
  looks(&mut screen, "command-running");
  stage.chat(CSV, |chat| chat.listed.mode = Mode::Autopilot);
  looks(&mut screen, "autopilot");

  let stage = stage_with(chats::opened_an_issue());
  let mut screen = opened(&stage, CSV);
  open_line(&mut screen, "step-", "create_issue");
  looks(&mut screen, "tool-call");

  let stage = stage_with(chats::tests_failed());
  let mut screen = opened(&stage, CSV);
  open_line(&mut screen, "step-", "cargo fmt");
  looks(&mut screen, "tests-failed");

  let stage = stage_with(chats::code_in_a_reply());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "code-in-a-reply");
}

#[test]
fn drawn_what_an_agent_asks_before_it_does_something() {
  let menu = |screen: &mut Screen<'_>| {
    screen.awaits_id("approval");
    screen.wait(Duration::from_millis(500));
    click(screen, "approval-offers");
    screen.leave();
  };

  let stage = stage_with(chats::asked_to_run());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "approval-needed");
  stage.change(|world| world.settings.general.theme = Theme::Light);
  looks(&mut screen, "chat-in-the-light-theme");

  let stage = stage_with(chats::asks_for_a_long_command());
  let mut screen = opened(&stage, CSV);
  menu(&mut screen);
  looks(&mut screen, "approval-long-command");

  let stage = stage_with(chats::asks_for_another_folder());
  let mut screen = opened(&stage, CSV);
  menu(&mut screen);
  looks(&mut screen, "approval-other-folder");

  let stage = stage_with(chats::asks_for_a_server());
  let mut screen = opened(&stage, CSV);
  menu(&mut screen);
  looks(&mut screen, "approval-server-tool");

  let stage = stage_with(chats::asks_for_a_page());
  let mut screen = opened(&stage, CSV);
  menu(&mut screen);
  looks(&mut screen, "approval-web-page");

  let stage = stage_with(chats::asks_for_a_search());
  let mut screen = opened(&stage, CSV);
  menu(&mut screen);
  looks(&mut screen, "approval-web-search");

  let chat = chats::at_once(scene::csv_edit_asked());
  let question = scene::asked(&chat);
  let stage = stage_with(chat);
  let mut screen = opened(&stage, CSV);
  screen.until("the pane says that the change is seen", |screen| {
    let shown = screen.desk.side.shown().get_untracked();
    shown.is_some_and(|shown| shown.question == question && !shown.cut)
  });
  screen.settle();
  assert_eq!(screen.text("approval-body"), "Edit csv.rs +1 −1");
  looks(&mut screen, "approval-edit");
}

#[test]
fn drawn_questions_and_plans() {
  let stage = stage_with(chats::asks_where());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "question");

  let stage = stage_with(chats::asks_three_things());
  let mut screen = opened(&stage, CSV);
  click(&mut screen, "question-choice-0");
  click(&mut screen, "question-answer");
  click(&mut screen, "question-choice-0");
  click(&mut screen, "question-choice-1");
  screen.click("question-words");
  screen.write("And a line with only commas");
  screen.leave();
  looks(&mut screen, "question-several");

  let stage = stage_with(chats::asks_long());
  let mut screen = opened(&stage, CSV);
  click(&mut screen, "question-choice-0");
  screen.leave();
  looks(&mut screen, "question-long");

  let stage = stage_with(chats::answered());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "question-answered");

  let stage = stage_with(chats::plan_at_work());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "plan-working");

  let stage = stage_with(chats::plan_done());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "plan-done");

  let stage = stage_with(chats::plan_to_approve());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "plan-to-approve");
  screen.wait(Duration::from_millis(500));
  click(&mut screen, "proposed-plan-ways");
  screen.leave();
  looks(&mut screen, "plan-start-choices");

  let stage = stage_with(chats::plan_started());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "plan-started");
  open_line(&mut screen, "planned-", "sent back");
  looks(&mut screen, "plan-started-sent-back-open");

  let stage = stage_with(chats::works_nightly());
  let mut screen = opened(&stage, CSV);
  screen.scroll("lines", -5000.0);
  screen.scroll("lines", 324.0);
  screen.leave();
  looks(&mut screen, "scrolled-up");
}

#[test]
fn drawn_turns_that_go_wrong() {
  let stage = stage_with(chats::no_answer_yet());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "model-not-answering");

  let stage = stage_with(chats::gave_up());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "turn-failed");

  let stage = stage_with(chats::at_the_limit());
  let mut screen = opened(&stage, CSV);
  looks(&mut screen, "turn-at-the-limit");
}

fn is_gone(screen: &mut Screen<'_>) {
  screen.stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.settle();
}

#[test]
fn drawn_the_runner_stops_or_does_not_start() {
  let stage = stage_with(chats::tests_run());
  stage.change(|world| world.seen.as_mut().unwrap().chats.remove(&PARSER));
  let mut screen = opened(&stage, CSV);
  stage.reach(Reach::Waits);
  is_gone(&mut screen);
  screen.wait(Duration::from_secs(1));
  looks(&mut screen, "runner-starting-again");
  stage.reach(Reach::Works);
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
  looks(&mut screen, "turn-interrupted");

  let stage = stage_with(chats::tests_run());
  let mut screen = opened(&stage, CSV);
  screen.write("Do the tests also cover an empty file?");
  stage.reach(Reach::Fails(MISSING.to_owned()));
  is_gone(&mut screen);
  screen.awaits("can’t be started");
  looks(&mut screen, "runner-not-started-in-a-chat");

  let stage = Stage::drawn();
  stage.reach(Reach::Fails(DENIED.to_owned()));
  let mut screen = Screen::on(&stage);
  screen.awaits("can’t be started");
  looks(&mut screen, "runner-not-started");
}

#[test]
fn drawn_the_window_is_closed_while_agents_work() {
  let stage = stage_with(csv(Far::Delegated));
  stage.chat(PARSER, |chat| stands(chat, Now::Waiting, None));
  stage.chat(DUPLICATES, |chat| chats::is_running(chat, 1));
  stage.chat(LINKS, |chat| chats::is_running(chat, 1));
  stage.chat(SEARCH, |chat| chats::is_running(chat, 2));
  let mut screen = opened(&stage, CSV);
  closing::ask(&screen.desk);
  looks(&mut screen, "closing-while-working");
}

fn new_chat(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.awaits_id("message-text");
  screen.settle();
  screen
}

#[test]
fn drawn_a_new_chat_and_its_project() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  looks(&mut screen, "new-chat");
  for (path, kind) in [(r"C:\Users\Kim", FolderKind::Home), (r"E:\", FolderKind::Drive)] {
    let folder = Folder {
      path: path.to_owned(),
      kind,
    };
    stage.change(|world| world.folders.insert(path.to_owned(), Ok(folder)));
  }
  stage.picks(r"C:\Users\Kim");
  click(&mut screen, "sidebar-add");
  screen.leave();
  looks(&mut screen, "project-whole-user-folder");
  screen.key("Escape");
  screen.settle();
  stage.picks(r"E:\");
  click(&mut screen, "sidebar-add");
  screen.leave();
  looks(&mut screen, "project-whole-drive");

  let stage = Stage::drawn();
  let photos = r"D:\Kim\photos\photo-sorter".to_owned();
  stage.change(|world| {
    for chat in &mut world.chats {
      if chat.listed.project == PHOTO_SORTER {
        chat.listed.project.clone_from(&photos);
      }
    }
    world.settings.projects[1].folder.clone_from(&photos);
  });
  let mut screen = new_chat(&stage);
  click(&mut screen, "under-box-project");
  screen.hover(&format!("choose-project-{photos}"));
  looks(&mut screen, "choosing-a-project");

  let stage = Stage::new();
  stage.change(only_claude_is_signed_in);
  let mut screen = Screen::on(&stage);
  screen.awaits_id("first-project");
  looks(&mut screen, "first-start");
}

#[test]
fn drawn_menus_over_a_chat() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  click(&mut screen, "under-box-mode");
  screen.hover("choose-mode-autopilot");
  looks(&mut screen, "mode-menu");
  screen.key("Esc");
  screen.settle();
  click(&mut screen, "title-bar-name");
  screen.hover("chat-rename");
  looks(&mut screen, "chat-menu");
  click(&mut screen, "chat-rename");
  screen.leave();
  looks(&mut screen, "chat-renaming");
  stage.refuses(|_| true, "The chat cannot be saved: database or disk is full.");
  screen.write("Blank lines in CSV files");
  screen.key("Enter");
  screen.awaits("database or disk is full");
  looks(&mut screen, "chat-renaming-refused");
}

fn before_the_review(change: impl Fn(&mut World)) -> Stage {
  let stage = stage_with(csv(Far::Fixed));
  stage.change(|world| {
    for account in [CLAUDE, PERSONAL] {
      // In the design the search for "sonnet" finds only two of an account.
      let models = world.models.get_mut(account).unwrap().as_mut().unwrap();
      models.last_mut().unwrap().name = "Haiku 5".to_owned();
      models.last_mut().unwrap().id = "claude-haiku-5".to_owned();
    }
  });
  stage.change(change);
  stage
}

fn choosing(stage: &Stage) -> Screen<'_> {
  let mut screen = opened(stage, CSV);
  let known = &screen.desk.known;
  known.remembered().used.set(used_last().as_slice().into());
  let typed = [(GATEWAY.to_owned(), vec!["qwen3-coder:480b".to_owned()])];
  known.remembered().typed.set(Arc::new(typed.into()));
  known.shown().get_untracked().draft.text.set(REVIEW.to_owned());
  screen.settle();
  click(&mut screen, "agent");
  screen
}

fn choosing_of<'s>(stage: &'s Stage, agent: &str) -> Screen<'s> {
  let mut screen = choosing(stage);
  click(&mut screen, &format!("agent-{agent}"));
  screen.leave();
  screen
}

fn choosing_with<'s>(stage: &'s Stage, agent: &str, account: &str) -> Screen<'s> {
  let mut screen = choosing_of(stage, agent);
  click(&mut screen, "account-of-agent");
  click(&mut screen, &format!("show-account-{account}"));
  screen.leave();
  screen
}

#[test]
fn drawn_who_answers_is_chosen() {
  let stage = before_the_review(|_| {});
  let mut screen = choosing(&stage);
  screen.hover(&format!("used-{CODEX}-gpt-6.3-astra"));
  looks(&mut screen, "agent-menu");
  let button = screen.bounds("agent");
  let button = sight::colours(&screen, Area::at(button.x, button.y, button.width, button.height));
  assert_eq!(button, [Shade::Raised2.value(Theme::Dark)], "its menu is open");
  screen.leave();
  screen.write("sonnet");
  looks(&mut screen, "model-search");

  let mut screen = choosing_of(&stage, "Codex");
  screen.hover("model-gpt-6.3-astra");
  looks(&mut screen, "agent-models");
  click(&mut screen, "account-of-agent");
  screen.hover(&format!("show-account-{NORTHWIND}"));
  looks(&mut screen, "agent-menu-account");

  let mut screen = choosing_of(&stage, "Codex");
  click(&mut screen, "effort");
  screen.hover("effort-high");
  looks(&mut screen, "agent-menu-effort");

  let mut screen = choosing_with(&stage, "Codex", NORTHWIND);
  looks(&mut screen, "agent-menu-signed-out");
  let mut screen = choosing_with(&stage, "Claude Code", PERSONAL);
  screen.hover("model-claude-opus-5-6");
  looks(&mut screen, "agent-menu-at-the-limit");
  let mut screen = choosing_with(&stage, "DeepSeek", TEAM);
  looks(&mut screen, "agent-menu-key-refused");

  let stage = before_the_review(gateway);
  let mut screen = choosing_of(&stage, "Northwind gateway");
  screen.write("mistral-large-3");
  looks(&mut screen, "agent-menu-typed-model");

  let monday = Some("2026-03-16 09:00");
  let stage = before_the_review(|world| world.limits = vec![limit(CLAUDE, Some("Opus"), monday)]);
  let mut screen = choosing_of(&stage, "Claude Code");
  screen.hover("model-claude-fable-5-2");
  looks(&mut screen, "agent-menu-model-at-the-limit");
}

#[test]
fn drawn_the_account_is_changed() {
  let stage = before_the_review(|_| {});
  let mut screen = opened(&stage, CSV);
  let chat = screen.desk.known.shown().get_untracked();
  chat.draft.text.set(REVIEW.to_owned());
  chat.chosen.set(Some(with(PERSONAL, OPUS, Some("high"))));
  screen.settle();
  click(&mut screen, "under-box-account");
  screen.hover(&format!("account-{CLAUDE}"));
  looks(&mut screen, "account-menu");
}

fn is_say(ask: &Ask) -> bool {
  matches!(ask, Ask::Say { .. })
}

#[test]
fn drawn_a_message_with_pictures() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  has(&screen.desk.known.shown().get_untracked(), LOST, both());
  looks(&mut screen, "pictures-attached");
  let held = stage.holds(is_say);
  screen.key("Enter");
  screen.awaits("Preparing 2 pictures");
  looks(&mut screen, "pictures-being-prepared");
  drop((held, screen));

  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let [page, mut printed] = both();
  printed.image.bytes = b"this is no picture".to_vec().into();
  has(&screen.desk.known.shown().get_untracked(), LOST, [page, printed]);
  screen.settle();
  screen.key("Enter");
  screen.awaits("Picture 2 of 2 cannot be sent");
  looks(&mut screen, "picture-refused");

  let stage = Stage::drawn();
  stage.refuses(is_say, GONE);
  let mut screen = opened(&stage, CSV);
  screen.write("Do the tests also cover an empty file?");
  screen.key("Enter");
  screen.awaits("is no longer there");
  looks(&mut screen, "refused-in-a-chat");

  let stage = stage_with(chats::shows_a_picture());
  let mut screen = opened(&stage, CSV);
  screen.until("the pictures are there", |screen| {
    screen.settle();
    screen.ids("message-").iter().any(|id| id.ends_with("picture-2"))
  });
  looks(&mut screen, "pictures-in-a-chat");
  let ids = screen.ids("message-");
  let printed = ids.iter().find(|id| id.ends_with("picture-2")).unwrap();
  click(&mut screen, printed);
  screen.awaits("2 of 2");
  screen.leave();
  looks(&mut screen, "picture-open");
}

#[test]
fn drawn_a_command_that_is_looked_for_and_one_that_was_chosen() {
  let stage = Stage::with(usage::world());
  let mut screen = opened(&stage, CSV);
  screen.click("message-text");
  screen.write("/");
  screen.awaits("Show more");
  screen.leave();
  looks(&mut screen, "slash-menu");

  let stage = stage_with(chats::released());
  let mut screen = opened(&stage, CSV);
  screen.click("message-text");
  screen.write("/plan Skip blank lines in the nightly import as well");
  screen.leave();
  looks(&mut screen, "slash-skill-chosen");
  assert!(screen.shows("Plan first, then Workspace write"));
}

#[test]
fn drawn_a_message_that_names_a_file() {
  let stage = Stage::drawn();
  finds_what_is_drawn(&stage);
  let mut screen = opened(&stage, CSV);
  screen.click("message-text");
  screen.write("Does @csv");
  screen.awaits_id("message-files");
  screen.leave();
  looks(&mut screen, "naming-a-file");

  let stage = stage_with(chats::names_a_file());
  let mut screen = opened(&stage, CSV);
  let chat = screen.desk.known.shown().get_untracked();
  has(&chat, "Skip such a line as well, and test it in @tests/csv_rows.rs", []);
  looks(&mut screen, "file-named");
}

#[test]
fn drawn_instructions_are_asked_for() {
  let mut world = world();
  let around = Surroundings {
    branch: Some("main".to_owned()),
    instructions: Vec::new(),
  };
  world.surroundings.insert(NOTES_SITE.to_owned(), around);
  *world.chat_mut(LINKS).unwrap() = chats::broken_links();
  let stage = Stage::with(world);
  let mut screen = opened(&stage, LINKS);
  click(&mut screen, "add-instructions");
  screen.leave();
  looks(&mut screen, "asking-for-instructions");
}

fn archive() -> World {
  let mut world = with_an_archive();
  *world.chat_mut(FARES).unwrap() = chats::fares();
  world
}

#[test]
fn drawn_the_search() {
  let stage = Stage::with(archive());
  let mut screen = opened(&stage, CSV);
  screen.desk.dialogs.open(Dialog::Search);
  looks(&mut screen, "search-chats-opened");
  screen.write("photo");
  looks(&mut screen, "search-chats");
  screen.key("Ctrl+A");
  screen.write("blank line");
  looks(&mut screen, "search-nothing-found");
}

#[test]
fn drawn_going_back() {
  let mut chat = csv(Far::Passed);
  chat.returning = both_files();
  let stage = stage_with(chat);
  let mut screen = opened(&stage, CSV);
  stage.wait(Duration::from_secs(12 * 60));
  click(&mut screen, "under-1-back");
  screen.leave();
  looks(&mut screen, "going-back");
}

#[test]
fn drawn_questions_about_chats_and_projects() {
  let stage = Stage::with(archive());
  let mut screen = opened(&stage, CSV);
  screen.desk.dialogs.open(Dialog::DeleteChat { chat: ROUTES });
  looks(&mut screen, "delete-chat");
  screen.desk.dialogs.close_all();
  screen.desk.dialogs.open(Dialog::DeleteChat { chat: PARSER });
  looks(&mut screen, "delete-chat-working");
  screen.desk.dialogs.close_all();
  let removes = |project: &str| Dialog::RemoveProject {
    project: project.to_owned(),
  };
  screen.desk.dialogs.open(removes(NOTES_SITE));
  looks(&mut screen, "remove-project");
  screen.desk.dialogs.close_all();
  screen.desk.dialogs.open(removes(FERRY_TIMES));
  looks(&mut screen, "remove-project-working");
}

#[test]
fn drawn_the_sidebar_with_its_menus() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  click(&mut screen, "sidebar-filter");
  screen.hover("sidebar-show-archived");
  looks(&mut screen, "sidebar-filter");
  click(&mut screen, "sidebar-show-archived");
  screen.leave();
  looks(&mut screen, "archived-chats-none");

  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  click(&mut screen, &format!("project-{PHOTO_SORTER}"));
  click(&mut screen, &format!("project-{NOTES_SITE}-more"));
  screen.hover(&format!("project-{NOTES_SITE}-remove"));
  looks(&mut screen, "project-menu");

  let stage = Stage::with(archive());
  let mut screen = opened(&stage, FARES);
  click(&mut screen, "sidebar-filter");
  click(&mut screen, "sidebar-show-archived");
  click(&mut screen, &format!("chat-{BY_DATE}-more"));
  screen.hover("chat-bring-back");
  looks(&mut screen, "archived-chats");
}
