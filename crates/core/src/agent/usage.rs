use serde_json::Value;
use simpleharness_link::agent::{Amount, UsedLimit};
use simpleharness_link::told;

use super::AgentError;

const PLACES: i32 = 6;
const ONE: i64 = 1_000_000;

/// From a text or a number, and never by way of a float: there 0.57 is a little less, and would be 56 percent.
pub(super) fn amount(said: &Value) -> Option<Amount> {
  match said {
    Value::String(text) => decimal(text.trim()),
    Value::Number(number) => decimal(&number.to_string()),
    _ => None,
  }
}

/// What is smaller than a millionth is cut off.
fn decimal(text: &str) -> Option<Amount> {
  let (number, power) = match text.split_once(['e', 'E']) {
    Some((number, power)) => (number, power.parse().ok()?),
    None => (text, 0),
  };
  let (sign, number) = number.strip_prefix('-').map_or((1, number), |number| (-1, number));
  let (whole, part) = number.split_once('.').unwrap_or((number, ""));
  let mut digits = format!("{whole}{part}");
  if whole.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
    return None;
  }
  let missing = PLACES
    .checked_add(power)?
    .checked_sub(i32::try_from(part.len()).ok()?)?;
  match usize::try_from(missing) {
    // More would be too many for an `i64`, whatever stands before them.
    Ok(missing) if missing > 18 => return None,
    Ok(missing) => digits.extend(std::iter::repeat_n('0', missing)),
    Err(_) => digits.truncate(digits.len().saturating_sub(missing.unsigned_abs() as usize)),
  }
  match digits.as_str() {
    "" => Some(Amount(0)),
    digits => digits.parse::<i64>().ok().map(|digits| Amount(sign * digits)),
  }
}

/// `of` is what stands for all of it, 100 or 1.
pub(super) fn percent(said: &Value, of: i64) -> Option<u8> {
  let Amount(share) = amount(said).filter(|share| *share >= Amount(0))?;
  u8::try_from((share / (of * ONE / 100)).min(100)).ok()
}

/// From seconds since 1970 into milliseconds.
pub(super) fn time(seconds: &Value) -> Option<u64> {
  let Amount(millionths) = amount(seconds)?;
  u64::try_from(millionths / 1000).ok().filter(|time| *time > 0)
}

pub(super) fn currency(said: &Value) -> Option<String> {
  let letters = said.as_str()?.trim();
  (!letters.is_empty()).then(|| letters.to_uppercase())
}

pub(super) fn in_order(limits: impl Iterator<Item = UsedLimit>) -> Vec<UsedLimit> {
  let mut limits: Vec<_> = limits.collect();
  limits.sort_by_key(|limit| (limit.model.clone(), limit.minutes.unwrap_or(u64::MAX)));
  limits
}

pub(super) fn not_known(agent: &str) -> AgentError {
  AgentError::Failed(told!("usage.not_known", agent))
}

pub(super) fn no_answer(agent: &str) -> AgentError {
  AgentError::Failed(told!("usage.no_answer", agent))
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn usage_reads_an_amount_to_the_millionth() {
    for (said, expected) in [
      (json!("587.0412350000"), Some(587_041_235)),
      (json!("8.42"), Some(8_420_000)),
      (json!(" 0.004 "), Some(4_000)),
      (json!("-0.50"), Some(-500_000)),
      (json!("0.00"), Some(0)),
      (json!("0.00000099"), Some(0)),
      (json!(2000), Some(2_000_000_000)),
      (json!(0.57), Some(570_000)),
      (json!(14.200000001), Some(14_200_000)),
      (json!(1.5e-5), Some(15)),
      (json!(1e-9), Some(0)),
      (json!("2e3"), Some(2_000_000_000)),
      (json!("9999999999999"), None),
      (json!("1e300"), None),
      (json!("1e2147483647"), None),
      (json!("1,000.00"), None),
      (json!("12 USD"), None),
      (json!(".5"), None),
      (json!("-"), None),
      (json!(""), None),
      (json!(null), None),
      (json!(true), None),
      (json!({"amount": 1}), None),
    ] {
      assert_eq!(amount(&said), expected.map(Amount), "{said}");
    }
  }

  #[test]
  fn usage_is_never_rounded_up_and_never_more_than_all() {
    for (said, of, expected) in [
      (json!(46), 100, Some(46)),
      (json!(99.6), 100, Some(99)),
      (json!(0), 100, Some(0)),
      (json!(130), 100, Some(100)),
      (json!(0.57), 1, Some(57)),
      (json!(0.999), 1, Some(99)),
      (json!(1), 1, Some(100)),
      (json!(1.2), 1, Some(100)),
      (json!(-3), 100, None),
      (json!(null), 100, None),
    ] {
      assert_eq!(percent(&said, of), expected, "{said} of {of}");
    }
    assert_eq!(time(&json!(1_798_378_200)), Some(1_798_378_200_000));
    for nothing in [json!(0), json!(-5), json!(null), json!("soon")] {
      assert_eq!(time(&nothing), None, "{nothing}");
    }
  }
}
