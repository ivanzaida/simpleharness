//! This computer comes in by a code, which the log of the relay or another computer has given.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_sealed::keys::{Keys, Public};
use simpleharness_sealed::session::Session;
use simpleharness_sealed::wire::JOIN;
use simpleharness_sealed::wire::comes_in::{ComesIn, Then};
use url::Url;

use super::line::{Line, LineError};

/// The shortest is that of a phone.
const LEAST: usize = 6;

/// The first that a new device hears from whoever has let it in.
#[derive(Serialize, Deserialize)]
pub struct Welcome {
  pub relay: String,
}

pub struct Joined {
  pub keys: Keys,
  pub relay_key: Public,
  /// `None` if the relay itself has let it in.
  pub by: Option<Public>,
}

/// Also with spaces around it, with `https://` before it and with the code in groups.
pub fn split(line: &str) -> Option<(String, String)> {
  let line = line.trim();
  let line = line.strip_prefix("https://").unwrap_or(line);
  let (relay, code) = line.rsplit_once('/')?;
  let code: String = code
    .chars()
    .filter(|letter| !letter.is_whitespace() && *letter != '-')
    .collect();
  let is_address = !relay.is_empty()
    && !relay.contains(['/', '@', '?', '#', ' '])
    && Url::parse(&format!("https://{relay}")).is_ok_and(|url| url.host_str().is_some());
  let is_code = code.len() >= LEAST && code.bytes().all(|letter| letter.is_ascii_alphanumeric());
  (is_address && is_code).then(|| (relay.to_ascii_lowercase(), code.to_ascii_lowercase()))
}

pub async fn joins(relay: &str, code: &str) -> Result<Joined, Told> {
  let mut line = Line::new(relay)
    .await
    .map_err(|_| told!("devices.not_reached", relay = relay))?;
  let joined = with_code(&mut line, code).await;
  line.close().await;
  joined.map_err(|error| match error {
    LineError::No | LineError::Keys(_) => told!("devices.code_refused"),
    LineError::Closed => told!("devices.code_refused"),
    _ => told!("devices.not_reached", relay = relay),
  })
}

async fn with_code(line: &mut Line, code: &str) -> Result<Joined, LineError> {
  let keys = Keys::new()?;
  let mut id = [0; 16];
  getrandom::fill(&mut id).map_err(|_| LineError::Unknown)?;
  let (mut comes, first) = ComesIn::new(code, id)?;
  line.say(JOIN, &[&first]).await?;
  let mut talks: Option<(Box<Session>, Public)> = None;
  loop {
    let heard = line.hear().await?;
    let rest = heard.strip_prefix(&[JOIN]).ok_or(LineError::Unknown)?;
    let Some((session, there)) = &mut talks else {
      match comes.hears(&keys, rest)? {
        Then::Say(says) => line.say(JOIN, &[&says]).await?,
        Then::In { session, there } => talks = Some((session, there)),
      }
      continue;
    };
    let Some(said) = session.open(rest)? else { continue };
    let welcome: Welcome = serde_json::from_slice(&said).map_err(|_| LineError::Unknown)?;
    let relay_key = STANDARD.decode(welcome.relay).map_err(|_| LineError::Unknown)?;
    let relay_key = Public::from_bytes(&relay_key)?;
    let by = (relay_key != *there).then(|| there.clone());
    return Ok(Joined { keys, relay_key, by });
  }
}

#[cfg(test)]
mod tests {
  use super::split;

  #[test]
  fn line_is_read_however_it_was_copied() {
    let wanted = Some(("relay.kim.dev".to_owned(), "7hk2m9x4pqrs3tvw8yza".to_owned()));
    for line in [
      "relay.kim.dev/7hk2m9x4pqrs3tvw8yza",
      "  https://relay.kim.dev/7hk2m9x4pqrs3tvw8yza\r\n",
      "Relay.Kim.dev/7HK2M 9X4PQ-RS3TV W8YZA",
    ] {
      assert_eq!(split(line), wanted, "{line}");
    }
    assert_eq!(split("relay.kim.dev:8443/418 206").unwrap().0, "relay.kim.dev:8443");
  }

  #[test]
  fn what_is_no_line_is_refused() {
    for line in [
      "",
      "relay.kim.dev",
      "relay.kim.dev/",
      "/418206",
      "relay.kim.dev/41",
      "kim@relay.dev/418206",
      "a/b/418206",
      "relay.kim.dev/41820!",
    ] {
      assert_eq!(split(line), None, "{line}");
    }
  }
}
