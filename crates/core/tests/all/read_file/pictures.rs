//! Images: what the model gets to see.

use std::fs;
use std::io::Cursor;

use image::codecs::gif::GifEncoder;
use image::{DynamicImage, Frame, GenericImageView, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::json;
use simpleharness_core::tools::Image;

use crate::support::project::{Project, refused, succeeds};

const RED: Rgb<u8> = Rgb([255, 0, 0]);

pub fn packed(image: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
  let mut packed = Cursor::new(Vec::new());
  image.into().write_to(&mut packed, format).unwrap();
  packed.into_inner()
}

/// Pixels that no format can make small.
pub fn noise(width: u32, height: u32) -> RgbImage {
  let mut seed = 1_u32;
  RgbImage::from_fn(width, height, |_, _| {
    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    let [_, a, b, c] = seed.to_le_bytes();
    Rgb([a, b, c])
  })
}

/// Writes the file and reads it, which has to work.
async fn seen(project: &Project, name: &str, bytes: &[u8]) -> (String, Image) {
  fs::write(project.path(name), bytes).unwrap();
  let mut answer = project.read(name).await;
  assert_eq!(answer.images.len(), 1, "{}", answer.text);
  let image = answer.images.remove(0);
  (succeeds(answer), image)
}

/// The image as a model unpacks it.
#[track_caller]
fn unpacked(image: &Image) -> DynamicImage {
  let format = ImageFormat::from_mime_type(&image.media_type).unwrap();
  image::load_from_memory_with_format(&image.bytes, format).unwrap()
}

#[tokio::test]
async fn read_shows_an_image_as_it_is_whatever_its_name() {
  let project = Project::new();
  let red = RgbImage::from_pixel(30, 20, RED);
  let formats = [
    (ImageFormat::Png, "PNG"),
    (ImageFormat::Jpeg, "JPEG"),
    (ImageFormat::Gif, "GIF"),
    (ImageFormat::WebP, "WebP"),
  ];
  for (format, name) in formats {
    let bytes = packed(red.clone(), format);
    let (said, image) = seen(&project, "notes.txt", &bytes).await;
    assert_eq!(
      said,
      format!("`notes.txt` is a {name} image of 30 x 20 pixels. It follows this text.")
    );
    assert_eq!(image.media_type, format.to_mime_type());
    assert_eq!(*image.bytes, *bytes, "{name}");
  }

  // Some models always send these.
  let answer = project
    .call("read_file", json!({"path": "notes.txt", "offset": 1, "limit": 2000}))
    .await;
  assert_eq!(answer.images.len(), 1);
  // It was seen, but not read.
  refused(project.edit("notes.txt", "a", "b").await, "binary file");
  assert!(project.changes().is_empty());
}

#[tokio::test]
async fn read_makes_a_large_image_smaller() {
  let project = Project::new();
  // Wide, so only the longer side is over the limit.
  let wide = packed(RgbImage::from_pixel(5152, 100, RED), ImageFormat::Png);
  let (said, image) = seen(&project, "wide.png", &wide).await;
  assert!(
    said.contains("a PNG image of 5152 x 100 pixels, made smaller to 2576 x 50,"),
    "{said}"
  );
  assert_eq!(image.media_type, "image/png");
  assert_eq!(unpacked(&image).dimensions(), (2576, 50));
  assert_eq!(unpacked(&image).to_rgb8().get_pixel(1000, 20), &RED);

  // A JPEG stays one.
  let high = packed(RgbImage::from_pixel(80, 5152, RED), ImageFormat::Jpeg);
  let (said, image) = seen(&project, "high.jpg", &high).await;
  assert!(said.contains("80 x 5152 pixels, made smaller to 40 x 2576,"), "{said}");
  assert_eq!(image.media_type, "image/jpeg");
  assert_eq!(unpacked(&image).dimensions(), (40, 2576));
}

#[tokio::test]
async fn read_packs_an_image_of_too_many_bytes_again() {
  let project = Project::new();
  let noise = packed(noise(1300, 1100), ImageFormat::Png);
  assert!(noise.len() > 4_000_000);
  let (said, image) = seen(&project, "noise.png", &noise).await;
  assert!(said.contains("a PNG image of 1300 x 1100 pixels."), "{said}");
  assert_eq!(image.media_type, "image/jpeg");
  assert_eq!(unpacked(&image).dimensions(), (1300, 1100));
  assert!(image.bytes.len() <= 3_932_160, "{}", image.bytes.len());
}

#[tokio::test]
async fn read_shows_the_first_picture_of_an_animation() {
  let project = Project::new();
  let mut animation = Vec::new();
  let mut encoder = GifEncoder::new(&mut animation);
  for colour in [[255, 0, 0, 255], [0, 0, 255, 255]] {
    let picture = RgbaImage::from_pixel(8, 8, Rgba(colour));
    encoder.encode_frame(Frame::new(picture)).unwrap();
  }
  drop(encoder);
  let (said, image) = seen(&project, "a.gif", &animation).await;
  assert!(said.contains("this is only the first picture"), "{said}");
  assert_eq!(image.media_type, "image/png");
  assert_eq!(unpacked(&image).to_rgb8().get_pixel(4, 4), &RED);
}

#[tokio::test]
async fn read_turns_a_photo_upright() {
  let project = Project::new();
  let photo = packed(RgbImage::from_pixel(40, 20, RED), ImageFormat::Jpeg);
  // Exif with nothing but "the camera was turned by 90 degrees".
  let turned = b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
  let photo = [&photo[..2], turned, &photo[2..]].concat();
  let (said, image) = seen(&project, "photo.jpg", &photo).await;
  assert!(
    said.contains("a JPEG image of 20 x 40 pixels, turned upright as the file notes."),
    "{said}"
  );
  assert_eq!(unpacked(&image).dimensions(), (20, 40));
}

#[tokio::test]
async fn read_refuses_an_image_that_is_broken_or_unpacks_to_too_much() {
  let project = Project::new();
  let whole = packed(noise(50, 50), ImageFormat::Png);
  fs::write(project.path("cut.png"), &whole[..whole.len() / 2]).unwrap();
  refused(
    project.read("cut.png").await,
    "`cut.png` cannot be shown: it is broken (",
  );
  fs::write(project.path("head.jpg"), b"\xff\xd8\xff\xe0").unwrap();
  refused(project.read("head.jpg").await, "it is broken (");

  // It takes no memory to speak of, but one of 200 million pixels would be as small on disk.
  let line = packed(RgbImage::from_pixel(70_000, 1, RED), ImageFormat::Png);
  fs::write(project.path("line.png"), line).unwrap();
  refused(
    project.read("line.png").await,
    "it has 70000 x 1 pixels, and no side may have more than 65535",
  );

  // A GIF of a few bytes that claims 65,535 pixels each way: 17 GB.
  let huge = b"GIF89a\xff\xff\xff\xff\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
  fs::write(project.path("huge.gif"), huge).unwrap();
  refused(project.read("huge.gif").await, "it has 65535 x 65535 pixels");
  // The same with a PNG, whose header has a checksum.
  let mut header = b"IHDR\0\0\xff\xff\0\0\xff\xff\x08\x06\0\0\0".to_vec();
  header.extend(crc(&header).to_be_bytes());
  let huge = [
    b"\x89PNG\r\n\x1a\n\0\0\0\x0d",
    &header[..],
    b"\0\0\0\0IDAT5\xaf\x06\x1e",
  ]
  .concat();
  fs::write(project.path("huge.png"), huge).unwrap();
  let answer = project.read("huge.png").await;
  assert!(answer.images.is_empty());
  refused(answer, "it has 65535 x 65535 pixels");
}

fn crc(bytes: &[u8]) -> u32 {
  !bytes.iter().fold(!0_u32, |crc, byte| {
    (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
      (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
    })
  })
}
