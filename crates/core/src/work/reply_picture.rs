use std::collections::HashMap;
use std::io::{self, Read};
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, SystemTime};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, header, redirect};
use rusqlite::params;
use serde_json::json;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{ReplyPicture as ResultOf, picture_path};
use simpleharness_link::turn::{Image, ToolCall};
use tokio::sync::{Mutex as Queue, Semaphore};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use url::Url;

use super::{Room, Work, kit};
use crate::browser::{
  gate::{self, Net, Zone},
  is_same_site,
};
use crate::process::Launch;
use crate::tools::{
  Desk,
  approval::{Mode, Need, Verdict},
  log::{Decided, Record, hash},
  path::{self, Workspace},
  picture,
};

const MAX: u64 = 20 << 20;
const CHAT: i64 = 64 << 20;
static DECODING: Semaphore = Semaphore::const_new(1);

#[derive(Default)]
pub(super) struct Pictures(Mutex<HashMap<ChatId, Weak<Pending>>>);

#[derive(Default)]
struct Pending {
  stop: CancellationToken,
  queue: Queue<()>,
}

impl Pictures {
  fn pending(&self, chat: ChatId) -> Arc<Pending> {
    let mut busy = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    busy.retain(|_, pending| pending.strong_count() > 0);
    if let Some(pending) = busy.get(&chat).and_then(Weak::upgrade) {
      return pending;
    }
    let pending = Arc::new(Pending::default());
    busy.insert(chat, Arc::downgrade(&pending));
    pending
  }
  pub(super) fn stop(&self, chat: Option<ChatId>) {
    self
      .0
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .retain(|id, weak| {
        if chat.is_some_and(|chat| chat != *id) {
          return true;
        }
        if let Some(pending) = weak.upgrade() {
          pending.stop.cancel();
        }
        false
      });
  }
}

impl Work {
  pub(super) async fn reply_picture(&self, chat: ChatId, address: String, fresh: bool, show: bool) -> ResultOf {
    let pending = self.pictures.pending(chat);
    let load = async {
      let _place = pending.queue.lock().await;
      if let Some(path) = picture_path(&address) {
        if path.to_lowercase().ends_with(".svg") || path::holds_keys(Path::new(&path)) {
          return ResultOf::Link;
        }
        let Ok(listed) = self.parts.chats.listed(chat).await else {
          return ResultOf::Link;
        };
        let settings = self.parts.settings.now();
        if settings.project(&listed.project).is_none() {
          return ResultOf::Link;
        }
        let folder = kit::folder_of(&listed).to_owned();
        let trusted = kit::trusted(&settings, &listed.project);
        let data = self.parts.data.clone();
        let stop = pending.stop.clone();
        return spawn_blocking(move || {
          let Ok(workspace) = Workspace::open(Path::new(&folder), &trusted, Some(&data)) else {
            return ResultOf::Link;
          };
          local(&workspace, &path, &stop)
        })
        .await
        .unwrap_or(ResultOf::Broken);
      }
      let Ok(url) = Url::parse(&address) else {
        return ResultOf::Link;
      };
      if !web(&url) || url.path().to_lowercase().ends_with(".svg") {
        return ResultOf::Link;
      }
      let name = format!("reply-{}", hash(address.as_bytes()));
      let Ok(open) = self.parts.chats.chat(chat).await else {
        return ResultOf::Failed;
      };
      match open.picture(&name).await {
        Ok(Some(image)) => return ResultOf::Loaded(image),
        Ok(None) => {}
        Err(_) => return ResultOf::Failed,
      }
      let sensitive = sensitive(&address, &url);
      let ask = || {
        ResultOf::Ask(if sensitive {
          address.clone()
        } else {
          url.origin().ascii_serialization()
        })
      };
      if !show && (!fresh || sensitive) {
        return ask();
      }
      let desk = if let Some(room) = self.rooms.there(chat) {
        room.kit.desk.clone()
      } else {
        let mut desk = None;
        let enter = async |room: &Room, _: &CancellationToken| {
          desk = Some(room.kit.desk.clone());
          Ok(())
        };
        if self.rooms.enter(chat, enter).await.is_err() {
          return ResultOf::Failed;
        }
        let Some(desk) = desk else { return ResultOf::Failed };
        desk
      };
      self.web_picture(chat, &desk, name, url, show).await
    };

    pending.stop.run_until_cancelled(load).await.unwrap_or(ResultOf::Failed)
  }

