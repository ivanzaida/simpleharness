//! Text files as the tools see them, and the arguments of a call.

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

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

  /// What a file is to be. The error is for the model.
  pub fn to_write(shown: &str, whole: String) -> Result<Self, String> {
    if whole.len() as u64 > LARGEST_FILE {
      return Err(format!(
        "Nothing was changed: `{shown}` would grow beyond {} MB.",
        LARGEST_FILE >> 20
      ));
    }
    if whole.contains('\0') {
      return Err(format!(
        "Nothing was changed: `{shown}` would hold a null character, and the file tools write only text."
      ));
    }
    Ok(Self::new(whole))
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

  /// Like [`Self::open_known`], for a place that is to be written whole: `None` if nothing is there. For a place outside
  /// the workspace that this agent has not seen it is `None` too. Whether something is there comes out when the person
  /// has allowed the call, and then it is refused.
  pub fn open_if_there(call: &Call, place: &Place) -> Result<Option<Self>, String> {
    if place.outside && call.known(place).is_none() || matches!(place.full.try_exists(), Ok(false)) {
      can_be_new(place)?;
      return Ok(None);
    }
    Self::open_known(call, place).map(Some)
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
      Err(other) if utf_16(other.as_bytes()).is_some() => Err(format!(
        "`{shown}` is UTF-16. The file tools can show it but not change it. Turn it into UTF-8 with a command first, and \
         then read it again."
      )),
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

  /// Another body, with a byte order mark if this has one.
  pub fn with_body(&self, body: &str) -> String {
    let mark = &self.whole[..self.whole.len() - self.body().len()];
    [mark, body].concat()
  }

  /// What most of its lines end with. `None` if it has no line end.
  pub fn line_end(&self) -> Option<&'static str> {
    let all = self.whole.matches('\n').count();
    let crlf = self.whole.matches("\r\n").count();
    (all > 0).then_some(if crlf * 2 > all { "\r\n" } else { "\n" })
  }
}

/// As much of this as is UTF-8 text: all of it, but for a character that is cut at the end. `None` if it is no text.
pub(crate) fn utf_8(bytes: &[u8]) -> Option<&str> {
  let text = match str::from_utf8(bytes) {
    Ok(text) => text,
    Err(error) if error.error_len().is_none() => str::from_utf8(&bytes[..error.valid_up_to()]).ok()?,
    Err(_) => return None,
  };
  (!text.contains('\0')).then_some(text)
}

/// What a file in UTF-16 says, without the mark at its beginning. `None` if it has no such mark, or is no text.
pub(crate) fn utf_16(bytes: &[u8]) -> Option<String> {
  let (mark, text) = bytes.split_first_chunk::<2>()?;
  let unit = match mark {
    [0xff, 0xfe] => u16::from_le_bytes,
    [0xfe, 0xff] => u16::from_be_bytes,
    _ => return None,
  };
  let (units, rest) = text.as_chunks::<2>();
  let text: Result<String, _> = char::decode_utf16(units.iter().map(|two| unit(*two))).collect();
  text.ok().filter(|text| rest.is_empty() && !text.contains('\0'))
}

/// Refuses a name for a new file or folder that Windows would cut its end from. Ours are taken as they are, because of the
/// `\\?\` in front, and then hardly any other program can open or delete what is there. The error is for the model.
fn can_be_new(place: &Place) -> Result<(), String> {
  // Outside, only what the name says may be told, and not what is there.
  let new = |path: &&Path| place.outside || !path.exists();
  let names = place.full.ancestors().take_while(new).filter_map(Path::file_name);
  let bad = names
    .map(|name| name.to_string_lossy())
    .find(|name| name.ends_with(['.', ' ']));
  match bad {
    None => Ok(()),
    Some(name) => Err(format!(
      "`{}` cannot be made: the name `{name}` ends with a dot or a space, and other programs could neither open nor delete \
       it. Take a name without that. Nothing was changed.",
      place.shown
    )),
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::question::Who;
  use crate::tools::path::Workspace;

  /// Whether something is outside the workspace, an agent learns only once the person has allowed it.
  #[test]
  fn text_of_a_file_outside_is_not_looked_for() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("a.txt"), "one").unwrap();
    let workspace = Workspace::open(folder.path(), &[], None).unwrap();
    let mut place = workspace.find("a.txt").unwrap();
    let hash = hash(b"one");
    let open = |place: &Place, known: Option<&str>| {
      let call = Call {
        id: "1",
        who: &Who {
          agent: "tester".into(),
          helper_of: None,
          helper: None,
        },
        arguments: &Value::Null,
        workspace: &workspace,
        known: &|_| known.map(str::to_owned),
      };
      Text::open_if_there(&call, place)
    };
    assert!(open(&place, None).unwrap_err().contains("have not read"));
    place.outside = true;
    assert_eq!(open(&place, None), Ok(None));
    // A name is refused without a look at what is there.
    let odd = Place {
      full: place.full.with_file_name("a.txt."),
      ..place.clone()
    };
    assert!(open(&odd, None).unwrap_err().contains("ends with a dot"));
    fs::write(&odd.full, "one").unwrap();
    assert!(open(&odd, None).unwrap_err().contains("ends with a dot"));
    fs::remove_file(&odd.full).unwrap();
    assert_eq!(open(&place, Some(&hash)), Ok(Some(Text::new("one".into()))));
  }
}
