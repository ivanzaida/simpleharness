//! Each call is looked at twice: before the tool has seen anything, for already what that says of a place can be more than the
//! command may know, and with what the tool then says it needs.

use std::path::Path;

use simpleharness_link::scripts::NotNamed;
use simpleharness_link::visible::written_out;

use super::uses::{Named, Uses};
use crate::hidden::Hidden;
use crate::tools::ToolCall;
use crate::tools::approval::Need;
use crate::tools::path::{Place, Workspace, shortened};

/// They look through a folder, and leave out by themselves what the command may not read.
const LOOKS_THROUGH: [&str; 2] = ["list_files", "search"];

pub fn before(uses: &Uses, workspace: &Workspace, call: &ToolCall) -> Result<(), NotNamed> {
  let text = |name: &str| call.arguments[name].as_str().unwrap_or(".");
  // As the command has written it: where a link leads is not for it to know.
  let shown = |name: &str| written_out(&shortened(text(name))).into_owned();
  let place = |name: &str| workspace.find(text(name)).ok().filter(|place| !place.outside);
  let may = |is_it: fn(&Uses, &str) -> bool| place("path").is_some_and(|place| is_it(uses, &place.shown));
  let is_named = match &*call.tool {
    "read_file" => may(Uses::may_read),
    "write_file" | "edit_file" if !may(Uses::may_change) => return Err(NotNamed::Change(shown("path"))),
    "write_file" => true,
    // Whether it finds a text tells what is in the file.
    "edit_file" => may(Uses::may_read),
    tool if LOOKS_THROUGH.contains(&tool) => {
      let reads = uses.project.as_ref().is_some_and(|project| !project.read.is_empty());
      // Else the answer would tell which folders are trusted.
      let may_look = |place: Place| !Path::new(&place.shown).is_absolute() || uses.may_read(&place.shown);
      // In a link that leads out of the project a search finds nothing, as in what is not there.
      let is_search_in_a_link = || tool == "search" && workspace.is_written_as_inside(text("path"));
      reads && (place("path").is_some_and(may_look) || is_search_in_a_link())
    }
    "run_command" => {
      let words = words(call);
      if uses.may_run(&words) == Named::Not {
        return Err(not_run(uses, &words));
      }
      let secrets = call.arguments["secrets"].as_array().into_iter().flatten();
      let mut secrets = secrets.map(|name| name.as_str().unwrap_or_default());
      if let Some(name) = secrets.find(|name| !uses.may_use(name)) {
        return Err(NotNamed::UseSecret(written_out(&shortened(name)).into_owned()));
      }
      return place("workdir").map(drop).ok_or(NotNamed::Read(shown("workdir")));
    }
    // Nobody asks for another one.
    other => return Err(NotNamed::Run(other.into())),
  };
  is_named.then_some(()).ok_or(NotNamed::Read(shown("path")))
}

pub fn with(uses: &Uses, call: &ToolCall, needs: &[Need]) -> Result<(), NotNamed> {
  let is_inside = |place: &Place| !place.outside;
  let not_named = needs.iter().find_map(|need| match need {
    Need::Read(place) if LOOKS_THROUGH.contains(&&*call.tool) && is_inside(place) => None,
    Need::Read(place) if is_inside(place) && uses.may_read(&place.shown) => None,
    Need::Read(place) => Some(NotNamed::Read(place.shown.clone())),
    Need::Change(place) if is_inside(place) && uses.may_change(&place.shown) => None,
    Need::Change(place) => Some(NotNamed::Change(place.shown.clone())),
    Need::Program { words, folder, .. } if is_inside(folder) => {
      let words: Vec<_> = words.iter().map(String::as_str).collect();
      (uses.may_run(&words) == Named::Not).then(|| not_run(uses, &words))
    }
    Need::Secret(secret) if uses.may_use(&secret.name) => None,
    Need::Secret(secret) => Some(NotNamed::UseSecret(secret.name.clone())),
    other => Some(NotNamed::Run(other.logged())),
  });
  not_named.map_or(Ok(()), Err)
}

fn words(call: &ToolCall) -> Vec<&str> {
  let program = call.arguments["program"].as_str().unwrap_or_default();
  let given = call.arguments["args"].as_array().into_iter().flatten();
  // One that is no text is nothing that a manifest can name.
  let given = given.map(|word| word.as_str().unwrap_or("\0"));
  [program].into_iter().chain(given).collect()
}

fn not_run(uses: &Uses, words: &[&str]) -> NotNamed {
  let program = words.first().copied().unwrap_or_default();
  let command = match uses.names_program(program) {
    true => words.join(" "),
    false => program.to_owned(),
  };
  NotNamed::Run(written_out(&shortened(&command)).into_owned())
}

pub fn covered(not_named: NotNamed, hidden: &Hidden) -> NotNamed {
  match not_named {
    NotNamed::Run(command) => NotNamed::Run(hidden.text(command)),
    NotNamed::Read(path) => NotNamed::Read(hidden.text(path)),
    NotNamed::Change(path) => NotNamed::Change(hidden.text(path)),
    NotNamed::UseSecret(name) => NotNamed::UseSecret(hidden.text(name)),
    NotNamed::TellAgent | NotNamed::ReadChat | NotNamed::OpenChats => not_named,
  }
}

pub fn in_words(not_named: &NotNamed) -> String {
  let list = |what: &str, name: &str| format!("The manifest does not name `{what}` in `uses.project.{name}`.");
  let word = |name: &str, value: &str| format!("The manifest does not say `{name}: \"{value}\"` in `uses`.");
  match not_named {
    NotNamed::Run(command) => list(command, "run"),
    NotNamed::Read(path) => list(path, "read"),
    NotNamed::Change(path) => list(path, "write"),
    NotNamed::TellAgent => word("chat", "send"),
    NotNamed::ReadChat => word("chat", "read"),
    NotNamed::OpenChats => word("chats", "open"),
    NotNamed::UseSecret(name) => format!("The manifest does not name `{name}` in `uses.secrets`."),
  }
}
