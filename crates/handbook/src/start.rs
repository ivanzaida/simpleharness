use std::env;
use std::process::ExitCode;

use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::winit_shell::WinitWindow;
use lurq::app::{App, Tree};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::{i18n, theme};
use tokio::runtime::Builder;

use crate::frame::{Book, Frame};

pub const SIZE: (u32, u32) = (1200, 900);
pub const LEAST: (u32, u32) = (720, 480);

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
  theme::leave_unknown_symbols_empty();
  i18n::install(&app, &[]);
  i18n::fall_back_on_english(&app, |fault| eprintln!("{fault}"));
  let mut tree = Tree::new();
  tree.set_render_engine_factory(|| Box::new(WgpuRenderEngine::new()));

  let clock = Clock::real();
  let (ticking, drawn) = (clock.clone(), clock.clone());
  runtime.spawn(async move { ticking.tick().await });
  let book = Book::new(clock);
  tree.mount_root::<Frame>(&mut app, book.clone());
  #[cfg(feature = "driven")]
  let _driven = is_driven.then(|| {
    let config = lurq::mcp::McpConfig::new().app_name("handbook");
    (tree.enable_mcp(config), book.around.keys.stay_in_front())
  });
  WinitWindow::new(app, tree)
    .with_title("Handbook")
    .with_size(SIZE.0, SIZE.1)
    .with_min_size(LEAST.0, LEAST.1)
    .with_decorations(false)
    .with_rounded_corners(true)
    .with_start_without_focus(is_driven)
    .on_paint(move |_, _, _| drawn.frame_is_handed_over())
    .run();
  runtime.shutdown_background();
  ExitCode::SUCCESS
}
