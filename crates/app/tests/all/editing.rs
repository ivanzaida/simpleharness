use std::future::ready;
use std::time::Duration;

use simpleharness::chat::attached::{Attaching, Read};
use simpleharness::known::{Attached, OpenChat};
use simpleharness::place::Place;
use simpleharness_link::chat::{ChatId, Message, What};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::settings::Theme;
use simpleharness_link::turn::{Ended, Image};
use simpleharness_ui::chat::SOON_REMOVED;
use simpleharness_ui::motion::OPENS;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::theme::Shade;

use crate::message_box::edge;
use crate::support::conversation::Conversation;
use crate::support::scene::{self, CLAUDE, CSV, FERRY_TIMES, Far, NOTES_SITE, ROUTES};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::MESSAGE_GONE;

const TEXT: &str = "message-text";
const BANNER: &str = "message-editing";
const CROSS: &str = "message-stop-editing";
const FIRST: &str = "The timetable import loses the last row of some CSV files. Find out why, fix it and add tests.";
const SECOND: &str = "Run the tests and review the change.";
const DRAFT: &str = "Also the night bus";
const REST: Duration = Duration::from_secs(1);

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn message(stage: &Stage, text: &str) -> u64 {
  stage.world(|world| {
    let chat = world.chat(CSV).unwrap();
    let is_it = |what: &What| matches!(what, What::Said(said) if said == text);
    chat.entries.iter().find(|entry| is_it(&entry.what)).unwrap().number
  })
}

fn pencil(stage: &Stage, text: &str) -> String {
  format!("under-{}-edit", message(stage, text))
}

fn edits(screen: &mut Screen<'_>, text: &str) {
  let pencil = pencil(screen.stage, text);
  screen.click(&pencil);
  screen.wait(DOUBLE);
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn instead(stage: &Stage) -> Vec<(ChatId, u64, Message, With)> {
  stage.asked(|ask| match ask {
    Ask::SayInstead {
      chat,
      of,
      message,
      with,
      ..
    } => Some((*chat, *of, message.clone(), with.clone())),
    _ => None,
  })
}

fn is_instead(ask: &Ask) -> bool {
  matches!(ask, Ask::SayInstead { .. })
}

fn said(stage: &Stage) -> Vec<String> {
  stage.world(|world| {
    let entries = world.chat(CSV).unwrap().entries.iter();
    let said = entries.filter_map(|entry| match &entry.what {
      What::Said(text) => Some(text.clone()),
      _ => None,
    });
    said.collect()
  })
}

fn pictures(screen: &Screen<'_>) -> usize {
  let ids = screen.ids("message-picture-").into_iter();
  ids.filter(|id| !id.ends_with("-remove")).count()
}

/// What is drawn alone has it in its colour, and all else in a layer.
#[track_caller]
fn least_opacity(screen: &mut Screen<'_>, id: &str) -> f32 {
  let (at, list) = (screen.bounds(id), screen.drawn());
  let is_in = |x: f32, y: f32| x >= at.x && x < at.x + at.width && y >= at.y && y < at.y + at.height;
  let of_layers = |order: usize| {
    let layers = list.layers.iter();
    let around = layers.filter(|layer| (layer.start_order..layer.end_order).contains(&order));
    around.map(|layer| layer.opacity).product::<f32>()
  };
  let glyphs = list.glyphs.iter();
  let own = glyphs.filter(|glyph| is_in(glyph.x + glyph.width / 2.0, glyph.y + glyph.height / 2.0));
  let least = own
    .map(|glyph| of_layers(glyph.order) * glyph.color[3])
    .reduce(f32::min);
  least.unwrap_or_else(|| panic!("nothing of `{id}` is drawn"))
}

#[track_caller]
fn is_as_before(screen: &mut Screen<'_>, stage: &Stage) {
  screen.settle();
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), DRAFT);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert_eq!(said(stage), [FIRST, SECOND]);
  assert!(instead(stage).is_empty());
  let last = screen.ids("reply-").pop().unwrap();
  assert!(least_opacity(screen, &last) > 0.99);
}

