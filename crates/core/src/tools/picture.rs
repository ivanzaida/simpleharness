//! Images as models take them, wherever they come from: a file, the web or a server of the person's.

mod head;
#[cfg(test)]
mod memory;

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, ImageResult, Limits, RgbaImage};
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio_util::sync::CancellationToken;

use self::head::{END_OF_JPEG, Head, broken};
use crate::tools::Image;

/// The most that a model looks at. Anthropic makes everything smaller that is over 2,576 pixels on its longer side or
/// over 4,784 squares of 28 pixels, and refuses more than 3,000 on a side once a request holds over 20 images. OpenAI stops
/// at 2,048 pixels and 2,500 squares of 32, or looks at the original where a model can; that would cost several times as
/// much, in every request that follows.
/// As of 2026-12-22: platform.claude.com, "Vision", and developers.openai.com, "Images and vision".
const LONGEST_SIDE: f64 = 2576.0;
const MOST_PIXELS: f64 = (4784 * 28 * 28) as f64;
/// 5 MB as Base64, which is what Claude takes on Amazon Bedrock. Elsewhere it is 10 MB.
const LARGEST_IMAGE: usize = 5 * 1024 * 1024 / 4 * 3;
/// What unpacking may take, with all that the decoder needs beside the picture. It is enough for 89 million pixels of a PNG
/// or of a JPEG that comes in one pass, and a few hundred bytes can claim to hold billions.
///
/// To make it smaller afterwards can take as much again.
const LARGEST_UNPACKED: u64 = 256 * 1024 * 1024;
/// In megabytes. All images that are unpacked at the same time share it, whoever asked for them, and one that needs more
/// than half of it goes alone. If memory runs out, the runner is gone, with everything that it does.
static ROOM: Semaphore = Semaphore::const_new((LARGEST_UNPACKED >> 20) as usize);
/// JPEG and GIF can hold no longer side. A PNG can: a line of 200 million pixels fits into 25 KB.
const MOST_ON_A_SIDE: u32 = 65_535;
/// In one answer, those that cannot be shown counted too: a broken one takes its time all the same. From the 21st on,
/// Claude takes smaller images only.
const MOST_IMAGES: usize = 20;
/// Together. Every further request of the chat carries them again.
const MOST_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// Nobody reads it.
const GIVEN_UP: &str = "the call was given up";

pub struct Seen {
  pub image: Image,
  /// Such as "a PNG image of 640 x 480 pixels", and what was done to it.
  pub said: String,
}

/// Whether one answer can hold these images.
pub fn fit_together<'a>(images: impl IntoIterator<Item = &'a Image>) -> bool {
  let sizes = images.into_iter().map(|image| image.bytes.len());
  let (count, bytes) = sizes.fold((0, 0), |(count, bytes), size| (count + 1, bytes + size));
  count <= MOST_IMAGES && bytes <= MOST_IMAGE_BYTES
}

/// The images of an answer while it is put together.
#[derive(Default)]
pub struct Album {
  pub images: Vec<Image>,
  /// How many the answer has beside these.
  before: usize,
  /// How many were looked at for the whole answer.
  pub tried: usize,
  /// The answer took no more. The next are not even unpacked, for each may take seconds.
  pub has_left_out: bool,
}

impl Album {
  /// For a part of an answer that has `before` images already. `tried` is that of the album before.
  pub fn after(before: usize, tried: usize) -> Self {
    Self {
      before,
      tried,
      ..Self::default()
    }
  }

  /// Adds an image if it can be shown, and gives the words that stand for it in the text. `what` is such as "An image". For
  /// the rest see [`see`].
  pub fn add(&mut self, what: &str, bytes: &[u8], stop: &CancellationToken) -> String {
    match self.leaves_out(what) {
      Some(words) => words,
      None => self.take(what, see(bytes, stop)),
    }
  }

  /// The words for an image that need not be unpacked, because the answer takes no more.
  pub fn leaves_out(&mut self, what: &str) -> Option<String> {
    self.has_left_out |= self.tried == MOST_IMAGES;
    self.has_left_out.then(|| left_out(what))
  }

  /// Takes what has come of an image, and gives the words that stand for it in the text.
  pub fn take(&mut self, what: &str, seen: Result<Seen, String>) -> String {
    self.tried += 1;
    match seen {
      Ok(seen) if !fit_together(self.images.iter().chain([&seen.image])) => {
        self.has_left_out = true;
        left_out(what)
      }
      Ok(seen) => {
        self.images.push(seen.image);
        format!("[Image {}: {}]", self.before + self.images.len(), seen.said)
      }
      Err(problem) => format!("[{what} cannot be shown: {problem}]"),
    }
  }
}

