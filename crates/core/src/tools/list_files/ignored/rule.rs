//! One line of a `.gitignore`, as Git 2.56 for Windows takes it.
//!
//! The crate that walks can read them as well, but it makes regular expressions of them, and those grow while they are used,
//! in each thread anew: 95 KB of lines such as `*[a-z]*?????????5` had taken 40 GB after 12,000 paths. A project can come
//! from anybody. Here a line takes no more than its own text, and to compare it with a name takes at most as many steps as
//! one is long times the other.
//!
//! Thousands of files with random lines have shown where git does something else, and nobody writes such lines. Here a slash
//! parts two names in brackets as well, `[A]` means `A` and `a`, as `[A-Z]` does for git too, and `**\/` is the same as `**/`.

/// A line that says something.
pub struct Rule {
  /// Without the `!` and without a slash at the beginning or at the end.
  pattern: Box<[u8]>,
  /// Otherwise it brings back what a line before it leaves out.
  pub ignores: bool,
  only_folders: bool,
  /// Whether it is about the whole way from the folder of the file on. Otherwise it is about a name at any depth.
  is_way: bool,
  /// Whether every letter stands for itself. A program that lists what a build makes writes thousands of such lines.
  is_plain: bool,
}

/// How a file or a folder is reached from the folder of a `.gitignore`.
pub struct Way<'a> {
  names: &'a [&'a [u8]],
  /// The same in one piece.
  whole: Vec<u8>,
  is_folder: bool,
}

impl<'a> Way<'a> {
  pub fn new(names: &'a [&'a [u8]], is_folder: bool) -> Self {
    Self {
      names,
      whole: names.join(&b'/'),
      is_folder,
    }
  }
}

impl Rule {
  /// The line comes without its end.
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
    let pattern: Box<[u8]> = (0..pattern.len()).filter(is_kept).map(|at| pattern[at]).collect();
    (!pattern.is_empty()).then(|| Self {
      ignores: brought_back.is_none(),
      only_folders: folders.is_some(),
      is_way: line.contains(&b'/'),
      is_plain: !pattern.iter().any(|letter| b"*?[\\".contains(letter)),
      pattern,
    })
  }

  /// Whether it is about the file or folder that is reached like this.
  pub fn means(&self, way: &Way) -> bool {
    if self.only_folders && !way.is_folder {
      return false;
    }
    match way.names.last() {
      Some(name) if !self.is_way && self.is_plain => self.pattern.eq_ignore_ascii_case(name),
      Some(name) if !self.is_way => is_name(&self.pattern, name),
      _ if self.is_plain => self.pattern.eq_ignore_ascii_case(&way.whole),
      _ => is_way(&self.pattern, way.names),
    }
  }
}

/// Without the spaces at the end. One behind a `\` stays.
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

/// Whether a pattern with slashes means this way. In it `**` stands for any number of folders, and at its end for all that is
/// in one.
fn is_way(pattern: &[u8], names: &[&[u8]]) -> bool {
  let mut parts = pattern.split(|letter| *letter == b'/').peekable();
  let mut at = 0;
  // What follows the last `**`, and from which name on that was compared. What is before it need not be looked at again.
  let mut behind = None;
  loop {
    let is_any = |part: &&[u8]| part.len() > 1 && part.iter().all(|letter| *letter == b'*');
    while parts.next_if(is_any).is_some() {
      if parts.peek().is_none() {
        return at < names.len();
      }
      behind = Some((parts.clone(), at));
    }
    // From a later name on even less would be left.
    let Some(name) = names.get(at) else {
      return parts.peek().is_none();
    };
    if parts.next().is_some_and(|part| is_name(part, name)) {
      at += 1;
      continue;
    }
    let Some((following, from)) = &mut behind else {
      return false;
    };
    *from += 1;
    (parts, at) = (following.clone(), *from);
  }
}

/// The same for one name and a pattern without slashes. A `*` stands for any letters, and `**` is no more than that.
fn is_name(pattern: &[u8], name: &[u8]) -> bool {
  let (mut rest, mut at) = (pattern, 0);
  let mut behind = None;
  loop {
    while let Some(following) = rest.strip_prefix(b"*") {
      behind = Some((following, at));
      rest = following;
    }
    let Some(letter) = name.get(at) else {
      return rest.is_empty();
    };
    if let Some(following) = after(rest, *letter) {
      (rest, at) = (following, at + 1);
      continue;
    }
    let Some((following, from)) = &mut behind else {
      return false;
    };
    *from += 1;
    (rest, at) = (following, *from);
  }
}

