//! Text files as the tools see them, and the arguments of a call.

use std::fmt;
use std::fs;
use std::io::{self, Read};

use serde::Deserialize;
use serde_json::Value;

use super::log::hash;
use super::path::{self, Place};
use super::replacement::changed;
use super::tool::Call;

/// A file is held in memory whole, and an edit holds it several times.
pub const LARGEST_FILE: u64 = 128 * 1024 * 1024;

/// The error is for the model.
pub fn arguments<'a, A: Deserialize<'a>>(given: &'a Value) -> Result<A, String> {
  // serde would also fill the fields from a list, one after the other.
  if !given.is_object() {
    return Err(
      "The arguments have to be a JSON object with the fields that the tool describes. Either these were something \
       else, or they were not valid JSON. Nothing was done; call the tool again."
        .into(),
    );
  }
  A::deserialize(given).map_err(|error| {
    // A value of the wrong type is in there whole. What is wrong is said before and after it.
    let mut said = error.to_string();
    if said.len() > 300 {
      let (begin, end) = (said.floor_char_boundary(200), said.ceil_char_boundary(said.len() - 60));
      said.replace_range(begin..end, " ... ");
    }
    format!("The arguments are wrong: {said}. Correct them and call the tool again.")
  })
}

/// A whole text file.
#[derive(Clone, PartialEq, Eq)]
pub struct Text {
  /// With its byte order mark, if it has one.
  pub whole: String,
  pub hash: String,
}

impl fmt::Debug for Text {
  fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
    write!(out, "Text({} bytes, {})", self.whole.len(), &self.hash)
  }
}

pub const BYTE_ORDER_MARK: char = '\u{feff}';

impl Text {
  pub fn new(whole: String) -> Self {
    let hash = hash(whole.as_bytes());
    Self { whole, hash }
  }

  /// A file that is to be changed: this agent has to have seen it as it is now. The error is for the model.
  pub fn open_known(call: &Call, place: &Place) -> Result<Self, String> {
    let shown = &place.shown;
    let known = call.known(place);
    let not_read = || format!("You have not read `{shown}`. Read it, then edit it.");
    // Whether there is anything outside the workspace, an agent learns only by a reading that the person has allowed.
    if place.outside && known.is_none() {
      return Err(not_read());
    }
    let text = Self::open(place)?;
    match known {
      None => Err(not_read()),
      Some(known) if known != text.hash => Err(changed(shown)),
      Some(_) => Ok(text),
    }
  }

  /// The error is for the model.
  pub fn open(place: &Place) -> Result<Self, String> {
    let shown = &place.shown;
    let unreadable = |error: io::Error| match error.kind() {
      io::ErrorKind::NotFound => format!("There is no file `{shown}`. Check the path; it begins at the workspace."),
      _ => format!("`{shown}` cannot be read: {error}."),
    };
    // A folder cannot be opened like a file.
    let found = fs::metadata(&place.full).map_err(unreadable)?;
    if found.is_dir() {
      return Err(format!("`{shown}` is a folder. Give the path of a file in it."));
    }
    if found.len() > LARGEST_FILE {
      return Err(format!(
        "`{shown}` has {} MB, and the file tools stop at {} MB. Ask the user for the part you need.",
        found.len() >> 20,
        LARGEST_FILE >> 20
      ));
    }
    let mut bytes = Vec::new();
    path::open(place)
      .and_then(|mut file| file.read_to_end(&mut bytes))
      .map_err(unreadable)?;
    let hash = hash(&bytes);
    match String::from_utf8(bytes) {
      Ok(whole) if !whole.contains('\0') => Ok(Self { whole, hash }),
      _ => Err(format!(
        "`{shown}` is a binary file, or text in another encoding than UTF-8. The file tools cannot show or change it. \
         Work without it, or ask the user about its contents."
      )),
    }
  }

  /// Without the byte order mark.
  pub fn body(&self) -> &str {
    self.whole.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&self.whole)
  }
}
