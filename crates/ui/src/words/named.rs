use std::ops::Range;

const AT: char = '@';
const QUOTE: char = '"';

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
  /// From the `@` on, quotes included.
  pub at: Range<usize>,
  pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
  /// From the `@` on, quotes included.
  pub at: Range<usize>,
  pub letters: String,
}

/// The window cannot know which files there are, so what looks like a path is one: it has a slash or an ending, or is in quotes.
pub fn names_in(text: &str) -> Vec<Name> {
  let mut names = Vec::new();
  let mut from = 0;
  while let Some(at) = next(text, from) {
    from = at + 1;
    let name = match quoted(text, at) {
      Some(Quoted::Closed(inside)) => Name {
        at: at..inside.end + 1,
        path: text[inside].to_owned(),
      },
      Some(Quoted::Open) => continue,
      None => {
        let path = without_end_of_sentence(before_a_line_number(&text[at + 1..plain_end(text, at + 1)]));
        if !is_path(path) {
          continue;
        }
        Name {
          at: at..at + 1 + path.len(),
          path: path.to_owned(),
        }
      }
    };
    from = name.at.end;
    names.push(name);
  }
  names
}

/// With what stands behind the caret of it.
pub fn word_at(text: &str, caret: usize) -> Option<Word> {
  let mut from = text.get(..caret)?.rfind('\n').map_or(0, |end| end + 1);
  let word = |at: usize, letters: Range<usize>, end: usize| Word {
    at: at..end,
    letters: text[letters].to_owned(),
  };
  let mut open = None;
  while let Some(at) = next(text, from).filter(|at| *at < caret) {
    from = at + 1;
    match quoted(text, at) {
      Some(Quoted::Closed(inside)) if caret <= inside.end => {
        let end = inside.end + 1;
        return Some(word(at, inside, end));
      }
      Some(Quoted::Closed(inside)) => from = inside.end + 1,
      Some(Quoted::Open) => {
        let inside = (at + 1 + QUOTE.len_utf8()).min(caret);
        let end = plain_end(text, caret);
        open = Some(word(at, inside.min(end)..end, end));
      }
      None => {
        let end = plain_end(text, at + 1);
        // What ends the sentence behind the caret was there before the name.
        let end = caret
          .max(at + 1 + without_end_of_sentence(&text[at + 1..end]).len())
          .min(end);
        if caret <= end {
          return Some(word(at, at + 1..end, end));
        }
      }
    }
  }
  open
}

/// So that [`names_in`] finds it again as it is.
pub fn written(path: &str, is_folder: bool) -> String {
  let mut path = path.to_owned();
  if is_folder && !path.ends_with(['/', '\\']) {
    path.push(if path.contains('\\') { '\\' } else { '/' });
  }
  let plain = format!("{AT}{path}");
  let below_here = format!("{AT}./{path}");
  let is_found = |written: &str, path: &str| {
    let names = names_in(written);
    matches!(&names[..], [name] if name.at == (0..written.len()) && name.path == path)
  };
  if is_found(&plain, &path) {
    plain
  } else if !path.contains(['/', '\\']) && is_found(&below_here, &below_here[1..]) {
    below_here
  } else {
    format!("{AT}{QUOTE}{path}{QUOTE}")
  }
}

fn next(text: &str, from: usize) -> Option<usize> {
  let signs = text.get(from..)?.match_indices(AT).map(|(at, _)| from + at);
  let begins = |at: &usize| {
    let before = text[..*at].chars().next_back();
    before.is_none_or(|before| before.is_whitespace() || matches!(before, '(' | '[' | '{'))
  };
  signs.into_iter().find(begins)
}

enum Quoted {
  Closed(Range<usize>),
  Open,
}

/// A quote behind a space closes nothing: it opens the next one, and this one is still being typed.
fn quoted(text: &str, at: usize) -> Option<Quoted> {
  let begins = at + 1 + QUOTE.len_utf8();
  let inside = text[at + 1..].strip_prefix(QUOTE)?;
  let end = inside.find([QUOTE, '\n', '\r']);
  let closed = end
    .filter(|end| inside[*end..].starts_with(QUOTE))
    .map(|end| &inside[..end]);
  let is_path = |path: &&str| !path.is_empty() && path.trim() == *path;
  Some(match closed.filter(is_path) {
    Some(path) => Quoted::Closed(begins..begins + path.len()),
    None => Quoted::Open,
  })
}

fn plain_end(text: &str, from: usize) -> usize {
  let mut open = Vec::new();
  let ends = |(_, sign): &(usize, char)| match sign {
    '"' | '\'' | '`' | '<' | '>' | '|' | '*' | '?' => true,
    '(' | '[' | '{' => {
      open.push(*sign);
      false
    }
    ')' => open.pop() != Some('('),
    ']' => open.pop() != Some('['),
    '}' => open.pop() != Some('{'),
    sign => sign.is_whitespace(),
  };
  let end = text[from..].char_indices().find(ends);
  end.map_or(text.len(), |(end, _)| from + end)
}

fn before_a_line_number(path: &str) -> &str {
  let has_drive = path.starts_with(|first: char| first.is_ascii_alphabetic()) && path[1..].starts_with(':');
  let from = if has_drive { 2 } else { 0 };
  match path[from..].find(':') {
    Some(at) => &path[..from + at],
    None => path,
  }
}

fn without_end_of_sentence(path: &str) -> &str {
  path.trim_end_matches(['.', ',', ';', ':', '!', '…'])
}

fn is_path(path: &str) -> bool {
  let has_letter = |text: &str| text.contains(char::is_alphanumeric);
  let ending = || path.rsplit_once('.').map(|(_, ending)| ending);
  let is_ending = |ending: &str| ending.contains(char::is_alphabetic) && ending.chars().all(is_of_an_ending);
  has_letter(path) && (path.contains(['/', '\\']) || ending().is_some_and(is_ending))
}

fn is_of_an_ending(sign: char) -> bool {
  sign.is_alphanumeric() || matches!(sign, '_' | '-' | '~')
}
