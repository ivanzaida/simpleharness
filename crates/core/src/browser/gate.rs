//! What a page may reach. Every connection of a call goes through a gate of its own.
//!
//! The browser is told that the gate is its proxy (SOCKS 5, RFC 1928), so it looks up no name and opens no connection by
//! itself: not for a redirect, a script, a worker, a WebSocket or a window that a page opens. The address that a name leads
//! to is looked at here, where the connection is made, so a name that changes its address in between gains nothing.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream, lookup_host};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;

const LOOKING_UP: Duration = Duration::from_secs(10);
const CONNECTING: Duration = Duration::from_secs(15);
/// A host with several addresses gets the next one tried after this, beside those before it (RFC 8305).
const HEAD_START: Duration = Duration::from_millis(250);
/// What one call may load, as it comes over the line.
const MOST_LOADED: u64 = 100 * 1024 * 1024;

/// How far away something is. The nearer comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Zone {
  /// This computer.
  Here,
  /// The local network.
  Network,
  World,
}

/// A net for tests. It is asked before the real one.
pub trait Net: Send + Sync {
  /// Somebody wants to go to this host: a page, or the browser itself, which gets nowhere.
  fn asked(&self, host: &str, port: u16, by_page: bool);
  /// Where a name leads. `None` for what the system says.
  fn find(&self, host: &str) -> Option<Vec<IpAddr>>;
  /// Where a connection to this address goes in truth.
  fn reach(&self, address: SocketAddr) -> SocketAddr;
}

/// Edge 159 asks its maker something there, probably about shopping, and does it on the way of a page. No switch that was
/// found keeps it from that. Pages with something from there in them are shown without it.
const NOT_THE_PAGES: &str = "www.bing.com";

/// Where the page of a call may go.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
  /// The one that was asked for, as [`plain`] writes it.
  host: String,
  /// Where that one was when it was asked for, and where it has to stay. A name can lead elsewhere a moment later, and
  /// would take the rights of its first address along.
  zone: Zone,
  /// Nothing else that is nearer than this.
  from: Zone,
}

/// Why something was not reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
  NotFound,
  /// It is nearer than the page may go.
  Near(IpAddr),
  /// The host of the page itself is somewhere else than a moment ago.
  Moved(IpAddr),
  /// Nobody listens at that port.
  Refused,
  TooSlow,
  /// The call has loaded as much as it may.
  TooMuch,
  Other(String),
}

/// The way to a host, and the address that it leads to. If a host has addresses in several zones, the farthest counts.
pub async fn way(host: &str, port: u16, net: Option<&dyn Net>) -> Result<(Way, IpAddr), Failure> {
  let found = find(host, port, net).await?;
  let zones = found.into_iter().map(|address| (zone(address.ip()), address.ip()));
  let (zone, ip) = zones.max_by_key(|(zone, _)| *zone).ok_or(Failure::NotFound)?;
  // Behind a name of the web is somebody of the web, also when it leads into the house. Their page is read, for it was
  // asked for, but it gets nobody else there.
  let from = if anybodys(host) { Zone::World } else { zone };
  let host = plain(host);
  Ok((Way { host, zone, from }, ip))
}

impl Way {
  pub fn zone(&self) -> Zone {
    self.zone
  }

  fn allows(&self, host: &str, ip: IpAddr) -> Result<(), Failure> {
    let zone = zone(ip);
    if plain(host) == self.host {
      return if zone == self.zone {
        Ok(())
      } else {
        Err(Failure::Moved(ip))
      };
    }
    if zone < self.from {
      Err(Failure::Near(ip))
    } else {
      Ok(())
    }
  }
}

/// One spelling for each host: `[::1]`, `LOCALHOST.` and `127.1` are written in other ways too.
fn plain(host: &str) -> String {
  let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
  let ip = host.parse::<IpAddr>().map(|ip| ip.to_canonical().to_string());
  ip.unwrap_or_else(|_| host.to_ascii_lowercase())
}