fn left_out(what: &str) -> String {
  let megabytes = MOST_IMAGE_BYTES >> 20;
  format!(
    "[{what} left out: of one answer {MOST_IMAGES} images are looked at, and {megabytes} MB of them can be shown]"
  )
}

/// Whether something that begins with these bytes is an image of a kind that all models take.
pub fn is_one(beginning: &[u8]) -> bool {
  format(beginning).is_some()
}

fn format(beginning: &[u8]) -> Option<ImageFormat> {
  use ImageFormat::{Gif, Jpeg, Png, WebP};
  let format = image::guess_format(beginning).ok()?;
  matches!(format, Png | Jpeg | Gif | WebP).then_some(format)
}

/// Checks the whole image and makes it fit for a model. A broken one in a chat would make every later request fail.
///
/// This may take seconds and may have to wait for others, so it belongs on a thread of tokio's that may block. It ends soon
/// after `stop` is cancelled, but not while it unpacks, for `image` cannot tell its decoders to stop. The error continues
/// "cannot be shown: ".
pub fn see(bytes: &[u8], stop: &CancellationToken) -> Result<Seen, String> {
  let format = format(bytes).ok_or("it is broken, or neither PNG, JPEG, GIF nor WebP")?;
  let head = Head::of(format, bytes)?;
  let (width, height) = (head.width, head.height);
  // The decoder of GIF does not mind, but the models do.
  if width.min(height) == 0 {
    return Err("it is broken (it has no pixels)".into());
  }
  if width.max(height) > MOST_ON_A_SIDE {
    return Err(format!(
      "it has {width} x {height} pixels, and no side may have more than {MOST_ON_A_SIDE}"
    ));
  }
  if head.picture + head.beside > LARGEST_UNPACKED {
    return Err(format!(
      "it has {width} x {height} pixels, and to unpack it takes more than {} MB of memory",
      LARGEST_UNPACKED >> 20
    ));
  }
  // Until here nothing is in memory but the file, however long this has to wait.
  let _room = room(share(&head), stop).ok_or(GIVEN_UP)?;
  let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
  let mut limits = Limits::default();
  limits.max_alloc = Some(head.limit);
  reader.limits(limits);
  let mut decoder = reader.into_decoder().map_err(broken)?;
  if decoder.dimensions() != (width, height) || decoder.total_bytes() > head.picture {
    return Err("it is broken (it says two sizes)".into());
  }
  let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
  let mut image = DynamicImage::from_decoder(decoder).map_err(broken)?;
  if stop.is_cancelled() {
    return Err(GIVEN_UP.into());
  }

  // A camera only notes how it was held, and a model may not know of that.
  image.apply_orientation(orientation);
  let (width, height) = (image.width(), image.height());
  let name = name(format);
  let mut said = format!("a {name} image of {width} x {height} pixels");
  if orientation != Orientation::NoTransforms {
    // Whoever works on the file finds other places in it than the model sees.
    said += ", turned upright as the file notes";
  }
  if head.has_more {
    // Claude looks at no other either, and OpenAI takes no animation at all.
    said += ", of which this is only the first picture";
  }
  let (fit_width, fit_height) = fit(width, height);
  let is_smaller = (fit_width, fit_height) != (width, height);
  if is_smaller {
    said += &format!(", made smaller to {fit_width} x {fit_height}, which is as much as models look at");
    let (width, height) = rough((width, height), (fit_width, fit_height));
    if (width, height) != (image.width(), image.height()) {
      image = image.thumbnail_exact(width, height);
    }
    image = image.resize_exact(fit_width, fit_height, FilterType::Lanczos3);
  }
  if head.breaks_off {
    said += "; its data breaks off, so parts of it may be grey or blurred";
  }
  // The decoder takes a JPEG that breaks off, or has something behind its end. Who gets it next may not.
  let has_end = format != ImageFormat::Jpeg || bytes.ends_with(&END_OF_JPEG);
  let is_fine = !is_smaller && !head.has_more && has_end && orientation == Orientation::NoTransforms;
  let (format, bytes) = match is_fine && bytes.len() <= LARGEST_IMAGE {
    true => (format, bytes.into()),
    false => {
      let packed = pack(image, format).map_err(|error| format!("it cannot be packed again ({error})"))?;
      (packed.0, packed.1.into())
    }
  };
  Ok(Seen {
    image: Image {
      media_type: format.to_mime_type().into(),
      bytes,
    },
    said,
  })
}