#[test]
fn editing_puts_a_message_into_the_box_and_dims_what_came_after_it() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.hold_still();
  screen.write(DRAFT);
  edits(&mut screen, SECOND);
  screen.settle();
  assert_eq!(screen.value(TEXT), SECOND);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert_eq!(
    screen.text(BANNER).replace(['\u{e1f9}', '\u{e1b2}'], "").trim(),
    "Editing your message. When you send it, all that came after it is removed. Files stay as they are."
  );
  screen.write(" Twice.");
  assert_eq!(screen.value(TEXT), format!("{SECOND} Twice."), "it goes on at the end");

  let own = message(&stage, SECOND);
  assert!(least_opacity(&mut screen, &format!("message-{own}")) > 0.99);
  let (steps, replies) = (screen.ids("step-"), screen.ids("reply-"));
  let is_after = |id: &&String| {
    let number: String = id.split('-').nth(1).unwrap().to_owned();
    number.parse::<u64>().unwrap() > own
  };
  let all: Vec<String> = steps.iter().chain(&replies).cloned().collect();
  let after: Vec<&String> = all.iter().filter(is_after).collect();
  assert!(after.len() > 3 && after.len() < all.len());
  for id in &all {
    let drawn = least_opacity(&mut screen, id);
    match after.contains(&id) {
      true => assert!((drawn - SOON_REMOVED).abs() < 0.01, "{id} is at {drawn}"),
      false => assert!(drawn > 0.99, "{id} is at {drawn}"),
    }
  }
  screen.leave();
  screen.settle();
  assert!(screen.is_seen(&format!("under-{own}")), "its pencil has to stay");
}

#[test]
fn editing_is_ended_by_esc_the_cross_and_the_pencil_and_nothing_has_changed() {
  for how in ["Escape", CROSS, "pencil", "keys"] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    screen.hold_still();
    screen.write(DRAFT);
    edits(&mut screen, FIRST);
    assert_eq!(screen.value(TEXT), FIRST);
    screen.write(" Or not.");
    let pencil = pencil(&stage, FIRST);
    assert_eq!(screen.label(&pencil), "Stop editing");
    match how {
      "Escape" => screen.key("Escape"),
      "pencil" => screen.click(&pencil),
      "keys" => {
        for _ in 0..100 {
          if screen.focus().as_deref() == Some(&pencil) {
            break;
          }
          screen.key("Shift+Tab");
        }
        screen.key("Enter");
      }
      cross => screen.click(cross),
    }
    is_as_before(&mut screen, &stage);
    screen.key("Escape");
    screen.settle();
    assert_eq!(screen.value(TEXT), DRAFT, "after {how}");
    screen.key("Ctrl+Z");
    assert!(!screen.value(TEXT).contains("timetable"), "what is undone is the draft");
  }
}

#[test]
fn editing_begins_by_keyboard_and_a_second_enter_sends_nothing() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let pencil = pencil(&stage, SECOND);
  screen.click("lines");
  for _ in 0..200 {
    if screen.focus().as_deref() == Some(&pencil) {
      break;
    }
    screen.key("Tab");
  }
  assert_eq!(screen.focus(), Some(pencil));
  screen.settle();
  screen.key("Enter");
  screen.settle();
  screen.key("Enter");
  screen.settle();
  // As a person or Windows can set the clock back.
  stage.at("2026-03-01 08:00");
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), SECOND);
  assert!(instead(&stage).is_empty());
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.awaits_id("message-stop");
  assert_eq!(instead(&stage).len(), 1);
}

