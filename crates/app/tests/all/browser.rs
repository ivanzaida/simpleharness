pub mod agents;
mod asks;
mod keyboard;
pub mod real;
pub mod site;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::core::Effect;
use lurq_browser::{MenuItem, MenuKind};
use serde_json::json;
use simpleharness::chat::transcript::leads_there;
use simpleharness::closing;
use simpleharness::place::{Pane, Place};
use simpleharness::web::rules::{Whose, is_same_page, may_go_to, may_open, profile_of_project, reachable, typed};
use simpleharness::web::system::commands;
use simpleharness::web::{Missing, Page};
use simpleharness_link::messages::Ask;
use simpleharness_link::turn::{Ended, ToolCall};
use simpleharness_ui::keys::{BACK, FORWARD};
use simpleharness_ui::presses::TO_SEE_IT;
use simpleharness_ui::reply::Pressed;
use url::Url;

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, HEIC, PARSER, csv_server_runs};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::web::PlayedPage;
use crate::support::window::Window;
use crate::support::words;

const TIMES: &str = "http://localhost:8080/";
const OFFICE: &str = "https://harbour-office.example/berths?month=1&key=secret";
const TRIES_AGAIN: Duration = Duration::from_secs(3);

fn stage() -> Stage {
  let mut chat = csv_server_runs();
  says_an_address(&mut chat);
  Stage::with(scene::world_with(chat))
}

fn says_an_address(chat: &mut Conversation) {
  chat.said("Which rules are there for the berths?");
  chat.begins(&scene::codex());
  chat.text(&format!("The rules are on [the page of the office]({OFFICE})."));
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
}

fn screen_on(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.side.widen(520.0, true);
  screen.open(CSV);
  screen.settle();
  screen
}

fn types(screen: &mut Screen<'_>, address: &str) {
  screen.click("browser-address");
  screen.key("Ctrl+A");
  screen.write(address);
  screen.key("Enter");
  screen.settle();
}

pub fn adds_a_page(screen: &mut Screen<'_>) {
  screen.click("add-to-panes");
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("add-browser");
  screen.settle();
}

fn beside(screen: &mut Screen<'_>, address: &str) {
  screen.desk.show_beside(&parsed(address));
  screen.settle();
}

fn closes_all(screen: &mut Screen<'_>) {
  let pages = screen.desk.pages.clone();
  let chat = screen.desk.known.shown().get_untracked();
  for tab in pages.of(&chat).tabs().get_untracked().iter() {
    assert!(pages.closes_unless_it_is_used(&chat, tab.number));
  }
  screen.settle();
}

fn parsed(address: &str) -> Url {
  Url::parse(address).unwrap()
}

pub fn puts_the_pane_away(screen: &mut Screen<'_>) {
  screen.click("close-panes");
  screen.settle();
}

pub fn presses_the_cross_of_the_page(screen: &mut Screen<'_>) {
  let tabs = screen.ids("tab-page-");
  let front = tabs
    .iter()
    .find(|tab| screen.said(tab, "a11y_selected").as_deref() == Some("true"))
    .expect("a page is in front");
  screen.click(&front.replacen("tab-", "close-", 1));
  screen.settle();
}

/// At its lower left corner.
pub fn presses_beside_the_controls_of(screen: &mut Screen<'_>, id: &str) {
  let at = screen.bounds(id);
  screen.click_at(at.x + 2.0, at.y + at.height - 2.0, MouseButton::Left, 1);
  screen.settle();
}

fn symbols(screen: &Screen<'_>) -> Vec<String> {
  let first = |tab: &String| screen.text(tab).chars().next().map(String::from);
  screen.ids("tab-page-").iter().filter_map(first).collect()
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn chooses(screen: &mut Screen<'_>, id: &str) {
  screen.click("browser-more");
  screen.settle();
  screen.click(id);
  screen.settle();
}

fn is_of_the_chat(page: &PlayedPage) -> bool {
  matches!(page.whose, Whose::OfChat(_))
}

fn addresses(stage: &Stage) -> Vec<String> {
  let address = |page: &Arc<PlayedPage>| page.address().get_untracked();
  stage.web().pages().iter().map(address).collect()
}

#[test]
fn browser_opens_from_the_environment_and_asks_where_to_go() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  assert!(!screen.is_there("browser"), "it has no card without a page");
  screen.click("open-browser");
  screen.settle();
  assert!(screen.desk.side.is_open(&Pane::Browser));
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
  assert!(stage.web().pages().is_empty());
  let [new] = &screen.ids("tab-page-")[..] else {
    panic!("it has a tab")
  };
  assert_eq!(says(&screen, new), "New page");

  screen.write("localhost:3000/import");
  screen.key("Enter");
  screen.settle();
  let page = stage.web().last();
  assert!(is_of_the_chat(&page));
  assert!(screen.shows("The page http://localhost:3000/import"));
  page.is_called("Import");
  puts_the_pane_away(&mut screen);
  assert_eq!(stage.web().pages().len(), 1, "the page goes on");
  let [row] = &screen.ids("page-")[..] else {
    panic!("one page is on the card")
  };
  let row = row.clone();
  assert_eq!(says(&screen, &row), "Import localhost:3000");
  screen.click("browser");
  screen.settle();
  assert!(screen.is_there("played-page"));
  assert_eq!(screen.value("browser-address"), "localhost:3000/import");
  puts_the_pane_away(&mut screen);
  screen.click(&row);
  screen.settle();
  assert!(screen.is_there("played-page"));
}

