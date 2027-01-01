use lurq::app::theme::{PaletteColor, ThemePalette};
use lurq::node::color::Color;
use simpleharness_link::settings::Theme;

use super::Shade;

/// In the order that terminals number them: black, red, green, yellow, blue, magenta, cyan, white, and the same once more but
/// brighter.
pub(crate) const COLOURS: usize = 16;

const BRIGHT_IN_THE_DARK: [&str; 6] = ["#FFA198", "#86E29F", "#F2B394", "#A3CDFF", "#D3C5F2", "#9FDCD5"];
const BRIGHT_IN_THE_LIGHT: [&str; 6] = ["#C0392D", "#1E7B3C", "#AE5019", "#1F68CC", "#7B59C6", "#107A76"];

pub(crate) fn role(number: usize) -> PaletteColor {
  PaletteColor::extra(format!("terminal-{number}"))
}

pub(super) fn look(palette: &mut ThemePalette, theme: Theme) {
  for (number, colour) in colours(theme).into_iter().enumerate() {
    palette.set(role(number), colour);
  }
}

pub(crate) fn colours(theme: Theme) -> [Color; COLOURS] {
  let (black, white, brightest, bright) = match theme {
    Theme::Dark => (Shade::Frame, Shade::Text, Shade::StrongHover, BRIGHT_IN_THE_DARK),
    Theme::Light => (Shade::Text, Shade::Raised2, Shade::Panel, BRIGHT_IN_THE_LIGHT),
  };
  let [red, green, yellow, blue, magenta, cyan] = [
    Shade::Removed,
    Shade::Added,
    Shade::Attention,
    Shade::Link,
    Shade::CodeKeyword,
    Shade::CodeType,
  ]
  .map(|shade| shade.value(theme));
  let [
    bright_red,
    bright_green,
    bright_yellow,
    bright_blue,
    bright_magenta,
    bright_cyan,
  ] = bright.map(Color::from_hex);
  let [black, white, grey, brightest] = [black, white, Shade::Soft, brightest].map(|shade| shade.value(theme));
  [
    black,
    red,
    green,
    yellow,
    blue,
    magenta,
    cyan,
    white,
    grey,
    bright_red,
    bright_green,
    bright_yellow,
    bright_blue,
    bright_magenta,
    bright_cyan,
    brightest,
  ]
}
