//! The crate that walks makes regular expressions of the lines, and those of a hostile project grow to gigabytes.
//! Unlike git, a slash parts two names in brackets as well, `[A]` means `A` and `a`, and `**\/` is the same as `**/`.

use std::cell::Cell;

use tokio_util::sync::CancellationToken;

pub struct Rule {
  pattern: Pattern,
  pub ignores: bool,
  only_folders: bool,
}

enum Pattern {
  Plain { text: Box<[u8]>, is_way: bool },
  Name(Row<Letter>),
  Way(Row<Row<Letter>>),
}

/// `None` is a `*` or a `**`: any number of them. No `None` follows another.
type Row<T> = Box<[Option<T>]>;

enum Letter {
  Itself(u8),
  Any,
  Of(Box<Letters>),
}

pub struct Way<'a> {
  names: &'a [&'a [u8]],
  whole: Vec<u8>,
  is_folder: bool,
  compared: Cell<usize>,
  stop: &'a CancellationToken,
}

impl<'a> Way<'a> {
  /// Once it is stopped, what a line says about it no longer counts.
  pub fn new(names: &'a [&'a [u8]], is_folder: bool, stop: &'a CancellationToken) -> Self {
    Self {
      names,
      whole: names.join(&b'/'),
      is_folder,
      compared: Cell::new(0),
      stop,
    }
  }

  /// It can be asked a million times, so a stop has to reach it. To look for one takes a lock that all threads share.
  fn is_name(&self, pattern: &Row<Letter>, name: &[u8]) -> bool {
    let compared = self.compared.get();
    if compared.is_multiple_of(1000) && self.stop.is_cancelled() {
      return false;
    }
    self.compared.set(compared + 1);
    is_row(pattern, name, Letter::means)
  }
}

impl Rule {
  /// The line has to come without its end.
  pub fn new(line: &[u8]) -> Option<Self> {
    if line.starts_with(b"#") {
      return None;
    }
    let line = without_spaces(line);
    let brought_back = line.strip_prefix(b"!");
    let line = brought_back.unwrap_or(line);
    let folders = line.strip_suffix(b"/");
    let line = folders.unwrap_or(line);
    let pattern = line.strip_prefix(b"/").unwrap_or(line);
    // `\/` is a slash as well.
    let is_kept = |at: &usize| !pattern[*at..].starts_with(br"\/");
    let text: Box<[u8]> = (0..pattern.len()).filter(is_kept).map(|at| pattern[at]).collect();
    if text.is_empty() {
      return None;
    }
    let is_way = line.contains(&b'/');
    let pattern = if !text.iter().any(|letter| b"*?[\\".contains(letter)) {
      Pattern::Plain { text, is_way }
    } else if is_way {
      Pattern::Way(way(&text)?)
    } else {
      Pattern::Name(name(&text)?)
    };
    Some(Self {
      pattern,
      ignores: brought_back.is_none(),
      only_folders: folders.is_some(),
    })
  }

  pub fn means(&self, way: &Way) -> bool {
    if self.only_folders && !way.is_folder {
      return false;
    }
    let Some(name) = way.names.last() else {
      return false;
    };
    match &self.pattern {
      Pattern::Plain { text, is_way: true } => text.eq_ignore_ascii_case(&way.whole),
      Pattern::Plain { text, .. } => text.eq_ignore_ascii_case(name),
      Pattern::Name(pattern) => way.is_name(pattern, name),
      Pattern::Way(pattern) => is_row(pattern, way.names, |pattern, name| way.is_name(pattern, name)),
    }
  }
}

/// One behind a `\` stays.
fn without_spaces(line: &[u8]) -> &[u8] {
  let (mut at, mut end) = (0, 0);
  while let Some(letter) = line.get(at) {
    at += if *letter == b'\\' { 2 } else { 1 };
    if *letter != b' ' {
      end = at.min(line.len());
    }
  }
  &line[..end]
}

