use std::mem;

use serde::Deserialize;

use crate::event::Step;
use crate::halves::Piece;

const APART: &str = "\n\n";

pub type MessageAndBlock = (u64, u64);

/// Each text comes in pieces and then once more as a whole, and only the whole is sure: when a request breaks off, Claude
/// Code asks again, and its model says something else.
#[derive(Default)]
pub struct Coming {
  after_whole_text: bool,
  told: Option<Told>,
  held: Held,
}

struct Told {
  place: MessageAndBlock,
  words: String,
  apart: bool,
}

/// Claude Code leaves out a text of nothing but white space, so that waits for the first letter.
#[derive(Default)]
struct Held {
  place: MessageAndBlock,
  text: String,
  half: Option<u16>,
}

impl Coming {
  pub fn piece(
    &mut self,
    place: MessageAndBlock,
    piece: Piece,
    before_first_words: impl FnOnce() -> Option<Step>,
  ) -> Vec<Step> {
    if self.held.place != place {
      self.held = Held {
        place,
        ..Held::default()
      };
    }
    let (text, half) = piece.after(self.held.half.take());
    self.held.half = half;
    self.held.text.push_str(&text);
    if let Some(told) = self.told.as_mut().filter(|told| told.place == place) {
      let text = mem::take(&mut self.held.text);
      told.words.push_str(&text);
      return Vec::from_iter((!text.is_empty()).then_some(Step::Text(text)));
    }
    if self.held.text.trim().is_empty() {
      return Vec::new();
    }
    let words = mem::take(&mut self.held.text);
    let text = self.apart(&words);
    let taken_back = self.take_back().into_iter();
    let steps = taken_back.chain(before_first_words()).chain([text]).collect();
    self.told = Some(Told {
      place,
      words,
      apart: self.after_whole_text,
    });
    steps
  }

  pub fn whole(&mut self, mut text: String) -> Vec<Step> {
    self.held = Held::default();
    let told = self.told.take_if(|told| text.starts_with(&told.words));
    let steps = match told {
      Some(told) => {
        let rest = text.split_off(told.words.len());
        Vec::from_iter((!rest.is_empty()).then_some(Step::Text(rest)))
      }
      None => self.take_back().into_iter().chain([self.apart(&text)]).collect(),
    };
    self.after_whole_text = true;
    steps
  }

  pub fn take_back(&mut self) -> Option<Step> {
    let told = self.told.take()?;
    let apart = if told.apart { APART.len() } else { 0 };
    Some(Step::TakenBack((apart + told.words.len()) as u64))
  }

  pub fn is_interrupted(&mut self) {
    self.after_whole_text = false;
  }

  fn apart(&self, text: &str) -> Step {
    let apart = if self.after_whole_text { APART } else { "" };
    Step::Text(format!("{apart}{text}"))
  }
}

#[derive(Deserialize)]
pub struct Streamed {
  pub event: TextDelta,
}

#[derive(Deserialize)]
pub struct TextDelta {
  pub index: u64,
  pub delta: Words,
}

#[derive(Deserialize)]
pub struct Words {
  #[serde(alias = "thinking")]
  pub text: Piece,
}
