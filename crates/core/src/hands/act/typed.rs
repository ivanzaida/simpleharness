use std::time::{Duration, Instant};

use windows::Win32::UI::Accessibility::IUIAutomationElement;

use super::automation::Automation;
use super::keys::Sign;
use super::{Aim, BEAT, lines};
use crate::hands::{CameOut, Stop, Trouble};

/// An app that is behind still changes its text, and one that has changed it by itself does not.
const STAYS_AS_IT_IS: Duration = Duration::from_millis(500);
const LONGEST_CHANGE: Duration = Duration::from_secs(3);
const AROUND: usize = 20;
const MOST_TOLD: usize = 200;

/// What was typed, for each field that the signs have come to.
#[derive(Default)]
pub struct Typed {
  fields: Vec<Field>,
  /// `false` where nobody can say what stood there before.
  is_in_the_last: bool,
}

struct Field {
  which: u32,
  element: IUIAutomationElement,
  before: String,
  meant: String,
}

impl Typed {
  pub fn comes_to(&mut self, aim: &Aim, automation: &Automation) {
    if self.is_in_the_last && self.fields.last().map(|field| field.which) == aim.which {
      return;
    }
    self.is_in_the_last = false;
    let (Some(which), Some(element)) = (aim.which, &aim.element) else {
      return;
    };
    // What was typed there first no longer says how all of it should be.
    self.fields.retain(|field| field.which != which);
    if let Some(before) = automation.text(element) {
      self.fields.push(Field {
        which,
        element: element.clone(),
        before,
        meant: String::new(),
      });
      self.is_in_the_last = true;
    }
  }

  /// The person has typed there too.
  pub fn is_not_ours_alone(&mut self) {
    if self.is_in_the_last {
      self.fields.pop();
      self.is_in_the_last = false;
    }
  }

  pub fn has(&mut self, sign: Sign) {
    if let Some(field) = self.fields.last_mut().filter(|_| self.is_in_the_last) {
      field.meant.push(match sign {
        Sign::Of(sign) => sign,
        Sign::Enter => '\n',
        Sign::Tab => '\t',
      });
    }
  }

  pub fn came_out(&self, automation: &Automation, stop: &Stop) -> Result<Vec<CameOut>, Trouble> {
    let mut all = Vec::new();
    for field in &self.fields {
      all.extend(field.came_out(automation, stop)?);
    }
    Ok(all)
  }
}

impl Field {
  fn came_out(&self, automation: &Automation, stop: &Stop) -> Result<Option<CameOut>, Trouble> {
    let ends = Instant::now() + LONGEST_CHANGE;
    let mut last: Option<(String, Instant)> = None;
    loop {
      stop.check()?;
      let Some(now) = automation.text(&self.element) else {
        return Ok(None);
      };
      let Some(came_out) = compared(&self.before, &self.meant, &now) else {
        return Ok(None);
      };
      let since = match last.take_if(|(before, _)| *before == now) {
        Some((_, since)) => since,
        None => Instant::now(),
      };
      if since.elapsed() >= STAYS_AS_IT_IS || Instant::now() >= ends {
        return Ok(Some(came_out));
      }
      last = Some((now, since));
      stop.wait(BEAT)?;
    }
  }
}

/// `None` if it is there as it was meant.
fn compared(before: &str, meant: &str, now: &str) -> Option<CameOut> {
  let [before, meant, now] = [before, meant, now].map(plain);
  let came_out = differs(&before, &meant, &now);
  // Most often a Tab leads on and stands nowhere.
  match meant.strip_suffix(&['\t']) {
    Some(meant) => came_out.and_then(|_| differs(&before, meant, &now)),
    None => came_out,
  }
}

fn differs(before: &[char], meant: &[char], now: &[char]) -> Option<CameOut> {
  let is_done_with_enter = meant.ends_with(&['\n']);
  // Many apps give a last line of their own to every text.
  let meant = without_last_lines(meant);
  if meant.is_empty() {
    return None;
  }
  let stands_at = |(at, there): (usize, &[char])| {
    let after = &now[at + meant.len()..];
    let as_before = before.starts_with(&now[..at])
      && (before.ends_with(after) || without_last_lines(before).ends_with(without_last_lines(after)))
      && at + without_last_lines(after).len() <= before.len();
    // With an Enter the app goes on, and can have made something else of the rest.
    there == meant && (as_before || is_done_with_enter)
  };
  // It has sent it.
  let is_gone = is_done_with_enter && without_last_lines(now).is_empty();
  if is_gone || now.windows(meant.len()).enumerate().any(stands_at) {
    return None;
  }
  Some(cut(meant, in_place_of(before, meant, now)))
}

