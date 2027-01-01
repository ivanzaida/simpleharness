use std::path::PathBuf;
use std::process::Command;
use std::{env, thread};

use futures_util::future::BoxFuture;
use lurq::app::window::WindowHandle;
use lurq::files::{DroppedFile, FileDialog};
use simpleharness_ui::i18n::Words;
use url::Url;

use crate::devices::Another;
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
  fn edit_script(&self, file: &str);

  /// In a window of its own.
  fn open_computer(&self, another: &Another);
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

  fn edit_script(&self, file: &str) {
    let file = file.to_owned();
    thread::spawn(move || system::edit_script(&file));
  }

  fn open_computer(&self, another: &Another) {
    let own = env::current_exe();
    let opened = own.and_then(|own| Command::new(own).args(another.arguments()).spawn());
    if let Err(error) = opened {
      tracing::warn!("a window for another computer cannot be opened: {error}");
    }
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
    let timeout = Duration::from_secs(60);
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
    let (level, message) = log.recv_timeout(Duration::from_secs(60)).unwrap();
    assert_eq!(level, Level::WARN);
    assert_eq!(message, "the browser cannot be opened: no browser installed");
  }
}
