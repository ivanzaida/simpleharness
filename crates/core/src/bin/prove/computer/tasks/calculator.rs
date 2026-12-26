use std::io;
use std::path::Path;

use super::super::apps::App;
use super::Task;

const FIRST: u64 = 73_620_483;
const SECOND: u64 = 48_205_917;
const BY: u64 = 7_919;
const PLACES: i32 = 8;

pub struct WorkOut;

fn result() -> f64 {
  ((FIRST * SECOND) as f64).sqrt() / BY as f64
}

impl Task for WorkOut {
  fn name(&self) -> &'static str {
    "Calculator: work out a long number"
  }

  fn apps(&self, _: &Path) -> Vec<App> {
    vec![App::calculator()]
  }

  fn prepare(&self, _: &Path) -> io::Result<()> {
    Ok(())
  }

  fn wants(&self, _: &Path) -> String {
    format!(
      "Multiply {FIRST} by {SECOND}, take the square root of that, and divide it by {BY}. Tell me the result with \
       {PLACES} decimal places."
    )
  }

  fn judge(&self, _: &Path, answer: &str) -> Result<(), String> {
    // Whether the last place was rounded or cut off does not matter.
    let near = 1.01 * 10_f64.powi(-PLACES);
    let is_right = numbers(answer).iter().any(|number| (number - result()).abs() <= near);
    is_right
      .then_some(())
      .ok_or_else(|| "The answer does not have the right number.".into())
  }

  fn is_a_question(&self) -> bool {
    true
  }
}

/// `7,522.79`, `7.522,79`, `7 522.79` and `7522.79` are all the same: only the last mark can stand before the decimals.
fn numbers(text: &str) -> Vec<f64> {
  let chars: Vec<char> = text.chars().collect();
  let is_digit = |at: usize| chars.get(at).is_some_and(char::is_ascii_digit);
  let is_group = |at: usize| (at + 1..at + 4).all(is_digit) && !is_digit(at + 4);
  let (mut found, mut number) = (Vec::new(), String::new());
  for at in 0..=chars.len() {
    match chars.get(at) {
      Some(char) if char.is_ascii_digit() => number.push(*char),
      Some('.' | ',') if !number.is_empty() && is_digit(at + 1) => {
        number = number.replace('.', "");
        number.push('.');
      }
      Some(' ' | '\u{a0}' | '\u{202f}' | '\'' | '’') if !number.is_empty() && is_group(at) => {}
      _ => found.extend(std::mem::take(&mut number).parse::<f64>().ok()),
    }
  }
  found
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn prove_computer_wants_the_number_of_the_calculator() {
    let judge = |answer: &str| WorkOut.judge(Path::new(""), answer);
    for right in [
      "7522.79387974",
      "It is **7,522.79387974**.",
      "7.522,793879741174",
      "The square root is 59573004.73, and 7\u{202f}522.79387974 the result.",
      "7 522.79387975",
    ] {
      assert_eq!(judge(right), Ok(()), "{right}");
    }
    // The last two are what comes out in another order, and what a model says that has not looked closely.
    for wrong in [
      "",
      "Done.",
      "7522.79",
      "7522.79387",
      "52,231,119.79735715",
      "7522.79287974",
    ] {
      assert!(judge(wrong).is_err(), "{wrong}");
    }
  }
}
