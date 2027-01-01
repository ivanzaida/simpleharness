use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, SystemTime};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, header, redirect};
use rusqlite::params;
use serde_json::json;
use simpleharness_link::chat::{Begun, ChatId, Listed};
use simpleharness_link::messages::{ReplyPicture as ResultOf, picture_path, without_percents};
use simpleharness_link::turn::{Image, ToolCall};
use simpleharness_link::worktree::WorktreeId;
use tokio::runtime::Builder;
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
use crate::conversation::{Author, ChatError};
use crate::process::Launch;
use crate::scripts::uses::one_takes_in;
use crate::tools::{
  Desk,
  approval::{Mode, Need, Verdict},
  log::{Decided, Record, hash},
  path::{self, Workspace},
  picture,
};
use crate::worktrees::WorktreeError;

const MAX: u64 = 20 << 20;
const MOST_OF_A_CHAT: i64 = 64 << 20;
const LONGEST: Duration = Duration::from_secs(40);
/// Of one chat. A site that never answers does not hold up the others.
const AT_ONCE: usize = 4;
static FILES: Semaphore = Semaphore::const_new(4);
static DECODING: Semaphore = Semaphore::const_new(1);

#[derive(Clone, Copy)]
pub(super) struct Writer {
  pub chat: ChatId,
  pub entry: u64,
  pub helper: Option<u32>,
}

#[derive(Default)]
pub(super) struct Pictures {
  loading: Mutex<HashMap<ChatId, Weak<Loading>>>,
  /// Such a site is not asked again before somebody presses Show.
  failed: Mutex<HashSet<(ChatId, String)>>,
}

struct Loading {
  stop: CancellationToken,
  places: Semaphore,
  of_each: Mutex<HashMap<String, Arc<Queue<()>>>>,
}

impl Loading {
  fn alone(&self, name: &str) -> Arc<Queue<()>> {
    locked(&self.of_each).entry(name.into()).or_default().clone()
  }
}

impl Pictures {
  fn loading(&self, chat: ChatId) -> Arc<Loading> {
    let mut all = locked(&self.loading);
    all.retain(|_, loading| loading.strong_count() > 0);
    if let Some(loading) = all.get(&chat).and_then(Weak::upgrade) {
      return loading;
    }
    let loading = Arc::new(Loading {
      stop: CancellationToken::new(),
      places: Semaphore::new(AT_ONCE),
      of_each: Mutex::default(),
    });
    all.insert(chat, Arc::downgrade(&loading));
    loading
  }

