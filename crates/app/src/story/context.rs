use std::sync::Arc;

use simpleharness_link::chat::Begun;

use crate::story::Context;

#[derive(Default)]
pub struct Contexts(Vec<Agent>);

struct Agent {
  now: Begun,
  fits: Option<u64>,
  told: Option<Context>,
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

  pub fn told(&self) -> Arc<[Context]> {
    self.0.iter().filter_map(|agent| agent.told.clone()).collect()
  }
}

fn is_same_model(one: &Begun, other: &Begun) -> bool {
  (&one.account, &one.model) == (&other.account, &other.model)
}
