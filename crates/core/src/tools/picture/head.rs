//! What an image says of itself, read before anything of it is unpacked.
//!
//! A decoder takes memory for every size that it finds in a file, also for one that has nothing to do with the size of the
//! picture, and most cannot be given a limit. So this looks for all those sizes. As of image 0.25.10 with png 0.18.1,
//! gif 0.14.2, zune-jpeg 0.5.17 and image-webp 0.2.5.

use std::io::Cursor;
use std::iter;

use image::codecs::jpeg::JpegDecoder;
use image::codecs::webp::WebPDecoder;
use image::{ImageDecoder, ImageError, ImageFormat};

use super::LARGEST_UNPACKED;

/// The most of its texts and its colour profile that a PNG may unpack, beside what they take in the file. A picture needs
/// some of it for its longest line.
const NOTES: u64 = 1024 * 1024;

/// For each byte of a lossless WebP. It can have thousands of tables of 2 KB, each written in a dozen bytes, and only who
/// unpacks it learns how many there are. So one of over 1 MB goes alone, and one that was made for it still takes 660 MB,
/// which is as much as there can be.
const TABLES: u64 = 256;

/// All memory is in bytes.
pub struct Head {
  pub width: u32,
  pub height: u32,
  /// The picture itself. The decoder may not want more.
  pub picture: u64,
  /// What unpacking takes beside it.
  pub beside: u64,
  /// What it can take beyond that. It depends on what is packed, so that nobody can be refused for it.
  pub spare: u64,
  /// What the decoder is to be told as its limit. Only two have one: that of PNG is for the texts and the profile, and that
  /// of GIF for a first picture of another size than the whole.
  pub limit: u64,
  /// It is an animation.
  pub has_more: bool,
  /// It has no end. Only a JPEG is shown all the same.
  pub breaks_off: bool,
}

impl Head {
  /// The error continues "cannot be shown: ".
  pub fn of(format: ImageFormat, bytes: &[u8]) -> Result<Self, String> {
    match format {
      ImageFormat::Jpeg => jpeg(bytes),
      ImageFormat::Gif => gif(bytes).ok_or("it is broken (it has no head)".into()),
      ImageFormat::WebP => webp(bytes),
      _ => png(bytes).ok_or("it is broken (it has no head)".into()),
    }
  }
}

pub fn broken(error: ImageError) -> String {
  format!("it is broken ({error})")
}

/// Its copies of what is in the file, which it puts together while they grow.
fn copies(bytes: &[u8]) -> u64 {
  3 * bytes.len() as u64
}

fn png(bytes: &[u8]) -> Option<Head> {
  let mut rest = bytes.get(8..)?;
  let mut chunks = iter::from_fn(|| {
    let (length, after) = rest.split_first_chunk()?;
    let (name, after) = after.split_first_chunk::<4>()?;
    let length = u32::from_be_bytes(*length) as usize;
    let data = &after[..length.min(after.len())];
    // Behind each is a sum of 4 bytes.
    rest = after.get(length.saturating_add(4)..).unwrap_or_default();
    Some((name, data))
  });
  let (b"IHDR", &[w0, w1, w2, w3, h0, h1, h2, h3, depth, colours, ..]) = chunks.next()? else {
    return None;
  };
  let (width, height) = (
    u32::from_be_bytes([w0, w1, w2, w3]),
    u32::from_be_bytes([h0, h1, h2, h3]),
  );
  let (mut is_transparent, mut has_more, mut notes) = (false, false, 0);
  for (name, data) in chunks.take_while(|(name, _)| *name != b"IDAT") {
    match name {
      b"tRNS" => is_transparent = true,
      b"acTL" => has_more = true,
      // A text of one letter takes some memory of its own too.
      b"eXIf" | b"iCCP" | b"iTXt" | b"tEXt" | b"zTXt" => notes += data.len() as u64 + 64,
      _ => {}
    }
  }
  let numbers = match colours {
    0 => 1,
    4 => 2,
    6 => 4,
    _ => 3,
  };
  let numbers = (numbers + u64::from(is_transparent)) * if depth == 16 { 2 } else { 1 };
  let picture = (u64::from(width) * u64::from(height)).saturating_mul(numbers);
  // What it reads of the notes counts up to three times. A profile that does not fit into the rest is left out silently.
  let most = LARGEST_UNPACKED.saturating_sub(picture) / 3;
  let limit = (NOTES + 3 * notes).min(most.max(NOTES));
  Some(Head {
    width,
    height,
    picture,
    beside: 0,
    // A profile is unpacked into memory that grows by doubling, which for a moment is there twice.
    spare: 3 * limit,
    limit,
    has_more,
    breaks_off: false,
  })
}

