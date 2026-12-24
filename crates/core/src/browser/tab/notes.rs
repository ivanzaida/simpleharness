use std::collections::VecDeque;

use serde_json::Value;

use super::super::script::NewProblem;

const MOST_PROBLEMS: usize = 50;
const MOST_NOTES: usize = 10;
const LONGEST_PROBLEM: usize = 500;
const LONGEST_SAID: usize = 200;

/// The page's own words are in there.
#[derive(Default)]
pub struct Notes {
  problems: VecDeque<Problem>,
  last: u64,
  left_out: usize,
  notes: Vec<(String, usize)>,
}

struct Problem {
  number: u64,
  text: String,
  times: usize,
}

impl Problem {
  fn text(&self) -> String {
    match self.times {
      1 => self.text.clone(),
      times => format!("{} ({times} times)", self.text),
    }
  }
}

impl Notes {
  pub fn note(&mut self, note: String) {
    if let Some((_, times)) = self.notes.iter_mut().find(|(known, _)| *known == note) {
      *times += 1;
    } else if self.notes.len() < MOST_NOTES {
      self.notes.push((note, 1));
    }
  }

  pub fn take_notes(&mut self) -> Vec<String> {
    let notes = std::mem::take(&mut self.notes).into_iter();
    let noted = notes.map(|(note, times)| match times {
      1 => note,
      times => format!("{note} ({times} times)"),
    });
    noted.collect()
  }

  /// Those behind `number`. They stay until [`Notes::heard`].
  pub fn problems(&self, page: u64, number: u64) -> Vec<NewProblem> {
    let new = self.problems.iter().filter(|problem| problem.number > number);
    let new = new.map(|problem| NewProblem {
      page,
      number: problem.number,
      text: problem.text(),
    });
    new.collect()
  }

  /// Up to this one the script has them.
  pub fn heard(&mut self, upto: u64) {
    self.problems.retain(|problem| problem.number > upto);
  }

  pub fn left_out(&mut self) -> usize {
    std::mem::take(&mut self.left_out)
  }

  pub fn complain(&mut self, method: &str, params: &Value, why: impl Fn(&str) -> Option<&'static str>) {
    let text = match method {
      "Runtime.consoleAPICalled" => {
        if !["error", "assert"].iter().any(|kind| params["type"] == *kind) {
          return;
        }
        let words = params["args"].as_array().into_iter().flatten().map(argument);
        words.collect::<Vec<_>>().join(" ")
      }
      "Runtime.exceptionThrown" => {
        let wrong = &params["exceptionDetails"];
        let said = wrong["exception"]["description"].as_str();
        let value = || argument(&wrong["exception"]);
        let said = said.map_or_else(value, |said| said.lines().next().unwrap_or_default().into());
        let intro = match wrong["text"].as_str() {
          Some(text) if text.contains("in promise") => "Uncaught in a promise: ",
          _ => "Uncaught: ",
        };
        format!("{intro}{said}{}", place(wrong))
      }
      _ => {
        let entry = &params["entry"];
        let url = entry["url"].as_str().unwrap_or_default();
        // Every browser asks for it, whether the page has one or not.
        if entry["level"] != "error" || url.ends_with("/favicon.ico") {
          return;
        }
        let said = entry["text"].as_str().unwrap_or_default();
        match why(url).filter(|_| said.contains("net::ERR_SOCKS") || said.contains("net::ERR_PROXY")) {
          Some(why) => format!("{} was not loaded: {why}", Self::cut(url, LONGEST_SAID)),
          None if url.is_empty() => said.into(),
          None => format!("{said} ({})", Self::cut(url, LONGEST_SAID)),
        }
      }
    };
    self.add(Self::cut(&text, LONGEST_PROBLEM));
  }

  fn add(&mut self, text: String) {
    self.last += 1;
    if let Some(known) = self.problems.iter().position(|problem| problem.text == text)
      && let Some(mut problem) = self.problems.remove(known)
    {
      problem.times += 1;
      problem.number = self.last;
      return self.problems.push_back(problem);
    }
    if self.problems.len() == MOST_PROBLEMS {
      self.problems.pop_front();
      self.left_out += 1;
    }
    self.problems.push_back(Problem {
      number: self.last,
      text,
      times: 1,
    });
  }

