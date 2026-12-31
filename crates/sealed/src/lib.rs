pub mod code;
pub mod keys;
pub mod notice;
pub mod session;
pub mod wire;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Refused {
  #[error("the other side has not used the same code")]
  Code,
  #[error("a key is not one of ours")]
  Key,
  #[error("a message was changed, repeated, left out or put in another order")]
  Message,
  #[error("a message is too long")]
  TooLong,
  #[error("this side can't make random numbers")]
  Random,
}
