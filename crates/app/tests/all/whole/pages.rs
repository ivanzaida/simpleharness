use simpleharness_ui::browser::Question;
use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;
use crate::browser::real::{Folder, has_ended, one_at_a_time};

const ASKS: &str = "Please write your name there and press Book. Then I look at it.";
const HAS_ONE: &str = "You have a ticket. The page stays open for you.";
const CLOSED: &str = "The user has closed this page. Go on without it";

#[test]
fn whole_agent_works_in_a_page_that_the_person_takes_over_answers_in_and_closes() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let (mut window, web) = Window::with_pages(&computer, hands);
    web.new_pages_pause(true);
    window.says("pane");
    window.awaits_in("browser-agent", "is using this page");
    let page = web.last();
    window.press("browser-take-over");
    window.awaits_in("browser-agent", "is out of this page");
    page.pauses(false);
    window.until("the step says that it waits for the page", |own| {
      own.shows("Waiting") && own.shows("for the page")
    });
    assert_eq!(page.take_done(), []);
    window.wait(DOUBLE);
    window.press("browser-take-over");
    window.awaits_in("browser-asks", ASKS);
    assert_eq!(page.take_done().len(), 1, "it has pressed once");
    window.awaits("waits for you in the browser");

    page.says("Booked: A1 for Kim");
    window.press("browser-done");
    window.awaits(HAS_ONE);
    window.awaits_the_end();
    assert!(!window.is_there("browser-agent") && window.is_there("browser-page"));

    web.new_pages_pause(false);
    window.wait(DOUBLE);
    window.says("pane");
    window.awaits_in("browser-asks", ASKS);
    let tabs = window.ids("tab-page-");
    let its_own = tabs.last().expect("its page has a tab");
    window.press(&its_own.replacen("tab-", "close-", 1));
    window.awaits_in("browser-in-use", "is using this page.");
    window.press("browser-close-anyway");
    window.awaits_the_end();
    let closed = window.last_with_text("step-", "Used the browser");
    window.press(&closed);
    window.awaits(CLOSED);
    assert!(!window.is_there(its_own));
    assert_eq!(web.pages().len(), 1, "the one that nobody uses stays");
  });
}

#[test]
fn whole_agent_that_a_page_keeps_waiting_says_so_in_the_chat() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let (mut window, web) = Window::with_pages(&computer, hands);
    web.new_pages_pause(true);
    window.says("pane");
    window.awaits_in("browser-agent", "is using this page");
    let page = web.last();
    page.has_asked(Question::Says {
      text: "Session expired".into(),
    });
    page.pauses(false);
    window.awaits("waits for you in the browser");
    window.awaits("The page has a question for you.");
    window.awaits_in("browser-agent", "waits until you have answered the page");
    assert_eq!(page.take_done(), []);
    window.press("browser-asks-main");
    window.awaits_in("browser-asks", ASKS);
    assert!(!window.shows("The page has a question for you."));
    assert_eq!(page.take_done().len(), 1);
    window.press("browser-done");
    window.awaits_the_end();
  });
}

#[test]
fn whole_agent_shows_a_page_of_a_real_browser() {
  let _one = one_at_a_time();
  let (computer, folder) = (Computer::with_the_project(), Folder::new());
  let mut window = Window::browsing(&computer, &folder.path().join("web"));
  window.says("pane");
  window.awaits_in("browser-asks", ASKS);
  assert!(window.is_there("browser-page"));
  window.press("browser-done");
  // The agent has pressed itself before, for nobody yet.
  window.awaits(HAS_ONE);
  window.awaits_the_end();
  window.ends_with_its_browser();
  has_ended(folder.path());
}
