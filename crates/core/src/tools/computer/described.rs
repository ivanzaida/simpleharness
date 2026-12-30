use super::Form;

const FOR: &str = prompt!("tools/computer/for");

const SCRIPT: &str = prompt!("tools/computer/script");
const SCRIPT_SEES: &str = prompt!("tools/computer/script-sees");
const SCRIPT_EXAMPLES: &str = prompt!("tools/computer/script-examples");

const LIST: &str = prompt!("tools/computer/list");
const LIST_SEES: &str = prompt!("tools/computer/list-sees");
const LIST_EXAMPLES: &str = prompt!("tools/computer/list-examples");

const NOTHING_ELSE: &str = prompt!("tools/computer/nothing-else");
const ANSWER: &str = prompt!("tools/computer/answer");
const ANSWER_SEES: &str = ", with a picture if something was done";
const RULES: &str = prompt!("tools/computer/rules");
const RULES_SEE: &str = prompt!("tools/computer/rules-see");
const MORE_RULES: &str = prompt!("tools/computer/more-rules");

/// Claude Code cuts it after 4,096 characters.
pub fn description(form: Form, sees: bool) -> String {
  let if_sees = |text: &str| if sees { format!("\n{text}") } else { String::new() };
  let (functions, sees_as_well, examples) = match form {
    Form::Script => (SCRIPT, SCRIPT_SEES, SCRIPT_EXAMPLES),
    Form::List => (LIST, LIST_SEES, LIST_EXAMPLES),
  };
  let nothing_else = match form {
    Form::Script => format!("{NOTHING_ELSE} "),
    Form::List => String::new(),
  };
  format!(
    "{FOR} {functions}{}\n\n{nothing_else}{ANSWER}{}.\n{RULES}{}\n{MORE_RULES}\n\n{examples}",
    if_sees(sees_as_well),
    if sees { ANSWER_SEES } else { "" },
    if_sees(RULES_SEE),
  )
}
