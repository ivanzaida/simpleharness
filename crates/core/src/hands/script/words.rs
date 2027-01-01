use std::time::Duration;

use serde_json::{Map, Value};

use crate::hands::{Area, Button, Point, Trouble};

const WAIT: f64 = 10.0;
const MOST_CLICKS: f64 = 3.0;
const MOST_NOTCHES: f64 = 100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
  Control(u32),
  Point(Point),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
  Auto,
  Text,
  Overview,
  Detail(Area),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
  Look {
    inside: Option<u32>,
    picture: View,
    full: bool,
  },
  Press(u32),
  Set(u32, String),
  Click {
    at: Spot,
    button: Button,
    times: u32,
    keys: String,
  },
  Type(String),
  Key(String),
  Scroll {
    at: Spot,
    down: i32,
    right: i32,
  },
  Drag {
    from: Spot,
    to: Spot,
  },
  WaitFor {
    what: Awaited,
    limit: Duration,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaited {
  Text(String),
  Control(String),
  Gone(String),
}

pub const STEPS: [&str; 9] = [
  "look", "press", "set", "click", "type", "key", "scroll", "drag", "waitFor",
];

/// A model that gets no pictures is told nothing of points.
pub struct Reader<'a> {
  pub word: &'a str,
  pub sees: bool,
}

type Read<T> = Result<T, Trouble>;

