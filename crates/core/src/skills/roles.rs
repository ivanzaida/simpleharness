use std::collections::HashSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use simpleharness_link::helper::Role;
use simpleharness_link::told::Told;

use super::front_matter::FrontMatter;
use super::offered::{look_for_files, one_line};
use super::{LONGEST_NAME, MOST_LOADED, Reached, cut_at, read, too_long, wherever, within};
use crate::agent::ToolAccess;
use crate::instructions::project::folders;
use crate::mcp::servers::{behind, meant_in_role};
use crate::scripts::uses::fits;
use crate::tools::log::hash;
use crate::tools::path::{OwnData, Place, plain};

const PLACES: [&str; 2] = [".claude/agents", ".agents/agents"];
const LONGEST_DESCRIPTION: usize = 160;
const LONGEST_VALUE: usize = 60;
/// They say nothing that somebody would miss here.
const SILENT: [&str; 3] = ["name", "description", "color"];

/// As Claude Code calls its tools, for which most of these files are written. Those without one of ours nobody has here.
const NAMES: [(&str, &[&str]); 27] = [
  ("Read", &["read_file"]),
  ("NotebookRead", &["read_file"]),
  ("Glob", &["list_files"]),
  ("LS", &["list_files"]),
  ("Grep", &["search"]),
  ("Edit", &["edit_file"]),
  ("MultiEdit", &["edit_file"]),
  ("Write", &["write_file"]),
  ("Bash", COMMANDS),
  ("PowerShell", COMMANDS),
  ("BashOutput", &["task_output"]),
  ("TaskOutput", &["task_output"]),
  ("KillShell", &["stop_task"]),
  ("TaskStop", &["stop_task"]),
  ("WebFetch", &["web_fetch"]),
  ("WebSearch", &["web_search"]),
  ("TodoWrite", &["update_plan"]),
  ("Skill", &["skill"]),
  ("AskUserQuestion", &["ask_user"]),
  ("ListMcpResourcesTool", &["list_mcp_resources"]),
  ("ReadMcpResourceTool", &["read_mcp_resource"]),
  ("ToolSearch", &["find_tools", "call_tool"]),
  ("Agent", &[]),
  ("Task", &[]),
  ("NotebookEdit", &[]),
  ("ExitPlanMode", &[]),
  ("EnterWorktree", &[]),
];
/// The terminal is among them: who may run nothing may not type a command there either.
const COMMANDS: &[&str] = &[
  "run_command",
  "task_output",
  "send_to_task",
  "list_tasks",
  "stop_task",
  "terminal_output",
  "send_to_terminal",
];
const PATCH: (&str, [&str; 2]) = ("apply_patch", ["edit_file", "write_file"]);

#[derive(Clone, Debug)]
struct Entry {
  name: String,
  description: String,
  file: Place,
}

#[derive(Clone, Debug, Default)]
pub struct Roles {
  entries: Vec<Entry>,
  left_out_files: Vec<(String, Told)>,
}

/// It can only take away from what a helper has: a file of the project can come from a stranger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleFile {
  pub role: Role,
  pub wants_worktree: bool,
  pub read_only: bool,
  pub hash: String,
}

/// Those of the project before the person's own. It blocks.
pub fn find(project: &Path, trusted: &[PathBuf], data: Option<&OwnData>, home: Option<&Path>) -> Roles {
  let mut found = Roles::default();
  let mut hear = |name: &str, _: &Path, file: Reached| {
    let Reached::Here(file) = file else { return };
    let own = name.rsplit(':').next().unwrap_or(name);
    let Some(text) = read(&file, MOST_LOADED) else {
      return;
    };
    match text.and_then(|(text, _)| Entry::read(own, file, &text)) {
      Ok(entry) => found.entries.push(entry),
      Err(why) => found.left_out_files.push((own.to_owned(), why)),
    }
  };
  for folder in folders(project, trusted, data) {
    for place in PLACES {
      look_for_files(&|path| within(&folder, path), Path::new(place), &mut hear);
    }
  }
  if let Some(home) = home {
    for place in PLACES {
      look_for_files(&wherever, &home.join(place), &mut hear);
    }
  }
  let mut names = HashSet::new();
  found.entries.retain(|entry| names.insert(entry.name.to_lowercase()));
  found
}

