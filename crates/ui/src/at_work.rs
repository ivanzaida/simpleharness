use std::sync::Arc;

use lurq::node::Element;

use crate::i18n::Words;
use crate::step::{Opens, State, Word, step};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
  Thinks,
  Writes,
  Waits,
  Runs {
    did: String,
    about: Arc<[Word]>,
    result: Option<String>,
    more: usize,
  },
}

pub struct AtWork {
  pub id: Arc<str>,
  pub does: Does,
  pub since: u64,
  pub counts: bool,
  pub opens: Opens,
  pub link_in_pane: bool,
  pub on_press: Arc<dyn Fn() + Send + Sync>,
  pub on_link: Arc<dyn Fn(usize) + Send + Sync>,
  pub below: Option<Element>,
}

impl Does {
  fn parts(&self, words: &Words) -> (String, Arc<[Word]>, Option<String>) {
    let alone = |says: Arc<str>| (says.to_string(), Arc::default(), None);
    match self {
      Self::Thinks => alone(words.t("step.thinking")),
      Self::Writes => alone(words.t("step.writing")),
      Self::Waits => alone(words.t("step.waiting")),
      Self::Runs {
        did,
        about,
        result,
        more,
      } => {
        let result = match more {
          0 => result.clone(),
          more => Some(
            words
              .t_args("step.more_at_once", [("more", words.number(*more))])
              .to_string(),
          ),
        };
        (did.clone(), about.clone(), result)
      }
    }
  }
}

pub fn at_work(words: &Words, work: AtWork) -> Element {
  let (did, about, result) = work.does.parts(words);
  let mut line = step(work.id.clone(), State::Running { since: work.since }, &did)
    .about(about)
    .result(result)
    .counts(work.counts)
    .opens(work.opens, work.on_press)
    .link_in_pane(work.link_in_pane)
    .keeps_the_focus()
    .on_link(work.on_link);
  if let Some(below) = work.below {
    line = line.below(below);
  }
  line.into()
}
