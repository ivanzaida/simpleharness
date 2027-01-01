use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{ClipboardContent, MouseButton};
use lurq::app::{App, Tree};
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::images::{decoded_images, wait_for_decoded_images};
use lurq::layout::Alignment;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::changes::Lines;
use simpleharness_link::question::{self, ChoiceOption, Picked};
use simpleharness_link::settings::Theme;
use simpleharness_link::turn::Image;
use simpleharness_ui::chat::{begins, byline, changes_line, goes_on_from, summed_up, your_message};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::explained::Explained;
use simpleharness_ui::i18n::{self, Words};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::notice::{broke_off, failed, refused, stopped, working};
use simpleharness_ui::picture::{Attached, Controls, Got, OpenPicture, Picture, Small, SmallPicture, Whose};
use simpleharness_ui::plan::{self, Fold, PlanState, PlanStep, fold};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::question::{Answer, Choice, End, Press, Question, Round, answers, choice};
use simpleharness_ui::screen::{PATIENCE, now};
use simpleharness_ui::step::{Opens, State, Thought, Word, step, sums_up, unanswered};
use simpleharness_ui::theme::{self, Shade, Space};
use simpleharness_ui::to_the_end::ToTheEnd;

use crate::coloured::painted_in;
use crate::controls::{Paper, rgb};
use crate::drawn::{THEMES, inside, symbols};
use crate::support::Screen;

const DONE: State = State::Done { after: None };
const REST: Duration = Duration::from_millis(600);
const NOT_NOW: f32 = 0.45;
const TIMETABLE: &[u8] = include_bytes!("../../../../designs/pictures/timetable-page-after.png");
const PRINTED: &[u8] = include_bytes!("../../../../designs/pictures/timetable-printed.jpg");

#[derive(Clone, Default)]
struct Pressed(Arc<Mutex<Vec<String>>>);

impl Pressed {
  fn add(&self, what: &str) {
    self.0.lock().unwrap().push(what.to_owned());
  }

  fn adds(&self, what: &'static str) -> Arc<dyn Fn() + Send + Sync> {
    let own = self.clone();
    Arc::new(move || own.add(what))
  }

  fn take(&self) -> Vec<String> {
    std::mem::take(&mut self.0.lock().unwrap())
  }
}

fn code(says: &str) -> Word {
  Word::Code(says.to_owned())
}

fn link(says: &str) -> Word {
  Word::Link(says.to_owned())
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn times(screen: &mut Screen, text: &str) -> usize {
  screen.texts().matches(text).count()
}

#[track_caller]
fn rendered(renders: &BTreeMap<&'static str, usize>, expected: &[(&str, usize)]) {
  let renders: Vec<_> = renders.iter().map(|(name, times)| (*name, *times)).collect();
  assert_eq!(renders, expected);
}

fn way_to_the_end(id: &str, on_press: impl Fn() + Send + Sync + 'static) -> ToTheEnd {
  ToTheEnd {
    id: id.into(),
    works: None,
    has_new_answer: false,
    on_press: Arc::new(on_press),
  }
}

#[test]
fn parts_are_as_large_as_drawn() {
  let choice_of = |name: &str, note: Option<&str>| Choice {
    name: name.to_owned(),
    note: note.map(str::to_owned),
  };
  let step_of = |words: &Words, step: &str, state| {
    let step = PlanStep {
      words: step.to_owned(),
      state,
    };
    plan::step(words, &step)
  };
  let mut screen = Screen::of((656, 1200), move |ctx| {
    let words = Words::of(ctx);
    let named = |id: &str, part: Element| Row::new().width(656.0).child(part.id(id));
    let row = |id: &str, part: Element| Row::new().child(Column::new().id(id).child(part));
    let again = || [quiet("Try again").on_click(|_| {})];
    let to_the_end = way_to_the_end("to-the-end", || {});
    Column::new()
      .spacing(Space::Xs)
      .child(named("short", message("Run the tests and review the change.")))
      .child(named(
        "long",
        message("The timetable import loses the last row of some CSV files. Find out why, fix it and add tests."),
      ))
      .child(row("byline", byline("Codex", "GPT-6.3-Astra")))
      .child(row(
        "step",
        step("done", DONE, "Ran").about([code("cargo test")]).into(),
      ))
      .child(row(
        "changes-line",
        changes_line(&words, "changes", 2, Lines { added: 23, removed: 1 }, || {}),
      ))
      .child(to_the_end)
      .child(choice("choice", &choice_of("CHANGELOG.md", None), false, true, || {}))
      .child(choice(
        "noted",
        &choice_of("CHANGELOG.md", Some("Every fix since 1.4 is listed there.")),
        false,
        false,
        || {},
      ))
      .child(named(
        "plan-step",
        step_of(&words, "Run all tests", PlanState::StoppedHere),
      ))
      .child(fold(&words, "fold", Fold::More { hidden: 9 }, || {}))
      .child(named("no-answer", unanswered(&words, None, None)))
      .child(named("sums-up", sums_up(&words, now())))
      .child(named("summed-up", summed_up(&words, "DeepSeek")))
      .child(named(
        "failed",
        failed(ctx, "DeepSeek does not accept the key.", again()),
      ))
      .child(named("working", working("Starting it again…")))
      .child(named(
        "stopped",
        stopped(ctx, "stopped", "You stopped Codex here.", again()),
      ))
      .child(refused(ctx, "close", "timetable.pdf was left out.", || {}).id("refused"))
      .into()
  });
  let mut sizes = BTreeMap::new();
  for id in screen.ids("") {
    let bounds = screen.bounds(&id);
    sizes.insert(id, (bounds.width, bounds.height));
  }
  for (id, height) in [
    ("short", 37.0),
    ("long", 58.0),
    ("byline", 16.0),
    ("done", 20.0),
    ("changes", 20.0),
    ("to-the-end", 32.0),
    ("choice", 36.0),
    ("noted", 56.0),
    ("plan-step", 24.0),
    ("fold", 28.0),
    ("no-answer", 20.0),
    ("sums-up", 20.0),
    ("summed-up", 20.0),
    ("failed", 44.0),
    ("working", 44.0),
    ("stopped", 28.0),
    ("refused", 44.0),
  ] {
    assert_eq!(sizes[id].1, height, "{id}");
  }
  assert_eq!(sizes["to-the-end"].0, 32.0);
  assert_eq!(sizes["failed"].0, 656.0);
  assert!(sizes["stopped"].0 < 300.0);
}

fn heading(theme: Theme, project: &'static str) -> Screen {
  Screen::in_theme(theme, (720, 480), move |ctx| {
    let words = Words::of(ctx);
    let heading = Row::new().width(680.0).child(begins(&words, project).id("heading"));
    Column::new().padding(Space::Lg).child(heading).into()
  })
}

#[track_caller]
fn left_and_right(screen: &Screen) -> (f32, f32) {
  let quads = screen.painted();
  let words = quads
    .iter()
    .find(|quad| matches!(quad.content, QuadContent::Text { .. }));
  let words = words.expect("the heading is painted");
  (words.x, words.x + words.width)
}

#[test]
fn parts_a_new_chat_begins_with_a_question() {
  for theme in THEMES {
    let mut screen = heading(theme, "ferry-times");
    let bounds = screen.bounds("heading");
    assert_eq!((bounds.width, bounds.height), (680.0, 27.0));
    let says = "What should we work on in ferry-times?";
    assert_eq!(
      (screen.text("heading"), screen.label("heading")),
      (says.into(), says.into())
    );
    let (left, right) = left_and_right(&screen);
    assert!((right - left - 419.0).abs() <= 1.0, "it is {} wide", right - left);
    let aside = (left + right) / 2.0 - bounds.center().0;
    assert!(aside.abs() <= 1.0, "it is {aside} beside the middle");
    if theme == Theme::Dark {
      screen.picture("parts-new-chat");
    }
  }
}

#[test]
fn parts_a_new_chat_begins_with_a_name_of_any_length() {
  let long = "ferry-times-of-the-harbour-office-".repeat(8);
  let strange = "مواعيد العبارات \u{202e}gnol\nof the harbour office and of all that it has ever had to do with";
  let one_word = "ferry_times_of_the_harbour_office_".repeat(8);
  for (name, project) in [
    ("long", &*long.leak()),
    ("one-word", &*one_word.leak()),
    ("strange", strange),
  ] {
    let mut screen = heading(Theme::Dark, project);
    let height = screen.bounds("heading").height;
    // The letters that macOS has for Arabic are higher.
    let most = if cfg!(target_os = "macos") { 56.0 } else { 54.0 };
    assert!((52.0..=most).contains(&height), "it stands in two rows: {height}");
    assert_eq!(screen.sticks_out_of("heading"), [""; 0]);
    let (left, right) = left_and_right(&screen);
    assert!(left >= 16.0 && right <= 696.5, "from {left} to {right}");
    let whole = screen.label("heading");
    assert!(whole.ends_with('?') && !whole.contains('\u{202e}'), "{whole}");
    let says = screen.text("heading");
    assert!(
      says.starts_with("What should we work on in ") && says.ends_with("…?"),
      "{says}"
    );
    screen.hover_at(360.0, 30.0);
    screen.wait(REST);
    assert!(screen.shows(&whole), "it is whole under the pointer");
    screen.picture(&format!("parts-new-chat-{name}"));
  }
}

#[test]
fn parts_your_message_breaks_a_long_word() {
  let word = "a".repeat(400);
  let mut screen = Screen::of((800, 600), move |_| {
    let bubble = |id: &str, text: &str| Column::new().width(800.0).id(id).child(message(text));
    Column::new()
      .child(bubble("short", "Run the tests."))
      .child(bubble("long", &word))
      .into()
  });
  assert!(
    screen.sticks_out_of("long").is_empty(),
    "{:?}",
    screen.sticks_out_of("long")
  );
  assert!(screen.bounds("long").height > 60.0);
  assert_eq!(says(&screen, "short"), "Run the tests.");
}

fn long_message(text: &str) -> Screen {
  let (text, is_open) = (text.to_owned(), Signal::new(false));
  let folds: Arc<dyn Fn() + Send + Sync> = {
    let is_open = is_open.clone();
    Arc::new(move || is_open.update(|is_open| *is_open = !*is_open))
  };
  Screen::of((800, 3000), move |_| {
    let message = your_message("message", &text, is_open.get(), folds.clone(), Arc::new(|_| {}));
    let after = Text::new("What came after it.").selectable(true);
    Column::new().width(800.0).child(message).child(after).into()
  })
}

fn numbered(lines: usize) -> String {
  let lines: Vec<String> = (1..=lines).map(|line| format!("line {line}.")).collect();
  lines.join("\n")
}

const AROUND_A_MESSAGE: f32 = 16.0;
const BELOW_A_LONG_ONE: f32 = 28.0;

#[test]
fn parts_your_message_shows_twelve_of_more_than_twenty_lines() {
  let line = long_message("one").bounds("message").height - AROUND_A_MESSAGE;
  let high = |screen: &mut Screen| screen.bounds("message").height;
  let mut screen = long_message(&numbered(20));
  assert_eq!(high(&mut screen), 20.0 * line + AROUND_A_MESSAGE);
  assert!(!screen.is_there("message-more"));

  let whole = numbered(21);
  let mut screen = long_message(&whole);
  let folded = 12.0 * line + AROUND_A_MESSAGE + BELOW_A_LONG_ONE;
  assert_eq!(high(&mut screen), folded);
  assert_eq!(screen.sticks_out_of("message"), [""; 0]);
  let text = screen.bounds("message");
  screen.drag((text.x + 12.0, text.y + 12.0), (300.0, text.y + text.height + 10.0));
  screen.key("Ctrl+C");
  let copied = screen.copied().expect("something is copied");
  assert!(copied.starts_with(&whole), "{copied}");

  assert_eq!(screen.text("message-more").trim(), "Show more");
  screen.click("message-more");
  assert_eq!(high(&mut screen), 21.0 * line + AROUND_A_MESSAGE + BELOW_A_LONG_ONE);
  assert_eq!(screen.focus().as_deref(), Some("message-more"));
  assert_eq!(screen.text("message-more").trim(), "Show less");
  screen.click("message-more");
  assert_eq!(high(&mut screen), folded);
}

#[test]
fn parts_your_message_counts_the_lines_that_one_sees() {
  let line = long_message("one").bounds("message").height - AROUND_A_MESSAGE;
  let (mut folded, mut whole) = (0, 0);
  for words in (150..260).step_by(5) {
    let text = "ferry ".repeat(words);
    let mut screen = long_message(&text);
    if !screen.is_there("message-more") {
      let lines = (screen.bounds("message").height - AROUND_A_MESSAGE) / line;
      assert!(lines <= 20.0, "{words} words take {lines} lines");
      whole += 1;
      continue;
    }
    screen.click("message-more");
    let lines = (screen.bounds("message").height - AROUND_A_MESSAGE - BELOW_A_LONG_ONE) / line;
    assert!(lines > 20.0, "{words} words take {lines} lines");
    folded += 1;
  }
  assert!(folded > 0 && whole > 0, "{folded} are folded and {whole} are not");
}

fn message(text: &str) -> Element {
  your_message("message", text, false, Arc::new(|| {}), Arc::new(|_| {}))
}

fn naming(text: &str, opened: &Pressed) -> Screen {
  let (text, opened, is_open) = (text.to_owned(), opened.clone(), Signal::new(false));
  let folds: Arc<dyn Fn() + Send + Sync> = {
    let is_open = is_open.clone();
    Arc::new(move || is_open.update(|is_open| *is_open = !*is_open))
  };
  use simpleharness_ui::reply::Pressed as Link;
  let on_file: simpleharness_ui::reply::OnPress = Arc::new(move |link| match link {
    Link::File(path) => opened.add(&path),
    Link::Page(page) => opened.add(page.as_str()),
    Link::PageBeside(page) => opened.add(&format!("beside:{page}")),
  });
  Screen::of((800, 1200), move |_| {
    let message = your_message("message", &text, is_open.get(), folds.clone(), on_file.clone());
    Column::new()
      .width(Dimension::Pct(100.0))
      .align_items(Alignment::Start)
      .child(message)
      .into()
  })
}

#[test]
fn parts_your_message_keeps_keyboard_focus_on_the_same_action_when_links_wrap() {
  let _alone = alone();
  let opened = Pressed::default();
  let first = "https://github.com/ivanzaida/shipmap/issues/1";
  let second = "https://example.org/another";
  let mut screen = naming(&format!("{first}\n{second}"), &opened);
  screen.key("Tab");
  screen.key("Tab");
  let beside = "message-page-0-beside";
  assert_eq!(screen.focus().as_deref(), Some(beside));
  assert!(!screen.is_there("message-page-0-part-1"));
  screen.resize(220, 1200);
  screen.settle();
  assert!(screen.is_there("message-page-0-part-1"));
  assert_eq!(screen.focus().as_deref(), Some(beside));
  screen.key("Enter");
  assert_eq!(opened.take(), [format!("beside:{first}")]);
  screen.key("Tab");
  screen.resize(800, 1200);
  screen.settle();
  assert!(!screen.is_there("message-page-0-part-1"));
  assert_eq!(screen.focus().as_deref(), Some("message-page-1"));
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some(second));
  screen.key("Enter");
  assert_eq!(opened.take(), [second]);
}

