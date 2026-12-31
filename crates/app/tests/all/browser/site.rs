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
  document.addEventListener('fullscreenchange',()=>document.title=document.fullscreenElement?'Full':'Small again')</script>";

const MEDIA: &str = "<title>Media</title><body style='margin:0'><video src=/clip style='width:300px;height:200px'></video>\
  <select style='position:absolute;left:0;top:220px;width:200px;height:40px'></select>\
  <p style='position:absolute;left:0;top:280px'>Some words\
  <script>n=0;for(const kind of ['contextmenu','mouseup','keydown'])addEventListener(kind,e=>document.title=`Media ${++n} ${e.key??e.type}`)</script>";
const STAYS: &str = "<title>Not yet</title><form method=post action=/stays><input name=who value=kim>\
  <button style='position:absolute;left:0;top:0;width:200px;height:100px'>Sign in</button></form>\
  <script>document.forms[0].action+=location.search.replace('?','#')</script>";
const WELCOME: &str = "<title>Welcome, Kim</title><body>\
  <a href=#there style='position:absolute;left:0;top:120px;width:200px;height:50px'>There</a>";
const HANGS: &str = "<title>Hangs</title><body style='margin:0'><div style='width:300px;height:300px'>Press</div>\
  <script>onclick=()=>{while(true);}</script>";
const LEAKY: &str = "<title>Leaky</title><body style='margin:0'><form action=/leaky>\
  <input name=word type=password aria-label=Password style='position:absolute;left:0;top:20px;width:200px;height:40px'></form>\
  <input aria-label=Name style='position:absolute;left:0;top:80px;width:200px;height:40px'>";
const KINDS_OF_FIELD: &str = "<title>Fields</title><style>body{margin:0}body>*{position:absolute;left:0;width:200px;height:40px}\
  iframe{border:0}</style><input style='top:0'><textarea style='top:50px'></textarea><div contenteditable style='top:100px'>\
  </div><x-field id=box style='top:150px'></x-field><iframe style='top:200px' srcdoc='<input>'></iframe>\
  <iframe id=other style='top:250px'></iframe><input type=checkbox style='top:300px'><button style='top:350px'>Button</button>\
  <input readonly style='top:400px' value=Harbour><p style='top:450px;margin:0'>Words</p><script>\
  box.attachShadow({mode:'closed'}).innerHTML='<input style=\"width:190px;height:30px\">';\
  other.src=`http://${location.search.slice(1)}/leaky`</script>";
/// The query says what is edited: the body of a frame, by its attribute or by the older way, or that of the page itself.
const EDITORS: &str = "<title>Editors</title><style>body{margin:0}</style>\
  <input aria-label=Name style='position:absolute;left:0;top:0;width:200px;height:40px'>\
  <iframe id=frame style='position:absolute;left:0;top:50px;width:200px;height:100px;border:0'></iframe><script>\
  const what=location.search.slice(1),edited=what==='page'?document:frame.contentDocument;\
  if(what==='page')frame.remove();\
  if(what==='design')edited.designMode='on';else edited.body.contentEditable=true;\
  edited.addEventListener('input',()=>document.title=`Written ${edited.body.innerText.trim()}`)</script>";
const CLOSED: &str = "<title>Closed</title><body style='margin:0'><div id=box style='width:200px;height:60px'></div><script>\
  box.style.display=location.search.slice(1);\
  const place=box.style.display==='inline'?'position:absolute;left:0;top:0;':'';\
  box.attachShadow({mode: 'closed'}).innerHTML = '<input type=password style=\"'+place+'width:200px;height:60px\">'</script>";
const PRESSES: &str = "<title>Presses</title><body style='margin:0'><button style='width:200px;height:60px' \
  onclick='told.textContent=`Pressed ${++this.value}`' value=0>Press</button><div id=told></div>\
  <button style='margin-top:200px'>Far from it</button>";
