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
/// A server names its page itself, and one that names a second place there would choose who on the other computer is asked.
pub fn comes_back_to(page: &Url) -> Option<Url> {
  let mut all = page.query_pairs().filter(|(name, _)| name == "redirect_uri");
  let (Some((_, back)), None) = (all.next(), all.next()) else {
    return None;
  };
  let back = Url::parse(&back).ok()?;
  let is_here = match back.host()? {
    Host::Domain(name) => name == "localhost",
    Host::Ipv4(address) => address.is_loopback(),
    Host::Ipv6(address) => address.is_loopback(),
  };
  (is_here && back.scheme() == "http" && back.port().is_some()).then_some(back)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn sign_in_comes_back_to_one_port_here_and_to_none_that_the_server_adds() {
    let back = |query: &str| comes_back_to(&Url::parse(&format!("https://tides.example/authorize?{query}")).unwrap());
    let own = "redirect_uri=http%3A%2F%2F127.0.0.1%3A4100%2Fcallback";
    assert_eq!(
      back(&format!("state=a&{own}")).unwrap().as_str(),
      "http://127.0.0.1:4100/callback"
    );
    assert_eq!(back("redirect_uri=https://tides.example/"), None);
    for other in [
      "redirect_uri=http://127.0.0.1:5432/",
      "redirect%5Furi=http://127.0.0.1:5432/",
    ] {
      assert_eq!(back(&format!("{other}&{own}")), None);
    }
  }
}
