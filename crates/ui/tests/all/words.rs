use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use jiff::Timestamp;
use lurq::app::App;
use serde_json::Value as Json;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{Listed, Now};
use simpleharness_link::later::{End, Every, Times};
use simpleharness_link::question::Who;
use simpleharness_link::told;
use simpleharness_link::told::{Told, Value};
use simpleharness_ui::i18n::{self, Texts, Words};
use simpleharness_ui::screen::{self, time};
use simpleharness_ui::words::Ago;
use simpleharness_ui::{theme, words};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

const UKRAINIAN: Texts = Texts {
  language: "uk",
  json_by_file: &[
    (
      "words",
      r#"{
        "ago": { "minutes": { "one": "{{count}} хв", "few": "{{count}} хв", "many": "{{count}} хв" } },
        "asked_by": "{{helper}} для {{agent}}",
        "back": { "monday": "знову в понеділок о {{time}}", "later": "знову {{day}} {{month}} о {{time}}" },
        "months": { "march": "березня" },
        "point": ",",
        "size": {
          "bytes": { "one": "{{count}} байт", "few": "{{count}} байти", "many": "{{count}} байтів" },
          "megabytes": "{{number}} МБ"
        },
        "thousands": "\u00a0",
        "took": {
          "hours": { "one": "{{count}} година", "few": "{{count}} години", "many": "{{count}} годин" },
          "hours_and_minutes": "{{hours}} і {{minutes}}",
          "minutes": { "one": "{{count}} хвилина", "few": "{{count}} хвилини", "many": "{{count}} хвилин" }
        },
        "until": { "monday": "до понеділка, {{time}}", "later": "до {{day}} {{month}}, {{time}}" }
      }"#,
    ),
    (
      "runner",
      r#"{
        "account": {
          "has_that_name": "Обліковий запис `{{name}}` у {{agent}} вже є.",
          "has_no_key": "у {{agent}}\u00a0немає ключа"
        },
        "chat": { "not_begun": "Агент не почав ({{why}})." },
        "file": { "gone": "`{{file}}` зник" },
        "server": {
          "no_answer": {
            "one": "Сервер не відповів за {{count}} секунду.",
            "few": "Сервер не відповів за {{count}} секунди.",
            "many": "Сервер не відповів за {{count}} секунд."
          }
        }
      }"#,
    ),
  ],
};

pub fn english() -> Words {
  let app = App::new();
  i18n::install(&app, &[]);
  Words::of_app(&app)
}

fn ukrainian() -> Words {
  let app = App::new();
  i18n::install(&app, &[UKRAINIAN]);
  i18n::speak(&app, "uk");
  Words::of_app(&app)
}

#[test]
fn words_how_long_ago_something_was() {
  let (now, says) = (screen::now(), english());
  for (past, said) in [
    (0, "now"),
    (59 * SECOND, "now"),
    (MINUTE, "1m"),
    (4 * MINUTE + 59 * SECOND, "4m"),
    (HOUR, "1h"),
    (23 * HOUR + 59 * MINUTE, "23h"),
    (DAY, "1d"),
    (6 * DAY, "6d"),
    (7 * DAY, "1w"),
    (6 * 7 * DAY, "6w"),
    (59 * DAY, "8w"),
    (60 * DAY, "2mo"),
    (364 * DAY, "12mo"),
    (365 * DAY, "1y"),
    (800 * DAY, "2y"),
  ] {
    assert_eq!(&*says.ago(Ago::of(now - past, now)), said, "{past}");
  }
  // The clock of the runner's computer can be ahead of ours.
  assert_eq!(&*says.ago(Ago::of(now + HOUR, now)), "now");
}

#[test]
fn words_how_long_something_took() {
  let says = english();
  for (time, said) in [
    (0, "1 s"),
    (999, "1 s"),
    (48 * SECOND + 900, "48 s"),
    (MINUTE, "1 min"),
    (74 * SECOND, "1 min 14 s"),
    (3 * MINUTE, "3 min"),
    (59 * MINUTE + 59 * SECOND, "59 min 59 s"),
    (HOUR, "1 h"),
    (HOUR + 30 * SECOND, "1 h"),
    (HOUR + 5 * MINUTE, "1 h 5 min"),
    (30 * HOUR, "30 h"),
  ] {
    assert_eq!(&*says.took(time), said, "{time}");
  }
}

