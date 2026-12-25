use std::ops::Range;

use super::named::Word;

pub const SIGN: char = '/';
/// No name has so many letters, and with 2 MB behind the sign nobody has to look at all of them.
const LONGEST: usize = 512;

pub fn begins_at(text: &str) -> Option<usize> {
  let at = text.len() - text.trim_start().len();
  text[at..].starts_with(SIGN).then_some(at)
}

pub fn name_at(text: &str, caret: usize, stood_behind_the_sign: Option<usize>) -> Option<Word> {
  let at = begins_at(text)?;
  let begun = at + SIGN.len_utf8();
  let end = match stood_behind_the_sign {
    Some(behind) => text.len().checked_sub(behind)?,
    None => {
      let end = text[begun..].find(char::is_whitespace);
      end.map_or(text.len(), |end| begun + end)
    }
  };
  let letters = text.get(begun..caret).filter(|_| caret <= end)?;
  let is_name = letters.len() <= LONGEST && !letters.contains(char::is_whitespace);
  is_name.then(|| Word {
    with_sign: at..end,
    letters: letters.to_owned(),
  })
}

pub fn written(text: &str, name: &str) -> Option<Range<usize>> {
  let at = begins_at(text)?;
  let begun = at + SIGN.len_utf8();
  let mut typed = text[begun..].char_indices();
  let is_same = |letter: char| {
    let own = typed.next();
    own.is_some_and(|(_, own)| own.to_lowercase().eq(letter.to_lowercase()))
  };
  if name.is_empty() || !name.chars().all(is_same) {
    return None;
  }
  let end = begun + typed.offset();
  let is_whole = text[end..].chars().next().is_none_or(char::is_whitespace);
  is_whole.then_some(at..end)
}

/// The same name can have been written anew in its place, and then the texts alone do not tell it.
pub fn is_left_alone(name: &str, before: &str, in_place_of: &Range<usize>, after: &str) -> bool {
  let (Some(was), Some(is)) = (written(before, name), written(after, name)) else {
    return false;
  };
  let is_behind = in_place_of.start >= was.end;
  let is_ahead = in_place_of.end <= was.start && before.len() - was.start == after.len() - is.start;
  is_behind || is_ahead
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn slash_begins_a_command_only_as_the_first_sign() {
    for (text, begun) in [
      ("/plan", Some(0)),
      ("\n  /plan", Some(3)),
      ("a /plan", None),
      ("a\n/plan", None),
      ("", None),
      ("\u{ff0f}plan", None),
    ] {
      assert_eq!(begins_at(text), begun, "{text:?}");
    }
  }

  #[test]
  fn slash_has_the_letters_up_to_the_caret() {
    for (text, caret, behind, found) in [
      ("/", 1, None, Some((0..1, ""))),
      ("/plan it", 3, None, Some((0..5, "pl"))),
      ("/plan it", 5, None, Some((0..5, "plan"))),
      ("/plan it", 6, None, None),
      ("/plan", 0, None, None),
      (" /pl", 4, None, Some((1..4, "pl"))),
      ("/plSkip it", 3, Some(7), Some((0..3, "pl"))),
      ("/plSkip it", 5, Some(7), None),
      ("/pl Skip it", 4, Some(7), None),
      ("/ä", 2, None, None),
      ("/", 1, Some(9), None),
    ] {
      let word = name_at(text, caret, behind);
      let found = found.map(|(with_sign, letters): (Range<usize>, &str)| Word {
        with_sign,
        letters: letters.to_owned(),
      });
      assert_eq!(word, found, "{text:?} at {caret}, {behind:?}");
    }
    let long = format!("/{}", "a".repeat(2 * 1024 * 1024));
    assert_eq!(name_at(&long, long.len(), None), None);
  }

  #[test]
  fn slash_finds_a_name_whole_and_whatever_its_capitals() {
    for (text, name, found) in [
      ("/plan", "plan", Some(0..5)),
      (" /Plan it", "plan", Some(1..6)),
      ("/plan\nit", "plan", Some(0..5)),
      ("/planet", "plan", None),
      ("/pla", "plan", None),
      ("/plan/b", "plan", None),
      ("plan", "plan", None),
      ("/", "", None),
      ("/my skill v2", "my skill", Some(0..9)),
      ("/ÜBER it", "über", Some(0..6)),
    ] {
      assert_eq!(written(text, name), found, "{text:?}");
    }
  }

  #[test]
  fn slash_name_is_left_alone_only_by_what_does_not_touch_it() {
    for (before, in_place_of, after, is_left_alone) in [
      ("/plan ", 6..6, "/plan it", true),
      ("/plan it", 5..8, "/plan", true),
      ("/plan", 5..5, "/plan\nit", true),
      ("/plan", 0..0, "\n /plan", true),
      ("  /plan", 0..2, "/plan", true),
      ("/plan ", 0..6, "/", false),
      ("/plan ", 0..6, "/plan a bridge", false),
      ("/plan ", 1..5, "/plan ", false),
      ("/plan", 4..5, "/pla", false),
      ("/plan", 5..5, "/planet", false),
      ("/plan a", 0..0, "/plan b /plan a", false),
      ("/plan", 0..0, "a/plan", false),
      ("/pla", 4..4, "/plan", false),
    ] {
      let is = super::is_left_alone("plan", before, &in_place_of, after);
      assert_eq!(is, is_left_alone, "{before:?} at {in_place_of:?} to {after:?}");
    }
  }
}