#[test]
fn parts_your_message_copies_a_selection_over_a_focused_address() {
  let _alone = alone();
  let text = "https://example.org/ next";
  let mut screen = naming(text, &Pressed::default());
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("message-page-0"));
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some("https://example.org/"));
  let link = screen.bounds("message-page-0");
  let bubble = screen.bounds("message");
  let y = link.center().1;
  screen.drag((link.x + 1.0, y), (bubble.x + bubble.width - 4.0, y));
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some(text));
}

#[test]
fn parts_your_message_takes_the_first_of_overlapping_addresses_and_files() {
  let _alone = alone();
  let opened = Pressed::default();
  let page = "https://example.org/(@src/a.rs)";
  let text = format!("{page} @src/b.rs @\"notes https://example.org/other\"");
  let mut screen = naming(&text, &opened);
  assert_eq!(screen.label("message-page-0"), page);
  assert!(!screen.is_there("message-page-1"));
  assert_eq!(screen.label("message-file-0"), "@src/b.rs");
  screen.click("message-page-0");
  screen.click("message-file-0");
  screen.click("message-file-1");
  assert_eq!(opened.take(), [page, "src/b.rs", "notes https://example.org/other"]);
}

#[test]
fn parts_your_message_shows_a_single_address_alone() {
  let _alone = alone();
  let url = "https://github.com/ivanzaida/shipmap/issues/1";
  let mut screen = naming(url, &Pressed::default());
  screen.picture("parts-message-address");
  screen.hold_still();
  assert_eq!(painted_in(&screen, Shade::Link), url.len());
  assert_eq!(screen.ids("message-page-").len(), 2);
}

#[test]
fn parts_your_message_links_plain_addresses_and_keeps_the_original_selection() {
  let _alone = alone();
  let opened = Pressed::default();
  let url = "https://docs.example/a_(b)?x=1&amp;y=2";
  let text = format!("Read @src/a.rs ({url}), then http://localhost:8080/. End");
  let mut screen = naming(&text, &opened);
  let first = "message-page-0";
  assert_eq!(screen.label(first), url);
  screen.hover(first);
  screen.wait(REST);
  assert!(screen.shows(url));
  screen.key("Tab");
  screen.key("Enter");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some(first));
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some(url));
  screen.key("Enter");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("message-page-0-beside"));
  screen.key("Enter");
  screen.click("message-page-1");
  assert!(!screen.is_there("message-page-1-beside"));
  assert_eq!(
    opened.take(),
    ["src/a.rs", url, &format!("beside:{url}"), "http://localhost:8080/"]
  );
  let whole = screen.bounds("message");
  screen.drag(
    (whole.x + 12.0, whole.y + 12.0),
    (whole.x + whole.width - 2.0, whole.y + whole.height - 2.0),
  );
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some(text.as_str()));
}

#[test]
fn parts_your_message_keeps_wrapped_addresses_whole_when_folded_or_changed() {
  let _alone = alone();
  for theme in THEMES {
    let url = format!("https://example.org/{}", "a".repeat(2000));
    let draft = Signal::new(url.clone());
    let (text, open) = (draft.clone(), Signal::new(false));
    let folds: Arc<dyn Fn() + Send + Sync> = {
      let open = open.clone();
      Arc::new(move || open.update(|fold| *fold = !*fold))
    };
    let opened = Pressed::default();
    let saved = opened.clone();
    let link: simpleharness_ui::reply::OnPress = Arc::new(move |link| {
      if let simpleharness_ui::reply::Pressed::Page(page) = link {
        saved.add(page.as_str());
      }
    });
    let mut screen = Screen::in_theme(theme, (300, 2400), move |_| {
      your_message("message", &text.get(), open.get(), folds.clone(), link.clone())
    });
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some("message-more"));
    screen.click("message-more");
    screen.settle();
    assert_eq!(screen.sticks_out_of("message"), [""; 0]);
    if theme == Theme::Dark {
      screen.picture("parts-message-wrapped");
    }
    screen.click("message-page-0-part-1");
    assert_eq!(opened.take(), [url]);
    draft.set("https://example.org/тест, ftp://example.org https:// xhttp://example.org".into());
    screen.settle();
    assert_eq!(screen.label("message-page-0"), "https://example.org/тест");
    assert_eq!(screen.ids("message-page-").len(), 2);
    screen.click("message-page-0");
    assert_eq!(opened.take(), ["https://example.org/%D1%82%D0%B5%D1%81%D1%82"]);
  }
}

#[test]
fn parts_your_message_opens_the_files_that_it_names() {
  let _alone = alone();
  let opened = Pressed::default();
  let text = "Does @src/import/csv.rs keep @tests/csv-samples/, @\"two words.csv\" and @./LICENSE for @anna?";
  let mut screen = naming(text, &opened);
  assert_eq!(screen.sticks_out_of("message"), [""; 0]);
  let links = ["message-file-0", "message-file-1", "message-file-2"];
  assert_eq!(screen.ids("message-file-"), links, "a folder is no link");
  assert_eq!(screen.label(links[0]), "@src/import/csv.rs");
  assert_eq!(screen.said(links[0], "a11y_role").as_deref(), Some("link"));
  screen.click(links[0]);
  screen.click(links[1]);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some(links[2]));
  screen.key("Enter");
  assert_eq!(opened.take(), ["src/import/csv.rs", "two words.csv", "LICENSE"]);

  let whole = screen.bounds("message");
  screen.drag(
    (whole.x + 12.0, whole.y + 12.0),
    (whole.x + whole.width - 2.0, whole.y + whole.height - 2.0),
  );
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some(text));
  screen.picture("parts-message-names");
  screen.hold_still();
  let blue = "@src/import/csv.rs@tests/csv-samples/@\"twowords.csv\"@./LICENSE";
  assert_eq!(painted_in(&screen, Shade::Link), blue.len());
}

