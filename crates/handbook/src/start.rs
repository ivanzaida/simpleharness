use std::process::ExitCode;

use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::winit_shell::WinitWindow;
use lurq::app::{App, Tree};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::theme;
use tokio::runtime::Builder;

use crate::frame::{Book, Frame};

pub const SIZE: (u32, u32) = (1200, 900);
pub const LEAST: (u32, u32) = (720, 480);

pub fn window() -> ExitCode {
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

  let clock = Clock::real();
  let ticking = clock.clone();
  runtime.spawn(async move { ticking.tick().await });
  tree.mount_root::<Frame>(&mut app, Book::new(clock));
  WinitWindow::new(app, tree)
    .with_title("Handbook")
    .with_size(SIZE.0, SIZE.1)
    .with_min_size(LEAST.0, LEAST.1)
    .with_decorations(false)
    .with_rounded_corners(true)
    .run();
  runtime.shutdown_background();
  ExitCode::SUCCESS
}
