use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const VALUE: &str = "made-up/Value.4711";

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