#[test]
fn editing_goes_on_after_a_double_click_and_changes_to_another_message() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.hold_still();
  screen.write(DRAFT);
  screen.double_click(&pencil(&stage, SECOND));
  screen.settle();
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), SECOND);
  screen.wait(DOUBLE);
  edits(&mut screen, FIRST);
  screen.settle();
  assert_eq!(screen.value(TEXT), FIRST);
  screen.key("Escape");
  is_as_before(&mut screen, &stage);
}

#[test]
fn editing_ends_with_the_new_message_in_the_place_of_the_old_one() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  edits(&mut screen, SECOND);
  let of = message(&stage, SECOND);
  shown(&screen).chosen.set(Some(With {
    account: CLAUDE.to_owned(),
    model: Some("opus".to_owned()),
    effort: Some("high".to_owned()),
  }));
  screen.write(" All of them.");
  let held = stage.holds(is_instead);
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("message-take-back"));
  assert!(screen.is_there(BANNER), "nothing is taken yet");
  screen.key("Escape");
  let pencil = pencil(&stage, SECOND);
  for button in [CROSS, &pencil] {
    screen.click(button);
    screen.settle();
    assert!(screen.is_there(BANNER), "it is on its way");
    let own = screen.controls().into_iter().find(|control| control.id == button);
    let pointed = screen.points_at(&own.unwrap());
    assert!(pointed.iter().any(|at| at.is_disabled), "`{button}` is not dimmed");
  }
  screen.click(TEXT);
  screen.key("Ctrl+End");
  screen.write("And then?");
  screen.key("Left");
  held.go();
  screen.awaits_id("message-stop");
  screen.settle();

  let instead = instead(&stage);
  let [(chat, instead_of, message, with)] = &instead[..] else {
    panic!("it was sent {} times", instead.len());
  };
  let new = format!("{SECOND} All of them.");
  assert_eq!((*chat, *instead_of, &message.text), (CSV, of, &new));
  assert_eq!((&*with.account, with.model.as_deref()), (CLAUDE, Some("opus")));
  assert_eq!(said(&stage), [FIRST, &new]);
  assert!(!screen.is_there(BANNER));
  screen.write(" what");
  let typed = format!("And then what?\n\n{DRAFT}");
  assert_eq!(screen.value(TEXT), typed, "what stood there before is there again");
  assert!(!screen.is_there(&format!("message-{of}")));
  assert!(screen.shows(&new) && !screen.shows("All three tests pass"));
  assert!(
    stage
      .asked(|ask| matches!(ask, Ask::Say { .. }).then_some(()))
      .is_empty()
  );
}

#[test]
fn editing_that_is_sent_lets_the_box_get_lower_by_and_by_to_the_draft_below() {
  let long = ["Read the timetable"; 6].join("\n");
  for (draft, moves) in [(DRAFT, true), (DRAFT, false), ("", true)] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    screen.click(TEXT);
    shown(&screen).draft.text.set(draft.to_owned());
    screen.settle();
    let low = screen.bounds("message").height;
    edits(&mut screen, SECOND);
    let own = shown(&screen).editing.get_untracked().unwrap();
    own.draft.text.set(long.clone());
    screen.settle();
    screen.hold_still();
    if !moves {
      screen.reduce_motion();
    }
    let high = screen.bounds("message").height;
    assert!(high > low + 1.0);
    screen.key("Enter");
    screen.until("it is taken", |screen| !screen.is_there(BANNER));
    screen.after(Duration::ZERO);
    assert_eq!(screen.value(TEXT), draft);
    let begins = screen.bounds("message").height;
    if !moves {
      assert_eq!(begins, low);
      continue;
    }
    assert!((begins - high).abs() < 2.0, "{begins} and not {high}");
    screen.after(OPENS / 2);
    let half = screen.bounds("message").height;
    assert!(half > low + 1.0 && half < high - 1.0, "{low}, {half}, {high}");
    screen.after(OPENS / 2);
    assert_eq!(screen.bounds("message").height, low);

    shown(&screen).draft.text.set(long.clone());
    screen.turn();
    screen.after(REST);
    shown(&screen).draft.text.set(DRAFT.to_owned());
    screen.turn();
    screen.after(Duration::ZERO);
    let now = screen.bounds("message").height;
    assert!(now < high - 30.0, "it moves once for each message: {now}");
  }
}