#[test]
fn browser_takes_the_addresses_of_this_pc_and_leaves_the_others_to_the_persons_own() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  let chat = screen.desk.known.shown().get_untracked();
  let press = leads_there(screen.desk.clone(), chat, None);
  press(Pressed::Page(parsed(OFFICE)));
  screen.settle();
  assert_eq!(stage.shown(), [OFFICE]);
  assert!(stage.web().pages().is_empty() && !screen.desk.side.is_open(&Pane::Browser));

  press(Pressed::Page(parsed("http://0.0.0.0:8080")));
  screen.settle();
  assert_eq!(
    addresses(&stage),
    ["http://127.0.0.1:8080/"],
    "nobody can go to 0.0.0.0"
  );
  press(Pressed::PageBeside(parsed(OFFICE)));
  screen.settle();
  assert_eq!(addresses(&stage)[1..], [OFFICE]);
  assert_eq!(stage.web().last().whose, Whose::Yours);
  assert_eq!(stage.shown().len(), 1);
}

#[test]
fn chat_opens_addresses_in_your_message_as_in_a_reply() {
  let mut chat = csv_server_runs();
  chat.said(&format!("Compare {OFFICE} with {TIMES}."));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = screen_on(&stage);
  let link = screen
    .ids("message-")
    .into_iter()
    .find(|id| id.ends_with("-page-0"))
    .unwrap();
  screen.click(&link);
  screen.settle();
  assert_eq!(stage.shown(), [OFFICE]);
  screen.click(&format!("{link}-beside"));
  screen.settle();
  assert_eq!(addresses(&stage), [OFFICE]);
  screen.click(&link.replace("-page-0", "-page-1"));
  screen.settle();
  assert_eq!(addresses(&stage), [OFFICE, TIMES]);
}

#[test]
fn browser_opens_by_a_press_on_a_link_and_on_the_sign_behind_it() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  let reply = screen.ids("reply-").pop().unwrap();
  let line = screen.bounds(&reply);
  screen.click_at(line.x + 150.0, line.y + 10.0, MouseButton::Left, 1);
  screen.settle();
  assert_eq!(stage.shown(), [OFFICE]);
  let mut at = line.x + 200.0;
  while stage.web().pages().is_empty() {
    assert!(at < line.x + 400.0, "no sign is behind the link");
    screen.wait(Duration::from_secs(1));
    screen.click_at(at, line.y + 10.0, MouseButton::Left, 1);
    screen.settle();
    at += 6.0;
  }
  assert_eq!(addresses(&stage), [OFFICE]);
  assert!(screen.is_there("played-page"));
}

#[test]
fn browser_keeps_one_page_for_one_address() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  beside(&mut screen, OFFICE);
  beside(&mut screen, "http://localhost:8080/#today");
  assert_eq!(addresses(&stage), [TIMES, OFFICE]);
  assert!(screen.shows("The page http://localhost:8080/"));
  let times = stage.web().pages().remove(0);
  assert!(times.asked().is_empty());
  times.is_missing(Missing::NoAnswer);
  beside(&mut screen, OFFICE);
  beside(&mut screen, TIMES);
  assert_eq!(times.asked(), ["load again"]);
}

#[test]
fn browser_has_a_tab_for_each_page() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  screen.desk.side.widen(700.0, true);
  for (address, title) in [
    (TIMES, "Ferry times"),
    (OFFICE, "Harbour office"),
    ("https://docs.example/", ""),
  ] {
    beside(&mut screen, address);
    stage.web().last().is_called(title);
  }
  screen.settle();
  let tabs = screen.ids("tab-page-");
  let names: Vec<_> = tabs.iter().map(|tab| says(&screen, tab)).collect();
  assert_eq!(names, ["Ferry times", "Harbour office", "docs.example"]);
  screen.click(&tabs[0]);
  screen.settle();
  assert_eq!(screen.value("browser-address"), "localhost:8080");

  let close = |tab: &str| tab.replacen("tab-", "close-", 1);
  screen.click("message-text");
  screen.click(&close(&tabs[0]));
  screen.settle();
  assert_eq!(addresses(&stage), [OFFICE, "https://docs.example/"]);
  assert!(
    screen.shows("The page https://docs.example"),
    "the one from before is in front"
  );
  screen.wait(Duration::from_secs(1));
  screen.click(&close(&tabs[2]));
  screen.settle();
  assert_eq!(screen.ids("tab-page-"), tabs[1..2]);

  adds_a_page(&mut screen);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
  assert_eq!(screen.value("browser-address"), "");
  assert_eq!(screen.ids("tab-page-").len(), 2);
  screen.wait(Duration::from_secs(1));
  adds_a_page(&mut screen);
  screen.settle();
  assert_eq!(screen.ids("tab-page-").len(), 2, "one that goes nowhere is enough");
  types(&mut screen, "localhost:3000");
  assert_eq!(addresses(&stage), [OFFICE, "http://localhost:3000/"]);
  assert_eq!(screen.ids("tab-page-").len(), 2);
}

