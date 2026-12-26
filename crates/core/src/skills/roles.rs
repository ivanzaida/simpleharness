use std::collections::HashSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use simpleharness_link::helper::Role;
use simpleharness_link::told::Told;

use super::front_matter::FrontMatter;
use super::offered::{look_for_files, one_line};
use super::{LONGEST_NAME, MOST_LOADED, Reached, cut_at, read, too_long, wherever, within};
use crate::agent::ToolAccess;
use crate::helpers::rights::fits;
use crate::instructions::project::folders;
use crate::tools::log::hash;
use crate::tools::path::{Place, plain};

const PLACES: [&str; 2] = [".claude/agents", ".agents/agents"];
const LONGEST_DESCRIPTION: usize = 160;
const LONGEST_VALUE: usize = 60;
const OF_SERVERS: &str = "mcp__";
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
const COMMANDS: &[&str] = &["run_command", "task_output", "send_to_task", "list_tasks", "stop_task"];
/// It can do what these two do together.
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
  /// By the names of their files.
  left_out: Vec<(String, Told)>,
}

/// It can only take away from what a helper has: a file of the project can come from a stranger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleFile {
  pub role: Role,
  pub text: String,
  pub wants_worktree: bool,
  pub read_only: bool,
  /// Another one as soon as the file is.
  pub hash: String,
}

/// Those of the project before the person's own. It blocks.
pub fn find(project: &Path, trusted: &[PathBuf], data: Option<&Path>, home: Option<&Path>) -> Roles {
  let mut found = Roles::default();
  let mut hear = |name: &str, _: &Path, file: Reached| {
    let Reached::Here(file) = file else { return };
    let own = name.rsplit(':').next().unwrap_or(name);
    let Some(text) = read(&file, MOST_LOADED) else {
      return;
    };
    match text.and_then(|(text, _)| Entry::read(own, file, &text)) {
      Ok(entry) => found.entries.push(entry),
      Err(why) => found.left_out.push((own.to_owned(), why)),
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

  /// The file is read anew, for it can be another one by now. `known` are all tools that a helper could have. It blocks.
  pub fn read(&self, name: &str, known: &[String]) -> Result<RoleFile, String> {
    let is_meant = |own: &str| own.to_lowercase() == name.to_lowercase();
    let Some(entry) = self.entries.iter().find(|entry| is_meant(&entry.name)) else {
      let mut said = format!("There is no role `{}`.", one_line(name, LONGEST_NAME));
      if let Some((file, why)) = self.left_out.iter().find(|(file, _)| is_meant(file)) {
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
    let nothing_left = role.only.as_ref().is_some_and(Vec::is_empty) && !role.not_followed.is_empty();
    if nothing_left {
      return Err(unusable("it allows only tools that nobody has here."));
    }
    role.not_followed.dedup();
    Ok(RoleFile {
      hash: hash(text.as_bytes()),
      text: format!("{}{}", body.trim(), cut_at(missing, &entry.file)),
      wants_worktree: role.wants_worktree,
      read_only: role.read_only,
      role: Role {
        name: entry.name.clone(),
        file,
        only: role.only,
        without: role.without,
        not_followed: role.not_followed,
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
    self
      .not_followed
      .push(one_line(&format!("{field}: {value}"), LONGEST_VALUE));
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
        Some(ours) if !ours.tools.is_empty() && !ours.is_a_part => only.extend(ours.tools),
        _ => self.misses("tools", &name),
      }
    }
    let (patch, parts) = PATCH;
    if parts.iter().all(|part| only.iter().any(|own| own == part)) {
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
          self.without.extend(ours.tools);
        }
        None => self.misses("disallowedTools", &name),
      }
    }
    let (patch, parts) = PATCH;
    if parts.iter().any(|part| self.without.iter().any(|own| own == part)) {
      self.without.push(patch.into());
    }
    self.without.sort_unstable();
    self.without.dedup();
  }
}

struct Ours {
  tools: Vec<String>,
  /// As in `Bash(git diff:*)`.
  is_a_part: bool,
}

/// `None` if nobody has such a tool, here or in Claude Code.
fn ours(name: &str, known: &[String]) -> Option<Ours> {
  let (name, part) = match name.split_once('(') {
    Some((name, part)) => (name.trim(), Some(part.trim_end_matches(')').trim())),
    None => (name, None),
  };
  let is_a_part = part.is_some_and(|part| !matches!(part, "" | "*"));
  let own = name.strip_prefix(ToolAccess::IN_FRONT).unwrap_or(name);
  let of_server = || {
    let name = own.strip_prefix(OF_SERVERS)?;
    Some(match name.contains("__") {
      true => name.to_owned(),
      false => format!("{name}__*"),
    })
  };
  let of_claude = NAMES.iter().find(|(claude, _)| claude.eq_ignore_ascii_case(own));
  let tools = match (of_claude, of_server()) {
    (Some((_, tools)), _) => tools.iter().map(|&tool| tool.to_owned()).collect(),
    (None, of_server) => {
      let own = of_server.unwrap_or_else(|| own.to_owned());
      known.iter().any(|tool| fits(&own, tool)).then_some(vec![own])?
    }
  };
  Some(Ours { tools, is_a_part })
}

#[cfg(test)]
mod tests {
  use super::*;

  fn known() -> Vec<String> {
    let known = "read_file list_files search edit_file write_file apply_patch run_command task_output send_to_task list_tasks \
                 stop_task web_fetch ask_user github__issues github__close";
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
      assert_eq!(role.only.unwrap(), ["github__close", "read_file", "search"], "{front}");
      assert!(role.not_followed.is_empty(), "{front}");
    }
    assert_eq!(read("tools: \"*\"").only, None);
    assert_eq!(read("tools:").only, None);
    assert_eq!(read("tools: []").only, Some(Vec::new()));
    assert_eq!(read("tools: mcp__github").only.unwrap(), ["github__*"]);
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
    assert!(!role.read_only && !role.wants_worktree);
    let role = read("model: inherit\npermissionMode: plan\nisolation: worktree");
    assert!(role.not_followed.is_empty() && role.read_only && role.wants_worktree);
    assert!(read("permissionMode: default\nmodel:").not_followed.is_empty());
    assert_eq!(read("isolation: remote").not_followed, ["isolation: remote"]);
  }
}
