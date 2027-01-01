use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs, panic};

use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::winit_shell::WinitWindow;
use lurq::app::{App, Tree, Window};
use simpleharness_link::data_folder::{BROWSER, Home};
use simpleharness_link::devices::door_to;
use simpleharness_link::fault;
use simpleharness_link::local::{Local, Through};
use simpleharness_link::runner::Runner;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::{self, Texts, Words};
use simpleharness_ui::{signals, texts, theme};
use tokio::runtime::Builder;
use tokio::sync::Notify;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

#[cfg(target_os = "macos")]
use crate::address::mac;
use crate::address::{Started, listens, started};
use crate::closing;
use crate::computers::{Computers, Reaches};
use crate::data::{Data, OnThisComputer, has_a_relay, keeper, keeps_in};
use crate::desk::Desk;
use crate::devices::{Another, Devices};
#[cfg(windows)]
use crate::ended;
use crate::frame::{Frame, size};
use crate::icon;
use crate::outside::{Outside, System};
#[cfg(windows)]
use crate::registered;
use crate::web::Web;
use crate::web::profiles::THIS_COMPUTER;
use crate::web::system::Browser;

const SIZE: (u32, u32) = (1536, 900);
const LEAST: (u32, u32) = (720, 480);

pub const TEXTS: Texts = texts!(
  "en": "accounts", "agent_menu", "agents", "approvals", "browser", "busy", "closing", "compacts", "computers", "crashed", "details", "devices", "ends",
  "frame", "general", "goal", "going_back", "helpers", "message_box", "outside", "panes", "pictures", "questions", "search", "server_form",
  "servers", "scripts", "secrets", "sidebar", "slash", "steps", "storage", "transcript", "under_box", "updates", "usage",
  "woken_tasks", "worktrees",
);

const PATIENCE: Duration = Duration::from_secs(1);
const NEVER_MADE: Duration = Duration::from_secs(5);
const FAREWELL: Duration = Duration::from_millis(500);

pub(crate) fn is_driven() -> bool {
  cfg!(feature = "driven") && env::var_os("SIMPLEHARNESS_DRIVEN").is_some_and(|value| value == "1")
}

pub fn window() -> ExitCode {
  let is_driven = is_driven();
  let runtime = Builder::new_multi_thread()
    .worker_threads(2)
    .enable_all()
    .build()
    .expect("a program can have threads");
  let data = data(is_driven);
  reports_faults_in(data.clone());
  let another = Another::told(env::args_os().skip(1));
  let started = runtime.block_on(async {
    match &another {
      // As if from outside, so that a window that is open for this computer comes to the front.
      Some(another) => started(&door_to(&keeps_in(&data), &another.id), Some(OsString::new())).await,
      None => started(data.home(), env::args_os().nth(1)).await,
    }
  });
  let Started::AsWindow { door, chat } = started else {
    return ExitCode::SUCCESS;
  };
  #[cfg(windows)]
  if !is_driven {
    runtime.spawn_blocking(registered::keep);
  }

  let mut app = App::new();
  app.set_tokio_handle(runtime.handle().clone());
  theme::install(&mut app);
  theme::leave_unknown_symbols_empty();
  i18n::install(&app, &[TEXTS]);
  i18n::fall_back_on_english(&app, |fault| tracing::warn!("{fault}"));
  let mut tree = Tree::new();
  tree.set_render_engine_factory(|| Box::new(WgpuRenderEngine::new()));

  // Beside the runner's own, and of this program alone: no other browser of the person has its profiles there.
  let browser = {
    let (data, words, runtime) = (data.clone(), Words::of_app(&app), runtime.handle().clone());
    move |computer: &str| {
      let data = data.clone();
      let folder = move || Some(data.folder().ok()?.join(BROWSER));
      Arc::new(Browser::new(
        folder,
        computer,
        Clock::real(),
        words.clone(),
        runtime.clone(),
      ))
    }
  };
  let web = browser(another.as_ref().map_or(THIS_COMPUTER, |another| &another.id));
  let runner = runner(is_driven);
  let keeper = keeper(&runner, &data, is_driven);
  let has_a_relay = has_a_relay(&data);
  let (runner, devices): (Arc<dyn Runner>, _) = match &another {
    Some(Another { id, name }) => {
      let through = Through::new(keeper, door_to(&keeps_in(&data), id), name.clone());
      (Arc::new(through), None)
    }
    None => {
      let keeper = Arc::new(keeper);
      if has_a_relay {
        runtime.spawn(keeps_connected(keeper.clone()));
      }
      let here = OnThisComputer::new(runner, data.clone());
      (Arc::new(here), Some(Devices::new(keeper, Clock::real())))
    }
  };
  let desk = Desk::new(
    runner,
    devices,
    Clock::real(),
    outside(is_driven, data.home()),
    web,
    tree.window().handle(),
    runtime.handle().clone(),
  );
  if let Ok(folder) = data.folder() {
    #[cfg(windows)]
    ended::report_in(&folder);
    desk.faults.look_in(&folder);
  }
  let computers = match another.is_none() {
    true => Computers::with_others(
      desk.clone(),
      has_a_relay,
      OverTheRelay {
        keeper: self::keeper(&self::runner(is_driven), &data, is_driven),
        keeps_in: keeps_in(&data),
        browser,
      },
    ),
    false => desk.clone().into(),
  };
  tree.mount_root::<Frame>(&mut app, computers.clone());
  closing::watch(&desk);
  #[cfg(target_os = "macos")]
  if another.is_none() {
    mac::hears(&computers);
  }
  if let Some(chat) = chat {
    computers.opens(chat);
  }
  let listening = door.map(|door| AbortOnDropHandle::new(runtime.spawn(listens(door, computers.clone()))));
  #[cfg(feature = "driven")]
  let _driven = is_driven.then(|| driven::by_mcp(&mut tree, &desk));

  let is_made = Arc::new(Notify::new());
  let clock = desk.clock.clone();
  desk.spawn(show(desk.clone(), tree.window().clone(), is_made.clone()));
  let named = another.map(|another| Words::of_app(&app).t_args("devices.window", [("name", &another.name)]));
  WinitWindow::new(app, tree)
    .with_title(match &named {
      Some(named) => named,
      None if is_driven => "simpleharness (practice)",
      None => "simpleharness",
    })
    .with_size(SIZE.0, SIZE.1)
    .with_min_size(LEAST.0, LEAST.1)
    .with_decorations(false)
    .with_rounded_corners(true)
    .with_visible(false)
    .with_start_without_focus(is_driven)
    .on_position_changed(move |_, _| is_made.notify_one())
    .on_paint(move |_, _, _| clock.frame_is_handed_over())
    .run();
  // Whoever comes now finds another window, or becomes one.
  drop(listening);
  let _ = runtime.block_on(async { timeout(FAREWELL, computers.leave()).await });
  for desk in computers.all() {
    desk.pages.end();
    desk.pages.end_the_browser();
  }
  drop((desk, computers));
  runtime.shutdown_background();
  ExitCode::SUCCESS
}

