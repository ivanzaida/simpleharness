use std::collections::BTreeSet;
use std::mem;
use std::sync::Arc;

use lurq::core::Signal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use simpleharness_link::commands::Command;
use simpleharness_link::later::{Every, Times};
use simpleharness_link::messages::{Refusal, TakenOut, With};
use simpleharness_ui::signals::set;

use crate::chat::attached::queue::Queue;
use crate::known::{Attached, Draft, Editing, Edits, OfProject, OpenChat};

const MINUTE: u64 = 60_000;

#[derive(Clone, PartialEq)]
pub struct Held {
  pub was: AsPlanned,
  pub is: Is,
}

#[derive(Clone, PartialEq)]
pub enum Is {
  There { pictures: Arc<[Attached]> },
  LeftByTheWindowBefore { left_out: BTreeSet<usize> },
  GoneOrChanged { has_own_words: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AsPlanned {
  text_hash: String,
  pub command: Option<Command>,
  pub pictures: usize,
  pub with: With,
  pub times: Times,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Changing {
  planned: u64,
  was: AsPlanned,
  text: String,
  picked: Option<Command>,
  left_out: BTreeSet<usize>,
  with: Option<With>,
  #[serde(skip)]
  behind_command: Option<OfProject>,
}

impl Changing {
  pub fn behind_command(&self) -> Option<&OfProject> {
    self.behind_command.as_ref()
  }

  pub fn length(&self) -> usize {
    self.text.len()
  }
}

/// The next window can be of a newer build, and what std hashes with may be another one there.
fn hash_of(text: &str) -> String {
  let hash = Sha256::digest(text);
  hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl AsPlanned {
  fn of(taken: &TakenOut) -> Self {
    let TakenOut { message, with, times } = taken;
    Self {
      text_hash: hash_of(&message.text),
      command: message.command.clone(),
      pictures: message.images.len(),
      with: with.clone(),
      times: times
        .clone()
        .unwrap_or_else(|| unreachable!("the runner says when a planned one goes")),
    }
  }

  fn says(&self, text: &Signal<String>) -> bool {
    text.with_untracked(|text| hash_of(text) == self.text_hash)
  }

  /// A series that has gone once meanwhile is still the same.
  fn is_still(&self, now: &Self) -> bool {
    let (own, other) = (&self.times, &now.times);
    let goes_as_before = match own.every {
      None => own.next == other.next,
      Some(Every::Day | Every::Weekday) => own.clock == other.clock,
      Some(Every::Minutes(every)) => own.next.abs_diff(other.next).is_multiple_of(u64::from(every) * MINUTE),
    };
    (&self.text_hash, &self.command, self.pictures) == (&now.text_hash, &now.command, now.pictures)
      && (&self.with, own.every) == (&now.with, other.every)
      && goes_as_before
  }
}

impl Held {
  pub fn taken(taken: TakenOut) -> (Self, Draft) {
    let (was, draft) = (AsPlanned::of(&taken), Draft::of(taken.message));
    let pictures = draft.pictures.get_untracked();
    let is = Is::There { pictures };
    (Self { was, is }, draft)
  }

  fn left_out(&self, draft: &Draft) -> BTreeSet<usize> {
    match &self.is {
      Is::There { pictures } => draft.pictures.with_untracked(|there| {
        let is_there = |own: &Attached| {
          there
            .iter()
            .any(|there| Arc::ptr_eq(&there.image.bytes, &own.image.bytes))
        };
        let left_out = pictures.iter().enumerate().filter(|(_, own)| !is_there(own));
        left_out.map(|(at, _)| at).collect()
      }),
      Is::LeftByTheWindowBefore { left_out } => left_out.clone(),
      Is::GoneOrChanged { .. } => BTreeSet::new(),
    }
  }

  fn has_own_words(&self, draft: &Draft) -> bool {
    let before: &[Attached] = match &self.is {
      Is::There { pictures } => pictures,
      Is::LeftByTheWindowBefore { .. } | Is::GoneOrChanged { .. } => &[],
    };
    !self.was.says(&draft.text)
      || draft.picked.with_untracked(|picked| *picked != self.was.command)
      || draft.pictures.with_untracked(|own| **own != *before)
  }
}

impl OpenChat {
  pub(super) fn changing_from_the_lowest(&self) -> Vec<Changing> {
    let mut with = self.chosen.get_untracked();
    let changing = self.edited().filter_map(|editing| {
      let with = match &editing.what {
        Edits::Waiting { chosen_before, .. } | Edits::Planned { chosen_before, .. } => {
          mem::replace(&mut with, chosen_before.clone())
        }
        Edits::Earlier { .. } | Edits::Sent { .. } => None,
      };
      let Edits::Planned { number, held, .. } = &editing.what else {
        return None;
      };
      let held = held.get_untracked();
      Some(Changing {
        planned: *number,
        text: editing.draft.text.get_untracked(),
        picked: editing.draft.picked.get_untracked(),
        behind_command: self.behind_command(&editing.draft),
        left_out: held.left_out(&editing.draft),
        was: held.was,
        with,
      })
    });
    let mut changing: Vec<_> = changing.collect();
    changing.reverse();
    changing
  }

  pub(super) fn goes_on_changing(&self, changing: Vec<Changing>) {
    for Changing {
      planned,
      was,
      text,
      picked,
      left_out,
      with,
      behind_command: _,
    } in changing
    {
      let held = Held {
        was,
        is: Is::LeftByTheWindowBefore { left_out },
      };
      let draft = Draft::new(text, Arc::default());
      draft.picked.set(picked);
      let editing = Editing {
        what: Edits::Planned {
          number: planned,
          held: Signal::new(held),
          chosen_before: self.chosen.get_untracked(),
        },
        draft,
        stood_there_before: self.editing.get_untracked(),
      };
      self.chosen.set(with);
      self.editing.set(Some(Arc::new(editing)));
    }
  }

  /// To a window that has held it before, the runner also says `None` as long as it has not noticed that the line to that one was
  /// cut. So it stays in the box then, and whoever sends it hears whether it is gone.
  pub(super) fn is_held_again(&self, planned: u64, answer: Result<Option<TakenOut>, Refusal>) {
    let mut all = self.edited();
    let Some(editing) = all.find(|editing| editing.planned() == Some(planned)) else {
      if matches!(answer, Ok(Some(_))) {
        self.let_go_planned(planned);
      }
      return;
    };
    let (Edits::Planned { held, .. }, draft) = (&editing.what, &editing.draft) else {
      unreachable!("only a planned one has this number");
    };
    let before = held.get_untracked();
    let gone = || {
      // Asked first: by the time that this says no, the picture is in the draft.
      let is_on_its_way = Queue::of(self).with_untracked(|queue| queue.is_on_its_way(draft));
      Held {
        was: before.was.clone(),
        is: Is::GoneOrChanged {
          has_own_words: is_on_its_way || before.has_own_words(draft),
        },
      }
    };
    let is_left_by_the_window_before = matches!(before.is, Is::LeftByTheWindowBefore { .. });
    match answer {
      Ok(Some(_)) if matches!(before.is, Is::GoneOrChanged { .. }) => self.let_go_planned(planned),
      Ok(Some(taken)) => {
        let was = AsPlanned::of(&taken);
        // The runner can have taken what was sent from here, and have gone before it said so.
        let is_own_change = before.has_own_words(draft) && was.says(&draft.text);
        if !before.was.is_still(&was) && !is_own_change {
          self.let_go_planned(planned);
          held.set(gone());
          return;
        }
        let is = match &before.is {
          Is::LeftByTheWindowBefore { left_out } => {
            let pictures = Draft::of(taken.message).pictures.get_untracked();
            let stays = |(at, _): &(usize, &Attached)| was.pictures != before.was.pictures || !left_out.contains(at);
            let stay = pictures.iter().enumerate().filter(stays);
            let stay: Vec<_> = stay.map(|(_, picture)| picture.clone()).collect();
            draft
              .pictures
              .update(|own| *own = stay.iter().chain(&**own).cloned().collect());
            Is::There { pictures }
          }
          is => is.clone(),
        };
        set(held, Held { was, is });
      }
      Ok(None) if is_left_by_the_window_before => held.set(gone()),
      Err(refusal) if is_left_by_the_window_before => {
        held.set(gone());
        self.refused.set(Some(refusal.into()));
      }
      Ok(None) | Err(_) => {}
    }
  }
}
