use std::sync::Arc;

use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::chat::Begun;
use simpleharness_link::helper::{Stage, Stopper, Terms};
use simpleharness_link::turn::Ended;

use crate::story::lines::lane::Lane;
use crate::story::lines::thinking::Activity;
use crate::story::lines::{at_work, work};
use crate::story::steps::{Handed, sum};
use crate::story::{Helper, HelperIsAt, Key, Lost, Says};

pub struct Helping {
  pub lane: Lane,
  pub activity: Activity,
  now: Handed,
  by: Begun,
  works_for: String,
  terms: Terms,
  begun: u64,
  stopped_by: Option<Stopper>,
  changed: Option<Lines>,
  lost: Option<Lost>,
  told: Option<Arc<Helper>>,
}

pub struct Order<'a> {
  pub by: &'a Begun,
  pub name: &'a str,
  pub task: &'a str,
  pub call: &'a str,
  pub terms: &'a Terms,
  pub is_message: bool,
}

impl Helping {
  pub fn new(helper: u32, by: &Begun) -> Self {
    Self {
      lane: Lane::default(),
      activity: Activity::default(),
      now: Handed {
        helper,
        time: 0,
        call: String::new(),
        name: String::new(),
        agent: String::new(),
        since: 0,
        stage: Stage::Works,
        in_background: false,
        in_worktree: false,
        read_only: false,
        over: None,
        changed: None,
      },
      by: by.clone(),
      works_for: String::new(),
      terms: Terms::default(),
      begun: 0,
      stopped_by: None,
      changed: None,
      lost: None,
      told: None,
    }
  }

  pub fn begins(&mut self, number: u64, at: u64, order: &Order<'_>, works_for: String) {
    self.lane.begins(number, order.by, at);
    self.activity = Activity::begun(number, at);
    let task = match order.is_message {
      true => Says::Written([order.task.into()].into()),
      false => Says::Task(order.task.to_owned()),
    };
    self.lane.says(number, Key::Entry(number), task);
    // Both come from one entry, and no step has its number.
    self.lane.answers(number, Key::Several(number), order.by);
    self.now = Handed {
      helper: self.now.helper,
      time: self.now.time + 1,
      call: order.call.to_owned(),
      name: order.name.to_owned(),
      agent: order.by.agent.clone(),
      since: at,
      stage: Stage::Works,
      in_background: order.terms.in_background,
      in_worktree: order.terms.worktree.is_some(),
      read_only: order.terms.read_only,
      over: None,
      changed: None,
    };
    self.by = order.by.clone();
    self.lane.works_for(&works_for);
    self.works_for = works_for;
    self.terms = order.terms.clone();
    (self.begun, self.stopped_by) = (at, None);
  }

  /// Its time counts only from where it works.
  pub fn is_at(&mut self, stage: Stage, at: u64) {
    (self.now.stage, self.now.since) = (stage, at);
    if stage == Stage::Works {
      self.activity.begins_to_work(at);
    }
  }

  pub fn stopped_by(&mut self, stopper: Stopper) {
    self.stopped_by = Some(stopper);
  }

  pub fn now(&self) -> &Handed {
    &self.now
  }

  pub fn changed(&mut self, files: &[Edited]) {
    let lines = sum(files.iter().map(|file| file.lines));
    self.now.changed = sum([self.now.changed, lines]);
    self.changed = sum([self.changed, lines]);
  }

  pub fn ends(&mut self, number: u64, at: u64, how: &Ended) {
    self.lane.ends(number, at, how, false);
    self.now.over = Some((at, how.clone()));
  }

  pub fn is_lost(&mut self, lost: Option<Lost>) {
    self.lane.is_lost(lost);
    self.lost = lost;
  }

  pub fn remember(&mut self, before: &Self) {
    self.lane.remember(&before.lane);
    self.told.clone_from(&before.told);
  }

  pub fn told(&mut self, is_asked: bool) -> Arc<Helper> {
    let (activity, works) = (&self.activity, self.now.stage == Stage::Works);
    self.lane.settle(|lane| {
      let (_, does, _) = at_work(activity, lane, is_asked).filter(|_| works)?;
      Some(does)
    });
    let over = self.now.over.as_ref().map(|(at, how)| (*at, how));
    let (broke_off, last_seen) = match self.lost {
      Some(Lost::BrokeOff { at }) => (Some((at, &Ended::Interrupted)), None),
      Some(Lost::OutOfReach { at }) => (None, Some(at)),
      None => (None, None),
    };
    let is_at = match over.or(broke_off) {
      None => match self.now.stage {
        Stage::WaitsForPlace => HelperIsAt::Place,
        Stage::WaitsForAgent => HelperIsAt::Agent,
        Stage::MakesWorktree => HelperIsAt::Worktree,
        Stage::Works => match last_seen {
          Some(at) => HelperIsAt::LastSeen {
            after: at.saturating_sub(self.now.since),
          },
          None => HelperIsAt::Work { since: self.now.since },
        },
      },
      Some((at, how)) => HelperIsAt::End {
        how: how.clone(),
        by: self.stopped_by,
        after: at.saturating_sub(self.now.since),
      },
    };
    let before = self.told.as_ref().and_then(|told| told.work.as_ref());
    let work = match is_at {
      HelperIsAt::Work { .. } => work(&self.activity, &self.lane, is_asked, before),
      _ => None,
    };
    let helper = Helper {
      work,
      number: self.now.helper,
      name: self.now.name.clone(),
      by: self.by.clone(),
      works_for: self.works_for.clone(),
      begun: self.begun,
      is_at,
      worktree: self.terms.worktree,
      can_go_on: self.terms.works_for.is_some(),
      changed: self.changed,
      lines: self.lane.lines().clone(),
    };
    let told = self.told.take().filter(|told| **told == helper);
    let told = told.unwrap_or_else(|| Arc::new(helper));
    self.told = Some(told.clone());
    told
  }
}
