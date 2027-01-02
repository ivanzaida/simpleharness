use clatter::crypto::cipher::ChaChaPoly;
use clatter::crypto::dh::X25519;
use clatter::crypto::hash::Sha512;
use clatter::crypto::kem::rust_crypto_ml_kem::MlKem768;
use clatter::handshakepattern::{noise_hybrid_kk, noise_hybrid_xx_psk3};
use clatter::traits::Handshaker;
use clatter::transportstate::TransportState;
use clatter::{HybridHandshake, HybridHandshakeParams};

use crate::Refused;
use crate::code::Key;
use crate::keys::{Keys, Public};

type Shake = HybridHandshake<X25519, MlKem768, MlKem768, ChaChaPoly, Sha512>;

const PROLOGUE: &[u8] = b"simpleharness relay, trial 1";
const LONGEST: usize = 65_535;
const TAG: usize = 16;
const PIECE: usize = LONGEST - TAG - 1;
const MOST: usize = 8 * 1024 * 1024;

pub struct Opening(Shake);

pub struct Session {
  transport: TransportState<ChaChaPoly, Sha512>,
  coming: Vec<u8>,
  is_over: bool,
}

impl Opening {
  /// The first time: the code has given both the same key, and each learns the lasting keys of the other.
  pub fn first(keys: &Keys, code: &Key, begins: bool) -> Result<Self, Refused> {
    let params = HybridHandshakeParams::new(noise_hybrid_xx_psk3(), begins)
      .with_prologue(PROLOGUE)
      .with_s(keys.dh.clone())
      .with_s_kem(keys.kem.clone());
    let mut shake = Shake::new(params).map_err(|_| Refused::Key)?;
    shake.push_psk(&code[..]);
    Ok(Self(shake))
  }

  pub fn again(keys: &Keys, other: &Public, begins: bool) -> Result<Self, Refused> {
    let params = HybridHandshakeParams::new(noise_hybrid_kk(), begins)
      .with_prologue(PROLOGUE)
      .with_s(keys.dh.clone())
      .with_s_kem(keys.kem.clone())
      .with_rs(other.dh)
      .with_rs_kem(other.kem.clone());
    Ok(Self(Shake::new(params).map_err(|_| Refused::Key)?))
  }

  pub fn says(&mut self) -> Result<Vec<u8>, Refused> {
    let mut message = vec![0; LONGEST];
    let length = self.0.write_message(&[], &mut message).map_err(|_| Refused::Message)?;
    message.truncate(length);
    Ok(message)
  }

  pub fn hears(&mut self, message: &[u8]) -> Result<(), Refused> {
    if message.len() > LONGEST {
      return Err(Refused::TooLong);
    }
    let mut nothing = [];
    let length = self
      .0
      .read_message(message, &mut nothing)
      .map_err(|_| Refused::Message)?;
    if let Some(short_lived) = self.0.get_remote_ephemeral() {
      Public {
        dh: *short_lived.dh(),
        kem: short_lived.kem().clone(),
      }
      .checked()?;
    }
    if let Some(other) = self.other() {
      other.checked()?;
    }
    (length == 0).then_some(()).ok_or(Refused::Message)
  }

  pub fn is_done(&self) -> bool {
    self.0.is_finished()
  }

  pub fn other(&self) -> Option<Public> {
    self.0.get_remote_static().map(|other| Public {
      dh: *other.dh(),
      kem: other.kem().clone(),
    })
  }

  /// Whoever has said the last message knows that the other has the right keys only once something came from it.
  pub fn done(self) -> Result<Session, Refused> {
    Ok(Session {
      transport: self.0.finalize().map_err(|_| Refused::Message)?,
      coming: Vec::new(),
      is_over: false,
    })
  }
}

impl Session {
  pub fn seal(&mut self, text: &[u8]) -> Result<Vec<Vec<u8>>, Refused> {
    if text.len() > MOST {
      return Err(Refused::TooLong);
    }
    let count = text.len().div_ceil(PIECE).max(1);
    (0..count)
      .map(|at| {
        let piece = &text[at * PIECE..text.len().min((at + 1) * PIECE)];
        let is_last = at + 1 == count;
        let plain = [&[u8::from(is_last)], piece].concat();
        self.transport.send_vec(&plain).map_err(|_| Refused::Message)
      })
      .collect()
  }

  /// Gives a text once its last piece is there. After an error the session takes nothing more.
  pub fn open(&mut self, message: &[u8]) -> Result<Option<Vec<u8>>, Refused> {
    if self.is_over {
      return Err(Refused::Message);
    }
    let opened = self.piece(message);
    self.is_over = opened.is_err();
    opened
  }

  fn piece(&mut self, message: &[u8]) -> Result<Option<Vec<u8>>, Refused> {
    if message.len() > LONGEST {
      return Err(Refused::TooLong);
    }
    if message.len() < TAG + 1 {
      return Err(Refused::Message);
    }
    let plain = self.transport.receive_vec(message).map_err(|_| Refused::Message)?;
    let (is_last, piece) = plain.split_first().ok_or(Refused::Message)?;
    if self.coming.len() + piece.len() > MOST {
      return Err(Refused::TooLong);
    }
    self.coming.extend_from_slice(piece);
    match is_last {
      0 => Ok(None),
      1 => Ok(Some(std::mem::take(&mut self.coming))),
      _ => Err(Refused::Message),
    }
  }
}
