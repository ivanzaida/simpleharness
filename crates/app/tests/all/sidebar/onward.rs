use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use lurq::core::Effect;
use simpleharness::desk::Desk;
use simpleharness_link::messages::Ask;
use simpleharness_ui::motion::FOLDS;
use simpleharness_ui::screen::PATIENCE;

use super::*;

/// Whoever closes a question tells one reader after the other of it. On a busy computer the window is drawn before that has come
/// to what draws the question.
struct Interrupted {
  begins: Receiver<()>,
  goes_on: Sender<()>,
  _stops: Effect,
}

impl Interrupted {
  /// Before the question is asked, or it would be told only after what draws that.
  fn closing(desk: &Desk) -> Self {
    let ((says, begins), (goes_on, waits)) = (mpsc::channel(), mpsc::channel());
    let (all, was_open, waits) = (desk.dialogs.all().clone(), AtomicBool::new(false), Mutex::new(waits));
    let stops = Effect::new(move || {
      let is_open = all.with(|all| !all.is_empty());
      if was_open.swap(is_open, Ordering::Relaxed) && !is_open {
        let _ = says.send(());
        let _ = waits.lock().unwrap().recv_timeout(PATIENCE);
      }
    });
    Self {
      begins,
      goes_on,
      _stops: stops,
    }
  }
}

fn does(screen: &mut Screen, id: ChatId, item: &str) {
  goes_to(screen, &format!("{}-more", chat(id)));
  screen.key("Enter");
  screen.settle();
  while screen.focus().as_deref() != Some(item) {
    screen.key("Down");
  }
  screen.key("Enter");
  screen.settle();
  if item == "chat-delete" {
    goes_to(screen, "delete");
    screen.key("Enter");
  }
  screen.until("it has gone", |screen| !screen.is_there(&chat(id)));
  screen.until("nothing asks any more", |screen| {
    !screen.is_there("delete-chat") && !screen.is_there("chat-menu")
  });
  screen.settle();
}

fn of_one_project(chats: ChatId) -> World {
  let mut world = World::default();
  world.settings.projects.push(with_nothing(PHOTO_SORTER.to_owned()));
  world.chats.extend(many(PHOTO_SORTER, chats));
  world
}

#[test]
fn sidebar_leads_the_focus_on_from_a_chat_that_goes() {
  const FIRST: ChatId = 1000;
  for item in ["chat-delete", "chat-archive"] {
    let stage = Stage::with(of_one_project(14));
    let mut screen = Screen::on(&stage);
    screen.settle();
    let shown = page(&screen);
    for (gone, next) in [(FIRST + 2, FIRST + 3), (FIRST + 10, FIRST + 11), (FIRST, FIRST + 1)] {
      does(&mut screen, gone, item);
      assert_eq!(screen.focus(), Some(chat(next)), "{item} {gone}");
    }
    assert_eq!(page(&screen), shown, "{item}");
  }
}

fn all_of_60(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.settle();
  screen.click(&format!("{}-show-more", project(PHOTO_SORTER)));
  screen.settle();
  screen.scroll("sidebar", -100_000.0);
  screen.leave();
  screen.settle();
  screen
}

fn archives(screen: &mut Screen, id: ChatId) {
  goes_to(screen, &format!("{}-more", chat(id)));
  screen.key("Enter");
  screen.settle();
  while screen.focus().as_deref() != Some("chat-archive") {
    screen.key("Down");
  }
  screen.hold_still();
  screen.key("Enter");
  screen.settle();
}

#[test]
fn sidebar_folds_a_chat_quietly_while_the_focus_is_led_on() {
  for is_still in [false, true] {
    let stage = Stage::with(of_one_project(60));
    let mut screen = all_of_60(&stage);
    if is_still {
      screen.reduce_motion();
    }
    let next = chat(1003);
    let from = screen.bounds(&next).y;
    let heading = screen.bounds(&project(PHOTO_SORTER)).y;
    archives(&mut screen, 1002);
    assert_eq!(screen.focus(), Some(next.clone()));
    if !is_still {
      assert_eq!(screen.bounds(&next).y, from, "it only begins");
      screen.after(FOLDS / 2);
      let half = screen.bounds(&next).y;
      assert!(half < from && half > from - 32.0, "{half} of {from}");
      screen.after(FOLDS / 2);
    }
    assert_eq!(screen.bounds(&next).y, from - 32.0);
    assert_eq!(screen.bounds(&project(PHOTO_SORTER)).y, heading, "it is not scrolled");
    screen.rest();
    assert_eq!(screen.bounds(&next).y, from - 32.0);
  }
}

