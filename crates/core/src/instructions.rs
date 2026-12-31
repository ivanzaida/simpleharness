use std::path::{Path, PathBuf};

use jiff::civil::Date;

use crate::mcp::servers::ServerWords;
use crate::prompts;
use crate::tools::approval::Mode;
use crate::tools::path::{OwnData, plain};
use crate::tools::present_plan;

pub(crate) mod project;
mod servers;

/// Nothing in here changes with every turn, as a clock would: a model's provider keeps what stays the same.
pub struct About<'a> {
  pub folder: &'a Path,
  pub trusted: &'a [PathBuf],
  pub system: &'a str,
  pub shells: &'a [String],
  pub date: Date,
  pub mode: Mode,
  pub tools: &'a [String],
  pub called: &'a dyn Fn(&str) -> String,
  pub servers: &'a [ServerWords],
  /// The runner's own folder, from which no rules come.
  pub data: Option<&'a OwnData>,
  pub helper: bool,
  pub only_reads: bool,
  pub worktree: Option<Worktree<'a>>,
}

pub struct Worktree<'a> {
  pub project: &'a str,
  pub branch: &'a str,
  pub from: &'a str,
}

const AGENT: &str = prompt!("instructions/agent");

const HELPER: &str = prompt!("instructions/helper");

const CONDUCT: &str = prompt!("instructions/conduct");

const WRITING: &str = prompt!("instructions/writing");

const NAMED: &str = prompt!("instructions/where/named-files");

/// Below a heading with the tools that it is about, which an agent has to have.
const ADVICE: &str = prompt!("instructions/advice");

const ONLY_READS: &str = prompt!("instructions/permission/only-reads");

const IS_WOKEN: &str = prompt!("instructions/woken");

const HELPER_IS_WOKEN: &str = prompt!("instructions/woken-helper");

/// It blocks: the rules of the project are read anew each time.
pub fn write(about: &About) -> String {
  let role = if about.helper { HELPER } else { AGENT };
  let ours = [
    format!("{role}\n\n{CONDUCT}"),
    writing(about),
    surroundings(about),
    tools(about),
    format!("# What asks the user\n\n{}", permission(about)),
  ];
  let mut told = vec![with_names(&ours.join("\n\n"), about.tools, about.called)];
  // Neither goes through `with_names`: the words of others stay as they are.
  told.extend(servers::words(about));
  told.extend(project::rules(about.folder, about.trusted, about.data));
  told.join("\n\n")
}

fn writing(about: &About) -> String {
  let asks = !about.only_reads
    && about.tools.iter().any(|tool| tool == "run_command")
    && matches!(about.mode, Mode::Read | Mode::Write);
  match asks {
    true => format!("{WRITING} {}", prompt!("instructions/command-asks")),
    false => WRITING.to_owned(),
  }
}

pub(crate) fn with_names(text: &str, tools: &[String], called: &dyn Fn(&str) -> String) -> String {
  tools.iter().fold(text.to_owned(), |text, tool| {
    text.replace(&format!("`{tool}`"), &format!("`{}`", called(tool)))
  })
}

fn surroundings(about: &About) -> String {
  let mut lines = vec![prompt!("instructions/where/workspace", folder = plain(about.folder))];
  if let Some(Worktree { project, branch, from }) = &about.worktree {
    lines.push(prompt!("instructions/where/worktree", branch, from, project));
  }
  if !about.trusted.is_empty() {
    let trusted: Vec<_> = about.trusted.iter().map(|folder| plain(folder)).collect();
    lines.push(prompt!("instructions/where/trusted", folders = named(&trusted)));
  }
  lines.push(NAMED.to_owned());
  lines.push(prompt!("instructions/where/system", system = about.system));
  match about.shells {
    [] => {}
    [shell] => lines.push(prompt!("instructions/where/shell", shell)),
    [default, others @ ..] => lines.push(prompt!(
      "instructions/where/shells",
      default,
      others = others.join(" or ")
    )),
  }
  lines.push(prompt!("instructions/where/date", date = about.date));
  format!("# Where you work\n\n{}", lines.join("\n"))
}

fn tools(about: &About) -> String {
  if about.tools.is_empty() {
    return prompt!("instructions/no-tools").into();
  }
  let has = |tool: &str| about.tools.iter().any(|name| name == tool);
  let (_, advice) = prompts::sections(ADVICE);
  let advice = advice.into_iter().filter(|(tools, _)| tools.split(", ").all(has));
  let mut lines = vec![prompt!("instructions/calls-together").to_owned()];
  lines.extend(advice.map(|(_, said)| format!("- {said}")));
  if has("run_command") {
    let woken = if about.helper { HELPER_IS_WOKEN } else { IS_WOKEN };
    lines.push(format!("- {woken}"));
  }
  if has(present_plan::NAME) {
    lines.push(format!("- {}", present_plan::told::advice(about.mode)));
  }
  let except = if has("find_tools") {
    ", except what `find_tools` finds"
  } else {
    ""
  };
  // Where it is known what is in front, `called` has put it there already.
  let in_front = match about.tools.iter().all(|tool| (about.called)(tool) == *tool) {
    true => format!(" {}", prompt!("instructions/tools-in-front")),
    false => String::new(),
  };
  prompt!(
    "instructions/tools",
    except,
    names = named(about.tools),
    in_front,
    advice = lines.join("\n")
  )
}

fn permission(about: &About) -> &'static str {
  if about.only_reads {
    return ONLY_READS;
  }
  match about.mode {
    Mode::Read => {
      prompt!("instructions/permission/read")
    }
    Mode::Write => {
      prompt!("instructions/permission/write")
    }
    Mode::Autopilot => {
      prompt!("instructions/permission/autopilot")
    }
  }
}

fn named(names: &[String]) -> String {
  let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
  names.join(", ")
}
