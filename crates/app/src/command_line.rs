use std::borrow::Cow;
use std::iter::{once, repeat_n};
use std::mem;

const BETWEEN: [char; 2] = [' ', '\t'];

pub fn written(command: &str, arguments: &[String]) -> String {
  if command.is_empty() && arguments.is_empty() {
    return String::new();
  }
  let parts: Vec<Cow<'_, str>> = once(command)
    .chain(arguments.iter().map(String::as_str))
    .map(quoted)
    .collect();
  parts.join(" ")
}

fn quoted(argument: &str) -> Cow<'_, str> {
  let has_quote = argument.contains('"') || argument.starts_with('\'') || argument.contains("='");
  if !argument.is_empty() && !has_quote && !argument.contains(char::is_whitespace) {
    return argument.into();
  }
  let mut quoted = String::from('"');
  let mut backslashes = 0;
  for letter in argument.chars() {
    if letter == '"' {
      quoted.extend(repeat_n('\\', backslashes + 1));
    }
    backslashes = if letter == '\\' { backslashes + 1 } else { 0 };
    quoted.push(letter);
  }
  quoted.extend(repeat_n('\\', backslashes));
  quoted.push('"');
  quoted.into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuoteNotClosed;

pub fn taken_apart(line: &str) -> Result<(String, Vec<String>), QuoteNotClosed> {
  let mut parts = Vec::new();
  let mut rest = line.trim_start_matches(BETWEEN);
  while !rest.is_empty() {
    let mut part = String::new();
    rest = take(rest, &mut part)?.trim_start_matches(BETWEEN);
    parts.push(part);
  }
  let mut parts = parts.into_iter();
  Ok((parts.next().unwrap_or_default(), parts.collect()))
}

fn take<'a>(line: &'a str, argument: &mut String) -> Result<&'a str, QuoteNotClosed> {
  let mut rest = line;
  let mut is_quoted = false;
  // Windows programs take `'` for a letter, as in `C:\Users\O'Brien`. A README has it as a quote, but only in these places.
  let mut may_quote = true;
  while let Some(letter) = rest.chars().next() {
    let after = &rest[letter.len_utf8()..];
    let could_quote = mem::replace(&mut may_quote, letter == '=');
    rest = match letter {
      '\\' => {
        let after = rest.trim_start_matches('\\');
        let backslashes = rest.len() - after.len();
        match after.strip_prefix('"') {
          Some(after_quote) => {
            argument.extend(repeat_n('\\', backslashes / 2));
            if backslashes % 2 == 1 {
              argument.push('"');
              after_quote
            } else {
              after
            }
          }
          None => {
            argument.extend(repeat_n('\\', backslashes));
            after
          }
        }
      }
      // Two of them inside of a quote are one letter, for Windows programs too.
      '"' if is_quoted && after.starts_with('"') => {
        argument.push('"');
        &after[1..]
      }
      '"' => {
        is_quoted = !is_quoted;
        after
      }
      // As in the shells that such a line is written for, everything up to the next `'` stands for itself.
      '\'' if could_quote && !is_quoted => {
        let (inside, after) = after.split_once('\'').ok_or(QuoteNotClosed)?;
        argument.push_str(inside);
        after
      }
      ' ' | '\t' if !is_quoted => return Ok(rest),
      _ => {
        argument.push(letter);
        after
      }
    };
  }
  if is_quoted { Err(QuoteNotClosed) } else { Ok(rest) }
}