#[test]
fn editing_sends_the_draft_below_only_with_a_press_that_is_meant_for_it() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  edits(&mut screen, SECOND);
  screen.write(" All.");
  screen.key("Enter");
  screen.until("what stood there before is back", |screen| screen.value(TEXT) == DRAFT);
  screen.settle();
  screen.key("Enter");
  stage.rests();
  screen.settle();
  assert_eq!(screen.value(TEXT), DRAFT);
  assert_eq!(instead(&stage).len(), 1);
  let says = || stage.asked(|ask| matches!(ask, Ask::Say { .. }).then_some(())).len();
  assert_eq!(says(), 0);
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.until("it is sent", |_| says() == 1);
}

#[test]
fn editing_leaves_a_line_that_was_begun_before_the_runner_answered() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  edits(&mut screen, SECOND);
  screen.write(" All.");
  let held = stage.holds(is_instead);
  screen.key("Enter");
  screen.awaits_id("message-take-back");
  screen.key("Shift+Enter");
  held.go();
  screen.awaits_id("message-stop");
  screen.settle();
  screen.write("+");
  assert_eq!(screen.value(TEXT), format!("\n+{DRAFT}"));
}

#[test]
fn editing_that_is_refused_leaves_the_words_in_the_box_and_says_why() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  edits(&mut screen, SECOND);
  screen.write(" All.");
  stage.refuses(is_instead, "The disk is full.");
  screen.key("Enter");
  screen.awaits("The disk is full.");
  screen.settle();
  let (notice, message) = (screen.bounds("refused-close"), screen.bounds("message"));
  assert!(notice.y + notice.height < message.y);
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), format!("{SECOND} All."));
  assert_eq!(said(&stage), [FIRST, SECOND]);
  assert!(screen.shows("All three tests pass"));

  stage.obeys();
  screen.key("Enter");
  screen.awaits_id("message-stop");
  screen.settle();
  assert_eq!(said(&stage), [FIRST, &format!("{SECOND} All.")]);
  assert_eq!(screen.value(TEXT), DRAFT);
}

fn broken() -> Attached {
  Attached::from(Image {
    media_type: "image/jpeg".to_owned(),
    bytes: b"this is no picture".to_vec().into(),
  })
}

fn attaches(screen: &Screen<'_>, picture: Attached) {
  let pictures = shown(screen).in_box_untracked().pictures;
  pictures.update(|before| *before = before.iter().cloned().chain([picture]).collect());
}

fn leaves_out(screen: &mut Screen<'_>, name: &str) {
  let attaching = Attaching {
    desk: screen.desk.clone(),
    chat: shown(screen),
  };
  let read = Read {
    others: vec![name.to_owned()],
    ..Read::default()
  };
  attaching.reads(1, ready(read));
  screen.awaits_id("left-out-close");
}

#[test]
fn editing_that_is_broken_off_takes_along_what_was_refused_of_it() {
  for how in ["Escape", CROSS, "pencil"] {
    let stage = Stage::with(scene::world_with(with_pictures()));
    let mut screen = opened(&stage);
    screen.write(DRAFT);
    edits(&mut screen, SECOND);
    screen.until("its pictures are there", |screen| pictures(screen) == 3);
    attaches(&screen, broken());
    screen.key("Enter");
    screen.awaits("Picture 4 of 4 cannot be sent");
    leaves_out(&mut screen, "notes.txt");
    match how {
      "Escape" => screen.key("Escape"),
      "pencil" => screen.click(&pencil(&stage, SECOND)),
      cross => screen.click(cross),
    }
    screen.settle();
    assert!(!screen.is_there(BANNER), "after {how}");
    assert_eq!(screen.value(TEXT), DRAFT);
    assert!(!screen.is_there("refused-close") && !screen.is_there("left-out-close"));
  }
}

