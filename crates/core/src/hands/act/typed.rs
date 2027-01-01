use std::time::{Duration, Instant};

use super::automation::Automation;
use super::keys::Sign;
use super::{Aim, BEAT, lines};
use crate::hands::look::Element;
use crate::hands::{CameOut, Stop, Trouble};

/// An app that is behind still changes its text, and one that has changed it by itself does not.
const STAYS_AS_IT_IS: Duration = Duration::from_millis(500);
const LONGEST_CHANGE: Duration = Duration::from_secs(3);
const AROUND: usize = 20;
const MOST_TOLD: usize = 200;

#[derive(Default)]
pub struct Typed {
  fields: Vec<Field>,
  /// `false` where nobody can say what stood there before.
  is_in_the_last: bool,
}

struct Field {
  which: u32,
  since: Instant,
  element: Element,
  before: String,
  selected: Option<String>,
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
    let since = Instant::now();
    if let Some(before) = automation.text(element) {
      self.fields.push(Field {
        which,
        since,
        element: element.clone(),
        before,
        selected: automation.selected(element),
        meant: String::new(),
      });
      self.is_in_the_last = true;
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

  /// Nothing of a field that is no longer ours alone: the person can have typed there too, up to the last look at it.
  pub fn came_out(
    &self,
    automation: &Automation,
    stop: &Stop,
    mut has_the_person_since: impl FnMut(Instant) -> bool,
  ) -> Result<Vec<CameOut>, Trouble> {
    let mut all = Vec::new();
    for field in &self.fields {
      let came_out = field.came_out(automation, stop)?;
      all.extend(came_out.filter(|_| !has_the_person_since(field.since)));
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
      let Some(came_out) = compared(&self.before, self.selected.as_deref(), &self.meant, &now) else {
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
fn compared(before: &str, selected: Option<&str>, meant: &str, now: &str) -> Option<CameOut> {
  let [before, meant, now] = [before, meant, now].map(plain);
  let selected = selected.map(|selected| plain(selected).len());
  let before = Before {
    text: &before,
    selected,
  };
  let came_out = differs(before, &meant, &now);
  // Most often a Tab leads on and stands nowhere.
  match meant.strip_suffix(&['\t']) {
    Some(meant) => came_out.and_then(|_| differs(before, meant, &now)),
    None => came_out,
  }
}

#[derive(Clone, Copy)]
struct Before<'a> {
  text: &'a [char],
  /// How many signs of it the first that was typed has replaced, where that is known.
  selected: Option<usize>,
}

fn differs(before: Before, meant: &[char], now: &[char]) -> Option<CameOut> {
  let without_enter = without_last_lines(meant);
  if without_enter.is_empty() {
    return None;
  }
  let ends_with_enter = without_enter.len() < meant.len();
  // A field with lines keeps the Enter. In any other the app has gone on, and can have made something else of the rest.
  let has_lines = [before.text, now].iter().any(|text| text.contains(&'\n'));
  let has_gone_on = ends_with_enter && (!has_lines || without_last_lines(now).is_empty());
  let is_there = match has_gone_on {
    true => now.is_empty() || without_last_lines(now).is_empty() || has(now, without_enter),
    // Some apps leave out a line break at the very end of a field, and only there.
    false => stands(before, meant, now, false) || stands(before, without_enter, now, ends_with_enter),
  };
  let meant = if has_gone_on { without_enter } else { meant };
  (!is_there).then(|| cut(meant, in_place_of(before, meant, now)))
}

fn has(now: &[char], meant: &[char]) -> bool {
  starts_like(meant, now).contains(&meant.len())
}

fn stands(Before { text: before, selected }: Before, meant: &[char], now: &[char], only_at_the_end: bool) -> bool {
  // Many apps give a last line of their own to every text.
  let ends = [(before, now), (without_last_lines(before), without_last_lines(now))];
  let ends = ends.map(|(before, now)| (before.len(), now.len(), same_at_the_end(before, now)));
  let start = same_at_the_start(before, now);
  let alike = starts_like(meant, now);
  let end = without_last_lines(now).len();
  (0..=start.min(now.len())).any(|at| {
    let is_as_before = |&(length_before, length, kept): &(usize, usize, usize)| {
      let after = length.saturating_sub(at + meant.len());
      let replaced = length_before.saturating_sub(at + after);
      // Some apps give a text that only says what belongs into an empty field, and it goes with the first sign.
      let is_all = at + after == 0;
      after <= kept && at + after <= before.len() && (is_all || selected.is_none_or(|selected| selected == replaced))
    };
    alike.get(at) == Some(&meant.len())
      && (!only_at_the_end || at + meant.len() >= end)
      && ends.iter().any(is_as_before)
  })
}

/// A space at the end of a line is another sign in a browser.
fn plain(text: &str) -> Vec<char> {
  let signs = lines(text);
  let signs = signs.chars().filter(|sign| !['\u{200b}', '\u{feff}'].contains(sign));
  signs.map(|sign| if sign == '\u{a0}' { ' ' } else { sign }).collect()
}

fn without_last_lines(text: &[char]) -> &[char] {
  let end = text.iter().rposition(|sign| *sign != '\n').map_or(0, |last| last + 1);
  &text[..end]
}

/// What was typed can begin like what stood behind it, and end like what stood before it. So it reaches as far into what
/// seems unchanged as that is like what was meant, and no further.
fn in_place_of<'a>(before: Before, meant: &[char], now: &'a [char]) -> &'a [char] {
  let known = before
    .selected
    .and_then(|selected| in_place_of_the_selected(before.text, selected, meant, now));
  if let Some(known) = known {
    return known;
  }
  let before = before.text;
  let start = where_the_change_begins(before, meant, now);
  let turned = |text: &[char]| text.iter().rev().copied().collect::<Vec<_>>();
  let [before, meant, rest] = [&before[start..], meant, &now[start..]].map(turned);
  &now[start..now.len() - where_the_change_begins(&before, &meant, &rest)]
}

/// `None` if more has changed than that.
fn in_place_of_the_selected<'a>(
  before: &[char],
  selected: usize,
  meant: &[char],
  now: &'a [char],
) -> Option<&'a [char]> {
  let kept = before.len().checked_sub(selected)?;
  let typed = now.len().checked_sub(kept)?;
  let first = kept.saturating_sub(same_at_the_end(before, now));
  let last = same_at_the_start(before, now).min(kept);
  let alike = starts_like(meant, now);
  let at = (first..=last).max_by_key(|&at| (alike.get(at).copied(), at))?;
  now.get(at..at + typed)
}

