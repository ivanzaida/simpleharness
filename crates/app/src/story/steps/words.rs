use serde_json::Value;
use simpleharness_link::changes::How;
use simpleharness_link::visible::{name_read_back, written_out};
use simpleharness_ui::explained::Explained;
use simpleharness_ui::words::{in_lines, short_path, split_path};

use crate::place::Pane;
use crate::story::steps::Call;
use crate::story::{Did, Word};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
  Wants,
  Does,
  Did,
}

#[derive(Clone, Copy)]
struct Texts {
  wants: &'static str,
  does: &'static str,
  did: &'static str,
  helper: &'static str,
}

macro_rules! texts {
  ($($name:ident: $wants:literal, $does:literal, $did:literal, $helper:literal;)+) => {
    $(const $name: Texts = Texts { wants: $wants, does: $does, did: $did, helper: $helper };)+
  };
}

texts! {
  HOLD: "steps.hold.wants", "steps.hold.does", "steps.hold.did", "steps.hold.helper";
  LIST_CHATS: "steps.list_chats.wants", "steps.list_chats.does", "steps.list_chats.did", "steps.list_chats.helper";
  LOOK_AT_PICTURE_OF_CHAT:
    "steps.look_at_picture_of_chat.wants", "steps.look_at_picture_of_chat.does",
    "steps.look_at_picture_of_chat.did", "steps.look_at_picture_of_chat.helper";
  READ_MESSAGE_OF_CHAT:
    "steps.read_message_of_chat.wants", "steps.read_message_of_chat.does",
    "steps.read_message_of_chat.did", "steps.read_message_of_chat.helper";
  READ_MESSAGES_OF_CHAT:
    "steps.read_messages_of_chat.wants", "steps.read_messages_of_chat.does",
    "steps.read_messages_of_chat.did", "steps.read_messages_of_chat.helper";
  READ_ON_IN_CHAT:
    "steps.read_on_in_chat.wants", "steps.read_on_in_chat.does",
    "steps.read_on_in_chat.did", "steps.read_on_in_chat.helper";
  SEARCH_CHAT:
    "steps.search_chat.wants", "steps.search_chat.does",
    "steps.search_chat.did", "steps.search_chat.helper";
  RELEASE: "steps.release.wants", "steps.release.does", "steps.release.did", "steps.release.helper";
  START_CHAT: "steps.start_chat.wants", "steps.start_chat.does", "steps.start_chat.did", "steps.start_chat.helper";
  SUGGEST_CHAT:
    "steps.suggest_chat.wants", "steps.suggest_chat.does", "steps.suggest_chat.did", "steps.suggest_chat.helper";
  WAIT: "steps.wait.wants", "steps.wait.does", "steps.wait.did", "steps.wait.helper";
  WRITE_MESSAGE:
    "steps.write_message.wants", "steps.write_message.does", "steps.write_message.did", "steps.write_message.helper";
  ASK: "steps.ask.wants", "steps.ask.does", "steps.ask.did", "steps.ask.helper";
  ASK_SEVERAL: "steps.ask_several.wants", "steps.ask_several.does", "steps.ask_several.did", "steps.ask_several.helper";
  CLOSE_INPUT: "steps.close_input.wants", "steps.close_input.does", "steps.close_input.did", "steps.close_input.helper";
  DELEGATE: "steps.delegate.wants", "steps.delegate.does", "steps.delegate.did", "steps.delegate.helper";
  DELETE_FILE: "steps.delete_file.wants", "steps.delete_file.does", "steps.delete_file.did", "steps.delete_file.helper";
  DELETE_WORKTREE:
    "steps.delete_worktree.wants", "steps.delete_worktree.does",
    "steps.delete_worktree.did", "steps.delete_worktree.helper";
  DELETE_FILES:
    "steps.delete_files.wants", "steps.delete_files.does", "steps.delete_files.did", "steps.delete_files.helper";
  EDIT_FILE: "steps.edit_file.wants", "steps.edit_file.does", "steps.edit_file.did", "steps.edit_file.helper";
  EDIT_FILES: "steps.edit_files.wants", "steps.edit_files.does", "steps.edit_files.did", "steps.edit_files.helper";
  LIST_FILES: "steps.list_files.wants", "steps.list_files.does", "steps.list_files.did", "steps.list_files.helper";
  LIST_FOLDER: "steps.list_folder.wants", "steps.list_folder.does", "steps.list_folder.did", "steps.list_folder.helper";
  LIST_MATCHES:
    "steps.list_matches.wants", "steps.list_matches.does", "steps.list_matches.did", "steps.list_matches.helper";
  LIST_MATCHES_IN:
    "steps.list_matches_in.wants", "steps.list_matches_in.does",
    "steps.list_matches_in.did", "steps.list_matches_in.helper";
  LIST_PLANNED:
    "steps.list_planned.wants", "steps.list_planned.does", "steps.list_planned.did", "steps.list_planned.helper";
  LIST_RESOURCES:
    "steps.list_resources.wants", "steps.list_resources.does",
    "steps.list_resources.did", "steps.list_resources.helper";
  LIST_TASKS: "steps.list_tasks.wants", "steps.list_tasks.does", "steps.list_tasks.did", "steps.list_tasks.helper";
  MAKE_WORKTREE:
    "steps.make_worktree.wants", "steps.make_worktree.does",
    "steps.make_worktree.did", "steps.make_worktree.helper";
  PLAN_MESSAGE:
    "steps.plan_message.wants", "steps.plan_message.does", "steps.plan_message.did", "steps.plan_message.helper";
  PLAN_MESSAGE_FOR:
    "steps.plan_message.wants", "steps.plan_message.does", "steps.plan_message.did_for", "steps.plan_message.helper";
  PRESENT_PLAN:
    "steps.present_plan.wants", "steps.present_plan.does", "steps.present_plan.did", "steps.present_plan.helper";
  READ_FILE: "steps.read_file.wants", "steps.read_file.does", "steps.read_file.did", "steps.read_file.helper";
  READ_OUTPUT: "steps.read_output.wants", "steps.read_output.does", "steps.read_output.did", "steps.read_output.helper";
  READ_PAGE: "steps.read_page.wants", "steps.read_page.does", "steps.read_page.did", "steps.read_page.helper";
  READ_RESOURCE:
    "steps.read_resource.wants", "steps.read_resource.does", "steps.read_resource.did", "steps.read_resource.helper";
  READ_RESOURCE_FROM:
    "steps.read_resource_from.wants", "steps.read_resource_from.does",
    "steps.read_resource_from.did", "steps.read_resource_from.helper";
  READ_SKILL: "steps.read_skill.wants", "steps.read_skill.does", "steps.read_skill.did", "steps.read_skill.helper";
  RUN: "steps.run.wants", "steps.run.does", "steps.run.did", "steps.run.helper";
  RUN_WITH: "steps.run_with.wants", "steps.run_with.does", "steps.run_with.did", "steps.run_with.helper";
  SAID: "steps.said.wants", "steps.said.does", "steps.said.did", "steps.said.helper";
  SAID_WITH: "steps.said_with.wants", "steps.said_with.does", "steps.said_with.did", "steps.said_with.helper";
  SEARCH: "steps.search.wants", "steps.search.does", "steps.search.did", "steps.search.helper";
  SEARCH_IN: "steps.search_in.wants", "steps.search_in.does", "steps.search_in.did", "steps.search_in.helper";
  SEARCH_TOOLS:
    "steps.search_tools.wants", "steps.search_tools.does", "steps.search_tools.did", "steps.search_tools.helper";
  SEARCH_WEB: "steps.search_web.wants", "steps.search_web.does", "steps.search_web.did", "steps.search_web.helper";
  SEARCH_WEB_WITH:
    "steps.search_web.wants", "steps.search_web.does", "steps.search_web.did_with", "steps.search_web.helper";
  SEND: "steps.send.wants", "steps.send.does", "steps.send.did", "steps.send.helper";
  SEND_ENTER: "steps.send_enter.wants", "steps.send_enter.does", "steps.send_enter.did", "steps.send_enter.helper";
  START_HELPER:
    "steps.start_helper.wants", "steps.start_helper.does", "steps.start_helper.did", "steps.start_helper.helper";
  START: "steps.start.wants", "steps.start.does", "steps.start.did", "steps.start.helper";
  START_WITH: "steps.start_with.wants", "steps.start_with.does", "steps.start_with.did", "steps.start_with.helper";
  STOP: "steps.stop.wants", "steps.stop.does", "steps.stop.did", "steps.stop.helper";
  TAKE_PLANNED_OUT:
    "steps.take_planned_out.wants", "steps.take_planned_out.does",
    "steps.take_planned_out.did", "steps.take_planned_out.helper";
  WAIT_FOR_PAGE:
    "steps.wait_for_page.wants", "steps.wait_for_page.does", "steps.wait_for_page.did", "steps.wait_for_page.helper";
  WAIT_IN_BROWSER:
    "steps.wait_in_browser.wants", "steps.wait_in_browser.does",
    "steps.wait_in_browser.did", "steps.wait_in_browser.helper";
  PRESS_IN_TERMINAL:
    "steps.press_in_terminal.wants", "steps.press_in_terminal.does",
    "steps.press_in_terminal.did", "steps.press_in_terminal.helper";
  READ_TERMINAL:
    "steps.read_terminal.wants", "steps.read_terminal.does", "steps.read_terminal.did", "steps.read_terminal.helper";
  TYPE_IN_TERMINAL:
    "steps.type_in_terminal.wants", "steps.type_in_terminal.does",
    "steps.type_in_terminal.did", "steps.type_in_terminal.helper";
  TYPE_IN_TERMINAL_WITH:
    "steps.type_in_terminal_with.wants", "steps.type_in_terminal_with.does",
    "steps.type_in_terminal_with.did", "steps.type_in_terminal_with.helper";
  UPDATE_PLAN: "steps.update_plan.wants", "steps.update_plan.does", "steps.update_plan.did", "steps.update_plan.helper";
  USE: "steps.use.wants", "steps.use.does", "steps.use.did", "steps.use.helper";
  WRITE_FILE: "steps.write_file.wants", "steps.write_file.does", "steps.write_file.did", "steps.write_file.helper";
}

