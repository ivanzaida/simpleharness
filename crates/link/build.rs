use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> Result<(), Box<dyn Error>> {
  println!("cargo:rerun-if-changed=build.rs");
  let mut places = BTreeMap::new();
  for part in fs::read_dir("..")? {
    let sources = part?.path().join("src");
    if sources.is_dir() {
      // Every crate would be built anew after each edit of one. Without this a new file is only not known as a place.
      if env::var("PROFILE")? == "release" {
        println!("cargo:rerun-if-changed={}", sources.display());
      }
      add(&sources, &mut places)?;
    }
  }
  let places: Vec<_> = places.into_iter().collect();
  let file = PathBuf::from(env::var("OUT_DIR")?).join("places.rs");
  Ok(fs::write(file, format!("&{places:?}"))?)
}

fn add(folder: &Path, places: &mut BTreeMap<String, usize>) -> io::Result<()> {
  for entry in fs::read_dir(folder)? {
    let path = entry?.path();
    if path.is_dir() {
      add(&path, places)?;
    } else if path.extension().is_some_and(|extension| extension == "rs") {
      let lines = fs::read_to_string(&path)?.lines().count();
      let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
      // As `fault::place` cuts them. Two files can get the same name by that.
      let most = places.entry(parts[parts.len() - 3..].join("/")).or_default();
      *most = lines.max(*most);
    }
  }
  Ok(())
}