fn where_the_change_begins(before: &[char], meant: &[char], now: &[char]) -> usize {
  let kept = same_at_the_start(before, now);
  let alike = starts_like(meant, now);
  let could_begin = (0..kept).filter(|&at| at + alike[at] >= kept);
  could_begin
    .max_by_key(|&at| (alike[at], at))
    .filter(|&at| alike[at] > alike.get(kept).copied().unwrap_or_default())
    .unwrap_or(kept)
}

/// For each place of the text how many signs from there on are as in `meant`, in one go: a text of the same sign over and
/// over would take minutes otherwise.
fn starts_like(meant: &[char], text: &[char]) -> Vec<usize> {
  let all = [meant, text].concat();
  let mut alike = vec![0; all.len()];
  let (mut from, mut to) = (0, 0);
  for at in 1..all.len() {
    let known = if at < to { alike[at - from].min(to - at) } else { 0 };
    let more = same_at_the_start(&all[known..], &all[at + known..]);
    alike[at] = known + more;
    if at + alike[at] > to {
      (from, to) = (at, at + alike[at]);
    }
  }
  alike[meant.len()..]
    .iter()
    .map(|count| (*count).min(meant.len()))
    .collect()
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
  use crate::test_work::thread_time;

  fn told(before: &str, meant: &str, now: &str) -> Option<(String, String)> {
    told_with(None, before, meant, now)
  }

  fn told_with(selected: Option<&str>, before: &str, meant: &str, now: &str) -> Option<(String, String)> {
    compared(before, selected, meant, now).map(|CameOut { meant, is }| (meant, is))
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
      ("xy", "a\n", "xa\ny"),
      ("one\n", "a\n", "one\na\n"),
      ("", "a\nb\n", "a\nb\n"),
      ("", "sent\n", "\n"),
      ("one\n", "a\n", "one\na"),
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
      ("", "(\n", "()\n", "()\n"),
      ("ab\ncd", "x\n", "axb\ncd", "x"),
      ("old\nlines", "(\n", "()\n", "()\n"),
      ("one two", "and ", "one adn two", "adn "),
      ("xxx", "xy", "xxxxz", "xz"),
    ] {
      assert_eq!(told(before, meant, now), Some((meant.into(), is.into())), "{now:?}");
    }
  }

  #[test]
  fn hands_miss_an_enter_at_the_end_of_a_line_if_they_know_what_was_selected() {
    let is = |selected, now| told_with(Some(selected), "one\ntwo", "x\n", now);
    assert_eq!(is("", "onex\n\ntwo"), None);
    assert_eq!(is("", "onex\ntwo"), Some(("x\n".into(), "x".into())));
    assert_eq!(is("\n", "onex\ntwo"), None);
    assert_eq!(is("\n", "onextwo"), Some(("x\n".into(), "x".into())));
    assert_eq!(is("\n", ""), None);
    assert_eq!(is("one\ntwo", "x\n"), None);
    assert_eq!(is("", "one\ntwox\n"), None);
    assert_eq!(is("", "one\ntwox"), None);
    assert_eq!(told_with(Some(""), "Search", "abc", "abc"), None);
  }

  #[test]
  fn hands_look_for_it_where_the_rest_is_as_before() {
    let before = format!("m{}", "x".repeat(210));
    let is = told(&before, "monday", &format!("{before}Monday"));
    assert_eq!(is, Some(("monday".into(), "Monday".into())));
    let is = told(&format!("{before} end"), "monday ", &format!("{before} Monday end"));
    assert_eq!(is, Some(("monday ".into(), "Monday ".into())));
  }

  #[test]
  fn hands_compare_a_long_text_of_the_same_sign_at_once() {
    let long = "x".repeat(99_000);
    let began = thread_time();
    assert_eq!(told(&long, "y", &format!("{long}y")), None);
    assert_eq!(told(&long, "x", &format!("{long}x")), None);
    let (_, is) = told(&long, &long, &format!("{long}{}z", &long[1..])).unwrap();
    assert!(is.ends_with('z'), "{is}");
    let took = thread_time() - began;
    assert!(took < Duration::from_secs(10), "{took:?}");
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
