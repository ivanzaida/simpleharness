//! Takes a picture of what a window would show, without one on the screen: lurq draws it as it always does, for a window
//! that is hidden, and hands over what it has drawn.

use std::fs;
use std::num::NonZeroIsize;
use std::path::Path;
use std::ptr;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use lurq::app::events::ClipboardImage;
use lurq::app::render_engine::{CapturedFrame, RenderCaptureTarget, RenderEngine, RenderFrameCapture};
use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::{App, Tree};
use lurq::layout::render_list::RenderList;
use lurq::raw_window_handle::{
  DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
use windows_sys::core::w;

/// The graphics card can have much to do when many tests want one.
const PATIENCE: Duration = Duration::from_secs(60);

type Frames = mpsc::Receiver<Result<CapturedFrame, String>>;

pub struct Camera {
  window: Hidden,
  frames: Frames,
}

impl Camera {
  /// From now on the tree, which is so large, draws into pictures.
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
      window: Hidden::new(),
      frames,
    }
  }

  pub fn take(&mut self, tree: &mut Tree, app: &mut App, file: &Path) {
    // Nobody has asked for what was drawn before.
    while self.frames.try_recv().is_ok() {}
    tree.request_redraw();
    tree.pass(app, &self.window);
    let frame = self.frames.recv_timeout(PATIENCE).expect("a picture comes");
    let frame = frame.expect("it can be drawn");
    if let Some(folder) = file.parent() {
      fs::create_dir_all(folder).unwrap();
    }
    fs::write(file, png(frame.width, frame.height, frame.rgba)).unwrap();
    println!("picture: {}", file.display());
  }
}

/// Writes pixels as a PNG: four bytes each, row by row.
pub fn png(width: u32, height: u32, rgba: Vec<u8>) -> Vec<u8> {
  let picture = ClipboardImage::from_rgba(width, height, rgba).expect("it has all its pixels");
  picture.to_png().expect("it can be written")
}

/// Draws as ever, and gives away each picture.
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
    self.engine.render_with_capture(list, window, display, Some(capture))
  }
}

/// A window that is never shown. The graphics card wants one to draw for.
struct Hidden(HWND);

impl Hidden {
  fn new() -> Self {
    // SAFETY: the class is one that Windows has itself, and all that may be missing is.
    let window = unsafe {
      CreateWindowExW(
        0,
        w!("STATIC"),
        w!("picture"),
        WS_POPUP,
        0,
        0,
        16,
        16,
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null(),
      )
    };
    assert!(!window.is_null(), "Windows gives no window");
    Self(window)
  }
}

impl HasWindowHandle for Hidden {
  fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
    let window = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
    // SAFETY: the window is there for as long as this is.
    Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(window).into()) })
  }
}

impl HasDisplayHandle for Hidden {
  fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
    Ok(DisplayHandle::windows())
  }
}

impl Drop for Hidden {
  fn drop(&mut self) {
    // SAFETY: it was made on this thread, for a camera does not leave its screen.
    unsafe { DestroyWindow(self.0) };
  }
}
