use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use serde_path_to_error::Segment;

use super::log::hash;
use super::path::{self, Place, is_nothing_there, shortened};
use super::replacement::changed;
use super::tool::Call;

pub const LARGEST_FILE: u64 = 128 * 1024 * 1024;

pub fn arguments<'a, A: Deserialize<'a>>(given: &'a Value) -> Result<A, String> {
  // serde would also fill the fields from a list, one after the other.
  if !given.is_object() {
    return Err(
      "The arguments have to be a JSON object with the fields that the tool describes. Either these were something \
       else, or they were not valid JSON. Nothing was done; call the tool again."
        .into(),
    );
  }
  serde_path_to_error::deserialize(given).map_err(|error| {
    let mut said = wrong(given, &error);
    // A name that the model made up can be long. What is wrong is said before and after it.
    if said.len() > 300 {
      let (begin, end) = (said.floor_char_boundary(200), said.ceil_char_boundary(said.len() - 60));
      said.replace_range(begin..end, " ... ");
    }
    format!("The arguments are wrong: {said}. Correct them and call the tool again.")
  })
}

/// serde names the argument only if it is missing or unknown, and says the rest in the words of Rust.
fn wrong(given: &Value, error: &serde_path_to_error::Error<serde_json::Error>) -> String {
  let said = error.inner().to_string();
  let (mut name, mut within, mut value) = (String::new(), String::new(), given);
  for segment in error.path() {
    let next = match segment {
      Segment::Seq { index } => (format!("{name}[{index}]"), &value[index]),
      Segment::Map { key } if name.is_empty() => (key.clone(), &value[key]),
      Segment::Map { key } => (format!("{name}.{key}"), &value[key]),
      Segment::Enum { .. } | Segment::Unknown => continue,
    };
    within = std::mem::replace(&mut name, next.0);
    value = next.1;
  }
  let inside = |of: &str| match of {
    "" => String::new(),
    of => format!(" in `{of}`"),
  };
  if said.starts_with("missing field") {
    return said + &inside(&name);
  }
  let Some((problem, expected)) = said.rsplit_once(", expected ") else {
    // A type that has words of its own for the model.
    return said;
  };
  if problem.starts_with("unknown field") {
    return format!("{problem}{}, expected {expected}", inside(&within));
  }
  if problem.starts_with("unknown variant") {
    return format!("`{name}` has to be {expected}");
  }
  let mut expected = match expected {
    "a boolean" => "`true` or `false`",
    "u32" if value.is_u64() => "4294967295 or less",
    "u32" | "u64" | "usize" => "a whole number, 0 or more",
    "a nonzero usize" => "a whole number, 1 or more",
    "a sequence" => "a list",
    "a map" => "an object",
    // One of several words, which serde would take out of an object too.
    "string or map" | "map with a single key" | "unit" => "a string",
    // serde would fill the fields from a list, and counts them.
    "fewer elements in array" => "an object",
    object if object.starts_with("struct ") => "an object",
    other => other,
  };
  let got = match value {
    Value::String(_) => "a string".into(),
    Value::Array(_) => "a list".into(),
    Value::Object(_) => "an object".into(),
    short => short.to_string(),
  };
  if value.is_i64() || value.is_u64() {
    expected = expected.trim_start_matches("a whole number, ");
  }
  format!("`{name}` has to be {expected}, not {got}")
}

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

  pub fn to_write(shown: &str, whole: String) -> Result<Self, String> {
    let shown = shortened(shown);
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

  pub fn open_known(call: &Call, place: &Place) -> Result<Self, String> {
    if call.script.is_some() {
      return Self::open(place);
    }
    let shown = &shortened(&place.shown);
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

  /// Also `None` for a place outside that this agent has not seen. If something is there, the allowed call is refused.
  pub fn open_if_there(call: &Call, place: &Place) -> Result<Option<Self>, String> {
    let there = place.full.try_exists();
    let is_new = there.map_or_else(|error| is_nothing_there(&error), |is_there| !is_there);
    if is_new || place.outside && call.known(place).is_none() {
      can_be_new(place)?;
      return Ok(None);
    }
    Self::open_known(call, place).map(Some)
  }

  pub fn open(place: &Place) -> Result<Self, String> {
    let shown = &shortened(&place.shown);
    let unreadable = |error: io::Error| match is_nothing_there(&error) {
      true => format!("There is no file `{shown}`. Check the path; it begins at the workspace."),
      false => format!("`{shown}` cannot be read: {error}."),
    };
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

  pub fn body(&self) -> &str {
    self.whole.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&self.whole)
  }

  pub fn with_body(&self, body: &str) -> String {
    let mark = &self.whole[..self.whole.len() - self.body().len()];
    [mark, body].concat()
  }

  pub fn line_end(&self) -> Option<&'static str> {
    let all = self.whole.matches('\n').count();
    let crlf = self.whole.matches("\r\n").count();
    (all > 0).then_some(if crlf * 2 > all { "\r\n" } else { "\n" })
  }
}

/// A character that is cut at the end is left out.
pub(crate) fn utf_8(bytes: &[u8]) -> Option<&str> {
  let text = match str::from_utf8(bytes) {
    Ok(text) => text,
    Err(error) if error.error_len().is_none() => str::from_utf8(&bytes[..error.valid_up_to()]).ok()?,
    Err(_) => return None,
  };
  (!text.contains('\0')).then_some(text)
}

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