  async fn web_picture(&self, chat: ChatId, desk: &Arc<Desk>, name: String, mut url: Url, show: bool) -> ResultOf {
    let _ = url.set_password(None);
    let _ = url.set_username("");
    url.set_fragment(None);
    let decided = if show {
      Decided::Person
    } else {
      let call = ToolCall {
        id: String::new(),
        tool: "web_fetch".into(),
        arguments: json!({"url":url}),
      };
      match desk
        .approval()
        .verdict(desk.workspace(), &call, &[Need::Page { url: url.clone() }])
      {
        Verdict::Runs(why) => why,
        _ => return ResultOf::Ask(url.origin().ascii_serialization()),
      }
    };
    let mut record = Record {
      time: SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64,
      agent: if show { "user" } else { "assistant" }.into(),
      helper_of: None,
      tool: "reply_picture".into(),
      through_call_tool: false,
      arguments: json!({"site":url.origin().ascii_serialization(),"picture":name}),
      answer: String::new(),
      failed: false,
      changes: vec![],
      actions: vec![],
      begun: true,
      needed: None,
      decided: Some(decided),
    };
    if !log(desk, record.clone()).await {
      return ResultOf::Failed;
    }
    let auto = desk.approval().mode() == Mode::Autopilot;
    let load = async {
      let bytes = fetch(url, auto, self.parts.browser.net()).await?;
      let image = isolated(bytes).await?;
      let saved = image.clone();
      let chat = chat as i64;
      let kept = self
        .store
        .write(move |db| {
          let used: i64 = db.query_row(
            "SELECT coalesce(sum(length(bytes)),0) FROM chat_pictures WHERE chat=? AND name GLOB 'reply-*'",
            [chat],
            |row| row.get(0),
          )?;
          if used + saved.bytes.len() as i64 > CHAT {
            return Ok(false);
          }
          db.execute(
            "INSERT OR IGNORE INTO chat_pictures VALUES (?,?,?,?)",
            params![chat, name, saved.media_type, saved.bytes.as_ref()],
          )?;
          Ok(true)
        })
        .await
        .map_err(|_| ResultOf::Failed)?;
      if !kept {
        return Err(ResultOf::Full);
      }
      Ok(ResultOf::Loaded(image))
    };
    let result = timeout(Duration::from_secs(40), load)
      .await
      .unwrap_or(Err(ResultOf::Failed));
    record.begun = false;
    record.failed = result.is_err();
    record.answer = if record.failed { "not loaded" } else { "saved" }.into();
    log(desk, record).await;
    result.unwrap_or_else(|why| why)
  }
}

async fn log(desk: &Arc<Desk>, record: Record) -> bool {
  let desk = desk.clone();
  spawn_blocking(move || desk.record_picture(&record))
    .await
    .unwrap_or(false)
}

fn local(workspace: &Workspace, path: &str, stop: &CancellationToken) -> ResultOf {
  let Some(place) = workspace.picture(path) else {
    return ResultOf::Link;
  };
  let Ok(info) = place.full.metadata() else {
    return ResultOf::Missing;
  };
  if !info.is_file() {
    return ResultOf::Link;
  }
  if info.len() > MAX {
    return ResultOf::Large;
  }
  let Ok(file) = path::open(&place) else {
    return ResultOf::Missing;
  };
  let mut bytes = Vec::new();
  if file.take(MAX + 1).read_to_end(&mut bytes).is_err() {
    return ResultOf::Failed;
  }
  if bytes.len() as u64 > MAX {
    return ResultOf::Large;
  }
  match decode(&bytes, stop) {
    ResultOf::Loaded(image) => ResultOf::Local {
      image,
      folder: place.full.parent().map(path::plain).unwrap_or_default(),
    },
    other => other,
  }
}

fn decode(bytes: &[u8], stop: &CancellationToken) -> ResultOf {
  match picture::see(bytes, stop) {
    Ok(seen) => ResultOf::Loaded(seen.image),
    Err(why) if matches!(why.key.as_str(), "picture.too_large" | "picture.too_wide") => ResultOf::Large,
    Err(_) => ResultOf::Broken,
  }
}

pub fn decode_picture() -> ExitCode {
  let mut bytes = Vec::new();
  if io::stdin().take(MAX * 2).read_to_end(&mut bytes).is_err() {
    return ExitCode::FAILURE;
  }
  let Ok(bytes) = STANDARD.decode(bytes) else {
    return ExitCode::FAILURE;
  };
  if bytes.len() as u64 > MAX {
    return ExitCode::FAILURE;
  }
  let result = decode(&bytes, &CancellationToken::new());
  if serde_json::to_writer(io::stdout().lock(), &result).is_err() {
    return ExitCode::FAILURE;
  }
  ExitCode::SUCCESS
}