#[test]
fn words_who_asks_for_whom() {
  let who = |agent: &str, helper_of: Option<&str>| Who {
    agent: agent.to_owned(),
    helper_of: helper_of.map(str::to_owned),
    helper: helper_of.map(|_| 1),
    script: None,
  };
  let (helper, agent) = (who("DeepSeek", Some("Claude Code")), who("Claude Code", None));
  let says = english();
  assert_eq!(says.asked_by(&helper).as_deref(), Some("DeepSeek, for Claude Code"));
  assert_eq!(says.asked_by(&agent), None);
}

#[test]
fn words_when_a_limit_is_over() {
  // A Thursday.
  let (now, zone, says) = (screen::now(), screen::zone(), english());
  for (until, back, in_a_sentence) in [
    ("2026-03-12 16:00", "back at 16:00", "until 16:00"),
    ("2026-03-12 23:59", "back at 23:59", "until 23:59"),
    ("2026-03-13 00:00", "back tomorrow at 00:00", "until tomorrow at 00:00"),
    ("2026-03-13 09:00", "back tomorrow at 09:00", "until tomorrow at 09:00"),
    (
      "2026-03-14 09:00",
      "back on Saturday at 09:00",
      "until Saturday at 09:00",
    ),
    ("2026-03-16 09:00", "back on Monday at 09:00", "until Monday at 09:00"),
    (
      "2026-03-18 09:00",
      "back on Wednesday at 09:00",
      "until Wednesday at 09:00",
    ),
    // Another Thursday, which would be taken for today.
    (
      "2026-03-19 09:00",
      "back on 19 March at 09:00",
      "until 19 March at 09:00",
    ),
    (
      "2027-01-04 09:00",
      "back on 4 January at 09:00",
      "until 4 January at 09:00",
    ),
  ] {
    let until = time(until);
    assert_eq!(&*says.back(until, now, &zone), back);
    assert_eq!(&*says.until(until, now, &zone), in_a_sentence);
  }
}

#[test]
fn words_when_a_planned_message_goes() {
  let (thursday, zone, says) = (screen::now(), screen::zone(), english());
  let times = |next: &str, every, end: Option<(&str, u32)>| Times {
    next: time(next),
    every,
    clock: "09:00".to_owned(),
    end: end.map(|(last, times_left)| End {
      last: time(last),
      times_left,
    }),
  };
  let half_hours = Some(Every::Minutes(30));
  for (next, every, said, with_the_next) in [
    ("2026-03-12 18:30", None, "today at 18:30", ""),
    ("2026-03-13 09:00", None, "tomorrow at 9:00", ""),
    ("2026-03-14 00:05", None, "on Saturday at 0:05", ""),
    ("2026-03-19 09:00", None, "on 19 March at 9:00", ""),
    ("2026-12-28 09:00", None, "on 28 December at 9:00", ""),
    ("2027-01-01 09:00", None, "on 1 January 2027 at 9:00", ""),
    ("2027-03-12 09:00", None, "on 12 March 2027 at 9:00", ""),
    ("2026-03-11 23:00", None, "on 11 March at 23:00", ""),
    (
      "2026-03-13 09:00",
      Some(Every::Day),
      "every day at 9:00",
      ", next tomorrow",
    ),
    // On the night in which summer time begins `next` is another time.
    (
      "2026-03-16 10:00",
      Some(Every::Weekday),
      "every weekday at 9:00",
      ", next on Monday",
    ),
    (
      "2026-03-19 09:00",
      Some(Every::Day),
      "every day at 9:00",
      ", next on 19 March",
    ),
    ("2026-03-12 14:50", half_hours, "every 30 minutes", ", next at 14:50"),
    (
      "2026-03-13 00:20",
      half_hours,
      "every 30 minutes",
      ", next tomorrow at 0:20",
    ),
    (
      "2026-03-12 14:50",
      Some(Every::Minutes(90)),
      "every 90 minutes",
      ", next at 14:50",
    ),
    (
      "2026-03-12 14:50",
      Some(Every::Minutes(60)),
      "every hour",
      ", next at 14:50",
    ),
    (
      "2026-03-14 14:50",
      Some(Every::Minutes(720)),
      "every 12 hours",
      ", next on Saturday at 14:50",
    ),
  ] {
    let times = times(next, every, None);
    assert_eq!(&*says.planned(&times, thursday, &zone), said);
    let whole = format!("{said}{with_the_next}");
    assert_eq!(&*says.planned_with_the_next(&times, thursday, &zone), whole);
    assert_eq!(says.planned_end(&times, thursday, &zone), None);
  }
  for (every, many, last, said) in [
    (Every::Weekday, 5, "2026-03-18 09:00", "5 times, the last on Wednesday"),
    (Every::Day, 1, "2026-03-13 09:00", "once, tomorrow"),
    (
      Every::Minutes(30),
      6,
      "2026-03-12 17:20",
      "6 times, the last today at 17:20",
    ),
    (
      Every::Weekday,
      200,
      "2027-03-11 09:00",
      "200 times, the last on 11 March 2027",
    ),
  ] {
    let times = times(last, Some(every), Some((last, many)));
    assert_eq!(says.planned_end(&times, thursday, &zone).as_deref(), Some(said));
  }
  for (at, said) in [
    ("2026-03-12 09:00", "today at 9:00"),
    ("2026-03-11 09:00", "yesterday at 9:00"),
    ("2026-03-06 18:30", "Friday at 18:30"),
    ("2026-03-05 18:30", "5 March at 18:30"),
    ("2025-12-31 18:30", "31 December 2025 at 18:30"),
    ("2026-03-13 09:00", "tomorrow at 9:00"),
    ("2026-03-14 09:00", "Saturday at 9:00"),
  ] {
    assert_eq!(&*says.for_time(time(at), thursday, &zone), said);
  }
  for (at, said) in [
    ("2026-03-12 09:00", "as of 9:00"),
    ("2026-03-11 09:00", "as of yesterday at 9:00"),
    ("2026-03-05 18:30", "as of 5 March at 18:30"),
    ("2025-12-31 18:30", "as of 31 December 2025 at 18:30"),
  ] {
    assert_eq!(&*says.as_of_time(time(at), thursday, &zone), said);
  }
}