  pub(super) fn stop(&self, chat: Option<ChatId>) {
    locked(&self.loading).retain(|id, loading| {
      let goes_on = chat.is_some_and(|chat| chat != *id);
      if !goes_on && let Some(loading) = loading.upgrade() {
        loading.stop.cancel();
      }
      goes_on
    });
  }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Work {
  pub(super) async fn reply_picture(&self, by: Writer, address: String, show: bool) -> ResultOf {
    if let Some(path) = picture_path(&address) {
      return self.picture_of_a_file(by, path).await;
    }
    match Url::parse(&address) {
      Ok(url) if web(&url) && !is_svg(url.path()) => self.picture_of_the_web(by, address, url, show).await,
      _ => ResultOf::Link,
    }
  }

  async fn picture_of_a_file(&self, by: Writer, path: String) -> ResultOf {
    if is_svg(&path) {
      return ResultOf::Link;
    }
    let Ok(listed) = self.parts.chats.listed(by.chat).await else {
      return ResultOf::Link;
    };
    let settings = self.parts.settings.now();
    if settings.project(&listed.project).is_none() {
      return ResultOf::Link;
    }
    let reads = match self.author(by).await {
      Ok(Author::Command(wrote)) => Some(wrote.reads),
      Ok(Author::Another | Author::Unknown) => None,
      Err(_) => return ResultOf::Failed,
    };
    let trusted = kit::trusted(&settings, &listed.project);
    let Some(worktree) = self.worktree_of(by, &listed).await else {
      return ResultOf::Failed;
    };
    let folder = match worktree {
      Some(worktree) => match self.parts.worktrees.still_there(worktree).await {
        Ok(row) => row.shown().folder,
        Err(WorktreeError::NotThere { .. }) => return ResultOf::Missing,
        Err(_) => return ResultOf::Failed,
      },
      None => listed.project,
    };
    let data = self.parts.data.clone();
    let Ok(_place) = FILES.acquire().await else {
      return ResultOf::Failed;
    };
    let look = move || match Workspace::open(Path::new(&folder), &trusted, Some(&data)) {
      Ok(workspace) => {
        let place = reads.as_ref().and(workspace.picture(&path));
        match (reads, place) {
          (Some(reads), Some(place)) if !one_takes_in(&reads, &place.shown) => ResultOf::Link,
          _ => local(&workspace, &path),
        }
      }
      Err(_) => ResultOf::Link,
    };
    spawn_blocking(look).await.unwrap_or(ResultOf::Broken)
  }

  /// Whatever helper the window names: with one it could get around what holds for a command.
  async fn author(&self, by: Writer) -> Result<Author, ChatError> {
    self.parts.chats.chat(by.chat).await?.author(by.entry).await
  }

  /// `None` if nobody knows it, `Some(None)` for the folder of the project.
  async fn worktree_of(&self, by: Writer, listed: &Listed) -> Option<Option<WorktreeId>> {
    if by.helper.is_some() {
      let chat = self.parts.chats.chat(by.chat).await.ok()?;
      let (_, terms) = chat.who_wrote(by.entry, by.helper).await.ok()??;
      if let Some(own) = terms?.worktree {
        return Some(Some(own));
      }
    }
    Some(listed.worktree.as_ref().map(|worktree| worktree.id))
  }

  async fn picture_of_the_web(&self, by: Writer, address: String, url: Url, show: bool) -> ResultOf {
    let Writer { chat, entry, .. } = by;
    let Ok(open) = self.parts.chats.chat(chat).await else {
      return ResultOf::Failed;
    };
    let name = format!("reply-{}", hash(address.as_bytes()));
    let loading = self.pictures.loading(chat);
    let alone = loading.alone(&name);
    let _alone = alone.lock().await;
    match open.picture(&name).await {
      Ok(Some(image)) => return ResultOf::Loaded(image),
      Ok(None) => {}
      Err(_) => return ResultOf::Failed,
    }
    let command = match self.author(by).await {
      Ok(Author::Command(wrote)) => Some(wrote.command),
      Ok(Author::Unknown) if !show => return ResultOf::Ask(address),
      Ok(Author::Another | Author::Unknown) => None,
      Err(_) => return ResultOf::Failed,
    };
    let is_sensitive = sensitive(&address, &url) || self.has_a_key_of_the_person(&address).await;
    let has_failed = locked(&self.pictures.failed).contains(&(chat, name.clone()));
    if !show && (is_sensitive || has_failed || !open.came_in_this_run(entry)) {
      return ResultOf::Ask(match is_sensitive || command.is_some() {
        true => address,
        false => url.origin().ascii_serialization(),
      });
    }
    let mut desk = None;
    let enter = async |room: &Room, _: &CancellationToken| {
      desk = Some(room.kit.desk.clone());
      Ok(())
    };
    if self.rooms.enter(chat, enter).await.is_err() {
      return ResultOf::Failed;
    }
    let Some(desk) = desk else { return ResultOf::Failed };
    let Ok(_place) = loading.places.acquire().await else {
      return ResultOf::Failed;
    };
    let wanted = Wanted {
      by,
      name,
      address,
      command,
      is_sensitive,
      show,
    };
    self.load(&desk, wanted, url, &loading.stop).await
  }

  async fn has_a_key_of_the_person(&self, address: &str) -> bool {
    let settings = self.parts.settings.clone();
    let texts = [Some(address.to_owned()), without_percents(address)];
    let look = move || texts.iter().flatten().any(|text| settings.has_key_in(text));
    spawn_blocking(look).await.unwrap_or(true)
  }

  async fn load(&self, desk: &Arc<Desk>, wanted: Wanted, mut url: Url, stop: &CancellationToken) -> ResultOf {
    let Wanted {
      by,
      name,
      address,
      command,
      is_sensitive,
      show,
    } = wanted;
    let chat = by.chat;
    let _ = url.set_password(None);
    let _ = url.set_username("");
    url.set_fragment(None);
    // The question before its run names no site, so Autopilot does not answer for one.
    let mode = match command {
      Some(_) => Mode::Read,
      None => desk.approval().mode(),
    };
    let decided = if show {
      Decided::Person
    } else {
      let call = ToolCall {
        id: String::new(),
        tool: "web_fetch".into(),
        arguments: json!({"url": url}),
      };
      let needs = [Need::Page { url: url.clone() }];
      match desk.approval().verdict_in(mode, desk.workspace(), &call, &needs) {
        Verdict::Runs(why) => why,
        _ if command.is_some() => return ResultOf::Ask(address),
        _ => return ResultOf::Ask(url.origin().ascii_serialization()),
      }
    };
    let from = match is_sensitive {
      true => format!(
        "{} [The rest is left out, as it may hold a key]",
        url.origin().ascii_serialization()
      ),
      false => url.to_string(),
    };
    let (agent, helper_of) = match command {
      _ if show => ("user".into(), None),
      Some(command) => (format!("/{command}"), None),
      None => self.who_wrote(by).await,
    };
    let mut record = Record {
      time: now(),
      agent,
      helper_of,
      account: None,
      model: None,
      effort: None,
      through_command: None,
      tool: "reply_picture".into(),
      through_call_tool: false,
      arguments: json!({"url": from}),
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
    let goes_anywhere = mode == Mode::Autopilot;
    let load = async {
      let bytes = fetch(url, goes_anywhere, show, self.parts.browser.net()).await?;
      let image = isolated(bytes).await?;
      self.keep(chat, name.clone(), image.clone()).await?;
      Ok(ResultOf::Loaded(image))
    };
    let result = stop.run_until_cancelled(timeout(LONGEST, load)).await;
    record.answer = match &result {
      None => "stopped",
      Some(Ok(Ok(_))) => "saved",
      Some(_) => "not loaded",
    }
    .into();
    let result = match result {
      Some(Ok(result)) => result,
      _ => Err(ResultOf::Failed),
    };
    let known = (chat, name);
    match result.is_ok() {
      true => locked(&self.pictures.failed).remove(&known),
      false => locked(&self.pictures.failed).insert(known),
    };
    (record.time, record.begun, record.failed) = (now(), false, result.is_err());
    log(desk, record).await;
    result.unwrap_or_else(|why| why)
  }

  async fn keep(&self, chat: ChatId, name: String, image: Image) -> Result<(), ResultOf> {
    let chat = chat as i64;
    let keep = self.store.write(move |db| {
      let used = "SELECT coalesce(sum(length(bytes)), 0) FROM chat_pictures WHERE chat = ? AND name GLOB 'reply-*'";
      let used: i64 = db.query_row(used, [chat], |row| row.get(0))?;
      if used + image.bytes.len() as i64 > MOST_OF_A_CHAT {
        return Ok(false);
      }
      db.execute(
        "INSERT OR IGNORE INTO chat_pictures VALUES (?, ?, ?, ?)",
        params![chat, name, image.media_type, image.bytes.as_ref()],
      )?;
      Ok(true)
    });
    match keep.await {
      Ok(true) => Ok(()),
      Ok(false) => Err(ResultOf::Full),
      Err(_) => Err(ResultOf::Failed),
    }
  }

  async fn who_wrote(&self, by: Writer) -> (String, Option<String>) {
    let begun = async |helper| {
      let chat = self.parts.chats.chat(by.chat).await.ok()?;
      chat.who_wrote(by.entry, helper).await.ok().flatten()
    };
    let agent = |begun: Option<(Begun, _)>| begun.map_or_else(|| "assistant".into(), |(by, _)| by.agent);
    let Some(helper) = by.helper else {
      return (agent(begun(None).await), None);
    };
    let found = begun(Some(helper)).await;
    let works_for = found.as_ref().and_then(|(_, terms)| terms.as_ref()?.works_for.clone());
    let helper_of = match works_for {
      Some(works_for) => works_for.agent,
      None => agent(begun(None).await),
    };
    (agent(found), Some(helper_of))
  }
}

struct Wanted {
  by: Writer,
  name: String,
  address: String,
  command: Option<String>,
  is_sensitive: bool,
  show: bool,
}

fn now() -> u64 {
  let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
  now.unwrap_or_default().as_millis() as u64
}

fn is_svg(path: &str) -> bool {
  path.to_lowercase().ends_with(".svg")
}

async fn log(desk: &Arc<Desk>, record: Record) -> bool {
  let desk = desk.clone();
  spawn_blocking(move || desk.record_picture(&record))
    .await
    .unwrap_or(false)
}

fn local(workspace: &Workspace, path: &str) -> ResultOf {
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
  match decode(&bytes) {
    ResultOf::Loaded(image) => ResultOf::Local {
      image,
      folder: place.full.parent().map(path::plain).unwrap_or_default(),
    },
    other => other,
  }
}

fn decode(bytes: &[u8]) -> ResultOf {
  match picture::see(bytes, &CancellationToken::new()) {
    Ok(seen) => ResultOf::Loaded(seen.image),
    Err(why) if matches!(why.key.as_str(), "picture.too_large" | "picture.too_wide") => ResultOf::Large,
    Err(_) => ResultOf::Broken,
  }
}

pub fn decode_picture() -> ExitCode {
  let Ok(runtime) = Builder::new_current_thread().enable_all().build() else {
    return ExitCode::FAILURE;
  };
  let _within = runtime.enter();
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
  let result = decode(&bytes);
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
  const NAMES: [&str; 10] = [
    "key",
    "token",
    "secret",
    "password",
    "passwd",
    "signature",
    "sig",
    "auth",
    "credential",
    "credentials",
  ];
  const BEGINNINGS: [&str; 9] = [
    "sk-",
    "ghp_",
    "gho_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "AKIA",
    "AIza",
    "eyJ",
  ];
  const SHORTEST: usize = 16;
  if address.chars().count() > 500 || !url.username().is_empty() || url.password().is_some() {
    return true;
  }
  let is_named_so = |name: &str| NAMES.iter().any(|end| name.to_lowercase().ends_with(end));
  if url.query_pairs().any(|(name, _)| is_named_so(&name)) {
    return true;
  }
  let is_key = |text: &str| {
    let mut words = text.split(|char: char| !char.is_ascii_alphanumeric() && !"-_".contains(char));
    words.any(|word| word.len() >= SHORTEST && BEGINNINGS.iter().any(|begins| word.starts_with(begins)))
  };
  let plain = without_percents(address);
  let path = without_percents(url.path());
  is_key(address)
    || plain.is_none_or(|plain| is_key(&plain))
    || path.is_none_or(|path| path::holds_keys(Path::new(&path)))
}

async fn fetch(mut url: Url, goes_anywhere: bool, show: bool, net: Option<&dyn Net>) -> Result<Vec<u8>, ResultOf> {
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
      let mut to = response
        .headers()
        .get(header::LOCATION)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| url.join(s).ok())
        .ok_or(ResultOf::Failed)?;
      if !web(&to) || !goes_anywhere && (to.host() != url.host() || !is_same_site(&url, &to)) {
        return Err(ResultOf::Failed);
      }
      if !show && sensitive(to.as_str(), &to) {
        return Err(ResultOf::Ask(to.into()));
      }
      let _ = to.set_password(None);
      let _ = to.set_username("");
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
    let runtime = Builder::new_current_thread().build().unwrap();
    let _within = runtime.enter();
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
    for name in ["NUL", "COM1", "aux"] {
      assert!(workspace.picture(name).is_none(), "{name}");
    }
    assert_eq!(picture_path(r"file:///C:/a%20b\c.png").unwrap(), "C:/a b/c.png");
    assert_eq!(local(&workspace, "missing.png"), ResultOf::Missing);
    std::fs::write(root.path().join("broken.png"), b"<svg/>").unwrap();
    assert_eq!(local(&workspace, "broken.png"), ResultOf::Broken);
    let one = real(&trusted).join("a b.png");
    std::fs::write(&one, include_bytes!("../../../../designs/icon/16.png")).unwrap();
    assert!(matches!(
      local(&workspace, one.to_str().unwrap()),
      ResultOf::Local { .. }
    ));
    std::fs::File::create(&one).unwrap().set_len(MAX + 1).unwrap();
    assert_eq!(local(&workspace, one.to_str().unwrap()), ResultOf::Large);
  }

