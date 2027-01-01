use lurq::app::ctx::Ctx;
use lurq::node::color::Color;
use simpleharness_link::terminal::{Colour, Ink};

use crate::theme::{Shade, terminal};

const ENOUGH: f32 = 4.5;
const DIMMED: f32 = 0.35;
const STEPS: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Paint {
  pub letters: Color,
  /// `None` is the ground of the pane.
  pub behind: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Paints {
  letters: Color,
  ground: Color,
  selected: Color,
  first: [Color; terminal::COLOURS],
}

impl Paints {
  pub fn of(ctx: &Ctx) -> Self {
    let theme = ctx.theme();
    Self {
      letters: theme.palette_color(Shade::Text),
      ground: theme.palette_color(Shade::Panel),
      selected: theme.palette_color(Shade::Selection),
      first: std::array::from_fn(|number| theme.palette_color(terminal::role(number))),
    }
  }

  pub fn ink(&self, ink: &Ink, is_selected: bool) -> Paint {
    let mut letters = ink.letters.map_or((self.letters, true), |colour| self.colour(colour));
    let mut behind = ink.behind.map_or((self.ground, true), |colour| self.colour(colour));
    if ink.reversed {
      (letters, behind) = (behind, letters);
    }
    let is_hidden_by_its_colour = ink.letters.is_some() && ink.letters == ink.behind && !is_selected;
    if is_selected {
      behind = (self.selected, true);
    }
    if ink.dim {
      letters.0 = mixed(letters.0, behind.0, DIMMED);
    }
    let is_of_the_program = !letters.1 && !behind.1;
    Paint {
      letters: match is_hidden_by_its_colour || is_of_the_program {
        true => letters.0,
        false => readable(letters.0, behind.0),
      },
      behind: (behind.0 != self.ground).then_some(behind.0),
    }
  }

  pub fn under_the_cursor(&self) -> Color {
    self.ground
  }

  /// And whether it is one of the theme, which a program cannot know.
  fn colour(&self, colour: Colour) -> (Color, bool) {
    match colour {
      Colour::Own(red, green, blue) => (Color::new(red, green, blue, 255), false),
      Colour::Number(number) => match self.first.get(usize::from(number)) {
        Some(first) => (*first, true),
        None => (numbered(number), false),
      },
    }
  }
}

/// From 16 on: a cube of 6 by 6 by 6 colours and then 24 greys, the same in every terminal.
fn numbered(number: u8) -> Color {
  if let Some(grey) = number.checked_sub(232) {
    let light = 8 + 10 * grey;
    return Color::new(light, light, light, 255);
  }
  let in_cube = number.saturating_sub(16);
  let light = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
  Color::new(light(in_cube / 36), light(in_cube / 6 % 6), light(in_cube % 6), 255)
}

fn readable(letters: Color, behind: Color) -> Color {
  let (black, white) = (Color::new(0, 0, 0, 255), Color::new(255, 255, 255, 255));
  let farthest = match contrast(black, behind) > contrast(white, behind) {
    true => black,
    false => white,
  };
  (0..=STEPS)
    .map(|step| mixed(letters, farthest, f32::from(step) / f32::from(STEPS)))
    .find(|letters| contrast(*letters, behind) >= ENOUGH)
    .unwrap_or(farthest)
}

fn mixed(one: Color, other: Color, share: f32) -> Color {
  let part = |one: u8, other: u8| (f32::from(one) + (f32::from(other) - f32::from(one)) * share).round() as u8;
  Color::new(
    part(one.r(), other.r()),
    part(one.g(), other.g()),
    part(one.b(), other.b()),
    255,
  )
}

fn contrast(one: Color, other: Color) -> f32 {
  let (one, other) = (light(one), light(other));
  (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn light(colour: Color) -> f32 {
  let part = |part: u8| {
    let part = f32::from(part) / 255.0;
    if part <= 0.040_45 {
      part / 12.92
    } else {
      ((part + 0.055) / 1.055).powf(2.4)
    }
  };
  0.2126 * part(colour.r()) + 0.7152 * part(colour.g()) + 0.0722 * part(colour.b())
}

#[cfg(test)]
mod tests {
  use simpleharness_link::settings::Theme;

  use super::*;

  fn paints(theme: Theme) -> Paints {
    let first = terminal::colours(theme);
    Paints {
      letters: Shade::Text.value(theme),
      ground: Shade::Panel.value(theme),
      selected: Shade::Selection.value(theme),
      first,
    }
  }

  fn ink(letters: impl Into<Option<Colour>>, behind: impl Into<Option<Colour>>) -> Ink {
    Ink {
      letters: letters.into(),
      behind: behind.into(),
      ..Ink::default()
    }
  }

  #[test]
  fn all_colours_of_the_theme_can_be_read() {
    for theme in [Theme::Dark, Theme::Light] {
      let paints = paints(theme);
      let all: Vec<_> = (0..16)
        .map(|number| Some(Colour::Number(number)))
        .chain([None])
        .collect();
      for letters in &all {
        for behind in &all {
          for (is_selected, dim, reversed) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (false, false, true),
          ] {
            let ink = Ink {
              dim,
              reversed,
              ..ink(*letters, *behind)
            };
            let paint = paints.ink(&ink, is_selected);
            let ground = paint.behind.unwrap_or(paints.ground);
            let of_one_colour = letters.is_some() && letters == behind;
            assert!(
              of_one_colour || contrast(paint.letters, ground) >= ENOUGH,
              "{theme:?}: {letters:?} on {behind:?}"
            );
          }
        }
      }
    }
  }

  #[test]
  fn what_a_program_chooses_itself_stays() {
    let paints = paints(Theme::Dark);
    let (grey, blue) = (Colour::Own(60, 60, 60), Colour::Own(0, 0, 90));
    let paint = paints.ink(&ink(grey, blue), false);
    assert_eq!(paint.letters, Color::new(60, 60, 60, 255));
    assert_eq!(paint.behind, Some(Color::new(0, 0, 90, 255)));
    assert_eq!(numbered(16), Color::new(0, 0, 0, 255));
    assert_eq!(numbered(208), Color::new(255, 135, 0, 255));
    assert_eq!(numbered(231), Color::new(255, 255, 255, 255));
    assert_eq!(numbered(255), Color::new(238, 238, 238, 255));
  }

  #[test]
  fn reversed_the_two_change_places() {
    let paints = paints(Theme::Light);
    let ink = Ink {
      reversed: true,
      ..Ink::default()
    };
    let paint = paints.ink(&ink, false);
    assert_eq!((paint.letters, paint.behind), (paints.ground, Some(paints.letters)));
  }
}
