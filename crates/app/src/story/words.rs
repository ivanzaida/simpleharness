use std::mem;
use std::sync::Arc;

use simpleharness_link::visible::written_out;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::{Part, Words};
use simpleharness_ui::step::Word as Drawn;

use crate::place::Pane;
use crate::story::{Did, Outcome, Step, Word};

impl Did {
  /// The first word stands out from the others.
  pub fn says(&self, words: &Words, clock: &Clock) -> (String, Vec<Drawn>) {
    let mut parts = words.t_parts(self.key);
    let mut first = String::new();
    if let Some(Part::Text(text)) = parts.first_mut() {
      let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
      // Words with a no-break space between them stand out together.
      (first, *text) = (word.replace('\u{a0}', " "), rest.to_owned());
    }
    (first, self.drawn((words, clock), parts, None))
  }

  pub fn says_of_helper(&self, helper: &str, words: &Words, clock: &Clock) -> Vec<Drawn> {
    self.drawn((words, clock), words.t_parts(self.key_of_helper), Some(helper))
  }

  pub fn link(&self) -> Option<&Pane> {
    self.places.iter().find_map(|(_, word)| match word {
      Word::Link { opens, .. } => Some(opens),
      _ => None,
    })
  }

  /// Between two words of a step is more room than between those of a sentence, so what looks the same is one word.
  fn drawn(&self, (words, clock): (&Words, &Clock), parts: Vec<Part>, helper: Option<&str>) -> Vec<Drawn> {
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
        Some(Word::Command(explained)) => {
          drawn.extend(whole(&mut plain));
          drawn.push(Drawn::Command(explained.clone()));
        }
        Some(Word::Link { name, .. }) if helper.is_none() => {
          drawn.extend(whole(&mut plain));
          drawn.push(Drawn::Link(name.clone()));
        }
        Some(Word::Plain(says) | Word::Link { name: says, .. }) => plain.push_str(says),
        Some(Word::Task { number }) => plain.push_str(&words.t_args("steps.what.task_number", [("number", number)])),
        Some(Word::Text { key }) => plain.push_str(&words.t(key)),
        Some(Word::Servers(names)) => {
          let names = match names.as_slice() {
            [] => continue,
            [one] => one.clone(),
            [one, two] => words
              .t_args("steps.group.both", [("one", one), ("two", two)])
              .to_string(),
            [one, two, more @ ..] => {
              let many = more.len().to_string();
              words
                .t_args("steps.group.more", [("one", one), ("two", two), ("many", &many)])
                .to_string()
            }
          };
          if plain.trim().is_empty() {
            plain.push_str(&names);
          } else {
            plain.push_str(&words.t_args("steps.group.also_used", [("names", names)]));
          }
        }
        Some(Word::Counts(counts)) => {
          let counts = counts.iter().map(|(key, many)| words.t_count(key, *many));
          plain.push_str(&counts.collect::<Vec<_>>().join(", "));
        }
        Some(Word::Goes(goes)) => plain.push_str(&goes.says(words, clock)),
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

impl Outcome {
  pub fn says(&self, words: &Words) -> Arc<str> {
    match self {
      Self::WithoutBrowser => words.t("steps.result.without_browser"),
      Self::NeedsBrowser => words.t("steps.result.needs_browser"),
      Self::Offline => words.t("steps.result.offline"),
      Self::Unreachable => words.t("steps.result.unreachable"),
      Self::AtSite(site) => site.as_str().into(),
      Self::Denied => words.t("steps.result.denied"),
      Self::Failed => words.t("steps.result.failed"),
      Self::Stopped => words.t("steps.result.stopped"),
      Self::BrokeOff => words.t("steps.result.broke_off"),
      Self::InBackground => words.t("steps.result.in_background"),
      Self::GoesOnInBackground => words.t("steps.result.goes_on"),
      Self::LeavesRunning => words.t("steps.result.leaves_running"),
      Self::InWorktree => words.t("steps.result.in_worktree"),
      Self::OnlyReads => words.t("steps.result.only_reads"),
      Self::WaitsForPlace => words.t("steps.result.waits_for_place"),
      Self::Times(many) => words.t_count("steps.counts.times", *many),
      Self::StepsFailed(many) => words.t_count("steps.result.failed_steps", *many),
      Self::TestsPassed(many) => words.t_count("steps.result.tests_passed", *many),
      Self::TestsFailed(many) => words.t_count("steps.result.tests_failed", *many),
      Self::GoalHolds => words.t("steps.result.goal_holds"),
      Self::GoalHoldsNotYet => words.t("steps.result.goal_holds_not_yet"),
      Self::JudgedBy { model, tokens: 0 } => words.t_args("steps.result.judged_by", [("model", written_out(model))]),
      Self::JudgedBy { model, tokens } => {
        let tokens = words.number(usize::try_from(*tokens).unwrap_or(usize::MAX));
        words.t_args(
          "steps.result.judged_by_with",
          [("model", &*written_out(model)), ("tokens", &*tokens)],
        )
      }
      Self::Exit { code } => words.t_args("steps.result.exit_code", [("code", *code)]),
    }
  }
}

impl Step {
  pub fn result(&self, words: &Words) -> Option<String> {
    together(&self.result, words)
  }
}

pub fn together(result: &[Outcome], words: &Words) -> Option<String> {
  let all: Vec<_> = result.iter().map(|outcome| outcome.says(words)).collect();
  (!all.is_empty()).then(|| all.join(", "))
}
