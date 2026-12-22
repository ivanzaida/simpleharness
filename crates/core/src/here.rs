//! Servers on this computer.

use reqwest::ClientBuilder;
use url::{Host, Url};

/// How a client gets to this server, the same for models, for MCP servers and for sign-ins. One on this computer is asked
/// without a proxy: that would look for the server on its own computer, and could read what is said and the key.
pub fn past_proxy(client: ClientBuilder, server: &Url) -> ClientBuilder {
  match is_here(server) {
    true => client.no_proxy(),
    false => client,
  }
}

/// By its spelling alone.
pub fn is_here(server: &Url) -> bool {
  match server.host() {
    Some(Host::Domain(name)) => {
      let name = name.trim_end_matches('.');
      name == "localhost" || name.ends_with(".localhost")
    }
    Some(Host::Ipv4(address)) => address.is_loopback(),
    Some(Host::Ipv6(address)) => address.to_canonical().is_loopback(),
    None => false,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn here_is_told_by_the_address() {
    for server in [
      "http://localhost:11434/v1",
      "https://LOCALHOST./v1",
      "http://models.localhost/",
      "http://127.0.0.1:8000",
      "http://127.1/",
      "http://[::1]:1234",
      "http://[::ffff:127.0.0.1]/",
    ] {
      assert!(is_here(&server.parse().unwrap()), "{server}");
    }
    for server in [
      "https://api.deepseek.com",
      "http://localhost.example.com/",
      "http://notlocalhost/",
      "http://192.168.1.5:11434",
      "http://128.0.0.1/",
      "http://[2001:db8::1]/",
    ] {
      assert!(!is_here(&server.parse().unwrap()), "{server}");
    }
  }
}
