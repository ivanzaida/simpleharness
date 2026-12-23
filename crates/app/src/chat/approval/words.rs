use std::collections::HashMap;

use serde_json::Value;
use simpleharness_link::approval::{Approval, FileChange, Need, Offer as Offered, Part, Special};
use simpleharness_link::question::Who;
use simpleharness_link::visible::written_out;
use simpleharness_ui::approval::{About, Offer, Want};
use simpleharness_ui::words::{count, size, split_path};

use crate::place::Proposal;

pub fn asked_by(who: &Who) -> Option<String> {
  let helped = who.helper_of.as_ref()?;
  Some(format!("{}, for {helped}", who.agent))
}

/// What is too large to be compared stands in the row with all that is known of it.
pub fn can_be_compared(approval: &Approval) -> bool {
  approval.changes.iter().any(|change| bytes_left_out(change).is_none())
}

pub fn wants(approval: &Approval, project: Option<&str>, shown: Option<&Proposal>) -> Vec<Want> {
  let files = Files::of(approval);
  let mut wants = Vec::new();
  for need in &approval.needs {
    match need {
      Need::Read { path, special, .. } => {
        let verb = match &*approval.call.tool {
          "list_files" => "List",
          "search" => "Search",
          _ => "Read",
        };
        wants.push(code(verb, path).beside(special.as_ref().map(|special| because(special, path))));
      }
      // All of them stand where the first one is.
      Need::Change { path, .. } if files.begins_with(path) => files.want(shown, &mut wants),
      Need::Change { .. } => {}
      Need::Command {
        command,
        shell,
        folder,
        background,
      } => {
        let verb = if *background { "Start" } else { "Run" };
        let is_elsewhere = !project.is_some_and(|project| is_same_folder(project, folder));
        let want = code(verb, command)
          .beside(background.then(|| "in the background".to_owned()))
          .beside((shell != USUAL_SHELL).then(|| format!("with {shell}")))
          .beside(is_elsewhere.then(|| format!("in {folder}")));
        wants.push(want);
      }
      Need::Input { command, text, close } => wants.push(typed(command, text, *close)),
      Need::Search { query } => wants.push(code("Search the web for", query)),
      Need::Page { url } => wants.push(code("Read", url.as_str())),
      Need::ServerTool {
        server,
        tool,
        arguments,
      } => {
        let name = format!("{server} {tool}");
        wants.push(match arguments {
          Part::Whole(arguments) => code("Use", &(name + &listed(arguments))),
          Part::LeftOut { bytes } => code("Use", &name).without(*bytes),
        });
      }
      Need::ServerResource { server, uri } => wants.push(match uri {
        Some(uri) => code("Read", uri).beside(Some(format!("from {server}"))),
        None => want("List", About::Words(format!("the resources of {server}"))),
      }),
    }
  }
  wants
}

pub fn offers(approval: &Approval) -> Vec<Offer> {
  let offers = approval.offers.iter().map(|offered| {
    let in_this_chat = |what: &str| Offer {
      says: format!("Allow {what} in this chat"),
      detail: None,
      note: None,
    };
    match offered {
      Offered::Command(_) => Offer {
        note: Some("Commands aren’t sandboxed.".to_owned()),
        ..in_this_chat("this command")
      },
      Offered::File(_) => in_this_chat("this file"),
      Offered::Tool(tool) if tool == "web_search" => in_this_chat("web searches"),
      Offered::Tool(tool) | Offered::ServerTool { tool, .. } => in_this_chat(tool),
      Offered::Server(server) => in_this_chat(&format!("all of {server}")),
      Offered::Site(_) => in_this_chat("this site"),
      Offered::Folder(folder) => Offer {
        says: "Trust this folder".to_owned(),
        detail: Some(split_path(folder).0.to_owned()),
        note: None,
      },
    }
  });
  offers.collect()
}

const USUAL_SHELL: &str = "PowerShell";

fn want(verb: &str, about: About) -> Want {
  Want {
    verb: verb.to_owned(),
    about,
    beside: Vec::new(),
    lines: None,
    left_out_bytes: None,
  }
}