/// Whether anybody could have got this name for themselves and made it lead here. Not those that are kept for use in a
/// house or on a computer (RFC 6761, 6762, 8375, and what `.internal` was set aside for). Of `arpa` that is only
/// `home.arpa`: who holds addresses has a zone in `ip6.arpa` and can write into it what they like.
pub fn anybodys(host: &str) -> bool {
  const KEPT: [&str; 9] = [
    "localhost",
    "test",
    "local",
    "internal",
    "lan",
    "home",
    "corp",
    "intranet",
    "private",
  ];
  let host = plain(host);
  match host.rsplit_once('.') {
    Some((rest, last)) => {
      let house = last == "arpa" && (rest == "home" || rest.ends_with(".home"));
      host.parse::<IpAddr>().is_err() && !house && !KEPT.contains(&last)
    }
    None => false,
  }
}

/// Names that have one meaning everywhere are not looked up (RFC 6761).
async fn find(host: &str, port: u16, net: Option<&dyn Net>) -> Result<Vec<SocketAddr>, Failure> {
  let host = host.trim_start_matches('[').trim_end_matches(']');
  if let Ok(ip) = host.parse::<IpAddr>() {
    return Ok(vec![(ip, port).into()]);
  }
  if let Some(found) = net.and_then(|net| net.find(host)) {
    return Ok(found.into_iter().map(|ip| (ip, port).into()).collect());
  }
  let name = plain(host);
  if name == "localhost" || name.ends_with(".localhost") {
    let both: [IpAddr; 2] = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
    return Ok(both.map(|ip| (ip, port).into()).into());
  }
  if name.ends_with(".invalid") {
    return Err(Failure::NotFound);
  }
  let found = timeout(LOOKING_UP, lookup_host((host, port))).await;
  let found = found.map_err(|_| Failure::TooSlow)?.map_err(|_| Failure::NotFound)?;
  Ok(found.collect())
}

/// Where an address is, seen from this computer.
fn zone(ip: IpAddr) -> Zone {
  let zone = zone_by_number(ip);
  // Our own address in the network, or one of the world's: a service that listens on it is here all the same. Nothing is
  // sent for this; the system only says from which address it would send.
  let any: IpAddr = match ip {
    IpAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
    IpAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
  };
  let ours = UdpSocket::bind((any, 0)).and_then(|socket| {
    socket.connect((ip, 9))?;
    socket.local_addr()
  });
  match (ours.map(|ours| ours.ip()), ip) {
    (Ok(ours), _) if ours == ip => Zone::Here,
    // With IPv6 the neighbours have addresses of the world too. They share the first half of ours.
    (Ok(IpAddr::V6(ours)), IpAddr::V6(ip)) if ours.segments()[..4] == ip.segments()[..4] => zone.min(Zone::Network),
    _ => zone,
  }
}

fn zone_by_number(ip: IpAddr) -> Zone {
  match ip {
    IpAddr::V4(ip) => match ip.octets() {
      [0 | 127, ..] => Zone::Here,
      // Shared by the customers of a provider, and used by Tailscale for the computers of one person.
      [100, 64..=127, ..] => Zone::Network,
      [192, 0, 0, _] | [224..=255, ..] => Zone::Network,
      _ if ip.is_private() || ip.is_link_local() => Zone::Network,
      // 198.18.0.0/15 too, although it is meant for measurements: some VPN programs let every name lead there.
      _ => Zone::World,
    },
    IpAddr::V6(ip) => {
      let parts = ip.segments();
      let inner = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        zone_by_number(Ipv4Addr::new(a, b, c, d).into())
      };
      match parts {
        [0, 0, 0, 0, 0, 0, 0, 0 | 1] => Zone::Here,
        // Addresses of IPv4 in those of IPv6: as they are, and through a translator (NAT64, 6to4).
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low] | [0x64, 0xff9b, _, _, _, _, high, low] | [0x2002, high, low, ..] => {
          inner(high, low)
        }
        [0xfc00..=0xfdff | 0xfe80..=0xffff, ..] => Zone::Network,
        _ => Zone::World,
      }
    }
  }
}