#[test]
fn browser_goes_with_its_last_page() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  presses_the_cross_of_the_page(&mut screen);
  assert!(stage.web().pages().is_empty());
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert!(!screen.desk.side.is_open(&Pane::Browser) && !screen.is_there("browser"));

  let changes = Pane::Changes { file: None };
  screen.desk.side.open(changes.clone());
  beside(&mut screen, TIMES);
  presses_the_cross_of_the_page(&mut screen);
  assert!(stage.web().pages().is_empty());
  assert!(screen.desk.side.is_open(&changes) && screen.ids("tab-page-").is_empty());

  screen.desk.side.close(&changes);
  for is_shown in [true, false] {
    beside(&mut screen, TIMES);
    if !is_shown {
      screen.open(HEIC);
    }
    stage.web().last().closes_by_itself();
    screen.until("it has closed itself", |_| stage.web().pages().is_empty());
    screen.open(CSV);
    screen.settle();
    let opened = screen.desk.side.opened().get_untracked();
    assert!(opened.tabs.is_empty() && !opened.is_open, "{opened:?}");
  }
}

#[test]
fn browser_has_a_tab_as_long_as_it_has_a_page_whatever_comes_at_the_same_moment() {
  let stage = Arc::new(stage());
  let mut screen = screen_on(&stage);
  let (pages, side) = (screen.desk.pages.clone(), screen.desk.side.clone());
  let chat = screen.desk.known.shown().get_untracked();
  let closes = |number| assert!(pages.closes_unless_it_is_used(&chat, number));
  for _ in 0..200 {
    for address in [TIMES, OFFICE] {
      screen.desk.show_beside(&parsed(address));
    }
    let both = pages.of(&chat).tabs().get_untracked();
    let at_once = Barrier::new(both.len());
    std::thread::scope(|scope| {
      for tab in both.iter() {
        scope.spawn(|| {
          at_once.wait();
          closes(tab.number);
        });
      }
    });
    let opened = side.opened().get_untracked();
    assert!(opened.tabs.is_empty() && !opened.is_open, "{opened:?}");
  }

  beside(&mut screen, TIMES);
  let times = stage.web().last();
  let has_opened = AtomicBool::new(false);
  let opens_as_it_closes = {
    let (opened, stage) = (side.opened().clone(), stage.clone());
    Effect::new(move || {
      if opened.with(|opened| opened.tabs.is_empty()) && !has_opened.swap(true, Ordering::Relaxed) {
        assert!(stage.web().opens_a_window(&times, "https://sign-in.example/"));
      }
    })
  };
  closes(pages.of(&chat).front().get_untracked());
  drop(opens_as_it_closes);
  screen.settle();
  assert!(screen.shows("The page https://sign-in.example/"));
  assert_eq!(screen.ids("tab-page-").len(), 1);
}

#[test]
fn browser_has_its_pages_among_the_other_tabs() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  let changes = Pane::Changes { file: None };
  screen.desk.side.open(changes.clone());
  beside(&mut screen, TIMES);
  beside(&mut screen, OFFICE);
  stage.web().last().is_called("Berths");
  screen.settle();
  let all = |screen: &Screen<'_>| {
    screen
      .ids("tab-")
      .iter()
      .map(|tab| says(screen, tab))
      .collect::<Vec<_>>()
  };
  assert_eq!(all(&screen), ["Changes", "localhost:8080", "Berths"]);
  let signs = symbols(&screen);
  assert_ne!(signs[0], signs[1], "only one of the two is open to agents");
  let pages = screen.ids("tab-page-");

  screen.click(&pages[0]);
  screen.settle();
  screen.click("tab-changes");
  screen.settle();
  assert!(screen.desk.side.shows(&changes) && !screen.is_there("played-page"));
  assert_eq!(all(&screen).len(), 3);
  adds_a_page(&mut screen);
  assert!(
    screen.shows(&format!("The page {TIMES}")),
    "the plus leads to the one that was in front last"
  );
  assert_eq!(all(&screen).len(), 3);

  screen.click("tab-changes");
  screen.settle();
  screen.click("message-text");
  screen.key("F6");
  screen.settle();
  assert!(stage.web().pages()[0].is_with_the_keyboard(), "also from behind");

  screen.wait(Duration::from_secs(1));
  screen.click("tab-changes");
  screen.settle();
  screen.click(&pages[1].replacen("tab-", "close-", 1));
  screen.settle();
  assert!(screen.desk.side.shows(&changes), "what is behind goes unnoticed");
  assert_eq!(addresses(&stage), [TIMES]);

  puts_the_pane_away(&mut screen);
  screen.click("title-bar-panes");
  screen.settle();
  assert!(screen.desk.side.shows(&changes) && screen.ids("tab-page-").len() == 1);
}

