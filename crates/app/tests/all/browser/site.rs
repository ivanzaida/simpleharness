use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::support::stage::lock;

const HOME: &str = "<title>Ferry times</title><body style='margin:0'>\
  <a id=next href=/fares style='position:absolute;left:0;top:0;width:200px;height:100px'>Fares</a>\
  <script>keys=[];addEventListener('keydown',e=>{keys.push(e.key);document.title=keys.join(' ')})</script>";
const FARES: &str = "<title>Fares</title><body>Fares<script>onpageshow=e=>window.cameBack=e.persisted</script>";
const TICKS: &str = "<title>Ticks</title><body><script>n=0;setInterval(()=>fetch('/tick?'+n++),100)</script>";
const FORM: &str = "<title>Sign in</title><form method=post action=/enter><input name=who value=kim>\
  <button id=go style='position:absolute;left:0;top:0;width:200px;height:100px'>Sign in</button></form>";
/// One by a press, twenty-nine right after it, and some before anybody has pressed anything.
const WINDOWS: &str = "<title>Windows</title><body style='margin:0'><script>\
  for(let i=0;i<30;i++)open('/by-itself?'+i);\
  onclick=()=>{for(let i=0;i<30;i++)open('/opened?'+i)}</script>\
  <div style='width:300px;height:300px'>Press</div>";
const OPENED: &str = "<title>Opened</title><body style='margin:0'><script>onclick=()=>close()</script>\
  <div style='width:300px;height:300px'>Close</div>";

const FULL: &str = "<title>Small</title><body style='margin:0'><div id=d style='width:300px;height:300px'>Larger</div>\
  <script>d.onclick=()=>d.requestFullscreen();\
  document.onfullscreenchange=()=>document.title=document.fullscreenElement?'Full':'Small again'</script>";

/// It ends when it is let go of.
pub struct Site {
  at: SocketAddr,
  asked: Arc<Mutex<Vec<String>>>,
  is_over: Arc<AtomicBool>,
}

impl Site {
  pub fn new() -> Self {
    Self::at("127.0.0.1:0")
  }

  /// Where one was before, or was looked for.
  pub fn at(address: &str) -> Self {
    let listener = TcpListener::bind(address).unwrap();
    let at = listener.local_addr().unwrap();
    let (asked, is_over): (Arc<Mutex<Vec<String>>>, Arc<AtomicBool>) = Default::default();
    let (hears, ends) = (asked.clone(), is_over.clone());
    thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        if ends.load(Ordering::Relaxed) {
          return;
        }
        let hears = hears.clone();
        thread::spawn(move || answers(stream, &hears));
      }
    });
    Self { at, asked, is_over }
  }

  pub fn page(&self, path: &str) -> String {
    format!("http://{}{path}", self.at)
  }

  pub fn address(&self) -> String {
    self.at.to_string()
  }

  pub fn asked(&self) -> Vec<String> {
    lock(&self.asked).clone()
  }
}

impl Drop for Site {
  fn drop(&mut self) {
    self.is_over.store(true, Ordering::Relaxed);
    // It hears of it with the next one that comes.
    let _ = TcpStream::connect(self.at);
  }
}

fn answers(mut stream: TcpStream, hears: &Mutex<Vec<String>>) {
  let mut asked = Vec::new();
  let mut part = [0; 4096];
  while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
    match stream.read(&mut part) {
      Ok(0) | Err(_) => return,
      Ok(read) => asked.extend(&part[..read]),
    }
  }
  let asked = String::from_utf8_lossy(&asked).into_owned();
  let mut words = asked.split(' ');
  let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
  if path == "/favicon.ico" {
    return;
  }
  lock(hears).push(format!("{method} {path}"));
  let is_signed_in = asked.contains("who=kim");
  let html = |title: &str| format!("<title>{title}</title><body>{title}");
  let page = path.split('?').next().unwrap_or_default();
  let (head, body) = match page {
    "/never" => return thread::sleep(Duration::from_secs(60)),
    "/enter" => (
      "302 Found\r\nLocation: /berths\r\nSet-Cookie: who=kim; Max-Age=86400; HttpOnly; Path=/",
      String::new(),
    ),
    "/berths" if is_signed_in => ("200 OK", html("Signed in as Kim")),
    "/berths" => ("200 OK", html("Nobody is signed in")),
    "/staff" if !asked.contains("Basic a2ltOmZlcnJ5") => (
      "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"Staff\"",
      html("Not for you"),
    ),
    "/staff" => ("200 OK", html("Staff")),
    "/file" => (
      "200 OK\r\nContent-Disposition: attachment; filename=timetable-2027.pdf",
      "x".repeat(2_100_000),
    ),
    "/moved" => {
      let to = path.split_once('?').map_or("", |(_, to)| to);
      return says(&mut stream, &format!("302 Found\r\nLocation: http://{to}/a"), "");
    }
    "/fails" => ("500 Internal Server Error", String::new()),
    "/fares" => ("200 OK", FARES.to_owned()),
    "/ticks" => ("200 OK", TICKS.to_owned()),
    "/sign-in" => ("200 OK", FORM.to_owned()),
    "/windows" => ("200 OK", WINDOWS.to_owned()),
    "/opened" | "/by-itself" => ("200 OK", OPENED.to_owned()),
    "/full" => ("200 OK", FULL.to_owned()),
    "/asks" => ("200 OK", include_str!("asks.html").to_owned()),
    _ => ("200 OK", HOME.to_owned()),
  };
  says(&mut stream, head, &body);
}

fn says(stream: &mut TcpStream, head: &str, body: &str) {
  let length = body.len();
  let _ = write!(
    stream,
    "HTTP/1.1 {head}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
  );
}
