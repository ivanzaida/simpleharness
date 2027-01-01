#[cfg_attr(windows, path = "engine/windows.rs")]
#[cfg_attr(target_os = "macos", path = "engine/mac.rs")]
mod own;

pub use own::{
  Arrivals, Listens, after_a_step_through_history, forget_site, journal, may_not_start, may_send_a_form_unasked,
  missing, tell_the_theme,
};

pub struct Hears {
  pub is_at: Box<dyn Fn(&str) + Send + Sync>,
  pub comes: Box<dyn Fn(Came) + Send + Sync>,
  /// Within a page or in a frame of it, of which the engine never says that it loads.
  pub moves: Box<dyn Fn(&str) + Send + Sync>,
}

/// Another document in the page itself, not in a frame of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Came {
  Page {
    address: String,
  },
  /// The engine's own page, in place of the one at this address.
  Why {
    going: String,
  },
}
