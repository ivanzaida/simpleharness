use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::quad::QuadContent;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::later::OneOf;
use simpleharness_link::settings::Theme;
use simpleharness_ui::own_message::OwnMessage;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::time;

use crate::controls::Paper;
use crate::support::Screen;

const FILES: &str = "Look whether the new files are there, and if one is missing, find out from the log of the nightly import \
                     why.\nChange nothing, and write what you found into notes/import.md.";
const STUDIO: &str = "Ollama on the workstation in the studio";
const REST: Duration = Duration::from_millis(600);

#[derive(Clone)]
struct Shown {
  agent: &'static str,
  words: Arc<str>,
  one_of: Option<(u32, u32)>,
  is_open: Signal<bool>,
  presses: Arc<AtomicUsize>,
}

impl Shown {
  fn of(agent: &'static str, words: &str, one_of: Option<(u32, u32)>) -> Self {
    Self {
      agent,
      words: words.into(),
      one_of,
      is_open: Signal::new(false),
      presses: Arc::default(),
    }
  }

  fn drawn(&self) -> impl Fn() -> Element + Send + Sync + 'static {
    let own = self.clone();
    let on_press: Arc<dyn Fn() + Send + Sync> = {
      let (is_open, presses) = (self.is_open.clone(), self.presses.clone());
      Arc::new(move || {
        presses.fetch_add(1, Ordering::Relaxed);
        is_open.update(|is_open| *is_open = !*is_open);
      })
    };
    move || {
      let message = OwnMessage {
        id: "own".into(),
        agent: own.agent.into(),
        words: own.words.clone(),
        one_of: own.one_of.map(|(number, all)| OneOf { number, all }),
        went_at_in_ms: time("2026-03-12 14:50"),
        is_open: own.is_open.get(),
        on_press: on_press.clone(),
      };
      let message = Element::from(message);
      Column::new()
        .id("all")
        .width(Dimension::Pct(100.0))
        .child(message)
        .into()
    }
  }

  fn screen(&self, width: u32) -> Screen {
    let drawn = self.drawn();
    let mut screen = Screen::of((width, 400), move |_| drawn());
    screen.settle();
    screen
  }
}

fn painted_in_line(screen: &mut Screen) -> Vec<String> {
  let line = screen.bounds("own-line");
  let is_symbol = |text: &str| text.starts_with(|char| ('\u{e000}'..='\u{f8ff}').contains(&char));
  let quads = screen
    .painted()
    .into_iter()
    .filter(|quad| quad.y < line.y + line.height);
  let mut texts: Vec<_> = quads
    .filter_map(|quad| match quad.content {
      QuadContent::Text { text, .. } if !is_symbol(&text) => Some((quad.x, text)),
      _ => None,
    })
    .collect();
  texts.sort_by(|(one, _), (other, _)| one.total_cmp(other));
  texts.into_iter().map(|(_, text)| text).collect()
}

#[test]
fn own_message_is_one_line_that_says_who_has_planned_it() {
  for (one_of, says) in [
    (None, "Look for them. Then say so. · planned by Claude Code"),
    (
      Some((3, 6)),
      "Look for them. Then say so. · planned by Claude Code, 3 of 6",
    ),
    (
      Some((1200, 2016)),
      "Look for them. Then say so. · planned by Claude Code, 1,200 of 2,016",
    ),
  ] {
    let mut screen = Shown::of("Claude Code", "Look for them.\n\nThen say so.", one_of).screen(720);
    assert_eq!(screen.label("own-line"), says);
    let line = screen.bounds("own-line");
    assert_eq!((line.x, line.height), (0.0, 20.0));
    assert!(line.width < 720.0, "it is only as wide as what it says");
    let painted = painted_in_line(&mut screen);
    assert_eq!(
      (painted[0].as_str(), painted[1..].concat()),
      (
        "Look for them. Then say so.",
        says.split_once(' ').unwrap().1["for them. Then say so. ".len()..].to_owned()
      )
    );
  }
}

#[test]
fn own_message_cuts_its_words_and_the_name_and_never_the_number() {
  for (agent, width) in [
    ("Codex", 720),
    ("Codex", 448),
    ("Codex", 320),
    (STUDIO, 448),
    (STUDIO, 320),
  ] {
    let mut screen = Shown::of(agent, FILES, Some((3, 6))).screen(width);
    let painted = painted_in_line(&mut screen);
    assert!(painted[0].ends_with('…'), "{painted:?}");
    assert_eq!(painted[1], "· planned by ", "{painted:?}");
    assert_eq!(painted[2].ends_with('…'), agent == STUDIO, "{painted:?}");
    assert_eq!(painted[3], ", 3 of 6", "{painted:?}");
    assert_eq!(screen.sticks_out_of("all"), Vec::<String>::new());
    assert!(
      screen.label("own-line").contains(agent),
      "whoever cannot see it hears all"
    );
  }
}

#[test]
fn own_message_shows_all_of_its_words_at_a_press_and_when_it_went() {
  let shown = Shown::of("Codex", "Look \u{202e}there.\nThen say so.", None);
  let mut screen = shown.screen(720);
  assert!(!screen.is_there("own-words"));
  screen.hover("own-line");
  screen.wait(REST);
  assert!(screen.shows("Thursday, 12 March 2026, 14:50"));
  screen.leave();
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("own-line"));
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.settle();
  let words = screen.bounds("own-words");
  assert_eq!((words.x, words.y), (22.0, 28.0));
  let says = screen.text("own-words");
  assert!(says.contains(r"\u{202E}") && says.contains("\nThen say so."), "{says}");
  assert_eq!(screen.said("own-line", "a11y_expanded").as_deref(), Some("true"));
  screen.wait(DOUBLE);
  screen.click("own-line");
  assert!(!screen.is_there("own-words"));
  assert_eq!(shown.presses.load(Ordering::Relaxed), 2);
}

#[test]
fn own_message_that_is_long_scrolls_as_what_a_command_has_printed_does() {
  let lines: Vec<_> = (1..=400).map(|line| format!("Then the file {line}.")).collect();
  let shown = Shown::of("Codex", &lines.join("\n"), Some((3, 6)));
  shown.is_open.set(true);
  let mut screen = shown.screen(720);
  assert_eq!(screen.bounds("own-words").height, 180.0);
  screen.key("Tab");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("own-words"));
  let is_seen = |screen: &Screen| {
    let words = screen.painted().into_iter();
    words
      .filter_map(|quad| match quad.content {
        QuadContent::Text { .. } => Some(quad.y),
        _ => None,
      })
      .fold(0.0, f32::min)
  };
  let before = is_seen(&screen);
  screen.key("PageDown");
  screen.wait(REST);
  screen.settle();
  assert!(is_seen(&screen) < before, "the keys scroll it");
}

#[test]
fn own_message_follows_the_theme() {
  let shown = Shown::of("Codex", FILES, Some((3, 6)));
  shown.is_open.set(true);
  let mut paper = Paper::of(Theme::Dark, shown.drawn());
  paper.follows_the_theme();
}
