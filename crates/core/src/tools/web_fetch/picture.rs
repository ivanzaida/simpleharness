//! Pictures as every model takes them.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};

use crate::tools::Image;

/// The longest side. Larger ones cost time and are made smaller by the models themselves: at 1,568 or 2,576 pixels by
/// Claude, at 2,048 by GPT with "high" detail. A request with many pictures is refused by Claude above 3,000. As of
/// 2026-12-22, from platform.claude.com/docs/en/build-with-claude/vision and developers.openai.com/api/docs/guides/images-vision.
const LONGEST_SIDE: u32 = 2048;
/// In a request it grows by a third, and the strictest limit there, that of Claude on Amazon Bedrock, is 5 MB.
const MOST_BYTES: usize = 3_700_000;
/// Unpacked. A small file can hold a picture of any size.
const MOST_UNPACKED: u64 = 400 * 1024 * 1024;

pub struct Picture {
  pub image: Image,
  /// As it came.
  pub size: (u32, u32),
  /// As the model gets it.
  pub shown: (u32, u32),
}

/// Whether these are the first bytes of a picture that can be shown.
pub fn is_one(bytes: &[u8]) -> bool {
  image::guess_format(bytes).is_ok_and(|format| media_type(format).is_some())
}

fn media_type(format: ImageFormat) -> Option<&'static str> {
  let known = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP];
  known.contains(&format).then(|| format.to_mime_type())
}

/// Makes a picture smaller if it is larger than models look at. The error says what is wrong with it.
///
/// Also one that stays as it is gets unpacked: a model's service refuses a chat with a broken one in it, now and with
/// every message that follows.
pub fn picture(bytes: Vec<u8>) -> Result<Picture, String> {
  const BROKEN: &str = "the picture is broken";
  let format = image::guess_format(&bytes).map_err(|_| BROKEN)?;
  let media_type = media_type(format).ok_or("models cannot look at pictures of this kind")?;
  let open = || ImageReader::with_format(Cursor::new(&bytes), format);
  let size = open().into_dimensions().map_err(|_| BROKEN)?;
  if u64::from(size.0) * u64::from(size.1) * 4 > MOST_UNPACKED {
    return Err(format!(
      "the picture has {} x {} pixels, which is too large to look at",
      size.0, size.1
    ));
  }
  let mut reader = open();
  let mut limits = Limits::default();
  limits.max_alloc = Some(MOST_UNPACKED);
  reader.limits(limits);
  let mut whole = reader.decode().map_err(|_| BROKEN)?;
  let large = size.0.max(size.1) > LONGEST_SIDE;
  if large {
    whole = whole.resize(LONGEST_SIDE, LONGEST_SIDE, FilterType::Triangle);
  }
  let packed_anew = match format {
    // Not every model takes one that moves, and none sees more than its first picture.
    ImageFormat::Gif => true,
    // One that was cut is no fault here: what is missing becomes grey.
    ImageFormat::Jpeg => !bytes.ends_with(&[0xff, 0xd9]),
    _ => false,
  };
  let (media_type, bytes) = if packed_anew || large || bytes.len() > MOST_BYTES {
    packed(&whole, format).map_err(|_| BROKEN)?
  } else {
    (media_type, bytes)
  };
  let image = Image {
    media_type: media_type.into(),
    bytes: bytes.into(),
  };
  Ok(Picture {
    image,
    size,
    shown: (whole.width(), whole.height()),
  })
}

/// A photograph as JPEG. All else as PNG, which keeps letters sharp, unless that is too large.
fn packed(image: &DynamicImage, from: ImageFormat) -> image::ImageResult<(&'static str, Vec<u8>)> {
  if from != ImageFormat::Jpeg {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, ImageFormat::Png)?;
    if bytes.get_ref().len() <= MOST_BYTES {
      return Ok(("image/png", bytes.into_inner()));
    }
  }
  let mut bytes = Vec::new();
  // JPEG knows nothing transparent.
  image
    .to_rgb8()
    .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, 85))?;
  Ok(("image/jpeg", bytes))
}

