/// `None` if none of `words` has found a place in the text. They are not looked through for places themselves.
pub fn put_in(text: &str, words: &str) -> Option<String> {
  let (each, pieces) = (apart(words), pieces(text));
  // `$1` is the first word, as in Codex and in Claude Code before it began to count from `$0`. Whoever writes for that has a `$0`.
  let is_from_zero = |piece: &Piece| matches!(piece, Piece::Place(Place::Word(0), _));
  let first = usize::from(!pieces.iter().any(is_from_zero));
  let mut is_put_in = false;
  let filled = pieces.into_iter().flat_map(|piece| {
    let (place, name) = match piece {
      Piece::Text(text) => return ["", text],
      Piece::Place(place, name) => (place, name),
    };
    let found = match place {
      Place::All => Some(words),
      Place::Nth(number) => each.get(number).copied(),
      Place::Word(number) => each.get(number - first).copied(),
    };
    is_put_in |= found.is_some();
    found.map_or(["$", name], |found| ["", found])
  });
  let filled = filled.collect();
  is_put_in.then_some(filled)
}

enum Piece<'a> {
  Text(&'a str),
  Place(Place, &'a str),
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
  let mut pieces = Vec::new();
  let mut rest = text;
  while let Some((before, behind)) = rest.split_once('$') {
    // `$$1` and `\$1` stand for `$1`.
    let doubled = behind.strip_prefix('$').filter(|name| place(name).is_some());
    let name = doubled.unwrap_or(behind);
    let Some((place, length)) = place(name) else {
      pieces.extend([before, "$"].map(Piece::Text));
      rest = behind;
      continue;
    };
    let escaped = before.strip_suffix('\\');
    let (name, behind) = name.split_at(length);
    pieces.push(Piece::Text(escaped.unwrap_or(before)));
    match doubled.is_some() || escaped.is_some() {
      true => pieces.extend(["$", name].map(Piece::Text)),
      false => pieces.push(Piece::Place(place, name)),
    }
    rest = behind;
  }
  pieces.push(Piece::Text(rest));
  pieces
}

enum Place {
  All,
  /// `$ARGUMENTS[0]` is always the first one.
  Nth(usize),
  Word(usize),
}

/// In `$10` and `$1st` there is none.
fn place(behind: &str) -> Option<(Place, usize)> {
  const ALL: &str = "ARGUMENTS";
  let ends = |rest: &str| !rest.starts_with(|letter: char| letter.is_alphanumeric() || letter == '_');
  if let Some(rest) = behind.strip_prefix(ALL) {
    let number = rest.strip_prefix('[').and_then(|rest| rest.split_once(']'));
    let nth = number.and_then(|(digits, _)| Some((digits.parse().ok()?, digits.len())));
    return match nth {
      Some((number, digits)) => Some((Place::Nth(number), ALL.len() + digits + 2)),
      None => ends(rest).then_some((Place::All, ALL.len())),
    };
  }
  let digit = behind.chars().next()?.to_digit(10)?;
  ends(&behind[1..]).then_some((Place::Word(digit as usize), 1))
}

pub(crate) fn apart(words: &str) -> Vec<&str> {
  let mut each = Vec::new();
  let mut rest = words.trim_start();
  while let Some(first) = rest.chars().next() {
    let quoted = matches!(first, '"' | '\'').then(|| up_to(&rest[1..], first)).flatten();
    let (word, behind) = quoted.unwrap_or_else(|| {
      let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
      rest.split_at(end)
    });
    each.push(word);
    rest = behind.trim_start();
  }
  each
}

/// The mark in `"it's"` does not end it, for a letter follows.
fn up_to(text: &str, quote: char) -> Option<(&str, &str)> {
  let mut ends = text.match_indices(quote).map(|(at, _)| (&text[..at], &text[at + 1..]));
  ends.find(|(_, behind)| behind.is_empty() || behind.starts_with(char::is_whitespace))
}

/// Claude Code runs what stands in `` !`...` `` and in a block that begins with ```` ```! ````, and puts the output there.
pub fn has_commands(text: &str) -> bool {
  text.lines().any(|line| {
    let mut marks = line.match_indices("!`");
    let is_command = |at: usize| {
      let is_free = line[..at].chars().next_back().is_none_or(char::is_whitespace);
      is_free && line[at + 2..].contains('`')
    };
    line.trim_start().starts_with("```!") || marks.any(|(at, _)| is_command(at))
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn skill_has_the_words_where_it_has_a_place_for_them() {
    let filled = |text: &str, words: &str| put_in(text, words);
    let is = |text: &str| Some(text.to_owned());
    for (text, words, expected) in [
      ("Fix $ARGUMENTS now.", "the last row", is("Fix the last row now.")),
      ("$ARGUMENTS, $ARGUMENTS", "a\nb", is("a\nb, a\nb")),
      ("$1 to $2, $3", "a b", is("a to b, $3")),
      (
        "$1|$2",
        "\"two words\" 'and three more'",
        is("two words|and three more"),
      ),
      ("$1|$2|$3", "it's \"it's\" \"open", is("it's|it's|\"open")),
      (
        "$1|$2",
        "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{1f6a2}",
        is("\u{645}\u{631}\u{62d}\u{628}\u{627}|\u{1f6a2}"),
      ),
      ("a$1", "b", is("ab")),
      ("$1", "$2 $1 $ARGUMENTS", is("$2")),
      ("$ARGUMENTS", "$1 b", is("$1 b")),
      ("$10 $1st $1_ $ARGUMENTSX $1", "a", is("$10 $1st $1_ $ARGUMENTSX a")),
      ("$$1 \\$1 $$ $ $1", "a", is("$1 $1 $$ $ a")),
      ("$$ARGUMENTS $1", "a", is("$ARGUMENTS a")),
      ("$0 $1 $2", "a b", is("a b $2")),
      ("Print \\$0, then open $1.", "a b", is("Print $0, then open a.")),
      ("Print $$0, then open $1.", "a", is("Print $0, then open a.")),
      ("\\$0 $$0 $0 $1", "a b", is("$0 $0 a b")),
      ("\\$0 $$0", "a", None),
      ("$ARGUMENTS[0] $ARGUMENTS[1] $1", "a b", is("a b a")),
      ("$ARGUMENTS[7] $ARGUMENTS[x]", "a b", is("$ARGUMENTS[7] a b[x]")),
      ("That costs $5.", "a b", None),
      ("Nothing here.", "a b", None),
      ("$$1 $10", "a b", None),
      ("Fix $ARGUMENTS.", "", is("Fix .")),
      ("Fix $1.", "", None),
      ("$", "a", None),
      ("\u{fc}$1\u{fc} $1", "a", is("\u{fc}$1\u{fc} a")),
    ] {
      assert_eq!(filled(text, words), expected, "{text:?} with {words:?}");
    }
  }

  #[test]
  fn skill_shows_whether_it_wants_to_run_something() {
    for (text, has) in [
      ("Now: !`git status`", true),
      ("!`git status`", true),
      ("\n  ```!\ngit status\n```", true),
      ("Say `!` or `hello!`.", false),
      ("Do it!`now` please", false),
      ("!`open", false),
      ("```sh\ngit status\n```", false),
      ("", false),
    ] {
      assert_eq!(has_commands(text), has, "{text:?}");
    }
  }
}
