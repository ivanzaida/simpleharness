#[cfg_attr(windows, path = "complaints/windows.rs")]
#[cfg_attr(target_os = "macos", path = "complaints/mac.rs")]
mod own;

pub use own::{Listens, are_heard, begins};

const LONGEST_ADDRESS: usize = 200;

fn cut(address: &str) -> String {
  match address.char_indices().nth(LONGEST_ADDRESS) {
    Some((end, _)) => format!("{}...", &address[..end]),
    None => address.to_owned(),
  }
}

/// Every browser asks for it, whether the page has one or not.
fn is_its_icon(address: &str) -> bool {
  address.ends_with("/favicon.ico")
}
