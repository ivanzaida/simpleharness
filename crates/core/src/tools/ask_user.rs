//! Asks the person, with answers to choose from.

use std::collections::HashSet;
use std::fmt::Write;

use serde::Deserialize;
use serde_json::json;
use simpleharness_link::visible::written_out;

use super::ToolDefinition;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::question::{Choice, ChoiceOption, Picked, Questions};

const MOST_QUESTIONS: usize = 4;
/// For one question. The person can always write another one.
const MOST_OPTIONS: usize = 4;
/// In characters. Nobody reads more than that on a card.
const LONGEST_QUESTION: usize = 2000;
const LONGEST_LABEL: usize = 200;
const LONGEST_DESCRIPTION: usize = 1000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  questions: Vec<Asking>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asking {
  question: String,
  options: Option<Vec<Offered>>,
  multi_select: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Offered {
  label: String,
  description: Option<String>,
}

/// `ask_user`.
pub struct AskUser {
  questions: Questions,
}

impl AskUser {
  /// They are asked where the approvals of the same chat are.
  pub fn new(questions: Questions) -> Self {
    Self { questions }
  }
}

impl Tool for AskUser {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "ask_user".into(),
      description: format!(
        "Asks the user one to {MOST_QUESTIONS} questions and waits for the answers, however long that takes. Use it when \
         the answer changes what you do and you cannot find it out yourself: a choice that is theirs, or a request that \
         can be meant in two ways. Do not use it to ask whether you may go on or run something: calls that need \
         permission ask by themselves. Give a question two to {MOST_OPTIONS} options, the one you recommend first, or none \
         if only the user can say it. They can always write an answer of their own, so add no option for that."
      ),
      parameters: json!({
        "type": "object",
        "properties": {
          "questions": {
            "type": "array",
            "minItems": 1,
            "maxItems": MOST_QUESTIONS,
            "items": {
              "type": "object",
              "properties": {
                "question": {
                  "type": "string",
                  "description": format!(
                    "The whole question, in at most {LONGEST_QUESTION} characters. The user may not have read what you did."
                  ),
                },
                "options": {
                  "type": "array",
                  "maxItems": MOST_OPTIONS,
                  "description": "Answers to choose from. Leave it out if there are none to offer.",
                  "items": {
                    "type": "object",
                    "properties": {
                      "label": {"type": "string", "description": "The answer, in one to five words."},
                      "description": {"type": "string", "description": "What it means to take this one."},
                    },
                    "required": ["label"],
                    "additionalProperties": false,
                  },
                },
                "multi_select": {"type": "boolean", "description": "Whether more than one option can be taken."},
              },
              "required": ["question"],
              "additionalProperties": false,
            },
          },
        },
        "required": ["questions"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { questions } = arguments(call.arguments)?;
    match questions.len() {
      0 => return Err("There is no question in `questions`. Give at least one.".into()),
      1..=MOST_QUESTIONS => {}
      count => {
        return Err(format!(
          "These are {count} questions, and {MOST_QUESTIONS} is the most. Ask those first that the others depend on."
        ));
      }
    }
    let choices = questions.into_iter().enumerate();
    let choices: Vec<_> = choices
      .map(|(index, asking)| choice(asking).map_err(|why| format!("Question {} {why} Nothing was asked.", index + 1)))
      .collect::<Result<_, _>>()?;

    let (asked, who) = (self.questions.clone(), call.who.clone());
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(async move {
        match asked.choose(&who, choices.clone()).await {
          Some(picked) => Ok(told(&choices, &picked).into()),
          None => Err(
            "The user closed this without an answer. Go on with your best guess and say what you assumed, or stop if it \
             cannot be done without them. Do not ask the same again."
              .into(),
          ),
        }
      }),
    })
  }
}

/// The error goes on after "Question 2".
fn choice(asking: Asking) -> Result<Choice, String> {
  let Asking {
    question,
    options,
    multi_select,
  } = asking;
  let options: Vec<_> = options.unwrap_or_default().into_iter().map(option).collect();
  let labels: HashSet<_> = options.iter().map(|option| &option.label).collect();
  let question = readable(&question);
  if question.is_empty() {
    return Err("is empty.".into());
  }
  let length = question.chars().count();
  if length > LONGEST_QUESTION {
    return Err(format!(
      "has {length} characters, and {LONGEST_QUESTION} is the most. Ask only what has to be decided."
    ));
  }
  if options.len() == 1 {
    return Err("has only one option. Give at least two, or none.".into());
  }
  if options.len() > MOST_OPTIONS {
    return Err(format!(
      "has {} options, and {MOST_OPTIONS} is the most. The user can write an answer that is not among them.",
      options.len()
    ));
  }
  if options.iter().any(|option| option.label.is_empty()) {
    return Err("has an option without a label.".into());
  }
  if labels.len() < options.len() {
    return Err("has two options with the same label. Their answer would not say which one they mean.".into());
  }
  for (index, option) in options.iter().enumerate() {
    for (what, text, longest) in [
      ("label", &option.label, LONGEST_LABEL),
      ("description", &option.description, LONGEST_DESCRIPTION),
    ] {
      let length = text.chars().count();
      if length > longest {
        return Err(format!(
          "has {length} characters in the `{what}` of option {}, and {longest} is the most.",
          index + 1
        ));
      }
    }
  }
  Ok(Choice {
    question,
    options,
    several: multi_select.unwrap_or(false),
  })
}

fn option(offered: Offered) -> ChoiceOption {
  ChoiceOption {
    label: readable(&offered.label),
    description: readable(&offered.description.unwrap_or_default()),
  }
}

/// As the person reads it, with whatever hides in it [written out](written_out). So it is from here on, and not only where
/// it is shown: what they choose is compared with the labels that were offered.
fn readable(text: &str) -> String {
  written_out(text.trim()).into_owned()
}

/// What the model reads.
fn told(choices: &[Choice], picked: &[Picked]) -> String {
  let mut answer = String::new();
  for (index, choice) in choices.iter().enumerate() {
    let _ = writeln!(answer, "{}. {}", index + 1, choice.question);
    let picked = picked.get(index).cloned().unwrap_or_default();
    let words = picked.words.as_deref().map(str::trim).filter(|words| !words.is_empty());
    if !picked.labels.is_empty() {
      let labels: Vec<_> = picked.labels.iter().map(|label| format!("\"{label}\"")).collect();
      let _ = writeln!(answer, "Chosen: {}", labels.join(", "));
    }
    if let Some(words) = words {
      let _ = writeln!(answer, "Written by the user: {words}");
    }
    if picked.labels.is_empty() && words.is_none() {
      let _ = writeln!(answer, "Not answered. Take your best guess and say what you assumed.");
    }
  }
  answer
}
