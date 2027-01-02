use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;
use simpleharness_link::approval::{Approval, FarReaching, FileChange, Need, Offer as Offered, Part, Special};
use simpleharness_link::question::Who;
use simpleharness_link::task::Task;
use simpleharness_link::visible::name_read_back;
use simpleharness_link::worktree::{Look, Names, Stand};
use simpleharness_ui::approval::{About, Listed, Offer, Want};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::explained::Explained;
use simpleharness_ui::i18n::{Part as Piece, Words};
use simpleharness_ui::words::split_path;
use simpleharness_ui::worktree::{LostFile, LostFiles, Why};

use crate::chat::mail::title_or_new;
use crate::chats::losses::commits_stay;
use crate::place::Proposal;
use crate::side::worktree::{name, whole};

/// What is too large to be compared stands in the row with all that is known of it.
pub fn can_be_compared(approval: &Approval) -> bool {
  approval.changes.iter().any(|change| bytes_left_out(change).is_none())
}

pub fn said_of_its_task(approval: &Approval, tasks: &[Arc<Task>]) -> Option<(Who, String)> {
  let number = approval.call.arguments.get("task")?.as_u64()?;
  let task = tasks.iter().find(|task| u64::from(task.id) == number)?;
  Some((task.who.clone(), task.description.clone()?))
}

#[derive(Default)]
pub struct Said<'a> {
  by: Option<(&'a Who, &'a str)>,
}

impl<'a> Said<'a> {
  pub fn of(approval: &'a Approval, who: &'a Who, of_task: Option<&'a (Who, String)>) -> Self {
    let given = |name: &str| approval.call.arguments.get(name);
    let by = match given("task") {
      Some(_) => of_task.map(|(who, says)| (who, says.as_str())),
      None => given("description").and_then(Value::as_str).map(|says| (who, says)),
    };
    Self {
      by: by.filter(|(_, says)| !says.trim().is_empty()),
    }
  }

  fn explains(&self, words: &Words, command: &str) -> Option<Explained> {
    let (who, says) = self.by?;
    let agent = words.asked_by(who).unwrap_or_else(|| who.agent.as_str().into());
    Some(Explained {
      command: command.to_owned(),
      agent: agent.to_string(),
      says: says.to_owned(),
    })
  }
}

pub struct Reader {
  /// `None` if nobody knows it any more.
  pub title: Option<String>,
  pub leads: bool,
}

