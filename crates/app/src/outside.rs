use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::{ptr, thread};

use futures_util::future::BoxFuture;
use lurq::app::window::WindowHandle;
use lurq::files::{DroppedFile, FileDialog};
use lurq::raw_window_handle::RawWindowHandle;
use simpleharness_ui::i18n::Words;
use url::Url;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
  GetForegroundWindow, IsIconic, IsWindowArranged, IsWindowVisible, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow,
  ShowWindow,
};
use windows_sys::core::HRESULT;

use crate::known::WindowPlace;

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
  fn edit_script(&self, file: &str);
}

const TOP: i32 = 32;
/// What `ShellExecuteW` answers up to here is an error.
const LARGEST_ERROR: usize = 32;

pub struct System;

impl Outside for System {
  fn show(&self, url: &Url) {
    open_page(url, lurq::app::open_url);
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

  fn is_in_front(&self, window: &WindowHandle) -> bool {
    let Some(window) = made(window) else { return false };
    let window = window.get() as HWND;
    // SAFETY: both only look, and answer for a window that is gone as well.
    unsafe { GetForegroundWindow() == window && IsIconic(window) == 0 }
  }

  fn to_front(&self, window: &WindowHandle) {
    let Some(window) = made(window) else { return };
    let window = window.get() as HWND;
    // SAFETY: no pointer is handed over, and a window that is gone is an error that Windows says.
    unsafe {
      // One that is only just being made comes by itself, once it has its place.
      if IsWindowVisible(window) == 0 {
        return;
      }
      if IsIconic(window) != 0 {
        ShowWindow(window, SW_RESTORE);
      }
      SetForegroundWindow(window);
    }
  }

  fn open_folder(&self, folder: &str) {
    let folder = folder.to_owned();
    // Explorer can take its time.
    thread::spawn(move || shell("explore", &folder));
  }

  fn edit_script(&self, file: &str) {
    // The default verb for JavaScript can execute the file.
    let file = file.to_owned();
    thread::spawn(move || shell("edit", &file));
  }
}

fn open_page(url: &Url, open: impl FnOnce(&str) -> Result<(), lurq::app::OpenUrlError> + Send + 'static) {
  let url = url.clone();
  thread::spawn(move || {
    if let Err(error) = open(url.as_str()) {
      tracing::warn!("the browser cannot be opened: {error}");
    }
  });
}

/// With `open` Windows would start a program that has taken the place of the folder.
fn shell(verb: &str, folder: &str) {
  let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
  let (operation, folder) = (wide(verb), wide(folder));
  // SAFETY: both texts end with a zero and live until the call is over, and Windows only reads them.
  let answer = unsafe {
    ShellExecuteW(
      ptr::null_mut(),
      operation.as_ptr(),
      folder.as_ptr(),
      ptr::null(),
      ptr::null(),
      SW_SHOWNORMAL,
    )
  };
  if answer as usize <= LARGEST_ERROR {
    tracing::warn!("Explorer cannot perform {verb}: {}", answer as usize);
  }
}

fn made(window: &WindowHandle) -> Option<NonZeroIsize> {
  match window.raw_window_handle() {
    Some(RawWindowHandle::Win32(window)) => Some(window.hwnd),
    _ => None,
  }
}

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;

#[link(name = "dwmapi")]
unsafe extern "system" {
  fn DwmGetWindowAttribute(window: HWND, attribute: u32, value: *mut c_void, size: u32) -> HRESULT;
}

pub fn is_rounded(window: NonZeroIsize) -> bool {
  let (window, mut wish) = (window.get() as HWND, 0_u32);
  // SAFETY: Windows writes one `u32`, for which there is room, and answers for a window that is gone with an error.
  let (answer, is_beside_another) = unsafe {
    let (value, size) = ((&raw mut wish).cast(), size_of::<u32>() as u32);
    let answer = DwmGetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, value, size);
    (answer, IsWindowArranged(window) != 0)
  };
  // Windows 10 rounds no window and does not know what is asked here.
  answer >= 0 && !is_beside_another
}

#[cfg(test)]
mod tests {
  use std::cell::RefCell;
  use std::sync::mpsc;
  use std::time::Duration;

  use tracing::{Level, field::Field, span};
  use url::Url;

  use super::open_page;

  #[test]
  fn outside_opening_a_page_does_not_wait_for_the_browser() {
    let url = Url::parse("https://example.com/a?b=c#d").unwrap();
    let (returned, wait) = mpsc::channel();
    let (opened, page) = mpsc::channel();
    let timeout = Duration::from_secs(5);
    open_page(&url, move |address| {
      wait.recv_timeout(timeout).unwrap();
      opened.send(address.to_owned()).unwrap();
      Ok(())
    });
    returned.send(()).unwrap();
    assert_eq!(page.recv_timeout(timeout).unwrap(), url.as_str());
  }

  #[test]
  fn outside_warns_when_the_browser_cannot_be_opened() {
    struct Log(mpsc::Sender<(Level, String)>);

    impl tracing::Subscriber for Log {
      fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
      }
      fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
      }
      fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
      fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
      fn enter(&self, _: &span::Id) {}
      fn exit(&self, _: &span::Id) {}
      fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut |field: &Field, value: &dyn std::fmt::Debug| {
          if field.name() == "message" {
            self.0.send((*event.metadata().level(), format!("{value:?}"))).unwrap();
          }
        });
      }
    }

    // The worker logs after the opener returns, so keep its subscriber until the thread ends.
    thread_local! {
      static LOG: RefCell<Option<tracing::subscriber::DefaultGuard>> = const { RefCell::new(None) };
    }
    let (send, log) = mpsc::channel();
    let url = Url::parse("https://example.com/").unwrap();
    open_page(&url, move |_| {
      LOG.set(Some(tracing::subscriber::set_default(Log(send))));
      Err(lurq::app::OpenUrlError::Failed("no browser installed".to_owned()))
    });
    let (level, message) = log.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(level, Level::WARN);
    assert_eq!(message, "the browser cannot be opened: no browser installed");
  }
}
