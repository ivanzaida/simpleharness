use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::LazyLock;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use simpleharness_core::hands::Handle;
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use super::own::{Place, ask};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const COMPILER: &str = r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe";
const LONG: Duration = Duration::from_secs(30);

/// By the compiler that every Windows has.
pub fn compile(folder: &Path, name: &str, source: &str, more: &[&str]) -> PathBuf {
  let (code, program) = (folder.join(format!("{name}.cs")), folder.join(format!("{name}.exe")));
  fs::write(&code, source).unwrap();
  let made = Command::new(COMPILER)
    .creation_flags(CREATE_NO_WINDOW)
    .args(["/nologo", "/t:winexe"])
    .arg(format!("/out:{}", program.display()))
    .args(more)
    .arg(&code)
    .output()
    .unwrap();
  assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
  program
}

fn compile_once(name: &str, source: &str, more: &[&str]) -> PathBuf {
  let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
  let mut hasher = DefaultHasher::new();
  (source, more).hash(&mut hasher);
  let program = folder.join(format!("{name}-{:x}.exe", hasher.finish()));
  if !program.exists() {
    fs::create_dir_all(folder).unwrap();
    let new = tempfile::tempdir_in(folder).unwrap();
    // Another run can have been quicker, and has the program open by now.
    if fs::rename(compile(new.path(), name, source, more), &program).is_err() {
      assert!(program.exists());
    }
  }
  program
}

fn wpf() -> PathBuf {
  let folder = Path::new(COMPILER).parent().unwrap();
  let more = [
    format!(r"/lib:{0},{0}\WPF", folder.display()),
    "/r:PresentationFramework.dll,PresentationCore.dll,WindowsBase.dll,System.Xaml.dll".into(),
    "/r:UIAutomationProvider.dll,UIAutomationTypes.dll".into(),
  ];
  compile_once("wpf", include_str!("wpf.cs"), &more.each_ref().map(String::as_str))
}

pub struct Made {
  child: Child,
  _place: Place,
  lines: Receiver<String>,
  said: Rc<RefCell<Vec<String>>>,
  pub handles: HashMap<String, Handle>,
}

impl Made {
  pub fn forms() -> Self {
    static FORMS: LazyLock<PathBuf> =
      LazyLock::new(|| compile_once("forms", include_str!("forms.cs"), &["/r:System.Core.dll"]));
    Self::start(&FORMS)
  }

  pub fn wpf() -> Self {
    static WPF: LazyLock<PathBuf> = LazyLock::new(wpf);
    Self::start(&WPF)
  }

  fn start(program: &Path) -> Self {
    let place = Place::free();
    let mut child = Command::new(program)
      .creation_flags(CREATE_NO_WINDOW)
      .arg(place.x.to_string())
      .stdin(Stdio::null())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap();
    let out = child.stdout.take().unwrap();
    let (says, lines) = mpsc::channel();
    thread::spawn(move || {
      for line in BufReader::new(out).lines().map_while(Result::ok) {
        let _ = says.send(line);
      }
    });
    let mut made = Self {
      child,
      _place: place,
      lines,
      said: Rc::default(),
      handles: HashMap::new(),
    };
    loop {
      let line = made.lines.recv_timeout(LONG).unwrap();
      let Some((name, handle)) = line.strip_prefix("handle ").and_then(|line| line.split_once(' ')) else {
        assert_eq!(line, "ready");
        return made;
      };
      made.handles.insert(name.into(), Handle(handle.parse().unwrap()));
    }
  }

  pub fn takes_for_each_answer(&self, how_long: Duration) {
    ask(self.handles["window"], WM_APP, how_long.as_millis() as usize, 0);
  }

  pub fn said(&self) -> Vec<String> {
    let mut said = self.said.borrow_mut();
    said.extend(self.lines.try_iter());
    said.clone()
  }

  #[track_caller]
  pub fn says(&self, wanted: &str) {
    let ends = Instant::now() + Duration::from_secs(5);
    while !self.said().iter().any(|line| line == wanted) {
      assert!(Instant::now() < ends, "it said only {:?}", self.said());
      thread::yield_now();
    }
  }
}

impl Drop for Made {
  fn drop(&mut self) {
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}