/// However long the pattern is, none of them is compared more often than there are of them.
fn is_row<P, T>(pattern: &[Option<P>], all: &[T], means: impl Fn(&P, &T) -> bool) -> bool {
  // No two in a row stand for any number, so here more are wanted than there are.
  if pattern.len() > 2 * all.len() + 1 {
    return false;
  }
  let mut pieces = pattern.split(Option::is_none);
  let is_piece = |piece: &[Option<P>], some: &[T]| {
    let mut pairs = piece.iter().flatten().zip(some);
    pairs.all(|(one, other)| means(one, other))
  };
  // A piece in the middle is taken where it comes first, for from a later place on even less would be left.
  let first = pieces.next().unwrap_or_default();
  let Some((beginning, rest)) = all.split_at_checked(first.len()) else {
    return false;
  };
  if !is_piece(first, beginning) {
    return false;
  }
  let Some(last) = pieces.next_back() else {
    return rest.is_empty();
  };
  let Some(between) = rest.len().checked_sub(last.len()) else {
    return false;
  };
  let (mut rest, end) = rest.split_at(between);
  is_piece(last, end)
    && pieces.all(|piece| {
      let found = rest.windows(piece.len()).position(|some| is_piece(piece, some));
      rest = found.map_or(&[], |at| &rest[at + piece.len()..]);
      found.is_some()
    })
}

fn way(pattern: &[u8]) -> Option<Row<Row<Letter>>> {
  let is_any = |part: &[u8]| part.len() > 1 && part.iter().all(|letter| *letter == b'*');
  let parts = pattern.split(|letter| *letter == b'/');
  let parts = parts.map(|part| if is_any(part) { Some(None) } else { name(part).map(Some) });
  let mut parts = parts.collect::<Option<Vec<_>>>()?;
  if let Some(None) = parts.last() {
    // At the end `**` means what is in the folder, and not the folder itself.
    parts.push(Some(row(vec![None])));
  }
  Some(row(parts))
}

/// `None` if something in it is wrong, for then the whole line means nothing.
fn name(mut pattern: &[u8]) -> Option<Row<Letter>> {
  let mut letters = Vec::new();
  while let Some((first, following)) = pattern.split_first() {
    let letter;
    (letter, pattern) = match first {
      b'*' => (None, following),
      b'?' => (Some(Letter::Any), following),
      b'[' => {
        let (letters, following) = brackets(following)?;
        (Some(Letter::Of(letters.into())), following)
      }
      _ => {
        let (letter, following) = own_letter(pattern)?;
        (Some(Letter::Itself(letter)), following)
      }
    };
    letters.push(letter);
  }
  Some(row(letters))
}

fn row<T>(mut all: Vec<Option<T>>) -> Row<T> {
  all.dedup_by(|one, before| one.is_none() && before.is_none());
  all.into()
}

fn own_letter(pattern: &[u8]) -> Option<(u8, &[u8])> {
  let pattern = pattern.strip_prefix(b"\\").unwrap_or(pattern);
  let (letter, rest) = pattern.split_first()?;
  Some((*letter, rest))
}

/// What is given begins behind the `[`.
fn brackets(pattern: &[u8]) -> Option<(Letters, &[u8])> {
  let others = pattern.strip_prefix(b"!").or(pattern.strip_prefix(b"^"));
  let mut rest = others.unwrap_or(pattern);
  let mut letters = Letters([0; 2]);
  let mut is_first = true;
  // What is left at the next `]` without a `:` before it. No `[:` until there begins a name, and there can be 80,000.
  let mut nameless = usize::MAX;
  loop {
    match rest.strip_prefix(b"]") {
      Some(following) if !is_first => return Some((letters.in_both_cases(others.is_some()), following)),
      _ => is_first = false,
    }
    if rest.len() < nameless
      && let Some(named) = rest.strip_prefix(b"[:")
    {
      let end = named.iter().position(|letter| *letter == b']')?;
      if let Some(name) = named[..end].strip_suffix(b":") {
        for (from, to) in kind(name)? {
          letters.add(*from, *to);
        }
        rest = &named[end + 1..];
        continue;
      }
      nameless = named.len() - end;
    }
    let (from, following) = own_letter(rest)?;
    let (to, following) = match following {
      [b'-', last @ ..] if !last.starts_with(b"]") => own_letter(last)?,
      _ => (from, following),
    };
    letters.add(from, to);
    rest = following;
  }
}