fn code(verb: &str, code: &str) -> Want {
  want(verb, About::Code(code.to_owned()))
}

trait With: Sized {
  fn beside(self, says: impl IntoIterator<Item = String>) -> Self;
  fn without(self, bytes: u64) -> Self;
}

impl With for Want {
  fn beside(mut self, says: impl IntoIterator<Item = String>) -> Self {
    self.beside.extend(says);
    self
  }

  fn without(mut self, bytes: u64) -> Self {
    self.left_out_bytes = Some(bytes);
    self
  }
}

fn is_same_folder(one: &str, other: &str) -> bool {
  let one = written_out(one);
  let plain = |path: &str| path.trim_end_matches(['/', '\\']).replace('/', "\\");
  let (is_windows, one, other) = (one.contains('\\'), plain(&one), plain(other));
  one == other || is_windows && one.to_lowercase() == other.to_lowercase()
}

fn because(special: &Special, path: &str) -> String {
  match special {
    Special::Keys => "likely to hold keys".to_owned(),
    Special::Runs(name) if split_path(path).0.eq_ignore_ascii_case(name) => "other programs run or obey it".to_owned(),
    Special::Runs(name) => format!("other programs run or obey what is in {name}"),
    Special::Repository(folder) if folder == "." => "git can run what is in the project".to_owned(),
    Special::Repository(folder) => format!("git can run what is in {folder}"),
  }
}

fn typed(command: &str, text: &Part<String>, close: bool) -> Want {
  let want = match text {
    Part::Whole(text) if text.is_empty() && close => return code("Close the input of", command),
    Part::Whole(text) => want("Type", About::Typed(text.clone())),
    Part::LeftOut { bytes } => want("Type", About::Words("a text".to_owned())).without(*bytes),
  };
  let into = format!("into {command}");
  let closes = close.then(|| "and then close its input".to_owned());
  want.beside([into]).beside(closes)
}

struct Files<'a>(Vec<File<'a>>);

struct File<'a> {
  path: &'a str,
  outside: bool,
  special: Option<&'a Special>,
  change: Option<&'a FileChange>,
}

impl<'a> Files<'a> {
  fn of(approval: &'a Approval) -> Self {
    let changes = approval.changes.iter().map(|change| (&*change.path, change));
    let changes: HashMap<&str, &FileChange> = changes.collect();
    let files = approval.needs.iter().filter_map(|need| match need {
      Need::Change { path, outside, special } => Some(File {
        path,
        outside: *outside,
        special: special.as_ref(),
        change: changes.get(&**path).copied(),
      }),
      _ => None,
    });
    Self(files.collect())
  }

  fn begins_with(&self, path: &str) -> bool {
    self.0.first().is_some_and(|first| std::ptr::eq(first.path, path))
  }

  fn want(&self, shown: Option<&Proposal>, wants: &mut Vec<Want>) {
    let can_be_compared = self.0.iter().any(File::can_be_compared);
    let about = |says: String| match can_be_compared {
      true => About::Link(says),
      false => About::Words(says),
    };
    let lines = shown.map(|shown| shown.lines);
    let cut = shown.filter(|shown| shown.cut).map(|_| "a line is cut".to_owned());
    if let [file] = &*self.0 {
      let why = file.why();
      let about = match can_be_compared {
        true if why.is_empty() => About::Link(split_path(file.path).0.to_owned()),
        true => About::Link(file.path.to_owned()),
        false => About::Code(file.path.to_owned()),
      };
      let mut want = want(file.verb(), about).beside(why).beside(cut);
      (want.lines, want.left_out_bytes) = (lines, file.bytes_left_out());
      wants.push(want);
      return;
    }
    let first = self.0.first().map_or("Edit", File::verb);
    let verb = if self.0.iter().all(|file| file.verb() == first) {
      first
    } else {
      "Edit"
    };
    let mut all = want(verb, about(count(self.0.len(), "file", "files"))).beside(cut);
    all.lines = lines;
    wants.push(all);
    for file in &self.0 {
      let (why, left_out) = (file.why(), file.bytes_left_out());
      if !why.is_empty() || left_out.is_some() {
        let mut among = code("Among them", file.path).beside(why);
        among.left_out_bytes = left_out;
        wants.push(among);
      }
    }
  }
}