#[test]
fn parts_your_message_keeps_a_long_name_within_it() {
  let path = format!(r"E:\shared\{}\winter-2026.csv", r"harbour-office\timetables\".repeat(4));
  let mut screen = naming(&format!("Compare it with @{path} please."), &Pressed::default());
  assert_eq!(screen.sticks_out_of("message"), [""; 0]);
  assert!(!screen.shows(&path) && screen.shows("winter-2026.csv"));
  screen.hover("message-file-0");
  screen.wait(REST);
  assert!(screen.shows(&path), "it is whole under the pointer");
}

#[test]
fn parts_your_message_shows_a_link_on_its_last_line_whole() {
  let line = naming("one", &Pressed::default()).bounds("message").height - AROUND_A_MESSAGE;
  let whole = [
    ("https://example.com/winter", "message-page-0"),
    ("@src/a.rs", "message-file-0"),
  ];
  for (link, id) in whole {
    for lines in 1..=3 {
      let text = match lines {
        1 => format!("Look at {link}"),
        _ => format!("{}{link}", "Look at this.\n".repeat(lines - 1)),
      };
      let mut screen = naming(&text, &Pressed::default());
      let (message, link) = (screen.bounds("message"), screen.bounds(id));
      assert_eq!(message.height, lines as f32 * line + AROUND_A_MESSAGE, "{text}");
      let below = message.y + message.height - link.y - link.height;
      assert!(below >= AROUND_A_MESSAGE / 2.0 - 0.5, "{text}: {link:?} in {message:?}");
      assert_eq!(screen.sticks_out_of("message"), [""; 0], "{text}");
    }
  }
  for (folders, lines) in [(1, 1), (5, 2), (10, 3)] {
    let link = format!("https://example.com/{}winter", "timetables/".repeat(folders));
    let mut screen = naming(&format!("Look at this.\n{link}"), &Pressed::default());
    let message = screen.bounds("message");
    assert_eq!(message.height, (1 + lines) as f32 * line + AROUND_A_MESSAGE, "{link}");
    let parts = (1..lines).map(|part| format!("message-page-0-part-{part}"));
    let parts: Vec<_> = ["message-page-0".to_owned()].into_iter().chain(parts).collect();
    let text = message.y + AROUND_A_MESSAGE / 2.0;
    for (at, id) in parts.iter().enumerate() {
      let part = screen.bounds(id);
      let top = text + (1 + at) as f32 * line;
      assert!(
        part.y >= top - 0.5 && part.y + part.height <= top + line + 0.5,
        "{id}: {part:?} in {message:?}"
      );
    }
    assert!(!screen.is_there(&format!("message-page-0-part-{lines}")), "{link}");
  }
}

#[test]
fn parts_a_notice_that_ends_in_a_path_is_as_high_as_its_lines() {
  let high = |text: &str| {
    let says = text.to_owned();
    let mut screen = Screen::of((800, 400), move |ctx| {
      let notice = Row::new().id("notice").child(refused(ctx, "close", &says, || {}));
      Column::new().width(Dimension::Pct(100.0)).child(notice).into()
    });
    assert_eq!(screen.sticks_out_of("notice"), [""; 0], "{text}");
    screen.bounds("notice").height
  };
  let words = ["It is gone:"; 3];
  for lines in 1..=3 {
    let before = words[1..lines].join("\n");
    let (path, plain) = [r"E:\code\web", "code"]
      .map(|last| high(format!("{before}\n{last}").trim_start()))
      .into();
    assert_eq!(path, plain, "{lines} lines");
  }
}

#[test]
fn parts_your_message_that_names_files_is_folded_as_well() {
  let lines = |many: usize| vec!["Look at @src/a.rs please."; many].join("\n");
  let line = naming("one", &Pressed::default()).bounds("message").height - AROUND_A_MESSAGE;
  let mut screen = naming(&lines(20), &Pressed::default());
  assert_eq!(screen.bounds("message").height, 20.0 * line + AROUND_A_MESSAGE);
  assert!(!screen.is_there("message-more"));

  let mut screen = naming(&lines(21), &Pressed::default());
  let folded = 12.0 * line + AROUND_A_MESSAGE + BELOW_A_LONG_ONE;
  assert_eq!(screen.bounds("message").height, folded);
  assert_eq!(screen.sticks_out_of("message"), [""; 0]);
  screen.key("Tab");
  assert_eq!(
    screen.focus().as_deref(),
    Some("message-more"),
    "what is not seen gets no focus"
  );
  screen.click("message-more");
  let open = 21.0 * line + AROUND_A_MESSAGE + BELOW_A_LONG_ONE;
  assert_eq!(screen.bounds("message").height, open);
  screen.click("message-more");
  assert_eq!(screen.bounds("message").height, folded);
}

#[test]
fn parts_your_message_keeps_what_is_selected_as_it_is_folded() {
  for line in ["Look at them please.", "Look at @src/a.rs please."] {
    let mut screen = naming(&vec![line; 21].join("\n"), &Pressed::default());
    let message = screen.bounds("message");
    let first_line = message.y + 12.0;
    screen.drag(
      (message.x + 12.0, first_line),
      (message.x + message.width - 2.0, first_line),
    );
    screen.key("Tab");
    for now in ["Show more", "Show less", "Show more"] {
      assert_eq!(screen.text("message-more").trim(), now);
      screen.paste(ClipboardContent::text("something else"));
      screen.key("Ctrl+C");
      assert_eq!(screen.copied().as_deref(), Some(line), "at {now}");
      screen.key("Enter");
    }
  }
}

fn folding(pressed: &Pressed, is_open: &Signal<bool>) -> Screen {
  let folds: Arc<dyn Fn() + Send + Sync> = {
    let (pressed, is_open) = (pressed.clone(), is_open.clone());
    Arc::new(move || {
      pressed.add("line");
      is_open.update(|is_open| *is_open = !*is_open);
    })
  };
  let opens_file: Arc<dyn Fn(usize) + Send + Sync> = {
    let pressed = pressed.clone();
    Arc::new(move |at| pressed.add(&format!("link {at}")))
  };
  let is_open = is_open.clone();
  Screen::of((600, 200), move |_| {
    let line = step("line", State::Done { after: Some(6000) }, "Edited")
      .about([code("in"), link("csv.rs")])
      .on_link(opens_file.clone())
      .lines(Some(Lines { added: 1, removed: 1 }))
      .opens(Opens::Below { is_open: is_open.get() }, folds.clone());
    let line = match is_open.get() {
      true => line.below(step("inside", DONE, "Explored")),
      false => line,
    };
    Column::new().padding(Space::Sm).child(line).into()
  })
}

#[test]
fn parts_a_step_is_opened_by_its_whole_line() {
  let (pressed, is_open) = (Pressed::default(), Signal::new(false));
  let mut screen = folding(&pressed, &is_open);
  assert_eq!(screen.label("line"), "Edited in csv.rs");
  assert_eq!(screen.said("line", "a11y_expanded").as_deref(), Some("false"));
  let line = screen.bounds("line");
  for x in [line.x + 2.0, line.x + line.width - 2.0] {
    for is_open in [true, false] {
      screen.click_at(x, line.y + 2.0, MouseButton::Left, 1);
      assert_eq!(pressed.take(), ["line"], "at {x}");
      assert_eq!(screen.is_there("inside"), is_open);
    }
  }
  assert_eq!(screen.focus().as_deref(), Some("line"));
  screen.key("Enter");
  assert_eq!(screen.said("line", "a11y_expanded").as_deref(), Some("true"));
  let inside = screen.bounds("inside");
  assert_eq!((inside.x, inside.y), (line.x, line.y + 28.0));
  screen.key("Space");
  assert!(!screen.is_there("inside"));
  assert_eq!(pressed.take(), ["line", "line"]);
}

#[test]
fn parts_the_room_before_what_stands_at_the_end_of_a_step_opens_it() {
  let pressed = Pressed::default();
  let (opens, shows) = (pressed.adds("line"), pressed.adds("picture"));
  let on_link: Arc<dyn Fn(usize) + Send + Sync> = {
    let pressed = pressed.clone();
    Arc::new(move |_| pressed.add("link"))
  };
  let mut screen = Screen::of((600, 200), move |ctx| {
    let pictures = ["one", "two"].map(|id| SmallPicture {
      id: id.into(),
      label: id.to_owned(),
      small: Small::NotYet,
      on_open: shows.clone(),
    });
    let line = step("line", DONE, "Read")
      .about([link("page.png")])
      .on_link(on_link.clone())
      .opens(Opens::Below { is_open: false }, opens.clone())
      .at_end(ctx, Row::new().spacing(Space::Xs).with_children(pictures));
    line.into()
  });
  let [line, one] = ["line", "one"].map(|id| screen.bounds(id));
  let end = line.x + line.width;
  assert!(one.x - end > 300.0);
  let (top, middle, bottom) = (one.y + 1.0, one.center().1, one.y + one.height - 1.0);
  let free = [
    (end + 1.0, middle),
    ((end + one.x) / 2.0, top),
    ((end + one.x) / 2.0, bottom),
    (one.x - 1.0, middle),
    (line.x + 2.0, top),
    (line.x + 2.0, middle),
    (one.x + one.width + 1.0, middle),
  ];
  for (x, y) in free {
    screen.click_at(x, y, MouseButton::Left, 1);
    assert_eq!(pressed.take(), ["line"], "at {x}, {y}");
  }
  for (id, does) in [("one", "picture"), ("two", "picture"), ("line-0", "link")] {
    screen.click(id);
    assert_eq!(pressed.take(), [does]);
  }
}

#[test]
fn parts_a_link_of_a_step_does_not_open_its_line() {
  let (pressed, is_open) = (Pressed::default(), Signal::new(false));
  let mut screen = folding(&pressed, &is_open);
  assert_eq!(screen.said("line-1", "a11y_role").as_deref(), Some("link"));
  screen.click("line-1");
  assert_eq!(pressed.take(), ["link 1"]);
  screen.key("Tab");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("line-1"));
  screen.key("Enter");
  assert_eq!(pressed.take(), ["link 1"]);
  screen.key("Tab");
  assert_ne!(screen.focus().as_deref(), Some("line-1"));
  assert!(!is_open.get_untracked());
}

#[test]
fn parts_a_step_with_nothing_to_open_is_no_button() {
  let pressed = Pressed::default();
  let opens: Arc<dyn Fn(usize) + Send + Sync> = {
    let pressed = pressed.clone();
    Arc::new(move |_| pressed.add("link"))
  };
  let mut screen = Screen::of((600, 100), move |_| {
    let line = step("line", DONE, "Read")
      .about([link("page.png")])
      .on_link(opens.clone());
    line.into()
  });
  assert_eq!(screen.said("line", "a11y_role"), None);
  screen.click("line");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("line-0"));
  screen.key("Enter");
  assert_eq!(pressed.take().last().map(String::as_str), Some("link"));
}

#[test]
fn parts_a_time_counts_and_renders_only_itself() {
  let since = now() - 4000;
  let mut screen = Screen::of((600, 200), move |_| {
    let tests = |id: &str, state| {
      step(id, state, "Ran")
        .about([code("cargo test")])
        .result(Some("3 passed".to_owned()))
    };
    Column::new()
      .child(tests("running", State::Running { since }))
      .child(tests("done", State::Done { after: Some(4000) }))
      .child(tests("not-counted", State::Running { since: 0 }).counts(false))
      .child(tests("last-seen", State::LastSeen { since, at: now() }))
      .into()
  });
  assert_eq!(says(&screen, "running"), "Ran cargo test 3 passed, 4 s");
  assert_eq!(says(&screen, "not-counted"), "Ran cargo test 3 passed");
  let last_seen = says(&screen, "last-seen");
  assert!(last_seen.starts_with("Ran cargo test 3 passed, as of "), "{last_seen}");
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(1)));
  assert_eq!(says(&screen, "running"), "Ran cargo test 3 passed, 5 s");
  rendered(&renders, &[("Counting", 1)]);
  let renders = screen.renders(|screen| screen.wait(Duration::from_millis(400)));
  rendered(&renders, &[]);
  screen.wait(Duration::from_secs(69));
  assert_eq!(says(&screen, "running"), "Ran cargo test 3 passed, 1 min 14 s");
  assert_eq!(says(&screen, "done"), "Ran cargo test 3 passed, 4 s");
}

#[test]
fn parts_a_summary_says_how_long_it_takes_with_little_room_too() {
  let since = now() - 4000;
  let mut screen = Screen::of((220, 100), move |ctx| {
    let line = sums_up(&Words::of(ctx), since);
    Column::new().id("line").width(220.0).child(line).into()
  });
  assert_eq!(says(&screen, "line"), "Summing up the older part of this chat 4 s");
  let out = screen.sticks_out_of("line");
  assert!(out.is_empty(), "{out:#?}");
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(1)));
  assert_eq!(says(&screen, "line"), "Summing up the older part of this chat 5 s");
  rendered(&renders, &[("Counting", 1)]);
}

#[test]
fn parts_the_time_to_the_next_attempt_counts_down() {
  let at = now() + 7500;
  let mut screen = Screen::of((600, 200), move |ctx| {
    let words = Words::of(ctx);
    let named = |id: &str, part: Element| Column::new().id(id).child(part);
    Column::new()
      .child(named("again", unanswered(&words, Some(at), Some((3, Some(10))))))
      .child(named("endless", unanswered(&words, Some(at - 60_000), Some((3, None)))))
      .child(named("unknown", unanswered(&words, None, None)))
      .into()
  });
  assert_eq!(
    says(&screen, "again"),
    "No answer yet Trying again in 8 s attempt 3 of 10"
  );
  assert_eq!(says(&screen, "endless"), "No answer yet Trying again attempt 3");
  assert_eq!(says(&screen, "unknown"), "No answer yet Trying again");
  let renders = screen.renders(|screen| screen.wait(Duration::from_millis(500)));
  assert_eq!(
    says(&screen, "again"),
    "No answer yet Trying again in 7 s attempt 3 of 10"
  );
  rendered(&renders, &[("Counting", 1)]);
  screen.wait(Duration::from_secs(6));
  assert_eq!(
    says(&screen, "again"),
    "No answer yet Trying again in 1 s attempt 3 of 10"
  );
  screen.wait(Duration::from_secs(1));
  assert_eq!(says(&screen, "again"), "No answer yet Trying again attempt 3 of 10");
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(5)));
  rendered(&renders, &[]);
}

#[test]
fn parts_long_words_are_cut_and_whole_under_the_pointer() {
  let command = format!("cargo test{}", " --test csv_rows".repeat(250));
  let path = format!(r"E:\code\{}\csv_rows.rs", r"ferry-times\import".repeat(13));
  assert!(command.len() > 4000 && path.len() > 240);
  let (long, deep) = (command.clone(), path.clone());
  let mut screen = Screen::of((420, 700), move |_| {
    let ran = step("ran", State::Done { after: Some(12_000) }, "Ran").about([code(&long)]);
    let edited = step("edited", DONE, "Edited")
      .about([link(&deep)])
      .on_link(Arc::new(|_| {}));
    let both = step("both", State::Failed { after: Some(1000) }, "Moved")
      .about([link(&deep), code("to"), code(&long)])
      .on_link(Arc::new(|_| {}))
      .result(Some("it is used by another program".repeat(4)));
    let short = step("short", DONE, "Ran").about([code("cargo test")]);
    Column::new()
      .width(420.0)
      .id("steps")
      .spacing(Space::Sm)
      .with_children([
        Element::from(ran.opens(Opens::Below { is_open: false }, Arc::new(|| {}))),
        edited.into(),
        both.into(),
        short.into(),
        Row::new().height(500.0).into(),
        Row::new().size(20.0, 20.0).id("away").into(),
      ])
      .into()
  });
  let out = screen.sticks_out_of("steps");
  assert!(out.is_empty(), "{out:#?}");
  for id in ["ran", "edited", "both"] {
    assert!(screen.bounds(id).width <= 420.0, "{id}");
    assert_eq!(screen.bounds(id).height, 20.0, "{id}");
  }
  assert!(screen.bounds("both-0").width >= 64.0);
  screen.picture("parts-long-words");
  for (id, whole) in [("ran", &command), ("edited-0", &path)] {
    let before = times(&mut screen, whole);
    screen.hover(id);
    screen.wait(REST);
    assert_eq!(times(&mut screen, whole), before + 1, "{id}");
    screen.picture(&format!("parts-whole-{id}"));
    screen.leave();
    screen.wait(REST);
    // It fades out, and nothing but the pointer asks for a frame here.
    screen.hover("away");
    assert_eq!(times(&mut screen, whole), before, "{id}");
  }
  let before = times(&mut screen, "cargo test");
  screen.hover("short");
  screen.wait(REST);
  assert_eq!(times(&mut screen, "cargo test"), before);
}