/// The query says where the window goes, and whether it comes back to where this page can write in it.
const OPENER: &str = "<title>Opener</title><body style='margin:0'><div style='width:300px;height:300px'>Press</div><script>\
  const [to,back]=location.search.slice(1).split(',');\
  const fill=w=>setTimeout(()=>{w.document.title='Filled';w.document.body.innerHTML='<h1>Sign in to your bank</h1>'},700);\
  onclick=()=>{const w=open(`http://${to}`);\
  if(!back)fill(w);else setTimeout(()=>{w.location='about:blank';fill(w)},1500)}</script>";

const LATER: &str = "<title>Later</title><body style='margin:0'>\
  <input id=field oninput='document.title=`Later ${value}`' style='position:absolute;left:0;top:0;width:200px;height:40px'>\
  <input id=day type=date style='position:absolute;left:0;top:60px;width:200px;height:40px'>\
  <button id=later style='position:absolute;left:0;top:120px;width:200px;height:40px'>Later</button><script>\
  const [what,after]=location.search.slice(1).split(',');\
  const does={alert:()=>alert('Again?'),confirm:()=>confirm('Again?'),prompt:()=>prompt('Again?'),\
  place:()=>WISHES(),staff:()=>location='/staff',\
  loop:()=>{while(true)prompt('Again?')},file:()=>location='/file',picker:()=>day.showPicker(),window:()=>open('/opened'),\
  choose:()=>Object.assign(document.createElement('input'),{type:'file'}).click()};\
  if(['picker','window','choose'].includes(what))later.onclick=()=>setTimeout(does[what],after);\
  else if(what)setTimeout(does[what],after);\
  addEventListener('keydown',e=>{if(e.key==='Enter')document.title+=' Enter'})</script>";
const MOVES: &str = "<title>Moves</title><style>body{margin:0}body>*{position:absolute;left:0;width:200px;height:40px}</style>\
  <button style='top:0' onclick=\"history.pushState({},'','?pushed')\">Push</button>\
  <button style='top:60px' onclick=\"setTimeout(()=>document.title=`Deletes ${confirm('Delete it?')} ${++n}`)\">Delete</button>\
  <a style='top:120px' target=inner href=/fares?inner>Inner</a><iframe style='top:180px' name=inner src=/fares></iframe>\
  <script>n=0</script>";
const MIRRORS: &str = "<title>Mirrors</title><style>body{margin:0}body>*{position:absolute;left:0;width:200px;height:40px}</style>\
  <input type=date value=2026-12-25 style='top:120px' oninput=\"setAttribute('value',value);document.title=`Day ${value}`\">\
  <select style='top:180px' onchange='document.title=`Harbour ${value}`'><option>Amrum<option>Skerry</select>";
const TWO: &str = "<title>Two</title><iframe src=/staff></iframe><script>\
  const other=document.createElement('iframe');other.src=`http://${location.search.slice(1)}/staff`;document.body.append(other)</script>";
const OFFERS: &str = "<title>Offers</title><script>location='/file';\
  setTimeout(()=>location=`http://${location.search.slice(1)}/`,1500)</script>";
const SLOW: &str = "<title>Slow</title><body><script>WISHES()</script>\
  <img src=/late>";
const LEAVES: &str = "<title>Unsaved</title><body style='margin:0'>\
  <input style='position:absolute;left:0;top:0;width:200px;height:40px'><script>onbeforeunload=e=>e.preventDefault();\
  onkeydown=e=>{if(e.key==='Enter')alert('Again?')}</script>";
const LOOKS: &str = "<title>Looks</title><body><script>const dark=matchMedia('(prefers-color-scheme: dark)');\
  const says=()=>document.title=dark.matches?'Dark':'Light';says();dark.onchange=says</script>";
const LINKS: &str = "<title>Links</title><body style='margin:0'>\
  <a href='/later?' target=_blank style='position:absolute;left:0;top:0;width:200px;height:100px'>Later</a>\
  <a href=/closes target=_blank rel=opener style='position:absolute;left:0;top:120px;width:200px;height:100px'>Closes</a>";
const CLOSES: &str = "<title>Closes</title><body>Signed in<script>fetch('/closing').then(close)</script>";
const STOPS: &str = "<title>Stops</title><body><button>one</button><input><button>three</button><script>\
  addEventListener('blur',()=>{if(document.title!=='Stops')document.title='Outside'});addEventListener('focusin',e=>document.title=e.target.textContent||'two')</script>";
