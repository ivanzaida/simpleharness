use std::path::{Path, PathBuf};
use std::{iter, mem, ptr};

use lurq::app::Tree;
use lurq::images::{ImageData, ImageSource, decode_image};
use simpleharness::icon;
use windows_sys::Win32::Graphics::Gdi::{
  BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO, PrivateExtractIconsW};

const SIZES: [u32; 14] = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256];

fn drawn(size: u32) -> ImageData {
  let file = format!("{}/../../designs/icon/{size}.png", env!("CARGO_MANIFEST_DIR"));
  decode_image(&ImageSource::File(PathBuf::from(file)), None).unwrap()
}

fn rgba_shown_by_windows(program: &Path, size: u32) -> Option<Vec<u8>> {
  let name: Vec<u16> = program.to_str()?.encode_utf16().chain(iter::once(0)).collect();
  let side = i32::try_from(size).unwrap();
  let mut wanted = BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER {
      biSize: u32::try_from(mem::size_of::<BITMAPINFOHEADER>()).unwrap(),
      biWidth: side,
      // Else the lowest line comes first.
      biHeight: -side,
      biPlanes: 1,
      biBitCount: 32,
      ..Default::default()
    },
    ..Default::default()
  };
  let mut pixels = vec![0; (size * size * 4) as usize];
  let (mut icon, mut parts) = (ptr::null_mut(), ICONINFO::default());
  // SAFETY: the name ends with a zero, there is room for the one icon that is asked for, and for as many lines of 32 bits a
  // pixel as `wanted` says. Whatever Windows makes here is given back once, after its last use.
  let lines = unsafe {
    if PrivateExtractIconsW(name.as_ptr(), 0, side, side, &mut icon, ptr::null_mut(), 1, 0) != 1 || icon.is_null() {
      return None;
    }
    assert_ne!(GetIconInfo(icon, &mut parts), 0);
    let screen = CreateCompatibleDC(ptr::null_mut());
    let to = pixels.as_mut_ptr().cast();
    let lines = GetDIBits(screen, parts.hbmColor, 0, size, to, &mut wanted, DIB_RGB_COLORS);
    DeleteDC(screen);
    DeleteObject(parts.hbmColor);
    DeleteObject(parts.hbmMask);
    DestroyIcon(icon);
    lines
  };
  assert_eq!(lines, side);
  for pixel in pixels.chunks_exact_mut(4) {
    pixel.swap(0, 2);
  }
  Some(pixels)
}

#[test]
fn icon_of_each_program_is_what_is_drawn_at_every_size() {
  let window = Path::new(env!("CARGO_BIN_EXE_simpleharness"));
  for name in [
    "simpleharness",
    "simpleharness-runner",
    "simpleharness-pdf",
    "simpleharness-hands",
  ] {
    let program = window.with_file_name(format!("{name}.exe"));
    for size in SIZES {
      let shown = rgba_shown_by_windows(&program, size).unwrap_or_else(|| panic!("{name} has no icon"));
      let drawn = drawn(size);
      assert_eq!((drawn.width(), drawn.height()), (size, size));
      assert_eq!(drawn.data()[3], 0, "the corner at {size} is transparent");
      let differ = iter::zip(shown.chunks(4), drawn.data().chunks(4)).filter(|(shown, drawn)| shown != drawn);
      assert_eq!(
        differ.count(),
        0,
        "pixels of {name} at {size} are not those of the drawing"
      );
    }
  }
}

#[test]
fn icon_of_the_window_is_at_least_as_large_as_the_taskbar_shows() {
  for (scale, size) in [
    (1.0, 24),
    (1.25, 30),
    (128.0 / 96.0, 32),
    (1.5, 36),
    (160.0 / 96.0, 40),
    (1.75, 48),
    (2.0, 48),
    (2.5, 60),
    (256.0 / 96.0, 64),
    (3.0, 72),
    (320.0 / 96.0, 80),
    (4.0, 96),
    (5.0, 256),
    (0.0, 24),
    (-1.0, 24),
    (f32::NAN, 24),
    (f32::INFINITY, 256),
  ] {
    assert_eq!(icon::at(scale).size, size, "at {scale}");
  }
}

/// In whole numbers, for 24 times a scale could come out a little above the picture that fits.
#[test]
fn icon_of_the_window_is_the_one_that_fits_at_every_scale_of_windows() {
  for dpi in 96..=480_u32 {
    let fits = SIZES.into_iter().find(|size| *size >= 24 && size * 4 >= dpi).unwrap();
    let scale = (f64::from(dpi) / 96.0) as f32;
    assert_eq!(icon::at(scale).size, fits, "at {dpi} dpi");
  }
}

#[test]
fn icon_of_the_window_is_drawn_for_its_size() {
  for picture in &icon::DRAWN {
    let (icon, drawn) = (picture.icon().unwrap(), drawn(picture.size));
    assert_eq!((icon.width(), icon.height()), (picture.size, picture.size));
    assert_eq!(icon.rgba(), drawn.data());
  }
}

#[test]
fn icon_of_the_window_fits_the_scale_that_was_told_later() {
  let mut tree = Tree::new();
  let window = tree.window().clone();
  tree.set_scale_factor(1.5);
  icon::give_to(&window);
  assert_eq!(window.handle().icon().unwrap().width(), 36);
}
