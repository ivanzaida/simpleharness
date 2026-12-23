//! What the window asks of the system it runs on: its browser, and its dialogs for files and folders. A test answers in
//! place of the system.

use std::path::PathBuf;

use futures_util::future::BoxFuture;
use lurq::app::window::WindowHandle;
use lurq::files::{DroppedFile, FileDialog};
use url::Url;

/// The pictures that every agent can be shown.
pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

pub trait Outside: Send + Sync + 'static {
  /// Shows an address in the browser. What it is given has been looked at: `Desk::show`.
  fn show(&self, url: &Url);

  /// Lets the person choose a folder. Nothing if they close the dialog.
  fn folder(&self, title: &str, window: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>>;

  /// Lets the person choose pictures.
  fn pictures(&self, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>>;
}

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
}
