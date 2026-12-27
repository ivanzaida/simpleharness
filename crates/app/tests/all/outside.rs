use std::io::ErrorKind;
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use lurq::components::{Markdown, MarkdownProps};
use simpleharness::known::WindowPlace;
use simpleharness::outside::{Outside, System};
use simpleharness_link::messages::Ask;
use url::Url;

use crate::support::scene::CSV;
use crate::support::screen::Screen;
use crate::support::stage::Stage;

#[test]
fn outside_goes_what_is_a_page_and_nothing_else() {
  let stage = Stage::new();
  let desk = stage.desk();
  for address in [
    "https://example.com/a?b=c#d",
    "http://localhost:8080/",
    "file:///C:/Windows/System32/calc.exe",
    "ms-settings:display",
    "javascript:alert(1)",
    "mailto:kim@example.com",
  ] {
    desk.show(&Url::parse(address).unwrap());
  }
  assert_eq!(stage.shown(), ["https://example.com/a?b=c#d", "http://localhost:8080/"]);
}

/// The address of a picture could tell a server what the model has read.
#[test]
fn outside_nobody_is_asked_for_a_picture_in_a_reply() {
  let server = TcpListener::bind("127.0.0.1:0").unwrap();
  server.set_nonblocking(true).unwrap();
  let port = server.local_addr().unwrap().port();
  let stage = Stage::new();
  let mut screen = Screen::of(&stage, (600, 400), move |ctx| {
    let reply = format!("Look:\n\n![the page](http://127.0.0.1:{port}/page.png?key=secret)\n\nDone.");
    ctx.mount::<Markdown>(MarkdownProps::new(reply))
  });
  screen.awaits("Done.");
  for _ in 0..40 {
    screen.turn();
    thread::sleep(Duration::from_millis(10));
  }
  let asked = server.accept();
  assert!(
    matches!(&asked, Err(error) if error.kind() == ErrorKind::WouldBlock),
    "somebody was asked: {asked:?}"
  );
}

#[test]
fn outside_of_every_screen_nobody_finds_a_window() {
  let at = |x, y| WindowPlace {
    x,
    y,
    width: 1200,
    height: 800,
    is_maximized: false,
  };
  assert!(System.is_on_a_screen(&at(100, 100)));
  for (x, y) in [(100_000, 100), (100, 100_000), (100, -100_000), (i32::MAX, i32::MIN)] {
    assert!(!System.is_on_a_screen(&at(x, y)), "{x}, {y}");
  }
}

/// Nobody sees the window, for it is made without `WS_VISIBLE`.
#[cfg(windows)]
#[test]
fn outside_windows_11_says_that_it_rounds_a_window() {
  use std::num::NonZeroIsize;
  use std::ptr;

  use simpleharness::outside::is_rounded;
  use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
  use windows_sys::core::w;

  let (none, size) = (ptr::null_mut(), 16);
  // SAFETY: the class is one that Windows has itself, and all that may be missing is.
  let window = unsafe {
    CreateWindowExW(
      0,
      w!("STATIC"),
      w!("corners"),
      WS_POPUP,
      0,
      0,
      size,
      size,
      none,
      none,
      none,
      ptr::null(),
    )
  };
  let handle = NonZeroIsize::new(window as isize).unwrap();
  let while_there = is_rounded(handle);
  // SAFETY: it was made on this thread.
  unsafe { DestroyWindow(window) };
  assert!(while_there, "Windows 10 says no");
  assert!(!is_rounded(handle), "it is gone");
}

#[test]
fn outside_goes_what_was_asked_last_before_the_window_is_gone() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.until("the chats are there", || desk.known.has_begun().get_untracked());
  let held = stage.holds(|ask| matches!(ask, Ask::PutAway { .. }));
  let known = desk.known.clone();
  desk.spawn(async move {
    let _ = known.ask(Ask::PutAway { chat: CSV, away: true }).await;
  });
  let known = desk.known.clone();
  let leaving = stage.runtime().spawn(async move { known.leave().await });
  stage.until("it was asked", || {
    !stage
      .asked(|ask| matches!(ask, Ask::PutAway { .. }).then_some(()))
      .is_empty()
  });
  assert!(!leaving.is_finished());
  held.go();
  stage.until("the window is gone", || leaving.is_finished());
}
