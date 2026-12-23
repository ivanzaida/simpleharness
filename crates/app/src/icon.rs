use std::sync::Arc;

use lurq::app::{Window, WindowIcon};
use lurq::images::{ImageDecodeError, ImageSource, decode_image};

const ON_TASKBAR: f32 = 24.0;

pub struct Drawn {
  pub size: u32,
  png: &'static [u8],
}

macro_rules! drawn {
  ($($size:literal),*) => {
    [$(Drawn { size: $size, png: include_bytes!(concat!("../../../designs/icon/", $size, ".png")) }),*]
  };
}

pub static DRAWN: [Drawn; 12] = drawn![24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256];

impl Drawn {
  pub fn icon(&self) -> Result<WindowIcon, ImageDecodeError> {
    let picture = decode_image(&ImageSource::Bytes(Arc::from(self.png)), None)?;
    Ok(WindowIcon::from_image_data(&picture))
  }
}

/// Windows scales what does not fit, and a smaller picture gets blurred more by that than a larger one.
pub fn at(scale: f32) -> &'static Drawn {
  // What is no number becomes 0 here.
  let shown = (ON_TASKBAR * scale).ceil() as u32;
  let [.., largest] = &DRAWN;
  DRAWN.iter().find(|drawn| drawn.size >= shown).unwrap_or(largest)
}

pub fn give_to(window: &Window) {
  // A handle says for ever what the scale was when it was taken.
  let window = window.handle();
  match at(window.info().scale_factor).icon() {
    Ok(icon) => window.set_icon(icon),
    Err(error) => tracing::warn!("the icon of the window cannot be read: {error}"),
  }
}
