use clatter::KeyPair;
use clatter::bytearray::ByteArray;
use clatter::crypto::dh::X25519;
use clatter::crypto::kem::rust_crypto_ml_kem::MlKem768;
use clatter::traits::{Dh, Kem};
use zeroize::Zeroizing;

use crate::Refused;

type DhPublic = <X25519 as Dh>::PubKey;
type DhSecret = <X25519 as Dh>::PrivateKey;
type KemPublic = <MlKem768 as Kem>::PubKey;
type KemSecret = <MlKem768 as Kem>::SecretKey;

const DH: usize = 32;
const KEM_PUBLIC: usize = 1184;
const KEM_SECRET: usize = 2400;
pub const PUBLIC: usize = DH + KEM_PUBLIC;
pub const SECRET: usize = DH + KEM_SECRET;

/// Where FIPS 203 keeps the public key inside the secret one.
const PUBLIC_IN_SECRET: usize = 1152;

pub struct Keys {
  pub(crate) dh: KeyPair<DhPublic, DhSecret>,
  pub(crate) kem: KeyPair<KemPublic, KemSecret>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Public {
  pub(crate) dh: DhPublic,
  pub(crate) kem: KemPublic,
}

impl Keys {
  pub fn new() -> Result<Self, Refused> {
    Ok(Self {
      dh: X25519::genkey().map_err(|_| Refused::Random)?,
      kem: MlKem768::genkey().map_err(|_| Refused::Random)?,
    })
  }

  pub fn public(&self) -> Public {
    Public {
      dh: self.dh.public,
      kem: self.kem.public.clone(),
    }
  }

  pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(SECRET));
    bytes.extend_from_slice(self.dh.secret.as_slice());
    bytes.extend_from_slice(self.kem.secret.as_slice());
    bytes
  }

  pub fn from_bytes(bytes: &[u8]) -> Result<Self, Refused> {
    if bytes.len() != SECRET {
      return Err(Refused::Key);
    }
    let (dh, kem) = bytes.split_at(DH);
    let secret = DhSecret::from_slice(dh);
    let public = &kem[PUBLIC_IN_SECRET..PUBLIC_IN_SECRET + KEM_PUBLIC];
    check(public)?;
    Ok(Self {
      dh: KeyPair {
        public: X25519::pubkey(&secret),
        secret,
      },
      kem: KeyPair {
        public: KemPublic::from_slice(public),
        secret: KemSecret::from_slice(kem),
      },
    })
  }
}

impl Public {
  pub fn to_bytes(&self) -> Vec<u8> {
    [self.dh.as_slice(), self.kem.as_slice()].concat()
  }

  pub fn from_bytes(bytes: &[u8]) -> Result<Self, Refused> {
    if bytes.len() != PUBLIC {
      return Err(Refused::Key);
    }
    let (dh, kem) = bytes.split_at(DH);
    Self {
      dh: DhPublic::from_slice(dh),
      kem: KemPublic::from_slice(kem),
    }
    .checked()
  }

  pub(crate) fn checked(self) -> Result<Self, Refused> {
    check(self.kem.as_slice())?;
    if self.dh == [0; DH] {
      return Err(Refused::Key);
    }
    Ok(self)
  }
}

/// The check of FIPS 203, 7.2, which `ml-kem` 0.2 leaves out: each number of 12 bits is below 3329.
fn check(kem: &[u8]) -> Result<(), Refused> {
  let (numbers, _seed) = kem.split_at(KEM_PUBLIC - 32);
  let fits = numbers.chunks_exact(3).all(|three| {
    let first = u16::from(three[0]) | (u16::from(three[1] & 0x0f) << 8);
    let second = u16::from(three[1] >> 4) | (u16::from(three[2]) << 4);
    first < 3329 && second < 3329
  });
  fits.then_some(()).ok_or(Refused::Key)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::session::Opening;

  fn opens(comes: &Keys, known_as: &Public) -> Result<(), Refused> {
    let computer = Keys::new()?;
    let mut there = Opening::again(&computer, known_as, false)?;
    let mut comes = Opening::again(comes, &computer.public(), true)?;
    there.hears(&comes.says()?)?;
    comes.hears(&there.says()?)?;
    let sealed = comes.done()?.seal(b"here")?;
    there.done()?.open(&sealed[0]).map(drop)
  }

  /// The stranger says the right public keys, so only the secret that is missing can stop it. Each has to do that alone, or
  /// the two were not used together.
  #[test]
  fn half_of_the_right_secrets_is_not_enough() {
    let (phone, stranger) = (Keys::new().unwrap(), Keys::new().unwrap());
    let (own, strange) = (phone.to_bytes(), stranger.to_bytes());
    let mixed = |bytes: Vec<u8>| {
      let mut keys = Keys::from_bytes(&bytes).unwrap();
      keys.dh.public = phone.dh.public;
      assert_eq!(keys.public(), phone.public());
      keys
    };
    assert_eq!(opens(&mixed(own.to_vec()), &phone.public()), Ok(()));
    let public = DH + PUBLIC_IN_SECRET;
    for half in [
      [&own[..DH], &strange[DH..public], &own[public..]].concat(),
      [&strange[..DH], &own[DH..]].concat(),
    ] {
      assert_eq!(opens(&mixed(half), &phone.public()), Err(Refused::Message));
    }
  }
}