struct OverTheRelay<B> {
  keeper: Local,
  keeps_in: PathBuf,
  browser: B,
}

impl<B: Fn(&str) -> Arc<Browser> + Send + Sync> Reaches for OverTheRelay<B> {
  fn reach(&self, another: &Another) -> (Arc<dyn Runner>, Arc<dyn Web>) {
    let door = door_to(&self.keeps_in, &another.id);
    let through = Through::new(self.keeper.clone(), door, another.name.clone());
    (Arc::new(through), (self.browser)(&another.id))
  }
}

fn reports_faults_in(data: Data) {
  let before = panic::take_hook();
  panic::set_hook(Box::new(move |panic| {
    before(panic);
    let Ok(folder) = data.folder() else { return };
    // The first start of all may break before the runner has made the folder.
    let _ = fs::create_dir_all(&folder);
    let _ = fault::report(&folder, fault::Program::Window, panic.location());
  }));
}

/// It is started at the sign-in, but nobody would start it again after an update before the next one.
async fn keeps_connected(keeper: Arc<dyn Runner>) {
  if let Err(error) = keeper.reach().await {
    tracing::warn!("this computer is not connected to its relay: {error}");
  }
}

async fn show(desk: Desk, window: Window, is_made: Arc<Notify>) {
  let is_read = signals::until(&desk.known.remembered().is_read, |is_read| *is_read);
  let _ = timeout(PATIENCE, is_read).await;
  // Before the window is made, its scale is 1 on every screen. lurq then tells its position, but promises that nowhere, and
  // an icon of the wrong size is better than no window.
  let _ = timeout(NEVER_MADE, is_made.notified()).await;
  icon::give_to(&window);
  size::restore(&desk);
  desk.window.set_visible(true);
  desk.window.set_minimized(false);
}

fn told(is_driven: bool, name: &str) -> Option<PathBuf> {
  is_driven.then(|| env::var_os(name).map(PathBuf::from)).flatten()
}

pub(crate) fn data(is_driven: bool) -> Data {
  let program = env::current_exe().ok();
  // What `dev.py` builds lies in a folder that it deletes later.
  let program = program
    .as_deref()
    .and_then(Path::parent)
    .filter(|_| !cfg!(feature = "driven"));
  Data::new(Home::new(home(is_driven), program))
}

fn home(is_driven: bool) -> PathBuf {
  told(is_driven, "SIMPLEHARNESS_DATA").unwrap_or_else(|| {
    folder_for_data()
      .expect("the system knows the folder of the person")
      .join("simpleharness")
  })
}

#[cfg(windows)]
fn folder_for_data() -> Option<PathBuf> {
  let told = env::var_os("LOCALAPPDATA").map(PathBuf::from);
  told.or_else(|| env::home_dir().map(|home| home.join("AppData/Local")))
}