#[test]
fn words_that_ask_say_when_a_series_begins_later_than_it_sounds() {
  let (zone, says) = (screen::zone(), english());
  let (thursday, friday, saturday) = ("2026-03-12 14:20", "2026-03-13 14:20", "2026-03-14 14:20");
  let half_hours = Some(Every::Minutes(30));
  let (day, weekday) = (Some(Every::Day), Some(Every::Weekday));
  for (now, next, every, said) in [
    (thursday, "2026-03-12 18:00", None, "today at 18:00"),
    (thursday, "2026-03-13 09:00", None, "tomorrow at 9:00"),
    // No word stands there twice, such as "Go on on Saturday".
    (thursday, "2026-03-14 09:00", None, "Saturday at 9:00"),
    (thursday, "2026-12-28 09:00", None, "28 December at 9:00"),
    (thursday, "2027-12-28 09:00", None, "28 December 2027 at 9:00"),
    (thursday, "2026-03-12 18:00", day, "every day at 18:00"),
    (thursday, "2026-03-13 09:00", day, "every day at 9:00"),
    (thursday, "2026-03-13 14:20", day, "every day at 14:20"),
    (
      thursday,
      "2026-03-13 18:00",
      day,
      "every day at 18:00, first tomorrow at 18:00,",
    ),
    (
      thursday,
      "2026-03-14 09:00",
      day,
      "every day at 9:00, first on Saturday at 9:00,",
    ),
    (friday, "2026-03-16 09:00", weekday, "every weekday at 9:00"),
    (saturday, "2026-03-16 18:00", weekday, "every weekday at 18:00"),
    (
      saturday,
      "2026-03-17 18:00",
      weekday,
      "every weekday at 18:00, first on Tuesday at 18:00,",
    ),
    (
      thursday,
      "2026-03-12 14:50",
      half_hours,
      "every 30 minutes, first today at 14:50,",
    ),
    (
      thursday,
      "2027-01-05 03:00",
      half_hours,
      "every 30 minutes, first on 5 January 2027 at 3:00,",
    ),
    // Whoever comes back after days still finds the question.
    (saturday, "2026-03-13 09:00", day, "every day at 9:00"),
    (
      saturday,
      "2026-03-13 09:00",
      half_hours,
      "every 30 minutes, first on 13 March at 9:00,",
    ),
  ] {
    let times = Times {
      next: time(next),
      every,
      clock: next[11..].to_owned(),
      end: None,
    };
    let (key, values) = says.goes_on(&times, time(now), &zone);
    let asks = says.t_args(key, values.into_iter().chain([("message", "Look.".to_owned())]));
    assert_eq!(&*asks, format!("Go on {said} with Look."), "{now}");
  }
}

