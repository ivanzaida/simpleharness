use std::net::{Ipv4Addr, Ipv6Addr};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use simpleharness_ui::words::is_on_this_pc;
use url::{Host, Url};

use crate::web::agent::hands::Shared;

const FOR_A_SCRIPT_TO_FILL: &str = "about:blank";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Whose {
  Yours,
  OfProject(String),
  /// Each has one of its own, whose sign-ins end with it.
  AnAgents(u64),
}

impl Whose {
  pub fn of(address: &Url, project: Option<String>) -> Self {
    match is_on_this_pc(address) {
      true => Self::OfProject(project.unwrap_or_default()),
      false => Self::Yours,
    }
  }

  pub fn an_agents() -> Self {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    Self::AnAgents(NEXT.fetch_add(1, Ordering::Relaxed))
  }

  pub fn begins(&self) -> Shared {
    match self {
      Self::Yours => Shared::Not,
      Self::OfProject(_) | Self::AnAgents(_) => Shared::With,
    }
  }

  pub fn is_kept(&self) -> bool {
    !matches!(self, Self::AnAgents(_))
  }

  /// Of a folder only a number, for the browser takes few signs and no long names. It has to stay the same for good.
  pub fn profile(&self) -> String {
    match self {
      Self::Yours => "yours".to_owned(),
      // Several windows share one folder, and what is of the same name in it is the same.
      Self::AnAgents(number) => format!("agent-{}-{number}", process::id()),
      Self::OfProject(folder) => {
        const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0100_0000_01b3;
        let folder = folder.to_lowercase();
        let number = folder
          .bytes()
          .fold(BASIS, |number, byte| (number ^ u64::from(byte)).wrapping_mul(PRIME));
        format!("project-{number:016x}")
      }
    }
  }
}

pub fn is_web(address: &Url) -> bool {
  matches!(address.scheme(), "http" | "https") && address.has_host()
}

pub fn may_go_to(address: &str) -> bool {
  address == FOR_A_SCRIPT_TO_FILL || Url::parse(address).is_ok_and(|address| is_web(&address))
}

/// A window that a script fills has no address of its own.
pub fn may_open(window: &str) -> bool {
  window.is_empty() || may_go_to(window)
}

/// `None` for what is no address of a page: a search, a file, a script, the address of somebody's mail. None of it goes
/// anywhere.
pub fn typed(text: &str) -> Option<Url> {
  let text = text.trim();
  let has_scheme = |scheme: &str| {
    let begin = text.get(..scheme.len());
    begin.is_some_and(|begin| begin.eq_ignore_ascii_case(scheme))
  };
  let address = match has_scheme("http://") || has_scheme("https://") {
    true => Url::parse(text).ok()?,
    false => without_scheme(text)?,
  };
  is_web(&address).then(|| reachable(address))
}

fn without_scheme(text: &str) -> Option<Url> {
  let host_and_port = text.split(['/', '?', '#']).next()?;
  let (host, port) = match host_and_port.rsplit_once(':') {
    // The colons of `[::1]` are not before a port.
    Some((host, port)) if !port.ends_with(']') => (host, Some(port)),
    _ => (host_and_port, None),
  };
  let is_port = |port: &str| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit());
  let is_host = !host.is_empty() && !host.contains(['\\', '@']) && !host.contains(char::is_whitespace);
  if !is_host || !port.is_none_or(is_port) {
    return None;
  }
  let as_http = Url::parse(&format!("http://{text}")).ok()?;
  let is_name_of_a_site = matches!(as_http.host()?, Host::Domain(name) if name.contains('.'));
  // Who has a port of its own, a number or a short name is mostly at home, and speaks no `https`.
  match is_name_of_a_site && !is_on_this_pc(&as_http) && port.is_none_or(|port| port == "443") {
    true => Url::parse(&format!("https://{text}")).ok(),
    false => Some(as_http),
  }
}

/// Servers say `0.0.0.0` for all the addresses that they have, and to that nobody can go.
pub fn reachable(mut address: Url) -> Url {
  let here = match address.host() {
    Some(Host::Ipv4(number)) if number.is_unspecified() => Host::<String>::Ipv4(Ipv4Addr::LOCALHOST),
    Some(Host::Ipv6(number)) if number.is_unspecified() => Host::Ipv6(Ipv6Addr::LOCALHOST),
    _ => return address,
  };
  let _ = address.set_host(Some(&here.to_string()));
  address
}

pub fn is_same_page(one: &Url, other: &str) -> bool {
  let without_place = |mut address: Url| {
    address.set_fragment(None);
    address
  };
  Url::parse(other).is_ok_and(|other| without_place(one.clone()) == without_place(other))
}