fn gif(bytes: &[u8]) -> Option<Head> {
  /// Behind a table of colours, if these flags say that there is one.
  fn behind_table(flags: u8, bytes: &[u8]) -> Option<&[u8]> {
    match flags & 0x80 {
      0 => Some(bytes),
      _ => bytes.get(3 << ((flags & 7) + 1)..),
    }
  }
  fn behind_blocks(mut bytes: &[u8]) -> Option<&[u8]> {
    loop {
      let (length, after) = bytes.split_first()?;
      if *length == 0 {
        return Some(after);
      }
      bytes = after.get(usize::from(*length)..)?;
    }
  }
  fn behind_extensions(mut bytes: &[u8]) -> Option<&[u8]> {
    while let [0x21, _, after @ ..] = bytes {
      bytes = behind_blocks(after)?;
    }
    Some(bytes)
  }
  let number = |low: u8, high: u8| u64::from(u16::from_le_bytes([low, high]));

  let (&[w0, w1, h0, h1, flags, ..], rest) = bytes.get(6..)?.split_first_chunk::<7>()?;
  let (width, height) = (number(w0, w1), number(h0, h1));
  // The first picture has a place and a size of its own. If there is none, the decoder says so.
  let first = behind_table(flags, rest).and_then(behind_extensions);
  let (numbers, limit, rest) = match first {
    Some(&[0x2c, x0, x1, y0, y1, w0, w1, h0, h1, flags, ref after @ ..]) => {
      let (left, top) = (number(x0, x1), number(y0, y1));
      let (wide, high) = (number(w0, w1), number(h0, h1));
      let is_in_place = left == 0 && wide == width && top + high <= height;
      // Its numbers of colours first, and then the colours themselves if they do not go straight to where they belong.
      let numbers = wide * high;
      let packed = behind_table(flags, after).and_then(|after| after.get(1..));
      let rest = packed.and_then(behind_blocks).and_then(behind_extensions);
      (numbers, if is_in_place { 0 } else { numbers * 4 }, rest)
    }
    _ => (0, 0, None),
  };
  Some(Head {
    width: width as u32,
    height: height as u32,
    picture: width * height * 4,
    beside: numbers + limit,
    spare: 0,
    limit,
    // What follows is another picture, or something broken, and that is better left out as well.
    has_more: !matches!(rest, Some([0x3b, ..])),
    breaks_off: false,
  })
}

fn jpeg(bytes: &[u8]) -> Result<Head, String> {
  let start = Start::of(bytes);
  let (width, height, picture) = match &start {
    Some(start) => {
      let pixels = u64::from(start.width) * u64::from(start.height);
      let numbers = if start.colours == 1 { 1 } else { 3 };
      (start.width.into(), start.height.into(), pixels * numbers)
    }
    None => {
      let decoder = JpegDecoder::new(Cursor::new(bytes)).map_err(broken)?;
      let (width, height) = decoder.dimensions();
      (width, height, decoder.total_bytes())
    }
  };
  // It works in blocks, of up to 32 pixels on a side.
  let blocks = |side: u32| u64::from(side).next_multiple_of(32);
  let picture_begins = start.as_ref().map_or(bytes, |start| start.picture);
  Ok(Head {
    width,
    height,
    picture,
    beside: blocks(width) * blocks(height) * start.map_or(4 * 4, |start| start.beside()),
    spare: copies(bytes),
    limit: 0,
    has_more: false,
    // Something else may follow behind the end, as in the photos of some telephones, and the small picture in the head has
    // an end of its own.
    breaks_off: !picture_begins.windows(2).rev().any(|pair| pair == END_OF_JPEG),
  })
}

pub const END_OF_JPEG: [u8; 2] = [0xff, 0xd9];

/// What a JPEG says before its picture begins.
struct Start<'a> {
  width: u16,
  height: u16,
  is_progressive: bool,
  colours: u64,
  /// How many colours are in the first pass.
  first_pass: u64,
  picture: &'a [u8],
}