#[test]
fn editing_that_is_refused_and_broken_off_gives_the_box_its_height_at_once() {
  let long = ["Read the timetable"; 6].join("\n");
  for how in ["Escape", CROSS, "pencil"] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    screen.write(DRAFT);
    let low = screen.bounds("message").height;
    edits(&mut screen, SECOND);
    let own = shown(&screen).editing.get_untracked().unwrap();
    own.draft.text.set(long.clone());
    stage.refuses(is_instead, "The disk is full.");
    screen.settle();
    screen.key("Enter");
    screen.awaits("The disk is full.");
    screen.settle();
    screen.hold_still();
    assert!(screen.bounds("message").height > low + 30.0);
    match how {
      "Escape" => screen.key("Escape"),
      "pencil" => screen.click(&pencil(&stage, SECOND)),
      cross => screen.click(cross),
    }
    screen.turn();
    screen.after(Duration::ZERO);
    assert_eq!(screen.value(TEXT), DRAFT, "{how}");
    assert_eq!(screen.bounds("message").height, low, "{how}");
  }
}

#[test]
fn editing_begins_without_what_was_refused_of_the_draft_and_its_picture_stays_marked() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  attaches(&screen, broken());
  screen.key("Enter");
  screen.awaits("The picture cannot be sent");
  leaves_out(&mut screen, "notes.txt");
  edits(&mut screen, SECOND);
  assert!(!screen.is_there("refused-close") && !screen.is_there("left-out-close"));
  screen.key("Escape");
  screen.settle();
  assert_eq!(screen.value(TEXT), DRAFT);
  let picture = screen.ids("message-picture-").remove(0);
  assert_eq!(edge(&mut screen, &picture), Shade::Attention.value(Theme::Dark));
}

#[test]
fn editing_that_is_taken_back_goes_on() {
  let stage = Stage::with(scene::world_with(with_pictures()));
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  let held = stage.holds(is_instead);
  screen.key("Enter");
  screen.awaits_id("message-take-back");
  screen.settle();
  screen.click("message-take-back");
  screen.settle();
  held.go();
  screen.until("nothing is on its way", |screen| !shown(screen).sending.get_untracked());
  screen.settle();
  assert!(screen.is_there(BANNER) && !screen.is_there("refused-close"));
  assert_eq!(screen.value(TEXT), SECOND);
  assert_eq!(pictures(&screen), 3);
  assert!(screen.shows("I see three."));
}

#[test]
fn editing_waits_in_its_chat_and_a_restart_brings_the_old_draft() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  edits(&mut screen, SECOND);
  screen.write(" All.");
  screen.open(ROUTES);
  screen.settle();
  assert!(!screen.is_there(BANNER));
  for number in 0..12 {
    let chat = Conversation::new(200 + number, NOTES_SITE, &format!("Chat {number}"), scene::now());
    stage.change(|world| world.chats.push(chat));
    screen.open(200 + number);
  }
  screen.open(CSV);
  screen.settle();
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), format!("{SECOND} All."));

  stage.block_on(screen.desk.known.leave());
  drop(screen);
  let mut screen = opened(&stage);
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), DRAFT);
}

fn with_pictures() -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  let (page, photo) = (scene::picture(), scene::photo());
  chat.said_with(SECOND, &[page.clone(), photo, page]);
  chat.begins(&scene::codex());
  chat.text("I see three.");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  chat
}

