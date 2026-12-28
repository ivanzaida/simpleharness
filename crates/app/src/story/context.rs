use std::sync::Arc;

use simpleharness_link::chat::Begun;
use simpleharness_link::memory::{Memory, Written};

use crate::story::Context;

#[derive(Default)]
pub struct Contexts(Vec<Agent>);

struct Agent {
  now: Begun,
  fits: Option<u64>,
  told: Option<Context>,
  /// What it has ever held at least, which is mostly what each of its requests begins with.
  least: u64,
}

impl Contexts {
  pub fn begins(&mut self, by: &Begun) {
    let same = self.0.iter().position(|agent| agent.now.agent == by.agent);
    let mut agent = match same {
      Some(at) => self.0.remove(at),
      None => Agent {
        now: by.clone(),
        fits: None,
        told: None,
        least: u64::MAX,
      },
    };
    if !is_same_model(&agent.now, by) {
      agent.fits = None;
    }
    agent.now = by.clone();
    self.0.insert(0, agent);
  }

  pub fn holds(&mut self, holds: u64) {
    if let Some(agent) = self.0.first_mut() {
      agent.least = agent.least.min(holds);
      agent.told = Some(Context {
        by: agent.now.clone(),
        holds,
        fits: agent.fits,
      });
    }
  }

  pub fn fits(&mut self, fits: u64) {
    if let Some(agent) = self.0.first_mut() {
      agent.fits = Some(fits);
      if let Some(told) = &mut agent.told
        && is_same_model(&told.by, &agent.now)
      {
        told.fits = Some(fits);
      }
    }
  }

  /// Estimated, until each says at its next step what it holds now.
  pub fn begin_anew(&mut self, memory: &Memory) {
    let memory = tokens(memory);
    for agent in &mut self.0 {
      if let Some(told) = &mut agent.told {
        told.holds = told.holds.min(agent.least.saturating_add(memory));
      }
    }
  }

  pub fn told(&self) -> Arc<[Context]> {
    self.0.iter().filter_map(|agent| agent.told.clone()).collect()
  }
}

fn tokens(memory: &Memory) -> u64 {
  const BYTES_OF_A_TOKEN: usize = 4;
  let Written {
    decided,
    did_not_work,
    found_out,
    stands,
  } = &memory.written;
  let said = memory.said.iter().map(|said| said.text.len());
  let plan = memory.plan.iter().map(|plan| plan.plan.len());
  let files = memory.changed_files.iter().map(String::len);
  let written = [decided, did_not_work, found_out, stands].map(String::len);
  (said.chain(plan).chain(files).chain(written).sum::<usize>() / BYTES_OF_A_TOKEN) as u64
}

fn is_same_model(one: &Begun, other: &Begun) -> bool {
  (&one.account, &one.model) == (&other.account, &other.model)
}