#[test]
fn words_every_day_and_month_has_its_name() {
  let says = english();
  // A Thursday.
  let (now, zone) = (screen::now(), screen::zone());
  for days in 2..370 {
    let until = now + days * DAY;
    let day = Timestamp::from_millisecond(until as i64).unwrap();
    let day = day.to_zoned_datetime(zone.clone());
    let day = day.strftime(if days < 7 { "%A at %H:%M" } else { "%-d %B at %H:%M" });
    assert_eq!(*says.back(until, now, &zone), format!("back on {day}"));
    assert_eq!(*says.until(until, now, &zone), format!("until {day}"));
  }
}

#[test]
fn words_numbers() {
  for (number, said) in [
    (0, "0"),
    (999, "999"),
    (1000, "1,000"),
    (5000, "5,000"),
    (1_234_567, "1,234,567"),
  ] {
    assert_eq!(words::grouped(number), said);
  }
  let says = english();
  for (number, said) in [
    (0, "0"),
    (820, "820"),
    (999, "999"),
    (1000, "1k"),
    (1549, "1.5k"),
    (9949, "9.9k"),
    (9951, "10k"),
    (93_400, "93k"),
    (200_000, "200k"),
    (999_499, "999k"),
    (999_500, "1M"),
    (1_000_000, "1M"),
    (1_249_999, "1.2M"),
    (12_300_000, "12M"),
  ] {
    assert_eq!(&*says.short(number), said, "{number}");
  }
  assert_eq!(&*says.short(u64::MAX), "18,446,744,073,710M");
  for (bytes, said) in [
    (0, "0 bytes"),
    (1, "1 byte"),
    (820, "820 bytes"),
    (14_200, "14 KB"),
    (3_200_000, "3.2 MB"),
    (999_600_000, "1 GB"),
    (2_500_000_000, "2.5 GB"),
  ] {
    assert_eq!(&*says.size(bytes), said, "{bytes}");
  }
  assert_eq!(&*says.size(u64::MAX), "18,446,744,074 GB");
}

#[test]
fn words_what_is_called_by_a_name() {
  let says = english();
  for (effort, said) in [
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
    ("persistent", "Persistent"),
    ("ultra", "ultra"),
    ("", ""),
  ] {
    assert_eq!(&*says.effort(effort), said);
  }
  for (mode, name, about) in [
    (
      Mode::Read,
      "Workspace read",
      "Reads in the workspace. Asks before anything else.",
    ),
    (
      Mode::Write,
      "Workspace write",
      "Edits there too. Asks before anything else.",
    ),
    (
      Mode::Autopilot,
      "Autopilot",
      "Asks only before it uses a secret, even outside the workspace. Commands aren’t sandboxed.",
    ),
  ] {
    assert_eq!((&*says.mode(mode), &*says.mode_says(mode)), (name, about));
  }
  for (title, said) in [("", "New chat"), ("Fix {{time}}", "Fix {{time}}")] {
    let chat = Listed {
      id: 1,
      project: String::new(),
      title: title.to_owned(),
      begun: 0,
      changed: 0,
      written: 0,
      put_away: false,
      mode: Mode::Read,
      now: Now::Idle,
      ended: None,
      agent_at_work: None,
      last_agent: None,
      over_before: 0,
      still_open: Vec::new(),
      next_planned: None,
      agent_has_planned: false,
      servers: Default::default(),
      missed: None,
      worktree: None,
    };
    assert_eq!(&*says.chat_name(&chat), said);
  }
}

#[test]
fn words_of_another_language() {
  let says = ukrainian();
  let (now, zone) = (screen::now(), screen::zone());
  assert_eq!(&*says.ago(Ago::of(now - 5 * MINUTE, now)), "5 хв");
  assert_eq!(&*says.took(2 * HOUR + MINUTE), "2 години і 1 хвилина");
  assert_eq!(&*says.took(5 * HOUR + 21 * MINUTE), "5 годин і 21 хвилина");
  let monday = time("2026-03-16 09:00");
  assert_eq!(&*says.back(monday, now, &zone), "знову в понеділок о 09:00");
  assert_eq!(&*says.until(monday, now, &zone), "до понеділка, 09:00");
  let later = time("2026-03-19 09:00");
  assert_eq!(&*says.back(later, now, &zone), "знову 19 березня о 09:00");
  assert_eq!(&*says.until(later, now, &zone), "до 19 березня, 09:00");
  assert_eq!(&*says.size(3), "3 байти");
  assert_eq!(&*says.size(3_200_000), "3,2 МБ");
  let helper = Who {
    agent: "DeepSeek".to_owned(),
    helper_of: Some("Codex".to_owned()),
    helper: Some(1),
    script: None,
  };
  assert_eq!(says.asked_by(&helper).as_deref(), Some("DeepSeek для Codex"));
}

