//! What goes inside a notice, so that neither the relay nor the service that delivers it can read it. The key came over a session.

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::Refused;

const NONCE: usize = 24;

pub type Key = Zeroizing<[u8; 32]>;

pub fn key() -> Key {
  let mut key = Key::default();
  key.copy_from_slice(&XChaCha20Poly1305::generate_key(&mut OsRng));
  key
}

pub fn seal(key: &[u8; 32], text: &[u8]) -> Result<Vec<u8>, Refused> {
  let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
  let sealed = XChaCha20Poly1305::new(key.into())
    .encrypt(&nonce, text)
    .map_err(|_| Refused::TooLong)?;
  Ok([nonce.as_slice(), &sealed].concat())
}

pub fn open(key: &[u8; 32], sealed: &[u8]) -> Result<Vec<u8>, Refused> {
  if sealed.len() < NONCE {
    return Err(Refused::Message);
  }
  let (nonce, sealed) = sealed.split_at(NONCE);
  XChaCha20Poly1305::new(key.into())
    .decrypt(XNonce::from_slice(nonce), sealed)
    .map_err(|_| Refused::Message)
}