#[test]
fn parts_a_long_command_is_read_to_its_end_with_the_keys_alone() {
  let pressed = Pressed::default();
  let on_press = pressed.adds("line");
  let command = "cargo test --test csv_rows\n".repeat(250);
  let mut screen = Screen::of((600, 700), move |_| {
    let ran = |id: &str| step(id, DONE, "Ran").about([code(&command)]);
    let opens = ran("opens").opens(Opens::Below { is_open: false }, on_press.clone());
    Column::new().spacing(300.0).child(opens).child(ran("still")).into()
  });
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("opens"));
  for word in ["opens-0", "still-0"] {
    screen.key("Tab");
    screen.wait(REST);
    assert_eq!(screen.focus().as_deref(), Some(word));
    let (card, says) = (format!("whole-{word}"), format!("whole-{word}-says"));
    let (room, text) = (screen.bounds(&card), screen.bounds(&says));
    assert!(text.height > 4.0 * room.height, "{text:?} in {room:?}");
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(&*card));
    screen.key("End");
    screen.wait(REST);
    let end = screen.bounds(&says);
    assert!(
      (end.y + end.height - room.y - room.height).abs() < 0.5,
      "{end:?} in {room:?}"
    );
  }
  screen.key("Tab");
  screen.wait(REST);
  assert!(!screen.is_there("whole-still-0"));
  assert_eq!(pressed.take(), [""; 0]);
}

#[test]
fn parts_a_long_command_scrolls_with_the_wheel_held_down() {
  let command = "cargo test --test csv_rows\n".repeat(250);
  let mut screen = Screen::of((600, 700), move |_| {
    step("ran", DONE, "Ran").about([code(&command)]).into()
  });
  screen.hover("ran-0");
  screen.wait(REST);
  let (room, text) = (screen.bounds("whole-ran-0"), screen.bounds("whole-ran-0-says"));
  screen.drag_wheel("whole-ran-0", (0.0, 80.0));
  screen.wait(REST);
  assert_eq!(screen.bounds("whole-ran-0"), room);
  assert!(screen.bounds("whole-ran-0-says").y < text.y - 50.0);
}

fn explained(command: &str, says: &str) -> Word {
  Word::Command(Explained {
    command: command.to_owned(),
    agent: "Codex".to_owned(),
    says: says.to_owned(),
  })
}

#[test]
fn parts_what_an_agent_says_of_its_command_stands_with_the_whole_command() {
  let pressed = Pressed::default();
  let on_press = pressed.adds("line");
  let long = "cargo test --test csv_rows\n".repeat(250);
  let of = long.clone();
  let mut screen = Screen::of((600, 700), move |_| {
    let ran = |id: &str, word: Word| step(id, DONE, "Ran").about([word]);
    let short = ran("short", explained("cargo test", "Runs the tests"));
    Column::new()
      .spacing(80.0)
      .child(short.opens(Opens::Below { is_open: false }, on_press.clone()))
      .child(ran("long", explained(&of, "Runs them again and again")))
      .child(ran("strange", explained("echo \u{202e}olleh", "Says\u{202e}\n hello")))
      .child(ran("talks", explained("rm -rf ~", &"harmless ".repeat(100))))
      .child(Row::new().size(20.0, 20.0).id("away"))
      .into()
  });
  assert_eq!(says(&screen, "short"), "Ran cargo test");
  assert_eq!(says(&screen, "strange"), r"Ran echo \u{202E}olleh");
  assert!(!screen.shows("Codex"), "it stands nowhere by itself");
  for (line, said, command) in [
    ("short", "Codex: Runs the tests", "cargo test"),
    ("long", "Codex: Runs them again and again", long.trim_end()),
    ("strange", r"Codex: Says\u{202E} hello", r"echo \u{202E}olleh"),
  ] {
    let before = times(&mut screen, command);
    screen.hover(&format!("{line}-0"));
    screen.wait(REST);
    assert!(screen.shows(said), "{line}: {}", screen.texts());
    assert_eq!(times(&mut screen, command), before + 1, "{line}");
    screen.picture(&format!("parts-explained-{line}"));
    screen.leave();
    screen.wait(REST);
    screen.hover("away");
    screen.wait(REST);
    assert!(!screen.shows(said), "{line}");
  }
  screen.hover("talks-0");
  screen.wait(REST);
  let shown = screen.texts();
  assert!(
    shown.matches("harmless").count() < 25 && shown.matches("rm -rf ~").count() == 2,
    "{shown}"
  );
  screen.leave();
  screen.hover("away");
  screen.wait(REST);

  for stop in ["short", "short-0"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(stop));
  }
  screen.wait(REST);
  assert!(screen.shows("Codex: Runs the tests"));
  screen.click("short-0");
  assert_eq!(pressed.take(), ["line"]);
}

#[test]
fn parts_a_command_that_comes_under_a_pointer_at_rest_shows_no_card() {
  let long = "cargo test --test csv_rows\n".repeat(30);
  for word in [
    code(long.trim_end()),
    code("cd src\ncargo test"),
    code(&"cargo test ".repeat(20)),
    explained(&long, "Runs the tests"),
    explained("cargo test", "Runs the tests"),
  ] {
    let above = Signal::new(100.0);
    let moved = above.clone();
    let mut screen = Screen::of((600, 700), move |_| {
      let ran = step("ran", DONE, "Ran").about([word.clone()]);
      Column::new().padding_top(moved.get()).child(ran).into()
    });
    let place = screen.bounds("ran");
    let before = screen.texts();
    screen.hover_at(place.x + 60.0, 10.0);
    above.set(0.0);
    screen.settle();
    for _ in 0..3 {
      screen.wait(REST);
    }
    assert_eq!(screen.bounds("ran").y, place.y - 100.0);
    assert_eq!(screen.texts(), before);
    screen.hover_at(place.x + 61.0, 10.0);
    screen.wait(REST);
    assert_ne!(screen.texts(), before);
  }
}

#[test]
fn parts_the_words_of_an_agent_stand_in_place_of_its_command() {
  let said = |command: &str, says: &str| {
    Word::Said(Explained {
      command: command.to_owned(),
      agent: "Codex".to_owned(),
      says: says.to_owned(),
    })
  };
  let mut screen = Screen::of((600, 400), move |_| {
    let ran = |id: &str, word: Word| step(id, DONE, "").about([word]);
    Column::new()
      .spacing(80.0)
      .child(
        ran("says", said("cargo clippy", " Checks\u{202e} the\r\n\tworkspace/all ")).result(Some("3 passed".into())),
      )
      .child(ran("talks", said("rm -rf ~", &"harmless ".repeat(100))))
      .into()
  });
  assert_eq!(says(&screen, "says"), r"Checks\u{202E} the workspace/all 3 passed");
  assert!(!screen.shows("cargo clippy"));
  assert_eq!(screen.bounds("says").height, 20.0);
  let long = says(&screen, "talks");
  assert!(long.ends_with('…') && long.len() < 220, "{long}");
  assert!(screen.bounds("talks").width <= 600.0);
  screen.hover("says-0");
  screen.wait(REST);
  assert!(screen.shows("cargo clippy") && screen.shows(r"Codex: Checks\u{202E} the workspace/all"));
  screen.picture("parts-said");
}

#[test]
fn parts_a_press_on_what_is_shown_whole_does_not_open_its_line() {
  let pressed = Pressed::default();
  let on_press = pressed.adds("line");
  let command = format!("cargo test{}", " --test csv_rows".repeat(50));
  let whole = command.clone();
  let mut screen = Screen::of((600, 400), move |_| {
    step("ran", DONE, "Ran")
      .about([code(&command)])
      .opens(Opens::Below { is_open: false }, on_press.clone())
      .into()
  });
  let line = screen.bounds("ran");
  screen.hover("ran");
  screen.wait(REST);
  screen.click_at(line.x + 200.0, line.y + line.height + 60.0, MouseButton::Left, 1);
  screen.wait(REST);
  assert_eq!(times(&mut screen, &whole), 2, "it stays, so the pointer is on it");
  assert_eq!(pressed.take(), [""; 0]);
  screen.click("ran");
  assert_eq!(pressed.take(), ["line"]);
}

#[test]
fn parts_a_command_of_several_lines_stands_in_one() {
  let script = "cd src\n\n  cargo test";
  let mut screen = Screen::of((600, 200), move |_| {
    step("ran", DONE, "Ran").about([code(script)]).into()
  });
  assert_eq!(says(&screen, "ran"), "Ran cd src cargo test");
  assert_eq!(screen.bounds("ran").height, 20.0);
  assert!(!screen.shows(script));
  screen.hover("ran");
  screen.wait(REST);
  assert!(screen.shows(script), "it is not cut, but two commands look like one");
}

const SCRIPT: &str = "set -e\n# Only the tests of the import\ncargo test --test csv_rows\n";

#[test]
fn parts_a_command_of_many_lines_stands_line_by_line_whatever_is_said_of_it() {
  let script = SCRIPT.repeat(10);
  let shown = script.trim_end().to_owned();
  let mut screen = Screen::of((600, 700), move |_| {
    let ran = |id: &str, word: Word| step(id, DONE, "Ran").about([word]);
    Column::new()
      .padding(Space::Xl)
      .spacing(300.0)
      .child(ran("silent", code(script.trim_end())))
      .child(ran("told", explained(&script, "Runs the tests of the import")))
      .into()
  });
  for id in ["silent-0", "told-0"] {
    screen.key("Tab");
    screen.wait(REST);
    assert_eq!(screen.focus().as_deref(), Some(id));
    assert!(screen.shows(&shown), "{id}: {}", screen.texts());
    let (room, text) = (
      screen.bounds(&format!("whole-{id}")),
      screen.bounds(&format!("whole-{id}-says")),
    );
    assert!(
      room.x + room.width - text.x - text.width >= 10.0,
      "{text:?} in {room:?}"
    );
    screen.key("Tab");
    screen.wait(REST);
    screen.picture(&format!("parts-lines-{id}"));
  }
}

#[test]
fn parts_the_ring_stands_around_the_text_of_a_card() {
  let mut screen = Screen::of((600, 400), move |_| {
    let ran = step("ran", DONE, "Ran").about([code(&SCRIPT.repeat(10))]);
    Column::new().padding(Space::Xl).child(ran).into()
  });
  screen.hold_still();
  for _ in 0..2 {
    screen.key("Tab");
    screen.wait(REST);
  }
  assert_eq!(screen.focus().as_deref(), Some("whole-ran-0"));
  let text = screen.bounds("whole-ran-0-says");
  let drawn = screen.drawn();
  let ring = drawn.rects.iter().find(|rect| rect.stroke[0] == 2.0);
  let ring = ring.expect("it has the focus");
  assert!(
    ring.x + 2.0 < text.x && ring.y + 2.0 < text.y,
    "{text:?} in {}, {}",
    ring.x,
    ring.y
  );
}

#[test]
fn parts_a_step_that_is_the_same_is_not_rendered_again() {
  let (first, second) = (Signal::new(0), Pressed::default());
  let does = second.adds("line");
  let shown = first.clone();
  let mut screen = Screen::of((600, 200), move |_| {
    let line = |id: &str, says: &str| {
      step(id, DONE, "Ran")
        .about([code(says)])
        .opens(Opens::Pane { is_open: false }, does.clone())
    };
    Column::new()
      .child(line("one", &format!("cargo test {}", shown.get())))
      .child(line("two", "cargo build"))
      .into()
  });
  let renders = screen.renders(|_| first.set(1));
  assert_eq!(says(&screen, "one"), "Ran cargo test 1");
  assert_eq!(renders.get("StepLine"), Some(&1), "{renders:?}");
}

#[test]
fn parts_a_long_name_gives_way_before_the_reason_does() {
  let name = "Zeitplan-Übertragung ".repeat(10);
  let why = "The Claude Code account Personal is at its limit until 16:00.";
  let mut screen = Screen::of((708, 400), move |ctx| {
    let mut card = |id: &str, width: f32, helps: &[&str]| {
      let helps = helps.iter().enumerate();
      let helps = helps.map(|(at, help)| quiet(help).tooltip_when_cut(true).id(format!("{id}-{at}")));
      let card = failed(ctx, why, helps);
      Column::new().id(id).width(width).child(card)
    };
    let long = format!("Try again with {name}");
    Column::new()
      .align_items(Alignment::Start)
      .child(card("wide", 708.0, &[&long]))
      .child(card("narrow", 388.0, &[&long]))
      .child(card("short", 388.0, &["Replace key", "Try again"]))
      .child(card("free", 708.0, &["Replace key", "Try again"]))
      .into()
  });
  assert_eq!(screen.bounds("narrow-0").width, 120.0);
  for at in ["0", "1"] {
    let [short, free] = ["short", "free"].map(|id| screen.bounds(&format!("{id}-{at}")).width);
    assert_eq!(short, free, "nothing of it is cut");
  }
  let high = ["wide", "narrow", "short"].map(|id| screen.bounds(id).height);
  assert_eq!(high, [44.0, 64.0, 84.0], "in one line, in two and in three");
}