#[test]
fn sidebar_scrolls_to_the_chat_that_gets_the_focus_only_as_far_as_it_is_out_of_view_in_the_end() {
  let (gone, next) = (1030, 1031);
  for is_still in [false, true] {
    // How far below the top of the view the next one stands before the fold, or below its bottom.
    let places = [
      (true, 16.0),
      (true, -16.0),
      (true, -200.0),
      (false, -16.0),
      (false, 10.0),
      (false, 200.0),
    ];
    for (is_top, beyond) in places {
      let stage = Stage::with(of_one_project(60));
      let mut screen = all_of_60(&stage);
      if is_still {
        screen.reduce_motion();
      }
      let top = screen.bounds(&project(PHOTO_SORTER)).y;
      let bottom = screen.bounds("sidebar-settings").y;
      let wanted = if is_top { top } else { bottom } + beyond;
      goes_to(&mut screen, &chat(gone));
      let down = screen.bounds(&chat(next)).y - wanted;
      screen.scroll("sidebar", down);
      screen.leave();
      screen.hold_still();
      let from = screen.bounds(&project(PHOTO_SORTER)).y;
      let ends = screen.bounds(&chat(next)).y - 32.0;
      stage.change(|world| world.chats.retain(|chat| chat.listed.id != gone));
      screen.until("the focus is led on", |screen| screen.focus() == Some(chat(next)));
      screen.settle();
      let case = format!("{is_top} {beyond} {is_still}");
      let scrolls = if ends < top {
        ends - top
      } else {
        (ends + 32.0 - bottom).max(0.0)
      };
      let heading = screen.bounds(&project(PHOTO_SORTER)).y;
      assert!(
        (from - scrolls - heading).abs() < 1.0,
        "{case}: {from}, {scrolls}, {heading}"
      );
      screen.rest();
      assert_eq!(screen.bounds(&project(PHOTO_SORTER)).y, heading, "{case}: only once");
      let row = screen.bounds(&chat(next));
      let is_in_view = row.y > top - 1.0 && row.y + row.height < bottom + 1.0;
      assert!(is_in_view, "{case}: {row:?} in {top}..{bottom}");
    }
  }
}

#[test]
fn sidebar_scrolls_to_a_chat_of_the_next_project_where_the_fold_above_leaves_it() {
  let mut world = of_one_project(60);
  world.settings.projects.insert(0, with_nothing(FERRY_TIMES.to_owned()));
  world
    .chats
    .extend([1, 2].map(|id| done(id, FERRY_TIMES, "Above", id * DAY)));
  let stage = Stage::with(world);
  let mut screen = all_of_60(&stage);
  let top = screen.bounds(&project(FERRY_TIMES)).y;
  goes_to(&mut screen, &chat(2));
  let down = screen.bounds(&chat(1000)).y - top - 16.0;
  screen.scroll("sidebar", down);
  screen.leave();
  screen.hold_still();
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != 2));
  screen.until("the focus is led on", |screen| screen.focus() == Some(chat(1000)));
  screen.settle();
  assert_eq!(screen.bounds(&chat(1000)).y, top + 32.0, "it still folds");
  screen.rest();
  assert_eq!(screen.bounds(&chat(1000)).y, top);
}

#[test]
fn sidebar_leads_the_focus_up_from_the_last_chat_and_from_the_only_one_to_a_new_chat() {
  for item in ["chat-delete", "chat-archive"] {
    let stage = Stage::with(of_one_project(2));
    let mut screen = Screen::on(&stage);
    screen.settle();
    does(&mut screen, 1001, item);
    assert_eq!(screen.focus(), Some(chat(1000)), "{item}");
    does(&mut screen, 1000, item);
    assert_eq!(screen.focus().as_deref(), Some("sidebar-new-chat"), "{item}");
  }
}

#[test]
fn sidebar_leads_the_focus_on_from_a_chat_that_is_brought_back() {
  let stage = Stage::with(with_an_archive());
  let mut screen = Screen::on(&stage);
  shows_the_archive(&mut screen);
  let listed: Vec<_> = rows(&screen).into_iter().filter(|id| id.starts_with("chat-")).collect();
  assert_eq!(listed, [FARES, SUMMER, SET_UP, BY_DATE, PHOTOS].map(chat));
  let next = [
    (BY_DATE, chat(PHOTOS)),
    (PHOTOS, chat(SET_UP)),
    (FARES, chat(SUMMER)),
    (SET_UP, chat(SUMMER)),
    (SUMMER, "sidebar-new-chat".to_owned()),
  ];
  for (gone, next) in next {
    does(&mut screen, gone, "chat-bring-back");
    assert_eq!(screen.focus(), Some(next), "{gone}");
  }
}