/// The most bytes that such an image takes at once, from its beginning until it is packed again.
fn share(head: &Head) -> u64 {
  let size = (head.width, head.height);
  let smaller = fit(size.0, size.1);
  let pixels = |(width, height): (u32, u32)| u64::from(width) * u64::from(height);
  let smaller_picture = head.picture * pixels(smaller) / pixels(size);
  let unpacking = head.picture + head.beside + head.spare;
  // To turn it takes a second one of the same size.
  let fitting = head.picture + head.picture.max(between(size, smaller) + smaller_picture);
  // The picture, its lines as PNG packs them, and what is packed: that grows by doubling, and then for a moment is there
  // twice.
  let packing = 5 * smaller_picture;
  // And what the model gets.
  unpacking.max(fitting).max(packing) + LARGEST_IMAGE as u64
}

/// Waits until so many bytes are free, and keeps them until it is dropped. `None` if `stop` was cancelled first.
fn room(bytes: u64, stop: &CancellationToken) -> Option<SemaphorePermit<'static>> {
  let megabytes = bytes.min(LARGEST_UNPACKED).div_ceil(1 << 20) as u32;
  Handle::current().block_on(async {
    tokio::select! {
      biased;
      () = stop.cancelled() => None,
      room = ROOM.acquire_many(megabytes) => room.ok(),
    }
  })
}

/// Nothing is unpacked while a test holds this.
#[cfg(test)]
pub async fn all_room() -> SemaphorePermit<'static> {
  ROOM.acquire_many((LARGEST_UNPACKED >> 20) as u32).await.unwrap()
}

fn name(format: ImageFormat) -> &'static str {
  match format {
    ImageFormat::Jpeg => "JPEG",
    ImageFormat::Gif => "GIF",
    ImageFormat::WebP => "WebP",
    _ => "PNG",
  }
}

/// The largest size of this shape that models look at.
fn fit(width: u32, height: u32) -> (u32, u32) {
  let (wide, high) = (f64::from(width), f64::from(height));
  let scale = (LONGEST_SIDE / wide.max(high)).min((MOST_PIXELS / (wide * high)).sqrt());
  match scale < 1.0 {
    true => {
      let side = |side: f64| ((side * scale) as u32).max(1);
      (side(wide), side(high))
    }
    false => (width, height),
  }
}

/// The bytes of what is made on the way from the one size to the other: a picture of the old width and the new height, with
/// 16 bytes for each pixel.
fn between(from: (u32, u32), to: (u32, u32)) -> u64 {
  match from == to {
    true => 0,
    false => u64::from(from.0) * u64::from(to.1) * 16,
  }
}

/// The size from which the last step to `to` begins. That step keeps letters readable, but where it would take too much
/// memory, a simple average comes first.
fn rough(from: (u32, u32), to: (u32, u32)) -> (u32, u32) {
  match between(from, to) > LARGEST_UNPACKED {
    true => (2 * to.0, 2 * to.1),
    false => from,
  }
}

/// As PNG, which keeps letters sharp, unless it was a JPEG before or becomes too large.
fn pack(image: DynamicImage, from: ImageFormat) -> ImageResult<(ImageFormat, Vec<u8>)> {
  let image = match image.color().has_alpha() {
    true => DynamicImage::from(image.into_rgba8()),
    false => DynamicImage::from(image.into_rgb8()),
  };
  if from != ImageFormat::Jpeg {
    let mut packed = Cursor::new(Vec::new());
    image.write_to(&mut packed, ImageFormat::Png)?;
    if packed.get_ref().len() <= LARGEST_IMAGE {
      return Ok((ImageFormat::Png, packed.into_inner()));
    }
  }
  let image = on_white(image);
  let mut packed = Vec::new();
  for quality in [85, 60, 30] {
    packed.clear();
    image.write_with_encoder(JpegEncoder::new_with_quality(&mut packed, quality))?;
    if packed.len() <= LARGEST_IMAGE {
      break;
    }
  }
  Ok((ImageFormat::Jpeg, packed))
}

