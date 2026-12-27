use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::json;
use simpleharness_core::browser::{Browser, Net, Options};
use simpleharness_core::question::{Question, Questions};
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::browser::{Pane, UseBrowser};
use simpleharness_core::tools::log::{Record, ToolLog};
use simpleharness_core::tools::tool::{Shelf, Tool};
use simpleharness_core::tools::{Desk, Door, Setup, ToolAnswer, Toolbox};
use simpleharness_core::work::pages::Pages;
use simpleharness_link::approval::{Approval, Decision};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::support::no_chat;
use crate::support::project::{call, succeeds};
use crate::web::{Answered, Site, answered, inner};

mod asked;
mod beside;
mod controls;
mod ends;
mod kept;
mod looked;
#[path = "../../src/work/pages/played.rs"]
#[allow(dead_code)]
mod played;
mod seen;

const LONG: Duration = Duration::from_secs(180);
const YES: Decision = Decision::Allow { offer: None };
const NO: Decision = Decision::Deny { why: None };

struct Chat {
  door: Door,
  helper: Door,
  questions: mpsc::Receiver<Question>,
  folder: TempDir,
  works: Arc<AtomicBool>,
  profiles: TempDir,
  windows: Arc<Pages>,
}

struct Far(u16);

impl Net for Far {
  fn asked(&self, _: &str, _: u16, _: bool) {}

  fn find(&self, host: &str) -> Option<Vec<IpAddr>> {
    match host {
      "far.example" => Some(vec![[203, 0, 113, 5].into()]),
      "other.example" => Some(vec![[203, 0, 113, 6].into()]),
      "home.example" => Some(vec![[127, 0, 0, 1].into()]),
      _ => None,
    }
  }

  fn reach(&self, address: SocketAddr) -> SocketAddr {
    match address.ip() {
      IpAddr::V4(ip) if ip.octets()[0] == 203 => ([127, 0, 0, 1], self.0).into(),
      _ => address,
    }
  }
}

impl Chat {
  fn new(mode: Mode) -> Self {
    Self::with(mode, Duration::from_secs(300), |_| {})
  }

  fn with(mode: Mode, idle: Duration, change: impl FnOnce(&mut Options)) -> Self {
    Self::with_limit(mode, idle, Duration::from_secs(60), change)
  }

  fn with_limit(mode: Mode, idle: Duration, limit: Duration, change: impl FnOnce(&mut Options)) -> Self {
    let profiles = tempfile::tempdir().unwrap();
    let mut options = Options {
      profiles: profiles.path().into(),
      ..Options::default()
    };
    change(&mut options);
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("app")).unwrap();
    let (asks, questions) = Questions::new();
    let desk = Desk::open(Setup {
      workspace: folder.path().join("app"),
      trusted: Vec::new(),
      data: None,
      mode,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: asks.clone(),
      changes: no_chat(),
    });
    let (desk, works) = (desk.unwrap(), Arc::new(AtomicBool::new(false)));
    let answering = works.clone();
    let windows = Arc::new(Pages::default());
    let pane = Pane::new(windows.clone(), 1, |_| None, asks);
    let works_still = move || answering.load(Ordering::Relaxed);
    let tool = UseBrowser::with(Browser::with(options), pane, idle, limit, works_still);
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(tool)];
    let shelves: Vec<Arc<dyn Shelf>> = vec![Arc::new(tools)];
    Self {
      door: Door::new(desk.clone(), shelves.clone()),
      helper: Door::for_helper(desk, shelves, 1, "Codex"),
      questions,
      folder,
      works,
      profiles,
      windows,
    }
  }

  async fn run(&self, code: &str) -> ToolAnswer {
    let answer = self.door.call("Codex", call("browser", json!({"code": code})));
    timeout(LONG, answer).await.expect("an answer")
  }

  async fn shows(&self, code: &str) -> String {
    inner(&succeeds(self.run(code).await))
  }

  async fn fails(&self, code: &str) -> String {
    let answer = self.run(code).await;
    assert!(answer.failed, "{}", answer.text);
    answer.text
  }

  async fn asks(&mut self, code: &str, answer: Decision) -> (Vec<Approval>, ToolAnswer) {
    let Self { door, questions, .. } = self;
    let mut work = door.call("Codex", call("browser", json!({"code": code})));
    let mut all = Vec::new();
    let answered = async {
      loop {
        let question = tokio::select! {
          answer = &mut work => return answer,
          question = questions.recv() => question.unwrap(),
        };
        let Question::Approval(asked) = question else {
          panic!("nobody asks for a choice here");
        };
        all.push(asked.what.shown());
        let decision = asked.what.decided(answer.clone()).unwrap();
        asked.answer(decision);
      }
    };
    let answer = timeout(LONG, answered).await.expect("an answer");
    (all, answer)
  }

  fn log(&self) -> Vec<Record> {
    let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  fn far(mode: Mode, site: &Site) -> Self {
    let net = Arc::new(Far(site.port));
    Self::with(mode, Duration::from_secs(300), |options| options.net = Some(net))
  }

  fn write(&self, path: &str, contents: impl AsRef<[u8]>) {
    fs::write(self.folder.path().join("app").join(path), contents).unwrap();
  }
}

async fn serve(answer: impl Fn(&str, u16) -> Answered + Clone + Send + Sync + 'static) -> Site {
  let port = Arc::new(OnceLock::new());
  let known = port.clone();
  let site = Site::new(move |path| answer(path, known.get().copied().unwrap_or_default())).await;
  port.set(site.port).unwrap();
  site
}

fn html(text: impl Into<String>) -> Answered {
  answered(200, "text/html; charset=utf-8", text.into())
}

fn goto(site: &Site, path: &str) -> String {
  format!("await page.goto(\"{}\");\n", site.url(path))
}

fn shown(answer: &str) -> &str {
  let at = answer
    .rfind("\n\nThe page is at ")
    .or(answer.starts_with("The page is at ").then_some(0));
  &answer[..at.unwrap_or(answer.len())]
}
