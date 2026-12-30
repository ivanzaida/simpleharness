use std::sync::Arc;

use lurq_browser::{At, End, Level, Listening, WebPage, What};

use super::{cut, is_its_icon};
use crate::web::agent::hands::Hands;

pub type Listens = Listening;

/// The journal is there in any case, for the page tells by it that it came.
#[must_use = "it holds only as long as this is kept"]
pub fn are_heard(page: &WebPage, hands: &Arc<Hands>) -> Listens {
  let hands = hands.clone();
  page.journal().listen(move |entry| {
    if hands.shown().is_shared.get_untracked()
      && let Some(text) = complaint(&entry.what)
    {
      hands.complains(&text);
    }
  })
}

pub fn begins(_page: &WebPage) {}

fn complaint(what: &What) -> Option<String> {
  match what {
    What::Console {
      level: Level::Error,
      text,
      ..
    } => Some(text.clone()),
    What::Error { text, at } => {
      let first = text.lines().next().unwrap_or_default();
      Some(format!(
        "Uncaught: {first}{}",
        at.as_ref().map(place).unwrap_or_default()
      ))
    }
    What::Notice {
      level: Level::Error,
      text,
      address,
    } => did_not_load(address.as_deref().unwrap_or_default(), text),
    What::Request {
      address,
      end: End::Answered { status, .. },
      ..
    } if *status >= 400 => did_not_load(address, &format!("the server responded with a status of {status}")),
    _ => None,
  }
}

fn did_not_load(address: &str, why: &str) -> Option<String> {
  match address {
    "" => Some(why.to_owned()),
    address if is_its_icon(address) => None,
    address => Some(format!("{why} ({})", cut(address))),
  }
}

fn place(At { address, line, .. }: &At) -> String {
  match &**address {
    "" => String::new(),
    address => format!(" ({}:{line})", cut(address)),
  }
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use super::*;

  fn answered(address: &str, status: u16) -> What {
    What::Request {
      method: "GET".into(),
      address: address.into(),
      kind: "Fetch".into(),
      took: Duration::ZERO,
      end: End::Answered {
        status,
        from_cache: false,
        bytes: None,
      },
    }
  }

  #[test]
  fn browser_complaints_of_webkit_say_what_and_where() {
    let thrown = What::Error {
      text: "TypeError: no\nat once".into(),
      at: Some(At {
        address: "http://ferries.example/a.js".into(),
        line: 7,
        column: 1,
      }),
    };
    let said = complaint(&thrown);
    assert_eq!(
      said.as_deref(),
      Some("Uncaught: TypeError: no (http://ferries.example/a.js:7)")
    );
    let missing = complaint(&answered("http://ferries.example/rows", 404));
    assert_eq!(
      missing.as_deref(),
      Some("the server responded with a status of 404 (http://ferries.example/rows)")
    );
    assert_eq!(complaint(&answered("http://ferries.example/favicon.ico", 404)), None);
    assert_eq!(complaint(&answered("http://ferries.example/rows", 200)), None);
  }
}
