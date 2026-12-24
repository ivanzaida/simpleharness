use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

#[test]
fn whole_shows_what_is_used_and_what_is_left() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("hello");
    window.awaits_the_end();
    window.awaits_in("usage", "71% used");
    window.press("usage");
    window.awaits_in("usage-3", "$16.80 of $20.00");
    window.picks("under-box-account", "account-claude-code");
    window.awaits_in("under-box-account", "Personal · back at");
    window.awaits_in("usage", "100% used");
    window.picks_model("DeepSeek", "deepseek-flash");
    window.awaits_in("usage", "$8.42 left");

    window.press("all-accounts");
    window.last_with_text("usage-", "100% used back at");
    window.awaits("$14.20 left");
    window.awaits("Signed out");
    let money = window.last_with_text("add-money-", "Add money");
    window.press(&money);
    window.awaits_the_page("https://openrouter.ai/settings/credits");

    window.press("settings-agents");
    window.press("agents-add");
    window.picks("account-agent", "add-another-api");
    window.types("account-name", "Gateway");
    window.types("account-address", "http://127.0.0.1:9/v1");
    window.types("account-model", "harbour-1");
    window.press("account-add");
    window.awaits_that_it_is_gone("add-account");
    window.press("settings-usage");
    window.awaits("Gateway doesn’t say what is left.");
  });
}