#[test]
fn browser_gives_way_to_the_tab_from_before_when_a_page_closes() {
  const FARES: &str = "http://localhost:3000/";
  let changes = Pane::Changes { file: None };
  for by_itself in [false, true] {
    let stage = stage();
    let mut screen = screen_on(&stage);
    screen.desk.side.widen(700.0, true);
    let closes = |screen: &mut Screen<'_>, page: &PlayedPage, tab: &str| {
      screen.wait(TO_SEE_IT);
      match by_itself {
        true => {
          let many = screen.ids("tab-page-").len();
          page.closes_by_itself();
          screen.until("it has closed itself", |screen| screen.ids("tab-page-").len() < many);
        }
        false => screen.click(&tab.replacen("tab-", "close-", 1)),
      }
      screen.settle();
    };
    for address in [TIMES, OFFICE, FARES] {
      beside(&mut screen, address);
    }
    let pages = screen.ids("tab-page-");
    for tab in [&pages[0], &pages[2]] {
      screen.click(tab);
      screen.settle();
    }
    closes(&mut screen, &stage.web().last(), &pages[2]);
    assert!(
      screen.shows(&format!("The page {TIMES}")),
      "the last one that was looked at"
    );

    screen.desk.side.open(changes.clone());
    screen.settle();
    screen.click(&pages[1]);
    screen.settle();
    assert!(screen.shows(&format!("The page {OFFICE}")));
    closes(&mut screen, &stage.web().last(), &pages[1]);
    assert!(
      screen.desk.side.shows(&changes),
      "it was in front after the other page: {by_itself}"
    );
    assert_eq!(addresses(&stage), [TIMES]);
    screen.click("close-changes");
    screen.settle();
    assert!(screen.shows(&format!("The page {TIMES}")));
  }
}

#[test]
fn browser_that_was_opened_from_the_details_keeps_its_page_when_esc_leads_back() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  for _ in 0..40 {
    if screen.focus().as_deref() == Some("open-browser") {
      break;
    }
    screen.key("Tab");
  }
  assert_eq!(screen.focus().as_deref(), Some("open-browser"));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
  screen.write("localhost:3000");
  screen.key("Enter");
  screen.settle();
  screen.key("F6");
  screen.key("Shift+Tab");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-reload"));
  screen.key("Esc");
  screen.settle();
  assert!(!screen.desk.side.is_open(&Pane::Browser));
  assert_eq!(addresses(&stage), ["http://localhost:3000/"]);
  screen.click("title-bar-panes");
  screen.settle();
  assert!(screen.is_there("played-page"));
  assert_eq!(screen.ids("tab-page-").len(), 1);
}

#[test]
fn browser_decides_anew_whose_page_it_is_for_what_is_typed() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  types(&mut screen, "localhost:3000");
  let page = stage.web().last();
  assert_eq!(page.asked(), ["go http://localhost:3000/"], "it is the same page");

  page.goes_by_itself_to("https://sign-in.example/start?token=1");
  screen.settle();
  assert_eq!(stage.web().pages().len(), 1);
  assert!(is_of_the_chat(&page), "a link stays in it");
  page.is_called("Sign in");
  beside(&mut screen, OFFICE);
  stage.web().last().is_called("Berths");
  screen.settle();
  let first = screen.ids("tab-page-").remove(0);
  screen.click(&first);
  screen.settle();
  types(&mut screen, "parcels.example");
  let parcels = stage.web().last();
  parcels.is_called("Parcels");
  screen.settle();
  let tabs = screen.ids("tab-page-");
  let names: Vec<_> = tabs.iter().map(|tab| says(&screen, tab)).collect();
  assert_eq!(
    names,
    ["Sign in", "Parcels", "Berths"],
    "it has a tab of its own beside the page"
  );
  assert_eq!(parcels.whose, Whose::Yours);
  assert!(screen.shows("The page https://parcels.example/"));
  screen.click(&first);
  screen.settle();
  assert_eq!(
    screen.value("browser-address"),
    "https://sign-in.example/start?token=1",
    "one was in its address"
  );
  assert!(page.asked().is_empty(), "it is as it was");
}

