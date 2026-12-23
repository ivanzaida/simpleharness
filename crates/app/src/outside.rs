//! What the window asks of the system it runs on: its browser, its dialogs for files and folders, and its screens. A test
//! answers in place of the system.

use std::path::PathBuf;

use futures_util::future::BoxFuture;
use lurq::app::window::WindowHandle;
use lurq::files::{DroppedFile, FileDialog};
use url::Url;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};

use crate::known::WindowPlace;

/// The pictures that every agent can be shown.
pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

pub trait Outside: Send + Sync + 'static {
  /// Shows an address in the browser. What it is given has been looked at: `Desk::show`.
  fn show(&self, url: &Url);

  /// Lets the person choose a folder. Nothing if they close the dialog.
  fn folder(&self, title: &str, window: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>>;

  /// Lets the person choose pictures.
  fn pictures(&self, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>>;

  /// Whether somebody could take hold of a window there: a screen that was there the last time may be gone.
  fn is_on_a_screen(&self, place: &WindowPlace) -> bool;
}

/// So much of the top of a window is where one takes hold of it.
const TOP: i32 = 32;

/// The system itself.
pub struct System;

impl Outside for System {
  fn show(&self, url: &Url) {
    if let Err(error) = lurq::app::open_url(url.as_str()) {
      tracing::warn!("the browser cannot be opened: {error}");
    }
  }

  fn folder(&self, title: &str, window: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>> {
    Box::pin(FileDialog::new().title(title).pick_folder(window))
  }

  fn pictures(&self, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
    let dialog = FileDialog::new().title("Choose pictures").filter("Pictures", &PICTURES);
    Box::pin(dialog.multiple(true).pick(window))
  }

  fn is_on_a_screen(&self, place: &WindowPlace) -> bool {
    // Half of it, in the middle: at its ends are the buttons, and a corner is not enough.
    let quarter = i32::try_from(place.width / 4).unwrap_or(i32::MAX);
    let left = place.x.saturating_add(quarter);
    let top = RECT {
      left,
      top: place.y,
      right: left.saturating_add(quarter.saturating_mul(2)),
      bottom: place.y.saturating_add(TOP),
    };
    // SAFETY: Windows only reads the rectangle, and only during the call.
    let screen = unsafe { MonitorFromRect(&raw const top, MONITOR_DEFAULTTONULL) };
    !screen.is_null()
  }
}