#[test]
fn parts_a_reason_stays_in_one_line_and_is_read_whole_with_the_keys_too() {
  let short = "Codex broke off.";
  let long = "Codex ended with an error: the server closed the connection while it sent the answer.\nTry it once more.";
  let mut screen = Screen::of((708, 400), move |ctx| {
    let mut line = |id: &str, width: f32, why: &str, helps: &[&str]| {
      let helps = helps.iter().enumerate();
      let helps = helps.map(|(at, help)| quiet(help).id(format!("{id}-{at}")).on_click(|_| {}));
      let line = broke_off(ctx, id, why, helps);
      Column::new().width(width).child(line)
    };
    Column::new()
      .align_items(Alignment::Start)
      .child(line("short", 656.0, short, &["Try again"]))
      .child(line("long", 656.0, long, &["Sign in", "Try again"]))
      .child(line(
        "narrow",
        280.0,
        long,
        &["Sign in", "Try again with Northwind client"],
      ))
      .into()
  });
  for id in ["short", "long", "narrow"] {
    assert_eq!(screen.bounds(id).height, 28.0, "{id}");
    assert_eq!(screen.sticks_out_of(id), Vec::<String>::new());
  }
  let mut order = Vec::new();
  for _ in 0..4 {
    screen.key("Tab");
    order.push(screen.focus().unwrap());
  }
  assert_eq!(order, ["short-0", "long-why", "long-0", "long-1"]);
  screen.key("Shift+Tab");
  screen.key("Shift+Tab");
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("Try it once more."), "{}", screen.texts());
}

#[test]
fn parts_the_buttons_of_the_chat_can_be_pressed() {
  let pressed = Pressed::default();
  let adds = pressed.clone();
  let mut screen = Screen::of((700, 400), move |ctx| {
    let does = |what: &'static str| {
      let does = adds.adds(what);
      move || does()
    };
    let help = |label: &'static str, id: &'static str| {
      let does = does(id);
      quiet(label).id(id).on_click(move |_| does())
    };
    let end = does("end");
    let words = Words::of(ctx);
    Column::new()
      .child(changes_line(
        &words,
        "changes",
        1,
        Lines { added: 1, removed: 0 },
        does("changes"),
      ))
      .child(way_to_the_end("end", end))
      .child(fold(&words, "earlier", Fold::Earlier { hidden: 10 }, does("earlier")))
      .child(failed(
        ctx,
        "Codex is signed out.",
        [help("Sign in", "sign-in"), help("Try again", "again")],
      ))
      .child(stopped(
        ctx,
        "stopped",
        "You stopped Codex here.",
        [help("Try again", "again-stopped")],
      ))
      .child(refused(ctx, "close", "Only pictures can be sent.", does("close")))
      .into()
  });
  assert_eq!(screen.label("changes"), "1 file changed");
  let ids = [
    "changes",
    "end",
    "earlier",
    "sign-in",
    "again",
    "again-stopped",
    "close",
  ];
  for id in ids {
    screen.click(id);
    assert_eq!(pressed.take(), [id]);
  }
  screen.leave();
  let mut reached = Vec::new();
  for _ in ids {
    screen.key("Tab");
    screen.key("Enter");
    reached.extend(pressed.take());
  }
  reached.sort_unstable();
  let mut all = ids.map(str::to_owned).to_vec();
  all.sort_unstable();
  assert_eq!(reached, all);
}

#[test]
fn parts_say_from_which_chat_one_goes_on() {
  const LONG: &str = "Last CSV row missing in the timetable of the winter ferries";
  let pressed = Pressed::default();
  let opens: Arc<dyn Fn() + Send + Sync> = {
    let does = pressed.adds("opens");
    Arc::new(move || does())
  };
  let mut screen = Screen::of((400, 200), move |ctx| {
    let mut from = |id: &str, chat: &str, on_open| goes_on_from(ctx, id, chat, on_open);
    Column::new()
      .width(300.0)
      .spacing(Space::Md)
      .child(from("there", "Ferry times", Some(opens.clone())))
      .child(from("gone", "Ferry\u{202e}times", None))
      .child(from("long", LONG, Some(opens.clone())))
      .into()
  });
  let (line, link) = (screen.bounds("there"), screen.bounds("there-chat"));
  assert_eq!((line.height, link.height), (20.0, 16.0));
  let split = symbols(&mut screen, "there")[0];
  assert_eq!((split.left, split.size), (0.0, 14.0));
  assert_eq!(split.color, Shade::Soft.value(Theme::Dark));
  assert_eq!(screen.label("there"), "Goes on from Ferry times");
  assert_eq!(screen.said("there-chat", "a11y_role").as_deref(), Some("link"));
  screen.click("there-chat");
  screen.leave();
  screen.key("Tab");
  screen.key("Enter");
  assert_eq!(pressed.take().len(), 2);

  assert!(!screen.is_there("gone-chat"));
  assert_eq!(screen.label("gone"), r"Goes on from Ferry\u{202E}times");
  assert!(screen.sticks_out_of("long").is_empty());
  screen.hover("long-chat");
  screen.wait(REST);
  assert!(screen.shows(LONG), "{}", screen.texts());
}

#[test]
fn parts_of_strangers_hide_nothing() {
  const NAME: &str = "1 of 1 · invoice\u{202e}gpj.exe";
  const SHOWN: &str = r"1 of 1 · invoice\u{202E}gpj.exe";
  let _alone = alone();
  let mut screen = Screen::of((700, 800), move |ctx| {
    let answer = Answer {
      question: "Which\u{202e}one?".to_owned(),
      said: Some("This\u{200b}one".to_owned()),
    };
    let asked = PlanStep {
      words: "Run\u{202e}tests".to_owned(),
      state: PlanState::ToCome,
    };
    let left_out = Answer {
      question: "And this?".to_owned(),
      said: None,
    };
    let attached = Attached {
      id: "attached".into(),
      image: image(TIMETABLE),
      label: NAME.to_owned(),
      is_refused: false,
      is_being_prepared: false,
      on_open: Arc::new(|| {}),
      on_remove: Arc::new(|| {}),
    };
    let in_chat = Picture {
      label: NAME.to_owned(),
      ..picture("in-chat", Whose::Yours, Got::There(image(TIMETABLE)))
    };
    let open = OpenPicture {
      id: "open".into(),
      label: NAME.to_owned(),
      got: Got::There(image(TIMETABLE)),
      on_beside: Arc::new(|| {}),
    };
    let words = Words::of(ctx);
    Column::new()
      .child(answers(&words, &[answer, left_out]))
      .child(plan::step(&words, &asked))
      .child(byline("Ollama", "qwen\u{202e}3"))
      .child(refused(ctx, "close", "invoice\u{202e}fdp.exe was left out.", || {}))
      .child(attached)
      .child(in_chat)
      .child(Row::new().height(200.0).child(open))
      .into()
  });
  screen.settle();
  let texts = screen.texts();
  assert!(!texts.contains(['\u{202e}', '\u{200b}']), "{texts:?}");
  assert!(texts.contains("And this? Not answered"), "{texts}");
  for id in ["attached", "in-chat", "open-pixels"] {
    assert_eq!(screen.label(id), SHOWN, "{id}");
  }
  assert_eq!(screen.label("attached-remove"), format!("Remove {SHOWN}"));
  assert_eq!(times(&mut screen, SHOWN), 0);
  screen.hover("attached");
  screen.wait(REST);
  assert_eq!(times(&mut screen, SHOWN), 1);
}

struct Asked {
  screen: Screen,
  pressed: Pressed,
  shown: Signal<Question>,
}

fn plain_choice(name: &str) -> Choice {
  Choice {
    name: name.to_owned(),
    note: None,
  }
}

fn question(pressed: &Pressed) -> Question {
  let pressed = pressed.clone();
  Question {
    placeholder: None,
    id: "question".into(),
    agent: "Codex".to_owned(),
    asked_by: None,
    waiting_behind: 0,
    asks: "Which cases should the tests cover?".to_owned(),
    choices: ["One blank line", "Several at the end", "Only spaces"]
      .map(plain_choice)
      .into(),
    takes_several: false,
    chosen: Vec::new(),
    own_words: Signal::new(String::new()),
    place: None,
    is_busy: false,
    refused: None,
    on_press: Arc::new(move |press| pressed.add(&format!("{press:?}"))),
    begins: None,
  }
}

fn ask(size: (u32, u32), change: impl FnOnce(&mut Question)) -> Asked {
  let pressed = Pressed::default();
  let mut question = question(&pressed);
  change(&mut question);
  let shown = Signal::new(question);
  let drawn = shown.clone();
  let screen = Screen::of(size, move |_| {
    Column::new()
      .padding(Space::Lg)
      .child(quiet("Before").id("outside").on_click(|_| {}))
      .child(drawn.get())
      .into()
  });
  Asked { screen, pressed, shown }
}

#[test]
fn parts_a_question_is_as_high_as_drawn() {
  let noted = |name: &str| Choice {
    name: name.to_owned(),
    note: Some("Every fix since 1.4 is listed there.".to_owned()),
  };
  let mut only = ask((688, 900), |question| {
    question.choices = ["CHANGELOG.md", "The release page", "Both"].map(noted).into();
  });
  let card = only.screen.bounds("question");
  assert_eq!(card.width, 656.0);
  assert_eq!(card.height, 269.0);
  let mut helper = ask((688, 900), |question| {
    question.choices = Arc::default();
    question.asked_by = Some("tests · DeepSeek".to_owned());
    question.place = Some((3, 3));
  });
  let height = helper.screen.bounds("question").height;
  assert_eq!(height, 89.0);
  assert!(says(&helper.screen, "question").contains("tests · DeepSeek Which cases"));
  helper.shown.update(|question| question.waiting_behind = 2);
  helper.screen.settle();
  assert_eq!(says(&helper.screen, "more-wait"), "2 more wait");
}

#[test]
fn parts_the_symbol_of_an_agent_without_a_logo_is_quiet() {
  let mut asked = ask((688, 900), |question| question.agent = "OpenRouter".to_owned());
  let symbols = symbols(&mut asked.screen, "question");
  let agent = symbols.iter().find(|symbol| symbol.size == 14.0).unwrap();
  assert_eq!((agent.left, agent.top), (17.0, 15.0));
  assert_eq!(agent.color, Shade::Soft.value(Theme::Dark));
}

#[test]
fn parts_the_chosen_circle_has_a_dot_half_as_wide() {
  let mut asked = ask((688, 900), |question| question.chosen = vec![1]);
  let screen = &mut asked.screen;
  for theme in THEMES {
    screen.theme.set(theme);
    screen.settle();
    let mut dots = Vec::new();
    for at in 0..3 {
      let id = format!("question-choice-{at}");
      let circle = symbols(screen, &id)[0];
      let shade = if at == 1 { Shade::Text } else { Shade::Soft };
      assert_eq!((circle.size, circle.color), (16.0, shade.value(theme)), "{at}");
      for quad in inside(screen, &id) {
        if let QuadContent::Rect { color, .. } = quad.content
          && color == Shade::Text.value(theme)
        {
          let corner = quad.border_radius.map(|corner| corner.top_left).unwrap_or_default();
          assert!(corner >= quad.width / 2.0 && quad.width == quad.height, "it is round");
          dots.push((
            at,
            circle.left + circle.size / 2.0,
            quad.x + quad.width / 2.0,
            quad.width,
          ));
        }
      }
    }
    let [(1, middle_of_circle, middle, width)] = dots[..] else {
      panic!("{dots:?}");
    };
    let circle = 16.0 * 22.0 / 24.0;
    assert!(
      (middle - middle_of_circle).abs() < 0.1 && (width - circle / 2.0).abs() < 0.1,
      "{dots:?}"
    );
  }
  asked.shown.update(|question| question.takes_several = true);
  asked.screen.settle();
  let shade = Shade::Text.value(THEMES[1]);
  let is_dot = |quad: &Quad| matches!(quad.content, QuadContent::Rect { color, .. } if color == shade);
  assert!(!inside(&mut asked.screen, "question-choice-1").iter().any(is_dot));
}

#[test]
fn parts_a_question_is_answered_with_the_keys() {
  let mut asked = ask((700, 800), |_| {});
  let screen = &mut asked.screen;
  assert_eq!(screen.focus(), None);
  screen.click("outside");
  while screen.focus().as_deref() != Some("question-choice-0") {
    screen.key("Tab");
    assert_ne!(screen.focus().as_deref(), Some("question-answer"));
  }
  screen.key("Down");
  assert_eq!(screen.focus().as_deref(), Some("question-choice-1"));
  screen.key("Space");
  assert_eq!(asked.pressed.take(), ["Choice(1)"]);
  screen.key("Down");
  screen.key("Enter");
  assert_eq!(asked.pressed.take(), ["Choice(2)"]);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("question-words"));
  screen.key("Tab");
  assert_ne!(
    screen.focus().as_deref(),
    Some("question-answer"),
    "nothing is chosen yet"
  );
  asked.shown.update(|question| question.chosen = vec![2]);
  screen.settle();
  assert_eq!(
    screen.said("question-choice-2", "a11y_checked").as_deref(),
    Some("true")
  );
  screen.click("question-answer");
  assert_eq!(asked.pressed.take(), ["Answer"]);
  screen.click("question-words");
  screen.write("Neither");
  screen.key("Enter");
  assert_eq!(screen.value("question-words"), "Neither\n");
  assert_eq!(asked.pressed.take(), [""; 0]);
}

