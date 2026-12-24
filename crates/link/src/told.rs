use std::collections::BTreeMap;
use std::fmt::{self, Write};
use std::io;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

pub const ENGLISH: &str = include_str!("../i18n/en.json");

static TEXTS: LazyLock<Json> = LazyLock::new(|| serde_json::from_str(ENGLISH).expect("a test reads this file as JSON"));

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
  /// Empty for the words of somebody else, and for what was saved before there were keys.
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub key: String,
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  pub values: BTreeMap<String, Value>,
  pub sentence: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
  /// The window writes it as its language does, `1,234`. So the number of an error, of a version or of pixels is a text.
  Number(u64),
  Text(String),
  Told(Told),
}

#[macro_export]
macro_rules! told {
  (@value $name:ident) => {
    $crate::told::Value::from($name)
  };
  (@value $name:ident $value:expr) => {
    $crate::told::Value::from($value)
  };
  ($key:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
    $crate::told::Told::new($key, [$((stringify!($name), $crate::told!(@value $name $($value)?))),*])
  };
}

impl Told {
  pub fn new<const PLACES: usize>(key: &str, values: [(&str, Value); PLACES]) -> Self {
    let values = BTreeMap::from(values.map(|(name, value)| (name.to_owned(), value)));
    Self {
      sentence: filled(english(key, &values).unwrap_or(key), &values),
      key: key.to_owned(),
      values,
    }
  }

  pub fn said(words: impl Into<String>) -> Self {
    Self {
      sentence: words.into(),
      ..Self::default()
    }
  }

  /// A text that can also stand within another one begins small and has no full stop, and one that ends with somebody's
  /// words may have none. The values and the text of the key stay as they are.
  pub fn whole(mut self) -> Self {
    let mut letters = self.sentence.chars();
    let first: String = letters.next().into_iter().flat_map(char::to_uppercase).collect();
    let end = if self.sentence.ends_with(['.', '!', '?']) {
      ""
    } else {
      "."
    };
    self.sentence = format!("{first}{}{end}", letters.as_str());
    self
  }

  /// What is hidden or cut in the sentence has to be so in every value as well.
  pub fn each(self, change: &dyn Fn(&str) -> String) -> Self {
    let values = self.values.into_iter().map(|(name, value)| {
      let value = match value {
        Value::Number(number) => Value::Number(number),
        Value::Text(text) => Value::Text(change(&text)),
        Value::Told(told) => Value::Told(told.each(change)),
      };
      (name, value)
    });
    Self {
      key: self.key,
      values: values.collect(),
      sentence: change(&self.sentence),
    }
  }
}

fn english(key: &str, values: &BTreeMap<String, Value>) -> Option<&'static str> {
  let text = key.split('.').try_fold(&*TEXTS, |texts, name| texts.get(name))?;
  let form = match values.get("count") {
    Some(Value::Number(1)) => "one",
    _ => "other",
  };
  text.as_str().or_else(|| text.get(form)?.as_str())
}

/// What stands in a value is never taken for a place.
fn filled(text: &str, values: &BTreeMap<String, Value>) -> String {
  let mut filled = String::new();
  let mut rest = text;
  while let Some((before, after)) = rest.split_once("{{") {
    let Some((name, after)) = after.split_once("}}") else {
      break;
    };
    filled.push_str(before);
    if let Some(value) = values.get(name) {
      let _ = write!(filled, "{value}");
    }
    rest = after;
  }
  filled + rest
}

impl fmt::Display for Told {
  fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
    f.write_str(&self.sentence)
  }
}

impl std::error::Error for Told {}

impl fmt::Display for Value {
  fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
    match self {
      Self::Number(number) => number.fmt(f),
      Self::Text(text) => f.write_str(text),
      Self::Told(told) => told.fmt(f),
    }
  }
}

impl From<u64> for Value {
  fn from(number: u64) -> Self {
    Self::Number(number)
  }
}

impl From<usize> for Value {
  fn from(number: usize) -> Self {
    Self::Number(number as u64)
  }
}

impl From<String> for Value {
  fn from(text: String) -> Self {
    Self::Text(text)
  }
}

impl From<&String> for Value {
  fn from(text: &String) -> Self {
    Self::Text(text.clone())
  }
}

impl From<&str> for Value {
  fn from(text: &str) -> Self {
    Self::Text(text.to_owned())
  }
}

impl From<Told> for Value {
  fn from(told: Told) -> Self {
    Self::Told(told)
  }
}

impl From<&Told> for Value {
  fn from(told: &Told) -> Self {
    Self::Told(told.clone())
  }
}

impl From<&io::Error> for Value {
  fn from(error: &io::Error) -> Self {
    let told = error.get_ref().and_then(|error| error.downcast_ref::<Told>());
    if let Some(told) = told {
      return Self::Told(told.clone());
    }
    let whole = error.to_string();
    let text = without_number(&whole);
    if text != whole {
      tracing::info!(error = whole, "the number of an error was left out of a sentence");
    }
    Self::Text(text)
  }
}

/// `Access is denied. (os error 5)` stands within our sentences as `Access is denied`.
pub fn without_number(text: &str) -> String {
  let Some((before, number)) = text.split_once(" (os error ") else {
    return text.trim_end_matches('.').to_owned();
  };
  let after = number.split_once(')').map_or("", |(_, after)| after);
  format!("{}{after}", before.trim_end_matches('.'))
}
