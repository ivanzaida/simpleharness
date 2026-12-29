use std::fs;

use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Change;
use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

#[test]
fn whole_begins_with_a_project() {
  with_both_hands(|hands| {
    let computer = Computer::new();
    let mut window = Window::open(&computer, hands);
    assert!(window.shows("Add a project to begin") && !window.is_there("message-text"));
    window.outside.picks(computer.project());
    window.press("first-project");
    window.awaits("What should we work on in ferry-times?");

    window.says("read what is there");
    window.awaits("The rest looks alike.");
    assert!(window.shows("I look around in the project first."));
    let group = window.last_with_text("step-", "Explored 4 files");
    window.awaits_id(&format!("{group}-small-1"));
    window.press(&group);
    let step = window.last_with_text("step-", "harbour.png");
    // The name of the file is the link, not the whole line.
    window.press(&format!("{step}-0"));
    window.awaits_id("file-picture");
    window.press("close-file");
    window.awaits_that_it_is_gone("file-picture");

    window.says("edit the import");
    window.awaits("three new tests");
    let written = |file: &str| fs::read_to_string(computer.project().join(file)).unwrap();
    assert!(written("src/import/csv.rs").contains("while input.read_line(&mut line)? > 0 {"));
    assert!(written("tests/csv_rows.rs").contains("fn keeps_last_row_without_newline"));
    window.awaits_id("changes");
    window.press("title-bar-changes");
    window.awaits_in("place-of-panes", "while input.read_line(&mut line)? > 0 {");
  });
}

#[test]
fn whole_names_a_file_in_a_message() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    fs::write(computer.project().join("two words.csv"), "").unwrap();
    let mut window = Window::open(&computer, hands);
    window.types("message-text", "read @csv/im");
    window.until("nothing fits", |own| own.shows("No file or folder found"));
    window.types("message-text", "read @impo/cs");
    window.awaits_in("message-files-0", "csv.rs");
    window.takes_a_name("message-files-0");
    assert_eq!(window.value("message-text"), "read @src/import/csv.rs ");
    window.write("and @words");
    window.awaits_in("message-files-0", "two words.csv");
    window.takes_a_name("message-files-0");
    window.write("please");
    let whole = "read @src/import/csv.rs and @\"two words.csv\" please";
    assert_eq!(window.value("message-text"), whole);
    window.key("Enter");
    window.awaits("The rest looks alike.");
    window.awaits_the_end();

    let named = window.last_with_text("message-", "@src/import/csv.rs");
    let file = window
      .ids(&named)
      .into_iter()
      .find(|id| id.ends_with("-file-0"))
      .unwrap();
    window.press(&file);
    window.awaits_in("place-of-panes", "fn");
  });
}

#[test]
fn whole_changes_drop_the_file_removed_by_the_cleanup_command() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("cleanup");
    window.awaits_id("approval");
    window.awaits_in("changes", "+1");
    let file = computer.project().join("practice-cleanup.txt");
    assert!(file.exists());
    window.desk.side.details().set(false);
    window.awaits_in("changes-line", "+1");
    window.allows();
    window.awaits("The temporary file is gone.");
    window.awaits_that_it_is_gone("changes-line");
    assert!(!file.exists());
    window.desk.side.details().set(true);
    window.awaits_id("project-folder");
    assert!(!window.is_there("changes"));
    assert!(
      window
        .desk
        .known
        .shown()
        .get_untracked()
        .files
        .get_untracked()
        .is_empty()
    );
  });
}

#[test]
fn whole_asks_before_a_command_runs() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("command");
    window.denies();
    window.awaits("The user said no to this call.");
    window.last_with_text("step-", "denied");
    window.says("command, please");
    window.allows();
    window.awaits("All three tests pass.");
    let ran = window.last_with_text("step-", "3 passed");
    window.press(&ran);
    window.awaits_in(&format!("{ran}-output"), "test keeps_last_row_without_newline ... ok");

    window.picks("under-box-mode", "choose-mode-autopilot");
    window.awaits_in("under-box-mode", "Autopilot");
    window.says("failing");
    window.awaits("One test fails:");
    let failed = window.last_with_text("step-", "1 failed");
    assert!(!window.is_there(&format!("{failed}-output")));
    window.press(&failed);
    window.awaits_in(
      &format!("{failed}-output"),
      "test keeps_last_row_without_newline ... FAILED",
    );
  });
}

#[test]
#[ignore = "needs a browser"]
fn whole_says_at_which_site_the_browser_was() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.picks("under-box-mode", "choose-mode-autopilot");
    window.awaits_in("under-box-mode", "Autopilot");
    window.says("link");
    window.awaits("Both links work.");
    let mut used = Vec::new();
    for id in window.ids("step-") {
      let text = window.text(&id);
      used.extend(text.starts_with("Used the browser").then_some(text));
    }
    let sites = ["island.example", "island.example", "ferries.example"];
    assert_eq!(used.len(), sites.len(), "{used:?}");
    for (used, site) in used.iter().zip(sites) {
      assert!(used.starts_with(&format!("Used the browser {site}")), "{used:?}");
    }
  });
}

