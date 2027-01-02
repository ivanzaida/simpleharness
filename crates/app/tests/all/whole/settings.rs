use std::fs;

use super::computer::Computer;
use super::hands::{Hands, with_both_hands};
use super::window::Window;

#[test]
fn whole_adds_uses_and_removes_an_account() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.press("sidebar-settings");
    window.press("settings-agents");
    window.press("agents-add");
    window.picks("account-agent", "add-to-DeepSeek");
    window.types("account-name", "Second");
    window.types("account-key", "sk-this-is-wrong");
    window.press("account-add");
    window.awaits("DeepSeek doesn’t accept this key. Is all of it there?");
    window.types("account-key", "sk-this-is-right");
    window.press("account-add");
    window.awaits_that_it_is_gone("add-account");
    let second = account(&mut window, "DeepSeek", "Second");
    window.awaits_id(&second);

    window.press("settings-back");
    window.picks_model("DeepSeek", "deepseek-flash");
    window.picks("under-box-account", &format!("account-{second}"));
    window.says("hello");
    window.awaits("The first word of your message says what I do.");
    window.awaits_the_end();
    assert_eq!(window.text("under-box-account-label"), "Second");
    assert!(computer.has_written("Second") && !computer.has_written("sk-this-is"));

    window.press("sidebar-settings");
    window.press("settings-agents");
    removes(&mut window, &second);
    window.press("settings-back");
    window.says("hello again");
    window.awaits("I know what was said here while I was away:");
  });
}

#[test]
fn whole_adds_uses_and_removes_an_api() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.press("sidebar-settings");
    window.press("settings-agents");
    window.press("agents-add");
    window.picks("account-agent", "add-another-api");
    window.types("account-name", "Gateway");
    window.types("account-address", "http://127.0.0.1:9/wrong/v1");
    window.types("account-model", "harbour-1");
    window.press("account-add");
    window.awaits("Gateway cannot be reached at http://127.0.0.1:9/wrong/v1.");
    window.types("account-address", "http://127.0.0.1:9/v1");
    window.press("account-add");
    window.awaits_that_it_is_gone("add-account");
    let main = account(&mut window, "Gateway", "Main");
    window.awaits_id(&main);

    window.press("settings-back");
    window.press("agent");
    match hands {
      Hands::Mouse => window.picks_in_it("agent-Gateway"),
      Hands::Keys => {
        window.until("the field takes what is typed", |window| {
          window.focus().as_deref() == Some("search-models")
        });
        // From the field upwards the last agent comes first.
        window.key("Up");
        window.key("Enter");
      }
    }
    window.until("the field for the model has the focus", |window| {
      window.focus().as_deref() == Some("model-name")
    });
    window.write("harbour-2");
    window.key("Enter");
    window.awaits_that_it_is_gone("agent-menu");
    assert_eq!(window.text("agent-label"), "harbour-2");
    window.says("hello");
    window.awaits("The first word of your message says what I do.");
    window.awaits_the_end();

    window.press("sidebar-settings");
    window.press("settings-agents");
    removes(&mut window, &main);
    window.awaits_that_it_is_gone("agent-Gateway");
    window.press("settings-back");
    window.says("hello again");
    window.awaits("I know what was said here while I was away:");
  });
}

fn account(window: &mut Window, agent: &str, name: &str) -> String {
  let settings = window.desk.known.settings().clone();
  let mut id = None;
  window.until("the settings have the account", |_| {
    id = settings.with_untracked(|settings| {
      let mut all = settings.accounts.iter();
      let own = all.find(|own| own.agent.name() == agent && own.name == name)?;
      Some(own.id.clone())
    });
    id.is_some()
  });
  id.expect("it has just been found")
}

fn removes(window: &mut Window, account: &str) {
  window.picks(&format!("options-{account}"), &format!("remove-{account}"));
  window.awaits_id("remove-account");
  window.press("remove");
  window.awaits_that_it_is_gone("remove-account");
  window.awaits_that_it_is_gone(account);
}

