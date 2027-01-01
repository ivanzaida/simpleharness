use std::time::{Duration, Instant};

use super::super::window::place_in_sight;
use super::super::{Area, Handle, Largest, Picture, Point, Stop, Trouble};
use super::tree::{common, from};
use crate::tools::Image;
use crate::tools::picture::pack;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, RgbImage};

#[cfg_attr(windows, path = "picture/windows.rs")]
#[cfg_attr(target_os = "macos", path = "picture/mac.rs")]
mod system;

use system::Source;
pub(super) use system::Watching;

const PRINT: Duration = Duration::from_secs(3);
const TILE_WIDTH: usize = 4;
const TILE_HEIGHT: usize = 16;
/// In a field that has the focus a line blinks. On Windows it is two pixels wide, and on a Mac it shines on what is beside it.
const WIDEST_CARET: usize = if cfg!(windows) { 2 } else { 3 };
const HIGHEST_CARET: usize = 7;
/// Some menus are as high as that.
const FARTHEST_MENU: i32 = 1500;
const WHITE: u32 = 0xffff_ffff;

#[derive(Default)]
pub struct Camera {
  #[cfg(test)]
  pub(super) pictures: usize,
  #[cfg(test)]
  pub(super) fail_at: Option<usize>,
  #[cfg(test)]
  pub(super) during_capture: Option<Box<dyn FnOnce()>>,
  source: Source,
}

/// Each pixel is blue, green, red and how much it covers, from the lowest byte on.
#[derive(Clone, Debug, PartialEq)]
struct Shot {
  pixels: Vec<u32>,
  /// Which of them may not be what the window shows. None if it is empty.
  unsure: Vec<bool>,
  width: usize,
  height: usize,
}

