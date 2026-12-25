mod real;
mod site;

use std::sync::Arc;
use std::time::Duration;

use lurq::app::events::MouseButton;
use simpleharness::place::{Pane, Place};
use simpleharness::web::rules::Whose;
use simpleharness::web::Missing;
use simpleharness_link::messages::Ask;
use simpleharness_ui::presses::DOUBLE;
use url::Url;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, HEIC, PARSER, csv_server_runs};
use crate::support::screen::{Screen, light};
use crate::support::stage::Stage;
use crate::support::web::PlayedPage;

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
  chat.ends(simpleharness_link::turn::Ended::Done);
  chat.ends_at(scene::now());
}

fn screen_on(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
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

fn beside(screen: &Screen<'_>, address: &str) {
  screen.desk.show_beside(&Url::parse(address).unwrap());
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn number_of(screen: &Screen<'_>, title: &str) -> u64 {
  let chat = screen.desk.known.shown().get_untracked();
  let tabs = screen.desk.pages.of(&chat).tabs().get_untracked();
  let is_it = |page: &Arc<dyn simpleharness::web::Page>| page.title().get_untracked() == title;
  let tab = tabs.iter().find(|tab| tab.page.as_ref().is_some_and(is_it));
  tab.expect("there is such a page").number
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
  assert!(stage.web().pages().is_empty() && !screen.is_there("browser-tabs"));

  screen.write("localhost:3000/import");
  screen.key("Enter");
  screen.settle();
  let page = stage.web().last();
  assert_eq!(page.whose, Whose::OfProject(FERRY_TIMES.to_owned()));
  assert!(screen.shows("The page http://localhost:3000/import"));
  page.is_called("Import");
  screen.click("close-browser");
  screen.settle();
  assert_eq!(stage.web().pages().len(), 1, "the page goes on");
  let number = number_of(&screen, "Import");
  assert_eq!(says(&screen, &format!("page-{number}")), "Import localhost:3000");
  screen.click("browser");
  screen.settle();
  assert!(screen.is_there("played-page"));
  assert_eq!(screen.value("browser-address"), "localhost:3000/import");
}
