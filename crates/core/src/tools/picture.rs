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
/// Unpacked. It is enough for 89 million pixels, and a few kilobytes can claim to hold billions. While it is unpacked, a
/// JPEG that comes in several passes takes about three times as much (zune-jpeg 0.5.17).
const LARGEST_UNPACKED: u64 = 256 * 1024 * 1024;
/// JPEG and GIF can hold no longer side. A PNG can: a line of 200 million pixels fits into 25 KB.
const MOST_ON_A_SIDE: u32 = 65_535;
/// In one answer. From the 21st on, Claude takes smaller images only.
pub const MOST_IMAGES: usize = 20;
/// Together. Every further request of the chat carries them again.
const MOST_IMAGE_BYTES: usize = 8 * 1024 * 1024;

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

/// Adds an image to those of an answer if it can be shown, and gives the words that stand for it in the text. `before` is
/// how many the answer has beside these, and `what` is such as "An image".
pub fn add(images: &mut Vec<Image>, before: usize, what: &str, bytes: &[u8]) -> String {
  let left_out = || {
    let megabytes = MOST_IMAGE_BYTES >> 20;
    format!("[{what} left out: one answer holds {MOST_IMAGES} images, or {megabytes} MB of them]")
  };
  if images.len() == MOST_IMAGES {
    return left_out();
  }
  match see(bytes) {
    Ok(seen) if !fit_together(images.iter().chain([&seen.image])) => left_out(),
    Ok(seen) => {
      images.push(seen.image);
      format!("[Image {}: {}]", before + images.len(), seen.said)
    }
    Err(problem) => format!("[{what} cannot be shown: {problem}]"),
  }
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
/// This may take seconds, so it belongs on a thread that may block. The error continues "cannot be shown: ".
pub fn see(bytes: &[u8]) -> Result<Seen, String> {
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
  if decoder.total_bytes() > LARGEST_UNPACKED {
    return Err(format!(
      "it has {width} x {height} pixels, which is more than the {} MB that an image may take in memory",
      LARGEST_UNPACKED >> 20
    ));
  }
  let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
  let mut image = DynamicImage::from_decoder(decoder).map_err(broken)?;
  let has_more = has_more_pictures(Cursor::new(bytes), format).map_err(broken)?;

  // A camera only notes how it was held, and a model may not know of that.
  image.apply_orientation(orientation);
  let (width, height) = (image.width(), image.height());
  let name = name(format);
  let mut said = format!("a {name} image of {width} x {height} pixels");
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
  // The decoder takes a JPEG that breaks off and leaves the rest of it grey. Who gets it next may not.
  let breaks_off = format == ImageFormat::Jpeg && !bytes.ends_with(&[0xff, 0xd9]);
  let is_fine = !is_smaller && !has_more && !breaks_off && orientation == Orientation::NoTransforms;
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

/// The size from which the last step to `to` begins.
///
/// That step keeps letters readable, but on its way makes a picture of the old width and the new height, with 16 bytes for
/// each pixel. Where that would be too much, a simple average comes first.
fn rough(from: (u32, u32), to: (u32, u32)) -> (u32, u32) {
  match u64::from(from.0) * u64::from(to.1) * 16 > LARGEST_UNPACKED {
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

  use image::{ImageFormat, ImageReader, Rgb, RgbImage};

  use super::{LARGEST_UNPACKED, MOST_ON_A_SIDE, fit, is_one, rough, see};

  /// Half of an image has a good head, and then something else or nothing.
  #[test]
  fn picture_that_breaks_off_is_whole_or_refused() {
    let speckled = RgbImage::from_fn(200, 200, |x, y| Rgb([x * y, x ^ y, x + y].map(|n| n as u8)));
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
      let mut whole = Cursor::new(Vec::new());
      speckled.write_to(&mut whole, format).unwrap();
      let whole = whole.into_inner();
      assert_eq!(*see(&whole).unwrap().image.bytes, *whole, "{format:?}");
      let (begin, rest) = whole.split_at(whole.len() / 2);
      let size = ImageReader::with_format(Cursor::new(begin), format).into_dimensions();
      assert!(is_one(begin) && size.unwrap() == (200, 200), "{format:?}");
      let filled = [begin, &vec![0x5a; rest.len()]].concat();
      match (format, see(begin), see(&filled)) {
        (ImageFormat::Jpeg, Ok(cut), Ok(filled)) => {
          for bytes in [cut.image.bytes, filled.image.bytes] {
            assert!(bytes.ends_with(&[0xff, 0xd9]) && image::load_from_memory(&bytes).is_ok());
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
      let between = u64::from(start.0) * u64::from(to.1) * 16;
      assert!(between <= LARGEST_UNPACKED, "{from:?} takes {between} bytes");
      assert!(start.0 <= from.0 && start.1 <= from.1, "{from:?} grows to {start:?}");
      assert!(start.0 >= to.0 && start.1 >= to.1, "{from:?} loses more than it should");
    }
  }
}