#[test]
fn sidebar_leaves_the_focus_where_it_is_when_another_window_deletes_a_chat() {
  let stage = Stage::with(of_one_project(3));
  let mut screen = Screen::on(&stage);
  goes_to(&mut screen, &chat(1000));
  goes_to(&mut screen, "message-text");
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != 1000));
  screen.until("it has gone", |screen| !screen.is_there(&chat(1000)));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn sidebar_leaves_the_focus_in_the_message_box_after_a_menu_that_was_left_by_mouse() {
  let stage = Stage::with(of_one_project(3));
  let mut screen = Screen::on(&stage);
  let more = format!("{}-more", chat(1001));
  goes_to(&mut screen, &more);
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("chat-menu"));
  screen.click("message-text");
  screen.settle();
  screen.click("message-text");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.click(&more);
  screen.click("chat-archive");
  screen.until("it has gone", |screen| !screen.is_there(&chat(1001)));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn sidebar_leaves_the_focus_in_the_message_box_after_a_question_that_was_left_by_mouse() {
  let stage = Stage::with(of_one_project(3));
  let mut screen = Screen::on(&stage);
  goes_to(&mut screen, &format!("{}-more", chat(1001)));
  screen.key("Enter");
  screen.settle();
  screen.key("End");
  screen.key("Enter");
  screen.settle();
  screen.click("cancel");
  screen.until("nothing asks any more", |screen| !screen.is_there("delete-chat"));
  screen.click("message-text");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != 1001));
  screen.until("it has gone", |screen| !screen.is_there(&chat(1001)));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn sidebar_leads_the_focus_to_the_first_chat_that_show_more_brings() {
  const FIRST: ChatId = 1000;
  let stage = Stage::with(of_one_project(130));
  let mut screen = Screen::on(&stage);
  let (more, less) = (
    format!("{}-show-more", project(PHOTO_SORTER)),
    format!("{}-show-less", project(PHOTO_SORTER)),
  );
  goes_to(&mut screen, &more);
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus(), Some(chat(FIRST + 10)));
  goes_to(&mut screen, &more);
  screen.key("Enter");
  screen.settle();
  assert!(!screen.is_there(&more));
  assert_eq!(screen.focus(), Some(chat(FIRST + 110)));
  goes_to(&mut screen, &less);
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus(), Some(more.clone()));

  screen.click(&more);
  screen.settle();
  assert_eq!(screen.focus(), Some(chat(FIRST + 10)), "by a press as well");
}

#[test]
fn sidebar_leads_the_focus_on_when_the_news_come_before_the_answer() {
  let stage = Stage::with(of_one_project(3));
  let mut screen = Screen::on(&stage);
  goes_to(&mut screen, &format!("{}-more", chat(1001)));
  screen.key("Enter");
  screen.settle();
  screen.key("End");
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("delete-chat"));
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != 1001));
  screen.until("nothing asks any more", |screen| !screen.is_there("delete-chat"));
  screen.settle();
  assert_eq!(screen.focus(), Some(chat(1002)));

  goes_to(&mut screen, &format!("{}-more", chat(1002)));
  screen.key("Enter");
  screen.settle();
  stage.change(|world| world.chat_mut(1002).unwrap().listed.put_away = true);
  screen.until("it has gone", |screen| !screen.is_there(&chat(1002)));
  screen.settle();
  assert_eq!(screen.focus(), Some(chat(1000)));
}

#[test]
fn sidebar_leaves_the_focus_in_the_message_box_when_a_chat_goes_by_mouse() {
  for item in ["chat-delete", "chat-archive"] {
    let stage = Stage::with(of_one_project(3));
    let mut screen = Screen::on(&stage);
    for id in [1001, 1000] {
      if id == 1001 {
        screen.right_click(&chat(id));
      } else {
        screen.click(&format!("{}-more", chat(id)));
      }
      screen.click(item);
      screen.settle();
      if item == "chat-delete" {
        screen.click("delete");
      }
      screen.until("it has gone", |screen| !screen.is_there(&chat(id)));
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some("message-text"), "{item}");
    }
  }
}

#[test]
fn sidebar_over_the_page_leads_nowhere_after_a_question_has_closed_it() {
  const OPEN: ChatId = 1060;
  type Opens = fn(&mut Screen);
  let ways: [(Opens, &str); 2] = [
    (|screen| screen.key("Enter"), "sidebar-new-chat"),
    (|screen| screen.click("title-bar-sidebar"), "title-bar-sidebar"),
  ];
  for (opens, first) in ways {
    let stage = Stage::with(of_one_project(100));
    let mut screen = Screen::on(&stage);
    screen.resize(720, 480);
    screen.open(OPEN);
    screen.settle();
    goes_to(&mut screen, "title-bar-sidebar");
    for is_deleted in [false, true] {
      screen.key("Enter");
      screen.settle();
      screen.scroll("sidebar", -100_000.0);
      match is_deleted {
        true => does(&mut screen, 1002, "chat-delete"),
        false => {
          goes_to(&mut screen, &format!("{}-more", chat(1002)));
          screen.key("Enter");
          screen.settle();
          screen.key("End");
          screen.key("Enter");
          screen.settle();
          assert!(screen.is_there("delete-chat"));
          screen.key("Esc");
          screen.settle();
        }
      }
      assert!(!screen.is_there("sidebar"));
      assert_eq!(screen.focus().as_deref(), Some("title-bar-sidebar"), "{is_deleted}");
    }

    opens(&mut screen);
    screen.settle();
    assert!(!screen.is_there(&chat(1002)));
    assert_eq!(screen.focus().as_deref(), Some(first));
    assert!(screen.in_view(&chat(OPEN)), "{first}");
  }
}

