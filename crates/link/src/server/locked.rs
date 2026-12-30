use std::convert::Infallible;

use url::{ParseError, Url};

use super::ServerPlace;

/// It stays as it is in a path, in a query and in a line for a shell.
const BEGINS: &str = "(locked:";
const ENDS: char = ')';
const KEYS: &str = "server/";

pub fn mark(name: &str) -> String {
  format!("{BEGINS}{}{ENDS}", name.strip_prefix(KEYS).unwrap_or(name))
}

pub fn has_mark(text: &str) -> bool {
  next_mark(text).is_some()
}

fn next_mark(text: &str) -> Option<(&str, &str, &str)> {
  let mut from = 0;
  while let Some(at) = text[from..].find(BEGINS).map(|at| from + at) {
    from = at + BEGINS.len();
    let is_name =
      |name: &str| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if let Some((name, after)) = text[from..].split_once(ENDS)
      && is_name(name)
    {
      return Some((&text[..at], name, after));
    }
  }
  None
}

pub fn exchange_marks<E>(text: &str, mut with: impl FnMut(&str) -> Result<String, E>) -> Result<String, E> {
  let (mut exchanged, mut rest) = (String::new(), text);
  while let Some((before, name, after)) = next_mark(rest) {
    exchanged += before;
    exchanged += &with(&format!("{KEYS}{name}"))?;
    rest = after;
  }
  Ok(exchanged + rest)
}

impl ServerPlace {
  /// By their names in the store of keys.
  pub fn marked(&self) -> Vec<String> {
    let mut names = Vec::new();
    let collect = |name: &str| {
      names.push(name.to_owned());
      Ok::<_, Infallible>(String::new())
    };
    let _ = self.each_text(collect);
    names
  }

  pub fn exchange_marks<E>(&mut self, mut with: impl FnMut(&str) -> Result<String, E>) -> Result<(), E>
  where
    E: From<ParseError>,
  {
    match self {
      Self::Web { url, .. } if has_mark(url.as_str()) => *url = Url::parse(&exchange_marks(url.as_str(), with)?)?,
      Self::Web { .. } => {}
      Self::Program { arguments, .. } => {
        for argument in arguments {
          *argument = exchange_marks(argument, &mut with)?;
        }
      }
    }
    Ok(())
  }

  fn each_text<E>(&self, mut with: impl FnMut(&str) -> Result<String, E>) -> Result<(), E> {
    match self {
      Self::Web { url, .. } => exchange_marks(url.as_str(), with).map(drop),
      Self::Program { arguments, .. } => arguments
        .iter()
        .try_for_each(|argument| exchange_marks(argument, &mut with).map(drop)),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[derive(Debug, PartialEq)]
  struct Gone;

  impl From<ParseError> for Gone {
    fn from(_: ParseError) -> Self {
      Self
    }
  }

  #[test]
  fn marks_stay_as_they_are_in_an_address() {
    let mark = mark("server/0f-a");
    let url = format!("https://a.example/s/{mark}/mcp?key={mark}&b=1#{mark}");
    let mut place = ServerPlace::Web {
      url: url.parse().unwrap(),
      headers: Vec::new(),
      client: None,
    };
    assert_eq!(place.marked(), ["server/0f-a"; 3]);
    place.exchange_marks(|_| Ok::<_, Gone>("a%20b".into())).unwrap();
    let ServerPlace::Web { url, .. } = &place else { panic!() };
    assert_eq!(url.as_str(), "https://a.example/s/a%20b/mcp?key=a%20b&b=1#a%20b");
    assert_eq!(place.marked(), Vec::<String>::new());
  }

  #[test]
  fn only_whole_marks_are_marks() {
    for text in [
      "(locked:)",
      "(locked:a",
      "(locked:a b)",
      "locked:a",
      "(locked:server/a)",
    ] {
      assert!(!has_mark(text), "{text}");
    }
    let doubled = |name: &str| Ok::<_, Gone>(format!("<{name}>"));
    assert_eq!(
      exchange_marks("(locked:(locked:a)-(locked:b)", doubled).unwrap(),
      "(locked:<server/a>-<server/b>"
    );
    assert_eq!(exchange_marks("(locked:a)", |_| Err(Gone)), Err(Gone));
  }
}
