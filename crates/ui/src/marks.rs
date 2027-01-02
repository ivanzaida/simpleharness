mod chat_name;
mod cursor;
mod frame;
mod ring;
mod sign;

use lurq::app::ctx::Ctx;
use lurq::app::window::Appearance;
use lurq::node::color::Color;
use simpleharness_link::settings::Theme;

pub use self::chat_name::ChatName;
pub(crate) use self::cursor::keyframes;
pub use self::cursor::{Cursor, Does, Reach};
pub use self::frame::{Corners, Frame, Line};
pub(crate) use self::ring::{SIDE, at_work};
pub use self::sign::{Press, Says, Sign};
use crate::theme::Shade;
use crate::words::agent_symbol;

const FAINT: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours {
  pub agent: Color,
  pub contrast: Color,
}

impl Colours {
  pub fn of(agent: &str, theme: Theme) -> Self {
    let agent = match (agent_symbol(agent), theme) {
      ("claude", _) => Color::from_hex("#D97757"),
      ("deepseek", _) => Color::from_hex("#4D6BFE"),
      ("codex", Theme::Dark) => Color::from_hex("#FFFFFF"),
      ("codex", Theme::Light) => Color::from_hex("#000000"),
      _ => Shade::Soft.value(theme),
    };
    Self {
      agent,
      contrast: Shade::OnStrong.value(theme),
    }
  }
}

pub(crate) fn theme(ctx: &Ctx) -> Theme {
  match ctx.theme().appearance() {
    Appearance::Dark => Theme::Dark,
    Appearance::Light => Theme::Light,
  }
}
