//! Keys and tokens.

use std::fmt;

/// A key or a token. It does not show itself in `{:?}`, so it cannot slip into a log together with what holds it.
/// It has no `==` either, which would tell by its time how much of a guess was right.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
  pub fn new(value: impl Into<String>) -> Self {
    Self(value.into())
  }

  /// The value itself, for the one place that sends it.
  pub fn reveal(&self) -> &str {
    &self.0
  }
}

impl fmt::Debug for Secret {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("Secret")
  }
}