pub fn wants(
  words: &Words,
  approval: &Approval,
  said: &Said<'_>,
  shown: Option<&Proposal>,
  reader: Option<Reader>,
  clock: &Clock,
) -> Vec<Want> {
  let files = Files::of(approval);
  let mut wants = Vec::new();
  for need in &approval.needs {
    match need {
      Need::Read { path, special, .. } => {
        let key = match &*approval.call.tool {
          "list_files" => "approvals.list",
          "search" => "approvals.search",
          _ => "approvals.read",
        };
        let why = special.as_ref().map(|special| because(words, special, path));
        wants.push(code(words, key, path).beside(why));
      }
      // All of them stand where the first one is.
      Need::Change { path, .. } if files.begins_with(path) => files.want(words, shown, &mut wants),
      Need::Change { .. } => {}
      Need::Command {
        command,
        shell,
        folder,
        is_own_folder,
        background,
        secrets,
      } => {
        let key = if *background {
          "approvals.start"
        } else {
          "approvals.run"
        };
        let want = code(words, key, command)
          .beside((!USUAL_SHELLS.contains(&&**shell)).then(|| words.t_args("approvals.with_shell", [("shell", shell)])))
          .beside((!is_own_folder).then(|| words.t_args("approvals.in_folder", [("folder", folder)])));
        let names = [("names", secrets.join(", "))];
        wants.push(Want {
          explained: said.explains(words, command),
          below: (!secrets.is_empty()).then(|| {
            words
              .t_count_args("approvals.with_secrets", secrets.len(), names)
              .to_string()
          }),
          ..want
        });
      }
      Need::Input { command, text, close } => wants.push(Want {
        explained: said.explains(words, command),
        ..typed(words, command, text, *close)
      }),
      Need::Terminal { typed } => {
        let types = |about: About| want(words, "approvals.type_in_terminal", about, &[]);
        wants.push(match typed {
          Part::Whole(typed) => types(About::Pressed(typed.clone())),
          Part::LeftOut { bytes } => types(About::Words(words.t("approvals.a_text").to_string())).without(*bytes),
        });
      }
      Need::Search { query, with } => {
        let with = with.as_ref();
        let with = with.map(|account| words.t_args("approvals.with_account", [("account", account)]));
        wants.push(code(words, "approvals.search_web", query).beside(with));
      }
      Need::Message {
        title,
        text,
        may_do_more,
        ..
      } => {
        let now = reader.as_ref().and_then(|reader| reader.title.as_ref());
        let about = About::MessageTo {
          to: format!("@{}", title_or_new(words, now.unwrap_or(title))),
          leads: reader.as_ref().is_some_and(|reader| reader.leads),
          words: text.clone(),
          warns: may_do_more.map(|mode| {
            words
              .t_args("approvals.may_do_more", [("mode", words.mode(mode))])
              .to_string()
          }),
        };
        wants.push(want(words, "approvals.write_to", about, &[]));
      }
      Need::Page { url } => wants.push(code(words, "approvals.read", url.as_str())),
      Need::Open { url, script } => {
        let text = match script {
          Part::Whole(script) => Some(script.clone()),
          Part::LeftOut { .. } => None,
        };
        let sent = text.map(|text| Listed {
          name: words.t("approvals.script").to_string(),
          text,
          mark: None,
        });
        let about = About::ToolWith {
          tool: url.as_str().to_owned(),
          sent: sent.into_iter().collect(),
        };
        let open = want(words, "approvals.open", about, &[]);
        wants.push(match script {
          Part::Whole(_) => open,
          Part::LeftOut { bytes } => open.without(*bytes),
        });
      }
      Need::ServerTool {
        server,
        tool,
        arguments,
      } => {
        let name = format!("{server} {tool}");
        wants.push(match arguments {
          Part::Whole(arguments) => want(words, "approvals.use", used(words, name, arguments), &[]),
          Part::LeftOut { bytes } => code(words, "approvals.use", &name).without(*bytes),
        });
      }
      Need::ServerResource { server, uri } => wants.push(match uri {
        Some(uri) => want(
          words,
          "approvals.read_from",
          About::Code(uri.clone()),
          &[("server", server.as_str())],
        ),
        None => {
          let all = words.t_args("approvals.resources", [("server", server)]);
          want(words, "approvals.list_resources", About::Words(all.to_string()), &[])
        }
      }),
      Need::App {
        name,
        maker,
        file,
        far_reaching,
        script,
      } => {
        let by = Some(
          maker
            .clone()
            .unwrap_or_else(|| words.t("approvals.maker_unknown").to_string()),
        );
        let file = maker.is_none().then(|| file.clone());
        let warning = far_reaching.map(|far| {
          words
            .t(match far {
              FarReaching::Browser => "approvals.far.browser",
              FarReaching::Editor => "approvals.far.editor",
              FarReaching::Explorer => "approvals.far.explorer",
              FarReaching::Settings => "approvals.far.settings",
            })
            .to_string()
        });
        let note = far_reaching
          .is_none()
          .then(|| words.t("approvals.app_note").to_string());
        let (script, left_out) = match script {
          Part::Whole(text) if !text.trim().is_empty() => (Some(text.clone()), None),
          Part::Whole(_) => (None, None),
          Part::LeftOut { bytes } => (None, Some(*bytes)),
        };
        let about = About::Program {
          name: name.clone(),
          by,
          file,
          warning,
          note,
          script,
        };
        let mut want = want(words, "approvals.use", about, &[]);
        if let Some(bytes) = left_out {
          want = want.without(bytes);
        }
        wants.push(want);
      }
      Need::MouseAndKeyboard { .. } => {
        let name = words.t("approvals.mouse_and_keyboard");
        let note = words.t("approvals.mouse_note");
        let about = About::Program {
          name: name.to_string(),
          by: None,
          file: None,
          warning: None,
          note: Some(note.to_string()),
          script: None,
        };
        wants.push(want(words, "approvals.use", about, &[]));
      }
      Need::Later { message, times } => {
        let (now, zone) = (clock.by_the_minute(), clock.zone());
        let (key, values) = words.goes_on(times, now, &zone);
        let values: Vec<_> = values.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let end = words.planned_end(times, now, &zone);
        let about = About::Message {
          words: message.clone(),
          end: end.map(|end| words.t_args("approvals.later_end", [("end", end)]).to_string()),
        };
        wants.push(want(words, key, about, &values));
      }
      Need::DeleteWorktree(look) => {
        wants.push(want(
          words,
          "approvals.delete_worktree.wants",
          lost_with(words, look),
          &[],
        ));
      }
    }
  }
  wants
}

