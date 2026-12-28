use std::fs;

use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const MENU: &str = "message-commands-0";
const SAID_WITH_IT: &str = "This is what I was told with it:";

/// Those of the person and of the project come a moment later. They move the line that is there already, and a press at its old
/// place would be one on a line that nobody has seen yet, which hears nothing.
fn looks_for(window: &mut Window, name: &str, found: &[&str]) {
  window.types("message-text", &format!("/{name}"));
  for (at, found) in found.iter().enumerate() {
    window.awaits_in(&format!("message-commands-{at}"), found);
  }
  window.takes_a_name(MENU);
}

#[test]
fn whole_gives_a_skill_that_is_picked_to_the_agent_and_opens_its_file() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    looks_for(&mut window, "rel", &["Publishes a new version with its notes"]);
    assert_eq!(window.value("message-text"), "/release ");
    window.write("only a patch");
    window.key("Enter");
    window.awaits(SAID_WITH_IT);
    window.awaits("The user wants this: only a patch");
    window.awaits_the_end();
    let release = window.last_with_text("message-", "only a patch");
    window.press(&format!("{release}-command"));
    window.awaits_in("place-of-panes", "Publishes a new version with its notes");
    window.press("close-file");

    // One of the person, whose file is in no project, and written by hand.
    window.says("/commit in one line");
    window.awaits("write a message for it in one line");
    window.awaits_the_end();
    let commit = window.last_with_text("message-", "in one line");
    window.press(&format!("{commit}-command"));
    window.awaits_in("place-of-panes", "Look at what has changed");
    window.press("close-file");

    window.says("/deploy:site harbour");
    window.awaits("The server is harbour.");
    window.awaits_the_end();
  });
}

#[test]
fn whole_leaves_the_words_in_the_box_when_a_skill_is_gone() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    looks_for(&mut window, "harb", &["Compares our timetable"]);
    window.write("for Sunday");
    fs::remove_dir_all(computer.project().join(".claude/skills/harbour-times")).unwrap();
    window.key("Enter");
    window.awaits("is no longer there");
    assert_eq!(window.value("message-text"), "/harbour-times for Sunday");
  });
}

#[test]
fn whole_only_reads_until_the_yes_to_a_plan() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    looks_for(&mut window, "plan", &["Shows a plan and changes nothing", "yours"]);
    window.awaits_in("under-box-mode", "Plan first, then Workspace write");
    window.write("a bridge to the island");
    window.key("Enter");
    window.reads("proposed-plan");
    assert!(
      window
        .text("under-box-mode")
        .contains("Plan first, then Workspace write"),
      "the box is empty, and it still holds"
    );
    window.press("proposed-plan-answer");
    window.awaits_the_end();
    window.last_with_text("planned-", "approved");
    assert!(!window.text("under-box-mode").contains("Plan first"));
    assert!(window.shows("Workspace write"));
  });
}

#[test]
fn whole_compacts_the_chat_for_its_agents() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("read what is there");
    window.awaits("The rest looks alike.");
    window.awaits_the_end();
    looks_for(
      &mut window,
      "comp",
      &["Compact for all agents", "Compares our timetable"],
    );
    assert_eq!(window.value("message-text"), "");
    window.awaits("Compacting");
    window.awaits("Compacted");
    window.awaits_the_end();
    window.wait(DOUBLE);

    window.says("read it again");
    window.awaits("Of what was before I have only the memory of this chat");
    window.awaits_the_end();

    window.says("/compact limit");
    window.awaits("could not compact this chat: its account is at its limit");
    window.awaits_the_end();
    let again = |own: &Window| {
      let mut all = own.ids("compact-again-");
      all.retain(|id| !id.ends_with("-label"));
      all
    };
    let first = again(&window);
    window.press(&first[0]);
    window.until("it has failed once more", |own| {
      let now = again(own);
      now.len() == 1 && now != first
    });
  });
}

#[test]
fn whole_compacts_by_itself_in_the_middle_of_a_turn_and_opens_the_memory() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("fill");
    window.awaits("Autocompacting");
    window.awaits("Autocompacted");
    window.awaits("That was all of it.");
    window.awaits_the_end();
    let line = window.ids("compacts-").remove(0);
    window.press(&line);
    window.awaits("Your words, as you wrote them");
    window.awaits("Where it stands");
  });
}

#[test]
fn whole_takes_the_words_of_a_message_into_a_new_chat() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("read what is there");
    window.awaits_the_end();
    window.types("message-text", "/new edit the import");
    window.key("Enter");
    window.awaits("What should we work on in ferry-times?");
    assert_eq!(window.value("message-text"), "edit the import");
    window.wait(DOUBLE);
    window.key("Enter");
    window.awaits("three new tests");
  });
}

#[test]
fn whole_asks_before_a_script_runs_and_again_after_its_code_changes() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let folder = computer.project().join(".simpleharness/commands");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("welcome-aboard.js");
    let code = r#"import { show, you } from "app";
export const manifest = { api: 1, description: "Allowed by simpleharness" };
export default async function () {
  const name = await you.choose("Who is on board?", ["Pat", "Kim"]);
  show("Welcome " + name);
}"#;
    fs::write(&file, code).unwrap();
    let mut window = Window::open(&computer, hands);
    looks_for(&mut window, "welcome-aboard", &["Allowed by simpleharness"]);
    window.key("Enter");
    window.reads("approval");
    assert!(!window.text("approval").contains("Allowed by simpleharness"));
    assert!(!window.is_there("question"));
    window.press("approval-allow");
    window.awaits_in("question", "/welcome-aboard");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-1");
    window.press("question-answer");
    window.awaits("Welcome Kim");
    window.awaits_the_end();
    fs::write(&file, code.replace("Welcome", "Hello")).unwrap();
    window.says("/welcome-aboard again");
    window.awaits_in("approval", "has changed");
    // The reading interval starts again when the line counts arrive.
    window.awaits_in("approval-body", "+1 −1");
    window.denies();
    window.awaits("denied");
    window.awaits_the_end();
  });
}
