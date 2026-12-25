use simpleharness::place::Place;
use simpleharness_link::chat::What;
use simpleharness_link::later::{Every, Times};
use simpleharness_link::messages::TakenOut;
use simpleharness_link::turn::Ended;

use crate::support::conversation::Conversation;
use crate::support::later::with;
use crate::support::scene::{self, CSV, Far, HEIC, ROUTES, claude, codex, time};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const TEXT: &str = "message-text";
const MOST_STOPS: usize = 120;

fn plans(chat: &mut Conversation, words: &str, next: &str, every: Option<Every>) -> u64 {
  let times = Times {
    next: time(next),
    every,
    clock: next[11..].to_owned(),
    end: None,
  };
  let mut message = TakenOut {
    message: Default::default(),
    with: with(&claude()),
    times: None,
  };
  message.message.text = words.to_owned();
  chat.is_planned(message, claude(), times, None)
}

fn rests() -> Conversation {
  let mut chat = scene::csv(Far::Fixed);
  plans(&mut chat, "Read the night’s log.", "2026-03-13 09:00", Some(Every::Day));
  let missed = plans(&mut chat, "Read the log of the week.", "2026-03-12 09:00", None);
  chat.is_missed(missed);
  chat.has_planned_by_itself(What::Said("Look whether it runs.".to_owned()), "Codex", None);
  chat.begins(&codex());
  chat.text("It runs.");
  chat.ends(Ended::Stopped);
  chat.ends_at(scene::now());
  chat
}

fn works() -> Conversation {
  let mut chat = scene::csv(Far::Delegated);
  plans(&mut chat, "Read the night’s log.", "2026-03-13 09:00", Some(Every::Day));
  chat
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(HEIC);
  screen.open(CSV);
  screen.settle();
  screen
}

/// What stays when the page goes loses nothing.
const STAYS: [&str; 4] = ["title-bar", "sidebar", "project-", "chat-"];

/// One of each kind: "waiting-7-change" is as good as "waiting-8-change".
fn stops(screen: &mut Screen<'_>) -> Vec<String> {
  let kind = |stop: &String| stop.replace(|char: char| char.is_ascii_digit(), "");
  let mut stops: Vec<String> = Vec::new();
  let begins = screen.focus();
  for _ in 0..MOST_STOPS {
    screen.key("Tab");
    let now = screen.focus();
    if now == begins {
      break;
    }
    let now = now.unwrap_or_default();
    let stays = STAYS.iter().any(|begin| now.starts_with(begin));
    if !stays && !stops.iter().any(|stop| kind(stop) == kind(&now)) {
      stops.push(now);
    }
  }
  stops
}

fn goes_to(screen: &mut Screen<'_>, stop: &str) {
  for _ in 0..MOST_STOPS {
    if screen.focus().as_deref() == Some(stop) {
      return;
    }
    screen.key("Tab");
  }
  panic!("Tab does not come to `{stop}`");
}

fn goes_by(screen: &mut Screen<'_>, way: &str) -> &'static str {
  match way {
    "Ctrl+K and Enter" => {
      screen.key("Ctrl+K");
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some("search-chats-field"), "{way}");
      screen.key("Enter");
      TEXT
    }
    "Ctrl+," => {
      screen.key(way);
      "settings-general"
    }
    "another chat" => {
      screen.desk.places.go(Place::Chat(ROUTES));
      TEXT
    }
    _ => {
      screen.key(way);
      TEXT
    }
  }
}

#[test]
fn focus_is_where_one_can_type_whatever_had_it_before_the_page_went() {
  let mut lost = Vec::new();
  for (name, chat) in [("rests", rests()), ("works", works())] {
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    let stops = stops(&mut screen);
    assert!(stops.iter().any(|stop| stop.starts_with("waiting-")), "{stops:?}");
    for way in ["Ctrl+N", "Ctrl+K and Enter", "Ctrl+,", "Alt+Left", "another chat"] {
      for stop in &stops {
        screen.open(HEIC);
        screen.open(CSV);
        screen.settle();
        goes_to(&mut screen, stop);
        let comes_to = goes_by(&mut screen, way);
        screen.settle();
        if screen.focus().as_deref() != Some(comes_to) {
          lost.push(format!("{name}, {way} on `{stop}`: {:?}", screen.focus()));
        }
      }
    }
  }
  assert!(lost.is_empty(), "{lost:#?}");
}
