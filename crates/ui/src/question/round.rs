use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::question::{self as link, Picked};

use super::{Choice, Press, Question, is_answered};

pub struct Round {
  questions: Vec<Asks>,
  chosen: Vec<Vec<usize>>,
  at: usize,
}

struct Asks {
  asks: String,
  choices: Arc<[Choice]>,
  takes_several: bool,
  own_words: Signal<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
  /// One for each question, in their order. One that was left out has neither labels nor words.
  Answered(Vec<Picked>),
  Closed,
}

impl Round {
  pub fn new(questions: &[link::Choice]) -> Self {
    assert!(!questions.is_empty(), "an agent asks one question at least");
    Self {
      questions: questions.iter().map(Asks::from).collect(),
      chosen: vec![Vec::new(); questions.len()],
      at: 0,
    }
  }

  /// It has no helper, is neither busy nor refused, and gets no focus: only whoever shows it knows of that.
  pub fn question(&self, id: impl Into<Arc<str>>, agent: &str, on_press: Arc<dyn Fn(Press) + Send + Sync>) -> Question {
    let Asks {
      asks,
      choices,
      takes_several,
      own_words,
    } = &self.questions[self.at];
    let of = self.questions.len();
    Question {
      placeholder: None,
      id: id.into(),
      agent: agent.to_owned(),
      asked_by: None,
      waiting_behind: 0,
      asks: asks.clone(),
      choices: choices.clone(),
      takes_several: *takes_several,
      chosen: self.chosen[self.at].clone(),
      own_words: own_words.clone(),
      place: (of > 1).then_some((self.at + 1, of)),
      is_busy: false,
      refused: None,
      on_press,
      begins: None,
    }
  }

  /// At its end everything stays as it was, so that what does not arrive can be sent once more.
  pub fn press(&mut self, press: Press) -> Option<End> {
    let is_answered = self.questions[self.at]
      .own_words
      .with_untracked(|words| is_answered(&self.chosen[self.at], words));
    match press {
      Press::Choice(choice) => self.choose(choice),
      Press::Before => self.at = self.at.saturating_sub(1),
      Press::After => self.at = self.last().min(self.at + 1),
      Press::Skip if is_answered => {}
      Press::Answer if !is_answered => {}
      Press::Skip | Press::Answer if self.at == self.last() => return Some(End::Answered(self.picked())),
      Press::Skip | Press::Answer => self.at += 1,
      Press::Close => return Some(End::Closed),
    }
    None
  }

  pub fn chosen(&self) -> Option<usize> {
    self.chosen[self.at].first().copied()
  }

  fn last(&self) -> usize {
    self.questions.len() - 1
  }

  fn choose(&mut self, choice: usize) {
    let chosen = &mut self.chosen[self.at];
    if let Some(place) = chosen.iter().position(|chosen| *chosen == choice) {
      chosen.remove(place);
    } else if self.questions[self.at].takes_several {
      chosen.push(choice);
    } else {
      *chosen = vec![choice];
    }
  }

  fn picked(&self) -> Vec<Picked> {
    let picked = self.questions.iter().zip(&self.chosen).map(|(asked, chosen)| {
      let choices = asked.choices.iter().enumerate();
      let chosen = choices.filter(|(at, _)| chosen.contains(at));
      let words = asked.own_words.with_untracked(|words| words.trim().to_owned());
      Picked {
        labels: chosen.map(|(_, choice)| choice.name.clone()).collect(),
        words: (!words.is_empty()).then_some(words),
      }
    });
    picked.collect()
  }
}

impl From<&link::Choice> for Asks {
  fn from(asked: &link::Choice) -> Self {
    let choices = asked.options.iter().map(|option| Choice {
      name: option.label.clone(),
      note: Some(option.description.clone()).filter(|note| !note.is_empty()),
    });
    Self {
      asks: asked.question.clone(),
      choices: choices.collect(),
      takes_several: asked.several,
      own_words: Signal::new(String::new()),
    }
  }
}