  fn cut(text: &str, most: usize) -> String {
    let text = text.trim();
    match text.floor_char_boundary(most) {
      end if end < text.len() => format!("{}...", &text[..end]),
      _ => text.into(),
    }
  }

  /// In quotes, and no longer than a line or two.
  pub fn short(text: &str) -> String {
    Value::from(Self::cut(text, LONGEST_SAID)).to_string()
  }
}

fn argument(value: &Value) -> String {
  let described = || value["description"].as_str().or(value["unserializableValue"].as_str());
  match &value["value"] {
    Value::String(text) => text.clone(),
    Value::Null => match described() {
      Some(described) => described.into(),
      None => value["type"].as_str().unwrap_or("undefined").into(),
    },
    other => other.to_string(),
  }
}

fn place(wrong: &Value) -> String {
  let url = wrong["url"].as_str().unwrap_or_default();
  let first = &wrong["stackTrace"]["callFrames"][0];
  let url = if url.is_empty() {
    first["url"].as_str().unwrap_or_default()
  } else {
    url
  };
  match (url, wrong["lineNumber"].as_u64()) {
    ("", _) | (_, None) => String::new(),
    (url, Some(line)) => format!(" ({}:{})", Notes::cut(url, LONGEST_SAID), line + 1),
  }
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn web_problems_are_counted_and_told_once() {
    let mut notes = Notes::default();
    let says = |text: &str| json!({"type": "error", "args": [{"type": "string", "value": text}, {"type": "number", "value": 7}]});
    let nothing = |_: &str| None;
    for text in ["a", "b", "a"] {
      notes.complain("Runtime.consoleAPICalled", &says(text), nothing);
    }
    let logged = json!({"type": "log", "args": [{"type": "string", "value": "c"}]});
    notes.complain("Runtime.consoleAPICalled", &logged, nothing);
    let texts = |new: Vec<NewProblem>| -> Vec<_> { new.into_iter().map(|new| (new.number, new.text)).collect() };
    assert_eq!(
      texts(notes.problems(1, 0)),
      [(2, "b 7".into()), (3, "a 7 (2 times)".into())]
    );
    assert_eq!(texts(notes.problems(1, 2)), [(3, "a 7 (2 times)".into())]);
    notes.heard(2);
    assert_eq!(texts(notes.problems(1, 0)), [(3, "a 7 (2 times)".into())]);
    for number in 0..60 {
      notes.complain("Runtime.consoleAPICalled", &says(&number.to_string()), nothing);
    }
    let problems = texts(notes.problems(1, 0));
    assert_eq!((problems.len(), problems[0].1.as_str()), (50, "10 7"));
    assert_eq!((notes.left_out(), notes.left_out()), (11, 0));
  }

  #[test]
  fn web_problems_say_what_is_behind_a_number_of_the_browser() {
    let mut notes = Notes::default();
    let entry =
      |text: &str, url: &str| json!({"entry": {"level": "error", "source": "network", "text": text, "url": url}});
    let why = |_: &str| Some("nothing listens at that port");
    let refused = "Failed to load resource: net::ERR_SOCKS_CONNECTION_FAILED";
    notes.complain("Log.entryAdded", &entry(refused, "http://localhost:3001/api"), why);
    let missing = "Failed to load resource: the server responded with a status of 404 (Not Found)";
    notes.complain("Log.entryAdded", &entry(missing, "http://localhost:3000/a.js"), why);
    notes.complain(
      "Log.entryAdded",
      &entry(missing, "http://localhost:3000/favicon.ico"),
      why,
    );
    let thrown = json!({"exceptionDetails": {
      "text": "Uncaught", "lineNumber": 4, "url": "http://localhost:3000/b.js",
      "exception": {"description": "TypeError: a is null\n    at http://localhost:3000/b.js:5:1"},
    }});
    notes.complain("Runtime.exceptionThrown", &thrown, why);
    let problems: Vec<_> = notes.problems(1, 0).into_iter().map(|new| new.text).collect();
    assert_eq!(
      problems,
      [
        "http://localhost:3001/api was not loaded: nothing listens at that port",
        &format!("{missing} (http://localhost:3000/a.js)"),
        "Uncaught: TypeError: a is null (http://localhost:3000/b.js:5)",
      ]
    );
  }
}
