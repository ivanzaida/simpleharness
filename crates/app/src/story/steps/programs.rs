use simpleharness_link::tools::Became;
use simpleharness_link::turn::Ended;
use simpleharness_ui::step::State;

use super::Stands;
use super::words::{Form, one_line, programs};
use crate::story::{Opens, Outcome, Step};

#[derive(Default)]
pub struct Programs {
  used: Vec<String>,
  denied: Vec<String>,
  forbidden: Vec<String>,
}

impl Programs {
  pub fn add(&mut self, name: &str, became: Became) {
    let names = match became {
      Became::Used => &mut self.used,
      Became::Denied => &mut self.denied,
      Became::NeverAllowed => &mut self.forbidden,
    };
    if !names.iter().any(|known| known == name) {
      names.push(name.to_owned());
    }
  }

  pub fn is_empty(&self) -> bool {
    self.used.is_empty() && self.denied.is_empty() && self.forbidden.is_empty()
  }

  pub fn without_call(&self, how: &Ended) -> Step {
    // Codex can give the script another ID after the runner has already reported the program.
    let stands = match how {
      Ended::Done => Stands::done(None),
      _ => Stands::stopped(None, Some(how)),
    };
    self.step(Opens::Nothing, stands)
  }

  pub(super) fn step(&self, opens: Opens, stands: Stands) -> Step {
    let mut state = stands.state;
    let mut result = stands.result;
    let (names, form) = if self.used.is_empty() {
      // A script can catch a refusal and go on until its result arrives or the turn ends.
      if matches!(state, State::Done { .. } | State::Failed { .. }) {
        state = State::Done { after: None };
        result.clear();
      }
      if self.denied.is_empty() {
        result.insert(0, Outcome::NotAllowed);
        (&self.forbidden, Form::Wants)
      } else {
        result.insert(0, Outcome::Denied);
        (&self.denied, Form::Wants)
      }
    } else {
      let form = match state {
        State::Running { .. } => Form::Does,
        _ => Form::Did,
      };
      result.extend(self.denied.iter().map(|name| Outcome::DeniedProgram(one_line(name))));
      (&self.used, form)
    };
    if !self.used.is_empty() || !self.denied.is_empty() {
      result.extend(
        self
          .forbidden
          .iter()
          .map(|name| Outcome::ForbiddenProgram(one_line(name))),
      );
    }
    Step {
      did: programs(&names.join(", "), form),
      lines: None,
      state,
      opens,
      result,
    }
  }
}
