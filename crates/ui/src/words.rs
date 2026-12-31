mod address;
pub mod named;
pub(crate) mod planned;
pub mod slash;

pub use planned::ByClock;

use std::path::Path;
use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::Listed;
use simpleharness_link::question::Who;
use simpleharness_link::settings::AgentKind;
use simpleharness_link::told::{Told, Value};
use simpleharness_link::visible::written_out;

pub use self::address::{address, is_on_this_pc, site};
use crate::i18n::{COUNT, Part, Words, parts};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// In another language a day has another form after "on" than after "until", so it is no place in the text.
pub(crate) struct Until {
  pub today: &'static str,
  pub tomorrow: &'static str,
  pub from_monday: [&'static str; 7],
  pub later: &'static str,
}

const BACK: Until = Until {
  today: "words.back.today",
  tomorrow: "words.back.tomorrow",
  from_monday: [
    "words.back.monday",
    "words.back.tuesday",
    "words.back.wednesday",
    "words.back.thursday",
    "words.back.friday",
    "words.back.saturday",
    "words.back.sunday",
  ],
  later: "words.back.later",
};

const UNTIL: Until = Until {
  today: "words.until.today",
  tomorrow: "words.until.tomorrow",
  from_monday: [
    "words.until.monday",
    "words.until.tuesday",
    "words.until.wednesday",
    "words.until.thursday",
    "words.until.friday",
    "words.until.saturday",
    "words.until.sunday",
  ],
  later: "words.until.later",
};

pub(crate) const MONTHS: [&str; 12] = [
  "words.months.january",
  "words.months.february",
  "words.months.march",
  "words.months.april",
  "words.months.may",
  "words.months.june",
  "words.months.july",
  "words.months.august",
  "words.months.september",
  "words.months.october",
  "words.months.november",
  "words.months.december",
];

/// Stands for the backticks around a name until the text is whole, for one that begins with a name keeps its small
/// letter. `written_out` leaves none in what a stranger has said.
const QUOTE: char = '\0';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ago(Option<(u64, &'static str)>);

impl Ago {
  pub fn of(at: u64, now: u64) -> Self {
    let past = now.saturating_sub(at);
    Self(Some(match past {
      _ if past < MINUTE => return Self(None),
      _ if past < HOUR => (past / MINUTE, "words.ago.minutes"),
      _ if past < DAY => (past / HOUR, "words.ago.hours"),
      _ if past < 7 * DAY => (past / DAY, "words.ago.days"),
      _ if past < 60 * DAY => (past / (7 * DAY), "words.ago.weeks"),
      _ if past < 365 * DAY => (past / (30 * DAY), "words.ago.months"),
      _ => (past / (365 * DAY), "words.ago.years"),
    }))
  }
}

impl Words {
  pub fn ago(&self, ago: Ago) -> Arc<str> {
    match ago.0 {
      None => self.t("words.ago.now"),
      Some((many, unit)) => self.t_count(unit, whole(many)),
    }
  }

  pub fn used(&self, ago: Option<Ago>) -> Arc<str> {
    let Some(Ago(ago)) = ago else {
      return self.t("words.used.never");
    };
    let Some((many, unit)) = ago else {
      return self.t("words.used.now");
    };
    let key = match unit {
      "words.ago.minutes" => "words.used.minutes",
      "words.ago.hours" => "words.used.hours",
      "words.ago.days" => "words.used.days",
      "words.ago.weeks" => "words.used.weeks",
      "words.ago.months" => "words.used.months",
      _ => "words.used.years",
    };
    self.t_count(key, whole(many))
  }

  pub fn took(&self, millis: u64) -> Arc<str> {
    let seconds = (millis / SECOND).max(1);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let hours_say = || self.t_count("words.took.hours", whole(hours));
    let minutes_say = || self.t_count("words.took.minutes", whole(minutes));
    let seconds_say = || self.t_count("words.took.seconds", whole(seconds));
    match (hours, minutes, seconds) {
      (0, 0, _) => seconds_say(),
      (0, _, 0) => minutes_say(),
      (0, ..) => self.t_args(
        "words.took.minutes_and_seconds",
        [("minutes", minutes_say()), ("seconds", seconds_say())],
      ),
      (_, 0, _) => hours_say(),
      _ => self.t_args(
        "words.took.hours_and_minutes",
        [("hours", hours_say()), ("minutes", minutes_say())],
      ),
    }
  }

  pub fn back(&self, until: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    self.over(&BACK, until, now, zone)
  }

  pub fn until(&self, until: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    self.over(&UNTIL, until, now, zone)
  }

  pub(crate) fn over(&self, says: &Until, until: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    let (until, now) = (local(until, zone), local(now, zone));
    let time = until.strftime("%H:%M").to_string();
    let key = match (until.date() - now.date()).get_days() {
      ..=0 => says.today,
      1 => says.tomorrow,
      // In a week it is the same day again, which would be taken for today.
      2..=6 => says.from_monday[until.weekday().to_monday_zero_offset() as usize],
      _ => return self.on_a_day(says.later, &until),
    };
    self.t_args(key, [("time", time)])
  }

  fn on_a_day(&self, key: &str, at: &ZonedDateTime) -> Arc<str> {
    let values = [
      ("day", at.day().to_string()),
      ("month", self.t(MONTHS[at.month() as usize - 1]).to_string()),
      ("time", at.strftime("%H:%M").to_string()),
    ];
    self.t_args(key, values)
  }

  /// `None` for the agent of the chat itself.
  pub fn asked_by(&self, who: &Who) -> Option<Arc<str>> {
    let of = who.helper_of.as_ref()?;
    Some(self.t_args("words.asked_by", [("helper", &who.agent), ("agent", of)]))
  }

  pub fn helper(&self, name: &str, agent: &str) -> Arc<str> {
    self.t_args("words.helper", [("name", name), ("agent", agent)])
  }

  pub fn short(&self, number: u64) -> Arc<str> {
    match number {
      0..1000 => self.number(whole(number)).into(),
      1000..999_500 => self.in_units("words.short.thousands", number, 1000),
      _ => self.in_units("words.short.millions", number, 1_000_000),
    }
  }

  pub fn size(&self, bytes: u64) -> Arc<str> {
    match bytes {
      0..1000 => self.t_count("words.size.bytes", whole(bytes)),
      1000..999_500 => self.in_units("words.size.kilobytes", bytes, 1000),
      999_500..999_500_000 => self.in_units("words.size.megabytes", bytes, 1_000_000),
      _ => self.in_units("words.size.gigabytes", bytes, 1_000_000_000),
    }
  }

  /// In the unit of all of it, which is said only once.
  pub fn size_of(&self, done: u64, all: u64) -> Arc<str> {
    let unit = match all {
      0..1000 => 10,
      1000..999_500 => 1000,
      999_500..999_500_000 => 1_000_000,
      _ => 1_000_000_000,
    };
    let done = match unit {
      10 => self.number(whole(done)),
      unit => self.count_of(done, unit),
    };
    self.t_args("words.size.of", [("done", &*done), ("all", &*self.size(all))])
  }

  fn in_units(&self, key: &str, number: u64, unit: u64) -> Arc<str> {
    self.t_args(key, [("number", self.count_of(number, unit))])
  }

  fn count_of(&self, number: u64, unit: u64) -> String {
    let (units, tenths) = rounded(number, unit);
    let units = self.number(whole(units));
    match tenths {
      0 => units,
      tenths => format!("{units}{}{tenths}", self.t("words.point")),
    }
  }

  /// One that nobody knows is a word of the agent, and stays as it is.
  pub fn effort(&self, effort: &str) -> Arc<str> {
    self.t(match effort {
      "low" => "words.effort.low",
      "medium" => "words.effort.medium",
      "high" => "words.effort.high",
      "xhigh" => "words.effort.extra_high",
      "max" => "words.effort.max",
      "persistent" => "words.effort.persistent",
      other => return other.into(),
    })
  }

  pub fn mode(&self, mode: Mode) -> Arc<str> {
    self.t(match mode {
      Mode::Read => "words.mode.read",
      Mode::Write => "words.mode.write",
      Mode::Autopilot => "words.mode.autopilot",
    })
  }

  pub fn mode_says(&self, mode: Mode) -> Arc<str> {
    self.t(match mode {
      Mode::Read => "words.mode_says.read",
      Mode::Write => "words.mode_says.write",
      Mode::Autopilot => "words.mode_says.autopilot",
    })
  }

  pub fn chat_name(&self, chat: &Listed) -> Arc<str> {
    match chat.title.as_str() {
      "" => self.t("words.new_chat"),
      title => title.into(),
    }
  }

  /// Ready to be shown: what comes from strangers is written out in it.
  pub fn told(&self, told: &Told) -> Arc<str> {
    without_quotes(&self.with_quotes(told)).into()
  }

  fn with_quotes(&self, told: &Told) -> String {
    let Some(said) = self.translated(told) else {
      return quotes_marked(&written_out(&told.sentence));
    };
    let was_made_whole = told.clone().whole().sentence == told.sentence;
    match was_made_whole {
      true => Told::said(said).whole().sentence,
      false => said,
    }
  }

  /// A saved chat can have the key of another version, or one that has got another place since.
  fn translated(&self, told: &Told) -> Option<String> {
    let many = match told.values.get(COUNT) {
      Some(Value::Number(many)) => Some(whole(*many)),
      _ => None,
    };
    let text = self.of_the_runner(&told.key, many)?;
    let mut said = String::new();
    for part in parts(&quotes_marked(&text)) {
      let name = match part {
        Part::Text(text) => {
          said.push_str(&text);
          continue;
        }
        Part::Place(name) => name,
      };
      let is_quoted = said.matches(QUOTE).count() % 2 == 1;
      match told.values.get(&name)? {
        Value::Number(number) => said.push_str(&self.number(whole(*number))),
        Value::Text(text) if is_quoted => said.push_str(&written_out(text)),
        Value::Text(text) => said.push_str(&quotes_marked(&written_out(text))),
        Value::Told(told) => said.push_str(&self.with_quotes(told)),
      }
    }
    Some(said)
  }
}

pub(crate) fn whole(number: u64) -> usize {
  usize::try_from(number).unwrap_or(usize::MAX)
}

pub(crate) fn local(millis: u64, zone: &TimeZone) -> ZonedDateTime {
  let millis = i64::try_from(millis).unwrap_or(i64::MAX);
  Timestamp::from_millisecond(millis)
    .unwrap_or(Timestamp::MAX)
    .to_zoned_datetime(zone.clone())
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

fn rounded(number: u64, unit: u64) -> (u64, u64) {
  // To add half a unit first would be too much for the largest numbers.
  let rounded = |unit: u64| number / unit + u64::from(number % unit >= unit / 2);
  let tenths = rounded(unit / 10);
  match (tenths / 10, tenths % 10) {
    (units, tenths) if units < 10 && tenths > 0 => (units, tenths),
    _ => (rounded(unit), 0),
  }
}

pub fn in_lines(text: &str) -> String {
  let lines: Vec<_> = text.trim_end().lines().map(written_out).collect();
  lines.join("\n")
}

pub fn in_one_line(text: &str) -> String {
  written_out(text).replace(['\n', '\r', '\t'], " ")
}

pub fn agent_symbol(agent: &str) -> &'static str {
  match agent {
    "Claude Code" => "claude",
    "Codex" => "codex",
    _ if agent.starts_with('/') => "sparkles",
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

pub fn mode_symbol(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "eye",
    Mode::Write => "pencil",
    Mode::Autopilot => "chevrons-right",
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
    Some("csv" | "tsv") => "file",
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

/// Of the runner's computer, so it is only a text here.
pub fn is_absolute(path: &str) -> bool {
  let has_drive = path.as_bytes().get(1) == Some(&b':') && path.starts_with(|first: char| first.is_ascii_alphabetic());
  has_drive || path.starts_with(['/', '\\'])
}

/// lurq keeps the room of a letter that it cuts, and what stands behind it would be too far away.
pub(crate) fn beginning_that_fits(text: &str, fits: impl Fn(&str) -> bool) -> String {
  if fits(text) {
    return text.to_owned();
  }
  let cut = |end: usize| format!("{}…", text[..end].trim_end());
  let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
  let many = ends.partition_point(|end| fits(&cut(*end)));
  cut(ends.get(many.saturating_sub(1)).copied().unwrap_or_default())
}

pub fn short_path(path: &str, most: usize) -> String {
  path_that_fits(path, |short| short.chars().count() <= most)
}

pub fn path_that_fits(path: &str, fits: impl Fn(&str) -> bool) -> String {
  if fits(path) {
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
    if fits(&short) {
      return short;
    }
  }
  // Not even the last name fits: its end is kept, for that says what kind of file it is.
  let mut ends = path.char_indices().map(|(at, _)| format!("…{}", &path[at..]));
  ends.find(|end| fits(end)).unwrap_or_else(|| "…".to_owned())
}

fn without_quotes(text: &str) -> String {
  text.replace(QUOTE, "")
}

fn quotes_marked(text: &str) -> String {
  let mut marked = String::with_capacity(text.len());
  let mut rest = text;
  while let Some((before, name, after)) = quoted(rest) {
    marked.push_str(before);
    marked.push(QUOTE);
    marked.push_str(name);
    marked.push(QUOTE);
    rest = after;
  }
  marked.push_str(rest);
  marked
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