fn lost_with(words: &Words, look: &Look) -> About {
  let branch = name(&look.worktree, Some(look)).to_string();
  let Stand::There(contents) = &look.stand else {
    return About::Worktree {
      branch,
      unseen: Some(words.t("approvals.delete_worktree.unseen").to_string()),
      lost: Vec::new(),
      stays: None,
    };
  };
  let files = |id: &str, why, names: &Names| {
    let files = names.first.iter().map(|path| LostFile {
      branch: None,
      path: path.as_str().into(),
    });
    (names.count > 0).then(|| LostFiles {
      id: id.into(),
      why,
      files: files.collect(),
      count: whole(names.count),
    })
  };
  let lost = [
    files("approval-lost-file", Why::NotCommitted, &contents.uncommitted),
    files("approval-ignored-file", Why::Ignored, &contents.ignored),
  ];
  About::Worktree {
    branch,
    unseen: None,
    lost: lost.into_iter().flatten().collect(),
    stays: commits_stay(words, contents.unmerged, contents.branch.is_some()).map(|stays| stays.to_string()),
  }
}

pub fn offers(words: &Words, approval: &Approval) -> Vec<Offer> {
  let offers = approval.offers.iter().map(|offered| {
    let says = match offered {
      Offered::Command(_) => words.t("approvals.offer.command"),
      Offered::File(_) => words.t("approvals.offer.file"),
      Offered::Tool(tool) => match &**tool {
        "edit_file" => words.t("approvals.offer.edits"),
        "write_file" => words.t("approvals.offer.whole_files"),
        "apply_patch" => words.t("approvals.offer.patches"),
        "web_search" => words.t("approvals.offer.web_searches"),
        _ => words.t_args("approvals.offer.tool", [("tool", tool)]),
      },
      Offered::ServerTool { tool, .. } => words.t_args("approvals.offer.tool", [("tool", tool)]),
      Offered::Server(server) => words.t_args("approvals.offer.server", [("server", server)]),
      Offered::WithItsAnswer => words.t("approvals.offer.with_its_answer"),
      Offered::AllBetween => words.t("approvals.offer.all_between"),
      Offered::Site(_) => words.t("approvals.offer.site"),
      Offered::Folder(_) => words.t("approvals.offer.folder"),
      Offered::Secrets(secrets) => words.t_count("approvals.offer.secrets", secrets.len()),
    };
    let detail = match offered {
      Offered::Folder(folder) => Some(last_name(folder)),
      Offered::Secrets(secrets) => Some(secrets.join(", ")),
      _ => None,
    };
    let note = match offered {
      Offered::Command(_) => Some("approvals.offer.not_sandboxed"),
      Offered::Secrets(_) => Some("approvals.offer.other_secrets_ask"),
      Offered::Tool(tool) => match &**tool {
        "edit_file" | "write_file" => Some("approvals.offer.still_asks"),
        "apply_patch" => Some("approvals.offer.patches_still_ask"),
        _ => None,
      },
      _ => None,
    };
    Offer {
      says: says.to_string(),
      detail,
      note: note.map(|key| words.t(key).to_string()),
    }
  });
  offers.collect()
}

const USUAL_SHELLS: [&str; 3] = ["", "PowerShell", "zsh"];

/// `about` stands at the place of the text that `others` say nothing of.
fn want(words: &Words, key: &str, about: About, others: &[(&str, &str)]) -> Want {
  let (mut verb, mut beside, mut is_beside) = (String::new(), String::new(), false);
  for piece in words.t_parts(key) {
    let says = match &piece {
      Piece::Text(text) => text.as_str(),
      Piece::Place(name) => match others.iter().find(|(other, _)| other == name) {
        Some((_, says)) => says,
        None => {
          is_beside = true;
          continue;
        }
      },
    };
    let side = if is_beside { &mut beside } else { &mut verb };
    side.push_str(says);
  }
  let beside = beside.trim();
  Want {
    verb: verb.trim().to_owned(),
    about,
    explained: None,
    beside: (!beside.is_empty()).then(|| beside.to_owned()).into_iter().collect(),
    below: None,
    lines: None,
    left_out_bytes: None,
  }
}

fn code(words: &Words, key: &str, code: &str) -> Want {
  want(words, key, About::Code(code.to_owned()), &[])
}

trait With: Sized {
  fn beside(self, says: impl IntoIterator<Item = Arc<str>>) -> Self;
  fn without(self, bytes: u64) -> Self;
}

