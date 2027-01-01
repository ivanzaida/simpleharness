//! CPace, then a tag from each side. Only who knows the code gets a key, and each attempt allows one guess.

use pake_cpace::{CPace, ChannelIdentifier, NoAD, SessionAD, SessionID, UnverifiedNegotiation};
use zeroize::Zeroizing;

use crate::Refused;

const WHO: ChannelIdentifier<'static> = ChannelIdentifier::identities_only(b"new device", b"device that is there");

pub type Key = Zeroizing<[u8; 32]>;

/// Without letters that look like another one. 32 of them, so that each byte gives one without a preference.
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// For a computer, where it is pasted: a hundred random bits, which nobody guesses in any number of tries.
pub fn to_paste() -> Result<String, Refused> {
  let mut bytes = [0; 20];
  getrandom::fill(&mut bytes).map_err(|_| Refused::Random)?;
  Ok(
    bytes
      .iter()
      .map(|byte| char::from(LETTERS[usize::from(byte % 32)]))
      .collect(),
  )
}

const OF_THE_LOG: &str = "first";

/// One that a relay gives to the very first device. It says so itself, that nobody takes it for that of a computer by mistake.
/// It is no proof: a relay that means harm writes what it likes.
pub fn for_the_log() -> Result<String, Refused> {
  Ok(format!("{OF_THE_LOG}{}", to_paste()?))
}

pub fn is_from_the_log(code: &str) -> bool {
  code.starts_with(OF_THE_LOG) && code.len() == OF_THE_LOG.len() + 20
}

/// For a phone, where it is typed. Whoever makes it has to allow only a few tries: the relay counts none, and could be the one
/// that guesses.
pub fn to_type() -> Result<String, Refused> {
  loop {
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes).map_err(|_| Refused::Random)?;
    let number = u32::from_le_bytes(bytes);
    // Above that, the first codes would come more often than the last.
    if number < 4_294_000_000 {
      return Ok(format!("{:06}", number % 1_000_000));
    }
  }
}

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
    let (made, NoAD {}) = self
      .0
      .initiator_process_message(second.to_vec())
      .map_err(|_| Refused::Code)?;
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