#[test]
fn parts_escape_closes_a_question_only_from_within() {
  let mut asked = ask((700, 800), |_| {});
  let screen = &mut asked.screen;
  screen.click("outside");
  screen.key("Esc");
  assert_eq!(asked.pressed.take(), [""; 0]);
  screen.click("question-words");
  screen.hold("Esc", 3);
  assert_eq!(asked.pressed.take(), ["Close"]);
  screen.click("question-close");
  assert_eq!(asked.pressed.take(), ["Close"]);
}

#[test]
fn parts_a_question_among_several_can_be_skipped_until_it_is_answered() {
  let mut asked = ask((700, 800), |question| question.place = Some((1, 3)));
  let screen = &mut asked.screen;
  assert!(says(screen, "question").contains("1 of 3"));
  assert_eq!(says(screen, "question-answer"), "Next");
  screen.click("question-answer");
  screen.click("question-before");
  assert_eq!(asked.pressed.take(), [""; 0]);
  screen.click("question-skip");
  screen.click("question-after");
  assert_eq!(asked.pressed.take(), ["Skip", "After"]);
  screen.click("question-words");
  let renders = screen.renders(|screen| screen.write("Only"));
  assert!(!renders.contains_key("Card"), "{renders:?}");
  screen.click("question-skip");
  assert_eq!(asked.pressed.take(), [""; 0]);
  screen.click("question-answer");
  assert_eq!(asked.pressed.take(), ["Answer"]);
  asked.shown.update(|question| {
    question.place = Some((3, 3));
    question.takes_several = true;
  });
  screen.settle();
  assert_eq!(says(screen, "question-answer"), "Answer");
  assert!(screen.shows("Choose all that fit."));
  assert_eq!(
    screen.said("question-choice-0", "a11y_role").as_deref(),
    Some("checkbox")
  );
  screen.click("question-after");
  screen.click("question-before");
  assert_eq!(asked.pressed.take(), ["Before"]);
}

#[test]
fn parts_a_question_that_is_sent_or_refused_keeps_what_was_answered() {
  let mut asked = ask((700, 800), |question| {
    question.chosen = vec![0];
    question.own_words = Signal::new("And commas".to_owned());
    question.is_busy = true;
  });
  let screen = &mut asked.screen;
  for id in [
    "question-choice-1",
    "question-answer",
    "question-close",
    "question-words",
  ] {
    screen.click(id);
  }
  screen.write("!");
  screen.key("Esc");
  assert_eq!(asked.pressed.take(), [""; 0]);
  asked.shown.update(|question| {
    question.is_busy = false;
    question.refused = Some("The runner, which does the work, has stopped.".to_owned());
  });
  screen.settle();
  assert!(screen.shows("has stopped."));
  assert_eq!(screen.value("question-words"), "And commas");
  screen.click("question-answer");
  assert_eq!(asked.pressed.take(), ["Answer"]);
}

#[test]
fn parts_the_keyboard_goes_on_with_the_next_question() {
  let mut asked = ask((700, 800), |question| question.place = Some((1, 4)));
  let turn_to = |asked: &mut Asked, at: usize| {
    asked.shown.update(|question| {
      question.asks = format!("Question {at}");
      question.place = Some((at, 4));
      question.chosen = vec![0];
      question.own_words = Signal::new(String::new());
    });
    asked.screen.settle();
    asked.screen.focus()
  };
  let tab_to = |asked: &mut Asked, id: &str| {
    while asked.screen.focus().as_deref() != Some(id) {
      asked.screen.key("Tab");
    }
  };
  asked.screen.click("outside");
  assert_eq!(turn_to(&mut asked, 1).as_deref(), Some("outside"));
  tab_to(&mut asked, "question-answer");
  assert_eq!(turn_to(&mut asked, 2).as_deref(), Some("question-choice-0"));
  asked.screen.click("outside");
  tab_to(&mut asked, "question-after");
  let leafs_on = turn_to(&mut asked, 3);
  assert_eq!(leafs_on.as_deref(), Some("question-after"));
  let is_at_the_end = turn_to(&mut asked, 4);
  assert_eq!(is_at_the_end.as_deref(), Some("question-choice-0"));
}

#[test]
fn parts_a_double_click_answers_only_one_question() {
  let mut asked = ask((700, 800), |question| {
    question.choices = [plain_choice("One blank line")].into();
    (question.chosen, question.place) = (vec![0], Some((1, 2)));
  });
  let answer = asked.screen.bounds("question-answer");
  let (x, y) = (answer.x + answer.width / 2.0, answer.y + answer.height / 2.0);
  let press = |asked: &mut Asked| {
    asked.screen.click_at(x, y, MouseButton::Left, 1);
    asked.screen.settle();
    asked.pressed.take()
  };
  assert_eq!(press(&mut asked), ["Answer"]);
  asked.shown.update(|question| {
    question.choices = ["One", "Two", "Three", "Four", "Five"].map(plain_choice).into();
    (question.chosen, question.place) = (Vec::new(), Some((2, 2)));
    question.own_words = Signal::new(String::new());
  });
  asked.screen.settle();
  assert_eq!(press(&mut asked), [""; 0]);
  asked.screen.wait(DOUBLE);
  let chosen = press(&mut asked);
  assert!(chosen.len() == 1 && chosen[0].starts_with("Choice"), "{chosen:?}");
}

#[test]
fn parts_a_double_click_goes_on_by_one_question_and_leafs_on_by_two() {
  for (button, has_answer, heard) in [("skip", false, 1), ("answer", true, 1), ("after", false, 2)] {
    let mut asked = ask((700, 800), |question| question.place = Some((1, 4)));
    let (pressed, shown) = (asked.pressed.clone(), asked.shown.clone());
    asked.shown.update(move |question| {
      question.chosen = if has_answer { vec![0] } else { Vec::new() };
      question.on_press = Arc::new(move |press| {
        pressed.add(&format!("{press:?}"));
        shown.update(|question| {
          question.place = question.place.map(|(at, of)| (at + 1, of));
          question.own_words = Signal::new(String::new());
        });
      });
    });
    asked.screen.settle();
    let button = format!("question-{button}");
    for _ in 0..2 {
      asked.screen.click(&button);
      asked.screen.settle();
    }
    assert_eq!(asked.pressed.take().len(), heard, "{button}");
    asked.screen.wait(DOUBLE);
    asked.screen.click(&button);
    assert_eq!(asked.pressed.take().len(), 1, "{button}");
  }
}

#[test]
fn parts_a_held_key_answers_only_one_question() {
  let mut asked = ask((700, 800), |question| {
    question.place = Some((1, 3));
    question.chosen = vec![0];
  });
  let pressed = asked.pressed.clone();
  let shown = asked.shown.clone();
  asked.shown.update(move |question| {
    question.on_press = Arc::new(move |press| {
      pressed.add(&format!("{press:?}"));
      shown.update(|question| {
        question.place = question.place.map(|(at, of)| (at + 1, of));
        question.own_words = Signal::new(String::new());
      });
    });
  });
  asked.screen.settle();
  asked.screen.click("outside");
  while asked.screen.focus().as_deref() != Some("question-answer") {
    asked.screen.key("Tab");
  }
  asked.screen.hold("Enter", 4);
  assert_eq!(asked.pressed.take(), ["Answer"]);
}

#[test]
fn parts_a_long_question_takes_half_of_the_window() {
  let words = |letters: usize| "The import finds rows of two years. ".repeat(letters / 36 + 1)[..letters].to_owned();
  let mut asked = ask((900, 600), |question| {
    question.asks = words(2000);
    question.choices = (0..4)
      .map(|_| Choice {
        name: words(80),
        note: Some(words(1000)),
      })
      .collect();
    question.place = Some((2, 3));
  });
  let screen = &mut asked.screen;
  screen.settle();
  assert_eq!(screen.bounds("question").height, 300.0);
  let out = screen.sticks_out_of("question");
  assert!(out.is_empty(), "{out:#?}");
  let stays = [
    "question-before",
    "question-after",
    "question-close",
    "question-words",
    "question-skip",
    "question-answer",
  ];
  let places = stays.map(|id| screen.bounds(id));
  screen.picture("parts-long-question");
  assert!(!screen.in_view("question-choice-3"));
  screen.scroll("question-body", 10_000.0);
  screen.settle();
  assert!(screen.in_view("question-choice-3"));
  assert_eq!(stays.map(|id| screen.bounds(id)), places);
  screen.picture("parts-long-question-end");
  screen.click("question-choice-3");
  screen.click("question-close");
  assert_eq!(asked.pressed.take(), ["Choice(3)", "Close"]);
  asked
    .shown
    .update(|question| question.own_words = Signal::new(String::new()));
  screen.settle();
  assert!(
    !screen.in_view("question-choice-3"),
    "the next one begins at its beginning"
  );
  screen.resize(900, 900);
  screen.settle();
  assert_eq!(screen.bounds("question").height, 450.0);
}

#[test]
fn parts_a_long_question_scrolls_with_the_wheel_held_down_and_stays_unanswered() {
  let mut asked = ask((900, 600), |question| {
    question.asks = "The import finds rows of two years. ".repeat(80);
  });
  let screen = &mut asked.screen;
  screen.settle();
  screen.click("question-words");
  screen.drag_wheel("question-body", (0.0, 200.0));
  assert!(screen.in_view("question-choice-2"));
  screen.press_wheel("question-choice-2");
  screen.pull(0.0, -60.0);
  assert!(screen.is_pulled());
  screen.key("Esc");
  assert!(!screen.is_pulled());
  screen.release_wheel();
  screen.settle();
  assert_eq!(asked.pressed.take(), [""; 0], "Esc has only ended the scrolling");
  let screen = &mut asked.screen;
  assert_eq!(screen.focus().as_deref(), Some("question-words"));
  screen.key("Esc");
  assert_eq!(asked.pressed.take(), ["Close"]);
}

#[test]
fn parts_a_long_question_is_read_and_answered_with_the_keys() {
  let long = "The import finds rows of two years. ".repeat(50);
  let mut asked = ask((900, 600), |question| {
    question.asks = long.clone();
    question.choices = (0..4)
      .map(|_| Choice {
        name: "One of them".to_owned(),
        note: Some(long[..1000].to_owned()),
      })
      .collect();
  });
  let screen = &mut asked.screen;
  screen.settle();
  screen.click("outside");
  while screen.focus().as_deref() != Some("question-choice-0") {
    screen.key("Tab");
    assert_ne!(screen.focus().as_deref(), Some("question-words"));
  }
  for at in 1..4 {
    screen.key("Down");
    screen.settle();
    assert_eq!(screen.focus(), Some(format!("question-choice-{at}")));
    let (body, choice) = (
      screen.bounds("question-body"),
      screen.bounds(&format!("question-choice-{at}")),
    );
    assert!(
      choice.y < body.y + body.height && choice.y + choice.height > body.y,
      "{at}"
    );
  }
  screen.key("Shift+Tab");
  while screen.focus().as_deref() != Some("question-body") {
    screen.key("Shift+Tab");
    assert_ne!(screen.focus().as_deref(), Some("outside"));
  }
  screen.key("Home");
  screen.settle();
  let first = screen.bounds("question-choice-0").y;
  screen.key("PageDown");
  screen.settle();
  assert!(screen.bounds("question-choice-0").y < first);
}

fn asks(question: &str, options: &[&str], several: bool) -> question::Choice {
  let options = options.iter().map(|label| ChoiceOption {
    label: (*label).to_owned(),
    description: String::new(),
  });
  question::Choice {
    question: question.to_owned(),
    options: options.collect(),
    several,
  }
}

fn three_questions() -> Round {
  Round::new(&[
    asks("Which one?", &["Skip it", "Stop there"], false),
    asks("Which ones?", &["Between two rows", "At the end", "Only spaces"], true),
    asks("What is it called?", &[], false),
  ])
}

fn shown(round: &Round) -> Question {
  round.question("question", "Codex", Arc::new(|_| {}))
}

fn writes(round: &Round, words: &str) {
  shown(round).own_words.set(words.to_owned());
}

fn picked(labels: &[&str], words: Option<&str>) -> Picked {
  Picked {
    labels: labels.iter().map(|label| (*label).to_owned()).collect(),
    words: words.map(str::to_owned),
  }
}

