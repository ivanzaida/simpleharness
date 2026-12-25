use std::sync::Arc;

use jiff::civil::{Date, Time as TimeOfDay};
use jiff::{SignedDuration, ZonedDateTime};
use serde::Deserialize;
use serde_json::json;
use simpleharness_link::later::{Every, First, Planned, Times, When};
use simpleharness_link::visible::written_out;

use super::ToolDefinition;
use super::approval::Need;
use super::path::shortened;
use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Tool};
use crate::clock::Clock;
use crate::conversation::{ChatError, MOST_PLANNED, Plans, TakenBack};
use crate::times::{At, LEAST_MINUTES, Last, Rule, Wrong, clock};

pub(crate) const NAME: &str = "schedule";

const DAYS_WITHOUT_AN_END: i64 = 7;
const MOST_DAYS: i64 = 366;
const MINUTES_OF_A_DAY: u32 = 24 * 60;
const MOST_TIMES: u32 = 10_000;
const MOST_BYTES: usize = 32 * 1024;
const LISTED: usize = 200;

const TOO_LATE: &str = "This time was over before the user had said yes, so nothing was planned. Take a later one, and call the \
                        tool again.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  action: Action,
  message: Option<String>,
  at: Option<String>,
  every: Option<String>,
  until: Option<String>,
  times: Option<u32>,
  number: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
  Plan,
  List,
  TakeBack,
}

pub struct Schedule {
  plans: Plans,
  clock: Arc<dyn Clock>,
}

impl Schedule {
  pub fn new(plans: Plans, clock: Arc<dyn Clock>) -> Self {
    Self { plans, clock }
  }
}

impl Tool for Schedule {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: "Sends a message to yourself in this chat at a later time, once or again and again, as a reminder, a timer or a \
         regular look at something. When its time comes, it begins a turn if you are not at work, also if the user is not \
         there. `plan` asks the user first, with the whole message. `list` says what is planned in this chat and what time \
         it is now. `take_back` ends what an agent has planned; what the user has planned is theirs. It goes only while \
         this computer is on and awake: what is more than ten minutes late is not sent. For a command that runs in the \
         background use the tools for that, and do not plan to look at it every few minutes."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "action": {"type": "string", "enum": ["plan", "list", "take_back"]},
          "message": {
            "type": "string",
            "description": "For `plan`: all that you have to know and do then, for somebody who has forgotten this moment.",
          },
          "at": {
            "type": "string",
            "description": "For `plan`: when it goes, or goes first. `2026-12-10T09:00`, `09:00` for the next time that the \
                            clock says so, or `in 30 minutes`, a year ahead at the most. It is the clock of this computer, without \
                            a time zone.",
          },
          "every": {
            "type": "string",
            "description": format!(
              "For `plan`, to repeat it: `day`, `weekday` for Monday to Friday, or `30 minutes`, {LEAST_MINUTES} at least. \
               `day` and `weekday` need `at`."
            ),
          },
          "until": {
            "type": "string",
            "description": format!(
              "The last day of what repeats, `2026-12-16`, or a day and a time. Without this and `times` it ends after \
               {DAYS_WITHOUT_AN_END} days."
            ),
          },
          "times": {"type": "integer", "minimum": 1, "description": "How often it goes in all, in place of `until`."},
          "number": {"type": "integer", "description": "For `take_back`: the number that `plan` or `list` has given."},
        },
        "required": ["action"],
        "additionalProperties": false,
      }),
    }
  }

  fn on_demand(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let given: Arguments = arguments(call.arguments)?;
    let (plans, clock) = (self.plans.clone(), self.clock.clone());
    match given.action {
      Action::List => Ok(Plan {
        needs: Vec::new(),
        act: Act::look(move |_| Ok(listed(&plans.all(), &clock.now()))),
      }),
      Action::TakeBack => {
        let number = given
          .number
          .ok_or("`number` is missing. `list` says which there are.")?;
        Ok(Plan {
          needs: Vec::new(),
          act: Act::run(take_back(plans, clock, number)),
        })
      }
      Action::Plan => {
        // The question and what is planned after the yes have to mean the same times.
        let now = call.asked_at.get_or_init(|| clock.now());
        if plans.all().len() >= MOST_PLANNED {
          return Err(format!(
            "Nothing was planned: {MOST_PLANNED} messages are planned in this chat already, and that is the most. `list` says which \
             there are, and `take_back` ends one that an agent has planned."
          ));
        }
        let message = message(given.message.as_deref())?;
        let (rule, times) = rule(&given, now)?;
        Ok(Plan {
          needs: vec![Need::Later {
            message: message.clone(),
            times,
          }],
          act: Act::run(plan(plans, clock, message, rule)),
        })
      }
    }
  }
}