impl Roles {
  pub fn described(&self) -> Vec<(String, String)> {
    let entries = self.entries.iter();
    entries
      .map(|entry| (entry.name.clone(), entry.description.clone()))
      .collect()
  }

  /// The file is read anew, for it can be another one by now. `known` are all names, also those in roles, of the tools that a helper
  /// could have. It blocks.
  pub fn read(&self, name: &str, known: &[String]) -> Result<RoleFile, String> {
    let is_meant = |own: &str| own.to_lowercase() == name.to_lowercase();
    let Some(entry) = self.entries.iter().find(|entry| is_meant(&entry.name)) else {
      let mut said = format!("There is no role `{}`.", one_line(name, LONGEST_NAME));
      if let Some((file, why)) = self.left_out_files.iter().find(|(file, _)| is_meant(file)) {
        let why = why.sentence.trim_end_matches('.');
        let _ = write!(said, " The file `{file}.md` was left out: {why}.");
      }
      let names: Vec<_> = self.entries.iter().map(|entry| format!("`{}`", entry.name)).collect();
      said += &match names.is_empty() {
        true => " There are none here; leave out `role`.".to_owned(),
        false => format!(" There are {}.", names.join(", ")),
      };
      return Err(said);
    };
    let file = plain(&entry.file.full);
    let unusable = |why: &str| {
      format!(
        "The role `{}` cannot be used now: {why} It is in `{file}`. Leave out `role`, or tell the user.",
        entry.name
      )
    };
    let (text, missing) = read(&entry.file, MOST_LOADED)
      .ok_or_else(|| unusable("its file is gone."))?
      .map_err(|why| unusable(&format!("{}.", why.sentence.trim_end_matches('.'))))?;
    let (front, body) =
      FrontMatter::split(&text).map_err(|why| unusable(&format!("{}.", why.sentence.trim_end_matches('.'))))?;
    let mut role =
      Reading::of(&front, known).map_err(|why| unusable(&format!("{}.", why.sentence.trim_end_matches('.'))))?;
    let is_here = |name: &String| known.iter().any(|tool| fits(name, tool));
    let names_some = !role.not_followed.is_empty() || !role.not_here.is_empty();
    if names_some && role.only.as_ref().is_some_and(|only| !only.iter().any(is_here)) {
      return Err(unusable("it allows only tools that nobody has here."));
    }
    role.not_followed.dedup();
    role.not_here.dedup();
    Ok(RoleFile {
      hash: hash(text.as_bytes()),
      wants_worktree: role.wants_worktree,
      read_only: role.read_only,
      role: Role {
        name: entry.name.clone(),
        file,
        text: format!("{}{}", body.trim(), cut_at(missing, &entry.file)),
        only: role.only,
        without: role.without,
        not_followed: role.not_followed,
        not_here: role.not_here,
      },
    })
  }
}

impl Entry {
  fn read(own: &str, file: Place, text: &str) -> Result<Self, Told> {
    let (front, _) = FrontMatter::split(text)?;
    let name = front.get("name")?.unwrap_or_else(|| own.to_owned());
    if let Some(why) = too_long(&name) {
      return Err(why);
    }
    let description = front.get("description")?.unwrap_or_default();
    Ok(Self {
      name: one_line(&name, LONGEST_NAME),
      description: one_line(&description, LONGEST_DESCRIPTION),
      file,
    })
  }
}

#[derive(Default)]
struct Reading {
  only: Option<Vec<String>>,
  without: Vec<String>,
  wants_worktree: bool,
  read_only: bool,
  not_followed: Vec<String>,
  not_here: Vec<String>,
}