#[test]
fn parts_a_round_leads_from_the_first_question_to_the_answers() {
  let mut round = three_questions();
  let first = shown(&round);
  assert_eq!(
    (first.place, first.takes_several, &*first.asks),
    (Some((1, 3)), false, "Which one?")
  );
  assert!(first.chosen.is_empty());
  assert_eq!(round.press(Press::Choice(1)), None);
  assert_eq!(round.press(Press::Choice(0)), None);
  assert_eq!(shown(&round).chosen, [0], "one takes the place of the other");
  assert_eq!(round.press(Press::Answer), None);

  let second = shown(&round);
  assert_eq!((second.place, second.takes_several), (Some((2, 3)), true));
  assert_ne!(second.own_words.id(), first.own_words.id());
  for choice in [2, 0, 1, 2] {
    assert_eq!(round.press(Press::Choice(choice)), None);
  }
  assert_eq!(shown(&round).chosen, [0, 1], "a second press takes it away");
  writes(&round, " And a line with only commas\n");
  assert_eq!(round.press(Press::Answer), None);

  let last = shown(&round);
  assert_eq!((last.place, last.choices.len()), (Some((3, 3)), 0));
  writes(&round, "import.log");
  let answered = End::Answered(vec![
    picked(&["Skip it"], None),
    picked(&["Between two rows", "At the end"], Some("And a line with only commas")),
    picked(&[], Some("import.log")),
  ]);
  assert_eq!(round.press(Press::Answer), Some(answered.clone()));
  assert_eq!(shown(&round).place, Some((3, 3)));
  assert_eq!(round.press(Press::Answer), Some(answered), "it did not arrive");
}

#[test]
fn parts_a_round_goes_on_only_with_an_answer_and_skips_only_without_one() {
  let mut round = three_questions();
  writes(&round, " \n");
  assert_eq!(round.press(Press::Answer), None);
  assert_eq!(shown(&round).place, Some((1, 3)), "spaces are no answer");
  writes(&round, "Ask me then");
  assert_eq!(round.press(Press::Skip), None);
  assert_eq!(shown(&round).place, Some((1, 3)), "there is something to lose");
  assert_eq!(round.press(Press::Answer), None);
  assert_eq!(round.press(Press::Choice(1)), None);
  assert_eq!(round.press(Press::Skip), None);
  assert_eq!(shown(&round).place, Some((2, 3)));
  assert_eq!(round.press(Press::Choice(1)), None);
  assert_eq!(round.press(Press::Skip), None);
  assert_eq!(shown(&round).place, Some((3, 3)));
  assert_eq!(round.press(Press::Answer), None);
  let end = round.press(Press::Skip);
  let others = vec![picked(&[], Some("Ask me then")), Picked::default(), Picked::default()];
  assert_eq!(end, Some(End::Answered(others)));
}

#[test]
fn parts_a_round_keeps_what_was_answered_while_one_goes_back_and_forth() {
  let mut round = three_questions();
  assert_eq!(round.press(Press::Before), None);
  assert_eq!(shown(&round).place, Some((1, 3)));
  assert_eq!(round.press(Press::Choice(0)), None);
  writes(&round, "But say so");
  for at in [2, 3, 3] {
    assert_eq!(round.press(Press::After), None);
    assert_eq!(shown(&round).place, Some((at, 3)));
    assert!(shown(&round).chosen.is_empty());
  }
  assert_eq!(round.press(Press::Before), None);
  assert_eq!(round.press(Press::Before), None);
  let first = shown(&round);
  assert_eq!(first.chosen, [0]);
  assert_eq!(first.own_words.get_untracked(), "But say so");
  for _ in 0..2 {
    assert_eq!(round.press(Press::After), None);
  }
  writes(&round, "import.log");
  let answered = vec![
    picked(&["Skip it"], Some("But say so")),
    Picked::default(),
    picked(&[], Some("import.log")),
  ];
  assert_eq!(round.press(Press::Answer), Some(End::Answered(answered)));
}

#[test]
fn parts_a_round_can_have_only_one_question_and_can_be_closed() {
  let mut round = Round::new(&[asks("Which one?", &["Skip it", "Stop there"], false)]);
  assert_eq!(shown(&round).place, None);
  assert_eq!(round.press(Press::After), None);
  assert_eq!(round.press(Press::Choice(1)), None);
  let answered = vec![picked(&["Stop there"], None)];
  assert_eq!(round.press(Press::Answer), Some(End::Answered(answered)));
  assert_eq!(round.press(Press::Close), Some(End::Closed));
  assert_eq!(three_questions().press(Press::Close), Some(End::Closed));
}

#[test]
fn parts_an_answer_says_what_was_chosen_and_written() {
  for (picked, said) in [
    (picked(&["At the end"], None), Some("At the end")),
    (
      picked(&["Between two rows", "At the end"], Some("And commas")),
      Some("Between two rows · At the end\nAnd commas"),
    ),
    (picked(&[], Some("Neither\nof them")), Some("Neither\nof them")),
    (picked(&[], Some(" ")), None),
    (Picked::default(), None),
  ] {
    let answer = Answer::of("Which ones?", &picked);
    assert_eq!(answer.said.as_deref(), said);
  }
}

#[test]
fn parts_a_card_shows_what_its_round_says() {
  let round = Signal::new(three_questions());
  let ends = Signal::new(Vec::new());
  let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
    let (round, ends) = (round.clone(), ends.clone());
    Arc::new(move |press| round.update(|round| ends.update(|ends| ends.extend(round.press(press)))))
  };
  let mut screen = Screen::of((700, 800), move |_| {
    round
      .with(|round| round.question("question", "Codex", on_press.clone()))
      .into()
  });
  screen.click("question-choice-0");
  screen.click("question-choice-1");
  assert_eq!(
    screen.said("question-choice-0", "a11y_checked").as_deref(),
    Some("false")
  );
  assert_eq!(
    screen.said("question-choice-1", "a11y_checked").as_deref(),
    Some("true")
  );
  screen.click("question-answer");
  screen.settle();
  assert!(says(&screen, "question").contains("2 of 3"));
  screen.click("question-words");
  screen.write("Only commas");
  screen.click("question-answer");
  screen.settle();
  assert_eq!(screen.value("question-words"), "");
  screen.click("question-before");
  screen.settle();
  assert_eq!(screen.value("question-words"), "Only commas");
  screen.click("question-after");
  screen.settle();
  screen.click("question-skip");
  let answered = vec![
    picked(&["Stop there"], None),
    picked(&[], Some("Only commas")),
    Picked::default(),
  ];
  assert_eq!(ends.get_untracked(), [End::Answered(answered)]);
}

/// lurq keeps the pictures of all windows in one place, and these tests count what is in it.
pub fn alone() -> MutexGuard<'static, ()> {
  static ONE: Mutex<()> = Mutex::new(());
  ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn image(bytes: &[u8]) -> Image {
  Image {
    media_type: "image/png".to_owned(),
    bytes: bytes.into(),
  }
}

fn checksum(parts: [&[u8]; 2]) -> u32 {
  let mut sum = u32::MAX;
  for byte in parts.into_iter().flatten() {
    sum ^= u32::from(*byte);
    for _ in 0..8 {
      sum = (sum >> 1) ^ (0xEDB8_8320 & (sum & 1).wrapping_neg());
    }
  }
  !sum
}

/// Black and white, one bit for a pixel and nothing packed: what is in it does not matter here, only its size.
pub fn drawn(width: u32, height: u32, shade: u8) -> Vec<u8> {
  let row = 1 + width.div_ceil(8) as usize;
  let mut lines = vec![shade; row * height as usize];
  lines.iter_mut().step_by(row).for_each(|filter| *filter = 0);
  let mut packed = vec![0x78, 0x01];
  let blocks = lines.chunks(0xFFFF).count();
  for (at, block) in lines.chunks(0xFFFF).enumerate() {
    let long = block.len() as u16;
    packed.push(u8::from(at + 1 == blocks));
    packed.extend(long.to_le_bytes());
    packed.extend((!long).to_le_bytes());
    packed.extend(block);
  }
  let (one, two) = lines.iter().fold((1_u32, 0_u32), |(one, two), byte| {
    let one = (one + u32::from(*byte)) % 65_521;
    (one, (two + one) % 65_521)
  });
  packed.extend((two << 16 | one).to_be_bytes());
  let mut header = [width.to_be_bytes(), height.to_be_bytes()].concat();
  header.extend([1, 0, 0, 0, 0]);
  let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
  for (name, data) in [(b"IHDR", header), (b"IDAT", packed), (b"IEND", Vec::new())] {
    png.extend((data.len() as u32).to_be_bytes());
    png.extend(name);
    png.extend(&data);
    png.extend(checksum([name, &data]).to_be_bytes());
  }
  png
}

fn picture(id: &str, whose: Whose, got: Got) -> Picture {
  Picture {
    id: id.into(),
    label: "Picture 1 of 1".to_owned(),
    got,
    whose,
    on_open: Arc::new(|| {}),
  }
}

fn pictures(size: (u32, u32), pictures: Vec<Picture>) -> Screen {
  Screen::of(size, move |_| {
    Column::new()
      .width(size.0 as f32)
      .id("pictures")
      .with_children(pictures.iter().cloned().map(Element::from))
      .into()
  })
}

#[test]
fn parts_a_picture_that_cannot_be_read_says_so() {
  let _alone = alone();
  let broken = image(b"\x89PNG\r\n\x1a\nbut nothing more");
  let mut screen = pictures(
    (600, 400),
    vec![
      picture("broken", Whose::Tool, Got::There(broken)),
      picture("never", Whose::Yours, Got::Never),
      picture("waits", Whose::Yours, Got::NotYet),
    ],
  );
  screen.settle();
  for id in ["broken", "never"] {
    assert_eq!(says(&screen, id), "This picture can’t be shown");
    let bounds = screen.bounds(id);
    assert_eq!((bounds.width, bounds.height), (240.0, 56.0));
  }
  let waits = screen.bounds("waits");
  assert_eq!((waits.width, waits.height), (160.0, 120.0));
}

#[test]
fn parts_a_huge_picture_is_made_smaller_beside_the_window() {
  let _alone = alone();
  let before = decoded_images().used_bytes();
  let huge = image(&drawn(8000, 6000, 0xA5));
  let mut screen = pictures((900, 600), vec![picture("huge", Whose::Tool, Got::There(huge))]);
  screen.turn();
  assert_eq!(
    screen.label("huge"),
    "The picture is on its way",
    "the window waits for it"
  );
  screen.until("it is read", |screen| {
    screen.said("huge", "a11y_role").as_deref() == Some("button")
  });
  let bounds = screen.bounds("huge");
  assert_eq!((bounds.width, bounds.height), (320.0, 240.0));
  let kept = decoded_images().used_bytes() - before;
  assert!(kept <= 640 * 480 * 4 + 4096, "{kept} bytes are kept");
}

#[test]
fn parts_a_hundred_pictures_do_not_fill_the_memory() {
  let _alone = alone();
  let before = decoded_images().used_bytes();
  let many = (0..100).map(|at| {
    let page = image(&drawn(1600, 1200, at));
    picture(&format!("picture-{at}"), Whose::Yours, Got::There(page))
  });
  let mut screen = pictures((900, 600), many.collect());
  screen.settle();
  for at in 0..100 {
    let id = format!("picture-{at}");
    assert_eq!(screen.said(&id, "a11y_role").as_deref(), Some("button"), "{id}");
    assert_eq!(screen.bounds(&id).width, 160.0);
  }
  let kept = decoded_images().used_bytes() - before;
  assert!(kept <= 100 * (320 * 240 * 4 + 4096), "{kept} bytes are kept");
}

#[test]
fn parts_pictures_have_their_room_whatever_their_form_is() {
  let _alone = alone();
  let there = |width, height| Got::There(image(&drawn(width, height, 0x3C)));
  let mut screen = pictures(
    (700, 2000),
    vec![
      picture("page", Whose::Tool, Got::There(image(TIMETABLE))),
      picture("printed", Whose::Yours, Got::There(image(PRINTED))),
      picture("tall", Whose::Tool, there(500, 9000)),
      picture("wide", Whose::Tool, there(6000, 1000)),
      picture("small", Whose::Tool, there(16, 16)),
      picture("low", Whose::Tool, there(1000, 40)),
    ],
  );
  screen.settle();
  for (id, width, height) in [
    ("page", 384.0, 240.0),
    ("printed", 90.0, 120.0),
    ("tall", 120.0, 240.0),
    ("wide", 700.0, 700.0 / 6.0),
    ("small", 120.0, 56.0),
    ("low", 336.0, 56.0),
  ] {
    let bounds = screen.bounds(id);
    assert!(
      (bounds.width - width).abs() < 0.5 && (bounds.height - height).abs() < 0.5,
      "{id}: {} x {}",
      bounds.width,
      bounds.height
    );
  }
  assert!(screen.sticks_out_of("pictures").is_empty());
  screen.picture("parts-pictures");
}

struct Alone;

impl Component for Alone {
  type Props = Picture;

  fn create(ctx: &mut Ctx) -> Self {
    ctx.provide(Keys::new(Dialogs::<Own>::default(), Signal::new(true)));
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().child(ctx.props::<Picture>().clone())
  }
}