async fn plan(plans: Plans, clock: Arc<dyn Clock>, message: String, rule: Rule) -> Result<Answer, String> {
  let now = clock.now();
  match plans.plan(message, rule, &now).await {
    Ok(planned) => {
      let Planned { number, times, .. } = planned;
      Ok(
        format!(
          "Planned with the number {number}: it goes {}. {}",
          goes(&times, &now),
          it_is(&now)
        )
        .into(),
      )
    }
    Err(ChatError::Later(_)) => Err(TOO_LATE.into()),
    Err(error) => Err(format!("Nothing was planned. {}", error.told().whole().sentence)),
  }
}

async fn take_back(plans: Plans, clock: Arc<dyn Clock>, number: u64) -> Result<Answer, String> {
  match plans.take_back(number).await {
    Ok(TakenBack::Planned(planned)) => {
      let goes = goes(&planned.times, &clock.now());
      Ok(format!("Taken back. It would have gone {goes}.").into())
    }
    Ok(TakenBack::OfThePerson) => Err("The user has planned this one, so only they take it out.".into()),
    Ok(TakenBack::NotThere) => Err(format!(
      "No message with the number {number} is planned in this chat. It may have gone. `list` says which there are."
    )),
    Err(error) => Err(error.told().whole().sentence),
  }
}

fn message(given: Option<&str>) -> Result<String, String> {
  let message = written_out(given.unwrap_or_default().trim()).into_owned();
  match message.len() {
    0 => Err("`message` is missing. Say in it what you have to do then.".into()),
    1..=MOST_BYTES => Ok(message),
    bytes => Err(format!(
      "`message` has {bytes} bytes, and {MOST_BYTES} is the most. Put the rest into a file, and name that."
    )),
  }
}

fn rule(given: &Arguments, now: &ZonedDateTime) -> Result<(Rule, Times), String> {
  let every = given.every.as_deref().map(every).transpose()?;
  let first = match (given.at.as_deref(), every) {
    (Some(at), _) => first(at, now)?,
    (None, Some(Every::Minutes(minutes))) => First::InMinutes(minutes),
    (None, Some(Every::Day | Every::Weekday)) => {
      return Err("Say in `at` at which time it goes, such as `09:00`.".into());
    }
    (None, None) => return Err("Say in `at` when it goes, or in `every` how often.".into()),
  };
  let (said, zone) = (|wrong| said(&wrong, now), now.time_zone());
  let rule = Rule::of(&When { first, every }, now).map_err(said)?;
  let last = match (given.until.as_deref(), given.times) {
    (None, None) if every.is_none() => None,
    _ if every.is_none() => {
      return Err("`until` and `times` are for what repeats. Say in `every` how often it goes.".into());
    }
    (Some(_), Some(_)) => return Err("Give either `until` or `times`.".into()),
    (Some(until), None) => Some(Last::At(At::Clock(self::until(until)?))),
    (None, Some(times)) if times > MOST_TIMES => return Err(format!("`times` can be {MOST_TIMES} at the most.")),
    (None, Some(times)) => Some(Last::After { times }),
    (None, None) => {
      let week = now
        .timestamp()
        .checked_add(SignedDuration::from_hours(24 * DAYS_WITHOUT_AN_END));
      Some(Last::At(At::Moment(week.map_err(|_| said(Wrong::TooFar))?)))
    }
  };
  let rule = match last {
    Some(last) => rule.ending(last, zone).map_err(said)?,
    None => rule,
  };
  let (_, next) = rule.begun(now).ok_or_else(|| said(Wrong::Never))?;
  let times = rule.times(&next, zone);
  let last = times.end.as_ref().map_or(times.next, |end| end.last);
  let most = now.timestamp().as_millisecond() + MOST_DAYS * 24 * 60 * 60 * 1000;
  match i64::try_from(last).is_ok_and(|last| last <= most) {
    true => Ok((rule, times)),
    false if rule.repeats() => Err("What repeats ends after a year at the latest. Take an earlier end.".into()),
    false => Err(format!(
      "Nothing was planned: {} is more than a year away. {}",
      next.clock.strftime(DAY),
      it_is(now)
    )),
  }
}

fn first(at: &str, now: &ZonedDateTime) -> Result<First, String> {
  let at = at.trim();
  if let Some(minutes) = at.strip_prefix("in ").and_then(minutes) {
    return Ok(First::InMinutes(minutes));
  }
  if let Ok(time) = TimeOfDay::strptime("%H:%M", at) {
    let today = now.date();
    let day = match time > now.time() {
      true => today,
      false => today.tomorrow().unwrap_or(today),
    };
    return Ok(First::At(format!("{day}T{}", time.strftime("%H:%M"))));
  }
  let without_seconds = match at.matches(':').count() {
    2 => at.strip_suffix(":00").unwrap_or(at),
    _ => at,
  };
  Ok(First::At(without_seconds.replacen(' ', "T", 1)))
}

