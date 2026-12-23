use std::path::Path;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::Listed;
use simpleharness_link::question::Who;
use simpleharness_link::settings::AgentKind;
use simpleharness_link::visible;

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

pub fn ago(at: u64, now: u64) -> String {
  let past = now.saturating_sub(at);
  let (many, unit) = match past {
    _ if past < MINUTE => return "now".to_owned(),
    _ if past < HOUR => (past / MINUTE, "m"),
    _ if past < DAY => (past / HOUR, "h"),
    _ if past < 7 * DAY => (past / DAY, "d"),
    _ if past < 30 * DAY => (past / (7 * DAY), "w"),
    _ if past < 365 * DAY => (past / (30 * DAY), "mo"),
    _ => (past / (365 * DAY), "y"),
  };
  format!("{many}{unit}")
}

pub fn took(millis: u64) -> String {
  let seconds = (millis / SECOND).max(1);
  match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
    (0, 0, seconds) => format!("{seconds} s"),
    (0, minutes, 0) => format!("{minutes} min"),
    (0, minutes, seconds) => format!("{minutes} min {seconds} s"),
    (hours, 0, _) => format!("{hours} h"),
    (hours, minutes, _) => format!("{hours} h {minutes} min"),
  }
}

pub fn back(until: u64, now: u64, zone: &TimeZone) -> String {
  match day(until, now, zone) {
    (Day::Today, time) => format!("back at {time}"),
    (Day::Tomorrow, time) => format!("back tomorrow at {time}"),
    (Day::Later(day), time) => format!("back on {day} at {time}"),
  }
}

pub fn until(until: u64, now: u64, zone: &TimeZone) -> String {
  match day(until, now, zone) {
    (Day::Today, time) => format!("until {time}"),
    (Day::Tomorrow, time) => format!("until tomorrow at {time}"),
    (Day::Later(day), time) => format!("until {day} at {time}"),
  }
}

enum Day {
  Today,
  Tomorrow,
  Later(String),
}

fn day(at: u64, now: u64, zone: &TimeZone) -> (Day, String) {
  let local = |millis: u64| {
    let millis = i64::try_from(millis).unwrap_or(i64::MAX);
    Timestamp::from_millisecond(millis)
      .unwrap_or(Timestamp::MAX)
      .to_zoned_datetime(zone.clone())
  };
  let (at, now) = (local(at), local(now));
  let time = at.strftime("%H:%M").to_string();
  let days = (at.date() - now.date()).get_days();
  let day = match days {
    ..=0 => Day::Today,
    1 => Day::Tomorrow,
    // In a week it is the same day again, which would be taken for today.
    2..=6 => Day::Later(at.strftime("%A").to_string()),
    _ => Day::Later(at.strftime("%-d %B").to_string()),
  };
  (day, time)
}

/// `None` for the agent of the chat itself.
pub fn asked_by(who: &Who) -> Option<String> {
  let of = who.helper_of.as_ref()?;
  Some(format!("{}, for {of}", who.agent))
}

pub fn count(many: usize, one: &str, more: &str) -> String {
  match many {
    1 => format!("1 {one}"),
    _ => format!("{} {more}", grouped(many)),
  }
}

pub fn grouped(number: usize) -> String {
  let digits = number.to_string();
  let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
  for (at, digit) in digits.chars().enumerate() {
    if at > 0 && (digits.len() - at).is_multiple_of(3) {
      grouped.push(',');
    }
    grouped.push(digit);
  }
  grouped
}

pub fn short(number: u64) -> String {
  let in_units = |unit: u64, sign: &str| {
    let tenths = (number + unit / 20) / (unit / 10);
    match (tenths / 10, tenths % 10) {
      (whole, tenth) if whole < 10 && tenth > 0 => format!("{whole}.{tenth}{sign}"),
      _ => format!("{}{sign}", (number + unit / 2) / unit),
    }
  };
  match number {
    0..1000 => number.to_string(),
    1000..999_500 => in_units(1000, "k"),
    _ => in_units(1_000_000, "M"),
  }
}

pub fn size(bytes: u64) -> String {
  let in_units = |unit: u64, sign: &str| {
    let tenths = (bytes + unit / 20) / (unit / 10);
    match (tenths / 10, tenths % 10) {
      (whole, tenth) if whole < 10 && tenth > 0 => format!("{whole}.{tenth} {sign}"),
      _ => format!("{} {sign}", (bytes + unit / 2) / unit),
    }
  };
  match bytes {
    1 => "1 byte".to_owned(),
    0..1000 => format!("{bytes} bytes"),
    1000..999_500 => in_units(1000, "KB"),
    999_500..999_500_000 => in_units(1_000_000, "MB"),
    _ => in_units(1_000_000_000, "GB"),
  }
}

