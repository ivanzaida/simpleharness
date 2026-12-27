use simpleharness_ui::answers::Answers;

use crate::story::{self, Key};

pub fn card(key: Key, answers: &story::Answers) -> Answers {
  Answers {
    id: format!("answers-{key}"),
    answers: answers.answers.clone(),
    closed: answers.dropped,
  }
}
