use simpleharness_link::chat::{Entry, Next, Waiting, WaitingParts, What};
use simpleharness_link::turn::Step;

/// What a phone could need of a chat, from its beginning on or only of what still goes on.
#[derive(Default)]
pub(super) struct Story {
  pub entries: Vec<Entry>,
  pub waiting: Vec<Waiting>,
  last: u64,
  parts: WaitingParts,
  /// Until then only a part of what was there already has come.
  comes_until: Option<u64>,
  has_waiting: bool,
}

impl Story {
  pub fn comes_until(&mut self, last: u64) {
    self.comes_until = Some(self.comes_until.map_or(last, |other| other.min(last)));
  }

  pub fn is_here(&self) -> bool {
    self.has_waiting && self.comes_until.is_some_and(|until| self.last >= until)
  }

  pub fn hears(&mut self, next: Next) {
    match self.parts.join(next) {
      None => {}
      Some(Next::Entries(entries)) => self.add(entries),
      Some(Next::Waiting { entries, waiting, .. }) => {
        self.add(entries);
        self.waiting = waiting;
        self.has_waiting = true;
      }
      Some(Next::Back(to)) => self.goes_back(to),
    }
  }

  fn add(&mut self, entries: Vec<Entry>) {
    for mut entry in entries {
      self.last = entry.number;
      if !is_told(&entry.what) {
        continue;
      }
      if let What::Step(Step::ToolResult { answer, .. }) = &mut entry.what {
        answer.images = Vec::new();
      }
      if !self.entries.last_mut().is_some_and(|last| last.join_piece(&entry)) {
        self.entries.push(entry);
      }
    }
  }

  fn goes_back(&mut self, to: u64) {
    let kept = self.entries.partition_point(|entry| entry.number <= to);
    let cut = self.entries.drain(kept..).next();
    if let Some(mut entry) = cut
      && let What::Step(Step::Text(text)) = &mut entry.what
    {
      // A text counts its bytes, so the end of what is kept can stand in its middle.
      let left = to.saturating_sub(entry.number.saturating_sub(text.len() as u64));
      text.truncate(text.floor_char_boundary(usize::try_from(left).unwrap_or(usize::MAX)));
      if !text.is_empty() {
        entry.number = to;
        self.entries.push(entry);
      }
    }
    self.last = self.last.min(to);
    self.comes_until = self.comes_until.map(|until| until.min(to));
  }
}

fn is_told(what: &What) -> bool {
  !matches!(
    what,
    What::Step(Step::Thought(_) | Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::SumsUp(_))
      | What::OfScript { .. }
      | What::Program(_)
      | What::Checked(_)
  )
}

#[cfg(test)]
mod tests {
  use simpleharness_link::chat::Entry;

  use super::*;

  fn entry(number: u64, what: What) -> Entry {
    Entry {
      number,
      at: 0,
      what,
      thinking_since: None,
      pictures: Vec::new(),
      planned_by: None,
      was_planned: false,
      command: None,
      device: None,
    }
  }

  fn text(number: u64, text: &str) -> Entry {
    entry(number, What::Step(Step::Text(text.into())))
  }

  fn waits() -> Next {
    Next::Waiting {
      entries: Vec::new(),
      waiting: Vec::new(),
      more: false,
      entered: Vec::new(),
      takes_messages: false,
      untold: Vec::new(),
      planned: Vec::new(),
      goal: None,
      suggestion: None,
    }
  }

  #[test]
  fn text_that_was_not_saved_is_cut_where_the_runner_says() {
    let mut story = Story::default();
    let said = entry(1, What::Said("Go".into()));
    story.hears(Next::Entries(vec![said.clone(), text(4, "One"), text(8, " two")]));
    assert_eq!(story.entries, [said.clone(), text(8, "One two")]);
    story.hears(Next::Back(5));
    assert_eq!(story.entries, [said.clone(), text(5, "One ")]);
    story.hears(Next::Back(1));
    assert_eq!(story.entries, [said]);
  }

  #[test]
  fn chat_is_here_once_all_that_was_there_has_come() {
    let mut story = Story::default();
    story.comes_until(8);
    story.hears(waits());
    story.hears(Next::Entries(vec![text(4, "One")]));
    assert!(!story.is_here());
    story.hears(Next::Entries(vec![entry(8, What::Step(Step::Thought("Hm".into())))]));
    assert!(story.is_here());
    let mut story = Story::default();
    story.comes_until(8);
    story.hears(Next::Back(4));
    story.hears(Next::Entries(vec![text(4, "One")]));
    assert!(!story.is_here());
    story.hears(waits());
    assert!(story.is_here());
  }
}
