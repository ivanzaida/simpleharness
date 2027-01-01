use std::fs;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use lurq::app::events::ClipboardImage;
use lurq::app::render_engine::{CapturedFrame, RenderCaptureTarget, RenderEngine, RenderFrameCapture};
use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::{App, Tree};
use lurq::layout::render_list::RenderList;
use lurq::raw_window_handle::{DisplayHandle, WindowHandle};

pub use aside::Aside;

#[cfg_attr(target_os = "macos", path = "camera/mac.rs")]
mod aside;

const PATIENCE: Duration = Duration::from_secs(60);

type Frames = mpsc::Receiver<Result<CapturedFrame, String>>;

pub struct Camera {
  window: Aside,
  frames: Frames,
}

impl Camera {
  pub fn before(tree: &mut Tree, (width, height): (u32, u32)) -> Self {
    let (sender, frames) = mpsc::channel();
    let target = RenderCaptureTarget::Bytes(Arc::new(move |frame| {
      let _ = sender.send(frame);
    }));
    tree.set_render_engine_factory(move || {
      let mut capture = Capture {
        engine: WgpuRenderEngine::new(),
        target: target.clone(),
        size: (width, height),
      };
      // The tree says it only when it changes.
      capture.resize(width, height);
      Box::new(capture)
    });
    Self {
      window: Aside::hidden(),
      frames,
    }
  }

  pub fn take(&mut self, tree: &mut Tree, app: &mut App, own_window: Option<&Aside>, file: &Path) {
    // Those of earlier passes.
    while self.frames.try_recv().is_ok() {}
    tree.request_redraw();
    tree.pass(app, own_window.unwrap_or(&self.window));
    let frame = self.frames.recv_timeout(PATIENCE).expect("a picture comes");
    let frame = frame.expect("it can be drawn");
    if let Some(folder) = file.parent() {
      fs::create_dir_all(folder).expect("the pictures have a folder");
    }
    fs::write(file, png(frame.width, frame.height, frame.rgba)).expect("a picture can be written");
    println!("picture: {}", file.display());
  }
}

pub fn png(width: u32, height: u32, rgba: Vec<u8>) -> Vec<u8> {
  let picture = ClipboardImage::from_rgba(width, height, rgba).expect("it has all its pixels");
  picture.to_png().expect("it can be written")
}

struct Capture {
  engine: WgpuRenderEngine,
  target: RenderCaptureTarget,
  size: (u32, u32),
}

impl RenderEngine for Capture {
  fn resize(&mut self, width: u32, height: u32) {
    self.size = (width, height);
    self.engine.resize(width, height);
  }

  fn set_scale_factor(&mut self, scale: f32) {
    self.engine.set_scale_factor(scale);
  }

  fn render(&mut self, list: &RenderList, window: WindowHandle<'_>, display: DisplayHandle<'_>) -> bool {
    let (width, height) = self.size;
    let capture = RenderFrameCapture {
      x: 0,
      y: 0,
      width,
      height,
      target: self.target.clone(),
      window_clip: None,
    };
    let engine = &mut self.engine;
    aside::draws(|| engine.render_with_capture(list, window, display, Some(capture)))
  }
}
