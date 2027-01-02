use std::sync::{Arc, Weak};
use std::time::Instant;

use serde_json::json;
use simpleharness_link::goal::{By, Check, Checked, Run, Why};
use simpleharness_link::messages::Refusal;
use simpleharness_link::task::Task;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::Room;
use super::refusal::{of_chat, of_settings};
use super::waking::with;
use crate::conversation::{Chat, ChatError, Due, why_of};
use crate::event::Failure;
use crate::tools::written::Written;
use crate::tools::{ToolCall, WhyNot};

mod files;
mod judge;

pub use files::Files;

pub struct AtCheck {
  files: Files,
  written: Arc<Written>,
}

fn work(tasks: &[Task]) -> bool {
  tasks
    .iter()
    .any(|task| task.background && !task.from_terminal && !task.state.is_over())
}

/// Ends with the room, for that has the tasks.
pub(super) async fn hears_of_commands(chat: Weak<Chat>, mut tasks: watch::Receiver<Vec<Task>>) {
  loop {
    let work = work(&tasks.borrow_and_update());
    let Some(chat) = chat.upgrade() else { return };
    chat.others_work(work);
    drop(chat);
    if tasks.changed().await.is_err() {
      return;
    }
  }
}

fn refusal(due: &Due, why: Refusal) -> Why {
  let Refusal { kind, told } = why;
  why_of(&due.by.account, &Failure { kind, told })
}

impl Room {
  /// Only once it was checked: whoever is at the door meanwhile would have to wait for that.
  pub(super) async fn goes_on_for_goal(&self, given_up: &CancellationToken) {
    let Some(due) = self.chat.goal_is_due().filter(|due| due.is_checked) else {
      return;
    };
    let ready = async {
      let ready = self.ready(&with(&due.by), given_up).await?;
      self.has_room_for(&due.by)?;
      self.wants_plan_as_before().await.map_err(of_chat)?;
      Ok(ready)
    };
    let begun = match given_up.run_until_cancelled(ready).await {
      None => return self.chat.hold_back(),
      Some(Ok(by)) => self.chat.goes_on_for_goal(&due, by).await.map_err(of_chat),
      Some(Err(why)) => Err(why),
    };
    if let Err(why) = begun {
      self.chat.goal_stands_still(&due, refusal(&due, why));
    }
  }

  pub async fn checks_goal(&self, given_up: &CancellationToken) {
    let Some(due) = self.chat.goal_is_due().filter(|due| !due.is_checked) else {
      return;
    };
    // What was started a moment ago need not have been heard of yet.
    let works = work(&self.tasks().watch().borrow());
    if works {
      return self.chat.others_work(true);
    }
    match self.chat.still_wants_plan().await {
      Ok(false) => {}
      Ok(true) => return self.chat.goal_stands_still(&due, Why::WantsPlan),
      Err(error) => return self.chat.goal_stands_still(&due, Why::Failed(error.told())),
    }
    self.chat.goal_is_being_checked(&due);
    let checked = tokio::select! {
      biased;
      () = given_up.cancelled() => None,
      () = self.chat.goal_is_no_longer_due(&due) => None,
      checked = self.check(&due) => Some(checked),
    };
    match checked {
      None => self.chat.goal_was_not_checked(),
      Some(Ok((checked, files_changed))) => self.chat.goal_was_checked(&due, checked, files_changed),
      Some(Err(why)) => self.chat.goal_stands_still(&due, why),
    }
  }

  async fn check(&self, due: &Due) -> Result<(Checked, bool), Why> {
    let mut at_check = self.at_check.lock().await;
    let before = at_check.take();
    let now = self.files(before.as_ref().map(|before| &before.files)).await;
    let files_changed = match (&before, &now) {
      (Some(AtCheck { files, written }), Some(now)) => {
        now.changed_since(files).any(|path| !written.is_only_by_others(path))
      }
      _ => true,
    };
    let checked = match &due.check {
      Check::Command(run) => self.runs_check(due, run).await?,
      Check::ByModel => self.asks_judge(due).await?,
    };
    // What was written during the check is no work on the goal. Whoever writes while the files are looked at has to be known too.
    let written = self.kit.desk.watches_what_is_written();
    let files = self.files(now.as_ref()).await;
    *at_check = files.map(|files| AtCheck { files, written });
    Ok((checked, files_changed))
  }

  async fn runs_check(&self, due: &Due, run: &Run) -> Result<Checked, Why> {
    let Run { command, shell, folder } = run;
    let mut arguments = json!({"command": command});
    for (name, word) in [("shell", shell), ("workdir", folder)] {
      if let Some(word) = word {
        arguments[name] = json!(word);
      }
    }
    // The person can have removed what the project was allowed since the last turn.
    let renewed = self.kit.renew_folders().await;
    renewed.map_err(|why| refusal(due, why))?;
    let call = ToolCall {
      id: format!("goal_{}", self.chat.newest()),
      tool: "run_command".into(),
      arguments,
    };
    let begun = Instant::now();
    let (answer, aside) = self.kit.check().call_as(&due.by.agent, call).await;
    let took = begun.elapsed().as_millis() as u64;
    let Some(value) = aside.value else {
      return Err(Why::CannotCheck(match aside.why_not {
        Some(WhyNot::Denied(_)) => told!("goal.command_refused", command),
        _ => told!("goal.command_not_run", command, why = answer.text),
      }));
    };
    let Some(code) = value["code"].as_i64() else {
      return Err(Why::CannotCheck(told!("goal.command_stopped", command)));
    };
    Ok(Checked {
      condition: due.condition.clone(),
      by: By::Command {
        command: command.clone(),
        folder: folder.clone(),
        code: code as i32,
      },
      holds: code == 0,
      said: value["printed"].as_str().unwrap_or_default().into(),
      took,
    })
  }

  async fn asks_judge(&self, due: &Due) -> Result<Checked, Why> {
    let agent = self.kit.agent(&due.by.account).await;
    let agent = agent.map_err(|error| refusal(due, of_settings(error)))?;
    let cover = self.kit.chat_history.cover().await;
    let cover = cover.map_err(|why| Why::CannotCheck(Told::said(why)))?;
    let transcript = self.chat.told_to_a_judge(cover.clone()).await;
    let transcript = transcript.map_err(|error: ChatError| Why::Failed(error.told()))?;
    judge::asks(agent, due, &transcript, &cover, self.kit.folder.as_ref()).await
  }

  async fn files(&self, known: Option<&Files>) -> Option<Files> {
    files::look(self.kit.desk.clone(), known.cloned()).await
  }
}