fn kind(name: &[u8]) -> Option<&'static [(u8, u8)]> {
  Some(match name {
    b"alnum" => &[(b'0', b'9'), (b'a', b'z')],
    b"alpha" | b"lower" | b"upper" => &[(b'a', b'z')],
    b"blank" | b"space" => &[(b'\t', b'\n'), (b'\x0c', b'\r'), (b' ', b' ')],
    b"cntrl" => &[(0, b'\x1f'), (b'\x7f', b'\x7f')],
    b"digit" => &[(b'0', b'9')],
    b"graph" => &[(b'!', b'~')],
    b"print" => &[(b' ', b'~')],
    b"punct" => &[(b'!', b'/'), (b':', b'@'), (b'[', b'`'), (b'{', b'~')],
    b"xdigit" => &[(b'0', b'9'), (b'a', b'f')],
    _ => return None,
  })
}

impl Letter {
  fn means(&self, letter: &u8) -> bool {
    match self {
      Self::Itself(own) => own.eq_ignore_ascii_case(letter),
      Self::Any => true,
      Self::Of(letters) => letters.has(*letter),
    }
  }
}

struct Letters([u128; 2]);

impl Letters {
  fn add(&mut self, first: u8, last: u8) {
    let below = |end: u32| {
      let bits = [end.min(128), end.saturating_sub(128)];
      bits.map(|bits| 1_u128.checked_shl(bits).unwrap_or(0).wrapping_sub(1))
    };
    let (before, up_to) = (below(first.into()), below(u32::from(last) + 1));
    for (half, bits) in self.0.iter_mut().enumerate() {
      *bits |= up_to[half] & !before[half];
    }
  }

  fn in_both_cases(self, others: bool) -> Self {
    const SMALL: u128 = ((1 << 26) - 1) << b'a';
    const APART: u8 = b'a' - b'A';
    let [ascii, rest] = self.0;
    let small = (ascii | (ascii << APART)) & SMALL;
    let all = [ascii | small | (small >> APART), rest];
    Self(if others { all.map(|bits| !bits) } else { all })
  }

  fn has(&self, letter: u8) -> bool {
    (self.0[usize::from(letter / 128)] >> (letter % 128)) & 1 == 1
  }
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use super::*;
  use crate::test_work::thread_time;

