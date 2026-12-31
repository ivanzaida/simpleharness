use std::sync::Arc;

use simpleharness_link::helper::Terms;

use crate::scripts::uses::fits;
use crate::tools::plan_first::READING;
use crate::tools::tool::{Shelf, Tool};

/// They only take away from what the one that gave the task has, also what it gets later, as from a server that is still connecting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rights {
  pub read_only: bool,
  only: Option<Vec<String>>,
  without: Vec<String>,
}

impl Rights {
  pub fn of(terms: &Terms) -> Self {
    let role = terms.role.as_ref();
    Self {
      read_only: terms.read_only,
      only: role.and_then(|role| role.only.clone()),
      without: role.map(|role| role.without.clone()).unwrap_or_default(),
    }
  }

  pub fn only_without(&self) -> Self {
    Self {
      without: self.without.clone(),
      ..Self::default()
    }
  }

  pub fn allow(&self, names_in_roles: &[String]) -> bool {
    let named_in = |patterns: &[String]| patterns.iter().any(|pattern| is_meant(pattern, names_in_roles));
    let is_in_reach = !self.read_only || names_in_roles.iter().any(|name| READING.contains(&&**name));
    is_in_reach && self.only.as_ref().is_none_or(|only| named_in(only)) && !named_in(&self.without)
  }
}

/// Whoever has written a role need not have called the server as it is called here, `GitHub`. A limit counts all the same.
pub fn is_meant(pattern: &str, names_in_roles: &[String]) -> bool {
  names_in_roles.iter().any(|name| fits(pattern, name))
}

pub struct Allowed {
  pub shelf: Arc<dyn Shelf>,
  pub rights: Rights,
}

impl Shelf for Allowed {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    let mut tools = self.shelf.tools();
    if self.rights != Rights::default() {
      tools.retain(|tool| self.rights.allow(&tool.names_in_roles()));
    }
    tools
  }

  fn why_not(&self, name: &str) -> Option<String> {
    self.shelf.why_not(name)
  }
}

#[cfg(test)]
mod tests {
  use simpleharness_link::helper::Role;

  use super::*;

  fn rights(read_only: bool, only: Option<&[&str]>, without: &[&str]) -> Rights {
    let names = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
    Rights::of(&Terms {
      read_only,
      role: Some(Role {
        name: "reviewer".into(),
        file: String::new(),
        text: String::new(),
        only: only.map(names),
        without: names(without),
        not_followed: Vec::new(),
        not_here: Vec::new(),
      }),
      ..Terms::default()
    })
  }

  #[test]
  fn delegate_takes_away_what_a_role_does_not_have() {
    let tools = [
      "read_file",
      "edit_file",
      "run_command",
      "github__issues",
      "github__close",
      "notes__add",
    ];
    let names = |tool: &str| match tool.contains("__") {
      true => vec![tool.to_owned(), format!("mcp__{tool}")],
      false => vec![tool.to_owned()],
    };
    let left = |rights: Rights| {
      let left = tools.into_iter().filter(|tool| rights.allow(&names(tool)));
      left.collect::<Vec<_>>()
    };
    assert_eq!(left(Rights::default()), tools);
    assert_eq!(
      left(rights(false, None, &["edit_file", "mcp__github__*"])),
      ["read_file", "run_command", "notes__add"]
    );
    assert_eq!(
      left(rights(false, None, &["mcp__GitHub__Close", "mcp__Notes__*"])),
      ["read_file", "edit_file", "run_command", "github__issues"]
    );
    assert_eq!(
      left(rights(
        false,
        Some(&["read_file", "mcp__github__*"]),
        &["mcp__*__close"]
      )),
      ["read_file", "github__issues"]
    );
    assert_eq!(
      left(rights(false, None, &["mcp__*"])),
      ["read_file", "edit_file", "run_command"]
    );
    assert_eq!(left(rights(false, None, &["*"])), [""; 0]);
    assert_eq!(
      left(rights(false, None, &["mcp__read*", "*d*"])),
      ["github__issues", "github__close"]
    );
    assert_eq!(left(rights(true, None, &[])), ["read_file"]);
    assert_eq!(left(rights(true, Some(&["edit_file", "run_command"]), &[])), [""; 0]);
    assert_eq!(left(rights(false, Some(&[]), &[])), [""; 0]);
  }
}