#[cfg(test)]
mod tests {
  use image::RgbImage;

  use super::*;

  fn packed_as(format: ImageFormat, width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, image::Rgb([200, 30, 30])));
    image.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
  }

  #[test]
  fn web_picture_stays_as_it_is_if_models_take_it() {
    for (format, media_type) in [
      (ImageFormat::Png, "image/png"),
      (ImageFormat::Jpeg, "image/jpeg"),
      (ImageFormat::WebP, "image/webp"),
    ] {
      let bytes = packed_as(format, 40, 30);
      assert!(is_one(&bytes));
      let picture = picture(bytes.clone()).unwrap();
      assert_eq!(
        (picture.image.media_type.as_str(), &*picture.image.bytes),
        (media_type, &*bytes)
      );
      assert_eq!((picture.size, picture.shown), ((40, 30), (40, 30)));
    }
  }

  #[test]
  fn web_picture_is_made_smaller() {
    for (format, media_type) in [(ImageFormat::Png, "image/png"), (ImageFormat::Jpeg, "image/jpeg")] {
      let picture = picture(packed_as(format, 3000, 100)).unwrap();
      assert_eq!((picture.size, picture.shown), ((3000, 100), (2048, 68)));
      assert_eq!(picture.image.media_type, media_type);
      let again = image::load_from_memory(&picture.image.bytes).unwrap();
      assert_eq!((again.width(), again.height()), (2048, 68));
    }
    let gif = picture(packed_as(ImageFormat::Gif, 40, 30)).unwrap();
    assert_eq!(gif.image.media_type, "image/png");
  }

  #[test]
  fn web_picture_refuses_what_it_cannot_show() {
    assert!(!is_one(b"%PDF-1.7"));
    let mut cut = packed_as(ImageFormat::Gif, 40, 30);
    cut.truncate(20);
    assert!(picture(cut).err().unwrap().contains("broken"));
    // Good heads, and then something else or nothing. A PNG has sums that tell; a JPEG is shown as far as it goes.
    let speckled = RgbImage::from_fn(200, 200, |x, y| image::Rgb([x * y, x ^ y, x + y].map(|n| n as u8)));
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
      let mut whole = Cursor::new(Vec::new());
      speckled.write_to(&mut whole, format).unwrap();
      let whole = whole.into_inner();
      let (begin, rest) = whole.split_at(whole.len() / 2);
      let size = ImageReader::with_format(Cursor::new(begin), format).into_dimensions();
      assert_eq!(size.unwrap(), (200, 200), "{format:?}");
      let filled = [begin, &vec![0x5a; rest.len()]].concat();
      match (format, picture(begin.to_vec()), picture(filled)) {
        (ImageFormat::Jpeg, Ok(cut), Ok(filled)) => {
          for made in [cut, filled] {
            let bytes = made.image.bytes;
            assert!(bytes.ends_with(&[0xff, 0xd9]) && image::load_from_memory(&bytes).is_ok());
          }
        }
        (ImageFormat::Png, Err(cut), Err(filled)) => assert!([cut, filled].iter().all(|why| why.contains("broken"))),
        // What stands there now is a picture too, if a strange one.
        (ImageFormat::WebP, Err(cut), _) => assert!(cut.contains("broken")),
        _ => panic!("{format:?}"),
      }
    }
    // A PNG of 45 bytes that says it has 100,000 x 100,000 pixels.
    let mut bomb = packed_as(ImageFormat::Png, 1, 1);
    bomb[16..24].copy_from_slice(&[0, 1, 0x86, 0xa0, 0, 1, 0x86, 0xa0]);
    let crc = !bomb[12..29].iter().fold(!0u32, |crc, byte| {
      (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
        if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 }
      })
    });
    bomb[29..33].copy_from_slice(&crc.to_be_bytes());
    assert!(picture(bomb).err().unwrap().contains("100000 x 100000 pixels"));
  }
}