const FIELD_STYLE: &str =
  "<style>body{margin:0}input,select,button{position:absolute;left:0;width:200px;height:40px}</style>";

/// `lurq_browser` does not ask on a Mac whether a page may know where one is.
fn wishes(page: &str) -> String {
  let wishes = match cfg!(target_os = "macos") {
    true => "(refused = () => {}) => navigator.clipboard.readText().then(() => {}, refused)",
    false => "(refused = () => {}) => navigator.geolocation.getCurrentPosition(() => {}, refused)",
  };
  page.replacen("<script>", &format!("<script>const WISHES = {wishes};"), 1)
}

fn fields(title: &str, which: &str) -> String {
  let control = match which {
    "checkbox" => "<input id=field type=checkbox style='top:0' onchange='document.title=\"Changed checkbox\"'>",
    "radio" => "<input id=field type=radio style='top:0' onchange='document.title=\"Changed radio\"'>",
    "range" => {
      "<input id=field type=range min=0 max=100 style='top:0' oninput='document.title=\"Changed range\"'>\
      <button style='top:50px' onclick='field.value=90;field.dispatchEvent(new Event(\"input\",{bubbles:true}))'>Slide</button>"
    }
    "colour" => {
      "<input id=field type=color style='top:0' oninput='document.title=\"Changed colour\"'>\
      <button style='top:50px' onclick='field.value=\"#ff0000\";field.dispatchEvent(new Event(\"input\",{bubbles:true}))'>Paint</button>"
    }
    "select" => "<select id=field style='top:0'><option>Amrum<option>Skerry</select>",
    _ => "<input id=field style='top:0'>",
  };
  format!("<title>{title}</title>{FIELD_STYLE}{control}")
}

/// It ends when it is let go of.
pub struct Site {
  at: SocketAddr,
  asked: Arc<Mutex<Vec<String>>>,
  may_close: Arc<AtomicBool>,
  is_over: Arc<AtomicBool>,
}

impl Site {
  pub fn new() -> Self {
    Self::at("127.0.0.1:0")
  }

  pub fn at(address: &str) -> Self {
    let listener = TcpListener::bind(address).unwrap();
    let at = listener.local_addr().unwrap();
    let (asked, is_over): (Arc<Mutex<Vec<String>>>, Arc<AtomicBool>) = Default::default();
    let may_close = Arc::new(AtomicBool::new(false));
    let (hears, closes, ends) = (asked.clone(), may_close.clone(), is_over.clone());
    thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        if ends.load(Ordering::Relaxed) {
          return;
        }
        let (hears, closes, ends) = (hears.clone(), closes.clone(), ends.clone());
        thread::spawn(move || {
          answers(stream, &hears, || {
            closes.load(Ordering::Relaxed) || ends.load(Ordering::Relaxed)
          })
        });
      }
    });
    Self {
      at,
      asked,
      may_close,
      is_over,
    }
  }

  pub fn lets_its_page_close(&self) {
    self.may_close.store(true, Ordering::Relaxed);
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

  pub fn posts(&self) -> usize {
    lock(&self.asked)
      .iter()
      .filter(|asked| asked.starts_with("POST"))
      .count()
  }
}

impl Drop for Site {
  fn drop(&mut self) {
    self.is_over.store(true, Ordering::Relaxed);
    // It hears of it with the next one that comes.
    let _ = TcpStream::connect(self.at);
  }
}

