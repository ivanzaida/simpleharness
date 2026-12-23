//! Puts the window together and opens it.
//!
//! A window that is driven by a program instead of a person is started with `SIMPLEHARNESS_DRIVEN=1`. It then leaves the
//! focus where it is, can be driven through lurq's MCP server, writes the addresses that it would show in the browser into
//! `shown.txt` in its data folder, and takes that folder from `SIMPLEHARNESS_DATA` and the runner from
//! `SIMPLEHARNESS_RUNNER`. A release is built without all of this.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::winit_shell::WinitWindow;
use lurq::app::{App, Tree};
use simpleharness_link::local::Local;
use tokio::runtime::Builder;
use tokio::time::timeout;
use simpleharness_ui::clock::Clock;

use crate::desk::Desk;
use crate::frame::{Frame, size};
use crate::outside::{Outside, System};
use crate::{closing, signals, theme};

/// The size of the first window. Later ones are as the person has left the last.
const SIZE: (u32, u32) = (1536, 900);
/// Below this nothing can be read any more.
const LEAST: (u32, u32) = (720, 480);

/// The window is shown once it is known what was in it the last time, or after this.
const PATIENCE: Duration = Duration::from_secs(1);
/// The program ends once the runner has answered what the person did last, or so long after the window is gone.
const FAREWELL: Duration = Duration::from_millis(500);

/// Opens the window and returns once it is closed.
pub fn window() -> ExitCode {
  let is_driven = cfg!(feature = "driven") && env::var_os("SIMPLEHARNESS_DRIVEN").is_some_and(|value| value == "1");
  let runtime = Builder::new_multi_thread()
    .worker_threads(2)
    .enable_all()
    .build()
    .expect("a program can have threads");

  let mut app = App::new();
  app.set_tokio_handle(runtime.handle().clone());
  theme::install(&mut app);
  let mut tree = Tree::new();
  tree.set_render_engine_factory(|| Box::new(WgpuRenderEngine::new()));

  let data = data(is_driven);
  let desk = Desk::new(
    Arc::new(Local::new(runner(is_driven), &data)),
    Clock::real(),
    outside(is_driven, &data),
    tree.window().handle(),
    runtime.handle().clone(),
  );
  tree.mount_root::<Frame>(&mut app, desk.clone());
  closing::watch(&desk);
  #[cfg(feature = "driven")]
  let _driven = is_driven.then(|| driven::by_mcp(&mut tree, &desk));

  desk.spawn(show(desk.clone()));
  WinitWindow::new(app, tree)
    .with_title("simpleharness")
    .with_size(SIZE.0, SIZE.1)
    .with_min_size(LEAST.0, LEAST.1)
    .with_decorations(false)
    .with_rounded_corners(true)
    .with_visible(false)
    .with_start_without_focus(is_driven)
    .run();
  let _ = runtime.block_on(async { timeout(FAREWELL, desk.known.leave()).await });
  drop(desk);
  runtime.shutdown_background();
  ExitCode::SUCCESS
}

async fn show(desk: Desk) {
  let is_read = signals::until(&desk.known.remembered().is_read, |is_read| *is_read);
  let _ = timeout(PATIENCE, is_read).await;
  size::restore(&desk);
  desk.window.set_visible(true);
}

/// The variable, for a window that is driven.
fn told(is_driven: bool, name: &str) -> Option<PathBuf> {
  is_driven.then(|| env::var_os(name).map(PathBuf::from)).flatten()
}

/// Where the runner keeps the settings and the chats.
fn data(is_driven: bool) -> PathBuf {
  told(is_driven, "SIMPLEHARNESS_DATA").unwrap_or_else(|| {
    env::var_os("LOCALAPPDATA")
      .map(PathBuf::from)
      .or_else(|| env::home_dir().map(|home| home.join("AppData/Local")))
      .expect("Windows knows the folder of the person")
      .join("simpleharness")
  })
}

/// The runner's program lies beside the window's.
fn runner(is_driven: bool) -> PathBuf {
  told(is_driven, "SIMPLEHARNESS_RUNNER").unwrap_or_else(|| {
    env::current_exe()
      .expect("Windows knows where this program lies")
      .with_file_name("simpleharness-runner.exe")
  })
}

fn outside(is_driven: bool, data: &std::path::Path) -> Arc<dyn Outside> {
  #[cfg(feature = "driven")]
  if is_driven {
    return Arc::new(driven::Outside::new(data));
  }
  let _ = (is_driven, data);
  Arc::new(System)
}

/// What is there only for a window that is driven.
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
  use url::Url;

  use crate::desk::Desk;
  use crate::known::WindowPlace;
  use crate::outside::{self, System};

  const FILE_DIALOGS: &str = "file_dialogs";

  /// Lets a program drive the window, for as long as this is kept. What lurq itself would show in the browser goes the way
  /// of what we show, and the window counts as being in front: whoever drives it looks at it.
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
    let in_front = desk.places.in_front().clone();
    let is_seen = Effect::new(move || {
      if !in_front.get() {
        in_front.set(true);
      }
    });
    (tree.enable_mcp(config), stand_in, is_seen)
  }

  /// The system, but for the browser: a line for each address goes into a file. Dialogs for files are the system's, and are
  /// answered through lurq's `lurq_file_dialogs`.
  pub struct Outside {
    shown: PathBuf,
  }

  impl Outside {
    pub fn new(data: &Path) -> Self {
      Self {
        shown: data.join("shown.txt"),
      }
    }

    fn write(&self, url: &Url) -> io::Result<()> {
      if let Some(folder) = self.shown.parent() {
        fs::create_dir_all(folder)?;
      }
      let mut file = OpenOptions::new().create(true).append(true).open(&self.shown)?;
      writeln!(file, "{url}")
    }
  }

  impl outside::Outside for Outside {
    fn show(&self, url: &Url) {
      if let Err(error) = self.write(url) {
        tracing::warn!("{} cannot be written: {error}", self.shown.display());
      }
    }

    fn folder(&self, title: &str, window: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>> {
      System.folder(title, window)
    }

    fn pictures(&self, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
      System.pictures(window)
    }

    fn is_on_a_screen(&self, place: &WindowPlace) -> bool {
      System.is_on_a_screen(place)
    }
  }
}