impl With for Want {
  fn beside(mut self, says: impl IntoIterator<Item = Arc<str>>) -> Self {
    self.beside.extend(says.into_iter().map(|says| says.to_string()));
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

fn because(words: &Words, special: &Special, path: &str) -> Arc<str> {
  match special {
    Special::Keys => words.t("approvals.because.keys"),
    Special::Runs(name) if last_name(path).eq_ignore_ascii_case(&name_read_back(name)) => {
      words.t("approvals.because.runs")
    }
    Special::Runs(name) => words.t_args("approvals.because.runs_from", [("folder", name)]),
    Special::Repository(folder) if folder == "." => words.t("approvals.because.git_project"),
    Special::Repository(folder) => words.t_args("approvals.because.git_folder", [("folder", folder)]),
  }
}

fn typed(words: &Words, command: &str, text: &Part<String>, close: bool) -> Want {
  let types = |about: About| want(words, "approvals.type", about, &[("command", command)]);
  let want = match text {
    Part::Whole(text) if text.is_empty() && close => return code(words, "approvals.close_input", command),
    Part::Whole(text) => types(About::Typed(text.clone())),
    Part::LeftOut { bytes } => types(About::Words(words.t("approvals.a_text").to_string())).without(*bytes),
  };
  want.beside(close.then(|| words.t("approvals.and_close_input")))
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

  fn want(&self, words: &Words, shown: Option<&Proposal>, wants: &mut Vec<Want>) {
    let can_be_compared = self.0.iter().any(File::can_be_compared);
    let about = |says: String| match can_be_compared {
      true => About::Link(says),
      false => About::Words(says),
    };
    let lines = shown.map(|shown| shown.lines);
    let cut = shown.filter(|shown| shown.cut).map(|_| words.t("approvals.cut"));
    if let [file] = &*self.0 {
      let why = file.why(words);
      let about = match can_be_compared {
        true if why.is_empty() => About::Link(last_name(file.path)),
        true => About::Link(file.path.to_owned()),
        false => About::Code(file.path.to_owned()),
      };
      let mut want = want(words, file.change().key(), about, &[]).beside(why).beside(cut);
      (want.lines, want.left_out_bytes) = (lines, file.bytes_left_out());
      wants.push(want);
      return;
    }
    let first = self.0.first().map_or(Change::Edits, File::change);
    let change = if self.0.iter().all(|file| file.change() == first) {
      first
    } else {
      Change::Edits
    };
    let files = about(words.t_count("approvals.files", self.0.len()).to_string());
    let mut all = want(words, change.key_of_many(), files, &[]).beside(cut);
    all.lines = lines;
    wants.push(all);
    for file in &self.0 {
      let (why, left_out) = (file.why(words), file.bytes_left_out());
      if !why.is_empty() || left_out.is_some() {
        let mut among = code(words, "approvals.among_them", file.path).beside(why);
        among.left_out_bytes = left_out;
        wants.push(among);
      }
    }
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
  Writes,
  Edits,
  Deletes,
}

impl Change {
  fn key(self) -> &'static str {
    match self {
      Self::Writes => "approvals.write",
      Self::Edits => "approvals.edit",
      Self::Deletes => "approvals.delete",
    }
  }

  fn key_of_many(self) -> &'static str {
    match self {
      Self::Writes => "approvals.write_files",
      Self::Edits => "approvals.edit_files",
      Self::Deletes => "approvals.delete_files",
    }
  }
}

impl File<'_> {
  fn change(&self) -> Change {
    match self.change {
      Some(FileChange {
        before: None,
        after: Some(_),
        ..
      }) => Change::Writes,
      Some(FileChange {
        before: Some(_),
        after: None,
        ..
      }) => Change::Deletes,
      _ => Change::Edits,
    }
  }

  fn can_be_compared(&self) -> bool {
    self.change.is_some_and(|change| bytes_left_out(change).is_none())
  }

  fn bytes_left_out(&self) -> Option<u64> {
    self.change.and_then(bytes_left_out)
  }

  fn why(&self, words: &Words) -> Vec<Arc<str>> {
    let outside = self.outside.then(|| words.t("approvals.because.outside"));
    let special = self.special.map(|special| because(words, special, self.path));
    let sizes = self.change.and_then(|change| match (&change.before, &change.after) {
      (Some(Part::LeftOut { bytes: before }), Some(Part::LeftOut { bytes: after })) => {
        let sizes = [("before", words.size(*before)), ("after", words.size(*after))];
        Some(words.t_args("approvals.sizes", sizes))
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

const LONG: usize = 60;

fn used(words: &Words, tool: String, arguments: &Value) -> About {
  let sent = match arguments {
    Value::Null => Vec::new(),
    Value::Object(fields) => fields.iter().map(|(name, value)| listed(words, name, value)).collect(),
    other => vec![Listed {
      name: String::new(),
      text: data(other),
      mark: None,
    }],
  };
  About::ToolWith { tool, sent }
}

fn listed(words: &Words, name: &str, value: &Value) -> Listed {
  let (text, mark) = match value {
    Value::String(text) if has_lines(text) && reads_as_data(text) => {
      (text.clone(), Some(words.t("approvals.as_text").to_string()))
    }
    Value::String(text) if has_lines(text) || is_plain(text) => (text.clone(), None),
    _ => (data(value), None),
  };
  Listed {
    name: name_of(name),
    text,
    mark,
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
