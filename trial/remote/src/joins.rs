//! A new device comes in by a code, which the relay or a computer that is there already has given.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use secret::keys::{Keys, Public};
use secret::session::Session;
use secret::wire::comes_in::{ComesIn, Then};
use secret::wire::{JOIN, NO};
use serde_json::Value;

use crate::Any;
use crate::kept::{Device, Kept};
use crate::line::Line;

pub async fn joins(folder: &Path, line: &str) -> Any<String> {
  if folder.join("remote.json").exists() {
    return Err("this one is connected already".into());
  }
  let (relay, code) = line.rsplit_once('/').ok_or("this is not a line such as relay.example/418206")?;
  let keys = Keys::new()?;
  let mut id = [0; 16];
  getrandom::fill(&mut id).map_err(|_| "no random numbers")?;
  let (mut comes, first) = ComesIn::new(code, id)?;
  let mut line = Line::new(relay).await?;
  line.say(JOIN, &[&first]).await?;
  let mut talks: Option<(Session, Public)> = None;
  loop {
    let heard = line.hear().await?;
    let rest = match heard.split_first() {
      Some((&JOIN, rest)) => rest,
      Some((&NO, why)) => return Err(String::from_utf8_lossy(why).into()),
      _ => return Err("the relay says something unknown".into()),
    };
    let Some((session, there)) = &mut talks else {
      match comes.hears(&keys, rest)? {
        Then::Say(says) => line.say(JOIN, &[&says]).await?,
        Then::In { session, there } => talks = Some((*session, there)),
      }
      continue;
    };
    let Some(said) = session.open(rest)? else { continue };
    let said: Value = serde_json::from_slice(&said)?;
    let relay_key = Public::from_bytes(&STANDARD.decode(said["relay"].as_str().ok_or("the relay is not named")?)?)?;
    let mut kept = Kept::new(relay, &keys, &relay_key)?;
    let mut with = relay.to_owned();
    if relay_key != *there {
      with = said["name"].as_str().unwrap_or("a computer").to_owned();
      kept.devices.push(Device {
        key: STANDARD.encode(there.to_bytes()),
        name: with.clone(),
        is_computer: true,
        notice_key: said["notice_key"].as_str().unwrap_or_default().into(),
      });
    }
    kept.save(folder)?;
    return Ok(with);
  }
}