#[test]
fn whole_shows_a_plan_and_edits_after_the_yes_without_a_question() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.picks("under-box-mode", "choose-mode-read");
    window.awaits_in("under-box-mode", "Workspace read");
    window.says("propose a fix");
    window.reads("proposed-plan");
    assert_eq!(window.text("proposed-plan-answer"), "Start and allow edits");
    window.types("proposed-plan-different", "Say in the README what is new");
    window.awaits_in("proposed-plan-answer", "Send back");
    window.press("proposed-plan-answer");

    window.last_with_text("planned-", "sent back");
    window.awaits_in("proposed-plan", "Say in the README what is new");
    window.reads("proposed-plan");
    assert_eq!(window.value("proposed-plan-different"), "");
    window.press("proposed-plan-answer");
    window.awaits_in("under-box-mode", "Workspace write");
    let planned = window.last_with_text("planned-", "approved");
    window.until("nobody works any more", |window| {
      assert!(!window.is_there("approval"), "the plan has allowed the edits");
      window.is_there("message-send") && !window.is_there("message-stop")
    });
    assert!(window.shows("three new tests"));
    assert!(!window.is_there(&format!("{planned}-text")), "it is folded now");
    let code = fs::read_to_string(computer.project().join("src/import/csv.rs")).unwrap();
    assert!(code.contains("while input.read_line(&mut line)? > 0 {"));
  });
}

#[test]
fn whole_goes_on_with_another_agent() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("read what is there");
    window.awaits("The rest looks alike.");
    window.picks_model("DeepSeek", "deepseek-flash");
    window.says("edit the import");
    window.awaits("three new tests");
    window.awaits_the_end();
    let knows = window.last_with_text("reply-", "I know what was said here while I was away:");
    let knows = window.text(&knows);
    assert!(
      knows.contains("read what is there") && knows.contains("The rest looks alike."),
      "{knows}"
    );
    assert_eq!(window.text("agent-label"), "deepseek-flash");
  });
}

#[test]
fn whole_edits_a_message_which_another_agent_then_answers() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("read what is there");
    window.awaits("The rest looks alike.");
    window.awaits_the_end();
    window.says("command");
    window.denies();
    window.awaits("The user said no to this call.");
    window.awaits_the_end();
    window.types("message-text", "And the harbours");

    let pencil = window.last_under("edit");
    window.press(&pencil);
    window.awaits_in("message-editing", "Files stay as they are.");
    assert_eq!(window.value("message-text"), "command");
    window.key("Escape");
    window.awaits_that_it_is_gone("message-editing");
    assert_eq!(window.value("message-text"), "And the harbours");
    window.wait(DOUBLE);
    window.press(&pencil);
    window.awaits_id("message-editing");
    window.picks_model("DeepSeek", "deepseek-flash");
    window.types("message-text", "edit the import");
    window.wait(DOUBLE);
    window.key("Enter");
    window.awaits("three new tests");
    window.awaits_the_end();
    assert!(!window.is_there("message-editing") && !window.shows("The user said no to this call."));
    assert_eq!(window.value("message-text"), "And the harbours");
    let knows = window.last_with_text("reply-", "I know what was said here while I was away:");
    let knows = window.text(&knows);
    assert!(
      knows.contains("The rest looks alike.") && !knows.contains("command"),
      "{knows}"
    );
  });
}

#[test]
fn whole_begins_a_chat_from_another() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("read what is there");
    window.awaits("The rest looks alike.");
    window.awaits_the_end();
    window.says("edit the import");
    window.awaits("three new tests");
    window.awaits_the_end();

    let fork = window.last_under("fork");
    window.press(&fork);
    window.awaits_id("chat-2");
    let line = window.last_with_text("goes-on-", "read what is there");
    assert!(window.shows("three new tests") && window.value("message-text").is_empty());
    window.press(&format!("{line}-chat"));
    window.awaits_that_it_is_gone(&line);
    window.awaits("three new tests");
    window.press("chat-2");
    window.awaits_id(&line);
    window.wait(DOUBLE);
    window.says("hello");
    window.awaits("The first word of your message says what I do.");
    window.awaits_the_end();
    window.press("chat-1");
    window.awaits("three new tests");
    assert!(!window.shows("The first word of your message"));

    let fork = window.last_under("edit").replace("edit", "fork");
    window.press(&fork);
    window.awaits_id("chat-3");
    let line = window.last_with_text("goes-on-", "read what is there");
    assert!(window.shows("The rest looks alike.") && !window.shows("three new tests"));
    assert_eq!(window.value("message-text"), "edit the import");
    window.wait(DOUBLE);
    window.key("Enter");
    window.awaits("practice.md");
    window.awaits_the_end();

    window.press("chat-1");
    window.awaits("three new tests");
    window.picks("title-bar-name", "chat-delete");
    window.awaits_id("delete-chat");
    window.press("delete");
    window.awaits_that_it_is_gone("chat-1");
    window.press("chat-3");
    window.awaits_id(&line);
    assert!(!window.is_there(&format!("{line}-chat")), "it leads nowhere any more");
  });
}

