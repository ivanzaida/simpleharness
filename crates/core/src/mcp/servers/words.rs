use std::sync::{Arc, Mutex};

use rmcp::model::{JsonRpcMessage, ServerJsonRpcMessage, ServerResult};
use simpleharness_link::visible::seen;

use super::locked;
use super::values::Hidden;

const LONGEST: usize = 4 * 1024;

pub struct ServerWords {
  pub(crate) server: String,
  pub(crate) words: Words,
  pub(crate) names_begin_with: String,
  pub(crate) told: Vec<String>,
  pub(crate) has_more_on_demand: bool,
}

#[derive(Clone)]
pub struct Words {
  pub text: String,
  pub missing_bytes: usize,
}

impl Words {
  fn of(said: &str, hidden: &Hidden) -> Option<Self> {
    // A space of another kind would be left out, and two words become one.
    let is_other_space = |char: char| char.is_whitespace() && !matches!(char, '\n' | '\r' | '\t' | '\u{3000}');
    let spaces = said.replace(is_other_space, " ");
    // A key with something hidden in it was not known as one before.
    let text = hidden.text(seen(&spaces).collect());
    let whole = Self {
      text: text.trim().into(),
      missing_bytes: 0,
    };
    (!whole.text.is_empty()).then(|| whole.up_to(LONGEST))
  }

  pub fn up_to(&self, most: usize) -> Self {
    let beginning = &self.text[..self.text.floor_char_boundary(most)];
    // At the end can now stand what joined two characters.
    let seen: String = seen(beginning).collect();
    let text = seen.trim_end();
    Self {
      text: text.into(),
      missing_bytes: self.missing_bytes + self.text.len() - text.len(),
    }
  }
}

#[derive(Clone, Default)]
pub struct Heard {
  words: Arc<Mutex<Option<Words>>>,
  hidden: Hidden,
}

impl Heard {
  pub fn new(hidden: Hidden) -> Self {
    Self {
      words: Arc::default(),
      hidden,
    }
  }

  pub fn failure(&self, said: &str) -> String {
    self.hidden.in_failures().text(said.to_owned())
  }

  pub fn words(&self) -> Option<Words> {
    locked(&self.words).clone()
  }

  pub fn greeted(&self, instructions: Option<&str>) {
    let words = instructions.and_then(|said| Words::of(said, &self.hidden));
    *locked(&self.words) = words;
  }

  pub fn hear(&self, message: &ServerJsonRpcMessage) {
    if let JsonRpcMessage::Response(answer) = message
      && let ServerResult::InitializeResult(greeting) = &answer.result
    {
      self.greeted(greeting.instructions.as_deref());
    }
  }
}
