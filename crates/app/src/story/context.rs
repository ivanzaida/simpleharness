use std::sync::Arc;

use simpleharness_link::chat::Begun;
use simpleharness_link::memory::{Memory, Written};

use crate::story::Context;

#[derive(Default)]
pub struct Contexts {
  agents: Vec<Agent>,
  /// Of the chat, or since its last memory of that and of what came after it.
  bytes: u64,
}

struct Agent {
  now: Begun,
  fits: Option<u64>,
  told: Option<Context>,
  /// What it holds besides the chat: its instructions and its tools.
  besides: Option<u64>,
}

impl Contexts {
  pub fn begins(&mut self, by: &Begun) {
    let same = self.agents.iter().position(|agent| agent.now.agent == by.agent);
    let mut agent = match same {
      Some(at) => self.agents.remove(at),
      None => Agent {
        now: by.clone(),
        fits: None,
        told: None,
        besides: None,
      },
    };
    if !is_same_model(&agent.now, by) {
      agent.fits = None;
    }
    agent.now = by.clone();
    self.agents.insert(0, agent);
  }

  pub fn grows(&mut self, bytes: u64) {
    self.bytes += bytes;
  }

  pub fn takes_back(&mut self, bytes: u64) {
    self.bytes = self.bytes.saturating_sub(bytes);
  }

  pub fn holds(&mut self, holds: u64) {
    let besides = holds.saturating_sub(tokens(self.bytes));
    if let Some(agent) = self.agents.first_mut() {
      agent.besides = Some(agent.besides.map_or(besides, |known| known.min(besides)));
      agent.told = Some(Context {
        by: agent.now.clone(),
        holds,
        fits: agent.fits,
      });
    }
  }

  pub fn fits(&mut self, fits: u64) {
    if let Some(agent) = self.agents.first_mut() {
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
    self.bytes = bytes(memory);
    for agent in &mut self.agents {
      if let (Some(told), Some(besides)) = (&mut agent.told, agent.besides) {
        told.holds = told.holds.min(besides.saturating_add(tokens(self.bytes)));
      }
    }
  }

  pub fn told(&self) -> Arc<[Context]> {
    self.agents.iter().filter_map(|agent| agent.told.clone()).collect()
  }
}

fn tokens(bytes: u64) -> u64 {
  const BYTES_OF_A_TOKEN: u64 = 4;
  bytes / BYTES_OF_A_TOKEN
}

fn bytes(memory: &Memory) -> u64 {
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
  said.chain(plan).chain(files).chain(written).sum::<usize>() as u64
}

fn is_same_model(one: &Begun, other: &Begun) -> bool {
  (&one.account, &one.model) == (&other.account, &other.model)
}