#[cfg(target_os = "macos")]
fn folder_for_data() -> Option<PathBuf> {
  env::home_dir().map(|home| home.join("Library/Application Support"))
}

fn runner(is_driven: bool) -> PathBuf {
  told(is_driven, "SIMPLEHARNESS_RUNNER").unwrap_or_else(|| {
    env::current_exe()
      .expect("the system knows where this program lies")
      .with_file_name(format!("simpleharness-runner{}", env::consts::EXE_SUFFIX))
  })
}

pub(crate) fn outside(is_driven: bool, data: &Path) -> Arc<dyn Outside> {
  #[cfg(feature = "driven")]
  if is_driven {
    return Arc::new(driven::Outside::new(data));
  }
  let _ = (is_driven, data);
  Arc::new(System)
}

#[cfg(feature = "driven")]
mod driven {
  use std::fs::{self, OpenOptions};
  use std::io::{self, Write};
  use std::path::{Path, PathBuf};

  use futures_util::future::BoxFuture;
  use lurq::app::Tree;
  use lurq::app::open_url::{self, StandIn};
  use lurq::app::window::WindowHandle;
  use lurq::core::Effect;
  use lurq::files::DroppedFile;
  use lurq::mcp::{FileDialogBroker, McpConfig, McpHandle, Scope};
  use simpleharness_ui::i18n::Words;
  use url::Url;

  use crate::desk::Desk;
  use crate::devices::Another;
  use crate::known::WindowPlace;
  use crate::outside::{self, System};

  const FILE_DIALOGS: &str = "file_dialogs";

  pub fn by_mcp(tree: &mut Tree, desk: &Desk) -> (McpHandle, StandIn, Effect) {
    let config = McpConfig::new()
      .app_name("simpleharness")
      .scope(Scope::custom(FILE_DIALOGS))
      .file_dialogs(FileDialogBroker::new());
    let outside = desk.outside.clone();
    let stand_in = open_url::stand_in(move |url| {
      if let Ok(url) = Url::parse(url) {
        crate::desk::show(&*outside, &url);
      }
    });
    (tree.enable_mcp(config), stand_in, desk.keys.stay_in_front())
  }

  pub struct Outside {
    shown: PathBuf,
  }

  impl Outside {
    pub fn new(data: &Path) -> Self {
      Self {
        shown: data.join("shown.txt"),
      }
    }

    fn write(&self, shown: &str) -> io::Result<()> {
      if let Some(folder) = self.shown.parent() {
        fs::create_dir_all(folder)?;
      }
      let mut file = OpenOptions::new().create(true).append(true).open(&self.shown)?;
      writeln!(file, "{shown}")
    }

    fn shows(&self, shown: &str) {
      if let Err(error) = self.write(shown) {
        tracing::warn!("{} cannot be written: {error}", self.shown.display());
      }
    }
  }

  impl outside::Outside for Outside {
    fn show(&self, url: &Url) {
      self.shows(url.as_str());
    }

    fn folder(&self, title: &str, window: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>> {
      System.folder(title, window)
    }

    fn pictures(&self, words: &Words, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
      System.pictures(words, window)
    }

    fn is_on_a_screen(&self, place: &WindowPlace) -> bool {
      System.is_on_a_screen(place)
    }

    /// Whoever drives it looks at it, wherever it is.
    fn is_in_front(&self, _: &WindowHandle) -> bool {
      true
    }

    fn to_front(&self, _: &WindowHandle) {}

    fn edit_script(&self, file: &str) {
      self.open_folder(file)
    }
    fn open_folder(&self, folder: &str) {
      self.shows(folder);
    }

    fn open_computer(&self, another: &Another) {
      System.open_computer(another);
    }
  }
}

#[cfg(test)]
mod tests {
  use std::process::Command;

  use super::*;

  const FOLDER: &str = "WHERE_THE_WINDOW_BREAKS";

  #[test]
  #[ignore = "started by another test"]
  fn start_helper_that_breaks() {
    let Some(folder) = env::var_os(FOLDER) else { return };
    reports_faults_in(Data::new(Home::new(folder, None)));
    panic!("the words of Jane");
  }

  #[test]
  fn start_has_a_fault_of_the_window_reported() {
    let folder = tempfile::tempdir().unwrap();
    let broke = Command::new(env::current_exe().unwrap())
      .args(["--exact", "start::tests::start_helper_that_breaks", "--ignored"])
      .env(FOLDER, folder.path())
      .output()
      .unwrap();
    assert!(!broke.status.success());
    let report = fs::read_to_string(folder.path().join(fault::FILE)).unwrap();
    assert!(report.contains("Z simpleharness "), "{report}");
    assert!(report.contains("src/start.rs:"), "{report}");
    assert_eq!(report.lines().count(), 1, "{report}");
    assert!(!report.contains("Jane"), "{report}");
  }
}
