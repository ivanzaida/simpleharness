#[cfg(not(target_os = "ios"))]
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::winit_shell::WinitWindow;
use lurq::app::{App, Tree};
use simpleharness_devices::Safe;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::{self, Texts};
use simpleharness_ui::{texts, theme};
use tokio::runtime::{Builder, Handle};

use crate::around::Around;
use crate::frame::Frame;
use crate::kept::Kept;
use crate::look;
use crate::phone::Connection;
use crate::reach::{Nobody, OverRelay, Reaches};
use crate::system::System;

pub const TEXTS: Texts = texts!("en": "chats", "connect", "phone_settings", "sheets", "steps", "talk");

pub fn window() {
  #[cfg(all(target_os = "ios", target_abi = "sim"))]
  crate::simulator::has_no_indirect_commands();
  let runtime = Builder::new_multi_thread()
    .worker_threads(2)
    .enable_all()
    .build()
    .expect("a program can have threads");
  let around = around(runtime.handle());
  let mut app = App::new();
  app.set_tokio_handle(runtime.handle().clone());
  theme::install(&mut app);
  theme::leave_unknown_symbols_empty();
  look::install(&app);
  look::shows_in(app.theme(), around.kept.theme.get_untracked());
  i18n::install(&app, &[TEXTS]);
  i18n::fall_back_on_english(&app, |fault| tracing::warn!("{fault}"));
  let ticks = {
    let clock = around.clock.clone();
    runtime.spawn(async move { clock.tick().await })
  };
  let mut tree = Tree::new();
  tree.set_render_engine_factory(|| Box::new(WgpuRenderEngine::new()));
  tree.mount_root::<Frame>(&mut app, Connection::new(around));
  WinitWindow::new(app, tree).run();
  ticks.abort();
}

fn around(runtime: &Handle) -> Around {
  let folder = folder();
  let (safe, system) = own();
  let reaches: Arc<dyn Reaches> = match OverRelay::begins(runtime, folder.clone(), safe) {
    Ok(reaches) => Arc::new(reaches),
    Err(error) => {
      tracing::error!(%error, "nothing can be kept, so nobody can be reached");
      Arc::new(Nobody(error.to_string()))
    }
  };
  Around {
    reaches,
    system,
    kept: Kept::read(&folder, runtime.clone()),
    clock: Clock::real(),
    runtime: runtime.clone(),
  }
}

#[cfg(target_os = "ios")]
fn folder() -> PathBuf {
  let home = std::env::var_os("HOME").expect("iOS gives every app its folder");
  PathBuf::from(home).join("Library/Application Support/simpleharness")
}

#[cfg(target_os = "ios")]
fn own() -> (Arc<dyn Safe>, Arc<dyn System>) {
  (
    Arc::new(crate::safe::Keychain),
    Arc::new(crate::system::Iphone::default()),
  )
}

#[cfg(not(target_os = "ios"))]
fn folder() -> PathBuf {
  std::env::temp_dir().join(format!("simpleharness-ios-{}", std::process::id()))
}

#[cfg(not(target_os = "ios"))]
fn own() -> (Arc<dyn Safe>, Arc<dyn System>) {
  (Arc::new(NoSafe), Arc::new(crate::system::Nowhere))
}

/// A build for another system only shows how the app looks, and has to keep no key there.
#[cfg(not(target_os = "ios"))]
struct NoSafe;

#[cfg(not(target_os = "ios"))]
impl Safe for NoSafe {
  fn read(&self, _: &str) -> io::Result<Option<zeroize::Zeroizing<String>>> {
    Err(io::ErrorKind::Unsupported.into())
  }

  fn write(&self, _: &str, _: &str) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
  }

  fn remove(&self, _: &str) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
  }
}
