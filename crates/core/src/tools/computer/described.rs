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

const MENUS_OF_A_MAC: &str = prompt!("tools/computer/menus-mac");
const SCRIPT_ONLY_ON_WINDOWS: &str = prompt!("tools/computer/script-examples-windows");
const LIST_ONLY_ON_WINDOWS: &str = prompt!("tools/computer/list-examples-windows");

/// Claude Code cuts it after 4,096 characters.
pub fn description(form: Form, sees: bool) -> String {
  let all = as_on_windows(form, sees);
  match cfg!(windows) {
    true => all,
    false => all
      .replace("Windows PC", "Mac")
      .replace("Notepad", "TextEdit")
      .replace("ctrl", "cmd"),
  }
}

fn as_on_windows(form: Form, sees: bool) -> String {
  let if_sees = |text: &str| if sees { format!("\n{text}") } else { String::new() };
  let (functions, sees_as_well, examples) = match form {
    Form::Script => (SCRIPT, SCRIPT_SEES, SCRIPT_EXAMPLES),
    Form::List => (LIST, LIST_SEES, LIST_EXAMPLES),
  };
  let nothing_else = match form {
    Form::Script => format!("{NOTHING_ELSE} "),
    Form::List => String::new(),
  };
  let (of_menus, one_more) = match (cfg!(windows), form) {
    (true, Form::Script) => (String::new(), format!("\n{SCRIPT_ONLY_ON_WINDOWS}")),
    (true, Form::List) => (String::new(), format!("\n{LIST_ONLY_ON_WINDOWS}")),
    (false, _) => (format!("\n{MENUS_OF_A_MAC}"), String::new()),
  };
  format!(
    "{FOR} {functions}{}\n\n{nothing_else}{ANSWER}{}.\n{RULES}{}{of_menus}\n{MORE_RULES}\n\n{examples}{one_more}",
    if_sees(sees_as_well),
    if sees { ANSWER_SEES } else { "" },
    if_sees(RULES_SEE),
  )
}