/// A space at the end of a line is another sign in a browser.
fn plain(text: &str) -> Vec<char> {
  let signs = lines(text)
    .chars()
    .map(|sign| if sign == '\u{a0}' { ' ' } else { sign })
    .collect::<Vec<_>>();
  signs
    .into_iter()
    .filter(|sign| !['\u{200b}', '\u{feff}'].contains(sign))
    .collect()
}

fn without_last_lines(text: &[char]) -> &[char] {
  let end = text.iter().rposition(|sign| *sign != '\n').map_or(0, |last| last + 1);
  &text[..end]
}

/// What is there between what was there before. Where that can be told in several ways, the one most like what was meant.
fn in_place_of<'a>(before: &[char], meant: &[char], now: &'a [char]) -> &'a [char] {
  let kept = same_at_the_start(before, now);
  let start = (0..=kept).max_by_key(|&at| (same_at_the_start(&now[at..], meant), at));
  let start = start.unwrap_or_default();
  let kept = same_at_the_end(&before[start..], &now[start..]);
  let end = (0..=kept).max_by_key(|&left| (same_at_the_end(&now[start..now.len() - left], meant), left));
  &now[start..now.len() - end.unwrap_or_default()]
}

fn same_at_the_start(one: &[char], other: &[char]) -> usize {
  one.iter().zip(other).take_while(|(one, other)| one == other).count()
}

fn same_at_the_end(one: &[char], other: &[char]) -> usize {
  let both = one.iter().rev().zip(other.iter().rev());
  both.take_while(|(one, other)| one == other).count()
}

fn cut(meant: &[char], is: &[char]) -> CameOut {
  let from = same_at_the_start(meant, is);
  let to = same_at_the_end(&meant[from..], &is[from..]);
  let around = |text: &[char]| {
    let (start, end) = (from.saturating_sub(AROUND), (text.len() - to + AROUND).min(text.len()));
    let end_told = end.min(start + MOST_TOLD);
    let told: String = text[start..end_told].iter().collect();
    let [before, after] = [start > 0, end_told < text.len()].map(|is_cut| if is_cut { "…" } else { "" });
    format!("{before}{told}{after}")
  };
  CameOut {
    meant: around(meant),
    is: around(is),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn told(before: &str, meant: &str, now: &str) -> Option<(String, String)> {
    compared(before, meant, now).map(|CameOut { meant, is }| (meant, is))
  }

  #[test]
  fn hands_find_what_was_typed_wherever_it_stands() {
    for (before, meant, now) in [
      ("", "Größe", "Größe"),
      ("one two", "and ", "one and two"),
      ("the end", "the ", "the the end"),
      ("one two", "three", "one three"),
      ("a\r\n", "b\nc", "a\r\nb\r\nc\r"),
      ("a", "b ", "ab\u{a0}"),
      ("", "find me\n", "find me"),
      ("", "example.org\n", "https://example.org/"),
      ("", "sent\n", ""),
      ("", "name\t", "name"),
      ("", "a\t", "a\t"),
      ("", "\n", "anything"),
    ] {
      assert_eq!(told(before, meant, now), None, "{meant:?} in {now:?}");
    }
  }

  #[test]
  fn hands_tell_what_stands_there_in_place_of_what_was_typed() {
    for (before, meant, now, is) in [
      ("", "(a", "(a)", "(a)"),
      ("", "monday", "Monday", "Monday"),
      ("the end", "then ", "thxn the end", "thxn "),
      ("the end", "then", "thn", "thn"),
      ("one two", "and ", "one two", ""),
      ("", "one\ntwo", "two", "two"),
      ("", "neme", "name\t", "name\t"),
    ] {
      assert_eq!(told(before, meant, now), Some((meant.into(), is.into())), "{now:?}");
    }
  }

  #[test]
  fn hands_cut_both_texts_to_what_differs() {
    let long = "0123456789".repeat(50);
    let (meant, is) = told("", &format!("{long}Größe{long}"), &format!("{long}Grrße{long}")).unwrap();
    assert_eq!(meant, "…234567890123456789Größe012345678901234567…");
    assert_eq!(is.chars().count(), meant.chars().count());
    let (meant, is) = told("", &long, "x").unwrap();
    assert_eq!((meant.chars().count(), &*is), (MOST_TOLD + 1, "x"));
  }
}