/// The way out for one call. Dropping it ends all its connections.
pub struct Gate {
  port: u16,
  rules: Arc<Rules>,
  _work: AbortOnDropHandle<()>,
}

struct Rules {
  /// `None` lets nothing through.
  way: Option<Way>,
  net: Option<Arc<dyn Net>>,
  loaded: AtomicU64,
  failures: Mutex<HashMap<(String, u16), Failure>>,
}

impl Gate {
  pub async fn open(way: Option<Way>, net: Option<Arc<dyn Net>>) -> io::Result<Self> {
    let place = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = place.local_addr()?.port();
    let rules = Arc::new(Rules {
      way,
      net,
      loaded: AtomicU64::new(0),
      failures: Mutex::default(),
    });
    Ok(Self {
      port,
      rules: rules.clone(),
      _work: AbortOnDropHandle::new(tokio::spawn(serve(place, rules))),
    })
  }

  pub fn port(&self) -> u16 {
    self.port
  }

  /// Why the last connection to this host failed, if it did. The browser only says that its proxy refused.
  pub fn failure(&self, host: &str, port: u16) -> Option<Failure> {
    self.rules.failures().get(&(plain(host), port)).cloned()
  }
}

impl Rules {
  fn failures(&self) -> std::sync::MutexGuard<'_, HashMap<(String, u16), Failure>> {
    self.failures.lock().unwrap_or_else(PoisonError::into_inner)
  }

  async fn reach(&self, host: &str, port: u16) -> Result<TcpStream, Failure> {
    let net = self.net.as_deref();
    if let Some(net) = net {
      net.asked(host, port, self.way.is_some());
    }
    let Some(way) = &self.way else {
      return Err(Failure::Other("the browser itself gets nowhere".into()));
    };
    if plain(host) == NOT_THE_PAGES && way.host != NOT_THE_PAGES {
      return Err(Failure::Other("the browser asks for that itself".into()));
    }
    let mut allowed = Vec::new();
    let mut refused = Failure::NotFound;
    for address in find(host, port, net).await? {
      match way.allows(host, address.ip()) {
        Ok(()) => allowed.push(net.map_or(address, |net| net.reach(address))),
        Err(failure) => refused = failure,
      }
    }
    if allowed.is_empty() {
      return Err(refused);
    }
    let tries = allowed.iter().zip(0..).map(|(address, turn)| async move {
      sleep(HEAD_START * turn).await;
      TcpStream::connect(address).await
    });
    let mut tries = tries.collect::<FuturesUnordered<_>>();
    let first = async {
      let mut failure = Failure::NotFound;
      while let Some(tried) = tries.next().await {
        match tried {
          Ok(stream) => return Ok(stream),
          Err(error) if error.kind() == ErrorKind::ConnectionRefused => failure = Failure::Refused,
          Err(error) if error.kind() == ErrorKind::TimedOut => failure = Failure::TooSlow,
          Err(error) => failure = Failure::Other(error.to_string()),
        }
      }
      Err(failure)
    };
    timeout(CONNECTING, first).await.unwrap_or(Err(Failure::TooSlow))
  }
}

async fn serve(place: TcpListener, rules: Arc<Rules>) {
  let mut open = JoinSet::new();
  loop {
    tokio::select! {
      came = place.accept() => match came {
        Ok((stream, _)) => {
          let rules = rules.clone();
          open.spawn(async move {
            // A connection that breaks is the browser's to notice.
            let _ = pass(stream, &rules).await;
          });
        }
        Err(error) => {
          tracing::warn!(%error, "the browser's gate took no connection");
          sleep(Duration::from_millis(50)).await;
        }
      },
      Some(_) = open.join_next() => {}
    }
  }
}