#[test]
fn editing_brings_the_pictures_of_the_message_too() {
  let stage = Stage::with(scene::world_with(with_pictures()));
  let mut screen = opened(&stage);
  shown(&screen).draft.pictures.set([scene::attached()].into());
  edits(&mut screen, SECOND);
  screen.until("they are there", |screen| {
    let now = shown(screen).in_box_untracked();
    now.pictures.get_untracked().len() == 3
  });
  screen.settle();
  assert_eq!(pictures(&screen), 3);
  let first = screen.ids("message-picture-").remove(0);
  screen.click(&format!("{first}-remove"));
  screen.settle();
  assert_eq!(pictures(&screen), 2, "the same one stands there twice");
  screen.key("Enter");
  screen.awaits_id("message-stop");
  let (_, _, message, _) = instead(&stage).remove(0);
  assert_eq!(message.images, [scene::photo(), scene::picture()]);
  screen.settle();
  assert_eq!(pictures(&screen), 1, "what stood there before");
}

#[test]
fn editing_says_that_a_picture_is_no_longer_kept() {
  let stage = Stage::with(scene::world_with(with_pictures()));
  let mut screen = opened(&stage);
  stage.chat(CSV, |chat| {
    let photo = chat.pictures.iter().find(|(_, image)| **image == scene::photo());
    let photo = photo.unwrap().0.clone();
    chat.pictures.remove(&photo);
  });
  // What the chat shows is still known.
  screen.open(ROUTES);
  drop(screen);
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  screen.awaits("1 picture of this message was left out, because it is no longer kept.");
  screen.settle();
  assert_eq!(pictures(&screen), 2);
  screen.click("no-longer-kept-close");
  screen.settle();
  assert!(!screen.shows("no longer kept"));
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
}

#[test]
fn editing_that_is_broken_off_brings_no_picture_that_was_still_on_its_way() {
  let stage = Stage::with(scene::world_with(with_pictures()));
  let held = stage.holds(|ask| matches!(ask, Ask::Picture { .. }));
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  screen.settle();
  assert_eq!(screen.ids("message-awaited-").len(), 3);
  screen.key("Escape");
  screen.settle();
  assert!(screen.ids("message-awaited-").is_empty());
  screen.write("Hello");
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.awaits_id("message-stop");
  held.go();
  screen.settle();
  assert_eq!(pictures(&screen), 0);
  assert!(shown(&screen).draft.is_empty());
}

#[test]
fn editing_waits_with_the_message_for_its_pictures() {
  let stage = Stage::with(scene::world_with(with_pictures()));
  let held = stage.holds(|ask| matches!(ask, Ask::Picture { .. }));
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  screen.key("Enter");
  screen.settle();
  assert!(instead(&stage).is_empty());
  held.go();
  screen.awaits_id("message-stop");
  let (_, _, message, _) = instead(&stage).remove(0);
  assert_eq!(message.images.len(), 3);
}

#[test]
fn editing_loses_nothing_when_another_window_goes_back_in_the_chat() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  edits(&mut screen, SECOND);
  screen.write(" All.");
  let of = message(&stage, SECOND);
  stage.chat(CSV, |chat| chat.goes_back(of));
  screen.until("it is no longer edited", |screen| !screen.is_there(BANNER));
  screen.settle();
  assert_eq!(screen.value(TEXT), format!("{SECOND} All.\n\n{DRAFT}"));

  edits(&mut screen, FIRST);
  let held = stage.holds_news();
  stage.chat(CSV, |chat| chat.goes_back(1));
  screen.key("Enter");
  screen.awaits(MESSAGE_GONE);
  assert!(screen.is_there(BANNER));
  held.go();
  screen.until("it is no longer edited", |screen| !screen.is_there(BANNER));
  screen.settle();
  assert!(screen.value(TEXT).starts_with(FIRST));
  assert!(screen.shows(MESSAGE_GONE));
}

#[test]
fn editing_is_not_begun_while_an_agent_works_and_what_is_edited_waits() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  stage.chat(CSV, |chat| chat.begins(&scene::codex()));
  screen.awaits_id("message-stop");
  screen.settle();
  assert!(screen.is_there(BANNER));
  screen.key("Enter");
  screen.settle();
  assert!(instead(&stage).is_empty());
  assert_eq!(screen.value(TEXT), SECOND);
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there(BANNER));

  has_dimmed_pencils(&stage, &mut screen);
  let waits = Stage::with(scene::world_with(scene::csv(Far::Asked)));
  let mut screen = opened(&waits);
  assert!(screen.is_there("approval"));
  has_dimmed_pencils(&waits, &mut screen);
}