#[test]
fn sidebar_over_the_page_gives_the_focus_back_after_the_menu_of_a_project() {
  let folder = project(PHOTO_SORTER);
  let stage = Stage::with(of_one_project(3));
  for item in ["settings", "remove"] {
    let mut screen = Screen::on(&stage);
    screen.resize(720, 480);
    screen.open(1001);
    screen.settle();
    goes_to(&mut screen, "title-bar-sidebar");
    screen.key("Enter");
    screen.settle();
    goes_to(&mut screen, &format!("{folder}-more"));
    screen.key("Enter");
    screen.settle();
    let line = format!("{folder}-{item}");
    while screen.focus().as_ref() != Some(&line) {
      screen.key("Down");
    }
    screen.key("Enter");
    screen.settle();
    assert_eq!(screen.is_there("remove-project"), item == "remove");
    if item == "remove" {
      screen.key("Esc");
      screen.settle();
    }
    assert!(!screen.is_there("sidebar"), "{item}");
    assert_eq!(screen.focus().as_deref(), Some("title-bar-sidebar"), "{item}");
  }
}

#[test]
fn sidebar_over_the_page_leaves_the_focus_in_the_message_box_after_a_press_beside_it() {
  const OPEN: ChatId = 1001;
  type Goes = fn(&mut Screen);
  let ways: [(&str, Goes); 2] = [
    ("for the settings", |screen| screen.key("Ctrl+,")),
    ("in a narrow window", |screen| screen.resize(720, 480)),
  ];
  for (how, goes) in ways {
    let stage = Stage::with(of_one_project(3));
    let mut screen = Screen::on(&stage);
    screen.resize(720, 480);
    screen.open(OPEN);
    screen.settle();
    goes_to(&mut screen, "title-bar-sidebar");
    screen.key("Enter");
    screen.settle();
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("sidebar"), "{how}");

    screen.resize(1536, 900);
    screen.settle();
    goes_to(&mut screen, &chat(1002));
    goes(&mut screen);
    screen.settle();
    assert!(!screen.is_there("sidebar"), "{how}");

    screen.open(OPEN);
    screen.resize(720, 480);
    screen.settle();
    goes_to(&mut screen, "title-bar-sidebar");
    screen.key("Enter");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("sidebar-new-chat"), "{how}");
    screen.click("message-text");
    screen.settle();
    assert!(!screen.is_there("sidebar"), "{how}");
    assert_eq!(screen.focus().as_deref(), Some("message-text"), "{how}");
  }
}

#[test]
fn sidebar_leads_the_focus_on_from_a_question_that_is_drawn_after_it_was_closed() {
  const OPEN: ChatId = 1000;
  for news_first in [false, true] {
    let stage = Stage::with(of_one_project(3));
    let mut screen = Screen::on(&stage);
    screen.open(OPEN);
    screen.settle();
    let closing = Interrupted::closing(&screen.desk);
    goes_to(&mut screen, &format!("{}-more", chat(1001)));
    screen.key("Enter");
    screen.settle();
    screen.key("End");
    screen.key("Enter");
    screen.settle();
    goes_to(&mut screen, "delete");
    let later = match news_first {
      true => stage.holds_replies(|ask| matches!(ask, Ask::Delete(_))),
      false => stage.holds_news(),
    };
    screen.key("Enter");
    closing.begins.recv_timeout(PATIENCE).unwrap();
    for _ in 0..3 {
      screen.desk.side.details().update(|is_open| *is_open = !*is_open);
      screen.turn();
      assert!(screen.is_there("delete-chat"));
      assert_eq!(screen.focus().as_deref(), Some("delete"), "{news_first}");
    }
    screen.before_the_next_frame(|_| {
      closing.goes_on.send(()).unwrap();
      later.go();
      stage.settle();
    });
    screen.settle();
    assert!(!screen.is_there("delete-chat") && !screen.is_there(&chat(1001)));
    assert_eq!(screen.focus(), Some(chat(1002)), "{news_first}");
  }
}
