use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::door::Asks;
use super::path::shortened;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Shelf, Tool, Work};
use crate::prompts;

const ADD: &str = "worktree_add";
const DELETE: &str = "worktree_delete";

pub trait OwnWorktrees: Send + Sync + 'static {
  fn add(&self, branch: String) -> Work;
  fn delete(&self, branch: String, asks: Asks) -> Work;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
  branch_name: String,
}

fn definition(name: &str, text: &str) -> ToolDefinition {
  prompts::told(
    name,
    text,
    json!({
      "type": "object",
      "properties": {
        "branch_name": {"type": "string"},
      },
      "required": ["branch_name"],
      "additionalProperties": false,
    }),
  )
}

fn named(call: &Call) -> Result<String, String> {
  let Named { branch_name } = arguments(call.arguments)?;
  match branch_name.trim() {
    "" => Err("`branch_name` is empty. Give the name of the branch.".into()),
    name => Ok(name.to_owned()),
  }
}

pub struct AddWorktree(pub Arc<dyn OwnWorktrees>);

impl Tool for AddWorktree {
  fn definition(&self) -> ToolDefinition {
    definition(ADD, prompt!("tools/worktree_add"))
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    Ok(Plan {
      needs: Vec::new(),
      act: Act::Run(self.0.add(named(call)?)),
    })
  }
}

pub struct DeleteWorktree(pub Arc<dyn OwnWorktrees>);

impl Tool for DeleteWorktree {
  fn definition(&self) -> ToolDefinition {
    definition(DELETE, prompt!("tools/worktree_delete"))
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let (branch, own) = (named(call)?, self.0.clone());
    Ok(Plan {
      needs: Vec::new(),
      act: Act::asking(move |asks| own.delete(branch, asks)),
    })
  }
}

pub struct NoneForHelpers;

impl Shelf for NoneForHelpers {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    Vec::new()
  }

  fn why_not(&self, name: &str) -> Option<String> {
    [ADD, DELETE].contains(&name).then(|| {
      format!(
        "`{}` is not for helpers: only the agent that has given you the task makes and deletes worktrees. Nothing was done. Say in \
         your answer that you need it.",
        shortened(name)
      )
    })
  }
}