#[test]
fn whole_asks_questions() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("question");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-1");
    window.press("question-answer");
    window.last_with_text("reply-", "Chosen: \"Skip it and write it down\"");

    window.says("questions");
    window.awaits("1 of 3");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-2");
    window.press("question-answer");
    window.awaits("Which files should the tests cover?");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-1");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-2");
    window.press("question-answer");
    window.awaits("What should the log be called?");
    window.types("question-words", "import.log");
    window.press("question-answer");
    let told = window.last_with_text("reply-", "import.log");
    let told = window.text(&told);
    for chosen in ["Chosen: \"Skip it\"", "Only a header", "With blank lines"] {
      assert!(told.contains(chosen), "“{chosen}” in {told}");
    }
  });
}

fn review_byline(window: &mut Window, expected: &str) {
  window.awaits_the_end();
  assert!(window.shows("This is what the review says"));
  window.reads("helper-1");
  window.press("helpers");
  window.awaits_id("lines-of-1");
  // The transcript opens at the end and only renders the rows in view.
  window.scroll("lines-of-1", -9000.0);
  window.awaits_in("lines-of-1", expected);
}

#[test]
fn whole_practice_review_shows_the_requested_helper_account() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("work-review");
    review_byline(&mut window, "Work · Sonnet 5.6");
  });
}

#[test]
fn whole_practice_review_has_the_requested_helper_model() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    fs::write(computer.data().join("practice/codex"), "").unwrap();
    let mut window = Window::open(&computer, hands);
    let settings = Change::AccountModel {
      account: "codex".into(),
      model: Some("gpt-6.2-astra".into()),
      effort: Some("medium".into()),
    };
    window
      .backstage
      .block_on(window.desk.known.ask(Ask::Change(settings)))
      .unwrap();
    window.says("astra");
    review_byline(&mut window, "GPT-6.3-Astra");
    let helpers = window.desk.known.shown().get_untracked().helpers.get_untracked();
    assert_eq!(helpers[0].by.model.as_deref(), Some("gpt-6.3-astra"));
    assert_eq!(helpers[0].by.effort.as_deref(), Some("high"));
  });
}

#[test]
fn whole_has_helpers_and_commands_in_the_background() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("delegate");
    window.awaits_id("approval");
    assert!(window.shows("tests · DeepSeek"));
    window.allows();
    window.awaits("DeepSeek is done with it: the tests pass.");
    window.reads("helper-1");
    window.press("helper-1");
    window.awaits_in("place-of-panes", "All three tests pass.");
    window.press("close-helpers");

    window.says("background");
    window.allows();
    window.awaits("goes on when I am done.");
    let task = window.last_with_text("task-", "http://localhost:8080");
    window.reads(&task);
    window.press(&task);
    window.awaits_in("place-of-panes", "GET  /routes  200");
    window.reads(&format!("stop-pane-{task}"));
    window.press(&format!("stop-pane-{task}"));
    window.awaits_in(&format!("pane-{task}"), "Stopped");
  });
}

#[test]
fn whole_names_puts_away_and_deletes_a_chat() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("hello");
    window.awaits("The first word of your message says what I do.");
    window.awaits_the_end();
    window.picks("title-bar-name", "chat-rename");
    window.awaits_id("chat-name");
    window.write("Harbour in winter");
    window.key("Enter");
    window.awaits_in("chat-1", "Harbour in winter");

    window.picks("title-bar-name", "chat-archive");
    window.awaits_that_it_is_gone("chat-1");
    // The menu stays until the answer is there, and until then the next press on its button closes it.
    window.awaits_that_it_is_gone("chat-archive");
    window.press("sidebar-search");
    window.awaits_id("search-chats-field");
    window.write("harbour");
    window.last_with_text("search-chats-", "Harbour in winter");
    window.key("Enter");
    window.picks("title-bar-name", "chat-bring-back");
    window.awaits_id("chat-1");
    window.awaits_that_it_is_gone("chat-bring-back");

    window.picks("title-bar-name", "chat-delete");
    window.awaits_id("delete-chat");
    window.press("delete");
    window.awaits_that_it_is_gone("chat-1");
    window.awaits("What should we work on in ferry-times?");
  });
}
