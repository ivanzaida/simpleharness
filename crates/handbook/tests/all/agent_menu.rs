use crate::support::{handbook, turn_to};

#[test]
fn agent_menu_page_opens_the_accounts_within_the_menu_of_their_models() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "agent_menu");
  screen.click("not-listed");
  screen.settle();
  screen.click("not-listed-account");
  screen.settle();
  assert!(screen.is_there("not-listed-accounts") && screen.is_there("not-listed-back"));
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("not-listed-accounts") && screen.is_there("not-listed-back"));
}
