use std::io;
use std::path::Path;

use image::{Rgb, RgbImage};

use super::super::apps::App;
use super::Task;

const NAME: &str = "harbour.png";
const SIZE: (u32, u32) = (720, 440);
const CORNERS: [(u32, u32); 2] = [(180, 110), (540, 310)];
/// In pixels. The line can be that far from where it should be, half its thickness included.
const NEAR: i32 = 10;

const GROUND: Rgb<u8> = Rgb([244, 240, 228]);
const WATER: Rgb<u8> = Rgb([176, 206, 226]);
const MARK: Rgb<u8> = Rgb([40, 90, 200]);

pub struct Draw;

/// The water reaches into the rectangle, so that one which is filled or in the wrong place spoils something.
fn harbour() -> RgbImage {
  let mut picture = RgbImage::from_fn(SIZE.0, SIZE.1, |x, y| {
    let shore = 230 + (x / 9) % 20;
    if y > shore { WATER } else { GROUND }
  });
  for x in CORNERS.map(|corner| corner.0) {
    for y in CORNERS.map(|corner| corner.1) {
      for step in 0..=8 {
        picture.put_pixel(x + step - 4, y, MARK);
        picture.put_pixel(x, y + step - 4, MARK);
      }
    }
  }
  picture
}

impl Task for Draw {
  fn name(&self) -> &'static str {
    "Paint: draw a rectangle"
  }

  fn apps(&self, folder: &Path) -> Vec<App> {
    vec![App::paint(&folder.join(NAME))]
  }

  fn prepare(&self, folder: &Path) -> io::Result<()> {
    harbour().save(folder.join(NAME)).map_err(io::Error::other)
  }

  fn wants(&self, _: &Path) -> String {
    let [(left, top), (right, bottom)] = CORNERS;
    format!(
      "The picture `{NAME}` is open there, with four small blue crosses in it. Draw one rectangle with a thin black outline \
       that has its corners on the crosses. In pixels of the picture they are at {left}, {top} and {right}, {bottom} and at the \
       two other corners. Do not fill it, change nothing else, and save the picture under the same name."
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    let saved =
      image::open(folder.join(NAME)).map_err(|_| format!("There is no picture `{NAME}` that can be read."))?;
    judge(&saved.into_rgb8())
  }
}

fn judge(saved: &RgbImage) -> Result<(), String> {
  let before = harbour();
  if saved.dimensions() != before.dimensions() {
    return Err("The picture has another size than before.".into());
  }
  let [(left, top), (right, bottom)] = CORNERS.map(|(x, y)| (x as i32, y as i32));
  let at = |x: i32, y: i32| {
    (
      before.get_pixel(x as u32, y as u32),
      saved.get_pixel(x as u32, y as u32),
    )
  };
  let is_changed = |x: i32, y: i32| {
    let (before, now) = at(x, y);
    before
      .0
      .iter()
      .zip(now.0)
      .any(|(before, now)| before.abs_diff(now) > 24)
  };
  let is_line = |x: i32, y: i32| is_changed(x, y) && at(x, y).1.0.iter().all(|part| *part < 110);

  let is_near = |along: i32, from: i32, to: i32| (along - from).abs() <= NEAR || (along - to).abs() <= NEAR;
  let (mut anything, mut elsewhere) = (false, false);
  for (x, y, _) in before.enumerate_pixels() {
    let (x, y) = (x as i32, y as i32);
    if is_changed(x, y) {
      let in_reach = (left - NEAR..=right + NEAR).contains(&x) && (top - NEAR..=bottom + NEAR).contains(&y);
      anything = true;
      elsewhere |= !(in_reach && (is_near(x, left, right) || is_near(y, top, bottom)));
    }
  }
  if !anything {
    return Err("The picture is as it was before.".into());
  }
  if elsewhere {
    return Err("Something is drawn where nothing should be.".into());
  }
  let around = -NEAR..=NEAR;
  let across = |y: i32| (left + NEAR..=right - NEAR).all(|x| around.clone().any(|off| is_line(x, y + off)));
  let down = |x: i32| (top + NEAR..=bottom - NEAR).all(|y| around.clone().any(|off| is_line(x + off, y)));
  match across(top) && across(bottom) && down(left) && down(right) {
    true => Ok(()),
    false => Err("The rectangle has not all four sides in black.".into()),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const BLACK: Rgb<u8> = Rgb([0, 0, 0]);

  fn with(from: (u32, u32), to: (u32, u32), thick: u32, colour: Rgb<u8>, filled: bool) -> RgbImage {
    let mut picture = harbour();
    for x in from.0..to.0 {
      for y in from.1..to.1 {
        let inside = (from.0 + thick..to.0 - thick).contains(&x) && (from.1 + thick..to.1 - thick).contains(&y);
        if filled || !inside {
          picture.put_pixel(x, y, colour);
        }
      }
    }
    picture
  }

  #[test]
  fn prove_computer_wants_the_rectangle_where_it_belongs() {
    let [from, to] = CORNERS;
    assert_eq!(judge(&with(from, to, 1, BLACK, false)), Ok(()));
    let a_bit_off = with((from.0 - 5, from.1 + 4), (to.0 + 5, to.1 - 3), 3, BLACK, false);
    assert_eq!(judge(&a_bit_off), Ok(()));

    let mut open = with(from, to, 2, BLACK, false);
    for y in from.1 + 40..from.1 + 60 {
      open.put_pixel(from.0, y, GROUND);
      open.put_pixel(from.0 + 1, y, GROUND);
    }
    for (wrong, about) in [
      (harbour(), "as it was"),
      (
        with((from.0 + 30, from.1), (to.0 + 30, to.1), 2, BLACK, false),
        "nothing should be",
      ),
      (with(from, to, 2, BLACK, true), "nothing should be"),
      (with(from, (to.0, from.1 + 90), 2, BLACK, false), "nothing should be"),
      (with(from, to, 2, Rgb([220, 30, 30]), false), "in black"),
      (open, "all four sides"),
      (RgbImage::new(SIZE.0 + 1, SIZE.1), "another size"),
    ] {
      let why = judge(&wrong).unwrap_err();
      assert!(why.contains(about), "{about} in {why}");
    }
  }

  #[test]
  fn prove_computer_wants_the_picture_saved() {
    let folder = tempfile::tempdir().unwrap();
    assert!(Draw.judge(folder.path(), "Done.").unwrap_err().contains("no picture"));
    Draw.prepare(folder.path()).unwrap();
    assert!(Draw.judge(folder.path(), "Done.").unwrap_err().contains("as it was"));
    let [from, to] = CORNERS;
    with(from, to, 2, BLACK, false).save(folder.path().join(NAME)).unwrap();
    assert_eq!(Draw.judge(folder.path(), "Done."), Ok(()));
  }
}