/// What follows the first letter of a pattern, or what stands there for one, if it means this letter.
fn after(pattern: &[u8], letter: u8) -> Option<&[u8]> {
  let (means, rest) = match pattern.split_first()? {
    (b'?', rest) => (true, rest),
    (b'[', rest) => brackets(rest, letter)?,
    _ => {
      let (own, rest) = own_letter(pattern)?;
      (own.eq_ignore_ascii_case(&letter), rest)
    }
  };
  means.then_some(rest)
}

/// A letter that stands for itself, as one behind a `\` always does, and what follows it.
fn own_letter(pattern: &[u8]) -> Option<(u8, &[u8])> {
  let pattern = pattern.strip_prefix(b"\\").unwrap_or(pattern);
  let (letter, rest) = pattern.split_first()?;
  Some((*letter, rest))
}

/// Whether brackets such as `[a-z]`, `[!a]` or `[[:digit:]]` mean this letter, and what follows them. What is given begins
/// behind the `[`. `None` if they are wrong, for then the whole line means nothing.
fn brackets(pattern: &[u8], letter: u8) -> Option<(bool, &[u8])> {
  let others = pattern.strip_prefix(b"!").or(pattern.strip_prefix(b"^"));
  let mut rest = others.unwrap_or(pattern);
  let mut means = false;
  let mut is_first = true;
  loop {
    match rest.strip_prefix(b"]") {
      Some(following) if !is_first => return Some((means != others.is_some(), following)),
      _ => is_first = false,
    }
    if let Some(named) = rest.strip_prefix(b"[:")
      && let Some(end) = named.iter().position(|letter| *letter == b']')
      && let Some(name) = named[..end].strip_suffix(b":")
    {
      means |= kind(name)?(&letter);
      rest = &named[end + 1..];
      continue;
    }
    let (from, following) = own_letter(rest)?;
    let (to, following) = match following {
      [b'-', last @ ..] if !last.starts_with(b"]") => own_letter(last)?,
      _ => (from, following),
    };
    let mut cases = [letter.to_ascii_lowercase(), letter.to_ascii_uppercase()].into_iter();
    means |= cases.any(|letter| (from..=to).contains(&letter));
    rest = following;
  }
}

/// The letters that such a name in brackets stands for.
fn kind(name: &[u8]) -> Option<fn(&u8) -> bool> {
  Some(match name {
    b"alnum" => u8::is_ascii_alphanumeric,
    b"alpha" | b"lower" | b"upper" => u8::is_ascii_alphabetic,
    b"blank" | b"space" => u8::is_ascii_whitespace,
    b"cntrl" => u8::is_ascii_control,
    b"digit" => u8::is_ascii_digit,
    b"graph" => u8::is_ascii_graphic,
    b"print" => |letter| (b' '..=b'~').contains(letter),
    b"punct" => u8::is_ascii_punctuation,
    b"xdigit" => u8::is_ascii_hexdigit,
    _ => return None,
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Git 2.56 for Windows says the same to each of these.
  #[test]
  fn list_files_understands_the_lines_of_a_gitignore() {
    let means = |line: &str, path: &str| {
      let names: Vec<_> = path.trim_end_matches('/').split('/').map(str::as_bytes).collect();
      let way = Way::new(&names, path.ends_with('/'));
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
      // They are wrong, and then the whole line does not count.
      ("[ax", "[ax"),
      ("[ax", "ax"),
      ("[[:none:]a]x", "ax"),
      ("a\\", "a\\"),
      ("a{b,c}", "ab"),
    ] {
      assert!(!means(line, path), "{line} {path}");
    }
    let ignores = |line: &str| Rule::new(line.as_bytes()).unwrap().ignores;
    assert!(ignores("a") && ignores("\\!a") && !ignores("!a"));
  }

  /// As a regular expression the first of them has 2 to the power of 60 states.
  #[test]
  fn list_files_compares_every_line_in_a_few_steps() {
    let name = "a".repeat(255);
    for (line, names) in [
      (format!("*a{}b", "?".repeat(60)), vec![&*name]),
      ("*a".repeat(100) + "b", vec![&*name]),
      ("*".repeat(100_000) + "b", vec![&*name]),
      ("**/a/".repeat(300) + "b", vec!["a"; 900]),
      ("**/*a*/".repeat(300) + "b", vec!["a"; 900]),
    ] {
      let names: Vec<_> = names.into_iter().map(str::as_bytes).collect();
      assert!(!Rule::new(line.as_bytes()).unwrap().means(&Way::new(&names, false)));
    }
  }
}