fn answers(mut stream: TcpStream, hears: &Mutex<Vec<String>>, may_close: impl Fn() -> bool) {
  let mut asked = Vec::new();
  let mut part = [0; 4096];
  while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
    match stream.read(&mut part) {
      Ok(0) | Err(_) => return,
      Ok(read) => asked.extend(&part[..read]),
    }
  }
  let head = asked.windows(4).position(|end| end == b"\r\n\r\n").unwrap_or_default() + 4;
  let asked_for = String::from_utf8_lossy(&asked[..head]).to_ascii_lowercase();
  let form = asked_for.lines().find_map(|line| line.strip_prefix("content-length:"));
  let whole = head + form.map_or(0, |bytes| bytes.trim().parse().unwrap());
  // Closed with a part of the form unread, the connection is broken off, and the answer with it.
  while asked.len() < whole {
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
    "/late" => {
      thread::sleep(Duration::from_secs(3));
      ("404 Not Found", String::new())
    }
    "/closing" => {
      while !may_close() {
        thread::sleep(Duration::from_millis(20));
      }
      ("200 OK", String::new())
    }
    "/slow" => ("200 OK", wishes(SLOW)),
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
    "/slowly" => {
      let (after, to) = path.split_once('?').and_then(|(_, rest)| rest.split_once(',')).unwrap();
      thread::sleep(Duration::from_millis(after.parse().unwrap()));
      if !to.is_empty() {
        return says(&mut stream, &format!("302 Found\r\nLocation: http://{to}/a"), "");
      }
      ("200 OK", html("Slowly"))
    }
    "/stays" if method == "POST" => (
      "200 OK\r\nSet-Cookie: who=kim; Max-Age=86400; HttpOnly; Path=/",
      WELCOME.to_owned(),
    ),
    "/stays" if is_signed_in => ("200 OK", html("Still Kim")),
    "/stays" => ("200 OK", STAYS.to_owned()),
    "/media" => ("200 OK", MEDIA.to_owned()),
    "/hangs" => ("200 OK", HANGS.to_owned()),
    "/opener" => ("200 OK", OPENER.to_owned()),
    "/fails" => ("500 Internal Server Error", String::new()),
    "/fares" => ("200 OK", FARES.to_owned()),
    "/ticks" => ("200 OK", TICKS.to_owned()),
    "/sign-in" => ("200 OK", FORM.to_owned()),
    "/windows" => ("200 OK", WINDOWS.to_owned()),
    "/opened" | "/by-itself" => ("200 OK", OPENED.to_owned()),
    "/full" => ("200 OK", FULL.to_owned()),
    "/later" => ("200 OK", wishes(LATER)),
    "/moves" => ("200 OK", MOVES.to_owned()),
    "/mirrors" => ("200 OK", MIRRORS.to_owned()),
    "/two" => ("200 OK", TWO.to_owned()),
    "/offers" => ("200 OK", OFFERS.to_owned()),
    "/leaves" => ("200 OK", LEAVES.to_owned()),
    "/looks" => ("200 OK", LOOKS.to_owned()),
    "/links" => ("200 OK", LINKS.to_owned()),
    "/closes" => ("200 OK", CLOSES.to_owned()),
    "/stops" => ("200 OK", STOPS.to_owned()),
    "/fields" => {
      let which = path.split_once('?').map_or("", |(_, which)| which);
      let title = if is_signed_in {
        "Fields for Kim"
      } else {
        "Fields for nobody"
      };
      ("200 OK", fields(title, which))
    }
    "/asks" => ("200 OK", wishes(include_str!("asks.html"))),
    "/boxless" => (
      "200 OK",
      include_str!("../../../../core/tests/all/browser/boxless.html").to_owned(),
    ),
    "/import" => ("200 OK", wishes(include_str!("agents.html"))),
    "/leaky" => ("200 OK", LEAKY.to_owned()),
    "/kinds-of-field" => ("200 OK", KINDS_OF_FIELD.to_owned()),
    "/editors" => ("200 OK", EDITORS.to_owned()),
    "/closed" => ("200 OK", CLOSED.to_owned()),
    "/presses" => ("200 OK", PRESSES.to_owned()),
    "/way" | "/around" => {
      let to = path.split_once('?').map_or("", |(_, to)| to);
      let body = match page {
        "/way" => format!("<title>Way</title><a href=http://{to}>Go</a>"),
        _ => {
          format!("<title>Around</title><body style='margin:0'><iframe src=http://{to} width=400 height=300></iframe>")
        }
      };
      return says(&mut stream, "200 OK", &body);
    }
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