struct Says {
  texts: Texts,
  places: Vec<(&'static str, Word)>,
}

impl Texts {
  fn with<const PLACES: usize>(self, places: [(&'static str, Word); PLACES]) -> Says {
    Says {
      texts: self,
      places: places.into(),
    }
  }
}

impl Says {
  fn in_form(self, form: Form) -> Did {
    let Self { texts, places } = self;
    Did {
      key: match form {
        Form::Wants => texts.wants,
        Form::Does => texts.does,
        Form::Did => texts.did,
      },
      key_of_helper: texts.helper,
      places,
      has_chat: false,
    }
  }
}

impl Did {
  pub(super) fn used(call: &Call) -> Self {
    used(call).in_form(Form::Did)
  }

  pub(super) fn said(said: Explained) -> Self {
    SAID.with([("words", Word::Said(said))]).in_form(Form::Did)
  }

  pub(super) fn waits_for(who: Word) -> Self {
    WAIT.with([("who", who)]).in_form(Form::Does)
  }

  pub fn waits_for_page() -> Self {
    let page = Word::Text {
      key: "steps.what.the_page",
    };
    WAIT_FOR_PAGE.with([("page", page)]).in_form(Form::Does)
  }

  pub fn asked(questions: usize) -> Self {
    several_questions(questions).in_form(Form::Did)
  }

  pub fn planned(title: &str) -> Self {
    Self {
      key: "transcript.planned",
      // A helper shows no plan.
      key_of_helper: "transcript.planned",
      places: vec![("title", Word::Plain(one_line(title)))],
      has_chat: false,
    }
  }
}

pub fn text<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
  let text = arguments.get(name)?.as_str()?;
  (!text.trim().is_empty()).then_some(text)
}

pub fn one_line(text: &str) -> String {
  let lines = text.split(['\n', '\r', '\t']).map(|line| line.trim_matches(' '));
  let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
  written_out(&lines.join(" ")).into_owned()
}

fn code(text: &str) -> Word {
  Word::Code(one_line(text))
}

fn code_or(given: Option<&str>, key: &'static str) -> Word {
  given.map_or(Word::Text { key }, code)
}

fn code_or_nothing(given: Option<&str>) -> Word {
  given.map_or_else(|| Word::Plain(String::new()), code)
}

fn name(path: &str) -> String {
  one_line(split_path(path).0)
}

pub(super) fn programs(names: &[String], form: Form) -> Did {
  let tool = match names.is_empty() {
    true => Word::Text {
      key: "approvals.mouse_and_keyboard",
    },
    false => one_word(&names.join(", ")),
  };
  USE.with([("tool", tool)]).in_form(form)
}

pub fn did(call: &Call, form: Form, is_done: bool) -> Did {
  says(call, is_done).in_form(form)
}

/// Files are links only once they can be looked at.
fn says(call: &Call, is_done: bool) -> Says {
  let given = |name: &str| text(&call.arguments, name);
  match &*call.tool {
    "read_file" => READ_FILE.with([("file", file(given("path"), is_done))]),
    "list_files" => match (given("pattern").map(code), folder(call)) {
      (Some(pattern), Some(folder)) => LIST_MATCHES_IN.with([("pattern", pattern), ("folder", folder)]),
      (Some(pattern), None) => LIST_MATCHES.with([("pattern", pattern)]),
      (None, Some(folder)) => LIST_FOLDER.with([("folder", folder)]),
      (None, None) => LIST_FILES.with([]),
    },
    "search" => {
      let pattern = ("pattern", code_or(given("pattern"), "steps.what.pattern"));
      match folder(call) {
        Some(folder) => SEARCH_IN.with([pattern, ("folder", folder)]),
        None => SEARCH.with([pattern]),
      }
    }
    "write_file" => WRITE_FILE.with([("file", changed(call).unwrap_or_else(|| file(given("path"), false)))]),
    "edit_file" | "apply_patch" => edited(call),
    "run_command" | "computer" if let Some(said) = said(call) => {
      let words = ("words", Word::Said(said));
      match secrets(call) {
        Some(secrets) => SAID_WITH.with([words, ("secrets", secrets)]),
        None => SAID.with([words]),
      }
    }
    "run_command" => {
      let (texts, with_secrets) = match call.starts() {
        true => (START, START_WITH),
        false => (RUN, RUN_WITH),
      };
      match secrets(call) {
        Some(secrets) => with_secrets.with([("command", command(call)), ("secrets", secrets)]),
        None => texts.with([("command", command(call))]),
      }
    }
    "task_output" => READ_OUTPUT.with([("task", task(call))]),
    "list_tasks" => LIST_TASKS.with([]),
    "stop_task" => STOP.with([("task", task(call))]),
    "send_to_task" => match given("text") {
      Some(text) => SEND.with([("text", Word::Code(in_lines(text))), ("task", task(call))]),
      None if call.arguments.get("close_input") == Some(&Value::Bool(true)) => CLOSE_INPUT.with([("task", task(call))]),
      None => SEND_ENTER.with([("task", task(call))]),
    },
    "terminal_output" => READ_TERMINAL.with([]),
    "send_to_terminal" => types_in_terminal(call, given("text")),
    "ask_user" => {
      let given = call.arguments.get("questions").and_then(Value::as_array);
      let many = call.asking.as_ref().map(|asking| asking.many());
      let many = many.or(given.map(Vec::len)).filter(|many| *many > 0);
      many.map_or_else(|| ASK.with([]), several_questions)
    }
    "present_plan" => PRESENT_PLAN.with([]),
    "update_plan" => UPDATE_PLAN.with([]),
    "use_command" => USE.with([(
      "tool",
      code(&format!(
        "/{}",
        given("name").unwrap_or_default().trim_start_matches('/')
      )),
    )]),
    "skill" => READ_SKILL.with([("skill", code_or_nothing(given("skill")))]),
    "delegate" => handed(call),
    "send_message" => WRITE_MESSAGE.with([]),
    "list_chats" => LIST_CHATS.with([]),
    "start_chat" => match call.started() {
      Some(chat) => START_CHAT.with([("chat", chat)]),
      None => SUGGEST_CHAT.with([(
        "chat",
        given("name").map_or(Word::Text { key: "steps.what.chat" }, one_word),
      )]),
    },
    "hold_file" => holds(call),
    "chat_history" => looks_back(call),
    "find_tools" => SEARCH_TOOLS.with([("query", code_or_nothing(given("query")))]),
    "web_search" => {
      let query = ("query", code_or_nothing(given("query")));
      match call.answered_by().filter(|_| is_done) {
        Some(who) => SEARCH_WEB_WITH.with([query, ("who", one_word(who))]),
        None => SEARCH_WEB.with([query]),
      }
    }
    "web_fetch" => READ_PAGE.with([("page", code_or(given("url"), "steps.what.page"))]),
    "browser" if call.asks_in_page().is_some() => WAIT_IN_BROWSER.with([(
      "where",
      Word::Text {
        key: "steps.what.for_you_in_browser",
      },
    )]),
    "browser" => USE.with([(
      "tool",
      Word::Text {
        key: "steps.what.browser",
      },
    )]),
    "list_mcp_resources" => {
      let all = Word::Text {
        key: "steps.what.all_servers",
      };
      LIST_RESOURCES.with([("server", given("server").map_or(all, one_word))])
    }
    "read_mcp_resource" => {
      let resource = ("resource", code_or(given("uri"), "steps.what.resource"));
      match given("server") {
        Some(server) => READ_RESOURCE_FROM.with([resource, ("server", one_word(server))]),
        None => READ_RESOURCE.with([resource]),
      }
    }
    "schedule" => match given("action") {
      Some("plan") => match call.goes() {
        Some(goes) => PLAN_MESSAGE_FOR.with([("when", Word::Goes(goes))]),
        None => PLAN_MESSAGE.with([]),
      },
      Some("list") => LIST_PLANNED.with([]),
      Some("take_back") => TAKE_PLANNED_OUT.with([]),
      _ => USE.with([("tool", code("schedule"))]),
    },
    "worktree_add" | "worktree_delete" => match given("branch_name") {
      Some(branch) => {
        let texts = match call.is("worktree_add") {
          true => MAKE_WORKTREE,
          false => DELETE_WORKTREE,
        };
        texts.with([("branch", one_word(branch))])
      }
      None => used(call),
    },
    _ => used(call),
  }
}

fn types_in_terminal(call: &Call, typed: Option<&str>) -> Says {
  let keys = call.arguments.get("keys").and_then(Value::as_array);
  let keys = keys.into_iter().flatten().filter_map(Value::as_str);
  let keys = keys.map(one_line).collect::<Vec<_>>();
  let enter = call.arguments.get("enter") == Some(&Value::Bool(true)) && !keys.is_empty();
  let keys = enter.then(|| "Enter".to_owned()).into_iter().chain(keys);
  let keys = keys.collect::<Vec<_>>().join(", ");
  let typed = typed.filter(|typed| !typed.is_empty());
  let typed = typed.map(|typed| ("text", Word::Code(in_lines(typed))));
  match (typed, keys.is_empty()) {
    (Some(typed), true) => TYPE_IN_TERMINAL.with([typed]),
    (Some(typed), false) => TYPE_IN_TERMINAL_WITH.with([typed, ("keys", Word::Plain(keys))]),
    (None, true) => PRESS_IN_TERMINAL.with([("keys", Word::Plain("Enter".into()))]),
    (None, false) => PRESS_IN_TERMINAL.with([("keys", Word::Plain(keys))]),
  }
}

fn looks_back(call: &Call) -> Says {
  if let Some(words) = text(&call.arguments, "search") {
    return SEARCH_CHAT.with([("words", one_word(words))]);
  }
  if text(&call.arguments, "picture").is_some() {
    return LOOK_AT_PICTURE_OF_CHAT.with([]);
  }
  let number = |number: u64| Word::Plain(number.to_string());
  let given = |name: &str| call.arguments.get(name).and_then(Value::as_u64);
  // It reads only as much as fits into one answer, and that can be less than was asked for.
  let (from, to) = match call.messages_read() {
    Some((from, to)) => (Some(from), Some(to)),
    None => (given("from"), given("to")),
  };
  match (from, to) {
    (Some(from), Some(to)) if from == to => READ_MESSAGE_OF_CHAT.with([("from", number(from))]),
    (Some(from), Some(to)) => READ_MESSAGES_OF_CHAT.with([("from", number(from)), ("to", number(to))]),
    (Some(from), None) => READ_ON_IN_CHAT.with([("from", number(from))]),
    (None, _) => USE.with([("tool", code("chat_history"))]),
  }
}

fn several_questions(many: usize) -> Says {
  ASK_SEVERAL.with([("questions", Word::Counts(vec![("steps.counts.questions", many)]))])
}

fn one_word(text: &str) -> Word {
  Word::Plain(one_line(text))
}

pub fn command(call: &Call) -> Word {
  match (said(call), text(&call.arguments, "command")) {
    (Some(said), _) => Word::Said(said),
    (None, Some(command)) => Word::Code(in_lines(command)),
    (None, None) => Word::Text {
      key: "steps.what.command",
    },
  }
}

pub fn said(call: &Call) -> Option<Explained> {
  let command = match &*call.tool {
    "run_command" => text(&call.arguments, "command")?.to_owned(),
    "computer" => script(call),
    _ => return None,
  };
  Some(Explained {
    command,
    agent: call.agent.clone(),
    says: text(&call.arguments, "description")?.to_owned(),
  })
}

pub(super) fn script(call: &Call) -> String {
  match (text(&call.arguments, "code"), call.arguments.get("actions")) {
    (Some(code), _) => code.to_owned(),
    (None, Some(actions)) => format!("{actions:#}"),
    (None, None) => String::new(),
  }
}

fn secrets(call: &Call) -> Option<Word> {
  let names = call.arguments.get("secrets")?.as_array()?;
  let names: Vec<_> = names.iter().filter_map(Value::as_str).collect();
  (!names.is_empty()).then(|| one_word(&names.join(", ")))
}

fn task(call: &Call) -> Word {
  match (&call.aims, call.arguments.get("task")) {
    (Some(command), _) => command.clone(),
    (None, Some(Value::Number(number))) => Word::Task {
      number: number.to_string(),
    },
    (None, _) => Word::Text { key: "steps.what.task" },
  }
}

fn used(call: &Call) -> Says {
  let name = call.tool_name();
  let tool = match (&call.permit.server_tool, name.split_once("__")) {
    (Some((server, tool)), _) => code(&format!("{server} {tool}")),
    (_, Some((server, tool))) if !server.is_empty() && !tool.is_empty() => code(&format!("{server} {tool}")),
    _ => code(name),
  };
  USE.with([("tool", tool)])
}

fn folder(call: &Call) -> Option<Word> {
  let path = text(&call.arguments, "path").filter(|path| !matches!(*path, "." | "./" | ".\\"));
  path.map(|path| Word::Plain(one_line(&short_path(&name_read_back(path), 60))))
}

fn file(path: Option<&str>, is_link: bool) -> Word {
  match path {
    Some(path) if is_link => Word::Link {
      name: name(path),
      opens: Pane::File { path: path.to_owned() },
    },
    Some(path) => Word::Plain(name(path)),
    None => Word::Text { key: "steps.what.file" },
  }
}

fn handed(call: &Call) -> Says {
  let work = match &call.handed {
    Some(handed) => Some(handed.name.clone()),
    None => text(&call.arguments, "name").map(one_line),
  };
  let texts = match call.delegates_in_background() {
    true => START_HELPER,
    false => DELEGATE,
  };
  let work = work.map_or(Word::Text { key: "steps.what.task" }, Word::Plain);
  texts.with([("work", work), ("agent", agent_of_helper(call))])
}

pub(super) fn agent_of_helper(call: &Call) -> Word {
  let agent = match &call.handed {
    Some(handed) => Some(handed.agent.clone()),
    None => text(&call.arguments, "agent").map(one_line),
  };
  agent.map_or(
    Word::Text {
      key: "steps.what.helper",
    },
    Word::Plain,
  )
}

fn holds(call: &Call) -> Says {
  let files = call.arguments.get("files").and_then(Value::as_array);
  let files: Vec<_> = files.into_iter().flatten().filter_map(Value::as_str).collect();
  let files = match &*files {
    [] => Word::Text { key: "steps.what.file" },
    [file] => one_word(&name_read_back(file)),
    many => Word::Counts(vec![("steps.counts.files", many.len())]),
  };
  if call.arguments.get("release") == Some(&Value::Bool(true)) {
    return RELEASE.with([("files", files)]);
  }
  let why = text(&call.arguments, "reason").unwrap_or_default();
  HOLD.with([("files", files), ("why", one_word(why))])
}

fn changed(call: &Call) -> Option<Word> {
  let file = call.changes.first()?;
  Some(Word::Link {
    name: name(&file.path),
    opens: Pane::Changes {
      file: Some(file.path.clone()),
    },
  })
}

fn edited(call: &Call) -> Says {
  let wanted = wanted(call);
  let (many, are_deleted) = match &*call.changes {
    [] => {
      let are_deleted = wanted.iter().all(|(_, deletes)| *deletes);
      (wanted.len(), are_deleted && !wanted.is_empty())
    }
    files => (files.len(), files.iter().all(|file| file.how == How::Deleted)),
  };
  if many > 1 {
    let texts = if are_deleted { DELETE_FILES } else { EDIT_FILES };
    return texts.with([("files", Word::Counts(vec![("steps.counts.files", many)]))]);
  }
  let file = changed(call).unwrap_or_else(|| file(wanted.first().map(|(path, _)| *path), false));
  let texts = if are_deleted { DELETE_FILE } else { EDIT_FILE };
  texts.with([("file", file)])
}

pub(super) fn wanted(call: &Call) -> Vec<(&str, bool)> {
  let Some(patch) = text(&call.arguments, "patch") else {
    return text(&call.arguments, "path")
      .map(|path| (path, false))
      .into_iter()
      .collect();
  };
  let mut files: Vec<(&str, bool)> = Vec::new();
  for line in patch.lines() {
    let named = |begin: &str| line.strip_prefix(begin).map(str::trim);
    let deleted = named("*** Delete File: ").map(|path| (path, true));
    let changed = named("*** Update File: ").or_else(|| named("*** Add File: "));
    let file = deleted.or(changed.map(|path| (path, false)));
    files.extend(file.filter(|(path, _)| files.iter().all(|(other, _)| other != path)));
  }
  files
}
