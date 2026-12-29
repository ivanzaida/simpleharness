use std::path::PathBuf;
use std::sync::Weak;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::path::plain;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::helpers::{GivenBy, Helpers, Order};

pub(crate) const NAME: &str = "delegate";
/// All roles together: more would cost each request more than it is worth.
const MOST_OF_ROLES: usize = 3000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  agent: String,
  account: Option<String>,
  model: Option<String>,
  effort: Option<String>,
  name: Option<String>,
  task: String,
  helper: Option<u32>,
  background: Option<bool>,
  worktree: Option<bool>,
  read_only: Option<bool>,
  role: Option<String>,
}

/// Weak, for each helper has a door with the chat's tools on it, and would keep itself and the desk for ever.
pub struct Delegate(pub Weak<Helpers>, pub Option<super::computer::Access>);

/// Claude Code 2.1.358 and Codex 0.180.0 run calls of one step at the same time only if the server says that their tool just reads. Else
/// a second helper would wait for the first.
pub(crate) fn runs_beside_others(tool: &str) -> bool {
  [NAME, super::send_message::NAME].contains(&tool)
}

fn of_roles(roles: &[(String, String)]) -> String {
  let mut said = "Who it is: instructions and limits that the user keeps for this. ".to_owned();
  let room = MOST_OF_ROLES / roles.len().max(1);
  for (name, description) in roles {
    let mut line = format!("`{name}`: {description} ");
    if line.len() > room {
      line.truncate(line.floor_char_boundary(room));
      line.push_str("... ");
    }
    said += &line;
  }
  said.trim_end().to_owned()
}

impl Tool for Delegate {
  fn definition(&self) -> ToolDefinition {
    let helpers = self.0.upgrade();
    let (agents, models) = helpers
      .as_ref()
      .map(|helpers| helpers.description())
      .unwrap_or_default();
    let roles = helpers.map(|helpers| helpers.roles()).unwrap_or_default();
    let mut agent = json!({"type": "string", "description": "Who gets the task. Use the listed name or alias."});
    // Some APIs refuse the whole request over an empty list.
    if !agents.is_empty() {
      agent["enum"] = json!(agents);
    }
    let mut parameters = json!({
      "type": "object",
      "properties": {
        "agent": agent,
        "account": {"type": "string", "description": "Use the name listed in this chat. Omit for the first on a new task or keep the previous one."},
        "model": {"type": "string", "description": models},
        "effort": {"type": "string", "description": "An effort id for this model. Omit both to keep the previous choice or the account defaults."},
        "name": {
          "type": "string",
          "description": "What the user sees the helper as: one to three words for its task, such as `tests` or `review \
                          of the parser`. One that goes on keeps its name.",
        },
        "task": {"type": "string", "description": "All that the helper has to know, and what it should do and answer."},
        "helper": {
          "type": "integer",
          "minimum": 1,
          "description": "The number of an earlier helper of this agent, to go on with it. Leave it out for a new one.",
        },
        "background": {
          "type": "boolean",
          "description": "Do not wait for it. You are told when it is done, also after the end of your turn.",
        },
        "worktree": {
          "type": "boolean",
          "description": "It works in a copy of its own, on a new branch from your last commit, which the answer names and you \
                          merge. What you have not committed is not in it.",
        },
        "read_only": {"type": "boolean", "description": "It can change nothing and run nothing, as for a review."},
      },
      "required": ["agent", "task"],
      "additionalProperties": false,
    });
    if !roles.is_empty() {
      let names: Vec<_> = roles.iter().map(|(name, _)| name).collect();
      parameters["properties"]["role"] = json!({"type": "string", "enum": names, "description": of_roles(&roles)});
    }
    ToolDefinition {
      name: NAME.into(),
      description: "Give a helper a task. Never start another agent as a command when delegate can do it. Returns its answer and \
                    its number.\n\n\
                    It works in your folder, with your tools except this one, and asks the user where you would have to. It \
                    knows nothing of this conversation. So `task` has to hold everything: the goal, the files and what you \
                    know about them, what to leave alone, whether to change files or only to look, and what to answer.\n\n\
                    Several calls at once work side by side, six at most. Those that change files at the same time need a \
                    `worktree` each. With the number of an earlier helper as `helper` that one goes on: it remembers its own \
                    work, but still nothing of yours. What a helper has changed you have to read again before you edit it."
        .into(),
      parameters,
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments {
      agent,
      account,
      model,
      effort,
      name,
      task,
      helper,
      background,
      worktree,
      read_only,
      role,
    } = arguments(call.arguments)?;
    let helpers = self.0.upgrade().ok_or("This conversation is closed.")?;
    let role = role.map(|role| role.trim().to_owned()).filter(|role| !role.is_empty());
    let role_file = match (&role, helper) {
      (Some(role), None) => Some(helpers.role(role)?),
      _ => None,
    };
    let wants_worktree = worktree.unwrap_or_else(|| role_file.as_ref().is_some_and(|role| role.wants_worktree));
    let mut order = Order {
      programs: self.1.clone(),
      agent,
      agent_alias: None,
      account,
      model,
      effort,
      name,
      task,
      helper,
      call: call.id.into(),
      workspace: PathBuf::from(plain(&call.workspace.find(".")?.full)),
      helper_of: call.who.agent.clone(),
      from_account: call.account.map(ToOwned::to_owned),
      in_background: background.unwrap_or(false),
      wants_worktree,
      read_only,
      role,
      role_file,
      from: GivenBy::Agent,
      begins_by_itself: false,
      steered: call.steered.clone(),
    };
    helpers.check(&mut order)?;
    for (name, value) in [
      ("account", &order.account),
      ("model", &order.model),
      ("effort", &order.effort),
    ] {
      if value.as_ref().is_some_and(|value| value.trim().is_empty()) {
        return Err(format!("`{name}` is empty. Give an exact id or omit it."));
      }
    }
    if order.task.trim().is_empty() {
      return Err("`task` is empty. Say what the helper should do, with all that it has to know.".into());
    }
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(helpers.give(order)),
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// As long as it was when an agent could have only one helper at a time, for each request to a model carries it.
  const LONGEST: usize = 755;

  #[test]
  fn delegate_is_described_in_no_more_words_than_with_one_helper() {
    let ToolDefinition {
      description,
      parameters,
      ..
    } = Delegate(Weak::new(), None).definition();
    assert!(description.len() <= LONGEST, "{}", description.len());
    assert_eq!(parameters["properties"].get("role"), None);
    assert_eq!(parameters["required"], json!(["agent", "task"]));
  }

  #[test]
  fn delegate_describes_many_roles_in_a_few_words() {
    let role = |number: usize| (format!("role-{number}"), "Does it. ".repeat(20));
    let few: Vec<_> = (0..3).map(role).collect();
    let said = of_roles(&few);
    assert!(said.contains("`role-2`: Does it. ") && !said.contains("..."), "{said}");
    let many: Vec<_> = (0..100).map(role).collect();
    let said = of_roles(&many);
    assert!(said.len() < MOST_OF_ROLES + 100 * 5 + 100, "{}", said.len());
    assert!(said.contains("`role-99`: Does it."), "{said}");
  }
}