  /// Git 2.56 for Windows says the same to each of these.
  #[test]
  fn list_files_understands_the_lines_of_a_gitignore() {
    let means = |line: &str, path: &str| {
      let names: Vec<_> = path.trim_end_matches('/').split('/').map(str::as_bytes).collect();
      let stop = CancellationToken::new();
      let way = Way::new(&names, path.ends_with('/'), &stop);
      Rule::new(line.as_bytes()).is_some_and(|rule| rule.means(&way))
    };
    for (line, path) in [
      ("a.log", "a.log"),
      ("a.log", "src/A.LOG"),
      ("A.log", "a.log/"),
      ("/a.log", "a.log"),
      ("src/a.log", "src/a.log"),
      ("src\\/a.log", "src/a.log"),
      ("build/", "build/"),
      ("build/", "src/build/"),
      ("/build/", "build/"),
      ("a.log  ", "a.log"),
      ("a\\ ", "a "),
      ("a\\ b ", "a b"),
      ("\\#a", "#a"),
      ("\\!a", "!a"),
      ("*.log", "src/.log"),
      ("*.log", "a.log.log"),
      ("*a*b*", "xaxbx"),
      ("*ab", "aab"),
      ("**.log", "src/a.log"),
      ("a**b", "axb"),
      ("*", "src/a"),
      ("**", "src/a"),
      ("?.log", "a.log"),
      ("\u{e4}.*", "\u{e4}.log"),
      ("??.log", "\u{e4}.log"),
      ("src/*.log", "src/a.log"),
      ("src/*/a", "src/b/a"),
      ("**/a", "a"),
      ("**/a", "b/c/a"),
      ("**/src/a", "b/src/a"),
      ("src/**", "src/a"),
      ("src/**", "src/a/b"),
      ("src/**/a", "src/a"),
      ("src/**/a", "src/b/c/a"),
      ("src/***/a", "src/b/c/a"),
      ("a/**/b/**/c", "a/x/b/b/y/c"),
      ("**/a/*/c", "a/a/b/c"),
      ("**/", "a/b/"),
      ("*.py[co]", "a.pyc"),
      ("[a-c]x", "Bx"),
      ("[A-C]x", "bx"),
      ("[!a-c]x", "dx"),
      ("[^a]x", "bx"),
      ("[]a]x", "]x"),
      ("[!]a]x", "bx"),
      ("[a-]x", "-x"),
      ("[-a]x", "-x"),
      ("[\\]]x", "]x"),
      ("[a\\-c]x", "-x"),
      ("[[]x", "[x"),
      ("[[:digit:]_]x", "7x"),
      ("[[:digit:]_]x", "_x"),
      ("[[:upper:]]x", "ax"),
      ("[[:xdigit:]]x", "Fx"),
      ("[[:punct:][:blank:]]x", "_x"),
      ("[![:punct:]]x", "ax"),
      ("[[:\\][:digit:]]x", "7x"),
      ("[[:a]x", "[x"),
      ("a{b,c}", "a{b,c}"),
    ] {
      assert!(means(line, path), "{line} {path}");
    }
    for (line, path) in [
      ("", "a"),
      ("#a", "#a"),
      ("!", "a"),
      ("/", "a/"),
      ("!/", "a/"),
      ("//", "a/"),
      ("  ", "  "),
      ("/a.log", "src/a.log"),
      ("src/a.log", "b/src/a.log"),
      ("build/", "build"),
      ("a", "ab"),
      ("ab", "a"),
      ("*.log", "a.logs"),
      ("?.log", ".log"),
      ("?.log", "\u{e4}.log"),
      ("src/*.log", "src/b/a.log"),
      ("src/*", "src"),
      ("src/**", "src/"),
      ("src/**/a", "src/b"),
      ("a/**/b/**/c", "a/b/x"),
      ("src/a**/c", "src/a/b/c"),
      ("[a-c]x", "dx"),
      ("[!a-c]x", "bx"),
      ("[a-]x", "bx"),
      ("[a\\-c]x", "bx"),
      ("[[:digit:]]x", "ax"),
      ("[[:xdigit:]]x", "gx"),
      ("[c-a]x", "bx"),
      ("[ax", "[ax"),
      ("[ax", "ax"),
      ("[[:none:]a]x", "ax"),
      ("[[:[:]x", "[x"),
      ("a\\", "a\\"),
      ("a{b,c}", "ab"),
    ] {
      assert!(!means(line, path), "{line} {path}");
    }
    let ignores = |line: &str| Rule::new(line.as_bytes()).unwrap().ignores;
    assert!(ignores("a") && ignores("\\!a") && !ignores("!a"));
  }

  #[test]
  fn list_files_compares_every_line_in_a_few_steps() {
    const LONG: usize = 160 * 1024;
    let name = "a".repeat(255);
    let begun = thread_time();
    for (line, names) in [
      (format!("*a{}b", "?".repeat(60)), vec![&*name]),
      ("*a".repeat(100) + "b", vec![&*name]),
      ("*".repeat(LONG) + "b", vec![&*name]),
      ("**/a/".repeat(300) + "b", vec!["a"; 900]),
      ("**/*a*/".repeat(300) + "b", vec!["a"; 900]),
      (format!("*[{}]", "b".repeat(LONG)), vec![&*name]),
      (format!("**/a{}?/**/a", "b".repeat(LONG)), vec!["a"; 900]),
      (format!("**/{}b/**/a", "*".repeat(LONG)), vec!["a"; 900]),
      (format!("*[{}x]", "[:".repeat(LONG / 2)), vec![&*name]),
    ] {
      let names: Vec<_> = names.into_iter().map(str::as_bytes).collect();
      let (rule, stop) = (Rule::new(line.as_bytes()).unwrap(), CancellationToken::new());
      for _ in 0..100 {
        assert!(!rule.means(&Way::new(&names, false, &stop)));
        assert!(thread_time() - begun < Duration::from_secs(30), "{line:.20}");
      }
    }
  }

  #[test]
  fn list_files_stops_between_two_names() {
    let (rule, names) = (Rule::new(b"**/a*/b").unwrap(), [&b"a"[..], b"b"]);
    let stop = CancellationToken::new();
    let way = Way::new(&names, false, &stop);
    assert!((0..5000).all(|_| rule.means(&way)));
    stop.cancel();
    assert!((0..5000).any(|_| !rule.means(&way)));
    assert!(!rule.means(&way) && !rule.means(&Way::new(&names, false, &stop)));
  }
}