impl Reader<'_> {
  pub fn step(&self, given: &[Value]) -> Read<Step> {
    Ok(match self.word {
      "look" => {
        let [options] = self.arguments(given)?;
        let options = self.options(options, &["inside", "picture", "full"])?;
        let full = match options.get("full") {
          None => false,
          Some(Value::Bool(full)) => *full,
          Some(other) => return Err(self.wrong("`full` as true or false", other)),
        };
        let picture = match options.get("picture") {
          None => View::Auto,
          Some(Value::Bool(false)) => View::Text,
          Some(Value::Bool(true)) => View::Overview,
          Some(Value::Array(rect)) => View::Detail(Self::rectangle(rect)?),
          Some(other) => return Err(self.wrong("`picture` as true, false or [x, y, width, height]", other)),
        };
        Step::Look {
          inside: options.get("inside").map(|inside| self.control(inside)).transpose()?,
          picture,
          full,
        }
      }
      "press" => {
        let [control] = self.arguments(given)?;
        Step::Press(self.control(control)?)
      }
      "set" => {
        let [control, value] = self.arguments(given)?;
        let control = self.control(control)?;
        let value = match value {
          Value::String(text) => text.clone(),
          Value::Number(_) | Value::Bool(_) => value.to_string(),
          other => return Err(self.wrong("the number of a control and then its new value, a string", other)),
        };
        Step::Set(control, value)
      }
      "click" => {
        let [at, options] = self.arguments(given)?;
        let at = self.spot(at)?;
        let options = self.options(options, &["button", "times", "keys"])?;
        Step::Click {
          at,
          button: match options.get("button").map(Value::as_str) {
            None | Some(Some("left")) => Button::Left,
            Some(Some("right")) => Button::Right,
            Some(Some("middle")) => Button::Middle,
            Some(_) => {
              return Err(refused(
                "`click` takes `button` as \"left\", \"right\" or \"middle\".".into(),
              ));
            }
          },
          times: options
            .get("times")
            .map_or(Ok(1), |times| self.count("times", times, MOST_CLICKS))? as u32,
          keys: match options.get("keys") {
            None => String::new(),
            Some(keys) => self.text(keys, "`keys` as a string, such as \"ctrl\"")?,
          },
        }
      }
      "type" => {
        let [text] = self.arguments(given)?;
        match text {
          Value::Number(number) => Step::Type(number.to_string()),
          other => Step::Type(self.text(other, "the text to type, a string")?),
        }
      }
      "key" => {
        let [key] = self.arguments(given)?;
        Step::Key(self.text(key, "a key as a string, such as \"enter\" or \"ctrl+s\"")?)
      }
      "scroll" => {
        let [at, options] = self.arguments(given)?;
        let at = self.spot(at)?;
        let options = self.options(options, &["down", "up", "left", "right"])?;
        let notches = |name| match options.get(name) {
          None => Ok(0),
          Some(notches) => self.count(name, notches, MOST_NOTCHES),
        };
        let (down, right) = (notches("down")? - notches("up")?, notches("right")? - notches("left")?);
        if (down, right) == (0, 0) {
          return Err(refused(
            "`scroll` takes how far as well, in notches of the wheel: `down`, `up`, `left` or `right`, such as { down: 5 }."
              .into(),
          ));
        }
        Step::Scroll { at, down, right }
      }
      "drag" => {
        let [from, to] = self.arguments(given)?;
        Step::Drag {
          from: self.spot(from)?,
          to: self.spot(to)?,
        }
      }
      "waitFor" => {
        let [what, seconds] = self.arguments(given)?;
        let what = self.awaited(self.options(what, &["text", "control", "gone"])?)?;
        let seconds = match seconds {
          Value::Null => WAIT,
          given => given.as_f64().unwrap_or_default(),
        };
        let limit = Duration::try_from_secs_f64(seconds)
          .ok()
          .filter(|limit| !limit.is_zero());
        let limit =
          limit.ok_or_else(|| refused("`waitFor` takes the seconds as a number above 0, such as 10.".into()))?;
        Step::WaitFor { what, limit }
      }
      other => return Err(unknown(other, &STEPS)),
    })
  }

  /// Those that were left out are [`Value::Null`].
  fn arguments<'v, const MOST: usize>(&self, given: &'v [Value]) -> Read<[&'v Value; MOST]> {
    if given.len() > MOST {
      let many = match MOST {
        0 => "no arguments".into(),
        1 => "one argument".into(),
        most => format!("no more than {most} arguments"),
      };
      return Err(refused(format!("`{}` takes {many}, not {}.", self.word, given.len())));
    }
    let mut all = [&Value::Null; MOST];
    for (place, value) in all.iter_mut().zip(given) {
      *place = value;
    }
    Ok(all)
  }

  pub fn nothing(&self, given: &[Value]) -> Read<()> {
    self.arguments::<0>(given).map(drop)
  }

  pub fn name(&self, given: &[Value], what: &str) -> Read<String> {
    let [name] = self.arguments(given)?;
    self.text(name, what)
  }

  fn text(&self, value: &Value, what: &str) -> Read<String> {
    match value {
      Value::String(text) if !text.is_empty() => Ok(text.clone()),
      other => Err(self.wrong(what, other)),
    }
  }

  fn control(&self, value: &Value) -> Read<u32> {
    number(value).ok_or_else(|| self.wrong("the number of a control, as a look shows it", value))
  }

  fn rectangle(rect: &[Value]) -> Read<Area> {
    let integer = |v: &Value| match v {
      Value::Number(_) => i32::try_from(number(v)?).ok(),
      _ => None,
    };
    if let [x, y, w, h] = rect
      && let [Some(x), Some(y), Some(width), Some(height)] = [x, y, w, h].map(integer)
      && width > 0
      && height > 0
    {
      return Ok(Area { x, y, width, height });
    }
    Err(refused(
      "`picture` takes [x, y, width, height] in whole pixels, with positive width and height.".into(),
    ))
  }

  fn spot(&self, value: &Value) -> Read<Spot> {
    if let Some(number) = number(value) {
      return Ok(Spot::Control(number));
    }
    let point = match value {
      Value::Array(point) => match &**point {
        [x, y] => x.as_f64().zip(y.as_f64()),
        _ => None,
      },
      _ => None,
    };
    match point {
      Some(_) if !self.sees => Err(refused(format!(
        "`{}` takes the number of a control: you get no picture, and without one there are no points.",
        self.word
      ))),
      Some((x, y)) => Ok(Spot::Point(Point {
        x: x.round() as i32,
        y: y.round() as i32,
      })),
      None if self.sees => Err(self.wrong(
        "the number of a control, such as 12, or a point in the picture, such as [640, 360]",
        value,
      )),
      None => Err(self.wrong("the number of a control, such as 12", value)),
    }
  }

  fn count(&self, name: &str, value: &Value, most: f64) -> Read<i32> {
    match value.as_f64() {
      Some(count) if count.fract() == 0.0 && (1.0..=most).contains(&count) => Ok(count as i32),
      _ => Err(refused(format!(
        "`{}` takes `{name}` as a whole number from 1 to {most}.",
        self.word
      ))),
    }
  }

  fn awaited(&self, what: Map<String, Value>) -> Read<Awaited> {
    let mut what = what.into_iter();
    let (Some((name, text)), None) = (what.next(), what.next()) else {
      return Err(refused(
        "`waitFor` takes one of `text`, `control` and `gone`, such as { text: \"Saved\" }.".into(),
      ));
    };
    let text = self.text(&text, &format!("`{name}` as a string"))?;
    Ok(match &*name {
      "text" => Awaited::Text(text),
      "control" => Awaited::Control(text),
      _ => Awaited::Gone(text),
    })
  }

  /// One that is null counts as left out.
  fn options(&self, value: &Value, names: &[&str]) -> Read<Map<String, Value>> {
    let names: Vec<_> = names
      .iter()
      .copied()
      .filter(|name| self.sees || *name != "picture")
      .collect();
    let mut options = match value {
      Value::Null => return Ok(Map::new()),
      Value::Object(options) => options.clone(),
      other => return Err(self.wrong(&format!("an object with {}", listed(&names, "or")), other)),
    };
    options.retain(|_, value| !value.is_null());
    if options.contains_key("picture") && !names.contains(&"picture") {
      return Err(self.no_pictures());
    }
    match options.keys().find(|name| !names.contains(&&***name)) {
      Some(name) => Err(refused(format!(
        "`{}` knows no `{}`. It takes {}.",
        self.word,
        short(name),
        listed(&names, "and")
      ))),
      None => Ok(options),
    }
  }

  fn no_pictures(&self) -> Trouble {
    refused("You get no pictures. Look without one: the controls come as text.".into())
  }

  /// It does not repeat a text, which may be what was to be typed: this goes into the log.
  fn wrong(&self, takes: &str, got: &Value) -> Trouble {
    let got = match got {
      Value::Null => "nothing".into(),
      Value::String(text) if text.is_empty() => "an empty string".into(),
      Value::String(_) => "a string".into(),
      Value::Array(_) => "a list".into(),
      Value::Object(_) => "an object".into(),
      short => short.to_string(),
    };
    refused(format!("`{}` takes {takes}, not {got}.", self.word))
  }
}

/// Scripts cut numbers out of a look, and then they are strings.
fn number(value: &Value) -> Option<u32> {
  match value {
    Value::Number(number) => {
      let number = number.as_f64().filter(|number| number.fract() == 0.0)?;
      (0.0..=f64::from(u32::MAX)).contains(&number).then_some(number as u32)
    }
    Value::String(digits) => digits.parse().ok(),
    _ => None,
  }
}

pub fn refused(why: String) -> Trouble {
  Trouble::Refused(why)
}

pub fn unknown(word: &str, words: &[&str]) -> Trouble {
  refused(format!(
    "There is no `{}`. There are {}.",
    short(word),
    listed(words, "and")
  ))
}

pub fn listed(names: &[&str], last: &str) -> String {
  let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
  match names.split_last() {
    Some((one, others)) if !others.is_empty() => format!("{} {last} {one}", others.join(", ")),
    _ => names.concat(),
  }
}

fn short(name: &str) -> &str {
  &name[..name.floor_char_boundary(60)]
}
