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
use windows_sys::Win32::UI::WindowsAndMessaging::{
  CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::core::w;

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

  /// In `window` where the screen has one of its own.
  pub fn take(&mut self, tree: &mut Tree, app: &mut App, window: Option<&Aside>, file: &Path) {
    // Those of earlier passes.
    while self.frames.try_recv().is_ok() {}
    tree.request_redraw();
    tree.pass(app, window.unwrap_or(&self.window));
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
    self.engine.render_with_capture(list, window, display, Some(capture))
  }
}

/// Nobody sees it, and it never has the focus.
pub struct Aside(HWND);

const PAST_EVERY_SCREEN: i32 = 30_000;

impl Aside {
  fn hidden() -> Self {
    Self::new(0, 0, (16, 16))
  }

  /// To Windows it can be seen, for only then a page of the browser is drawn.
  pub fn past_every_screen((width, height): (u32, u32)) -> Self {
    let size = (width.cast_signed(), height.cast_signed());
    let window = Self::new(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, PAST_EVERY_SCREEN, size);
    // SAFETY: it was just made.
    unsafe { ShowWindow(window.0, SW_SHOWNOACTIVATE) };
    window
  }

  fn new(style: u32, at: i32, (width, height): (i32, i32)) -> Self {
    // SAFETY: the class is one that Windows has itself, and all that may be missing is.
    let window = unsafe {
      CreateWindowExW(
        style,
        w!("STATIC"),
        w!("picture"),
        WS_POPUP,
        at,
        at,
        width,
        height,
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

impl HasWindowHandle for Aside {
  fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
    let window = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
    // SAFETY: the window is there for as long as this is.
    Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(window).into()) })
  }
}

impl HasDisplayHandle for Aside {
  fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
    Ok(DisplayHandle::windows())
  }
}

impl Drop for Aside {
  fn drop(&mut self) {
    // SAFETY: it was made on this thread, for neither a camera nor a screen leaves it.
    unsafe { DestroyWindow(self.0) };
  }
}
