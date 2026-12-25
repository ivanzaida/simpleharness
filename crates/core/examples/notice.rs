//! Shows a real notice of Windows, for a trial by hand. `python scripts/dev.py notice` starts it.

use std::process::ExitCode;

use jiff::ZonedDateTime;
use simpleharness_core::work::notices::windows::WindowsNotices;
use simpleharness_core::work::notices::{Notice, Notifier};

fn main() -> ExitCode {
  let mut given = std::env::args().skip(1);
  let chat = given.next().and_then(|chat| chat.parse().ok());
  let (Some(chat), away) = (chat, given.next()) else {
    eprintln!("Give the number of a chat, and `away` behind it to take its notice away.");
    return ExitCode::from(2);
  };
  let done = match away.as_deref() {
    Some("away") => WindowsNotices.take_away(chat),
    _ => WindowsNotices.show(&Notice {
      chat,
      what: "Claude Code is done".into(),
      of: "A \"trial\" & <by hand> \u{1f600} \u{b7} ferry-times".into(),
      words: Some(format!("Shown at {}.", ZonedDateTime::now().strftime("%H:%M:%S"))),
    }),
  };
  match done {
    Ok(()) => {
      println!("Windows has taken it. If nothing shows, open the app once from a terminal of your own.");
      ExitCode::SUCCESS
    }
    Err(why) => {
      eprintln!("Windows does not take it: {why}");
      ExitCode::FAILURE
    }
  }
}
