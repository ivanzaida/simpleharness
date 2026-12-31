use std::sync::Arc;

use lurq::node::Element;

use crate::i18n::Words;
use crate::motion::FoldsWithin;
use crate::step::{self, Opens, State, Word, attempt_of, step, summing_up};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
  Thinks,
  Writes,
  Waits,
  /// `again` is when it is asked once more, in milliseconds since 1970.
  Unanswered {
    again: u64,
    attempt: (u32, Option<u32>),
  },
  SumsUp,
  Runs {
    did: String,
    about: Arc<[Word]>,
    result: Option<String>,
  },
}

#[derive(Clone)]
pub struct AtWork {
  pub id: Arc<str>,
  /// `None` as long as nobody knows which one it will be.
  pub agent: Option<Arc<str>>,
  pub does: Does,
  /// Is said from the second on.
  pub steps: usize,
  pub since: u64,
  pub counts: bool,
  pub opens: Opens,
  pub link_in_pane: bool,
  pub on_press: Arc<dyn Fn() + Send + Sync>,
  pub on_link: Arc<dyn Fn(usize) + Send + Sync>,
  pub below: Option<Element>,
  pub moves: bool,
  pub words_pass_over: bool,
  pub folds: Option<FoldsWithin>,
}

impl Does {
  fn parts(&self, words: &Words) -> (String, Arc<[Word]>, Option<String>) {
    let alone = |says: Arc<str>| (says.to_string(), Arc::default(), None);
    match self {
      Self::Thinks => alone(words.t("step.thinking")),
      Self::Writes => alone(words.t("step.writing")),
      Self::Waits => alone(words.t("step.waiting")),
      Self::Unanswered { attempt, .. } => {
        let attempt = attempt_of(words, *attempt).to_string();
        (words.t("step.no_answer").to_string(), Arc::default(), Some(attempt))
      }
      Self::SumsUp => {
        let (did, what) = summing_up(words);
        (did, [Word::Plain(what)].into(), None)
      }
      Self::Runs { did, about, result } => (did.clone(), about.clone(), result.clone()),
    }
  }
}

pub fn at_work(words: &Words, work: AtWork) -> Element {
  let (did, about, result) = work.does.parts(words);
  let again = match work.does {
    Does::Unanswered { again, .. } => Some(again),
    _ => None,
  };
  let steps = (work.steps > 1).then(|| words.t_count("step.steps", work.steps));
  let mut line = step(work.id.clone(), State::Running { since: work.since }, &did)
    .about(about)
    .result(result)
    .at_work(step::AtWork {
      agent: work.agent,
      steps,
      again,
      words_pass_over: work.words_pass_over,
    })
    .counts(work.counts)
    .opens(work.opens, work.on_press)
    .link_in_pane(work.link_in_pane)
    .keeps_the_focus()
    .moves(work.moves)
    .folds_within(work.folds)
    .on_link(work.on_link);
  if let Some(below) = work.below {
    line = line.below(below);
  }
  line.into()
}
