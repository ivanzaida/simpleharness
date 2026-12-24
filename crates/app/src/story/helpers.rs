use std::sync::Arc;

use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::chat::Begun;
use simpleharness_link::turn::Ended;
use simpleharness_ui::step::State;

use crate::story::lines::lane::Lane;
use crate::story::steps::{Handed, sum};
use crate::story::{Helper, Key, Says};

pub struct Helping {
  pub lane: Lane,
  now: Handed,
  by: Begun,
  works_for: String,
  changed: Option<Lines>,
  broke_off: Option<u64>,
  told: Option<Arc<Helper>>,
}

pub struct Order<'a> {
  pub by: &'a Begun,
  pub name: &'a str,
  pub task: &'a str,
  pub call: &'a str,
}

impl Helping {
  pub fn new(helper: u32, by: &Begun) -> Self {
    Self {
      lane: Lane::default(),
      now: Handed {
        helper,
        time: 0,
        call: String::new(),
        name: String::new(),
        agent: String::new(),
        since: 0,
        over: None,
        changed: None,
      },
      by: by.clone(),
      works_for: String::new(),
      changed: None,
      broke_off: None,
      told: None,
    }
  }

  pub fn begins(&mut self, number: u64, at: u64, order: &Order<'_>, works_for: String) {
    self.lane.begins(order.by, at);
    let task = Says::Task(order.task.to_owned());
    self.lane.says(number, Key::Entry(number), task);
    // Both come from one entry, and no step has its number.
    self
      .lane
      .says(number, Key::Several(number), Says::Agent(order.by.clone()));
    self.now = Handed {
      helper: self.now.helper,
      time: self.now.time + 1,
      call: order.call.to_owned(),
      name: order.name.to_owned(),
      agent: order.by.agent.clone(),
      since: at,
      over: None,
      changed: None,
    };
    self.by = order.by.clone();
    self.works_for = works_for;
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
    self.lane.ends(number, how, false);
    self.now.over = Some((at, how.clone()));
  }

  pub fn breaks_off(&mut self, at: Option<u64>) {
    self.lane.breaks_off(at.is_some());
    self.broke_off = at;
  }

  pub fn remember(&mut self, before: &Self) {
    self.lane.remember(&before.lane);
    self.told.clone_from(&before.told);
  }

  pub fn told(&mut self) -> Arc<Helper> {
    self.lane.settle();
    let over = self.now.over.as_ref().map(|(at, how)| (*at, how));
    let state = match over.or(self.broke_off.map(|at| (at, &Ended::Interrupted))) {
      None => State::Running { since: self.now.since },
      Some((at, how)) => {
        let after = Some(at.saturating_sub(self.now.since));
        match how {
          Ended::Done => State::Done { after },
          Ended::Failed(_) => State::Failed { after },
          Ended::Stopped | Ended::Interrupted => State::Stopped { after },
        }
      }
    };
    let helper = Helper {
      number: self.now.helper,
      name: self.now.name.clone(),
      by: self.by.clone(),
      works_for: self.works_for.clone(),
      state,
      changed: self.changed,
      lines: self.lane.lines().clone(),
    };
    let told = self.told.take().filter(|told| **told == helper);
    let told = told.unwrap_or_else(|| Arc::new(helper));
    self.told = Some(told.clone());
    told
  }
}