#[test]
fn browser_goes_nowhere_with_what_is_no_address() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  screen.click("open-browser");
  screen.settle();
  for no in ["ferries of the north", "javascript:alert(1)", r"C:\x.html"] {
    types(&mut screen, no);
    assert!(screen.shows("Only web pages open here."), "{no}");
    assert_eq!(screen.value("browser-address"), no, "it can be mended");
  }
  assert!(stage.web().pages().is_empty());
  types(&mut screen, "localhost:3000");
  assert!(!screen.shows("Only web pages open here."));

  types(&mut screen, "file:///C:/x.html");
  assert!(screen.shows("Only web pages open here."));
  assert_eq!(addresses(&stage), ["http://localhost:3000/"]);
  types(&mut screen, "localhost:3000/a");
  assert!(!screen.shows("Only web pages open here."));

  for leaves in ["Esc", "a press elsewhere"] {
    types(&mut screen, "ferries of the north");
    assert!(screen.shows("Only web pages open here."));
    match leaves {
      "Esc" => screen.key(leaves),
      _ => screen.click("message-text"),
    }
    screen.settle();
    assert!(!screen.shows("Only web pages open here."), "{leaves}");
    let address = screen.value("browser-address");
    assert!(address.ends_with("localhost:3000/a"), "{leaves}: {address}");
  }
}

#[test]
fn browser_knows_what_is_an_address() {
  for (text, address) in [
    ("localhost:3000", "http://localhost:3000/"),
    (" LocalHost ", "http://localhost/"),
    ("127.0.0.1:8080/a?b=c#d", "http://127.0.0.1:8080/a?b=c#d"),
    ("[::1]:3000", "http://[::1]:3000/"),
    ("[::1]", "http://[::1]/"),
    ("0.0.0.0:8000", "http://127.0.0.1:8000/"),
    ("[::]:8000", "http://[::1]:8000/"),
    ("harbour-nas", "http://harbour-nas/"),
    ("192.168.1.5", "http://192.168.1.5/"),
    ("example.com", "https://example.com/"),
    ("example.com:443", "https://example.com/"),
    ("example.com:8080", "http://example.com:8080/"),
    ("example.com/a b", "https://example.com/a%20b"),
    ("example.com?q=a:b@c", "https://example.com/?q=a:b@c"),
    ("HTTP://example.com", "http://example.com/"),
    ("https://example.com/C:/x", "https://example.com/C:/x"),
    ("http:///example.com", "http://example.com/"),
    ("аррӏе.example", "https://xn--80ak6aa92e.example/"),
    ("loсalhost:3000", "http://xn--loalhost-gch:3000/"),
  ] {
    assert_eq!(typed(text).map(String::from).as_deref(), Some(address), "{text}");
  }
  for text in [
    "",
    " ",
    "ferries of the north",
    "what is 3:4?",
    r"C:\x.html",
    "C:/x.html",
    r"\\server\share",
    "javascript:alert(1)",
    "JavaScript:alert(1)",
    "file:///",
    "file:///C:/x.html",
    "about:blank",
    "edge://settings",
    "data:text/html,<p>",
    "blob:https://example.com/1",
    "mailto:kim@example.com",
    "kim@example.com",
    "https://",
    "/etc/hosts",
    "?q=a",
    "example.com:80:80",
    "example.com:99999",
  ] {
    assert_eq!(typed(text), None, "{text}");
  }
}

#[test]
fn browser_lets_a_page_go_only_to_other_pages() {
  for may in ["https://example.com/", "http://localhost:3000/a", "about:blank"] {
    assert!(may_go_to(may) && may_open(may), "{may}");
  }
  assert!(may_open("") && !may_go_to(""), "a script fills it");
  for no in [
    "file:///C:/x.html",
    "data:text/html,a",
    "javascript:alert(1)",
    "edge://settings",
    "ms-settings:privacy",
    "view-source:https://example.com",
  ] {
    assert!(!may_go_to(no) && !may_open(no), "{no}");
  }
  assert_eq!(reachable(parsed("http://0.0.0.0:80/a")).as_str(), "http://127.0.0.1/a");
  assert!(is_same_page(&parsed("http://localhost/#a"), "http://localhost/"));
  assert!(!is_same_page(&parsed("http://localhost/?a"), "http://localhost/"));
}

#[test]
fn browser_knows_the_profiles_that_projects_had_before() {
  assert_eq!(Whose::Yours.profile(), "yours");
  assert_eq!(profile_of_project(FERRY_TIMES), "project-09631d41160ecf40");
  assert_eq!(
    profile_of_project(r"e:\CODE\Ferry-Times"),
    profile_of_project(FERRY_TIMES)
  );
}

#[test]
fn browser_has_a_window_of_a_page_as_a_tab_beside_it() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  beside(&mut screen, OFFICE);
  let first = screen.ids("tab-page-").remove(0);
  screen.click(&first);
  screen.settle();
  let times = stage.web().pages().remove(0);
  assert!(stage.web().opens_a_window(&times, "https://sign-in.example/"));
  screen.settle();
  let window = stage.web().last();
  assert_eq!(window.whose, times.whose, "or a sign-in in it is of no use");
  assert!(screen.shows("The page https://sign-in.example/"));
  let tabs = screen.ids("tab-page-");
  assert_eq!(
    says(&screen, &tabs[1]),
    "sign-in.example",
    "it stands behind the one that opened it"
  );

  window.closes_by_itself();
  drop(window);
  screen.until("it is gone", |screen| screen.ids("tab-page-").len() == 2);
  assert_eq!(addresses(&stage), [TIMES, OFFICE]);

  let desk = screen.desk.clone();
  desk.pages.end();
  assert!(
    !stage.web().opens_a_window(&times, "https://sign-in.example/"),
    "nobody is there who would show it"
  );
}

