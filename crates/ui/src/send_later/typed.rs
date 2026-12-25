use jiff::civil::Time;

/// "9", "9.00", "0930" and "9:30 pm" as well. A single digit behind the colon could be "05" or "50", so that is no time.
pub fn time_typed(text: &str) -> Option<Time> {
  let text: String = text
    .to_lowercase()
    .chars()
    .filter(|letter| !letter.is_whitespace())
    .collect();
  let letters = text.find(char::is_alphabetic).unwrap_or(text.len());
  let (number, half) = text.split_at(letters);
  let half: String = half.chars().filter(|letter| *letter != '.').collect();
  let (hour, minute) = match number.split_once([':', '.']) {
    Some((hour, minute)) if minute.len() == 2 => (hour, minute),
    Some(_) => return None,
    None if number.len() > 2 => number.split_at_checked(number.len() - 2)?,
    None => (number, "0"),
  };
  let is_number = |part: &str| (1..=2).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());
  if !(is_number(hour) && is_number(minute)) {
    return None;
  }
  let (hour, minute): (i8, i8) = (hour.parse().ok()?, minute.parse().ok()?);
  let hour = match (&*half, hour) {
    ("", hour) => hour,
    ("am" | "a", 12) => 0,
    ("pm" | "p", 12) => 12,
    ("am" | "a", 1..=11) => hour,
    ("pm" | "p", 1..=11) => hour + 12,
    _ => return None,
  };
  Time::new(hour, minute, 0, 0).ok()
}

pub fn written(time: Time) -> String {
  time.strftime("%-H:%M").to_string()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn send_later_takes_a_time_as_somebody_writes_it() {
    for (typed, time) in [
      ("9", "9:00"),
      ("9:00", "9:00"),
      ("09:00", "9:00"),
      ("9.00", "9:00"),
      (" 9 : 05 ", "9:05"),
      ("0", "0:00"),
      ("18", "18:00"),
      ("930", "9:30"),
      ("1830", "18:30"),
      ("23:59", "23:59"),
      ("9 pm", "21:00"),
      ("9:30PM", "21:30"),
      ("9.30 p.m.", "21:30"),
      ("12 am", "0:00"),
      ("12:15 pm", "12:15"),
      ("7a", "7:00"),
    ] {
      assert_eq!(time_typed(typed).map(written).as_deref(), Some(time), "{typed}");
    }
    for typed in [
      "", " ", ":", "21:5", "9:", ":30", "24:00", "25:00", "9:60", "960", "13 pm", "0 am", "nine", "9 o", "9:00:00",
      "12345", "-9", "+9", "9,30", "٩",
    ] {
      assert_eq!(time_typed(typed), None, "{typed}");
    }
  }
}
