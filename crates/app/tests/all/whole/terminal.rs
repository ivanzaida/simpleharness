use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

/// What is printed stands in no line that is typed.
const WAITS: &str = r#"cmd /c "echo re^ady & pause > nul & echo go^ne""#;

#[test]
fn whole_terminal_goes_to_the_background_comes_back_and_ends() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("read what is there");
    window.awaits_the_end();
    window.desk.side.bring_back();
    window.awaits_id("choice-terminal");
    window.press("choice-terminal");
    window.awaits_in("terminal-screen", ">");
    window.write(WAITS);
    window.key("Enter");
    window.awaits_in("terminal-screen", "ready");
    window.awaits_id("terminal-to-background");

    // All other keys are for what runs in it.
    window.key("F6");
    window.press("close-terminal");
    window.reads("terminal-closing");
    window.press("terminal-close-to-background");
    window.awaits_that_it_is_gone("tab-terminal");
    window.awaits_in("place-of-panes", "You can’t type here");
    window.awaits_in("place-of-panes", "ready");

    window.reads("terminal-of-task-button");
    window.press("terminal-of-task-button");
    window.awaits_in("terminal-screen", "ready");
    window.key("Enter");
    window.awaits_in("terminal-screen", "gone");
    window.awaits_that_it_is_gone("terminal-to-background");
    window.key("F6");
    window.press("close-terminal");
    window.awaits_that_it_is_gone("tab-terminal");
  });
}