#[test]
fn browser_says_why_a_page_does_not_come_and_looks_for_a_server_of_this_pc() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  for (missing, says, is_waited_for) in [
    (Missing::NoAnswer, "localhost:8080 does not answer", true),
    (Missing::NoInternet, "No internet", true),
    (Missing::NoSuchSite, "localhost:8080 does not exist", false),
    (Missing::NoBrowser, "The browser did not start", false),
    (Missing::Other, "The page could not be loaded", false),
  ] {
    page.is_missing(missing);
    screen.settle();
    assert!(screen.shows(says), "{missing:?}");
    page.asked();
    for _ in 0..2 {
      screen.wait(TRIES_AGAIN);
    }
    let tried = if is_waited_for { vec!["try again"; 2] } else { vec![] };
    assert_eq!(page.asked(), tried, "{missing:?}");
    page.has_come();
    screen.settle();
    assert!(!screen.is_there("browser-instead"));
  }
  page.is_missing(Missing::NoAnswer);
  screen.settle();
  screen.click("browser-load-again");
  assert_eq!(page.asked(), ["load again"]);
  puts_the_pane_away(&mut screen);
  screen.wait(TRIES_AGAIN * 3);
  assert!(page.asked().is_empty(), "nobody looks at it");

  beside(&mut screen, OFFICE);
  let office = stage.web().last();
  office.is_missing(Missing::NoAnswer);
  screen.settle();
  screen.wait(TRIES_AGAIN * 3);
  assert!(office.asked().is_empty(), "a site is not asked again and again");
}

#[test]
fn browser_says_that_it_cannot_start_and_can_be_asked_again() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  stage.web().cannot_start(true);
  beside(&mut screen, OFFICE);
  assert!(screen.shows("The browser did not start"));
  screen.wait(Duration::from_secs(1));
  screen.click("browser-load-again");
  screen.settle();
  assert!(screen.shows("The browser did not start"));
  stage.web().cannot_start(false);
  screen.wait(Duration::from_secs(1));
  screen.click("browser-load-again");
  screen.settle();
  assert_eq!(addresses(&stage), [OFFICE]);
  assert!(screen.ids("tab-page-").len() == 1 && screen.is_there("played-page"));
}

fn answers(stage: &Stage) -> usize {
  stage.asked(|ask| matches!(ask, Ask::Answer { .. }).then_some(())).len()
}

pub fn waits_for_approval(stage: &Stage, screen: &mut Screen<'_>) {
  let call = ToolCall {
    id: "x9".to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({ "command": "cargo clean" }),
  };
  stage.chat(CSV, |chat| {
    chat.asks(who("Codex"), scene::runs(call, "cargo clean", false))
  });
  screen.awaits_id("approval-allow");
  screen.wait(Duration::from_secs(1));
}

#[test]
fn browser_keeps_the_keys_of_a_page_from_the_window() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  waits_for_approval(&stage, &mut screen);

  screen.click("played-page");
  assert_eq!(screen.focus().as_deref(), Some("played-page"));
  for key in ["Ctrl+Enter", "Ctrl+K", "Enter", "Esc", "Tab"] {
    screen.key(key);
    screen.settle();
  }
  assert_eq!(answers(&stage), 0);
  assert!(!screen.is_there("search-chats"));
  assert!(!screen.hears_a_key_on_the_page());
  assert_eq!(
    page.asked(),
    ["key Enter", "key k", "key Enter", "key Escape", "key F9"]
  );

  page.fills_all();
  screen.key("Esc");
  screen.key("Esc");
  assert_eq!(page.asked(), ["key Escape"], "the first one ended the full screen");
  screen.key("F5");
  assert_eq!(page.asked(), ["load again"]);
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
  assert!(page.asked().is_empty());

  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), 0, "nobody looks at the question there");
  screen.click("message-text");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), 1, "out of the pane it is allowed");
}

#[test]
fn browser_goes_back_with_what_is_meant_for_the_page() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  screen.open(HEIC);
  screen.open(CSV);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  page.is_missing(Missing::Other);
  screen.settle();
  screen.click("browser-load-again");
  page.asked();
  assert_eq!(screen.focus().as_deref(), Some("browser-load-again"));
  screen.key(BACK);
  screen.key(FORWARD);
  assert_eq!(page.asked(), ["back", "forward"]);
  let at = screen.bounds("browser-page");
  screen.click_at(at.x + 40.0, at.y + 40.0, MouseButton::Back, 1);
  assert_eq!(page.asked(), ["back"]);

  screen.click("message-text");
  screen.key("Ctrl+K");
  screen.settle();
  assert!(screen.is_there("search-chats"));
  screen.key(BACK);
  screen.settle();
  assert!(page.asked().is_empty(), "the focus is in the search");
  screen.key("Esc");
  screen.settle();
  screen.key(BACK);
  screen.settle();
  assert!(page.asked().is_empty());
  assert_eq!(
    screen.desk.known.shown().get_untracked().number.get_untracked(),
    Some(HEIC),
    "the window goes back"
  );
}