impl<'a> Start<'a> {
  /// `None` if it is not written as the standard says (ITU T.81, annex B). The decoder is more patient.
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
      match (marker, segment) {
        (0xc4 | 0xc8 | 0xcc, _) => {}
        (0xc0..=0xcf, &[_, _, _, h0, h1, w0, w1, colours, ..]) => frame = Some((marker, [h0, h1], [w0, w1], colours)),
        (0xda, &[_, _, first_pass, ..]) => {
          let (marker, height, width, colours) = frame?;
          return Some(Self {
            width: u16::from_be_bytes(width),
            height: u16::from_be_bytes(height),
            is_progressive: matches!(marker, 0xc2 | 0xca),
            colours: colours.into(),
            first_pass: first_pass.into(),
            picture: after,
          });
        }
        (0xc0..=0xcf | 0xda, _) => return None,
        _ => {}
      }
      rest = after;
    }
  }

  /// For each pixel. One that comes in several passes is put together from numbers of 2 bytes, or of 4 if it brings one
  /// colour after the other.
  fn beside(&self) -> u64 {
    match self.is_progressive {
      true => 2 * self.colours,
      false if self.first_pass == self.colours => 0,
      false => 4 * self.colours,
    }
  }
}

fn webp(bytes: &[u8]) -> Result<Head, String> {
  struct Chunk<'a> {
    name: &'a [u8; 4],
    /// What it says. The data is shorter if the file breaks off.
    length: usize,
    data: &'a [u8],
  }
  fn chunks<'a>(mut rest: &'a [u8]) -> impl Iterator<Item = Chunk<'a>> {
    iter::from_fn(move || {
      let (name, after) = rest.split_first_chunk()?;
      let (length, after) = after.split_first_chunk()?;
      let length = u32::from_le_bytes(*length) as usize;
      rest = after.get(length.next_multiple_of(2)..).unwrap_or_default();
      let data = &after[..length.min(after.len())];
      Some(Chunk { name, length, data })
    })
  }
  // This takes no memory to speak of.
  let decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(broken)?;
  let (width, height) = decoder.dimensions();

  // A part says its length, and one of its numbers can say that it is up to 16 MB longer than the file.
  let mut spare = copies(bytes) + (16 << 20);
  // The size of a lossy picture stands in its own data too, behind 6 other bytes, and the decoder takes memory for that one
  // before it compares the two.
  let is_larger = |data: &[u8]| {
    let Some(&[w0, w1, h0, h1]) = data.get(6..10) else {
      return false;
    };
    let side = |low: u8, high: u8| u32::from(u16::from_le_bytes([low, high]) & 0x3fff);
    side(w0, w1) > width || side(h0, h1) > height
  };
  let mut has_larger = false;
  for chunk in chunks(bytes.get(12..).unwrap_or_default()) {
    // A picture of an animation has chunks of its own, behind 16 bytes about its place. The decoder keeps the first two like
    // those of the whole file.
    let inside = chunk.data.get(16..).filter(|_| chunk.name == b"ANMF");
    let inside: Vec<_> = chunks(inside.unwrap_or_default()).take(2).collect();
    if let [first, second] = &inside[..]
      && first.name == b"ALPH"
    {
      // What follows its transparency is taken for a lossy picture, whatever it is called.
      has_larger |= is_larger(second.data);
    }
    for Chunk { name, length, data } in iter::once(chunk).chain(inside) {
      match name {
        // The decoder would take as much as it says, up to 4 GB.
        b"EXIF" if length > data.len() => return Err("it is broken (its notes are longer than the file)".into()),
        b"VP8 " => has_larger |= is_larger(data),
        b"VP8L" | b"ALPH" => spare += TABLES * data.len() as u64,
        _ => {}
      }
    }
  }
  if has_larger {
    return Err("it is broken (its picture is larger than it says)".into());
  }
  let blocks = |side: u32| u64::from(side).next_multiple_of(16);
  Ok(Head {
    width,
    height,
    picture: decoder.total_bytes(),
    // An animation is put together on a canvas of its own; what is transparent is unpacked for itself.
    beside: blocks(width) * blocks(height) * 8,
    spare,
    limit: 0,
    has_more: decoder.has_animation(),
    breaks_off: false,
  })
}
