use jiff::{Timestamp, ZonedDateTime};
use tokio::sync::watch;

#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use mac::MacClock as SystemClock;
#[cfg(windows)]
pub use windows::WindowsClock as SystemClock;

/// Whoever waits for a time of day asks here and not a timer of the runtime: that one stands still while the computer sleeps, and
/// knows nothing of a clock that is set.
pub trait Clock: Send + Sync + 'static {
  fn now(&self) -> ZonedDateTime;

  /// Changes when the time has come that [`Clock::wakes_at`] was given last, and when the clock was set, its zone was changed or
  /// the computer has woken up. So whoever waits looks again, and may look for nothing.
  fn follow(&self) -> watch::Receiver<()>;

  /// Takes the place of the time that it was given before.
  fn wakes_at(&self, time: Timestamp);
}