#[test]
fn browser_offers_only_what_has_a_meaning_in_the_pane() {
  let item = |name: &str, kind: MenuKind| MenuItem {
    id: 1,
    name: name.to_owned(),
    label: name.to_owned(),
    shortcut: String::new(),
    enabled: true,
    kind,
  };
  let command = |name: &str| item(name, MenuKind::Command);
  let line = || item("", MenuKind::Separator);
  let ours = |items: Vec<MenuItem>| {
    let ours = commands::ours(words(), items);
    ours.into_iter().map(|item| item.label).collect::<Vec<_>>()
  };
  assert_eq!(
    ours(vec![
      line(),
      command("copy"),
      line(),
      command("print"),
      line(),
      command("reload"),
      line()
    ]),
    ["Copy", "", "Reload"]
  );
  let of_a_video = ["loop", "showAllControls", "saveMediaAs", "copyMediaLocation"].map(command);
  assert!(
    ours(
      of_a_video
        .into_iter()
        .chain([line(), command("inspectElement")])
        .collect()
    )
    .is_empty()
  );
}

#[test]
fn browser_leads_the_buttons_and_the_menu_to_the_page() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, OFFICE);
  let page = stage.web().last();
  page.can_go(true, true);
  screen.settle();
  for (id, does) in [
    ("browser-back", "back"),
    ("browser-forward", "forward"),
    ("browser-reload", "load again"),
  ] {
    screen.click(id);
    assert_eq!(page.asked(), [does]);
  }
  page.is_loading(true);
  screen.settle();
  screen.wait(Duration::from_secs(1));
  screen.click("browser-stop");
  assert_eq!(page.asked(), ["stop"]);

  chooses(&mut screen, "browser-open-outside");
  assert_eq!(stage.shown(), [OFFICE]);
  chooses(&mut screen, "browser-copy-address");
  assert_eq!(screen.copied().as_deref(), Some(OFFICE));
  assert!(page.asked().is_empty());
  chooses(&mut screen, "browser-sign-out");
  assert_eq!(page.asked(), ["sign out"]);
  assert!(screen.shows("Only you"), "no agent is let in by itself");
}

#[test]
fn browser_has_the_pages_of_each_chat_apart() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  screen.open(HEIC);
  screen.settle();
  assert!(!screen.is_there("browser") && !screen.is_there("played-page"));
  beside(&mut screen, TIMES);
  assert_eq!(addresses(&stage), [TIMES, TIMES]);
  let whose: Vec<_> = stage.web().pages().iter().map(|page| page.whose.clone()).collect();
  let [of_csv, of_heic] = &whose[..] else {
    panic!("each chat has one")
  };
  assert_ne!(of_csv, of_heic, "at the same site as well");
  screen.open(CSV);
  puts_the_pane_away(&mut screen);
  assert_eq!(screen.ids("page-").len(), 1);

  stage.crash();
  screen.settle();
  screen.until("the runner is there again", |screen| screen.desk.known.is_there());
  screen.settle();
  assert_eq!(addresses(&stage).len(), 2, "they are the window's own");

  stage.change(|world| world.chats.retain(|chat| chat.listed.id != HEIC));
  screen.until("the pages of the chat are gone", |_| stage.web().pages().len() == 1);
  screen.until("its profile is deleted", |_| {
    stage.web().deleted() == [of_heic.profile()]
  });
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  screen.until("the one that is shown is gone as well", |_| {
    stage.web().pages().is_empty()
  });
  screen.until("and its profile", |_| {
    stage.web().deleted() == [of_heic.profile(), of_csv.profile()]
  });
}

#[test]
fn browser_has_one_profile_for_all_pages_of_a_chat() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let first = stage.web().last().whose.clone();
  beside(&mut screen, "http://127.0.0.1:3000/");
  assert_eq!(stage.web().last().whose, first);
  beside(&mut screen, OFFICE);
  assert_eq!(stage.web().last().whose, Whose::Yours);
  closes_all(&mut screen);
  assert!(stage.web().pages().is_empty());
  // The window forgets a chat that nobody looks at any more.
  for _ in 0..2 {
    for chat in [HEIC, PARSER] {
      screen.open(chat);
      screen.settle();
      beside(&mut screen, TIMES);
      assert_ne!(stage.web().last().whose, first);
    }
  }
  stage.change(|world| {
    let mut own = world.chats.iter_mut();
    own.find(|chat| chat.listed.id == CSV).unwrap().listed.put_away = true;
  });
  screen.settle();
  screen.open(CSV);
  screen.settle();
  beside(&mut screen, TIMES);
  assert_eq!(stage.web().last().whose, first);
  assert_eq!(stage.web().deleted(), [""; 0], "an archived chat keeps its own");
}