impl File<'_> {
  fn verb(&self) -> &'static str {
    match self.change {
      Some(FileChange {
        before: None,
        after: Some(_),
        ..
      }) => "Write",
      Some(FileChange {
        before: Some(_),
        after: None,
        ..
      }) => "Delete",
      _ => "Edit",
    }
  }

  fn can_be_compared(&self) -> bool {
    self.change.is_some_and(|change| bytes_left_out(change).is_none())
  }

  fn bytes_left_out(&self) -> Option<u64> {
    self.change.and_then(bytes_left_out)
  }

  fn why(&self) -> Vec<String> {
    let outside = self.outside.then(|| "outside the workspace".to_owned());
    let special = self.special.map(|special| because(special, self.path));
    let sizes = self.change.and_then(|change| match (&change.before, &change.after) {
      (Some(Part::LeftOut { bytes: before }), Some(Part::LeftOut { bytes: after })) => {
        Some(format!("{} before, {} after", size(*before), size(*after)))
      }
      _ => None,
    });
    outside.into_iter().chain(special).chain(sizes).collect()
  }
}

fn bytes_left_out(change: &FileChange) -> Option<u64> {
  let left_out = [&change.before, &change.after]
    .into_iter()
    .filter_map(|side| match side {
      Some(Part::LeftOut { bytes }) => Some(*bytes),
      _ => None,
    });
  left_out.reduce(u64::saturating_add)
}

/// `ui::approval` gives from 17 spaces on as their number, and what is indented here must stay below that.
const LONGEST_NAME: usize = 12;
const MOST_SPACES: usize = 16;
const LONG: usize = 60;

fn listed(arguments: &Value) -> String {
  let fields = match arguments {
    Value::Null => return String::new(),
    Value::Object(fields) => fields,
    other => return format!("\n  {}", lines_of(other).join("\n  ")),
  };
  let mut fields: Vec<(String, Vec<String>)> = fields
    .iter()
    .map(|(name, value)| (name_of(name), lines_of(value)))
    .collect();
  let is_long = |lines: &[String]| lines.len() > 1 || lines.iter().any(|line| line.chars().count() > LONG);
  // The runner gives them by the alphabet. A long text would push out of view where it goes.
  fields.sort_by_key(|(_, lines)| is_long(lines));
  let length = |name: &str| name.chars().count();
  let names = fields.iter().map(|(name, _)| length(name));
  let wide = names.filter(|wide| *wide <= LONGEST_NAME).max().unwrap_or_default();
  let mut all = String::new();
  for (name, lines) in fields {
    let begin = 2 + wide + 2;
    let further = lines.iter().skip(1);
    let is_indented = further.map(|line| spaces_before(line)).max().unwrap_or_default() + begin > MOST_SPACES;
    let begin = if is_indented { 4 } else { begin };
    all.push_str("\n  ");
    all.push_str(&name);
    for (at, line) in lines.iter().enumerate() {
      let spaces = match at {
        0 if !is_indented => (wide + 2).saturating_sub(length(&name)).max(2),
        _ => {
          all.push('\n');
          if line.is_empty() { 0 } else { begin }
        }
      };
      all.extend(std::iter::repeat_n(' ', spaces));
      all.push_str(line);
    }
  }
  all
}

fn spaces_before(line: &str) -> usize {
  line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn name_of(name: &str) -> String {
  match name.is_empty() || name.contains(char::is_whitespace) {
    true => Value::from(name).to_string(),
    false => name.to_owned(),
  }
}

fn lines_of(value: &Value) -> Vec<String> {
  match value {
    Value::String(text) if text.trim().is_empty() => vec![value.to_string()],
    Value::String(text) if text.contains('\n') => text.lines().map(str::to_owned).collect(),
    Value::String(text) if text.trim() == text => vec![text.clone()],
    Value::Array(_) | Value::Object(_) => {
      let short = value.to_string();
      match short.chars().count() > LONG {
        true => format!("{value:#}").lines().map(str::to_owned).collect(),
        false => vec![short],
      }
    }
    other => vec![other.to_string()],
  }
}
