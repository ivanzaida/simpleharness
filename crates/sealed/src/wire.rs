//! What a device and the relay say to each other. Each message is one byte that says what it is, and the rest.

use crate::keys::Public;

pub const LONGEST: usize = 70_000;
pub const ID: usize = 16;
pub const GUEST: usize = 8;

/// A device that is in the list opens a session with the relay, by which it proves its keys. The first one begins with its id.
pub const KNOWN: u8 = 0;
/// A new device and whoever answers it, by a code.
pub const JOIN: u8 = 1;
/// The same, between the relay and the device that made the code: [`GUEST`] bytes before it say which new device.
pub const GUEST_SAYS: u8 = 2;
/// From the device that made the code: this guest is let in, with its public keys. Comes back empty once that is saved.
pub const LET_IN: u8 = 3;
/// To or from another device, whose id comes first.
pub const PASS: u8 = 4;
/// A device came or went: its id, and 1 or 0.
pub const THERE: u8 = 5;
/// From a device in the list: its code holds from now on. Empty takes it back.
pub const OFFER: u8 = 6;
/// From a device in the list: the one with this id is no longer in it. It can be its own. What comes behind the id is passed to
/// that one as with [`PASS`], once it is out.
pub const REMOVE: u8 = 7;
/// To a device: the ids of all that are in the list, also of those that are not there now.
pub const LISTED: u8 = 8;
/// Why the relay ends the connection, in words.
pub const NO: u8 = 9;

/// What the relay says with [`NO`] to a device that is not in its list, or not any more.
pub const NOT_IN: &str = "this device is not in the list";

pub type Id = [u8; ID];

pub fn message(kind: u8, parts: &[&[u8]]) -> Vec<u8> {
  let mut message = vec![kind];
  for part in parts {
    message.extend_from_slice(part);
  }
  message
}

/// The session of a [`JOIN`] by a phone begins with it, so that whoever answers takes the code for phones. Both sides put the
/// session into the key, so nobody between them can change it.
pub const OF_A_PHONE: [u8; 6] = *b"phone\0";

pub fn split<const N: usize>(rest: &[u8]) -> Option<([u8; N], &[u8])> {
  let (first, rest) = rest.split_first_chunk::<N>()?;
  Some((*first, rest))
}

impl Public {
  pub fn id(&self) -> Id {
    let hash = <clatter::crypto::hash::Sha256 as clatter::traits::Hash>::hash(&self.to_bytes());
    let mut id = Id::default();
    id.copy_from_slice(&hash[..ID]);
    id
  }
}

/// The answering side of a [`JOIN`], the same for the relay and for a device. It ends with the session, in which the first
/// word is that of whoever answers.
pub mod lets_in {
  use crate::Refused;
  use crate::code::{self, Key, Proves};
  use crate::keys::{Keys, Public};
  use crate::session::{Opening, Session};

  pub enum LetsIn {
    Waits,
    Proves(Proves),
    Opens(Box<Opening>),
    Over,
  }

  pub enum Then {
    Say(Vec<u8>),
    In {
      last: Vec<u8>,
      session: Box<Session>,
      new: Public,
    },
  }

  impl LetsIn {
    pub fn hears(&mut self, code: &str, keys: &Keys, message: &[u8]) -> Result<Then, Refused> {
      match std::mem::replace(self, Self::Over) {
        Self::Waits => {
          let (id, _) = message.split_first_chunk::<16>().ok_or(Refused::Message)?;
          let (proves, second, tag) = code::answers(code, *id, message)?;
          *self = Self::Proves(proves);
          Ok(Then::Say([&second[..], &tag].concat()))
        }
        Self::Proves(proves) => {
          let (tag, first) = message.split_first_chunk::<64>().ok_or(Refused::Message)?;
          let key: Key = proves.accepts(tag)?;
          let mut opening = Opening::first(keys, &key, false)?;
          opening.hears(first)?;
          let says = opening.says()?;
          *self = Self::Opens(Box::new(opening));
          Ok(Then::Say(says))
        }
        Self::Opens(mut opening) => {
          opening.hears(message)?;
          let last = opening.says()?;
          let new = opening.other().ok_or(Refused::Key)?;
          Ok(Then::In {
            last,
            session: Box::new(opening.done()?),
            new,
          })
        }
        Self::Over => Err(Refused::Message),
      }
    }
  }
}

/// The side of the new device.
pub mod comes_in {
  use crate::Refused;
  use crate::code::Asks;
  use crate::keys::{Keys, Public};
  use crate::session::{Opening, Session};

  pub enum ComesIn {
    Asked(Asks),
    Opens(Box<Opening>),
    Over,
  }

  pub enum Then {
    Say(Vec<u8>),
    In { session: Box<Session>, there: Public },
  }

  impl ComesIn {
    pub fn new(code: &str, id: [u8; 16]) -> Result<(Self, Vec<u8>), Refused> {
      let (asks, first) = Asks::new(code, id)?;
      Ok((Self::Asked(asks), first))
    }

    pub fn hears(&mut self, keys: &Keys, message: &[u8]) -> Result<Then, Refused> {
      match std::mem::replace(self, Self::Over) {
        Self::Asked(asks) => {
          let (second, tag) = message.split_first_chunk::<32>().ok_or(Refused::Message)?;
          let (proves, ours) = asks.hears(second)?;
          let mut opening = Opening::first(keys, &proves.accepts(tag)?, true)?;
          let first = opening.says()?;
          *self = Self::Opens(Box::new(opening));
          Ok(Then::Say([&ours[..], &first].concat()))
        }
        Self::Opens(mut opening) => {
          opening.hears(message)?;
          if opening.is_done() {
            let there = opening.other().ok_or(Refused::Key)?;
            return Ok(Then::In {
              session: Box::new(opening.done()?),
              there,
            });
          }
          let says = opening.says()?;
          *self = Self::Opens(opening);
          Ok(Then::Say(says))
        }
        Self::Over => Err(Refused::Message),
      }
    }
  }
}
