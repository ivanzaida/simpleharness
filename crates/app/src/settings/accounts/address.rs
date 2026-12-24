use std::sync::Arc;

use simpleharness_link::settings::base_of_an_api;
use simpleharness_ui::i18n::Words;
use url::{ParseError, Url};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
  Missing,
  NotWeb,
  Unreadable,
  HasSignIn,
  GoesOn,
}

impl Fault {
  pub fn says(self, words: &Words) -> Arc<str> {
    match self {
      Self::Missing => words.t("accounts.address_missing"),
      Self::NotWeb => words.t("accounts.address_not_web"),
      Self::Unreadable => words.t("accounts.address_unreadable"),
      Self::HasSignIn => words.t("accounts.address_has_sign_in"),
      Self::GoesOn => words.t("accounts.address_goes_on"),
    }
  }
}

/// Has to refuse all that the runner refuses: the keys for another site are removed before the runner sees the address.
pub fn read(typed: &str) -> Result<Url, Fault> {
  let address = match Url::parse(typed.trim()) {
    Ok(address) => address,
    Err(ParseError::RelativeUrlWithoutBase) if typed.trim().is_empty() => return Err(Fault::Missing),
    Err(ParseError::RelativeUrlWithoutBase) => return Err(Fault::NotWeb),
    Err(_) => return Err(Fault::Unreadable),
  };
  if !matches!(address.scheme(), "http" | "https") {
    return Err(Fault::NotWeb);
  }
  if !address.username().is_empty() || address.password().is_some() {
    return Err(Fault::HasSignIn);
  }
  if address.query().is_some() || address.fragment().is_some() {
    return Err(Fault::GoesOn);
  }
  Ok(base_of_an_api(address))
}

pub fn written(address: &Url) -> String {
  address.as_str().trim_end_matches('/').to_owned()
}
