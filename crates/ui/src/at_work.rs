use std::sync::Arc;

use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;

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
    /// How many others run at the same time.
    more: usize,
  },
}

/// One element for as long as an agent works, whatever it does.
#[must_use = "it is an element once it is put into one"]
pub struct AtWork {
  pub id: Arc<str>,
  pub does: Does,
  /// In milliseconds since 1970.
  pub since: u64,
  pub counts: bool,
  pub opens: Opens,
  pub link_in_pane: bool,
  /// Is made once, as that of a step is.
  pub on_press: Arc<dyn Fn() + Send + Sync>,
  pub on_link: Arc<dyn Fn(usize) + Send + Sync>,
  /// What a screen reader tells of by itself. It is not to change with each step.
  pub read_out: Arc<str>,
  pub below: Option<Element>,
}

impl Does {
  pub fn in_words(&self, words: &Words) -> String {
    let (did, about, result) = self.parts(words);
    let parts = [did]
      .into_iter()
      .chain(about.iter().map(Word::in_one_line))
      .chain(result);
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
  }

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

impl AtWork {
  pub fn element(self, words: &Words) -> Element {
    let (did, about, result) = self.does.parts(words);
    let mut line = step(self.id.clone(), State::Running { since: self.since }, &did)
      .about(about)
      .result(result)
      .counts(self.counts)
      .opens(self.opens, self.on_press)
      .link_in_pane(self.link_in_pane)
      .keeps_the_focus()
      .on_link(self.on_link);
    if let Some(below) = self.below {
      line = line.below(below);
    }
    let all = Column::new()
      .width(Dimension::Pct(100.0))
      .overflow_visible()
      .describe("a11y_role", "status")
      .describe("a11y_live", "polite")
      .describe("a11y_name", &*self.read_out)
      .child(line);
    Element::from(all).id(format!("{}-told", self.id))
  }
}