fn every(said: &str) -> Result<Every, String> {
  let every = match said.trim() {
    "day" => Some(Every::Day),
    "weekday" => Some(Every::Weekday),
    "hour" => Some(Every::Minutes(60)),
    other => minutes(other).and_then(|minutes| match minutes {
      MINUTES_OF_A_DAY => Some(Every::Day),
      // Counted in minutes, it would go an hour later once summer time has begun.
      MINUTES_OF_A_DAY.. if minutes.is_multiple_of(MINUTES_OF_A_DAY) => None,
      minutes => Some(Every::Minutes(minutes)),
    }),
  };
  every.ok_or_else(|| {
    format!(
      "`every` has to be `day`, `weekday`, or minutes or hours such as `30 minutes`, not `{}`.",
      shortened(said.trim())
    )
  })
}

fn minutes(said: &str) -> Option<u32> {
  let said = said.trim();
  let digits = said.len() - said.trim_start_matches(|letter: char| letter.is_ascii_digit()).len();
  let (many, unit) = said.split_at(digits);
  let of_one = match unit.trim() {
    "m" | "min" | "minute" | "minutes" => 1,
    "h" | "hour" | "hours" => 60,
    "day" | "days" => MINUTES_OF_A_DAY,
    _ => return None,
  };
  many.parse::<u32>().ok()?.checked_mul(of_one)
}

/// A day is meant with all that is in it.
fn until(said: &str) -> Result<jiff::civil::DateTime, String> {
  let said = said.trim();
  let day = Date::strptime("%Y-%m-%d", said).map(|day| day.at(23, 59, 59, 0)).ok();
  let until = day.or_else(|| clock(&said.replacen(' ', "T", 1)));
  until.ok_or_else(|| {
    format!(
      "`until` is no day: `{}`. Write it like `2026-12-16` or `2026-12-16T18:00`.",
      shortened(said)
    )
  })
}

fn said(wrong: &Wrong, now: &ZonedDateTime) -> String {
  let why = match wrong {
    Wrong::NoTime(said) => format!(
      "`at` is no day and time: `{}`. Write it like `2026-12-10T09:00`, `09:00` or `in 30 minutes`, without a time zone.",
      shortened(said)
    ),
    Wrong::Over(time) => format!("{} is over.", time.clock.strftime(DAY)),
    Wrong::TooSoon => format!("It can go every {LEAST_MINUTES} minutes, and not more often."),
    Wrong::TooFar => "This is too far away.".into(),
    Wrong::Never => format!(
      "It would end before its first time. Without `until` and `times` it ends after {DAYS_WITHOUT_AN_END} days."
    ),
  };
  format!("Nothing was planned: {why} {}", it_is(now))
}

const DAY: &str = "%A, %-d %B %Y, %H:%M";

fn it_is(now: &ZonedDateTime) -> String {
  let zone = now.time_zone().iana_name().map(|zone| format!(" ({zone})"));
  format!("It is {}{} now.", now.strftime(DAY), zone.unwrap_or_default())
}

fn goes(times: &Times, now: &ZonedDateTime) -> String {
  let on = |millis: u64| {
    let at = i64::try_from(millis)
      .ok()
      .and_then(|at| jiff::Timestamp::from_millisecond(at).ok());
    let at = at.unwrap_or_default().to_zoned_datetime(now.time_zone().clone());
    at.strftime(DAY).to_string()
  };
  let next = on(times.next);
  let every = match times.every {
    None => return format!("on {next}"),
    Some(Every::Day) => format!("every day at {}", times.clock),
    Some(Every::Weekday) => format!("every weekday at {}", times.clock),
    Some(Every::Minutes(minutes)) => format!("every {minutes} minutes"),
  };
  match &times.end {
    None => format!("{every}, next on {next}, until the user takes it out"),
    Some(end) if end.times_left == 1 => format!("{every}, once more, on {next}"),
    Some(end) => format!(
      "{every}, next on {next}, {} times, the last on {}",
      end.times_left,
      on(end.last)
    ),
  }
}

fn listed(all: &[Planned], now: &ZonedDateTime) -> Answer {
  let lines = all.iter().map(|planned| {
    let who = planned
      .planned_by
      .as_deref()
      .map_or("the user".into(), |agent| format!("`{agent}`"));
    let begins: String = planned.words.chars().take(LISTED).collect();
    let more = if begins.len() < planned.words.len() { "..." } else { "" };
    format!(
      "- {}, planned by {who}, goes {}: {}{more}\n",
      planned.number,
      goes(&planned.times, now),
      begins.split_whitespace().collect::<Vec<_>>().join(" ")
    )
  });
  let lines: String = lines.collect();
  let what = match lines.is_empty() {
    true => "Nothing is planned in this chat.".into(),
    false => format!("Planned in this chat, by the number of each:\n{lines}"),
  };
  format!("{}\n{what}", it_is(now)).into()
}
