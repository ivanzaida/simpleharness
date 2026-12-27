#![allow(dead_code)]

use std::net::{TcpListener, TcpStream};

/// It is taken as long as this is there, and refuses whoever comes: one that was given back could be that of another test in
/// the next moment. macOS does not answer at all where somebody has a port and does not listen, but refuses for one from which
/// somebody has gone out.
pub struct Refusing {
  number: u16,
  _keeps: (TcpListener, TcpStream),
}

impl Refusing {
  pub fn new() -> Self {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let there = listener.local_addr().unwrap();
    let goes_out = TcpStream::connect(there).unwrap();
    Self {
      number: goes_out.local_addr().unwrap().port(),
      _keeps: (listener, goes_out),
    }
  }

  pub fn number(&self) -> u16 {
    self.number
  }
}