#[test]
fn words_every_agent_has_a_symbol() {
  for (agent, symbol) in [
    ("Claude Code", "claude"),
    ("Codex", "codex"),
    ("DeepSeek", "deepseek"),
    ("OpenRouter", "globe"),
    ("", "globe"),
  ] {
    assert_eq!(words::agent_symbol(agent), symbol, "{agent}");
    let named = theme::symbols().filter(|name| *name == symbol).count();
    assert_eq!(named, 1, "{symbol}");
  }
}

#[test]
fn words_paths() {
  for (path, name, folder) in [
    ("src/import/csv.rs", "csv.rs", "src/import"),
    ("AGENTS.md", "AGENTS.md", ""),
    (r"E:\code\ferry-times", "ferry-times", r"E:\code"),
    (r"E:\code\ferry-times\", "ferry-times", r"E:\code"),
    (r"E:\", "E:", ""),
    ("/home/kim/code", "code", "/home/kim"),
    ("/code", "code", ""),
    ("/", "/", ""),
    ("", "", ""),
  ] {
    assert_eq!(words::split_path(path), (name, folder), "{path}");
  }
}

#[test]
fn words_a_long_path_loses_its_middle() {
  let short = "src/import/csv.rs";
  assert_eq!(words::short_path(short, 17), short);
  let long = "src/import/operators/northwind/winter/2026/checked/timetable.rs";
  assert_eq!(words::short_path(long, 40), "src/…/winter/2026/checked/timetable.rs");
  assert_eq!(words::short_path(long, 20), "src/…/timetable.rs");
  let windows = r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand";
  assert_eq!(words::short_path(windows, 34), r"E:\…\winter-2026\checked-by-hand");
  assert_eq!(words::short_path("a-name-that-is-much-too-long.html", 10), "…long.html");
  for most in 0..80 {
    for path in [long, windows, "русские/папки/с/длинными/именами.rs"] {
      let short = words::short_path(path, most);
      assert!(short.chars().count() <= most.max(1), "{short} is longer than {most}");
    }
  }
}

#[test]
fn words_of_the_runner_lose_their_backticks() {
  let says = english();
  for (said, shown) in [
    (
      "There is no API `OpenRouter` any more.",
      "There is no API OpenRouter any more.",
    ),
    (
      "Codex has no model `x`. `codex debug models` lists them.",
      "Codex has no model x. codex debug models lists them.",
    ),
    (
      r"Cannot read `E:\code\a b.txt`: it is gone (`os error 2`)",
      r"Cannot read E:\code\a b.txt: it is gone (os error 2)",
    ),
    ("`a`b` is there", "a`b is there"),
    ("it`s fine", "it`s fine"),
    ("only ` one", "only ` one"),
    ("``", "``"),
    ("`one\ntwo`", "`one\ntwo`"),
    ("", ""),
    ("`exe.\u{202e}txt`", r"exe.\u{202E}txt"),
  ] {
    assert_eq!(&*says.told(&Told::said(said)), shown);
  }
}

fn places(text: &str) -> BTreeSet<String> {
  let begins = text.split("{{").skip(1);
  begins.map(|rest| rest.split("}}").next().unwrap().to_owned()).collect()
}

fn texts(within: &str, of: &Json, found: &mut BTreeMap<String, BTreeSet<String>>) {
  match of {
    Json::Object(of) if of.contains_key("other") => {
      let mut places = places(of["other"].as_str().unwrap());
      places.insert("count".to_owned());
      found.insert(within.to_owned(), places);
    }
    Json::Object(of) => {
      for (name, of) in of {
        texts(&format!("{within}.{name}"), of, found);
      }
    }
    of => drop(found.insert(within.to_owned(), places(of.as_str().unwrap()))),
  }
}

#[test]
fn words_of_the_runner_read_as_its_sentences() {
  let mut found = BTreeMap::new();
  texts("", &serde_json::from_str(told::ENGLISH).unwrap(), &mut found);
  assert!(found.len() > 200, "only {} are found", found.len());
  let says = english();
  for (key, places) in &found {
    for (count, name) in [(1_u64, "codex"), (3, "C:/a\u{202e}b"), (0, "it is gone.")] {
      let mut places = places.iter();
      let values: [(&str, Value); 4] = std::array::from_fn(|_| match places.next().map(String::as_str) {
        Some("count") => ("count", count.into()),
        Some(place) => (place, name.into()),
        None => ("", "".into()),
      });
      assert_eq!(places.next(), None, "{key}");
      let told = Told::new(&key[1..], values);
      let around = told!("chat.not_begun", why = &told);
      let begins_with_it = told!("server.and_says", what = &told, said = name);
      for told in [told.clone().whole(), told, around, begins_with_it.whole()] {
        assert_eq!(says.told(&told), says.told(&Told::said(&told.sentence)), "{told:?}");
      }
    }
  }
}

#[test]
fn words_of_the_runner_have_backticks_only_within_a_name() {
  let says = english();
  for (told, said) in [
    (
      told!("runner.folder", folder = "C:/a`b", why = "neither `x` nor `y`"),
      "its folder C:/a`b cannot be used: neither x nor y",
    ),
    (
      told!("project.unknown", folder = "Is it `here` or `there`"),
      "There is no project Is it `here` or `there`.",
    ),
    (
      told!("server.other_scheme", scheme = "`ftp`"),
      "The address begins with `ftp`:. One of a server begins with https: or http:.",
    ),
  ] {
    assert_eq!(&*says.told(&told), said);
  }
}

#[test]
fn words_of_the_runner_that_nobody_knows_are_its_sentence() {
  for says in [english(), ukrainian()] {
    let theirs = Told::said("`a\u{202e}b` is gone, says {{who}}");
    assert_eq!(&*says.told(&theirs), "a\\u{202E}b is gone, says {{who}}");
    assert_eq!(&*says.told(&Told::default()), "");
    let of_another_version = Told {
      key: "account.has_grown".to_owned(),
      ..Told::said("The account has grown.")
    };
    assert_eq!(&*says.told(&of_another_version), "The account has grown.");
    let has_a_new_place = Told {
      sentence: "Codex has it already.".to_owned(),
      ..told!("account.has_that_name", agent = "Codex")
    };
    assert_eq!(&*says.told(&has_a_new_place), "Codex has it already.");
    let has_no_number = Told {
      sentence: "It did not answer.".to_owned(),
      ..Told::new("server.no_answer", [])
    };
    assert_eq!(&*says.told(&has_no_number), "It did not answer.");
  }
}

#[test]
fn words_of_the_runner_in_another_language() {
  let says = ukrainian();
  let there = told!("account.has_that_name", agent = "Codex", name = "a`b\u{202e}");
  assert_eq!(&*says.told(&there), "Обліковий запис a`b\\u{202E} у Codex вже є.");
  let slow = told!("server.no_answer", count = 1_234_u64);
  assert_eq!(&*says.told(&slow), "Сервер не відповів за 1\u{a0}234 секунди.");

  let no_key = told!("account.has_no_key", agent = "{{agent}}");
  assert!(no_key.sentence.ends_with("has a sign-in and no key."));
  assert_eq!(&*says.told(&no_key), "У {{agent}}\u{a0}немає ключа.");
  let gone = told!("file.gone", file = "csv.rs");
  assert_eq!(&*says.told(&gone), "csv.rs зник.");

  let within = |why| says.told(&told!("chat.not_begun", why));
  let small = Told {
    sentence: "small and without an end".to_owned(),
    ..no_key
  };
  assert_eq!(
    &*within(Value::from(small)),
    "Агент не почав (у {{agent}}\u{a0}немає ключа)."
  );
  assert_eq!(
    &*within(Value::from(slow)),
    "Агент не почав (Сервер не відповів за 1\u{a0}234 секунди.)."
  );
}

#[test]
fn words_of_the_runner_that_a_language_lacks_end_a_test() {
  let says = ukrainian();
  let ended = catch_unwind(AssertUnwindSafe(|| says.told(&told!("agent.fault"))));
  let why = ended.unwrap_err().downcast::<String>().unwrap();
  assert_eq!(*why, "there is no text `runner.agent.fault` in `uk`");
}
