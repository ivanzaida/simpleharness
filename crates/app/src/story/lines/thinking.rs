use std::collections::HashSet;

use simpleharness_link::chat::has_reply_text;
use simpleharness_link::turn::Ended;

use super::event::{Event, News};
use super::lane::Lane;
use crate::story::{Thinking, ThoughtEnd};

#[derive(Default)]
pub(super) struct Activity {
  pub pending: Option<u64>,
  turn: Option<u64>,
  calls: HashSet<String>,
  questions: HashSet<u64>,
  waiting: bool,
  writing: bool,
  compacts: bool,
  current: Option<Thinking>,
  place: Option<usize>,
  words: String,
  pub lost: Option<u64>,
}

fn begins(turn: u64, first: u64, since: u64, gap_since: Option<u64>) -> Thinking {
  Thinking {
    turn,
    first,
    since,
    gap_since,
    words: "".into(),
    end: None,
  }
}

impl Activity {
  pub fn sending(&mut self, since: Option<u64>) {
    if self.turn.is_none() {
      self.pending = since;
    }
  }

  pub fn take(&mut self, event: &Event, lane: &mut Lane) {
    let at = event.at;
    let was_blocked = !self.unblocked();
    let mut since = at;
    let mut end = ThoughtEnd::Done;
    match &event.news {
      News::Begun(_, thinking_since) => {
        since = thinking_since.unwrap_or(at);
        self.finish(at, ThoughtEnd::Interrupted, lane);
        *self = Self {
          turn: Some(event.number),
          ..Self::default()
        };
      }
      _ if self.turn.is_none() => return,
      News::Ended(how) => {
        self.turn = None;
        end = match how {
          Ended::Done => ThoughtEnd::Done,
          Ended::Stopped => ThoughtEnd::Stopped,
          Ended::Failed(_) | Ended::Interrupted => ThoughtEnd::Interrupted,
        };
      }
      News::Called(call) => {
        self.finish(at, end, lane);
        self.calls.insert(call.id.clone());
        self.waiting = false;
        self.writing = false;
      }
      News::CameBack { id, .. } => {
        self.calls.remove(id);
        self.waiting = false;
      }
      News::Asked(asked) if asked.who.script.is_none() => {
        self.finish(at, end, lane);
        self.questions.insert(event.number);
        self.writing = false;
      }
      News::Answered { question, .. } | News::Withdrawn(question) => {
        self.questions.remove(question);
      }
      News::Silent(_) | News::SumsUp => {
        self.waiting = true;
        self.writing = false;
      }
      News::Compacts { .. } => self.compacts = true,
      News::Compacted(_) => {
        self.compacts = false;
        self.waiting = false;
        self.writing = false;
      }
      News::Quiet | News::Holds(_) | News::Fits(_) | News::SummedUp => self.waiting = false,
      News::Text(text) if !text.is_empty() => {
        self.waiting = false;
        self.writing |= has_reply_text(text);
      }
      News::Thought(_)
      | News::TakenBack(_)
      | News::Said { is_meanwhile: true, .. }
      | News::Woken { is_meanwhile: true, .. } => {
        self.waiting = false;
        self.writing = false;
      }
      _ => return,
    }
    let Some(turn) = self.turn.filter(|_| !self.waiting && !self.writing && !self.compacts) else {
      self.finish(at, end, lane);
      return;
    };
    // Calls can overlap a stream of thoughts. Keep the words even while the step owns the line.
    let blocked = !self.unblocked();
    if blocked && !matches!(event.news, News::Thought(_)) {
      return;
    }
    let gap = (turn != event.number).then_some(at);
    let now = self
      .current
      .get_or_insert_with(|| begins(turn, event.first(), since, gap));
    if was_blocked && !blocked {
      now.gap_since = gap;
    }
    if let News::Thought(piece) = &event.news {
      if self.place.is_none() {
        now.first = event.first();
        self.place = Some(lane.reserve_thought(now.first));
      }
      self.words.push_str(piece);
    }
  }

  fn finish(&mut self, at: u64, end: ThoughtEnd, lane: &mut Lane) {
    if let (Some(mut thought), Some(place)) = (self.current.take(), self.place.take())
      && !self.words.trim().is_empty()
    {
      thought.end = Some((at, end));
      thought.words = std::mem::take(&mut self.words).into();
      lane.finish_thought(place, thought);
    }
    self.words.clear();
  }

  fn unblocked(&self) -> bool {
    self.calls.is_empty() && self.questions.is_empty()
  }

  pub fn shown(&self) -> Option<Thinking> {
    if let Some(since) = self.pending {
      return Some(begins(0, 0, since, None));
    }
    let mut thought = self.current.clone()?;
    if let Some(at) = self.lost {
      if self.words.trim().is_empty() {
        return None;
      }
      thought.end = Some((at, ThoughtEnd::Interrupted));
    } else if !self.unblocked() {
      return None;
    }
    thought.words = self.words.as_str().into();
    Some(thought)
  }
}
