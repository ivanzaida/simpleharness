use std::process::ExitCode;

use jiff::ZonedDateTime;
use simpleharness_core::work::notices::{Notice, of_this_computer};
use simpleharness_link::address::Address;
use simpleharness_link::chat::ChatId;

const HINT: &str = if cfg!(windows) {
  "open the app once from a terminal of your own"
} else {
  "look at simpleharness under Notifications in the system's settings"
};

fn main() -> ExitCode {
  let mut given = std::env::args().skip(1);
  let chat = given
    .next()
    .and_then(|chat| chat.parse::<ChatId>().ok())
    .map(Address::from);
  let (Some(chat), away) = (chat, given.next()) else {
    eprintln!("Give the number of a chat, and `away` behind it to take its notice away.");
    return ExitCode::from(2);
  };
  let notices = of_this_computer();
  let done = match away.as_deref() {
    Some("away") => notices.take_away(&chat),
    _ => notices.show(&Notice {
      at: chat,
      what: "Claude Code is done".into(),
      of: "A \"trial\" & <by hand> \u{1f600} \u{b7} ferry-times".into(),
      words: Some(format!("Shown at {}.", ZonedDateTime::now().strftime("%H:%M:%S"))),
      stays: false,
    }),
  };
  match done {
    Ok(()) => {
      println!("The system has taken it. If nothing shows, {HINT}.");
      ExitCode::SUCCESS
    }
    Err(why) => {
      eprintln!("The system does not take it: {why}");
      ExitCode::FAILURE
    }
  }
}
