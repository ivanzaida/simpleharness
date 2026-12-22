//! Images as models take them.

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
/// over 4,784 squares of 28 pixels. OpenAI stops at 2,048 pixels and 2,500 squares of 32, or looks at the original where a
/// model can; that would cost several times as much, in every request that follows.
/// As of 2026-12-22: platform.claude.com, "Vision", and developers.openai.com, "Images and vision".
const LONGEST_SIDE: f64 = 2576.0;
const MOST_PIXELS: f64 = (4784 * 28 * 28) as f64;
/// 5 MB as Base64, which is what Claude takes on Amazon Bedrock. Elsewhere it is 10 MB.
const LARGEST_IMAGE: usize = 5 * 1024 * 1024 / 4 * 3;
/// Unpacked. It is enough for 89 million pixels, and a few kilobytes can claim to hold billions.
const LARGEST_UNPACKED: u64 = 256 * 1024 * 1024;
/// JPEG and GIF can hold no longer side. A PNG can: a line of 200 million pixels fits into 25 KB.
const MOST_ON_A_SIDE: u32 = 65_535;

pub struct Seen {
  pub image: Image,
  /// Such as "a PNG image of 640 x 480 pixels", and what was done to it.
  pub said: String,
}

/// The format, by the first bytes, if it is one that all models take.
pub fn format(beginning: &[u8]) -> Option<ImageFormat> {
  use ImageFormat::{Gif, Jpeg, Png, WebP};
  let format = image::guess_format(beginning).ok()?;
  matches!(format, Png | Jpeg | Gif | WebP).then_some(format)
}

/// Checks the whole image and makes it fit for a model. A broken one in a chat would make every later request fail.
///
/// The error continues "cannot be shown: ".
pub fn see(bytes: &[u8], format: ImageFormat) -> Result<Seen, String> {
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
  let is_fine = !is_smaller && !has_more && orientation == Orientation::NoTransforms;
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
  use super::{LARGEST_UNPACKED, MOST_ON_A_SIDE, fit, rough};

  /// The sizes are those in Anthropic's documentation, where it gives them.
  #[test]
  fn read_makes_an_image_as_large_as_models_look_at() {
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
  fn read_makes_an_image_smaller_within_the_memory_it_may_take() {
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