/// JPEG knows no transparency, and what is behind it may have any colour.
fn on_white(image: DynamicImage) -> DynamicImage {
  if !image.color().has_alpha() {
    return image;
  }
  let mut paper = RgbaImage::from_pixel(image.width(), image.height(), [255; 4].into());
  imageops::overlay(&mut paper, &image, 0, 0);
  DynamicImage::from(DynamicImage::from(paper).into_rgb8())
}

#[cfg(test)]
mod tests {
  use std::io::Cursor;
  use std::sync::Arc;
  use std::time::Duration;

  use image::codecs::gif::GifEncoder;
  use image::codecs::png::PngEncoder;
  use image::codecs::webp::WebPEncoder;
  use image::{DynamicImage, ExtendedColorType, Frame, ImageEncoder, ImageFormat, ImageReader, Rgb, RgbImage};
  use tokio::runtime;
  use tokio::task::spawn_blocking;
  use tokio::time::timeout;
  use tokio_util::sync::CancellationToken;

  use super::memory::most_during;
  use super::{
    Album, END_OF_JPEG, GIVEN_UP, Head, LARGEST_UNPACKED, MOST_IMAGES, MOST_ON_A_SIDE, Seen, all_room, between, fit,
    format, is_one, rough, share,
  };
  use crate::tools::Image;

  /// With tokio around it, as a tool has it.
  fn see(bytes: &[u8]) -> Result<Seen, String> {
    let runtime = runtime::Builder::new_current_thread().build().unwrap();
    let _inside = runtime.enter();
    super::see(bytes, &CancellationToken::new())
  }

  fn packed(image: &RgbImage, format: ImageFormat) -> Vec<u8> {
    let mut packed = Cursor::new(Vec::new());
    image.write_to(&mut packed, format).unwrap();
    packed.into_inner()
  }

