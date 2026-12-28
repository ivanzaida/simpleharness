use simpleharness_link::goal::{By, Checked};
use simpleharness_link::turn::ToolAnswer;
use simpleharness_ui::step::State;

use crate::story::steps::FORGOTTEN;
use crate::story::steps::tested::tested;
use crate::story::steps::words::one_line;
use crate::story::{Did, Opens, Outcome, Step, Word};

const BY_MODEL: &str = "transcript.checked_goal";
const BY_COMMAND: &str = "transcript.checked_goal_with";
const BY_COMMAND_IN: &str = "transcript.checked_goal_with_in";

pub fn checked(checked: &Checked) -> Step {
  let after = Some(checked.took);
  let state = match checked.holds {
    true => State::Done { after },
    false => State::Failed { after },
  };
  let says = checked.said.as_str();
  let (key, places, result, opens) = match &checked.by {
    By::Command { command, folder, code } => {
      let answer = match checked.holds {
        true => ToolAnswer::ok(says),
        false => ToolAnswer::failed(says),
      };
      let opens = Opens::Output {
        task: FORGOTTEN,
        answer: Some(answer.into()),
      };
      let command = ("command", Word::Code(one_line(command)));
      let (key, places) = match folder {
        Some(folder) => (BY_COMMAND_IN, vec![command, ("folder", Word::Code(one_line(folder)))]),
        None => (BY_COMMAND, vec![command]),
      };
      (key, places, of_command(says, *code), opens)
    }
    By::Model { name, tokens } => {
      let holds = match checked.holds {
        true => Outcome::GoalHolds,
        false => Outcome::GoalHoldsNotYet,
      };
      let judged = Outcome::JudgedBy {
        model: name.clone(),
        tokens: *tokens,
      };
      (BY_MODEL, Vec::new(), vec![holds, judged], Opens::Reason(says.into()))
    }
  };
  Step {
    state,
    did: Did {
      key,
      key_of_helper: key,
      places,
      has_chat: false,
    },
    lines: None,
    result,
    opens,
  }
}

pub fn of_command(printed: &str, code: i32) -> Vec<Outcome> {
  let tested = tested(printed);
  let tests_failed = tested.is_some_and(|tested| tested.failed > 0);
  let exit = (code != 0 && !tests_failed).then_some(Outcome::Exit { code });
  tested.map(|tested| tested.outcome()).into_iter().chain(exit).collect()
}

impl Step {
  pub fn is_check(&self) -> bool {
    [BY_MODEL, BY_COMMAND, BY_COMMAND_IN].contains(&self.did.key)
  }
}
