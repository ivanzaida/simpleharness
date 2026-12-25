use std::collections::HashSet;

/// In letters. A path on Windows may only have 260, and that of the project comes first.
const LONGEST: usize = 40;
const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];

/// Only of small letters and numbers in ASCII: a shell of Windows gives an agent any other letter back as another one.
pub fn of(title: &str, chat: u64) -> String {
  let small = title.to_lowercase();
  let letters: String = small
    .chars()
    .filter(|letter| letter.is_ascii() || !letter.is_alphanumeric())
    .collect();
  let mut name = String::new();
  for word in letters
    .split(|letter: char| !letter.is_ascii_alphanumeric())
    .filter(|word| !word.is_empty())
  {
    if !name.is_empty() && name.len() + 1 + word.len() > LONGEST {
      break;
    }
    if !name.is_empty() {
      name.push('-');
    }
    name.push_str(&word[..word.len().min(LONGEST)]);
  }
  if name.len() < 2 {
    return format!("chat-{chat}");
  }
  match means_something_else(&name) {
    true => format!("chat-{name}"),
    false => name,
  }
}

/// A device of Windows, the `HEAD` of git in small letters, or what git could take for the number of a commit.
fn means_something_else(name: &str) -> bool {
  let is_port = |port: &str| name.strip_prefix(port).is_some_and(|number| number.len() == 1);
  let is_number = name.len() >= 4 && name.bytes().all(|letter| letter.is_ascii_hexdigit());
  RESERVED.contains(&name) || is_port("com") || is_port("lpt") || name == "head" || is_number
}

pub struct Taken(HashSet<String>);

impl Taken {
  /// By the whole names of the branches and tags, here and on other computers. For Windows, two that differ only in their
  /// letter case are one file.
  pub fn by<'a>(references: impl IntoIterator<Item = &'a str>) -> Self {
    let names = references.into_iter().filter_map(|reference| {
      let name = reference.strip_prefix("refs/")?;
      let (kind, name) = name.split_once('/')?;
      Some(match kind {
        "remotes" => name.split_once('/')?.1.to_lowercase(),
        _ => name.to_lowercase(),
      })
    });
    Self(names.collect())
  }

  /// Git cannot have a branch `a` beside `a/b`.
  pub fn has(&self, name: &str) -> bool {
    let is_above = |taken: &String| taken.strip_prefix(name).is_some_and(|rest| rest.starts_with('/'));
    self.0.contains(name) || self.0.iter().any(is_above)
  }
}

pub fn numbered(name: &str) -> impl Iterator<Item = String> {
  let others = (2..).map(move |number: u32| format!("{name}-{number}"));
  std::iter::once(name.to_owned()).chain(others)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn worktree_name_comes_from_the_chat() {
    let long = format!("Skip duplicate imports from {}", "more ".repeat(60));
    for (title, name) in [
      ("Last CSV row missing", "last-csv-row-missing"),
      ("  Fix `parse_row`: 24:10?  ", "fix-parse-row-24-10"),
      ("/plan ..\\..\\x", "plan-x"),
      (&*long, "skip-duplicate-imports-from-more-more"),
      (&"w".repeat(300), &"w".repeat(40)),
      ("Müller’s café", "mller-s-caf"),
      ("--force", "force"),
      ("a.lock", "a-lock"),
      ("@{upstream}", "upstream"),
      ("con", "chat-con"),
      ("NUL", "chat-nul"),
      ("COM1", "chat-com1"),
      ("comma", "comma"),
      ("Head", "chat-head"),
      ("decade", "chat-decade"),
      ("???", "chat-7"),
      ("🚢🚢", "chat-7"),
      ("Почини тест", "chat-7"),
      ("", "chat-7"),
    ] {
      assert_eq!(of(title, 7), name, "{title}");
    }
  }

  #[test]
  fn worktree_name_is_none_that_is_there() {
    let taken = Taken::by([
      "refs/heads/main",
      "refs/heads/Last-CSV-row",
      "refs/heads/routes/x",
      "refs/tags/v1",
      "refs/remotes/origin/winter",
      "refs/remotes/origin/HEAD",
      "refs/stash",
    ]);
    for name in ["main", "last-csv-row", "routes", "v1", "winter"] {
      assert!(taken.has(name), "{name}");
    }
    for name in ["x", "origin", "last-csv", "last-csv-row-2", "stash"] {
      assert!(!taken.has(name), "{name}");
    }
    let free = numbered("last-csv-row").find(|name| !taken.has(name));
    assert_eq!(free.as_deref(), Some("last-csv-row-2"));
  }
}