async fn isolated(bytes: Vec<u8>) -> Result<Image, ResultOf> {
  if !picture::is_one(&bytes) {
    return Err(ResultOf::Broken);
  }
  let _permit = DECODING.acquire().await.map_err(|_| ResultOf::Failed)?;
  let program = std::env::current_exe().map_err(|_| ResultOf::Failed)?;
  #[cfg(feature = "testing")]
  let program = match program.parent().filter(|p| p.ends_with("deps")).and_then(Path::parent) {
    Some(folder) => folder.join(format!("simpleharness-runner{}", std::env::consts::EXE_SUFFIX)),
    None => program,
  };
  let mut child = Launch::new(program.clone(), program.parent().ok_or(ResultOf::Failed)?)
    .arg("--decode-picture")
    .memory_of_each(512 << 20)
    .input(STANDARD.encode(bytes))
    .start()
    .map_err(|_| ResultOf::Failed)?;
  let line = child.next_line().await.ok().flatten().ok_or(ResultOf::Broken)?;
  if child.finish().await.code != Some(0) {
    return Err(ResultOf::Broken);
  }
  match serde_json::from_str(&line) {
    Ok(ResultOf::Loaded(image)) => Ok(image),
    Ok(ResultOf::Large) => Err(ResultOf::Large),
    _ => Err(ResultOf::Broken),
  }
}

fn web(url: &Url) -> bool {
  matches!(url.scheme(), "http" | "https") && url.has_host()
}

fn sensitive(address: &str, url: &Url) -> bool {
  if address.chars().count() > 500 || !url.username().is_empty() || url.password().is_some() {
    return true;
  }
  let decoded = url::form_urlencoded::parse(address.as_bytes()).flat_map(|(k, v)| [k.to_lowercase(), v.to_lowercase()]);
  decoded.into_iter().any(|part| {
    path::holds_keys(Path::new(&part))
      || [
        "key",
        "token",
        "secret",
        "password",
        "signature",
        "bearer",
        "sk-",
        "ghp_",
        "github_pat_",
        "akia",
        "eyj",
      ]
      .iter()
      .any(|word| part.contains(word))
  })
}