fn written(field: &str, value: &str) -> String {
  one_line(&format!("{field}: {value}"), LONGEST_VALUE)
}

impl Reading {
  fn of(front: &FrontMatter, known: &[String]) -> Result<Self, Told> {
    let mut read = Self::default();
    for field in front.names() {
      let value = front.get(field)?;
      match (field, value.as_deref()) {
        ("tools", _) => read.only = read.allowed(front.list(field)?, known),
        ("disallowedTools", _) => read.takes_away(front.list(field)?.unwrap_or_default(), known),
        ("permissionMode", Some("plan")) => read.read_only = true,
        ("isolation", Some("worktree")) => read.wants_worktree = true,
        (_, None) | ("permissionMode", Some("default")) | ("model", Some("inherit")) => {}
        (field, _) if SILENT.contains(&field) => {}
        (field, Some(value)) => read.misses(field, value),
      }
    }
    Ok(read)
  }

  fn misses(&mut self, field: &str, value: &str) {
    self.not_followed.push(written(field, value));
  }

  fn allowed(&mut self, names: Option<Vec<String>>, known: &[String]) -> Option<Vec<String>> {
    let names = names?;
    if names.iter().any(|name| name == "*") {
      return None;
    }
    let mut only: Vec<String> = Vec::new();
    for name in names {
      match ours(&name, known) {
        // Of a tool of which it may use a part it gets nothing: nobody here can keep it to that part.
        Some(ours) if !ours.tools.is_empty() && !ours.is_a_part => {
          if !ours.are_here {
            self.not_here.push(written("tools", &name));
          }
          only.extend(ours.tools);
        }
        _ => self.misses("tools", &name),
      }
    }
    let (patch, parts) = PATCH;
    if parts.iter().all(|part| only.iter().any(|own| fits(own, part))) {
      only.push(patch.into());
    }
    only.sort_unstable();
    only.dedup();
    Some(only)
  }

  fn takes_away(&mut self, names: Vec<String>, known: &[String]) {
    for name in names {
      match ours(&name, known) {
        Some(ours) => {
          // All of it goes then, which is more than the file wants.
          if ours.is_a_part && !ours.tools.is_empty() {
            self.misses("disallowedTools", &name);
          }
          if !ours.are_here {
            self.not_here.push(written("disallowedTools", &name));
          }
          self.without.extend(ours.tools);
        }
        None => self.misses("disallowedTools", &name),
      }
    }
    let (patch, parts) = PATCH;
    if parts.iter().any(|part| self.without.iter().any(|own| fits(own, part))) {
      self.without.push(patch.into());
    }
    self.without.sort_unstable();
    self.without.dedup();
  }
}

struct Ours {
  tools: Vec<String>,
  is_a_part: bool,
  are_here: bool,
}

