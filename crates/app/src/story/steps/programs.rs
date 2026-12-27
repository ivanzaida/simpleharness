use simpleharness_link::tools::Became;

use crate::story::Outcome;

#[derive(Clone, Default)]
pub struct Programs(Vec<(String, Became)>);

impl Programs {
  pub fn add(&mut self, name: String, became: Became) {
    if self.0.iter().any(|(known, was)| *known == name && *was == became) {
      return;
    }
    self.0.push((name, became));
  }

  pub fn is_empty(&self) -> bool {
    self.0.is_empty()
  }

  pub fn has_used(&self) -> bool {
    self.0.iter().any(|(_, became)| *became == Became::Used)
  }

  pub fn target(&self) -> Option<String> {
    let used = self.names(|became| became == Became::Used);
    let names = match used.is_empty() {
      true => self.names(|became| became != Became::Used),
      false => used,
    };
    (!names.is_empty()).then(|| names.join(", "))
  }

  pub fn outcomes(&self) -> Vec<Outcome> {
    let has = |which: Became| self.0.iter().any(|(_, became)| *became == which);
    let denied = has(Became::Denied).then_some(Outcome::Denied);
    let never = has(Became::NeverAllowed).then_some(Outcome::NotAllowed);
    denied.into_iter().chain(never).collect()
  }

  fn names(&self, keep: impl Fn(Became) -> bool) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for (name, became) in &self.0 {
      if keep(*became) && !names.iter().any(|known| *known == name) {
        names.push(name);
      }
    }
    names
  }
}