#[test]
fn browser_looks_for_the_old_profiles_of_projects_that_come_later() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  let before = stage.web().projects_before();
  assert!(before.iter().any(|folder| folder == FERRY_TIMES), "{before:?}");
  let later = r"E:\code\harbour-office";
  stage.change(|world| {
    let mut project = world.settings.projects[0].clone();
    project.folder = later.to_owned();
    world.settings.projects.push(project);
  });
  screen.until("it is looked for", |_| {
    stage.web().projects_before().len() > before.len()
  });
  assert_eq!(stage.web().projects_before()[before.len()..], [later]);
}

#[test]
fn browser_keeps_the_pages_of_a_chat_that_begins() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  beside(&mut screen, TIMES);
  let of_new = stage.web().last().whose.clone();
  screen.open(PARSER);
  screen.settle();
  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  assert_eq!(addresses(&stage), [TIMES]);
  screen.click("message-text");
  screen.write("Try the import.");
  screen.key("Enter");
  let known = screen.desk.known.clone();
  screen.until("the chat has begun", |_| {
    known.shown().get_untracked().number.get_untracked().is_some()
  });
  screen.settle();
  beside(&mut screen, "http://localhost:3000/");
  assert_eq!(stage.web().last().whose, of_new, "it has a number now");
  screen.open(PARSER);
  screen.settle();
  assert_eq!(addresses(&stage), [TIMES, "http://localhost:3000/"]);
  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  beside(&mut screen, TIMES);
  assert_ne!(stage.web().last().whose, of_new, "the next new chat has another one");
  assert_eq!(stage.web().deleted(), [""; 0]);
}

#[test]
fn browser_ends_with_the_window_and_waits_for_nothing() {
  let stage = stage();
  stage.change(|world| world.chats.retain(|chat| chat.listed.id == CSV));
  let window = Window::new();
  let mut screen = Screen::with(&stage, window.handle());
  screen.open(CSV);
  beside(&mut screen, TIMES);
  beside(&mut screen, OFFICE);
  stage.chat(CSV, |chat| {
    chat.tasks.clear();
  });
  screen.settle();
  closing::ask(&screen.desk);
  screen.settle();
  assert!(stage.web().pages().is_empty());
  screen.desk.pages.end_the_browser();
  assert_eq!(stage.web().ends(), 1);
}

fn is_told(stage: &Stage, what: &str) -> bool {
  let asked = stage.asked(|ask| Some(format!("{ask:?}")));
  asked.iter().any(|ask| ask.contains(what))
}

#[test]
fn browser_tells_the_runner_nothing_of_a_page() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  stage.forget_asked();
  beside(&mut screen, OFFICE);
  let page = stage.web().last();
  page.is_called("Berths of Kim");
  types(&mut screen, "https://harbour-office.example/?token=1");
  page.goes_by_itself_to("https://harbour-office.example/?token=2");
  screen.settle();
  screen.wait(Duration::from_secs(5));
  assert!(is_told(&stage, "Browser"), "that its tab is open is kept");
  for secret in ["harbour-office", "token", "Kim"] {
    assert!(!is_told(&stage, secret), "{secret}");
  }
}

#[test]
fn browser_comes_back_with_no_tab_of_a_page_that_has_gone_with_the_window() {
  let stage = stage();
  let changes = Pane::Changes { file: None };
  let browser = json!({"pane": Pane::Browser, "came": 2});
  let tabs = json!({
    CSV.to_string(): {"all": [browser], "is_open": true},
    HEIC.to_string(): {"all": [{"pane": changes, "came": 1}, browser], "is_open": true},
  });
  stage.change(|world| world.remembered = Some(json!({ "tabs": tabs })));
  let mut screen = screen_on(&stage);
  assert!(!screen.is_there("place-of-panes"), "{}", screen.outline());
  screen.open(HEIC);
  screen.settle();
  assert!(screen.desk.side.shows(&changes));
  assert_eq!(screen.ids("tab-"), ["tab-changes"]);
}

#[test]
fn browser_renders_only_what_shows_the_change() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  beside(&mut screen, OFFICE);
  screen.settle();
  let page = stage.web().last();
  let expects = |screen: &mut Screen<'_>, does: &dyn Fn(&mut Screen<'_>), may: &[&str]| {
    let renders = screen.renders(|screen| does(screen));
    let not = |name: &&&str| !may.contains(*name);
    let others: Vec<_> = renders.keys().filter(not).collect();
    assert!(others.is_empty(), "{renders:?}");
  };
  expects(
    &mut screen,
    &|_| page.is_loading(true),
    &["Address", "Drawn", "Floats", "TooltipHost"],
  );
  expects(
    &mut screen,
    &|_| page.is_called("Berths"),
    &["Panes", "Drawn", "OneTab", "Floats", "TooltipHost"],
  );
  expects(
    &mut screen,
    &|_| page.is_missing(Missing::NoAnswer),
    &["InPlaceOfPage", "Drawn"],
  );
}