/// `None` if neither Claude Code nor anybody here calls a tool like that, also not one of a server that is not connected yet.
fn ours(name: &str, known: &[String]) -> Option<Ours> {
  let (name, part) = match name.split_once('(') {
    Some((name, part)) => (name.trim(), Some(part.trim_end_matches(')').trim())),
    None => (name, None),
  };
  let is_a_part = part.is_some_and(|part| !matches!(part, "" | "*"));
  let own = match behind(ToolAccess::IN_FRONT, name) {
    Some(own) => own,
    None if name.eq_ignore_ascii_case(ToolAccess::IN_FRONT.trim_end_matches('_')) => "*",
    None => name,
  };
  if let Some((_, tools)) = NAMES.iter().find(|(claude, _)| claude.eq_ignore_ascii_case(own)) {
    return Some(Ours {
      tools: tools.iter().map(|&tool| tool.to_owned()).collect(),
      is_a_part,
      are_here: true,
    });
  }
  let is_letter_of_ours = |letter: char| letter.is_ascii_lowercase() || "_*".contains(letter);
  let tool = match own.contains("__") {
    true => meant_in_role(own)?,
    false => Some(own.to_owned()).filter(|own| !own.is_empty() && own.chars().all(is_letter_of_ours))?,
  };
  Some(Ours {
    are_here: known.iter().any(|known| fits(&tool, known)),
    tools: vec![tool],
    is_a_part,
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  fn known() -> Vec<String> {
    let known = "read_file list_files search edit_file write_file apply_patch run_command task_output send_to_task list_tasks \
                 stop_task web_fetch ask_user github__issues github__close mcp__github__issues mcp__github__close";
    known.split_whitespace().map(ToOwned::to_owned).collect()
  }

  fn read(front: &str) -> Reading {
    let text = format!("---\nname: a\ndescription: b\ncolor: blue\n{front}\n---\nLook.");
    let (front, _) = FrontMatter::split(&text).unwrap();
    Reading::of(&front, &known()).unwrap()
  }

  #[test]
  fn role_names_tools_as_claude_code_does_in_every_form() {
    for front in [
      "tools: Read, Grep, mcp__github__close",
      "tools: [Read, \"Grep\", mcp__github__close] # and no others",
      "tools:\n  - Read\n  - 'Grep' # searches\n  - mcp__github__close",
      "tools:\n- read_file\n- search\n- github__close",
      "tools: mcp__harness__read_file, grep,, mcp__github__close",
    ] {
      let role = read(front);
      assert_eq!(
        role.only.unwrap(),
        ["mcp__github__close", "read_file", "search"],
        "{front}"
      );
      assert!(role.not_followed.is_empty(), "{front}");
    }
    assert_eq!(read("tools: \"*\"").only, None);
    assert_eq!(read("tools:").only, None);
    assert_eq!(read("tools: []").only, Some(Vec::new()));
    assert_eq!(read("tools: mcp__github").only.unwrap(), ["mcp__github__*"]);
    assert_eq!(read("tools: Read, mcp__*").only.unwrap(), ["mcp__*", "read_file"]);
    assert_eq!(read("tools: \"*_file\"").only.unwrap(), ["*_file", "apply_patch"]);
    assert_eq!(read("tools: MCP__Harness__Read").only.unwrap(), ["read_file"]);
  }

  #[test]
  fn role_gets_no_more_than_its_file_says() {
    assert_eq!(read("tools: Edit").only.unwrap(), ["edit_file"]);
    assert_eq!(
      read("tools: Edit, Write").only.unwrap(),
      ["apply_patch", "edit_file", "write_file"]
    );
    assert_eq!(read("disallowedTools: Write").without, ["apply_patch", "write_file"]);
    let part = read("tools: Read, Bash(git diff:*), Bash(*)");
    assert!(part.only.as_ref().unwrap().contains(&"run_command".to_owned()));
    assert_eq!(part.not_followed, ["tools: Bash(git diff:*)"]);
    let part = read("tools: Read, Bash(git diff:*, git log:*)");
    assert_eq!(part.only.unwrap(), ["read_file"]);
    assert_eq!(part.not_followed, ["tools: Bash(git diff:*, git log:*)"]);
    let part = read("disallowedTools: Agent, NotebookEdit, Bash(rm:*)");
    assert!(part.without.contains(&"run_command".to_owned()));
    assert_eq!(part.not_followed, ["disallowedTools: Bash(rm:*)"]);
  }

  #[test]
  fn role_limits_tools_that_nobody_has_yet() {
    let forbidden = "mcp__git_hub__delete_repo, mcp__linear, mcp__1st__*, notes__add, eval_js, mcp__github__close";
    let role = read(&format!("disallowedTools: {forbidden}"));
    let expected = [
      "eval_js",
      "mcp__1st__*",
      "mcp__git_hub__delete_repo",
      "mcp__github__close",
      "mcp__linear__*",
      "mcp__notes__add",
    ];
    assert_eq!(role.without, expected);
    let not_here = [
      "disallowedTools: mcp__git_hub__delete_repo",
      "disallowedTools: mcp__linear",
      "disallowedTools: mcp__1st__*",
      "disallowedTools: notes__add",
      "disallowedTools: eval_js",
    ];
    assert_eq!(role.not_here, not_here);
    assert!(role.not_followed.is_empty(), "{:?}", role.not_followed);

    let long = format!("mcp__linear__{}", "find_".repeat(20));
    assert_eq!(read(&format!("disallowedTools: {long}")).without, [&*long]);
    assert_eq!(
      read(&format!("tools: Read, {long}")).only.unwrap(),
      [&*long, "read_file"]
    );

    let role = read("tools: Read, mcp__linear__find");
    assert_eq!(role.only.unwrap(), ["mcp__linear__find", "read_file"]);
    assert_eq!(role.not_here, ["tools: mcp__linear__find"]);
  }

  #[test]
  fn role_names_many_tools_at_once() {
    let known = known();
    for (forbidden, without, gone) in [
      ("mcp__*", "mcp__*", "mcp__github__close"),
      ("mcp__*__close", "mcp__*__close", "mcp__github__close"),
      ("mcp__git*", "mcp__git*", "mcp__github__issues"),
      ("\"*__close\"", "mcp__*__close", "mcp__github__close"),
      ("web_*", "web_*", "web_fetch"),
      ("\"*\"", "*", "apply_patch"),
      ("mcp__harness", "*", "read_file"),
      ("mcp__harness__*", "*", "read_file"),
      ("e*_file", "e*_file", "apply_patch"),
      ("\"*_file\"", "*_file", "apply_patch"),
    ] {
      let role = read(&format!("disallowedTools: {forbidden}"));
      assert!(role.without.contains(&without.to_owned()), "{:?}", role.without);
      assert!(role.without.iter().any(|own| fits(own, gone)), "{forbidden}");
      assert!(known.iter().any(|known| known == gone), "{gone}");
      assert!(
        role.not_here.is_empty() && role.not_followed.is_empty(),
        "{forbidden}: {:?} {:?}",
        role.not_here,
        role.not_followed
      );
    }
    for servers in ["mcp__*", "mcp__read*", "mcp__*_file"] {
      let without = read(&format!("disallowedTools: {servers}")).without;
      assert!(!without.iter().any(|own| fits(own, "read_file")), "{without:?}");
      assert!(!without.iter().any(|own| own == "apply_patch"), "{without:?}");
    }
    let role = read("disallowedTools: mcp__*__delete_repo, mcp__, mcp__github__, mcp__harness__");
    assert_eq!(role.not_here, ["disallowedTools: mcp__*__delete_repo"]);
    let nothing = ["mcp__", "mcp__github__", "mcp__harness__"];
    assert_eq!(
      role.not_followed,
      nothing.map(|name| format!("disallowedTools: {name}"))
    );
  }

  #[test]
  fn role_says_what_is_not_followed() {
    let role = read(
      "model: opus\npermissionMode: bypassPermissions\nmaxTurns: 5\nskills:\n  - a\n  - b\ndisallowedTools: Edti\ntools: Read, Foo, Agent",
    );
    let expected = [
      "model: opus",
      "permissionMode: bypassPermissions",
      "maxTurns: 5",
      "skills: - a - b",
      "disallowedTools: Edti",
      "tools: Foo",
      "tools: Agent",
    ];
    assert_eq!(role.not_followed, expected);
    assert_eq!(
      (role.without, role.only.unwrap()),
      (Vec::new(), vec!["read_file".to_owned()])
    );
    assert!(!role.read_only && !role.wants_worktree);
    let role = read("model: inherit\npermissionMode: plan\nisolation: worktree");
    assert!(role.not_followed.is_empty() && role.read_only && role.wants_worktree);
    assert!(read("permissionMode: default\nmodel:").not_followed.is_empty());
    assert_eq!(read("isolation: remote").not_followed, ["isolation: remote"]);
  }
}