pub fn agent_symbol(agent: &str) -> &'static str {
  match agent {
    "Claude Code" => "claude",
    "Codex" => "codex",
    "DeepSeek" => "deepseek",
    _ => "globe",
  }
}

pub fn how_to_install(agent: &AgentKind) -> Option<&'static str> {
  match agent {
    AgentKind::ClaudeCode { .. } => Some("https://code.claude.com/docs/en/setup"),
    AgentKind::Codex { .. } => Some("https://developers.openai.com/codex/cli"),
    AgentKind::Api { .. } => None,
  }
}

pub fn effort(effort: &str) -> &str {
  match effort {
    "low" => "Low",
    "medium" => "Medium",
    "high" => "High",
    "xhigh" => "Extra high",
    "max" => "Max",
    other => other,
  }
}

pub fn mode_symbol(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "eye",
    Mode::Write => "pencil",
    Mode::Autopilot => "chevrons-right",
  }
}

pub fn mode(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "Workspace read",
    Mode::Write => "Workspace write",
    Mode::Autopilot => "Autopilot",
  }
}

pub fn mode_says(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "Reads in the workspace. Asks before anything else.",
    Mode::Write => "Edits there too. Asks before anything else.",
    Mode::Autopilot => "Never asks, not even outside the workspace. Commands aren’t sandboxed.",
  }
}

pub fn file_symbol(path: &str) -> &'static str {
  let ending = Path::new(path)
    .extension()
    .and_then(|ending| ending.to_str())
    .map(str::to_ascii_lowercase);
  match ending.as_deref() {
    Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg") => "image",
    Some("md" | "txt" | "log" | "pdf" | "rst" | "adoc") => "file-text",
    _ => "file-code",
  }
}

/// The name first, then its folder. Both kinds of slash part them, for the path is one of the runner's computer.
pub fn split_path(path: &str) -> (&str, &str) {
  let whole = path.trim_end_matches(['/', '\\']);
  match whole.rfind(['/', '\\']) {
    Some(at) if at + 1 < whole.len() => (&whole[at + 1..], &whole[..at]),
    // A drive, or a name alone.
    _ => (if whole.is_empty() { path } else { whole }, ""),
  }
}

pub fn short_path(path: &str, most: usize) -> String {
  let length = |text: &str| text.chars().count();
  if length(path) <= most {
    return path.to_owned();
  }
  let slash = if path.contains('\\') { '\\' } else { '/' };
  let parts: Vec<&str> = path.split(['/', '\\']).collect();
  let Some((first, rest)) = parts.split_first() else {
    return path.to_owned();
  };
  for kept in (1..rest.len()).rev() {
    let end = rest[rest.len() - kept..].join(&slash.to_string());
    let short = format!("{first}{slash}…{slash}{end}");
    if length(&short) <= most {
      return short;
    }
  }
  // Not even the last name fits: its end is kept, for that says what kind of file it is.
  let letters: Vec<char> = path.chars().collect();
  let end: String = letters[letters.len() - most.saturating_sub(1).min(letters.len())..]
    .iter()
    .collect();
  format!("…{end}")
}

pub fn sentence(text: &str) -> String {
  let text = visible::written_out(text);
  let mut shown = String::with_capacity(text.len());
  let mut rest = &*text;
  while let Some((before, name, after)) = quoted(rest) {
    shown.push_str(before);
    shown.push_str(name);
    rest = after;
  }
  shown.push_str(rest);
  shown
}

/// A backtick within a name, as in `a`b`, does not end it.
fn quoted(text: &str) -> Option<(&str, &str, &str)> {
  let goes_on = |char: Option<char>| char.is_some_and(|char| char.is_alphanumeric() || char == '`');
  text.match_indices('`').find_map(|(begin, _)| {
    if goes_on(text[..begin].chars().next_back()) {
      return None;
    }
    let inside = &text[begin + 1..];
    let line = inside.lines().next().unwrap_or_default();
    let mut ends = line.match_indices('`').map(|(end, _)| end);
    let end = ends.find(|end| *end > 0 && !goes_on(inside[end + 1..].chars().next()))?;
    Some((&text[..begin], &inside[..end], &inside[end + 1..]))
  })
}

pub fn chat_name(chat: &Listed) -> &str {
  if chat.title.is_empty() { "New chat" } else { &chat.title }
}
