use std::collections::HashMap;

use serde_json::{Map, Value};
use simpleharness_link::approval::{Approval, FileChange, Need, Offer as Offered, Part, Special};
use simpleharness_link::visible::{name_read_back, name_written_out};
use simpleharness_ui::approval::{About, Listed, Offer, Want};
use simpleharness_ui::words::{count, size, split_path};

use crate::place::Proposal;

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
          Part::Whole(arguments) => want("Use", used(name, arguments)),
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
        detail: Some(last_name(folder)),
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

fn last_name(path: &str) -> String {
  split_path(&name_read_back(path)).0.to_owned()
}

fn is_same_folder(one: &str, other: &str) -> bool {
  let one = name_written_out(one);
  let plain = |path: &str| path.trim_end_matches(['/', '\\']).replace('/', "\\");
  let (is_windows, one, other) = (one.contains('\\'), plain(&one), plain(other));
  one == other || is_windows && one.to_lowercase() == other.to_lowercase()
}

fn because(special: &Special, path: &str) -> String {
  match special {
    Special::Keys => "likely to hold keys".to_owned(),
    Special::Runs(name) if last_name(path).eq_ignore_ascii_case(&name_read_back(name)) => {
      "other programs run or obey it".to_owned()
    }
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
        true if why.is_empty() => About::Link(last_name(file.path)),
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

const LONGEST_NAME: usize = 12;
const LONG: usize = 60;

fn used(name: String, arguments: &Value) -> About {
  let mut all = vec![Listed::Line(name)];
  match arguments {
    Value::Null => {}
    Value::Object(fields) => list(fields, &mut all),
    other => {
      let (text, indent) = (data(other), 2);
      all.extend([Listed::Line(String::new()), Listed::Space(indent)]);
      all.push(Listed::Text { text, indent });
    }
  }
  About::List(all)
}

fn list(fields: &Map<String, Value>, all: &mut Vec<Listed>) {
  let names: Vec<String> = fields.keys().map(|name| name_of(name)).collect();
  let length = |name: &String| name.chars().count();
  let short = names.iter().map(length).filter(|length| *length <= LONGEST_NAME);
  let wide = short.max().unwrap_or_default();
  for (name, value) in names.iter().zip(fields.values()) {
    all.push(Listed::Line(format!("  {name}")));
    let (beside, below) = (wide.saturating_sub(length(name)) + 2, 2 + wide + 2);
    let (text, before, indent) = match value {
      Value::String(text) if has_lines(text) && reads_as_data(text) => {
        let as_text = Listed::Mark("as text".to_owned());
        all.extend([Listed::Space(1), as_text, Listed::Line(String::new())]);
        (text.clone(), 4, 4)
      }
      Value::String(text) if has_lines(text) || is_plain(text) => (text.clone(), beside, below),
      _ => (data(value), beside, below),
    };
    all.extend([Listed::Space(before), Listed::Text { text, indent }]);
  }
}

fn name_of(name: &str) -> String {
  match name.is_empty() || name.starts_with('"') || name.contains(char::is_whitespace) {
    true => Value::from(name).to_string(),
    false => name.to_owned(),
  }
}

fn has_lines(text: &str) -> bool {
  text.trim().contains('\n')
}

fn is_plain(text: &str) -> bool {
  !text.is_empty() && text.trim() == text && !reads_as_data(text)
}

fn reads_as_data(text: &str) -> bool {
  serde_json::from_str::<Value>(text).is_ok()
}

fn data(value: &Value) -> String {
  let short = value.to_string();
  match short.chars().count() > LONG {
    true => format!("{value:#}"),
    false => short,
  }
}
