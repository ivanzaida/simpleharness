//! Images as models take them, wherever they come from: a file, the web or a server of the person's.

use std::io::{BufRead, Cursor, Seek};

use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::{self, FilterType};
use image::metadata::Orientation;
use image::{
  AnimationDecoder, DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, ImageResult, Limits, RgbaImage,
};
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio_util::sync::CancellationToken;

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
  tried: usize,
  /// There was one that had no room. The next are not even unpacked, for each may take seconds.
  is_full: bool,
}

impl Album {
  pub fn after(before: usize) -> Self {
    Self {
      before,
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
  pub fn leaves_out(&self, what: &str) -> Option<String> {
    (self.is_full || self.tried == MOST_IMAGES).then(|| left_out(what))
  }

  /// Takes what has come of an image, and gives the words that stand for it in the text.
  pub fn take(&mut self, what: &str, seen: Result<Seen, String>) -> String {
    self.tried += 1;
    match seen {
      Ok(seen) if !fit_together(self.images.iter().chain([&seen.image])) => {
        self.is_full = true;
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
/// after `stop` is cancelled, but not while it unpacks, for no decoder can be told to stop. The error continues "cannot be
/// shown: ".
pub fn see(bytes: &[u8], stop: &CancellationToken) -> Result<Seen, String> {
  let format = format(bytes).ok_or("it is broken, or neither PNG, JPEG, GIF nor WebP")?;
  let broken = |error: ImageError| format!("it is broken ({error})");
  let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
  reader.limits(limits());
  let mut decoder = reader.into_decoder().map_err(broken)?;
  let (width, height) = decoder.dimensions();
  if width.max(height) > MOST_ON_A_SIDE {
    return Err(format!(
      "it has {width} x {height} pixels, and no side may have more than {MOST_ON_A_SIDE}"
    ));
  }
  let picture = decoder.total_bytes();
  let unpacking = picture + beside(format, bytes, (width, height));
  if unpacking > LARGEST_UNPACKED {
    return Err(format!(
      "it has {width} x {height} pixels, which is more than can be unpacked in {} MB of memory",
      LARGEST_UNPACKED >> 20
    ));
  }
  // To turn it takes a second one of the same size.
  let afterwards = picture + picture.max(between((width, height), fit(width, height)));
  let _room = room(unpacking.max(afterwards), stop).ok_or(GIVEN_UP)?;
  let goes_on = || (!stop.is_cancelled()).then_some(()).ok_or(GIVEN_UP);
  // Of a GIF this unpacks two pictures, so it is done before there is another in memory.
  let has_more = has_more_pictures(Cursor::new(bytes), format).map_err(broken)?;
  goes_on()?;
  let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
  let mut image = DynamicImage::from_decoder(decoder).map_err(broken)?;
  goes_on()?;

  // A camera only notes how it was held, and a model may not know of that.
  image.apply_orientation(orientation);
  let (width, height) = (image.width(), image.height());
  let name = name(format);
  let mut said = format!("a {name} image of {width} x {height} pixels");
  if orientation != Orientation::NoTransforms {
    // Whoever works on the file finds other places in it than the model sees.
    said += ", turned upright as the file notes";
  }
  if has_more {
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
  if format == ImageFormat::Jpeg && breaks_off(bytes) {
    said += "; its data breaks off, so parts of it may be grey or blurred";
  }
  // The decoder takes a JPEG that breaks off, or has something behind its end. Who gets it next may not.
  let has_end = format != ImageFormat::Jpeg || bytes.ends_with(&END_OF_JPEG);
  let is_fine = !is_smaller && !has_more && has_end && orientation == Orientation::NoTransforms;
  let (format, bytes) = match is_fine && bytes.len() <= LARGEST_IMAGE {
    true => (format, bytes.to_vec()),
    false => pack(image, format).map_err(|error| format!("it cannot be packed again ({error})"))?,
  };
  Ok(Seen {
    image: Image {
      media_type: format.to_mime_type().into(),
      bytes: bytes.into(),
    },
    said,
  })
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

/// The most bytes that the decoder needs beside the picture itself. As of image 0.25.10, which does not count them.
fn beside(format: ImageFormat, bytes: &[u8], (width, height): (u32, u32)) -> u64 {
  let pixels = u64::from(width) * u64::from(height);
  match format {
    ImageFormat::Jpeg => {
      // It works in blocks, of up to 32 pixels on a side.
      let [width, height] = [width, height].map(|side| u64::from(side).next_multiple_of(32));
      width * height * beside_jpeg(bytes)
    }
    // An animation is put together on a canvas of its own; what is transparent is unpacked for itself.
    ImageFormat::WebP => pixels * 8,
    _ => 0,
  }
}

/// For each pixel. A JPEG that comes in several passes is put together from numbers of 2 bytes, or of 4 if it brings one
/// colour after the other (zune-jpeg 0.5.17).
fn beside_jpeg(bytes: &[u8]) -> u64 {
  match Head::of(bytes) {
    Some(head) if head.is_progressive => 2 * head.colours,
    Some(head) if head.first_pass == head.colours => 0,
    Some(head) => 4 * head.colours,
    // The decoder is more patient with it than we are. This is the most that it can need.
    None => 4 * 4,
  }
}

const END_OF_JPEG: [u8; 2] = [0xff, 0xd9];

/// What a JPEG says before its picture begins.
struct Head<'a> {
  is_progressive: bool,
  colours: u64,
  /// How many colours are in the first pass.
  first_pass: u64,
  picture: &'a [u8],
}

impl<'a> Head<'a> {
  /// `None` if it is not written as the standard says (ITU T.81, annex B).
  fn of(bytes: &'a [u8]) -> Option<Self> {
    let mut rest = bytes.strip_prefix(&[0xff, 0xd8])?;
    let mut frame = None;
    loop {
      let (marker, after) = match *rest {
        [0xff, 0xff, ..] => {
          rest = &rest[1..];
          continue;
        }
        // These have no length.
        [0xff, 0x00 | 0x01 | 0xd0..=0xd9, ..] => return None,
        [0xff, marker, ..] => (marker, &rest[2..]),
        _ => return None,
      };
      let length = u16::from_be_bytes(*after.first_chunk()?);
      let (segment, after) = after.split_at_checked(length.into())?;
      match marker {
        0xc4 | 0xc8 | 0xcc => {}
        0xc0..=0xcf => frame = Some((matches!(marker, 0xc2 | 0xca), u64::from(*segment.get(7)?))),
        0xda => {
          let (is_progressive, colours) = frame?;
          return Some(Self {
            is_progressive,
            colours,
            first_pass: u64::from(*segment.get(2)?),
            picture: after,
          });
        }
        _ => {}
      }
      rest = after;
    }
  }
}

/// Whether a JPEG has no end. Something else may follow after it, as in the photos of some telephones, and the small picture
/// in its head has an end of its own.
fn breaks_off(bytes: &[u8]) -> bool {
  let picture = Head::of(bytes).map_or(bytes, |head| head.picture);
  !picture.windows(2).rev().any(|pair| pair == END_OF_JPEG)
}

fn name(format: ImageFormat) -> &'static str {
  match format {
    ImageFormat::Jpeg => "JPEG",
    ImageFormat::Gif => "GIF",
    ImageFormat::WebP => "WebP",
    _ => "PNG",
  }
}

/// For what a decoder needs beside the pixels, and for the pictures of an animation.
fn limits() -> Limits {
  let mut limits = Limits::default();
  limits.max_alloc = Some(LARGEST_UNPACKED);
  limits
}

/// Whether it is an animation.
fn has_more_pictures(bytes: impl BufRead + Seek, format: ImageFormat) -> ImageResult<bool> {
  Ok(match format {
    ImageFormat::Png => PngDecoder::with_limits(bytes, limits())?.is_apng()?,
    ImageFormat::WebP => WebPDecoder::new(bytes)?.has_animation(),
    ImageFormat::Gif => {
      let mut decoder = GifDecoder::new(bytes)?;
      decoder.set_limits(limits())?;
      // Only the second picture itself tells. If it is broken, it is better left out as well.
      decoder.into_frames().nth(1).is_some()
    }
    _ => false,
  })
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
  use std::time::Duration;

  use image::{ImageFormat, ImageReader, Rgb, RgbImage};
  use tokio::runtime;
  use tokio::task::spawn_blocking;
  use tokio::time::timeout;
  use tokio_util::sync::CancellationToken;

  use super::{
    Album, END_OF_JPEG, GIVEN_UP, LARGEST_UNPACKED, MOST_IMAGES, MOST_ON_A_SIDE, ROOM, Seen, beside, between,
    breaks_off, fit, is_one, rough,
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
    assert!(!breaks_off(&whole));
    assert!(breaks_off(&whole[..whole.len() - 2]));
  }

  #[test]
  fn picture_may_not_take_more_memory_than_it_seems_to() {
    let size = (4000, 4000);
    let beside = |bytes: &[u8]| beside(ImageFormat::Jpeg, bytes, (4000, 4000));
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
        format!("it has {width} x {height} pixels, which is more than can be unpacked in 256 MB of memory")
      );
    }
  }

  #[tokio::test]
  async fn picture_waits_until_there_is_room_or_it_is_given_up() {
    let photo = packed(&RgbImage::new(40, 40), ImageFormat::Jpeg);
    let sees = |stop: &CancellationToken| {
      let (photo, stop) = (photo.clone(), stop.clone());
      spawn_blocking(move || super::see(&photo, &stop).map(|seen| seen.said))
    };
    let all = ROOM.acquire_many((LARGEST_UNPACKED >> 20) as u32).await.unwrap();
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
    let mut album = Album::after(2);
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
