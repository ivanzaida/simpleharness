//! What leaves the window: pages for the browser, and nothing by itself.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use lurq::components::{Markdown, MarkdownProps};
use url::Url;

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

/// A model can write a picture whose address tells its server what it has read. So no server is asked for one.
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
