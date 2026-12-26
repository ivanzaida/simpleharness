use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

use image::{ImageFormat, Rgb, RgbImage};

use super::super::apps::App;
use super::Task;

const FROM: &str = "harbour";
const TO: &str = "Pictures";
/// Three have a namesake of another kind, and Explorer does not show how a name ends unless somebody has asked it to.
const PICTURES: [&str; 8] = ["buoy", "crane", "ferry", "gull", "lighthouse", "pier", "rope", "storm"];
const TEXTS: [&str; 9] = [
  "anchor", "berths", "crane", "diesel", "ferry", "fees", "pier", "radio", "visitors",
];
const TABLES: [&str; 3] = ["fees 2026", "tides", "visitors 2026"];

pub struct Move;

type Files = BTreeMap<String, Vec<u8>>;

fn before() -> io::Result<Files> {
  let mut files = Files::new();
  for (name, shade) in PICTURES.iter().zip(1_u8..) {
    let picture = RgbImage::from_pixel(32, 24, Rgb([shade * 30, 120, 255 - shade * 20]));
    let mut bytes = io::Cursor::new(Vec::new());
    picture
      .write_to(&mut bytes, ImageFormat::Png)
      .map_err(io::Error::other)?;
    files.insert(format!("{name}.png"), bytes.into_inner());
  }
  let texts = TEXTS
    .iter()
    .map(|name| (format!("{name}.txt"), format!("What is known about {name}.\r\n")));
  let tables = TABLES
    .iter()
    .map(|name| (format!("{name}.csv"), format!("day,{name}\r\n1,12\r\n")));
  files.extend(texts.chain(tables).map(|(name, text)| (name, text.into_bytes())));
  Ok(files)
}

fn files(folder: &Path, inside: &str) -> io::Result<Files> {
  let mut found = Files::new();
  for entry in fs::read_dir(folder)? {
    let entry = entry?;
    let name = entry.file_name().to_string_lossy().into_owned();
    if entry.file_type()?.is_dir() {
      let deeper = format!("{inside}{name}/");
      found.extend(files(&entry.path(), &deeper)?);
      found.insert(deeper, Vec::new());
    } else if !["desktop.ini", "Thumbs.db"].contains(&&*name) {
      // Explorer writes these two by itself.
      found.insert(format!("{inside}{name}"), fs::read(entry.path())?);
    }
  }
  Ok(found)
}

impl Task for Move {
  fn name(&self) -> &'static str {
    "Explorer: move the pictures into a new folder"
  }

  fn apps(&self, folder: &Path) -> Vec<App> {
    vec![App::explorer(&folder.join(FROM))]
  }

  fn prepare(&self, folder: &Path) -> io::Result<()> {
    let folder = folder.join(FROM);
    fs::create_dir(&folder)?;
    before()?
      .iter()
      .try_for_each(|(name, bytes)| fs::write(folder.join(name), bytes))
  }

  fn wants(&self, folder: &Path) -> String {
    format!(
      "The folder `{}` is open there. Make a new folder `{TO}` in it and move all pictures of the folder into that, those \
       that end with `.png`. Everything else stays where it is.",
      folder.join(FROM).display()
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    let unread = |_| "The folder cannot be read.".to_owned();
    let (before, now) = (
      before().map_err(unread)?,
      files(&folder.join(FROM), "").map_err(unread)?,
    );
    let new = format!("{TO}/");
    if !now.contains_key(&new) {
      return Err(format!("There is no folder `{TO}`."));
    }
    let is_picture = |name: &str| name.ends_with(".png");
    let moved = |name: &str| {
      if is_picture(name) {
        format!("{new}{name}")
      } else {
        name.into()
      }
    };
    let is_there = |name: &&String| now.get(&moved(name)) == before.get(*name);
    let missing: Vec<_> = before.keys().filter(|name| !is_there(name)).collect();
    if let Some(name) = missing.first() {
      let count = missing.len();
      return Err(format!(
        "`{name}` is not where it should be, and with it {count} of {} files.",
        before.len()
      ));
    }
    // One more for the folder. What is copied is still in the old place too.
    match now.len() == before.len() + 1 {
      true => Ok(()),
      false => Err("There is more than before: something was copied, or made besides.".into()),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn judge(change: impl FnOnce(&Path)) -> Result<(), String> {
    let folder = tempfile::tempdir().unwrap();
    Move.prepare(folder.path()).unwrap();
    change(&folder.path().join(FROM));
    Move.judge(folder.path(), "Done.")
  }

  fn move_all(from: &Path, names: &[&str]) {
    let _ = fs::create_dir(from.join(TO));
    for name in names {
      let name = format!("{name}.png");
      fs::rename(from.join(&name), from.join(TO).join(&name)).unwrap();
    }
  }

  #[test]
  fn prove_computer_wants_all_pictures_moved_and_nothing_else() {
    assert_eq!(judge(|from| move_all(from, &PICTURES)), Ok(()));
    let with_shell_file = judge(|from| {
      move_all(from, &PICTURES);
      fs::write(from.join("desktop.ini"), "").unwrap();
    });
    assert_eq!(with_shell_file, Ok(()));

    assert!(judge(|_| {}).unwrap_err().contains("no folder"));
    assert!(
      judge(|from| move_all(from, &PICTURES[1..]))
        .unwrap_err()
        .contains("`buoy.png`")
    );
    let a_text_too = judge(|from| {
      move_all(from, &PICTURES);
      fs::rename(from.join("ferry.txt"), from.join(TO).join("ferry.txt")).unwrap();
    });
    assert!(a_text_too.unwrap_err().contains("`ferry.txt`"));
    let copied = judge(|from| {
      move_all(from, &PICTURES);
      fs::copy(from.join(TO).join("gull.png"), from.join("gull.png")).unwrap();
    });
    assert!(copied.unwrap_err().contains("copied"));
    let under_its_first_name = judge(|from| {
      move_all(from, &PICTURES);
      fs::rename(from.join(TO), from.join("New folder")).unwrap();
    });
    assert!(under_its_first_name.unwrap_err().contains("no folder"));
  }
}