/// One connection: a greeting, a request, its answer, then bytes both ways.
async fn pass(mut browser: TcpStream, rules: &Rules) -> io::Result<()> {
  let [version, methods] = read(&mut browser).await?;
  if version != 5 {
    return Err(ErrorKind::InvalidData.into());
  }
  browser.read_exact(&mut vec![0; methods.into()]).await?;
  browser.write_all(&[5, 0]).await?;

  let [_, command, _, kind] = read(&mut browser).await?;
  let host = match kind {
    1 => Ipv4Addr::from(read::<4>(&mut browser).await?).to_string(),
    4 => Ipv6Addr::from(read::<16>(&mut browser).await?).to_string(),
    3 => {
      let [length] = read(&mut browser).await?;
      let mut name = vec![0; length.into()];
      browser.read_exact(&mut name).await?;
      String::from_utf8(name).map_err(|_| ErrorKind::InvalidData)?
    }
    _ => return Err(ErrorKind::InvalidData.into()),
  };
  let port = u16::from_be_bytes(read(&mut browser).await?);

  // Only connections: it asks for nothing else, and what it does not ask for it does not get.
  let reached = match command {
    1 if rules.loaded.load(Ordering::Relaxed) >= MOST_LOADED => Err(Failure::TooMuch),
    1 => rules.reach(&host, port).await,
    _ => return Err(ErrorKind::Unsupported.into()),
  };
  let said = match &reached {
    Ok(_) => 0,
    Err(Failure::Near(_) | Failure::Moved(_) | Failure::TooMuch) => 2,
    Err(Failure::Refused) => 5,
    Err(_) => 4,
  };
  if let Err(failure) = &reached {
    rules.failures().insert((plain(&host), port), failure.clone());
  }
  browser.write_all(&[5, said, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
  let Ok(host) = reached else { return Ok(()) };
  let (from_browser, to_browser) = browser.into_split();
  let (from_host, to_host) = host.into_split();
  let nothing = AtomicU64::new(0);
  tokio::try_join!(
    pump(from_browser, to_host, &nothing),
    pump(from_host, to_browser, &rules.loaded)
  )?;
  Ok(())
}

async fn read<const N: usize>(from: &mut TcpStream) -> io::Result<[u8; N]> {
  let mut bytes = [0; N];
  from.read_exact(&mut bytes).await?;
  Ok(bytes)
}

/// Stops with an error once `passed` is more than a call may load.
async fn pump(mut from: OwnedReadHalf, mut to: OwnedWriteHalf, passed: &AtomicU64) -> io::Result<()> {
  let mut buffer = vec![0; 16 * 1024];
  loop {
    let read = from.read(&mut buffer).await?;
    if read == 0 {
      return to.shutdown().await;
    }
    if passed.fetch_add(read as u64, Ordering::Relaxed) > MOST_LOADED {
      return Err(ErrorKind::QuotaExceeded.into());
    }
    to.write_all(&buffer[..read]).await?;
  }
}

#[cfg(test)]
mod tests {
  use tokio::net::TcpSocket;

  use super::*;

  #[test]
  fn web_gate_knows_how_far_an_address_is() {
    let is = |address: &str| zone_by_number(address.parse().unwrap());
    for here in [
      "127.0.0.1",
      "127.9.9.9",
      "0.0.0.0",
      "::1",
      "::",
      "::ffff:127.0.0.1",
      "64:ff9b::7f00:1",
    ] {
      assert_eq!(is(here), Zone::Here, "{here}");
    }
    for near in [
      "10.1.2.3",
      "172.16.0.1",
      "172.31.255.255",
      "192.168.1.1",
      "169.254.169.254",
      "100.100.0.1",
      "224.0.0.251",
      "255.255.255.255",
      "fe80::1",
      "fd12::1",
      "ff02::fb",
      "::ffff:192.168.1.1",
      "2002:c0a8:101::1",
      "64:ff9b::a00:1",
    ] {
      assert_eq!(is(near), Zone::Network, "{near}");
    }
    for far in [
      "1.1.1.1",
      "172.32.0.1",
      "100.128.0.1",
      "198.18.0.7",
      "2606:4700::1111",
      "::ffff:8.8.8.8",
    ] {
      assert_eq!(is(far), Zone::World, "{far}");
    }
  }

  #[test]
  fn web_gate_tells_public_names_from_those_of_a_house() {
    for name in [
      "example.com",
      "a.b.dev.",
      "localhost.evil.com",
      "8.b.d.0.1.0.0.2.ip6.arpa",
      "1.168.192.in-addr.arpa",
      "nothome.arpa",
    ] {
      assert!(anybodys(name), "{name}");
    }
    for name in [
      "localhost",
      "app.localhost",
      "nas",
      "shop.test",
      "printer.local",
      "router.home.arpa",
      "home.arpa.",
      "10.0.0.1",
      "[::1]",
    ] {
      assert!(!anybodys(name), "{name}");
    }
  }

  /// A connection through the gate, as the browser would open it, and what the gate says to it.
  async fn through(gate: &Gate, host: &str, port: u16) -> (TcpStream, u8) {
    let mut stream = TcpStream::connect(("127.0.0.1", gate.port())).await.unwrap();
    stream.write_all(&[5, 1, 0]).await.unwrap();
    assert_eq!(read(&mut stream).await.unwrap(), [5, 0]);
    let mut request = vec![5, 1, 0, 3, host.len() as u8];
    request.extend(host.as_bytes());
    request.extend(port.to_be_bytes());
    stream.write_all(&request).await.unwrap();
    let answer: [u8; 10] = read(&mut stream).await.unwrap();
    (stream, answer[1])
  }

  fn from(zone: Zone) -> Option<Way> {
    Some(Way {
      host: "asked.example".into(),
      zone,
      from: zone,
    })
  }

  /// Names that lead somewhere else each time, and hosts far away that are in truth at a port of this computer.
  struct Staged {
    answers: Mutex<HashMap<&'static str, Vec<IpAddr>>>,
    port: u16,
  }

  impl Staged {
    fn new<const N: usize>(port: u16, answers: [(&'static str, &[&str]); N]) -> Arc<Self> {
      let answers = answers.map(|(host, ips)| (host, ips.iter().map(|ip| ip.parse().unwrap()).collect()));
      Arc::new(Self {
        answers: Mutex::new(answers.into()),
        port,
      })
    }
  }

  impl Net for Staged {
    fn asked(&self, _: &str, _: u16, _: bool) {}

    fn find(&self, host: &str) -> Option<Vec<IpAddr>> {
      let mut answers = self.answers.lock().unwrap();
      let answers = answers.get_mut(host)?;
      Some(vec![if answers.len() > 1 {
        answers.remove(0)
      } else {
        answers[0]
      }])
    }

    fn reach(&self, address: SocketAddr) -> SocketAddr {
      let far = zone(address.ip()) == Zone::World;
      if far {
        ([127, 0, 0, 1], self.port).into()
      } else {
        address
      }
    }
  }

  #[tokio::test]
  async fn web_gate_a_name_takes_no_rights_along_to_another_address() {
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = service.local_addr().unwrap().port();
    let (here, house, far) = ("127.0.0.1", "10.0.0.7", "203.0.113.7");
    for (asked, now) in [
      // First here, for its rights, and then at its own server, for its page.
      (here, far),
      (house, far),
      (house, here),
      (far, here),
      (far, far),
      (here, here),
    ] {
      let moved = (asked != now).then(|| Failure::Moved(now.parse().unwrap()));
      let net = Staged::new(port, [("evil.example", &[asked, now]), ("nas", &[asked, now])]);
      for host in ["evil.example", "nas"] {
        let (way, _) = way(host, port, Some(&*net)).await.unwrap();
        let gate = Gate::open(Some(way), Some(net.clone())).await.unwrap();
        let (_open, answer) = through(&gate, host, port).await;
        assert_eq!(answer == 0, moved.is_none(), "{host}: {asked}, {now}");
        assert_eq!(gate.failure(host, port), moved, "{host}: {asked}, {now}");
      }
    }
  }

  #[tokio::test]
  async fn web_gate_a_name_of_the_web_gets_only_itself_in_the_house() {
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = service.local_addr().unwrap().port();
    let net = Staged::new(port, [("wiki.example", &["127.0.0.1"]), ("app.test", &["127.0.0.1"])]);
    for (host, others) in [("wiki.example", 2), ("app.test", 0)] {
      let (way, _) = way(host, port, Some(&*net)).await.unwrap();
      let gate = Gate::open(Some(way), Some(net.clone())).await.unwrap();
      assert_eq!(through(&gate, host, port).await.1, 0);
      assert_eq!(through(&gate, "127.0.0.1", port).await.1, others, "{host}");
    }
  }

  #[tokio::test]
  async fn web_gate_lets_nobody_from_afar_come_near() {
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = service.local_addr().unwrap().port();
    for zone in [Zone::World, Zone::Network] {
      let gate = Gate::open(from(zone), None).await.unwrap();
      for host in [
        "127.0.0.1",
        "localhost",
        "a.localhost",
        "LOCALHOST.",
        "::ffff:127.0.0.1",
      ] {
        assert_eq!(through(&gate, host, port).await.1, 2, "{host}");
        assert!(matches!(gate.failure(host, port), Some(Failure::Near(_))), "{host}");
      }
    }
    let gate = Gate::open(from(Zone::World), None).await.unwrap();
    assert_eq!(through(&gate, "192.168.255.254", 80).await.1, 2);
    // The browser itself gets nowhere at all.
    let nowhere = Gate::open(None, None).await.unwrap();
    assert_eq!(through(&nowhere, "127.0.0.1", port).await.1, 4);
    let nothing_came = timeout(Duration::from_millis(100), service.accept()).await;
    assert!(nothing_came.is_err());
  }

  #[tokio::test]
  async fn web_gate_the_browser_asks_nothing_in_the_name_of_a_page() {
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = service.local_addr().unwrap().port();
    let net = Staged::new(
      port,
      [("www.bing.com", &["203.0.113.7"]), ("a.example", &["203.0.113.8"])],
    );
    for (asked, answer) in [("a.example", 4), ("www.bing.com", 0)] {
      let (way, _) = way(asked, port, Some(&*net)).await.unwrap();
      let gate = Gate::open(Some(way), Some(net.clone())).await.unwrap();
      assert_eq!(through(&gate, "www.bing.com", port).await.1, answer, "{asked}");
      assert_eq!(through(&gate, "a.example", port).await.1, 0, "{asked}");
    }
  }

  #[tokio::test]
  async fn web_gate_passes_bytes_both_ways() {
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = service.local_addr().unwrap().port();
    let gate = Gate::open(from(Zone::Here), None).await.unwrap();
    let (mut stream, said) = through(&gate, "localhost", port).await;
    assert_eq!(said, 0);
    let (mut other, _) = service.accept().await.unwrap();
    stream.write_all(b"ping").await.unwrap();
    assert_eq!(&read::<4>(&mut other).await.unwrap(), b"ping");
    other.write_all(b"pong").await.unwrap();
    assert_eq!(&read::<4>(&mut stream).await.unwrap(), b"pong");
    // The end of one side is told to the other.
    drop(other);
    assert_eq!(stream.read(&mut [0; 1]).await.unwrap(), 0);

    // Dropping the gate ends what is open.
    let (mut stream, _) = through(&gate, "127.0.0.1", port).await;
    drop(gate);
    assert!(matches!(stream.read(&mut [0; 1]).await, Ok(0) | Err(_)));
  }

  #[tokio::test]
  async fn web_gate_says_why_nobody_was_reached() {
    let gate = Gate::open(from(Zone::Here), None).await.unwrap();
    // A name that by its ending leads nowhere, and a port that is taken, but nobody listens there.
    assert_eq!(through(&gate, "nobody.invalid", 80).await.1, 4);
    assert_eq!(gate.failure("nobody.invalid", 80), Some(Failure::NotFound));
    let taken = TcpSocket::new_v4().unwrap();
    taken.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = taken.local_addr().unwrap().port();
    assert_eq!(through(&gate, "127.0.0.1", port).await.1, 5);
    assert_eq!(gate.failure("127.0.0.1", port), Some(Failure::Refused));
  }
}
