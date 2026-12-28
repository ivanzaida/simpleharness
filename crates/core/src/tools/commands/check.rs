use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use super::shell::{LONGEST_COMMAND, MISSING, SYSTEM, Shell, Shells};
use super::{came_back, is_folder, with_output};
use crate::tasks::{Order, TaskState, Tasks};
use crate::tools::ToolDefinition;
use crate::tools::approval::Need;
use crate::tools::path::plain;
use crate::tools::text::arguments;
use crate::tools::tool::{Act, Answer, Call, Plan, Tool};

/// For the app itself, to check a goal. It has the name of the tool of the agents: what the person has allowed of that holds here
/// as well.
pub struct RunCheck {
  tasks: Tasks,
  shells: Shells,
}

impl RunCheck {
  pub fn new(tasks: Tasks, shells: Shells) -> Self {
    Self { tasks, shells }
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
  command: String,
  shell: Option<Shell>,
  workdir: Option<String>,
}

impl Tool for RunCheck {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "run_command".into(),
      description: "Runs the command that checks a goal.".into(),
      parameters: json!({"type": "object"}),
    }
  }

  fn changes_files(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Check {
      command,
      shell,
      workdir,
    } = arguments(call.arguments)?;
    let shell = shell.unwrap_or_default();
    if shell.length_of(&command) > LONGEST_COMMAND {
      return Err(format!("{SYSTEM} takes no more than {LONGEST_COMMAND} characters."));
    }
    let place = call.workspace.find(workdir.as_deref().unwrap_or("."))?;
    let folder = plain(&place.full);
    let launch = self
      .shells
      .launch(shell, &command, Path::new(&folder), false)
      .ok_or(MISSING)?;
    let order = Order {
      who: call.who.clone(),
      call: call.id.into(),
      command: command.clone(),
      shell: shell.name().into(),
      folder,
      description: None,
      background: false,
    };
    let need = Need::Command {
      command,
      shell: shell.name().into(),
      folder: place.full.clone(),
      background: false,
    };
    let tasks = self.tasks.clone();
    Ok(Plan {
      needs: vec![need],
      act: Act::run(async move {
        is_folder(&place)?;
        let front = tasks.start(launch, order).map_err(|error| format!("{error}."))?;
        let task = front.wait(Duration::MAX).await;
        let code = match task.state {
          TaskState::LeftRunning { code, .. } => {
            // It would count as a command in the background, and the goal would wait for that.
            let _ = tasks.stop(task.id).await;
            Some(code)
          }
          TaskState::Ended { code, .. } => Some(code),
          TaskState::Running | TaskState::Stopped { .. } => None,
        };
        let printed = tasks.read(&task, &task.who, true).await;
        let printed = printed.map_err(|error| format!("What it printed cannot be read: {error}."))?;
        Ok(Answer {
          failed: code != Some(0),
          value: Some(json!({"code": code, "printed": printed})),
          text: with_output(came_back(&task), Ok(printed), "It printed nothing."),
          ..Answer::default()
        })
      }),
    })
  }
}
