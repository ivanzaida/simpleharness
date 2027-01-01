use serde::{Deserialize, Serialize};
use url::{Host, Url};

/// An account by its id, a server by its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInTo {
  Account(String),
  Server(String),
}

/// What the browser gets for an address on its own computer, when the program that waits for it is on another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handed {
  pub status: u16,
  pub location: Option<Url>,
  pub kind: Option<String>,
  pub text: String,
}

/// Where the page sends the browser once the person is signed in. `None` if that is no port of the browser's own computer.
pub fn comes_back_to(page: &Url) -> Option<Url> {
  let (_, back) = page.query_pairs().find(|(name, _)| name == "redirect_uri")?;
  let back = Url::parse(&back).ok()?;
  let is_here = match back.host()? {
    Host::Domain(name) => name == "localhost",
    Host::Ipv4(address) => address.is_loopback(),
    Host::Ipv6(address) => address.is_loopback(),
  };
  (is_here && back.scheme() == "http" && back.port().is_some()).then_some(back)
}
