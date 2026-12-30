use std::sync::Arc;

use simpleharness_link::tools::{Became, Refusal};
use simpleharness_link::turn::Ended;
use simpleharness_ui::explained::Explained;
use simpleharness_ui::step::State;

use super::Stands;
use super::words::{Form, one_line, programs};
use crate::story::{Brought, Did, Opens, Outcome, Step};

#[derive(Default)]
pub struct Programs {
  used: Vec<String>,
  denied: Vec<String>,
  forbidden: Vec<String>,
  pub denied_input: bool,
  ended_by_refusal: bool,
}

impl Programs {
  pub fn add(&mut self, name: &str, became: Became) {
    if matches!(became, Became::EndedBy(_)) {
      self.ended_by_refusal = true;
    }
    let names = match became {
      Became::EndedBy(Refusal::MouseAndKeyboard) => {
        self.denied_input = true;
        return;
      }
      Became::Used => &mut self.used,
      Became::Denied | Became::EndedBy(Refusal::User) => &mut self.denied,
      Became::NeverAllowed | Became::EndedBy(Refusal::Rule) => &mut self.forbidden,
    };
    if !names.iter().any(|known| known == name) {
      names.push(name.to_owned());
    }
  }

  pub fn is_empty(&self) -> bool {
    self.used.is_empty() && self.denied.is_empty() && self.forbidden.is_empty() && !self.denied_input
  }

  pub fn names(&self) -> Option<String> {
    (!self.used.is_empty()).then(|| one_line(&self.used.join(", ")))
  }

  pub fn without_call(&self, how: &Ended) -> Step {
    // Codex can give the script another ID after the runner has already reported the program.
    let stands = match how {
      Ended::Done => Stands::done(None),
      _ => Stands::stopped(None, Some(how)),
    };
    self.step(None, Opens::Nothing, Arc::default(), stands)
  }

  fn refusals(&self) -> impl Iterator<Item = Outcome> {
    let denied = self.denied.iter().map(|name| Outcome::DeniedProgram(one_line(name)));
    let forbidden = self.forbidden.iter();
    let forbidden = forbidden.map(|name| Outcome::ForbiddenProgram(one_line(name)));
    let input = self.denied_input.then_some(Outcome::DeniedInput);
    denied.chain(forbidden).chain(input)
  }

  pub(super) fn step(&self, said: Option<Explained>, opens: Opens, pictures: Arc<[Brought]>, stands: Stands) -> Step {
    let mut state = stands.state;
    let mut result = stands.result;
    if let State::Failed { after } = state
      && self.ended_by_refusal
    {
      state = State::Done { after };
      result.retain(|outcome| *outcome != Outcome::Failed);
    }
    if self.used.is_empty() && matches!(state, State::Done { .. }) {
      state = State::Done { after: None };
    }
    if let Some(said) = said {
      match self.names() {
        Some(names) => {
          result.insert(0, Outcome::InPrograms(names));
          result.extend(self.refusals());
        }
        None => _ = result.splice(..0, self.refusals()),
      }
      return Step {
        did: Did::said(said),
        lines: None,
        state,
        opens,
        result,
        pictures,
        is_joined: false,
      };
    }
    let (names, form) = if self.used.is_empty() {
      if self.denied.is_empty() && !self.forbidden.is_empty() {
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
    if self.denied_input && !names.is_empty() {
      result.push(Outcome::DeniedInput);
    }
    Step {
      did: programs(names, form),
      lines: None,
      state,
      opens,
      result,
      pictures,
      is_joined: false,
    }
  }
}
