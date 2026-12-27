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
  pub denied_input: bool,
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
    self.used.is_empty() && self.denied.is_empty() && self.forbidden.is_empty() && !self.denied_input
  }

  pub fn without_call(&self, how: &Ended) -> Step {
    // Codex can give the script another ID after the runner has already reported the program.
    let stands = match how {
      Ended::Done => Stands::done(None),
      _ => Stands::stopped(None, Some(how)),
    };
    self.step(Opens::Nothing, stands)
  }

  fn ended_by_refusal(&self, opens: &Opens) -> bool {
    let Opens::Used { back: Some(back), .. } = opens else {
      return false;
    };
    // The runner repeats refusals after the frame even when the script caught them. Only the leading error says why it ended.
    let first = back.text.lines().next().unwrap_or_default();
    let why = first
      .strip_prefix("Failed: ")
      .or_else(|| {
        let place = first.strip_prefix("Failed in ")?;
        let (_, why) = place.split_once(": ")?;
        Some(why)
      })
      .unwrap_or(first);
    if (self.denied_input || !self.denied.is_empty())
      && (why.starts_with("The user said no to this call") || why.starts_with("Permission denied."))
    {
      return true;
    }
    !self.forbidden.is_empty()
      && (why.starts_with("simpleharness itself cannot be used")
        || why.starts_with("The program changed or could not be verified")
        || why.starts_with("In ") && why.contains(" Windows asks about rights, accounts or safety")
        || self.forbidden.iter().any(|name| {
          why.strip_prefix(name).is_some_and(|rest| {
            rest.starts_with(" is a terminal,")
              || rest.starts_with(" keeps passwords,")
              || rest.starts_with(" cannot be used.")
          })
        }))
  }

  pub(super) fn step(&self, opens: Opens, stands: Stands) -> Step {
    let mut state = stands.state;
    let mut result = stands.result;
    if let State::Failed { after } = state
      && self.ended_by_refusal(&opens)
    {
      state = State::Done { after };
      result.retain(|outcome| *outcome != Outcome::Failed);
    }
    let (names, form) = if self.used.is_empty() {
      if matches!(state, State::Done { .. }) {
        state = State::Done { after: None };
      }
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
    }
  }
}
