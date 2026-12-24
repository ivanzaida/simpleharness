use std::path::PathBuf;

use futures_util::future::BoxFuture;
use lurq::app::window::WindowHandle;
use lurq::files::{DroppedFile, FileDialog};
use simpleharness_ui::i18n::Words;
use url::Url;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};

use crate::known::WindowPlace;

pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

pub trait Outside: Send + Sync + 'static {
  /// Only for `desk::show`, which looks at the address first: this opens whatever it is given.
  fn show(&self, url: &Url);

  fn folder(&self, title: &str, window: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>>;

  fn pictures(&self, words: &Words, window: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>>;

  fn is_on_a_screen(&self, place: &WindowPlace) -> bool;
}

const TOP: i32 = 32;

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