pub struct Scene {
  /// Red, green, blue and 255.
  pixels: Vec<u32>,
  /// As in [`Shot`].
  unsure: Vec<bool>,
  width: usize,
  height: usize,
  /// From that of the window.
  pub corner: Point,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Frame {
  source: Area,
  pub size: (u32, u32),
}

impl Frame {
  fn section(self, area: Area) -> Result<Area, Trouble> {
    let bounds = |start: i32, length: i32, small: u32, large: i32| {
      let start = u64::try_from(start).ok()?;
      let length = u64::try_from(length).ok()?;
      let (small, large) = (u64::from(small), large as u64);
      if length == 0 || start + length > small {
        return None;
      }
      let first = start * large / small;
      let end = ((start + length) * large).div_ceil(small);
      Some((first as i32, (end - first) as i32))
    };
    let (x, width) = bounds(area.x, area.width, self.size.0, self.source.width).ok_or(Trouble::Changed)?;
    let (y, height) = bounds(area.y, area.height, self.size.1, self.source.height).ok_or(Trouble::Changed)?;
    Ok(Area {
      x: self.source.x + x,
      y: self.source.y + y,
      width,
      height,
    })
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tiles {
  tiles: Vec<u32>,
  /// As in [`Shot`].
  unsure: Vec<bool>,
  columns: usize,
  size: (usize, usize),
  corner: Point,
}

#[derive(Debug, PartialEq)]
pub enum Compared {
  Same,
  /// So little that it can be the line that blinks in a field, or a single digit.
  MayBlink,
  Other,
}

#[derive(Clone, Copy)]
pub enum Stands {
  Alone,
  /// The next one shows [whether it was right](Tiles::confirmed_by).
  InARow,
}

pub enum NoPicture {
  /// As password managers and players of films do it.
  Kept,
  Failed,
}

impl Camera {
  #[cfg(all(test, windows))]
  pub(super) fn spoils_each_print(&mut self, spoils: system::Spoils) {
    self.source.printed.clear();
    self.source.spoils = Some(spoils);
  }

  pub(super) fn watch(&mut self, window: Handle, stop: &Stop) -> Result<Option<Watching>, Trouble> {
    self.source.watch(window, stop)
  }

  pub fn take(
    &mut self,
    window: &super::Window,
    popups_front_first: &[Handle],
    stands: Stands,
    stop: &Stop,
  ) -> Result<Scene, NoPicture> {
    #[cfg(test)]
    {
      self.pictures += 1;
      if self.fail_at == Some(self.pictures) {
        self.fail_at = None;
        return Err(NoPicture::Failed);
      }
      if let Some(change) = self.during_capture.take() {
        change();
      }
    }
    let at = place_in_sight(window.handle);
    let own = self.source.shoot(window.handle, stands, stop)?;
    let mut shots = vec![(at, own)];
    let near = popups_front_first
      .iter()
      .rev()
      .filter(|popup| is_near(at, place_in_sight(**popup)));
    let began = Instant::now();
    for popup in near {
      if began.elapsed() >= PRINT || !super::whose::is_of(&window.app, *popup) {
        return Err(NoPicture::Failed);
      }
      shots.push((place_in_sight(*popup), self.source.shoot(*popup, stands, stop)?));
    }
    Ok(put_together(at, &shots))
  }
}

/// What is far away would make a picture of mostly nothing. Its controls are listed all the same.
pub(super) fn is_near(window: Area, popup: Area) -> bool {
  let around = Area {
    x: window.x - FARTHEST_MENU,
    y: window.y - FARTHEST_MENU,
    width: window.width + 2 * FARTHEST_MENU,
    height: window.height + 2 * FARTHEST_MENU,
  };
  common(around, popup) == Some(popup)
}

fn put_together(window: Area, shots_from_below: &[(Area, Shot)]) -> Scene {
  let right = shots_from_below
    .iter()
    .map(|(at, _)| at.x + at.width)
    .max()
    .unwrap_or(0);
  let bottom = shots_from_below
    .iter()
    .map(|(at, _)| at.y + at.height)
    .max()
    .unwrap_or(0);
  let left = shots_from_below.iter().map(|(at, _)| at.x).min().unwrap_or(0);
  let top = shots_from_below.iter().map(|(at, _)| at.y).min().unwrap_or(0);
  let (width, height) = ((right - left).max(1) as usize, (bottom - top).max(1) as usize);
  let mut pixels = vec![WHITE; width * height];
  let is_sure = shots_from_below.iter().all(|(_, shot)| shot.unsure.is_empty());
  let mut unsure = vec![false; if is_sure { 0 } else { width * height }];
  for (at, shot) in shots_from_below {
    let place = common(
      from(*at, Point { x: left, y: top }),
      Area {
        x: 0,
        y: 0,
        width: width as i32,
        height: height as i32,
      },
    );
    let Some(place) = place else { continue };
    let rows = shot.pixels.chunks_exact(shot.width.max(1)).take(place.height as usize);
    for (row, colours) in rows.enumerate() {
      let start = (place.y as usize + row) * width + place.x as usize;
      let to = &mut pixels[start..start + (place.width as usize).min(shot.width)];
      for (to, colour) in to.iter_mut().zip(colours) {
        *to = over(*colour, *to);
      }
      if !is_sure {
        let start_of_row = row * shot.width;
        for (at, colour) in colours.iter().enumerate().take(place.width as usize) {
          let is_own = shot.unsure.get(start_of_row + at).is_some_and(|is| *is);
          let is_hidden = colour >> 24 == 255;
          unsure[start + at] = is_own || unsure[start + at] && !is_hidden;
        }
      }
    }
  }
  Scene {
    pixels,
    unsure,
    width,
    height,
    corner: Point {
      x: left - window.x,
      y: top - window.y,
    },
  }
}

/// The colour that comes is multiplied already with how much it covers, and its red and blue change places.
fn over(colour: u32, below: u32) -> u32 {
  let covers = colour >> 24;
  let turned = 0xff00_0000 | colour & 0x0000_ff00 | (colour >> 16) & 0xff | (colour & 0xff) << 16;
  if covers == 255 {
    return turned;
  }
  let mixed = [0, 8, 16].map(|at| {
    let left = (below >> at & 0xff) * (255 - covers) / 255;
    ((turned >> at & 0xff) + left).min(255) << at
  });
  0xff00_0000 | mixed[0] | mixed[1] | mixed[2]
}

impl Scene {
  pub fn tiles(&self) -> Tiles {
    let columns = self.width.div_ceil(TILE_WIDTH);
    let mut tiles = vec![0u32; columns * self.height.div_ceil(TILE_HEIGHT)];
    for (row, pixels) in self.pixels.chunks_exact(self.width).enumerate() {
      let tiles = &mut tiles[row / TILE_HEIGHT * columns..][..columns];
      for (tile, pixels) in tiles.iter_mut().zip(pixels.chunks(TILE_WIDTH)) {
        for pixel in pixels {
          *tile = (tile.rotate_left(5) ^ pixel).wrapping_mul(0x9e37_79b1);
        }
      }
    }
    let mut unsure = vec![false; if self.unsure.is_empty() { 0 } else { tiles.len() }];
    for (at, _) in self.unsure.iter().enumerate().filter(|(_, is)| **is) {
      unsure[at / self.width / TILE_HEIGHT * columns + at % self.width / TILE_WIDTH] = true;
    }
    Tiles {
      tiles,
      unsure,
      columns,
      size: (self.width, self.height),
      corner: self.corner,
    }
  }

  pub(super) fn picture(
    self,
    largest: Largest,
    detail: Option<(&Tiles, Frame, Area)>,
  ) -> Result<(Picture, Frame), Trouble> {
    let failed = |why: &dyn std::fmt::Display| Trouble::Refused(format!("The picture could not be made: {why}."));
    let source = match detail {
      None => Area {
        x: 0,
        y: 0,
        width: self.width as i32,
        height: self.height as i32,
      },
      Some((tiles, frame, area)) => {
        if tiles.size != (self.width, self.height) || tiles.corner != self.corner {
          return Err(Trouble::Changed);
        }
        frame.section(area)?
      }
    };
    let (width, height) = (source.width as u32, source.height as u32);
    let mut bytes = Vec::with_capacity(width as usize * height as usize * 3);
    for row in self
      .pixels
      .chunks_exact(self.width)
      .skip(source.y as usize)
      .take(height as usize)
    {
      for pixel in &row[source.x as usize..][..width as usize] {
        let [red, green, blue, _] = pixel.to_le_bytes();
        bytes.extend_from_slice(&[red, green, blue]);
      }
    }
    let image = RgbImage::from_raw(width, height, bytes).ok_or_else(|| failed(&"its size is wrong"))?;
    let mut image = DynamicImage::from(image);
    let fits = fit(width, height, largest);
    if fits != (width, height) {
      image = image.resize_exact(fits.0, fits.1, FilterType::Lanczos3);
    }
    let (format, bytes) = pack(image, ImageFormat::Png).map_err(|error| failed(&error))?;
    let picture = Picture {
      image: Image {
        media_type: format.to_mime_type().into(),
        bytes: bytes.into(),
      },
      width: fits.0,
      height: fits.1,
    };
    Ok((picture, Frame { source, size: fits }))
  }
}

fn fit(width: u32, height: u32, largest: Largest) -> (u32, u32) {
  let (wide, high) = (f64::from(width), f64::from(height));
  let by_side = f64::from(largest.side) / wide.max(high);
  let by_pixels = (f64::from(largest.pixels) / (wide * high)).sqrt();
  let scale = by_side.min(by_pixels);
  if scale >= 1.0 {
    return (width, height);
  }
  if by_side <= by_pixels {
    // Multiplying back by a rounded ratio can lose a pixel even on the longer side.
    let side = |side: u32| ((u64::from(side) * u64::from(largest.side) / u64::from(width.max(height))) as u32).max(1);
    return (side(width), side(height));
  }
  let side = |side: f64| ((side * scale) as u32).max(1);
  (side(wide), side(high))
}

impl Tiles {
  /// Not if only a line blinks in a field, or no window would ever be at rest.
  pub fn differ(&self, other: &Self) -> bool {
    self.differ_where(other, |_| true)
  }

  pub fn surely_differ(&self, other: &Self) -> bool {
    self.differ_where(other, |at| [self, other].iter().all(|of| !of.is_unsure(at)))
  }

  fn is_unsure(&self, at: usize) -> bool {
    self.unsure.get(at).is_some_and(|is| *is)
  }

  /// What both show alike is sure.
  pub fn confirmed_by(&self, before: &Self) -> Self {
    let mut confirmed = self.clone();
    if (self.size, self.corner) == (before.size, before.corner) {
      let pairs = self.tiles.iter().zip(&before.tiles);
      for (unsure, (now, before)) in confirmed.unsure.iter_mut().zip(pairs) {
        *unsure &= now != before;
      }
      if !confirmed.unsure.contains(&true) {
        confirmed.unsure.clear();
      }
    }
    confirmed
  }

  fn differ_where(&self, other: &Self, counts: impl Fn(usize) -> bool) -> bool {
    if (self.size, self.corner) != (other.size, other.corner) {
      return true;
    }
    let changed = self.tiles.iter().zip(&other.tiles).enumerate();
    let changed = changed
      .filter(|(at, (one, other))| one != other && counts(*at))
      .map(|(at, _)| at);
    let places: Vec<_> = changed.map(|at| (at % self.columns, at / self.columns)).collect();
    let span = |of: fn(&(usize, usize)) -> usize| {
      let least = places.iter().map(of).min().unwrap_or(0);
      places.iter().map(of).max().unwrap_or(0) - least + 1
    };
    !places.is_empty() && (span(|place| place.0) > WIDEST_CARET || span(|place| place.1) > HIGHEST_CARET)
  }

  pub fn compare(&self, other: &Self, part_of_the_window: Area) -> Compared {
    if self.corner != other.corner {
      return Compared::Other;
    }
    let part = from(part_of_the_window, self.corner);
    let inside = |of: &Self| {
      let all = Area {
        x: 0,
        y: 0,
        width: of.size.0 as i32,
        height: of.size.1 as i32,
      };
      common(part, all)
    };
    let Some(area) = inside(self).filter(|area| inside(other) == Some(*area)) else {
      return Compared::Other;
    };
    let columns = area.x as usize / TILE_WIDTH..=(area.x + area.width - 1) as usize / TILE_WIDTH;
    let rows = area.y as usize / TILE_HEIGHT..=(area.y + area.height - 1) as usize / TILE_HEIGHT;
    let cut = |of: &Self| -> Vec<u32> {
      let tiles = rows
        .clone()
        .flat_map(|row| columns.clone().map(move |column| (row, column)));
      tiles.map(|(row, column)| of.tiles[row * of.columns + column]).collect()
    };
    let cut_out = |of: &Self| Self {
      tiles: cut(of),
      unsure: Vec::new(),
      columns: columns.clone().count(),
      size: (0, 0),
      corner: Point::default(),
    };
    let (one, other) = (cut_out(self), cut_out(other));
    match one == other {
      true => Compared::Same,
      false if one.differ(&other) => Compared::Other,
      false => Compared::MayBlink,
    }
  }

  pub(super) fn place_in_the_window(&self, in_the_picture: Point, frame: Frame) -> Option<Point> {
    let Frame {
      source,
      size: (width, height),
    } = frame;
    let is_in = (0..width as i32).contains(&in_the_picture.x) && (0..height as i32).contains(&in_the_picture.y);
    let back = |at: i32, small: u32, large: i32| ((f64::from(at) + 0.5) * f64::from(large) / f64::from(small)) as i32;
    is_in.then(|| Point {
      x: back(in_the_picture.x, width, source.width) + source.x + self.corner.x,
      y: back(in_the_picture.y, height, source.height) + source.y + self.corner.y,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  pub(super) const RED: u32 = 0xffff_0000;
  pub(super) const BLACK: u32 = 0xff00_0000;

  pub(super) fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
    Area { x, y, width, height }
  }

  pub(super) fn plain(colour: u32, width: usize, height: usize) -> Shot {
    Shot {
      pixels: vec![colour; width * height],
      unsure: Vec::new(),
      width,
      height,
    }
  }

  pub(super) fn scene(shot: Shot) -> Scene {
    let at = area(0, 0, shot.width as i32, shot.height as i32);
    put_together(at, &[(at, shot)])
  }

  #[test]
  fn look_puts_a_menu_over_its_window() {
    let window = area(100, 100, 10, 10);
    let shots = [
      (window, plain(RED, 10, 10)),
      (area(95, 105, 10, 10), plain(0x8000_0080, 10, 10)),
    ];
    let scene = put_together(window, &shots);
    assert_eq!((scene.width, scene.height), (15, 15));
    assert_eq!((scene.corner.x, scene.corner.y), (-5, 0));
    let at = |x: usize, y: usize| scene.pixels[y * scene.width + x].to_le_bytes();
    assert_eq!(at(14, 0), [255, 0, 0, 255]);
    assert_eq!(at(0, 0), [255; 4]);
    // Half of what is below can be seen through it.
    assert_eq!(at(7, 7), [127, 0, 128, 255]);
    assert_eq!(at(0, 14), [127, 127, 255, 255]);
    assert!(is_near(window, area(95, 105, 10, 10)) && !is_near(window, area(9000, 105, 10, 10)));
  }

  #[test]
  fn look_makes_a_picture_as_large_as_asked() {
    let largest = |side, pixels| Largest { side, pixels };
    assert_eq!(fit(800, 600, largest(1000, 1_000_000)), (800, 600));
    assert_eq!(fit(4000, 2000, largest(1000, 10_000_000)), (1000, 500));
    assert_eq!(fit(582, 388, largest(300, 1_000_000)), (300, 200));
    assert_eq!(fit(582, 400, largest(300, 1_000_000)), (300, 206));
    let (width, height) = fit(4000, 2000, largest(4000, 80_000));
    assert!(width * height <= 80_000 && width == 400, "{width} x {height}");
    assert_eq!(fit(4000, 1, largest(100, 100)), (100, 1));
    let (picture, _) = scene(plain(RED, 40, 20)).picture(largest(20, 1000), None).unwrap();
    let image = image::load_from_memory(&picture.image.bytes).unwrap().into_rgb8();
    assert_eq!((picture.width, picture.height), (20, 10));
    assert_eq!((image.dimensions(), image.get_pixel(5, 5).0), ((20, 10), [255, 0, 0]));
  }

  #[test]
  fn look_does_not_take_a_blinking_line_for_a_change() {
    let empty = plain(WHITE, 400, 300);
    let with = |place: Area| {
      let mut shot = empty.clone();
      for row in place.y..place.y + place.height {
        let start = row as usize * shot.width + place.x as usize;
        shot.pixels[start..start + place.width as usize].fill(BLACK);
      }
      scene(shot).tiles()
    };
    let before = scene(empty.clone()).tiles();
    assert!(!before.differ(&before));
    assert!(!before.differ(&with(area(103, 50, 2, 40))));
    assert_eq!(before.differ(&with(area(100, 50, 12, 12))), cfg!(windows));
    assert!(before.differ(&with(area(100, 50, 16, 12))));
    assert!(before.differ(&with(area(103, 0, 2, 300))));
    let far = with(area(300, 200, 50, 50));
    let near = |other: &Tiles, x: i32, y: i32| before.compare(other, area(x - 24, y - 24, 48, 48));
    let (same, may_blink, other) = (Compared::Same, Compared::MayBlink, Compared::Other);
    assert!(near(&far, 310, 210) == other && near(&far, 290, 195) == other);
    assert!(near(&far, 100, 100) == same && near(&far, 0, 0) == same);
    let line = with(area(103, 50, 2, 40));
    assert!(near(&line, 100, 60) == may_blink && near(&line, 300, 60) == same);
    assert_eq!(near(&scene(plain(WHITE, 200, 100)).tiles(), 195, 95), other);
  }

  #[test]
  fn look_counts_no_change_where_a_picture_is_unsure() {
    let window = area(0, 0, 400, 300);
    let with = |changed: &[Area], unsure: &[Area]| {
      let mut shot = plain(WHITE, 400, 300);
      shot.unsure = vec![false; if unsure.is_empty() { 0 } else { 400 * 300 }];
      for at in 0..400 * 300 {
        let is_in = |those: &[Area]| {
          those
            .iter()
            .any(|those| common(*those, area(at % 400, at / 400, 1, 1)).is_some())
        };
        if is_in(changed) {
          shot.pixels[at as usize] = BLACK;
        }
        if is_in(unsure) {
          shot.unsure[at as usize] = true;
        }
      }
      shot
    };
    let (strip, button) = (area(0, 100, 400, 50), area(40, 200, 60, 20));
    let whole = scene(with(&[], &[])).tiles();
    let partial = scene(with(&[strip], &[strip])).tiles();
    assert!(partial.differ(&whole) && !partial.surely_differ(&whole) && !whole.surely_differ(&partial));
    assert!(partial.surely_differ(&scene(with(&[button], &[])).tiles()));

    let unproven = scene(with(&[strip], &[window])).tiles();
    assert!(!unproven.surely_differ(&whole));
    assert!(!unproven.confirmed_by(&whole).surely_differ(&whole));
    assert!(unproven.confirmed_by(&unproven).surely_differ(&whole));
    let moves = scene(with(&[strip, button], &[window])).tiles();
    assert!(
      moves
        .confirmed_by(&scene(with(&[button], &[])).tiles())
        .surely_differ(&whole)
    );

    let popup = area(0, 90, 400, 80);
    let covered = |popups: &[(Area, Shot)]| {
      let below = [(window, with(&[strip], &[strip]))];
      put_together(window, &[&below[..], popups].concat()).tiles()
    };
    let menu = [(popup, plain(RED, 400, 80))];
    assert!(covered(&menu).surely_differ(&whole) && !covered(&[]).surely_differ(&whole));
  }

  #[test]
  fn look_finds_the_place_of_a_point_in_a_smaller_picture() {
    let window = area(100, 100, 400, 300);
    let shots = [
      (window, plain(RED, 400, 300)),
      (area(0, 100, 100, 100), plain(RED, 100, 100)),
    ];
    let scene = || put_together(window, &shots);
    let tiles = scene().tiles();
    let limit = Largest {
      side: 250,
      pixels: 100_000,
    };
    let (_, frame) = scene().picture(limit, None).unwrap();
    let place = |x, y| {
      tiles
        .place_in_the_window(Point { x, y }, frame)
        .map(|place| (place.x, place.y))
    };
    assert_eq!(place(50, 0), Some((1, 1)));
    assert_eq!(place(249, 149), Some((399, 299)));
    assert_eq!(place(0, 0), Some((-99, 1)));
    assert_eq!([place(250, 0), place(0, 150), place(-1, 0)], [None; 3]);
    let detail = Some((&tiles, frame, area(40, 10, 30, 40)));
    let (image, crop) = scene().picture(limit, detail).unwrap();
    assert_eq!((image.width, image.height), (60, 80));
    assert_eq!(
      tiles.place_in_the_window(Point::default(), crop),
      Some(Point { x: -20, y: 20 })
    );
    let (_, nested) = scene()
      .picture(limit, Some((&tiles, crop, area(55, 70, 5, 10))))
      .unwrap();
    assert_eq!(
      tiles.place_in_the_window(Point { x: 4, y: 9 }, nested),
      Some(Point { x: 39, y: 99 })
    );
    assert!(matches!(
      put_together(window, &shots[..1]).picture(limit, detail),
      Err(Trouble::Changed)
    ));
  }
}