async fn fetch(mut url: Url, auto: bool, net: Option<&dyn Net>) -> Result<Vec<u8>, ResultOf> {
  for hop in 0..=10 {
    let host = url.host_str().ok_or(ResultOf::Failed)?;
    let port = url.port_or_known_default().ok_or(ResultOf::Failed)?;
    let (way, ips) = gate::way(host, port, net).await.map_err(|_| ResultOf::Failed)?;
    if way.zone() != Zone::World
      || ips.is_empty()
      || ips.iter().any(|ip| ip.to_canonical().to_string() == "168.63.129.16")
    {
      return Err(ResultOf::Failed);
    }
    let sockets: Vec<_> = ips
      .into_iter()
      .map(|ip| {
        let at = SocketAddr::new(ip, port);
        net.map_or(at, |net| net.reach(at))
      })
      .collect();
    let client = Client::builder()
      .no_proxy()
      .redirect(redirect::Policy::none())
      .user_agent("simpleharness")
      .resolve_to_addrs(host, &sockets)
      .build()
      .map_err(|_| ResultOf::Failed)?;
    let mut response = client.get(url.clone()).send().await.map_err(|_| ResultOf::Failed)?;
    if response.status().is_redirection() && hop < 10 {
      let to = response
        .headers()
        .get(header::LOCATION)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| url.join(s).ok())
        .ok_or(ResultOf::Failed)?;
      if !web(&to) || sensitive(to.as_str(), &to) || (!auto && (to.host() != url.host() || !is_same_site(&url, &to))) {
        return Err(ResultOf::Failed);
      }
      url = to;
      continue;
    }
    if !response.status().is_success() {
      return Err(ResultOf::Failed);
    }
    if response.content_length().is_some_and(|n| n > MAX) {
      return Err(ResultOf::Large);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ResultOf::Failed)? {
      if bytes.len() + chunk.len() > MAX as usize {
        return Err(ResultOf::Large);
      }
      bytes.extend_from_slice(&chunk);
    }
    return Ok(bytes);
  }
  Err(ResultOf::Failed)
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::net::IpAddr;
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  use tokio::net::TcpListener;

  #[test]
  fn reply_picture_local_is_confined_even_before_opening() {
    let root = tempfile::tempdir().unwrap();
    let trusted = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(root.path(), &[trusted.path().to_owned()], None).unwrap();
    for name in [
      r"\\server\share\a",
      r"\\.\NUL",
      r"\\?\UNC\server\share\a",
      "//host/path",
      "file://host/a.png",
      "file:////host/a.png",
      "%5c%5cserver/path",
      "data:image/png",
      "ftp://host/a",
      "a.png:stream",
    ] {
      assert!(picture_path(name).is_none(), "{name}");
    }
    for name in [
      "../outside",
      ".env",
      ".ssh/private.png",
      ".aws/credentials",
      outside.path().to_str().unwrap(),
    ] {
      assert!(workspace.picture(name).is_none(), "{name}");
    }
    #[cfg(windows)]
    for name in ["NUL", "COM1.png", "aux.jpg"] {
      assert!(workspace.picture(name).is_none());
    }
    assert_eq!(picture_path(r"file:///C:/a%20b\c.png").unwrap(), "C:/a b/c.png");
    let stop = CancellationToken::new();
    assert_eq!(local(&workspace, "missing.png", &stop), ResultOf::Missing);
    std::fs::write(root.path().join("broken.png"), b"<svg/>").unwrap();
    assert_eq!(local(&workspace, "broken.png", &stop), ResultOf::Broken);
    let one = trusted.path().join("a b.png");
    std::fs::write(&one, include_bytes!("../../../../designs/icon/16.png")).unwrap();
    assert!(matches!(
      local(&workspace, one.to_str().unwrap(), &stop),
      ResultOf::Local { .. }
    ));
    std::fs::File::create(&one).unwrap().set_len(MAX + 1).unwrap();
    assert_eq!(local(&workspace, one.to_str().unwrap(), &stop), ResultOf::Large);
  }
  #[test]
  fn reply_picture_sensitive_addresses_always_wait() {
    for raw in [
      "https://a:b@example.com/a",
      "https://example.com/?%74oken=x",
      "https://example.com/.env",
      &format!("https://example.com/{}", "x".repeat(501)),
    ] {
      assert!(sensitive(raw, &Url::parse(raw).unwrap()));
    }
  }
  struct TestNet(SocketAddr);
  impl Net for TestNet {
    fn find(&self, host: &str) -> Option<Vec<IpAddr>> {
      Some(vec![if host == "near.test" {
        [127, 0, 0, 1].into()
      } else {
        [203, 0, 113, 10].into()
      }])
    }
    fn asked(&self, _: &str, _: u16, _: bool) {}
    fn reach(&self, _: SocketAddr) -> SocketAddr {
      self.0
    }
  }
  #[tokio::test]
  async fn reply_picture_checks_dns_redirects_size_and_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let net = TestNet(listener.local_addr().unwrap());
    let address = |host: &str| Url::parse(&format!("http://{host}:{}/map", net.0.port())).unwrap();
    for host in [
      "near.test",
      "127.0.0.1",
      "192.168.0.1",
      "169.254.169.254",
      "[::1]",
      "168.63.129.16",
    ] {
      assert_eq!(fetch(address(host), true, Some(&net)).await, Err(ResultOf::Failed));
    }
    for (answer, auto, expected) in [
      ("302 Found\r\nLocation: http://127.0.0.1", true, ResultOf::Failed),
      ("302 Found\r\nLocation: http://near.test", true, ResultOf::Failed),
      ("302 Found\r\nLocation: http://other.test", false, ResultOf::Failed),
      ("200 OK\r\nContent-Length: 20971521", true, ResultOf::Large),
      ("200 OK\r\nContent-Type: image/png", true, ResultOf::Broken),
    ] {
      let server = async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        let n = socket.read(&mut request).await.unwrap();
        let text = String::from_utf8_lossy(&request[..n]).to_lowercase();
        assert!(text.contains("user-agent: simpleharness"));
        for header in ["authorization:", "cookie:", "referer:"] {
          assert!(!text.contains(header))
        }
        socket
          .write_all(format!("HTTP/1.1 {answer}\r\nConnection: close\r\n\r\n<html>").as_bytes())
          .await
          .unwrap();
      };
      let client = async { isolated(fetch(address("web.test"), auto, Some(&net)).await?).await };
      let (got, ()) = timeout(Duration::from_secs(5), async { tokio::join!(client, server) })
        .await
        .unwrap();
      assert_eq!(got, Err(expected));
    }
  }
}