fn shares_drawn_from_and_to(picture: Picture) -> ([f32; 2], [f32; 2]) {
  let mut app = App::new();
  theme::install(&mut app);
  i18n::install(&app, &[]);
  let mut tree = Tree::new();
  tree.resize(900, 600);
  tree.mount_root::<Alone>(&mut app, picture);
  // A tall one is read twice.
  for _ in 0..3 {
    tree.pass_headless(&mut app);
    wait_for_decoded_images(PATIENCE);
  }
  let quads = tree.painted_quads();
  let mut parts = quads.iter().filter_map(|quad| match &quad.content {
    QuadContent::Image { uv_min, uv_max, .. } => Some((*uv_min, *uv_max)),
    _ => None,
  });
  parts.next().expect("the picture is drawn")
}

#[test]
fn parts_a_picture_that_is_too_long_shows_its_beginning() {
  let _alone = alone();
  for (whose, (width, height), ends) in [
    (Whose::Tool, (1000, 40), [0.336, 1.0]),
    (Whose::Yours, (1000, 40), [0.336, 1.0]),
    (Whose::Tool, (1000, 80), [0.48, 1.0]),
    (Whose::Tool, (100, 900), [1.0, 240.0 / 900.0]),
    (Whose::Tool, (500, 9000), [1.0, 1.0 / 9.0]),
    (Whose::Tool, (16, 16), [1.0, 1.0]),
    (Whose::Tool, (600, 400), [1.0, 1.0]),
  ] {
    let shown = Got::There(image(&drawn(width, height, 0x3C)));
    let (from, to) = shares_drawn_from_and_to(picture("one", whose, shown));
    assert_eq!(from, [0.0, 0.0], "{width} x {height}");
    let is_near = to.iter().zip(ends).all(|(to, end)| (to - end).abs() < 0.005);
    assert!(is_near, "{width} x {height} is drawn up to {to:?}");
  }
}

#[test]
fn parts_pictures_have_their_edge_on_all_sides() {
  let _alone = alone();
  let mut screen = Screen::of((900, 700), |_| {
    let shown = || Got::There(image(TIMETABLE));
    let open = OpenPicture {
      id: "open".into(),
      label: "Picture 1 of 1".to_owned(),
      got: shown(),
      on_beside: Arc::new(|| {}),
    };
    let attached = Attached {
      id: "attached".into(),
      image: image(TIMETABLE),
      label: "timetable.jpg".to_owned(),
      is_refused: false,
      is_being_prepared: false,
      on_open: Arc::new(|| {}),
      on_remove: Arc::new(|| {}),
    };
    Column::new()
      .child(picture("tool", Whose::Tool, shown()))
      .child(picture("yours", Whose::Yours, shown()))
      .child(attached)
      .child(Row::new().height(200.0).child(open))
      .into()
  });
  for theme in THEMES {
    screen.theme.set(theme);
    screen.settle();
    let quads = screen.painted();
    for id in ["tool", "yours", "attached", "open-pixels"] {
      let bounds = screen.bounds(id);
      let there = quads
        .iter()
        .filter(|quad| (quad.x, quad.y, quad.width, quad.height) == (bounds.x, bounds.y, bounds.width, bounds.height));
      let above: Vec<_> = there
        .skip_while(|quad| !matches!(quad.content, QuadContent::Image { .. }))
        .collect();
      let edge = above.iter().find_map(|quad| quad.border).unwrap();
      for side in [edge.top, edge.right, edge.bottom, edge.left] {
        let side = side.map(|side| (side.width, side.color));
        assert_eq!(side, Some((1.0, Shade::Edge.value(theme))), "{id}, {theme:?}");
      }
      let is_first = matches!(above[0].content, QuadContent::Image { .. }) && above[0].border.is_none();
      assert!(is_first, "{id}: the picture lies below its edge");
    }
  }
}

#[test]
fn parts_an_attached_picture_opens_and_is_taken_away() {
  let _alone = alone();
  let pressed = Pressed::default();
  let (on_open, on_remove) = (pressed.adds("open"), pressed.adds("remove"));
  let is_being_prepared = Signal::new(false);
  let prepares = is_being_prepared.clone();
  let mut screen = Screen::of((400, 200), move |_| {
    Attached {
      id: "one".into(),
      image: image(TIMETABLE),
      label: "2 of 2 · timetable.jpg".to_owned(),
      is_refused: false,
      is_being_prepared: prepares.get(),
      on_open: on_open.clone(),
      on_remove: on_remove.clone(),
    }
    .into()
  });
  screen.settle();
  let (small, cross) = (screen.bounds("one"), screen.bounds("one-remove"));
  assert_eq!((small.width, small.height), (56.0, 56.0));
  assert_eq!(
    (cross.x - small.x, cross.y - small.y, cross.width, cross.height),
    (34.0, 4.0, 18.0, 18.0)
  );
  screen.click_at(small.x + 10.0, small.y + 40.0, MouseButton::Left, 1);
  assert_eq!(pressed.take(), ["open"]);
  screen.click("one-remove");
  assert_eq!(pressed.take(), ["remove"]);
  screen.leave();
  screen.wait(REST);
  assert_eq!(times(&mut screen, "2 of 2 · timetable.jpg"), 0);
  screen.hover("one");
  screen.wait(REST);
  assert_eq!(times(&mut screen, "2 of 2 · timetable.jpg"), 1);
  is_being_prepared.set(true);
  screen.settle();
  assert!(!screen.is_there("one-remove"));
  screen.click("one");
  assert_eq!(pressed.take(), [""; 0]);
}

#[test]
fn parts_the_controls_of_a_picture_lead_to_the_others() {
  let pressed = Pressed::default();
  let (on_before, on_after, on_close) = (pressed.adds("before"), pressed.adds("after"), pressed.adds("close"));
  let mut screen = Screen::of((400, 200), move |_| {
    let of = |id: &str, at, of| Controls {
      id: id.into(),
      at,
      of,
      on_before: on_before.clone(),
      on_after: on_after.clone(),
      on_close: on_close.clone(),
    };
    let named = |id: &str, controls: Controls| Row::new().child(Column::new().id(id).child(controls));
    Column::new()
      .child(named("last", of("two", 2, 2)))
      .child(named("alone", of("one", 1, 1)))
      .into()
  });
  assert_eq!(says(&screen, "last"), "2 of 2");
  assert_eq!(screen.bounds("last").height, 36.0);
  for (id, opacity) in [("two-before", 1.0), ("two-after", NOT_NOW), ("two-close", 1.0)] {
    let symbol = symbols(&mut screen, id)[0];
    let is = (symbol.color, symbol.opacity);
    assert_eq!(is, (Shade::Text.value(Theme::Dark), opacity), "{id}");
  }
  for id in ["two-before", "two-after", "two-close"] {
    screen.click(id);
  }
  assert_eq!(pressed.take(), ["before", "close"]);
  assert!(!screen.is_there("one-before") && !screen.is_there("one-after"));
  assert_eq!(says(&screen, "alone"), "");
}

#[test]
fn parts_an_open_picture_is_whole_and_shown_in_its_own_size_by_a_click() {
  let _alone = alone();
  let pressed = Pressed::default();
  let on_beside = pressed.adds("beside");
  let shown = Signal::new(image(&drawn(2400, 1200, 0x55)));
  let drawn_image = shown.clone();
  let mut screen = Screen::of((800, 600), move |_| {
    OpenPicture {
      id: "open".into(),
      label: "Picture 1 of 1".to_owned(),
      got: Got::There(drawn_image.get()),
      on_beside: on_beside.clone(),
    }
    .into()
  });
  screen.settle();
  let whole = screen.bounds("open-pixels");
  assert_eq!(
    (whole.x, whole.y, whole.width, whole.height),
    (0.0, 100.0, 800.0, 400.0)
  );
  screen.click_at(780.0, 480.0, MouseButton::Left, 1);
  screen.settle();
  let large = screen.bounds("open-pixels");
  assert_eq!((large.width, large.height), (2400.0, 1200.0));
  assert_eq!((large.x, large.y), (-1600.0, -600.0), "what was pressed is in sight");
  screen.scroll("open", -200.0);
  screen.settle();
  assert!(screen.bounds("open-pixels").y > large.y);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("open-pixels"));
  let before = screen.bounds("open-pixels").y;
  screen.key("Up");
  screen.settle();
  assert!(screen.bounds("open-pixels").y > before);
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.bounds("open-pixels").width, 800.0);
  assert_eq!(pressed.take(), [""; 0]);
  screen.click_at(400.0, 50.0, MouseButton::Left, 1);
  assert_eq!(pressed.take(), ["beside"]);
  shown.set(image(&drawn(120, 80, 0x55)));
  screen.settle();
  let small = screen.bounds("open-pixels");
  assert_eq!((small.width, small.height), (120.0, 80.0));
  screen.click("open-pixels");
  screen.settle();
  assert_eq!(screen.bounds("open-pixels").width, 120.0);
  assert_eq!(pressed.take(), [""; 0]);
}

#[test]
fn parts_show_where_the_focus_is() {
  let _alone = alone();
  let (pressed, is_open) = (Pressed::default(), Signal::new(false));
  let mut screen = folding(&pressed, &is_open);
  screen.key("Tab");
  screen.picture("parts-focus-line");
  screen.key("Tab");
  screen.picture("parts-focus-link");
  let mut asked = ask((700, 400), |question| question.place = Some((2, 3)));
  while asked.screen.focus().as_deref() != Some("question-choice-0") {
    asked.screen.key("Tab");
  }
  asked.screen.picture("parts-focus-choice");
}

#[test]
fn parts_a_path_in_a_notice_breaks_only_behind_a_folder() {
  let part_of_a_long_one = r"E:\northwind-ferries-";
  for path in [
    r"E:\projects\simpleharness\.agent\worktrees\trial-rest-2\target\gone.",
    r"E:\northwind-ferries-timetables-2026\winter\checked-by-hand\gone.",
  ] {
    let text = format!("The folder of this project is no longer there: {path} Put it back.");
    let whole: String = text.split_whitespace().collect();
    let begins = whole.find(path).unwrap();
    let mut breaks = 0;
    for width in (260..700).step_by(10) {
      let says = text.clone();
      let screen = Screen::of((width, 300), move |ctx| {
        Element::from(Column::new().child(refused(ctx, "close", &says, || {})))
      });
      let mut paper = Paper(screen);
      paper.hold_still();
      assert!(paper.shows(&text));
      let mut lines = BTreeMap::<u32, usize>::new();
      let ink = rgb(Shade::Attention, Theme::Dark);
      for (_, y, _) in paper.read().inks.into_iter().filter(|(_, _, other)| *other == ink) {
        // They begin below the padding, and each of them is 20 high.
        *lines.entry(((y - 12.0) / 20.0) as u32).or_default() += 1;
      }
      assert_eq!(lines.values().sum::<usize>(), whole.len(), "{width}: {lines:?}");
      let mut before = 0;
      for letters in lines.values() {
        before += letters;
        if (begins + 1..begins + path.len()).contains(&before) {
          let line_ends = &whole[begins..before];
          assert!(
            line_ends.ends_with('\\') || line_ends == part_of_a_long_one,
            "{width}: {line_ends}"
          );
          assert!(before > begins + 3, "{width}: only the drive");
          breaks += 1;
        }
      }
    }
    assert!(breaks > 20, "{path}: {breaks}");
  }
}

#[test]
fn parts_a_path_in_a_notice_is_copied_as_it_is() {
  let text = r"It is gone: E:\code\ferry-times\web. Put it back.";
  let mut screen = Screen::of((640, 80), move |ctx| {
    Element::from(Column::new().child(refused(ctx, "close", text, || {})))
  });
  screen.settle();
  screen.drag((12.0, 18.0), (560.0, 18.0));
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some(text));
}

#[test]
fn a_thought_is_cut_between_lines_and_its_first_parts_stay_while_it_grows() {
  let line = "Ä clue about the reader.\n";
  for text in [
    line.repeat(1000),
    format!("{line}\n\n").repeat(1000),
    "word ".repeat(5000),
    "ä".repeat(9000),
    line.replace('\n', "\r\n").repeat(1000),
  ] {
    let all: Vec<&str> = Thought::parts_of(&text).collect();
    assert!(all.len() > 3 && all.iter().all(|part| !part.is_empty() && part.len() <= 4096));
    let letters = |text: &str| text.chars().filter(|char| !char.is_whitespace()).count();
    assert_eq!(all.iter().map(|part| letters(part)).sum::<usize>(), letters(&text));
    if text.contains('\n') {
      let joined = all.join("\n").replace('\r', "");
      assert_eq!(joined, text.trim_end().replace('\r', ""));
      assert!(all.iter().all(|part| !part.ends_with('\n')));
    }
    for end in (1..text.len()).step_by(997) {
      let before: Vec<&str> = Thought::parts_of(&text[..text.floor_char_boundary(end)]).collect();
      let stay = before.len().saturating_sub(1);
      assert_eq!(before[..stay], all[..stay]);
    }
  }
  assert_eq!(Thought::parts_of(" \n ").count(), 0);
}