  /// All that a JPEG needs before its picture. `kind` is 0xc0, or 0xc2 if it comes in several passes. The first pass has
  /// `first` of its three colours.
  fn head(kind: u8, (width, height): (u16, u16), first: u8) -> Vec<u8> {
    let mut head = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
    head.extend([1; 64]);
    head.extend([0xff, kind, 0, 17, 8]);
    head.extend([height.to_be_bytes(), width.to_be_bytes()].concat());
    head.extend([3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
    // Two tables with one code, which stands for nothing.
    for table in [0x00, 0x10] {
      head.extend([0xff, 0xc4, 0, 20, table, 1]);
      head.extend([0; 16]);
    }
    head.extend([0xff, 0xda, 0, 6 + 2 * first, first]);
    head.extend((1..=first).flat_map(|colour| [colour, 0]));
    head.extend(if kind == 0xc2 { [0, 0, 0] } else { [0, 63, 0] });
    head
  }

  /// Half of an image has a good head, and then something else or nothing.
  #[test]
  fn picture_that_breaks_off_is_whole_or_refused() {
    let said = "a JPEG image of 200 x 200 pixels; its data breaks off, so parts of it may be grey or blurred";
    let speckled = RgbImage::from_fn(200, 200, |x, y| Rgb([x * y, x ^ y, x + y].map(|n| n as u8)));
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
      let whole = packed(&speckled, format);
      let seen = see(&whole).unwrap();
      assert_eq!(*seen.image.bytes, *whole, "{format:?}");
      assert!(seen.said.ends_with("image of 200 x 200 pixels"), "{}", seen.said);
      let (begin, rest) = whole.split_at(whole.len() / 2);
      let size = ImageReader::with_format(Cursor::new(begin), format).into_dimensions();
      assert!(is_one(begin) && size.unwrap() == (200, 200), "{format:?}");
      let filled = [begin, &vec![0x5a; rest.len()]].concat();
      match (format, see(begin), see(&filled)) {
        (ImageFormat::Jpeg, Ok(cut), Ok(filled)) => {
          for seen in [cut, filled] {
            assert_eq!(seen.said, said);
            let bytes = seen.image.bytes;
            assert!(bytes.ends_with(&END_OF_JPEG) && image::load_from_memory(&bytes).is_ok());
          }
        }
        // It has sums that tell.
        (ImageFormat::Png, Err(cut), Err(filled)) => {
          assert!([cut, filled].iter().all(|why| why.starts_with("it is broken (")));
        }
        // What stands there now is an image too, if a strange one.
        (ImageFormat::WebP, Err(cut), _) => assert!(cut.starts_with("it is broken (")),
        _ => panic!("{format:?}"),
      }
    }
  }

  /// Some telephones put a small film behind a photo, and nearly all put a small picture into its head.
  #[test]
  fn picture_that_is_whole_is_not_said_to_break_off() {
    let photo = packed(&RgbImage::new(40, 40), ImageFormat::Jpeg);
    let seen = see(&[&photo[..], b"a film"].concat()).unwrap();
    assert_eq!(seen.said, "a JPEG image of 40 x 40 pixels");
    assert!(seen.image.bytes.ends_with(&END_OF_JPEG));

    let (begin, rest) = photo.split_at(2);
    let small = [&[0xff, 0xe1, 0, 6][..], &[0xff, 0xd8], &END_OF_JPEG].concat();
    let whole = [begin, &small, rest].concat();
    let breaks_off = |bytes: &[u8]| Head::of(ImageFormat::Jpeg, bytes).unwrap().breaks_off;
    assert!(!breaks_off(&whole));
    assert!(breaks_off(&whole[..whole.len() - 2]));
  }

  #[test]
  fn picture_says_what_it_takes_beside_itself() {
    let size = (4000, 4000);
    let beside = |bytes: &[u8]| Head::of(ImageFormat::Jpeg, bytes).unwrap().beside;
    let pixels = 4000 * 4000;
    assert_eq!(beside(&head(0xc0, size, 3)), 0);
    assert_eq!(beside(&head(0xc2, size, 3)), pixels * 6);
    assert_eq!(beside(&head(0xc0, size, 1)), pixels * 12);
    // Something between its parts, which the decoder does not mind.
    let mut odd = head(0xc0, size, 3);
    odd.splice(2..2, [0; 3]);
    assert_eq!(beside(&odd), pixels * 16);
    let photo = packed(&RgbImage::new(40, 40), ImageFormat::Jpeg);
    assert_eq!(beside(&photo), 0);

    for (kind, size, first) in [
      (0xc2, (5500, 5500), 3),
      (0xc0, (4300, 4300), 1),
      (0xc0, (9500, 9500), 3),
    ] {
      let problem = see(&head(kind, size, first)).err().unwrap();
      let (width, height) = size;
      assert_eq!(
        problem,
        format!("it has {width} x {height} pixels, and to unpack it takes more than 256 MB of memory")
      );
    }
  }

  /// Of one colour and one byte of data, whatever size it says. Behind its picture comes `after`.
  fn gif(screen: (u16, u16), picture: (u16, u16), after: &[u8]) -> Vec<u8> {
    let size = |(width, height): (u16, u16)| [width.to_le_bytes(), height.to_le_bytes()].concat();
    let start = [b"GIF89a", &size(screen)[..], b"\x80\0\0\0\0\0\xff\xff\xff"].concat();
    [&start, &b",\0\0\0\0"[..], &size(picture), b"\0\x02\x02D\x01\0", after].concat()
  }

  fn png_with(profile: usize, notes: usize) -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = PngEncoder::new(&mut png);
    encoder.set_icc_profile(vec![0; profile]).unwrap();
    encoder.set_exif_metadata(vec![0; notes]).unwrap();
    encoder.write_image(&[0; 3], 1, 1, ExtendedColorType::Rgb8).unwrap();
    png
  }

  /// Each text is one letter, and what the decoder makes of it is far more.
  fn png_with_texts(count: usize) -> Vec<u8> {
    let mut png = packed(&RgbImage::new(1, 1), ImageFormat::Png);
    // Behind the head.
    png.splice(33..33, b"\0\0\0\x02tEXta\0\x90\xc5\x84\x6a".repeat(count));
    png
  }

  fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let filled = &[0][..data.len() % 2];
    [name, &(data.len() as u32).to_le_bytes(), data, filled].concat()
  }

  /// With a canvas of 10 x 10 pixels.
  fn webp(is_animation: bool, chunks: &[Vec<u8>]) -> Vec<u8> {
    let about = [if is_animation { 2 } else { 0 }, 0, 0, 0, 9, 0, 0, 9, 0, 0];
    let colour_behind = if is_animation {
      chunk(b"ANIM", &[0; 6])
    } else {
      Vec::new()
    };
    let inside = [&b"WEBP"[..], &chunk(b"VP8X", &about), &colour_behind, &chunks.concat()].concat();
    chunk(b"RIFF", &inside)
  }

  /// The beginning of a lossy WebP picture, which is all that its decoder needs to take its memory.
  fn lossy((width, height): (u16, u16)) -> Vec<u8> {
    let size = [width.to_le_bytes(), height.to_le_bytes()].concat();
    [&[0x10, 0, 0, 0x9d, 0x01, 0x2a], &size[..], &[0; 100]].concat()
  }

  /// A WebP picture of one pixel with so many groups of tables, each of 5 with 2 KB.
  fn webp_with_tables(groups: u16) -> Vec<u8> {
    let mut bits = Vec::new();
    let mut write = |number: u32, count: u32| bits.extend((0..count).map(|bit| number >> bit & 1 == 1));
    // One pixel each way, no transparency, nothing done to it, no cache, but a picture that says which group is for what.
    write(0, 14 + 14);
    write(0, 1 + 3 + 1 + 1);
    write(1, 1);
    write(0, 3 + 1);
    // Its pixel is a number in green and red, which here is that of the last group.
    let [red, green] = (groups - 1).to_be_bytes();
    for colour in [green, red, 0, 0, 0] {
      write(0b101, 3);
      write(colour.into(), 8);
    }
    for _ in 0..5 * usize::from(groups) {
      // The codes for the lengths from 1 to 10: six of 3 bits, and four of 4.
      write(0, 1);
      write(14 - 4, 4);
      for length in [0, 0, 0, 3, 3, 3, 3, 3, 0, 3, 4, 4, 4, 4] {
        write(length, 3);
      }
      // Eleven lengths follow: one of each, and the last twice.
      write(1, 1);
      write(1, 3);
      write(11 - 2, 4);
      for length in (1..=10).chain([10_u32]) {
        let (code, count) = if length <= 6 { (length - 1, 3) } else { (length + 5, 4) };
        write(code.reverse_bits() >> (32 - count), count);
      }
    }
    let byte = |bits: &[bool]| bits.iter().rev().fold(0, |byte, bit| byte << 1 | u8::from(*bit));
    let packed = bits.chunks(8).map(byte);
    let data: Vec<_> = [0x2f].into_iter().chain(packed).chain([0; 8]).collect();
    chunk(b"RIFF", &[&b"WEBP"[..], &chunk(b"VP8L", &data)].concat())
  }

  fn noise(width: u32, height: u32) -> RgbImage {
    let mut seed = 1_u32;
    RgbImage::from_fn(width, height, |_, _| {
      seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
      let [_, a, b, c] = seed.to_le_bytes();
      Rgb([a, b, c])
    })
  }

  #[test]
  fn picture_takes_no_more_memory_than_it_has_booked() {
    let mut animation = Vec::new();
    let mut encoder = GifEncoder::new_with_speed(&mut animation, 30);
    for _ in 0..2 {
      let picture = DynamicImage::from(noise(800, 800)).into_rgba8();
      encoder.encode_frame(Frame::new(picture)).unwrap();
    }
    drop(encoder);
    let cut = "a JPEG image of 1400 x 1400 pixels; its data breaks off, so parts of it may be grey or blurred";
    for (bytes, said) in [
      (
        packed(&noise(1100, 1000), ImageFormat::Png),
        "a PNG image of 1100 x 1000 pixels",
      ),
      (
        packed(&noise(1100, 1000), ImageFormat::Jpeg),
        "a JPEG image of 1100 x 1000 pixels",
      ),
      (
        packed(&noise(1100, 1000), ImageFormat::WebP),
        "a WebP image of 1100 x 1000 pixels",
      ),
      (head(0xc2, (1400, 1400), 3), cut),
      (head(0xc0, (1400, 1400), 1), cut),
      // Its profile is left out while it is unpacked, for nobody looks at it.
      (png_with(20 << 20, 0), "a PNG image of 1 x 1 pixels"),
      // These notes are read, and may not make it fail.
      (png_with(0, 5 << 20), "a PNG image of 1 x 1 pixels"),
      (png_with_texts(200_000), "a PNG image of 1 x 1 pixels"),
      (
        animation,
        "a GIF image of 800 x 800 pixels, of which this is only the first picture",
      ),
      (gif((10, 10), (2000, 2000), b";"), "it is broken ("),
      (webp_with_tables(3000), "a WebP image of 1 x 1 pixels"),
    ] {
      let booked = share(&Head::of(format(&bytes).unwrap(), &bytes).unwrap());
      let (seen, most) = most_during(|| see(&bytes));
      let seen = seen.map_or_else(|problem| problem, |seen| seen.said);
      assert!(seen.starts_with(said), "{seen}");
      assert!(most <= booked, "{said}: {most} bytes, and booked were {booked}");
    }
  }

  /// What a file says of its size at first is not all that a decoder believes.
  #[test]
  fn picture_that_would_take_more_than_it_says_is_refused_by_its_head() {
    let too_large = "it has 10 x 10 pixels, and to unpack it takes more than 256 MB of memory";
    let larger = "it is broken (its picture is larger than it says)";
    let too_long = "it is broken (its notes are longer than the file)";
    let picture = lossy((16_383, 16_383));
    let small = chunk(b"VP8 ", &lossy((10, 10)));
    // Where it is, its size, how long it stays, and what is done to it.
    let place = [0, 0, 0, 0, 0, 0, 9, 0, 0, 9, 0, 0, 0, 0, 0, 0];
    let frame = |inside: &[Vec<u8>]| chunk(b"ANMF", &[&place[..], &inside.concat()].concat());
    let transparency = chunk(b"ALPH", &[0; 101]);
    let notes_of_100_mb = [&b"EXIF"[..], &(100_u32 << 20).to_le_bytes()].concat();
    let mut endless = packed(&RgbImage::new(1, 1), ImageFormat::Png);
    endless[16..24].fill(0xff);
    for (bytes, said) in [
      (gif((10, 10), (8000, 8000), b";"), too_large),
      (gif((0, 0), (1, 1), b";"), "it is broken (it has no pixels)"),
      (webp(false, &[chunk(b"VP8 ", &picture)]), larger),
      (webp(true, &[frame(&[chunk(b"VP8 ", &picture)])]), larger),
      // The decoder does not look at the name.
      (webp(true, &[frame(&[transparency, chunk(b"what", &picture)])]), larger),
      (webp(false, &[small.clone(), notes_of_100_mb.clone()]), too_long),
      (webp(true, &[frame(&[small, notes_of_100_mb])]), too_long),
      (
        endless,
        "it has 4294967295 x 4294967295 pixels, and no side may have more than 65535",
      ),
    ] {
      let (seen, most) = most_during(|| see(&bytes));
      assert_eq!(seen.err().unwrap(), said);
      assert!(most < 100_000, "{said}: {most} bytes");
    }
  }

  #[test]
  fn picture_takes_no_memory_while_it_waits() {
    let runtime = runtime::Builder::new_current_thread().build().unwrap();
    let _inside = runtime.enter();
    // It comes no further than to where it would wait.
    let stop = CancellationToken::new();
    stop.cancel();
    for bytes in [
      png_with(900_000, 0),
      packed(&noise(500, 500), ImageFormat::Png),
      packed(&noise(500, 500), ImageFormat::WebP),
      gif((500, 500), (500, 500), b";"),
      webp(
        false,
        &[chunk(b"VP8 ", &lossy((10, 10))), b"VP8 \0\0\0\0".repeat(200_000)],
      ),
    ] {
      let (seen, most) = most_during(|| super::see(&bytes, &stop));
      assert_eq!(seen.err().unwrap(), GIVEN_UP);
      assert!(most < 100_000, "{most} bytes");
    }
  }

  #[test]
  fn picture_with_notes_is_shown_as_it_is() {
    let whole = gif((1, 1), (1, 1), b"!\xfe\x03abc\0;");
    let seen = see(&whole).unwrap();
    assert_eq!(seen.said, "a GIF image of 1 x 1 pixels");
    assert_eq!(*seen.image.bytes, *whole);

    let mut turned = Vec::new();
    let mut encoder = WebPEncoder::new_lossless(&mut turned);
    // Nothing but "the camera was turned by 90 degrees".
    let notes = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    encoder.set_exif_metadata(notes.to_vec()).unwrap();
    let picture = RgbImage::new(40, 20);
    encoder.write_image(&picture, 40, 20, ExtendedColorType::Rgb8).unwrap();
    let said = see(&turned).unwrap().said;
    assert_eq!(said, "a WebP image of 20 x 40 pixels, turned upright as the file notes");
  }

  /// Until then its memory is taken, and nobody else may count on it.
  #[tokio::test]
  async fn picture_keeps_its_share_until_it_is_unpacked() {
    let picture: Arc<[u8]> = packed(&noise(1000, 1000), ImageFormat::Jpeg).into();
    // It has to ask for room before we do so again. Nothing tells whether it has, so more time may be needed.
    for tries in 1..=5 {
      let all = all_room().await;
      let stop = CancellationToken::new();
      let (bytes, stops) = (picture.clone(), stop.clone());
      let mut sees = spawn_blocking(move || super::see(&bytes, &stops));
      assert!(timeout(Duration::from_millis(100 * tries), &mut sees).await.is_err());
      drop(all);
      let _all = timeout(Duration::from_secs(20), all_room()).await.unwrap();
      // If it still unpacks, it ends with this.
      stop.cancel();
      if sees.await.unwrap().is_ok() {
        return;
      }
    }
    panic!("the whole room was free while it was unpacked");
  }

  #[tokio::test]
  async fn picture_waits_until_there_is_room_or_it_is_given_up() {
    let photo = packed(&RgbImage::new(40, 40), ImageFormat::Jpeg);
    let sees = |stop: &CancellationToken| {
      let (photo, stop) = (photo.clone(), stop.clone());
      spawn_blocking(move || super::see(&photo, &stop).map(|seen| seen.said))
    };
    let all = all_room().await;
    let (goes_on, given_up) = (CancellationToken::new(), CancellationToken::new());
    let (mut waits, mut gives_up) = (sees(&goes_on), sees(&given_up));
    let waited = Duration::from_millis(200);
    assert!(timeout(waited, &mut waits).await.is_err());
    assert!(timeout(waited, &mut gives_up).await.is_err());

    given_up.cancel();
    let soon = Duration::from_secs(20);
    let gave_up = timeout(soon, gives_up).await.unwrap().unwrap();
    assert_eq!(gave_up.unwrap_err(), GIVEN_UP);
    drop(all);
    let seen = timeout(soon, waits).await.unwrap().unwrap();
    assert_eq!(seen.unwrap(), "a JPEG image of 40 x 40 pixels");
  }

  #[test]
  fn picture_is_not_unpacked_for_an_answer_that_takes_no_more() {
    let mut album = Album::default();
    for _ in 0..MOST_IMAGES {
      assert!(album.leaves_out("An image").is_none());
      album.take("An image", Err("it is broken".into()));
    }
    assert!(album.images.is_empty() && album.leaves_out("An image").is_some());

    let large = || {
      let image = Image {
        media_type: "image/png".into(),
        bytes: vec![0; 3 << 20].into(),
      };
      let said = "a PNG image".into();
      Ok(Seen { image, said })
    };
    let mut album = Album::after(2, 0);
    assert_eq!(album.take("An image", large()), "[Image 3: a PNG image]");
    assert_eq!(album.take("An image", large()), "[Image 4: a PNG image]");
    assert!(album.leaves_out("An image").is_none());
    let left_out = "[An image left out: of one answer 20 images are looked at, and 8 MB of them can be shown]";
    assert_eq!(album.take("An image", large()), left_out);
    assert_eq!(album.leaves_out("An image").unwrap(), left_out);
    assert_eq!(album.images.len(), 2);
  }

  /// The sizes are those in Anthropic's documentation, where it gives them.
  #[test]
  fn picture_is_made_as_large_as_models_look_at() {
    for size in [(1, 1), (1000, 1000), (1920, 1080), (2000, 1500), (2576, 1449)] {
      assert_eq!(fit(size.0, size.1), size);
    }
    assert_eq!(fit(3840, 2160), (2576, 1449));
    // No side is over the limit, but all of it is.
    assert_eq!(fit(2400, 2400), (1936, 1936));
    assert_eq!(fit(1, 9000), (1, 2576));
  }

  /// Each of them takes 256 MB or less in grey, so that it gets as far as this.
  #[test]
  fn picture_is_made_smaller_within_the_memory_it_may_take() {
    for from in [
      (16_384, 16_384),
      (MOST_ON_A_SIDE, 4096),
      (4096, MOST_ON_A_SIDE),
      (MOST_ON_A_SIDE, 1),
      (9000, 9000),
      (4000, 3000),
    ] {
      let to = fit(from.0, from.1);
      let start = rough(from, to);
      let between = between(start, to);
      assert!(between <= LARGEST_UNPACKED, "{from:?} takes {between} bytes");
      assert!(start.0 <= from.0 && start.1 <= from.1, "{from:?} grows to {start:?}");
      assert!(start.0 >= to.0 && start.1 >= to.1, "{from:?} loses more than it should");
    }
  }
}
