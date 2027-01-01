use std::mem;
use std::sync::Arc;

use simpleharness_link::chat::ChatId;
use simpleharness_link::visible::written_out;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::explained::Explained;
use simpleharness_ui::i18n::{Part, Words};
use simpleharness_ui::step::Word as Drawn;

use crate::place::Pane;
use crate::story::{Did, Fate, Outcome, Step, Unread, Word};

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

  pub fn chat(&self) -> Option<ChatId> {
    self.places.iter().find_map(|(_, word)| match word {
      Word::Chat { chat, .. } => Some(*chat),
      _ => None,
    })
  }

  pub fn with_chat(&self, title: Option<String>) -> Self {
    let mut did = self.clone();
    for (_, word) in &mut did.places {
      if let Word::Chat { title: then, .. } = word {
        (*then, did.has_chat) = (title.clone().or(then.take()), title.is_some());
      }
    }
    did
  }

  pub fn link(&self) -> Option<&Pane> {
    self.places.iter().find_map(|(_, word)| match word {
      Word::Link { opens, .. } => Some(opens),
      _ => None,
    })
  }

  pub fn explained(&self) -> Option<&Explained> {
    self.places.iter().find_map(|(_, word)| match word {
      Word::Said(explained) => Some(explained),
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
        Some(Word::Said(explained)) => {
          drawn.extend(whole(&mut plain));
          drawn.push(Drawn::Said(explained.clone()));
        }
        Some(Word::Link { name, .. }) if helper.is_none() => {
          drawn.extend(whole(&mut plain));
          drawn.push(Drawn::Link(name.clone()));
        }
        Some(Word::Chat { title, .. }) => {
          let title = match title.as_deref() {
            None => words.t("steps.what.chat"),
            Some("") => words.t("words.new_chat"),
            Some(title) => written_out(title).as_ref().into(),
          };
          if self.has_chat && helper.is_none() {
            drawn.extend(whole(&mut plain));
            drawn.push(Drawn::Link(title.to_string()));
          } else {
            plain.push_str(&title);
          }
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
      Self::AtSite(names) | Self::InPrograms(names) => names.as_str().into(),
      Self::Denied => words.t("steps.result.denied"),
      Self::NotAllowed => words.t("steps.result.not_allowed_for_agents"),
      Self::DeniedInput => words.t("steps.result.denied_input"),
      Self::DeniedProgram(name) => words.t_args("steps.result.denied_program", [("name", name.as_str())]),
      Self::ForbiddenProgram(name) => words.t_args("steps.result.forbidden_program", [("name", name.as_str())]),
      Self::Failed => words.t("steps.result.failed"),
      Self::Stopped => words.t("steps.result.stopped"),
      Self::BrokeOff => words.t("steps.result.broke_off"),
      Self::InBackground => words.t("steps.result.in_background"),
      Self::GoesOnInBackground => words.t("steps.result.goes_on"),
      Self::LeavesRunning => words.t("steps.result.leaves_running"),
      Self::InWorktree => words.t("steps.result.in_worktree"),
      Self::OnlyReads => words.t("steps.result.only_reads"),
      Self::WaitsForPlace => words.t("steps.result.waits_for_place"),
      Self::HasQuestion => words.t("steps.result.has_question"),
      Self::HeldByAnother => words.t("steps.result.held_by_another"),
      Self::NotNow => words.t("steps.result.not_now"),
      Self::Times(many) => words.t_count("steps.counts.times", *many),
      Self::StepsFailed(many) => words.t_count("steps.result.failed_steps", *many),
      Self::Places(many) => words.t_count("steps.result.places", *many),
      Self::PlacesOrMore(many) => words.t_count("steps.result.places_or_more", *many),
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

impl Fate {
  pub fn says(&self, words: &Words) -> Arc<str> {
    match self {
      Self::NotReadYet => words.t("transcript.message.not_read_yet"),
      Self::Denied => words.t("transcript.message.denied"),
      Self::Stopped => words.t("transcript.message.stopped"),
      Self::BrokeOff => words.t("transcript.message.broke_off"),
      Self::StoppedUnread => words.t("transcript.message.stopped_unread"),
      Self::FailedUnread => words.t("transcript.message.failed_unread"),
      Self::StoppedUnanswered => words.t("transcript.message.stopped_unanswered"),
      Self::WentOnAlone => words.t("transcript.message.went_on_alone"),
      Self::NotDelivered { why, .. } => {
        let why = match why {
          Unread::Said(why) => why.clone(),
          Unread::Told(why) => words.told(why),
        };
        words.t_args("transcript.message.not_delivered", [("why", &*why)])
      }
    }
  }

  pub fn is_a_fault(&self) -> bool {
    match self {
      Self::Denied | Self::BrokeOff | Self::FailedUnread => true,
      Self::NotDelivered { after_stop, .. } => !after_stop,
      Self::NotReadYet | Self::Stopped | Self::StoppedUnread | Self::StoppedUnanswered | Self::WentOnAlone => false,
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