  /// On a Mac the folder for what is temporary leads through a link, and a picture there is not looked at unasked.
  fn real(folder: &tempfile::TempDir) -> std::path::PathBuf {
    path::plain(&folder.path().canonicalize().unwrap()).into()
  }

  #[test]
  fn reply_picture_follows_a_link_only_within_the_workspace() {
    let runtime = Builder::new_current_thread().build().unwrap();
    let _within = runtime.enter();
    let (root, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let link = |link: &str, target: &Path| {
      let link = root.path().join(link);
      #[cfg(unix)]
      std::os::unix::fs::symlink(target, link).unwrap();
      #[cfg(windows)]
      {
        let mut make = std::process::Command::new("cmd");
        make.args(["/c", "mklink", "/J"]).args([&*link, target]);
        assert!(make.output().unwrap().status.success());
      }
    };
    let picture = include_bytes!("../../../../designs/icon/16.png");
    let (inside, keys) = (real(&root).join("inside"), real(&root).join(".ssh"));
    for folder in [&*inside, &*keys, outside.path()] {
      std::fs::create_dir_all(folder).unwrap();
      std::fs::write(folder.join("a.png"), picture).unwrap();
    }
    link("near", &inside);
    link("far", outside.path());
    link("hidden", &keys);
    let workspace = Workspace::open(root.path(), &[], None).unwrap();
    assert!(matches!(local(&workspace, "near/a.png"), ResultOf::Local { .. }));
    for path in ["far/a.png", "far/none.png", "hidden/a.png"] {
      assert_eq!(local(&workspace, path), ResultOf::Link, "{path}");
    }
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
    for raw in [
      "https://example.com/monkey.png?keyboard=1",
      "https://example.com/sk-1.png",
      "https://example.com/turkey/token.png",
    ] {
      assert!(!sensitive(raw, &Url::parse(raw).unwrap()), "{raw}");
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
      assert_eq!(
        fetch(address(host), true, true, Some(&net)).await,
        Err(ResultOf::Failed)
      );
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
      let client = async { isolated(fetch(address("web.test"), auto, false, Some(&net)).await?).await };
      let (got, ()) = timeout(Duration::from_secs(60), async { tokio::join!(client, server) })
        .await
        .unwrap();
      assert_eq!(got, Err(expected));
    }
  }
}
