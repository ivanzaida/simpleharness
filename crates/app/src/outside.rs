use std::path::PathBuf;
use std::thread;

use futures_util::future::BoxFuture;
use lurq::app::window::WindowHandle;
use lurq::files::{DroppedFile, FileDialog};
use simpleharness_ui::i18n::Words;
use url::Url;

use crate::known::WindowPlace;

#[cfg_attr(windows, path = "outside/windows.rs")]
#[cfg_attr(target_os = "macos", path = "outside/mac.rs")]
mod system;

#[cfg(windows)]
pub use system::is_rounded;

pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

pub trait Outside: Send + Sync + 'static {
  /// Only for `desk::show`, which looks at the address first: this opens whatever it is given.
  fn show(&self, url: &Url);

  fn folder(&self, title: &str, window: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>>;

  fn pictures(&self, words: &Words, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>>;

  fn is_on_a_screen(&self, place: &WindowPlace) -> bool;

  fn is_in_front(&self, window: &WindowHandle) -> bool;

  fn to_front(&self, window: &WindowHandle);

  fn open_folder(&self, folder: &str);
}

const TOP: i32 = 32;

/// In physical pixels.
struct Strip {
  left: i32,
  top: i32,
  right: i32,
  bottom: i32,
}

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

  fn pictures(&self, words: &Words, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
    let dialog = FileDialog::new()
      .title(&words.t("outside.choose_pictures"))
      .filter(&words.t("outside.pictures"), &PICTURES);
    Box::pin(dialog.multiple(true).pick(window))
  }

  fn is_on_a_screen(&self, place: &WindowPlace) -> bool {
    // Half of it, in the middle: at its ends are the buttons, and a corner is not enough.
    let quarter = i32::try_from(place.width / 4).unwrap_or(i32::MAX);
    let left = place.x.saturating_add(quarter);
    system::is_on_a_screen(Strip {
      left,
      top: place.y,
      right: left.saturating_add(quarter.saturating_mul(2)),
      bottom: place.y.saturating_add(TOP),
    })
  }

  fn is_in_front(&self, window: &WindowHandle) -> bool {
    system::is_in_front(window)
  }

  fn to_front(&self, window: &WindowHandle) {
    system::to_front(window);
  }

  fn open_folder(&self, folder: &str) {
    let folder = folder.to_owned();
    // It can take its time.
    thread::spawn(move || system::show_folder(&folder));
  }
}
