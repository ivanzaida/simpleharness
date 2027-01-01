use std::collections::HashSet;

use simpleharness_link::chat::has_reply_text;
use simpleharness_link::turn::Ended;

use super::event::{Event, News};
use super::lane::Lane;
use crate::story::{Does, Lost, Thinking, ThoughtEnd};

#[derive(Default)]
pub(crate) struct Activity {
  pub pending: Option<u64>,
  turn: Option<u64>,
  calls: HashSet<String>,
  questions: HashSet<u64>,
  waiting: bool,
  writing: bool,
  wrote: u64,
  compacts: bool,
  /// `None` while something else stands in place of the line at work.
  does: Option<Does>,
  does_since: u64,
  current: Option<Thinking>,
  place: Option<usize>,
  words: String,
  lost: Option<Lost>,
}

/// Each piece of a text would else have the line at work rendered.
const TOLD_EVERY: u64 = 500;

impl Activity {
  /// A helper begins no turn that is told of like one of the chat.
  pub fn begun(turn: u64, at: u64) -> Self {
    Self {
      turn: Some(turn),
      does: Some(Does::Thinks),
      does_since: at,
      ..Self::default()
    }
  }

  pub fn begins_to_work(&mut self, at: u64) {
    self.does_since = self.does_since.max(at);
  }

  pub fn sending(&mut self, since: Option<u64>) {
    if self.turn.is_none() {
      self.pending = since;
    }
  }

  /// Without a lane the thoughts are left out.
  pub fn take(&mut self, event: &Event, lane: Option<&mut Lane>) {
    let since = match &event.news {
      News::Begun(_, thinking_since) => thinking_since.unwrap_or(event.at),
      _ => event.at,
    };
    self.hears(event, since, lane);
    let does = self.does_now();
    if self.does != does {
      (self.does, self.does_since) = (does, since);
    }
  }

  fn does_now(&self) -> Option<Does> {
    self.turn?;
    if self.waiting || self.compacts || !self.questions.is_empty() {
      return None;
    }
    Some(match () {
      () if self.writing => Does::Writes,
      () if !self.calls.is_empty() => Does::Waits,
      () => Does::Thinks,
    })
  }

  fn hears(&mut self, event: &Event, since: u64, mut lane: Option<&mut Lane>) {
    let at = event.at;
    let mut end = ThoughtEnd::Done;
    match &event.news {
      News::Begun(..) => {
        self.finish(at, ThoughtEnd::Interrupted, lane.as_deref_mut());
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
        self.finish(at, end, lane.as_deref_mut());
        self.calls.insert(call.id.clone());
        self.waiting = false;
        self.writing = false;
      }
      News::CameBack { id, .. } => {
        self.calls.remove(id);
        self.waiting = false;
      }
      News::Asked(asked) if asked.who.script.is_none() => {
        self.finish(at, end, lane.as_deref_mut());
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
        if self.writing && at >= self.wrote + TOLD_EVERY {
          self.wrote = at;
        }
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
    // Calls can overlap a stream of thoughts.
    let is_blocked = !self.calls.is_empty() || !self.questions.is_empty();
    if is_blocked && !matches!(event.news, News::Thought(_)) {
      return;
    }
    let now = self.current.get_or_insert_with(|| Thinking {
      turn,
      first: event.first(),
      since,
      words: "".into(),
      end: None,
    });
    if let (News::Thought(piece), Some(lane)) = (&event.news, lane) {
      if self.place.is_none() {
        now.first = event.first();
        self.place = Some(lane.reserve_thought(now.first));
      }
      self.words.push_str(piece);
      if let Some(place) = self.place.filter(|_| !self.words.trim().is_empty()) {
        lane.thinks(place);
      }
    }
  }

  fn finish(&mut self, at: u64, end: ThoughtEnd, lane: Option<&mut Lane>) {
    if let (Some(mut thought), Some(place), Some(lane)) = (self.current.take(), self.place.take(), lane)
      && !self.words.trim().is_empty()
    {
      thought.end = Some((at, end));
      thought.words = std::mem::take(&mut self.words).into();
      lane.finish_thought(place, thought);
    }
    self.words.clear();
  }

  /// Until there is `None` again, what is told of it stands as it was.
  pub fn is_lost(&mut self, lost: Option<Lost>, lane: &mut Lane) {
    self.lost = lost;
    let Some((mut thought, place)) = self.thought().zip(self.place) else {
      return;
    };
    let end = lost.map(|lost| match lost {
      Lost::BrokeOff { at } => (at, ThoughtEnd::Interrupted),
      Lost::OutOfReach { at } => (at, ThoughtEnd::Done),
    });
    match end {
      Some(_) => {
        thought.end = end;
        lane.finish_thought(place, thought);
      }
      None => lane.thinks(place),
    }
  }

  pub fn thought(&self) -> Option<Thinking> {
    let mut thought = self.current.clone().filter(|_| !self.words.trim().is_empty())?;
    thought.words = self.words.as_str().into();
    Some(thought)
  }

  /// The same as [`Self::does`] where a question alone would have it say nothing.
  pub fn runs(&self) -> Option<(u64, Does, u64)> {
    let turn = self.turn.filter(|_| self.lost.is_none())?;
    Some((turn, Does::Waits, self.does_since))
  }

  pub fn wrote(&self) -> u64 {
    self.wrote
  }

  /// The turn, what it does and since when.
  pub fn does(&self) -> Option<(u64, Does, u64)> {
    if let Some(since) = self.pending {
      return Some((0, Does::Thinks, since));
    }
    let turn = self.turn.filter(|_| self.lost.is_none())?;
    Some((turn, self.does?, self.does_since))
  }
}