#[test]
fn editing_is_ended_by_its_pencil_while_an_agent_works_and_while_the_runner_is_away() {
  for is_away in [false, true] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    screen.write(DRAFT);
    edits(&mut screen, SECOND);
    if is_away {
      stage.reach(Reach::Fails("access is denied".to_owned()));
      stage.crash();
      screen.until("the runner is gone", |screen| screen.desk.known.is_away());
    } else {
      stage.chat(CSV, |chat| chat.begins(&scene::codex()));
      screen.awaits_id("message-stop");
    }
    screen.settle();
    let pencil = pencil(&stage, SECOND);
    screen.leave();
    screen.hover(&pencil);
    screen.wait(REST);
    assert!(screen.shows("Stop editing") && !screen.shows("Stop the agent first"));
    screen.click(&pencil);
    screen.settle();
    assert!(!screen.is_there(BANNER), "is away: {is_away}");
    assert_eq!(screen.value(TEXT), DRAFT);
  }
}

#[track_caller]
fn has_dimmed_pencils(stage: &Stage, screen: &mut Screen<'_>) {
  for text in [FIRST, SECOND] {
    screen.click(&pencil(stage, text));
    screen.wait(DOUBLE);
    assert!(!screen.is_there(BANNER));
  }
  screen.hover(&pencil(stage, FIRST));
  screen.wait(REST);
  assert!(screen.shows("Stop the agent first"));
}

#[test]
fn editing_leaves_esc_to_the_menu_that_is_open_in_the_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  screen.click("agent-label");
  screen.settle();
  assert!(screen.is_there("agent-menu"));
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there("agent-menu"));
  assert!(screen.is_there(BANNER));
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there(BANNER));
}

#[test]
fn editing_ends_with_a_chat_that_is_deleted_and_not_with_one_that_is_put_away() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  stage.chat(CSV, |chat| chat.listed.put_away = true);
  screen.settle();
  screen.open(ROUTES);
  screen.open(CSV);
  screen.settle();
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), SECOND);
  screen.write(" All.");
  screen.key("Enter");
  screen.awaits_id("message-stop");
  assert_eq!(said(&stage).last(), Some(&format!("{SECOND} All.")));

  let mut screen = opened(&stage);
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  screen.awaits_id("message-send");
  edits(&mut screen, FIRST);
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  screen.until("it is gone", |screen| {
    screen.desk.places.now().get_untracked() != Place::Chat(CSV)
  });
  screen.settle();
  assert!(!screen.is_there(BANNER));
}

#[test]
fn editing_waits_for_a_runner_that_is_gone() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  screen.write(" All.");
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  screen.until("the runner is gone", |screen| screen.desk.known.is_away());
  screen.click(&pencil(&stage, FIRST));
  screen.settle();
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), format!("{SECOND} All."));

  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("there is a runner again", |screen| !screen.desk.known.is_away());
  screen.settle();
  assert_eq!(screen.value(TEXT), format!("{SECOND} All."));
  screen.key("Enter");
  screen.awaits_id("message-stop");
  assert_eq!(said(&stage), [FIRST, &format!("{SECOND} All.")]);
}

#[test]
fn editing_renders_only_what_shows_it() {
  let stage = Stage::with(scene::world_with(scene::csv(Far::Passed)));
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  let rendered = screen.renders(|screen| screen.write("a"));
  assert_eq!(rendered.get("LineRow"), None, "{rendered:?}");
}

#[test]
fn editing_has_its_pictures() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  edits(&mut screen, SECOND);
  screen.leave();
  screen.wait(REST);
  screen.picture("editing");
}
