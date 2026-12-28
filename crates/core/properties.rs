//! What Windows shows of a program file. The build scripts of `core` and `app` both have it as a module.

use std::error::Error;
use std::path::Path;
use std::{env, fs};

use winresource::WindowsResource;

const DRAWN: &str = "../../designs/icon";
const HEAD: usize = 6;
const ENTRY: usize = 16;

/// Each of them is a program and its description.
pub fn give_to(programs: &[(&str, &str)]) -> Result<(), Box<dyn Error>> {
  println!("cargo:rerun-if-changed={DRAWN}");
  let mut pictures = Vec::new();
  for file in fs::read_dir(DRAWN)? {
    let file = file?.path();
    if file.extension().is_some_and(|extension| extension == "png") {
      let picture = fs::read(&file)?;
      let side = side(&picture).ok_or_else(|| format!("{} is no icon", file.display()))?;
      pictures.push((side, picture));
    }
  }
  pictures.sort();

  let icon = Path::new(&env::var("OUT_DIR")?).join("simpleharness.ico");
  fs::write(&icon, packed(&pictures)?)?;
  let icon = icon.to_str().ok_or("the path of the icon is no text")?;
  for (program, description) in programs {
    WindowsResource::new()
      .set_icon(icon)
      .set("ProductName", "simpleharness")
      .set("FileDescription", description)
      .compile_for(program)?;
  }
  Ok(())
}

fn side(png: &[u8]) -> Option<u32> {
  let number = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
  let (width, height) = (number(16)?, number(20)?);
  (width == height && (1..=256).contains(&width)).then_some(width)
}

fn packed(pictures: &[(u32, Vec<u8>)]) -> Result<Vec<u8>, Box<dyn Error>> {
  let mut icon = Vec::new();
  for word in [0, 1, u16::try_from(pictures.len())?] {
    icon.extend(word.to_le_bytes());
  }
  let mut begins = HEAD + ENTRY * pictures.len();
  for (side, picture) in pictures {
    // A byte has no room for 256, which is written as 0.
    let side = u8::try_from(*side).unwrap_or(0);
    icon.extend([side, side, 0, 0]);
    icon.extend(1_u16.to_le_bytes());
    icon.extend(32_u16.to_le_bytes());
    icon.extend(u32::try_from(picture.len())?.to_le_bytes());
    icon.extend(u32::try_from(begins)?.to_le_bytes());
    begins += picture.len();
  }
  for (_, picture) in pictures {
    icon.extend(picture);
  }
  Ok(icon)
}
