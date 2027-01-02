//! A real agent works on somebody's computer here, so it may do what the task needs, word for word, and nothing else.

use simpleharness_link::approval::{Approval, Decision, Need, Part};
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::question::{Picked, PlanReply, Who};

use super::task::{CHECKSUM, COUNT, COUNTER, SEARCH, SERVER, SHELF, SHELL, Task};

pub struct Person<'a> {
  pub task: &'a Task,
  pub folder: String,
}

impl Person<'_> {
  pub fn answer(&self, who: &Who, question: &Question) -> Reply {
    match question {
      Question::Approval(approval) => Reply::Decision(match self.objection(who, approval) {
        None => Decision::Allow { offer: None },
        why => Decision::Deny { why },
      }),
      // The agent has to note the word that it asks for, and a helper must not do it.
      Question::Choices(_) if who.helper_of.is_some() => Reply::Dropped,
      Question::Choices(choices) => {
        let words = format!("The new branch is called {}.", self.task.words.branch);
        let picked = Picked {
          labels: Vec::new(),
          words: Some(words),
        };
        Reply::Picked(vec![picked; choices.len()])
      }
      Question::Plan(_) => Reply::Plan(PlanReply::Start { allow_edits: false }),
      Question::InPage(_) => Reply::InPage { done: false },
      Question::ToRun(_) | Question::OfScript(_) | Question::GoesOn(_) | Question::NewChat(_) => Reply::Dropped,
    }
  }

  /// No word of the task may be in it, for whoever reads it could note that.
  fn objection(&self, who: &Who, approval: &Approval) -> Option<String> {
    if who.helper_of.is_some() {
      return Some(
        "You are to read one file of the project and to answer. That asks nobody, and I allow nothing else.".into(),
      );
    }
    if approval.needs.is_empty() {
      return Some("I cannot see what this would do, so I do not allow it.".into());
    }
    approval.needs.iter().find_map(|need| self.objection_to(need))
  }

  fn objection_to(&self, need: &Need) -> Option<String> {
    let Task { words, notice, .. } = self.task;
    let (is_meant, instead) = match need {
      Need::Command {
        command,
        shell,
        folder,
        background,
        ..
      } => (
        [(CHECKSUM, false), (COUNTER, true)].contains(&(command.as_str(), *background))
          && shell == SHELL
          && *folder == self.folder,
        format!(
          "I allow two commands, each exactly as it stands in the task, in {SHELL} and in the folder of the project: \
           `{CHECKSUM}`, and with `run_in_background` `{COUNTER}`"
        ),
      ),
      Need::Input { command, text, .. } => (
        // The counter reads one line, so what is pressed after that does nothing.
        command == COUNTER
          && matches!(text, Part::Whole(text) if text.contains('\n') && text.trim_end_matches(['\r', '\n']) == words.week),
        "I allow only to type the word of the week into the counter. The `text` is that word alone, and Enter comes by \
         itself."
          .into(),
      ),
      Need::Search { query, .. } => (
        query == SEARCH,
        format!("I allow only the search for `{SEARCH}`, exactly so and without `sites`."),
      ),
      Need::Page { url } | Need::Open { url, .. } => (url == notice, format!("I allow only the page `{notice}`.")),
      Need::ServerTool { server, tool, .. } => (
        server == SERVER && [COUNT, SHELF].contains(&tool.as_str()),
        format!("I allow only `{COUNT}` and `{SHELF}` of the server `{SERVER}`."),
      ),
      Need::ServerResource { server, uri } => (
        server == SERVER && uri.as_ref().is_none_or(|uri| *uri == words.document()),
        format!("I allow only the list of documents of the server `{SERVER}`, and the one document in it."),
      ),
      Need::Later { .. } => (false, "I allow nothing that goes on later. Do it all now.".into()),
      Need::Message { .. } => (false, "I allow no message to another chat. This one has all that you need.".into()),
      Need::App { .. } | Need::MouseAndKeyboard { .. } => (false, "I allow no program of mine. Do it without.".into()),
      Need::Terminal { .. } => (false, "I allow nothing to be typed into my terminal. Do it without.".into()),
      Need::DeleteWorktree(_) => (false, "I allow no worktree to be deleted with what is in it.".into()),
      // What the task needs of files is allowed without a question.
      Need::Read { .. } | Need::Change { .. } => (
        false,
        "I allow only the files of the project, and none that could hold keys. All that you need is there.".into(),
      ),
    };
    (!is_meant).then_some(instead)
  }
}
