//! CPace, then a tag from each side. Only who knows the code gets a key, and each attempt allows one guess.

use pake_cpace::{CPace, ChannelIdentifier, NoAD, SessionAD, SessionID, UnverifiedNegotiation};
use zeroize::Zeroizing;

use crate::Refused;

const WHO: ChannelIdentifier<'static> = ChannelIdentifier::identities_only(b"new device", b"device that is there");

pub type Key = Zeroizing<[u8; 32]>;

pub struct Asks(CPace);

pub struct Proves(UnverifiedNegotiation);

impl Asks {
  pub fn new(code: &str, id: SessionID) -> Result<(Self, Vec<u8>), Refused> {
    let asks = CPace::new(&id, code.as_bytes(), &WHO, &SessionAD { session_id: id }).map_err(|_| Refused::Random)?;
    let first = asks.message().to_vec();
    Ok((Self(asks), first))
  }

  /// Gives our proof as well, which goes to the other side.
  pub fn hears(self, second: &[u8]) -> Result<(Proves, [u8; 64]), Refused> {
    let (made, NoAD {}) = self.0.initiator_process_message(second.to_vec()).map_err(|_| Refused::Code)?;
    let tag = made.tag();
    Ok((Proves(made), tag))
  }
}

/// The answer and our proof. The key is only there once the other side has proved that it knows the code.
pub fn answers(code: &str, id: SessionID, first: &[u8]) -> Result<(Proves, Vec<u8>, [u8; 64]), Refused> {
  let (heard, theirs) = CPace::responder_process_message::<SessionAD>(first.to_vec()).map_err(|_| Refused::Code)?;
  if theirs.session_id != id {
    return Err(Refused::Code);
  }
  let ours = CPace::new(&id, code.as_bytes(), &WHO, &NoAD {}).map_err(|_| Refused::Random)?;
  let made = heard.finish(ours).map_err(|_| Refused::Code)?;
  let (second, tag) = (made.own_message().to_vec(), made.tag());
  Ok((Proves(made), second, tag))
}

impl Proves {
  pub fn accepts(self, tag: &[u8]) -> Result<Key, Refused> {
    let made = Zeroizing::new(self.0.verify_tag(tag).map_err(|_| Refused::Code)?);
    let mut key = Key::default();
    key.copy_from_slice(&made[..32]);
    Ok(key)
  }
}
