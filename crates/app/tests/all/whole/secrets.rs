use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const VALUE: &str = "made-up/Value.4711";

#[test]
fn whole_hides_a_secret_that_an_agent_repeats_in_a_command_and_its_words() {
  const REPEATED: &str = "Counts the departures";
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("/publish 1.4.0");
    window.reads("approval");
    window.press("approval-allow");
    window.awaits_id("secret-form");
    window.types("secret-value", REPEATED);
    window.press("secret-save");
    window.awaits_that_it_is_gone("secret-form");
    window.awaits("The key is [hidden]");
    window.awaits_the_end();
    window.says("long");
    window.allows();
    window.awaits("without the day of the storm.");
    window.awaits_the_end();
    let is_hidden = |window: &mut Window| {
      let step = window.last_with_text("step-", "[hidden] of a week");
      window.press(&step);
      let command = format!("{step}-command");
      window.awaits_in(&command, "# [hidden] of a winter week");
      window.press(&format!("{command}-copy"));
      let copied = window.copied().unwrap();
      assert!(copied.starts_with("# [hidden] of a winter week"), "{copied}");
      assert!(!window.text("lines").contains(REPEATED));
    };
    is_hidden(&mut window);
    assert!(!computer.has_written(REPEATED));
    window.closes_without_a_question();
    computer.comes_to_rest();

    let mut window = Window::open(&computer, hands);
    window.awaits("without the day of the storm.");
    is_hidden(&mut window);
    assert_eq!(computer.runners_so_far(), 2);
  });
}

#[test]
fn whole_gives_a_secret_to_commands_and_writes_it_nowhere() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("/publish 1.4.0");
    window.reads("approval");
    window.awaits_in("approval", "FERRY_API_KEY");
    window.press("approval-allow");
    // The command waits for it, and asks for it by itself.
    window.awaits_in("secret-form", "/publish needs this secret");
    window.types("secret-value", VALUE);
    window.press("secret-save");
    window.awaits_that_it_is_gone("secret-form");
    window.awaits("The key is [hidden]");
    window.awaits_the_end();

    window.says("secret");
    window.reads("approval");
    window.awaits_in("approval", "with the secret FERRY_API_KEY");
    window.press("approval-allow");
    window.awaits("I read only: The key is [hidden]");
    window.awaits_the_end();
    assert!(computer.has_written("FERRY_API_KEY") && !computer.has_written(VALUE));

    window.press("sidebar-settings");
    let project = window.last_with_text("settings-", "ferry-times");
    window.press(&project);
    let row = window.last_with_text("secret-", "FERRY_API_KEY");
    window.awaits_in(&row, "used just now");
    window.press("remove-from-list");
    window.awaits_in("remove-project", "Its secret goes too");
    window.press("remove");
    window.awaits_that_it_is_gone("remove-project");
    assert!(!computer.has_written(VALUE));
  });
}