/// Windows cuts dots and spaces from the end of a name, but not behind `\\?\`, and hardly any other program can open or
/// delete what is made there.
fn can_be_new(place: &Place) -> Result<(), String> {
  // Outside, only what the name says may be told, and not what is there.
  let new = |path: &Path| place.outside || !path.exists();
  // The names first: to ask the disk for each of a thousand folders takes 20 ms, and one patch can have hundreds.
  let names = place
    .full
    .ancestors()
    .filter_map(|path| Some((path, path.file_name()?.to_string_lossy())));
  let mut bad = names.filter(|(_, name)| name.ends_with(['.', ' ']));
  match bad.find(|(path, _)| new(path)).map(|(_, name)| name) {
    None => Ok(()),
    Some(name) => Err(format!(
      "`{}` cannot be made: the name `{}` ends with a dot or a space, and other programs could neither open nor delete \
       it. Take a name without that. Nothing was changed.",
      shortened(&place.shown),
      shortened(&name)
    )),
  }
}

#[cfg(test)]
mod tests {
  use std::num::NonZeroUsize;

  use serde_json::{Map, json};

  use super::*;
  use crate::question::Who;
  use crate::tools::path::Workspace;
  use crate::tools::steered::Steered;
  use crate::tools::tool::Actions;

  #[derive(Debug, Deserialize)]
  #[serde(deny_unknown_fields)]
  #[expect(dead_code, reason = "it is only read into")]
  struct Given {
    name: Option<String>,
    at: Option<NonZeroUsize>,
    task: Option<u32>,
    wait: Option<u64>,
    how: Option<How>,
    all: Option<bool>,
    more: Option<Map<String, Value>>,
    #[serde(default)]
    parts: Vec<Part>,
  }

  #[derive(Debug, Deserialize)]
  #[serde(deny_unknown_fields)]
  #[expect(dead_code, reason = "it is only read into")]
  struct Part {
    label: String,
    about: Option<String>,
  }

  #[derive(Debug, Deserialize)]
  #[serde(rename_all = "snake_case")]
  enum How {
    Slowly,
    AtOnce,
  }

  #[test]
  fn text_of_a_refusal_says_which_argument_is_wrong_and_what_it_has_to_be() {
    for (given, said) in [
      (json!({"at": 0}), "`at` has to be 1 or more, not 0"),
      (json!({"at": -3}), "`at` has to be 1 or more, not -3"),
      (json!({"at": 1.5}), "`at` has to be a whole number, 1 or more, not 1.5"),
      (
        json!({"at": "5"}),
        "`at` has to be a whole number, 1 or more, not a string",
      ),
      (json!({"wait": -1}), "`wait` has to be 0 or more, not -1"),
      (
        json!({"task": 5_000_000_000_u64}),
        "`task` has to be 4294967295 or less, not 5000000000",
      ),
      (
        json!({"task": [1]}),
        "`task` has to be a whole number, 0 or more, not a list",
      ),
      (json!({"name": 5}), "`name` has to be a string, not 5"),
      (
        json!({"all": "true"}),
        "`all` has to be `true` or `false`, not a string",
      ),
      (json!({"more": "{}"}), "`more` has to be an object, not a string"),
      (json!({"how": "fast"}), "`how` has to be `slowly` or `at_once`"),
      (json!({"how": 1}), "`how` has to be a string, not 1"),
      (json!({"how": {}}), "`how` has to be a string, not an object"),
      (json!({"how": {"slowly": 1}}), "`how` has to be a string, not an object"),
      (json!({"parts": null}), "`parts` has to be a list, not null"),
      (json!({"parts": "[]"}), "`parts` has to be a list, not a string"),
      (
        json!({"parts": [{"label": "a"}, "b"]}),
        "`parts[1]` has to be an object, not a string",
      ),
      (
        json!({"parts": [["a", "b", "c"]]}),
        "`parts[0]` has to be an object, not a list",
      ),
      (
        json!({"parts": [{"label": null}]}),
        "`parts[0].label` has to be a string, not null",
      ),
      (
        json!({"parts": [{"about": "a"}]}),
        "missing field `label` in `parts[0]`",
      ),
      (
        json!({"parts": [{"why": 1}]}),
        "unknown field `why` in `parts[0]`, expected `label` or `about`",
      ),
      (
        json!({"offset": 1}),
        "unknown field `offset`, expected one of `name`, `at`, `task`, `wait`, `how`, `all`, `more`, `parts`",
      ),
    ] {
      let whole = format!("The arguments are wrong: {said}. Correct them and call the tool again.");
      assert_eq!(arguments::<Given>(&given).unwrap_err(), whole);
    }
    let long = "a, expected a boolean ".repeat(100);
    for given in [json!({"all": long}), json!({"how": long}), json!({long.clone(): 1})] {
      let said = arguments::<Given>(&given).unwrap_err();
      assert!(said.len() < 400, "{said}");
    }
  }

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
          script: None,
        },
        arguments: &Value::Null,
        workspace: &workspace,
        actions: &Actions::default(),
        known: &|_| known.map(str::to_owned),
        account: None,
        given_up: &tokio_util::sync::CancellationToken::new(),
        asked_at: &std::sync::OnceLock::new(),
        script: None,
        steered: &Steered::default(),
      };
      Text::open_if_there(&call, place)
    };
    assert!(open(&place, None).unwrap_err().contains("have not read"));
    place.outside = true;
    assert_eq!(open(&place, None), Ok(None));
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
