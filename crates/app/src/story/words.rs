use std::mem;

use simpleharness_ui::i18n::{Part, Words};
use simpleharness_ui::step::Word as Drawn;

use crate::place::Pane;
use crate::story::{Did, Outcome, Step, Word};

impl Did {
  /// The first word stands out from the others.
  pub fn says(&self, words: &Words) -> (String, Vec<Drawn>) {
    let mut parts = match self.many {
      Some(many) => vec![Part::Text(words.t_count(self.key, many).to_string())],
      None => words.t_parts(self.key),
    };
    let mut first = String::new();
    if let Some(Part::Text(text)) = parts.first_mut() {
      let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
      (first, *text) = (word.to_owned(), rest.to_owned());
    }
    (first, self.drawn(words, parts, None))
  }

  pub fn says_of_helper(&self, helper: &str, words: &Words) -> Vec<Drawn> {
    let parts = match self.many {
      Some(many) => {
        let text = words.t_count_args(self.key_of_helper, many, [("helper", helper)]);
        vec![Part::Text(text.to_string())]
      }
      None => words.t_parts(self.key_of_helper),
    };
    self.drawn(words, parts, Some(helper))
  }

  pub fn link(&self) -> Option<&Pane> {
    self.places.iter().find_map(|(_, word)| match word {
      Word::Link { opens, .. } => Some(opens),
      _ => None,
    })
  }

  /// Between two words of a step is more room than between those of a sentence, so what looks the same is one word.
  fn drawn(&self, words: &Words, parts: Vec<Part>, helper: Option<&str>) -> Vec<Drawn> {
    let mut drawn = Vec::new();
    let mut plain = String::new();
    for part in parts {
      let name = match part {
        Part::Text(text) => {
          plain.push_str(&text);
          continue;
        }
        Part::Place(name) => name,
      };
      if let ("helper", Some(helper)) = (&*name, helper) {
        plain.push_str(helper);
        continue;
      }
      let word = self.places.iter().find(|(place, _)| *place == name);
      debug_assert!(word.is_some(), "nothing stands at `{name}` in {self:?}");
      match word.map(|(_, word)| word) {
        Some(Word::Code(code)) => {
          drawn.extend(whole(&mut plain));
          drawn.push(Drawn::Code(code.clone()));
        }
        Some(Word::Link { name, .. }) if helper.is_none() => {
          drawn.extend(whole(&mut plain));
          drawn.push(Drawn::Link(name.clone()));
        }
        Some(Word::Plain(says) | Word::Link { name: says, .. }) => plain.push_str(says),
        Some(Word::Task { number }) => plain.push_str(&words.t_args("steps.what.task_number", [("number", number)])),
        Some(Word::Text { key }) => plain.push_str(&words.t(key)),
        Some(Word::Counts(counts)) => {
          let counts = counts.iter().map(|(key, many)| words.t_count(key, *many));
          plain.push_str(&counts.collect::<Vec<_>>().join(", "));
        }
        None => {}
      }
    }
    drawn.extend(whole(&mut plain));
    drawn
  }
}

fn whole(plain: &mut String) -> Option<Drawn> {
  let says = mem::take(plain);
  let says = says.trim();
  (!says.is_empty()).then(|| Drawn::Plain(says.to_owned()))
}

impl Step {
  pub fn result(&self, words: &Words) -> Option<String> {
    let all = self.result.iter().map(|outcome| match *outcome {
      Outcome::Denied => words.t("steps.result.denied"),
      Outcome::Failed => words.t("steps.result.failed"),
      Outcome::Stopped => words.t("steps.result.stopped"),
      Outcome::BrokeOff => words.t("steps.result.broke_off"),
      Outcome::InBackground => words.t("steps.result.in_background"),
      Outcome::GoesOnInBackground => words.t("steps.result.goes_on"),
      Outcome::LeavesRunning => words.t("steps.result.leaves_running"),
      Outcome::TestsPassed(many) => words.t_count("steps.result.tests_passed", many),
      Outcome::TestsFailed(many) => words.t_count("steps.result.tests_failed", many),
      Outcome::Exit { code } => words.t_args("steps.result.exit_code", [("code", code)]),
    });
    let all: Vec<_> = all.collect();
    (!all.is_empty()).then(|| all.join(", "))
  }
}