#[test]
fn whole_adds_uses_and_removes_a_server() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.press("sidebar-settings");
    window.press("settings-servers");
    window.last_with_text("server-github", "18 tools");
    removes_github(&mut window);

    window.press("add-server");
    window.types("server-name", "GitHub");
    window.chooses_in_a_group("server-runs-", "Right", "server-runs-segment-2");
    window.types("server-command", "no-such-program --at-all");
    window.press("server-save");
    window.awaits("There is no program no-such-program.");
    window.chooses_in_a_group("server-runs-", "Left", "server-runs-segment");
    window.types("server-address", "http://127.0.0.1:9/github");
    window.press("server-save");
    window.awaits("The server cannot be reached:");
    let port = fs::read_to_string(computer.data().join("practice/port")).unwrap();
    window.types("server-address", &format!("http://127.0.0.1:{port}/github"));
    window.press("server-save");
    window.awaits_that_it_is_gone("server-form");
    window.last_with_text("server-github", "18 tools");

    window.press("settings-back");
    window.says("server");
    window.allows();
    window.awaits("GitHub create_issue");
    window.allows();
    window.awaits("I have opened #42 for it.");
    window.awaits_the_end();

    window.press("sidebar-settings");
    window.press("settings-servers");
    removes_github(&mut window);
    window.press("settings-back");
    window.says("server, please");
    window.awaits("I have no tools of GitHub here:");
  });
}

#[test]
fn whole_switches_a_server_for_one_chat() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.until("GitHub is connected", |own| own.text("under-box-tools").contains("52"));
    window.says("server");
    window.awaits_id("approval");
    window.press("sidebar-new-chat");
    window.awaits("What should we work on in ferry-times?");
    window.picks("under-box-tools", "switch-server-GitHub");
    window.until("it is off here", |own| own.text("under-box-tools").contains("34"));
    window.key("Esc");
    window.says("server, please");
    window.awaits("I have no tools of GitHub here:");
    window.awaits_the_end();

    window.press("chat-1");
    window.until("it is on there", |own| own.text("under-box-tools").contains("52"));
    window.allows();
    window.awaits("GitHub create_issue");
    window.allows();
    window.awaits("I have opened #42 for it.");
    window.awaits_the_end();
    drop(window);

    let mut window = Window::open(&computer, hands);
    window.press("chat-2");
    window.until("it is still off", |own| own.text("under-box-tools").contains("34"));
    window.press("sidebar-settings");
    window.press("settings-servers");
    window.last_with_text("server-github", "18 tools");
  });
}

fn removes_github(window: &mut Window) {
  window.press("server-github");
  window.press("remove-server-github");
  window.awaits_id("remove-server");
  window.press("remove");
  window.awaits_that_it_is_gone("server-github");
}

#[test]
fn whole_signs_in_to_accounts_and_servers() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.press("sidebar-settings");
    window.press("settings-agents");
    let client = account(&mut window, "Claude Code", "Northwind client");
    window.last_with_text(&client, "Signed out");
    window.press(&format!("sign-in-{client}"));
    window.opens_the_page_that_is_shown("&refuse");
    window.last_with_text(&client, "You refused the sign-in to");
    window.press(&format!("sign-in-{client}"));
    window.opens_the_page_that_is_shown("");
    window.last_with_text(&client, "plan");

    window.press("agents-add");
    window.types("account-name", "Third");
    window.press("account-add");
    window.opens_the_page_that_is_shown("&refuse");
    window.awaits("The sign-in didn’t finish, so no account was added.");
    window.press("account-add");
    window.opens_the_page_that_is_shown("");
    window.awaits_that_it_is_gone("add-account");
    let third = account(&mut window, "Claude Code", "Third");
    window.awaits_id(&third);
    removes(&mut window, &third);

    window.press("settings-servers");
    window.press("sign-in-server-figma");
    window.opens_the_page_that_is_shown("");
    window.last_with_text("server-figma", "3 tools");
    window.press("settings-back");
    window.says("server");
    window.allows();
    window.awaits("GitHub create_issue");
    window.allows();
    window.awaits("Figma get_design_context");
    window.allows();
    window.awaits("Figma answers as well.");
    window.awaits_the_end();

    window.press("sidebar-settings");
    window.press("settings-servers");
    window.press("server-figma");
    window.press("sign-out-server-figma");
    window.last_with_text("server-figma", "Not signed in");
  });
}
