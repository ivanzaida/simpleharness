//! What Codex says when a plan or a balance is used up. It is a sentence for a person and nothing else, taken here from
//! `protocol/src/error.rs` of Codex 0.164.0.

use std::time::SystemTime;

use jiff::ZonedDateTime;
use jiff::civil::{DateTime, Time};

use crate::agent::{AgentError, UsedUpModel};

/// With a limit of a single model, its name comes behind this.
const FOR_ONE_MODEL: &str = "You've hit your usage limit for ";

const USED_UP: [&str; 4] = [
  "You've hit your usage limit",
  "Your workspace is out of credits",
  "You hit your spend cap",
  // The balance of an API key.
  "Quota exceeded",
];

/// `None` if the message is about something else. `asked` is the id of the model that was asked, if that is known.
pub fn reached(message: &str, asked: Option<&str>) -> Option<AgentError> {
  // Codex writes a printer's apostrophe.
  let message = message.replace('\u{2019}', "'");
  if !USED_UP.iter().any(|beginning| message.starts_with(beginning)) {
    return None;
  }
  let model = message.strip_prefix(FOR_ONE_MODEL);
  let model = model.and_then(|rest| Some(rest.split_once(". ")?.0));
  Some(AgentError::AtLimit {
    agent: "Codex".into(),
    model: model.map(|name| UsedUpModel {
      name: name.into(),
      // The name is one for people, and comes from the server of OpenAI. Mostly it is the id in other letters.
      ran_as: asked.map(Into::into),
    }),
    until: until(&message, &ZonedDateTime::now()),
  })
}

/// The time behind "try again at", in the time zone of this computer: `7:54 PM` if it is today, else
/// `Dec 25th, 2026 6:54 PM`.
fn until(message: &str, now: &ZonedDateTime) -> Option<SystemTime> {
  let (_, said) = message.rsplit_once("ry again at ")?;
  let said = said.split('.').next()?;
  let at = match said.split_once(", ") {
    None => now.date().to_datetime(Time::strptime("%I:%M %p", said).ok()?),
    Some((day, rest)) => {
      let day = day.trim_end_matches(char::is_alphabetic);
      DateTime::strptime("%b %d %Y %I:%M %p", format!("{day} {rest}")).ok()?
    }
  };
  at.to_zoned_datetime(now.time_zone().clone())
    .ok()?
    .timestamp()
    .try_into()
    .ok()
}

#[cfg(test)]
mod tests {
  use super::until;
  use jiff::ZonedDateTime;

  #[test]
  fn codex_says_until_when() {
    let now: ZonedDateTime = "2026-12-22T18:54:10[Europe/Berlin]".parse().unwrap();
    for (said, expected) in [
      ("Try again at 7:54 PM.", Some("2026-12-22T19:54:00[Europe/Berlin]")),
      (
        "Visit us or try again at 12:05 AM. (more)",
        Some("2026-12-22T00:05:00[Europe/Berlin]"),
      ),
      (
        "or try again at Dec 25th, 2026 6:54 PM.",
        Some("2026-12-25T18:54:00[Europe/Berlin]"),
      ),
      (
        "or try again at Jan 1st, 2027 11:00 AM.",
        Some("2027-01-01T11:00:00[Europe/Berlin]"),
      ),
      // In summer the clocks are an hour ahead.
      (
        "or try again at Jun 2nd, 2027 11:00 AM.",
        Some("2027-06-02T11:00:00+02:00[Europe/Berlin]"),
      ),
      ("or try again later.", None),
      ("or try again at some other time.", None),
    ] {
      let expected = expected.map(|time| time.parse::<ZonedDateTime>().unwrap().timestamp().try_into().unwrap());
      assert_eq!(until(said, &now), expected, "{said}");
    }
  }
}
