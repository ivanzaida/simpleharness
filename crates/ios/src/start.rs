use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::winit_shell::WinitWindow;
use lurq::app::{App, Tree};
use simpleharness_ui::i18n::{self, Texts};
use simpleharness_ui::{texts, theme};
use tokio::runtime::Builder;

use crate::frame::Frame;
use crate::look;
use crate::phone::Connection;

pub const TEXTS: Texts = texts!("en": "chats", "connect", "phone_settings", "sheets", "talk");

pub fn window() {
  #[cfg(all(target_os = "ios", target_abi = "sim"))]
  crate::simulator::has_no_indirect_commands();
  let runtime = Builder::new_multi_thread()
    .worker_threads(2)
    .enable_all()
    .build()
    .expect("a program can have threads");
  let mut app = App::new();
  app.set_tokio_handle(runtime.handle().clone());
  theme::install(&mut app);
  theme::leave_unknown_symbols_empty();
  look::install(&app);
  app.theme().set_preferred_appearance(None);
  i18n::install(&app, &[TEXTS]);
  i18n::fall_back_on_english(&app, |fault| tracing::warn!("{fault}"));
  let mut tree = Tree::new();
  tree.set_render_engine_factory(|| Box::new(WgpuRenderEngine::new()));
  tree.mount_root::<Frame>(&mut app, Connection::new());
  WinitWindow::new(app, tree).run();
}
