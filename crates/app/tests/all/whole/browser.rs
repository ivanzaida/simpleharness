use std::io::{Read, Write};
use std::net::TcpStream;

use url::Url;

const MOST: usize = 10;

pub fn opens(address: &str) {
  let mut address = Url::parse(address).unwrap();
  for _ in 0..MOST {
    let answer = asks(&address);
    let to = answer.lines().take_while(|line| !line.is_empty()).find_map(|line| {
      let (name, value) = line.split_once(": ")?;
      name.eq_ignore_ascii_case("location").then_some(value)
    });
    match to {
      Some(to) => address = address.join(to).unwrap(),
      None => return assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}"),
    }
  }
  panic!("the page leads nowhere: {address}");
}

fn asks(address: &Url) -> String {
  assert_eq!(address.host_str(), Some("127.0.0.1"), "nothing leaves this computer");
  let (host, port) = ("127.0.0.1", address.port().unwrap());
  let mut line = TcpStream::connect((host, port)).unwrap();
  let query = address.query().map(|query| format!("?{query}")).unwrap_or_default();
  let path = address.path();
  let asked = format!("GET {path}{query} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
  line.write_all(asked.as_bytes()).unwrap();
  let mut answer = Vec::new();
  line.read_to_end(&mut answer).unwrap();
  String::from_utf8_lossy(&answer).replace("\r\n", "\n")
}
