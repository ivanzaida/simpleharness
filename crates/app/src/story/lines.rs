//! From entries to lines.

use std::sync::Arc;

use simpleharness_link::chat::{Next, What};
use simpleharness_link::task::Task;

use crate::story::{Key, Line, Says, Told};

/// So far there is a line for each message of the person and nothing else.
#[derive(Default)]
pub struct SoFar {
  last: u64,
  told: Told,
}

impl SoFar {
  pub fn take(&mut self, next: Next) {
    let mut lines = self.told.lines.to_vec();
    match next {
      Next::Entries(entries) => {
        for entry in entries {
          self.last = entry.number;
          if let What::Said(text) = entry.what {
            let says = Says::You {
              text,
              pictures: entry.pictures.into(),
            };
            lines.push(Arc::new(Line {
              key: Key::Entry(entry.number),
              says,
            }));
          }
        }
      }
      Next::Back(to) => {
        self.last = to;
        lines.retain(|line| matches!(line.key, Key::Entry(number) if number <= to));
      }
    }
    self.told.lines = lines.into();
  }

  pub fn tasks(&mut self, _tasks: &[Task]) {}

  pub fn last(&self) -> u64 {
    self.last
  }

  pub fn told(&self) -> Told {
    self.told.clone()
  }
}
