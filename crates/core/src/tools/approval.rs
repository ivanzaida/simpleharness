use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use simpleharness_link::approval as shown;
pub use simpleharness_link::approval::Mode;
use simpleharness_link::chat::ChatId;
use simpleharness_link::later::Times;
use simpleharness_link::server::ServerPlace;
use simpleharness_link::terminal::TerminalId;
use simpleharness_link::visible::{name_written_out, written_out};
use simpleharness_link::wire::LONGEST;
use simpleharness_link::worktree::{Look, Stand};
use tokio::sync::watch;
use url::Url;

use super::ToolCall;
use super::change::FileChange;
use super::commands::shown_line;
use super::log::Decided;
use super::path::{Place, Together, Workspace, is_no_more_than_a_folder, plain, shortened};
use super::plan_first;
use crate::hands::{App, Program};
use crate::hidden::Hidden;
use crate::question::{Questions, Who};
use crate::scripts::uses::{Named, Uses};
use crate::secrets;
use crate::terminal::keys::Strokes;
use crate::times::millis;
use crate::tools::computer::is_same_program;

const MOST_SHOWN: usize = LONGEST / 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Need {
  Read(Place),
  Change(Place),
  Command {
    command: String,
    shell: String,
    folder: PathBuf,
    background: bool,
  },
  /// Without a shell, and only of a command in JavaScript.
  Program {
    words: Vec<String>,
    shown: String,
    folder: Place,
    background: bool,
  },
  /// For the command beside it. It is asked for in every mode, until the person has allowed it for the chat.
  Secret(secrets::Named),
  Input {
    command: String,
    text: String,
    close: bool,
  },
  /// With its number, so that a yes holds for no other one that the chat has by then.
  Terminal {
    terminal: TerminalId,
    strokes: Strokes,
  },
  Search {
    query: String,
    with: String,
  },
  Page {
    url: Url,
  },
  Open {
    url: Url,
    script: String,
    within_this_computer: bool,
  },
  ServerTool {
    server: SetUp,
    tool: String,
    arguments: Value,
  },
  /// Without a `uri` it is the list of all documents.
  ServerResource {
    server: SetUp,
    uri: Option<String>,
  },
  Later {
    message: String,
    times: Times,
  },
  Message {
    to: ChatId,
    title: String,
    text: String,
    /// The mode of that chat, if it may do more than this one. Then each message is asked about, in every mode.
    may_do_more: Option<Mode>,
  },
  App {
    app: App,
    digest: Option<[u8; 32]>,
    far_reaching: Option<shown::FarReaching>,
    script: String,
  },
  MouseAndKeyboard {
    script: String,
  },
  DeleteWorktree(Box<Look>),
}

/// Compared whole: by the name alone, what is allowed for one would hold for whatever is called so later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetUp {
  pub name: String,
  pub place: Arc<ServerPlace>,
}

impl Need {
  pub(super) fn place(&self) -> Option<&Place> {
    match self {
      Self::Read(place) | Self::Change(place) => Some(place),
      _ => None,
    }
  }

  pub(super) fn newly_trusted_is_outside(&mut self, workspace: &Workspace) {
    if let Self::Read(place) | Self::Change(place) | Self::Program { folder: place, .. } = self {
      place.outside |= workspace.is_newly_trusted(place);
    }
  }

  pub(super) fn seen_from(&self, workspace: &Workspace) -> Self {
    match self {
      Self::Read(place) => Self::Read(workspace.sees(place)),
      Self::Change(place) => Self::Change(workspace.sees(place)),
      need => need.clone(),
    }
  }

  /// The question about a search says that another account may take over.
  pub(super) fn is_allowed_with(&self, shown: &Self) -> bool {
    match (self, shown) {
      (Self::Search { query, .. }, Self::Search { query: shown, .. }) => query == shown,
      _ => self == shown,
    }
  }

  pub(crate) fn logged(&self) -> String {
    match self {
      Self::Read(place) | Self::Change(place) => place.shown.clone(),
      Self::Page { url } | Self::Open { url, .. } => url.origin().ascii_serialization(),
      Self::Command { command, .. } | Self::Input { command, .. } => command.clone(),
      Self::Program { shown, .. } => shown.clone(),
      Self::Terminal { .. } => "the terminal of the chat".into(),
      Self::Secret(secret) => format!("the secret {}", secret.name),
      Self::Search { query, .. } => query.clone(),
      Self::ServerTool { server, tool, .. } => format!("{}: {tool}", server.name),
      Self::ServerResource { server, uri } => format!("{}: {}", server.name, uri.as_deref().unwrap_or("all")),
      Self::Later { message, .. } => message.clone(),
      Self::Message { to, title, .. } => format!("chat {to}: {title}"),
      Self::App { app, .. } => match &app.program {
        Program::File(program) | Program::AppId(program) => program.clone(),
      },
      Self::MouseAndKeyboard { .. } => "mouse and keyboard".into(),
      Self::DeleteWorktree(look) => format!("the worktree {}", look.worktree.branch),
    }
  }

  /// Without an offer: of these a yes is not for one call.
  fn granted_by_a_yes(&self) -> Option<Grant> {
    match self {
      Self::App { app, digest, .. } => Some(Grant::App {
        digest: *digest,
        program: app.program.clone(),
        signer: app.signer.clone(),
      }),
      Self::MouseAndKeyboard { .. } => Some(Grant::MouseAndKeyboard),
      _ => None,
    }
  }

  pub(crate) fn path(&self) -> Option<&Path> {
    match self {
      Self::Read(place) | Self::Change(place) | Self::Program { folder: place, .. } => Some(&place.full),
      Self::Command { folder, .. } => Some(folder),
      _ => None,
    }
  }

  fn asks_in_every_mode(&self) -> bool {
    matches!(
      self,
      Self::Secret(_)
        | Self::DeleteWorktree(_)
        | Self::Message {
          may_do_more: Some(_),
          ..
        }
    )
  }

  /// Typing into a command or the terminal is never granted: whoever could type anything would no longer be asked about
  /// anything. Neither is a message for later: each has other words.
  fn grants(&self, tool: &str) -> Vec<Grant> {
    let tool = || Grant::Tool(tool.into());
    match self.clone() {
      Self::Read(place) if place.full.is_dir() => Vec::new(),
      Self::Read(Place { full: path, .. }) => vec![Grant::File { path, change: false }],
      Self::Change(Place { full: path, .. }) => vec![Grant::File { path, change: true }, tool()],
      Self::Command {
        command, shell, folder, ..
      } => vec![Grant::Command { command, shell, folder }],
      Self::Program { .. } | Self::Secret(_) | Self::Input { .. } | Self::Terminal { .. } | Self::Later { .. } => {
        Vec::new()
      }
      Self::App { .. } | Self::MouseAndKeyboard { .. } | Self::DeleteWorktree(_) => Vec::new(),
      Self::Search { .. } => vec![tool()],
      Self::Page { url } | Self::Open { url, .. } => site(&url).map(Grant::Site).into_iter().collect(),
      Self::ServerTool { server, tool, .. } => vec![
        Grant::ServerTool {
          server: server.clone(),
          tool,
        },
        Grant::Server(server),
      ],
      Self::ServerResource { server, .. } => vec![Grant::Server(server)],
      Self::Message { may_do_more: None, .. } => vec![Grant::WithItsAnswer, Grant::AllBetween],
      Self::Message { .. } => Vec::new(),
    }
  }

  fn special(&self, call: &Together) -> Option<shown::Special> {
    let keys = |place: &Place| place.holds_keys().then_some(shown::Special::Keys);
    match self {
      Self::Read(place) => keys(place),
      Self::Change(place) => match place.runs(call) {
        Some(shown::Special::Runs(name)) => Some(shown::Special::Runs(name_written_out(&name))),
        Some(shown::Special::Repository(folder)) => Some(shown::Special::Repository(name_written_out(&folder))),
        _ => keys(place),
      },
      _ => None,
    }
  }

  /// `None` for a secret: it stands with its command.
  fn shown(
    &self,
    special: Option<shown::Special>,
    works_in: &Path,
    secrets: &[String],
    hidden: &Hidden,
    room: &mut Room,
  ) -> Option<shown::Need> {
    let visible = |text: &str| visible(&hidden.text(text.into()));
    let name_written_out = |name: &str| name_written_out(&hidden.text(name.into()));
    Some(match self {
      Self::Secret(_) => return None,
      Self::Read(place) => shown::Need::Read {
        path: name_written_out(&place.shown),
        outside: place.outside,
        special,
      },
      Self::Change(place) => shown::Need::Change {
        path: name_written_out(&place.shown),
        outside: place.outside,
        special,
      },
      Self::Command {
        command,
        shell,
        folder,
        background,
      } => shown::Need::Command {
        command: visible(command),
        shell: visible(shell),
        folder: name_written_out(&plain(folder)),
        is_own_folder: folder == works_in,
        background: *background,
        secrets: secrets.to_vec(),
      },
      Self::Program {
        words,
        folder,
        background,
        ..
      } => shown::Need::Command {
        command: visible(&shown_line(words, hidden)),
        shell: String::new(),
        folder: name_written_out(&plain(&folder.full)),
        is_own_folder: folder.full == works_in,
        background: *background,
        secrets: secrets.to_vec(),
      },
      Self::Input { command, text, close } => shown::Need::Input {
        command: visible(command),
        text: room.part(visible(text), text.len()),
        close: *close,
      },
      Self::Terminal { strokes, .. } => shown::Need::Terminal {
        typed: room.part(typed_visible(strokes, hidden), strokes.text.len()),
      },
      Self::Search { query, with } => shown::Need::Search {
        query: visible(query),
        with: Some(visible(with)),
      },
      // An address has only ASCII in it.
      Self::Page { url } => shown::Need::Page { url: url.clone() },
      Self::Open { url, script, .. } => shown::Need::Open {
        url: url.clone(),
        script: room.part(visible(script), script.len()),
      },
      Self::ServerTool {
        server,
        tool,
        arguments,
      } => shown::Need::ServerTool {
        server: visible(&server.name),
        tool: visible(tool),
        arguments: room.part(all_visible(arguments, hidden), arguments.to_string().len()),
      },
      Self::ServerResource { server, uri } => shown::Need::ServerResource {
        server: visible(&server.name),
        uri: uri.as_deref().map(visible),
      },
      Self::Later { message, times } => shown::Need::Later {
        message: visible(message),
        times: times.clone(),
      },
      Self::Message {
        to,
        title,
        text,
        may_do_more,
      } => shown::Need::Message {
        to: *to,
        title: visible(title),
        text: visible(text),
        may_do_more: *may_do_more,
      },
      Self::App {
        app,
        far_reaching,
        script,
        ..
      } => shown::Need::App {
        name: name_of(app, hidden),
        maker: app.signer.as_deref().map(on_one_line),
        file: match &app.program {
          Program::File(path) => name_written_out(&plain(Path::new(path))),
          Program::AppId(id) => name_written_out(id),
        },
        far_reaching: *far_reaching,
        script: room.part(visible(script), script.len()),
      },
      Self::MouseAndKeyboard { script } => shown::Need::MouseAndKeyboard {
        script: room.part(visible(script), script.len()),
      },
      Self::DeleteWorktree(look) => shown::Need::DeleteWorktree(Box::new(without_secrets(look, hidden))),
    })
  }
}

fn without_secrets(look: &Look, hidden: &Hidden) -> Look {
  let mut look = look.clone();
  if let Stand::There(contents) = &mut look.stand {
    for names in [&mut contents.uncommitted, &mut contents.ignored] {
      for name in &mut names.first {
        *name = hidden.text(std::mem::take(name));
      }
    }
  }
  look
}

/// It gives itself its name, and could begin a line of ours with it.
pub(crate) fn name_of(app: &App, hidden: &Hidden) -> String {
  on_one_line(&hidden.text(app.name.clone()))
}

pub(crate) fn on_one_line(name: &str) -> String {
  let words: Vec<_> = name.split_whitespace().collect();
  name_written_out(&shortened(&words.join(" ")))
}

struct Looked<'a> {
  need: &'a Need,
  special: Option<shown::Special>,
}

impl Looked<'_> {
  fn asks(&self, mode: Mode) -> bool {
    match (mode, self.need) {
      (_, need) if need.asks_in_every_mode() => true,
      (Mode::Autopilot, _) => false,
      (_, Need::Read(place)) => place.outside || self.special.is_some(),
      // To write a file with keys is no more than to write any other.
      (
        Mode::Write,
        Need::Open {
          within_this_computer, ..
        },
      ) => !within_this_computer,
      (Mode::Write, Need::Change(place)) => place.outside || !matches!(self.special, None | Some(shown::Special::Keys)),
      _ => true,
    }
  }

  /// The person has said yes to what the manifest names, and this need is in there. What the question then has left open is asked
  /// in every mode, for that yes was not about it.
  fn asks_of_script(&self, mode: Mode, uses: &Uses) -> bool {
    match self.need {
      Need::Read(place) => place.outside || self.special.is_some(),
      Need::Change(place) => mode == Mode::Read || place.outside || self.special.is_some(),
      Need::Program { words, folder, .. } => {
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        mode == Mode::Read || folder.outside || matches!(uses.may_run(&words), Named::Not | Named::ButNotSo)
      }
      Need::Secret(secret) => !uses.may_use(&secret.name),
      _ => true,
    }
  }
}

/// All at once: what one file brings into a folder can make it a repository, and then git runs what another one says.
fn look_at(needs: &[Need]) -> Vec<Looked<'_>> {
  let changed = needs.iter().filter_map(|need| match need {
    Need::Change(place) => Some(Together::capital(&place.full)),
    _ => None,
  });
  let changed: Vec<_> = changed.collect();
  let call = Together::of(&changed);
  let looked = needs.iter().map(|need| Looked {
    special: need.special(&call),
    need,
  });
  looked.collect()
}

fn typed_visible(strokes: &Strokes, hidden: &Hidden) -> Vec<shown::Typed> {
  let typed = strokes.shown(&hidden.places_in(&strokes.text)).into_iter();
  let typed = typed.map(|typed| match typed {
    shown::Typed::Text(text) => shown::Typed::Text(visible(&text)),
    key => key,
  });
  typed.collect()
}

fn visible(text: &str) -> String {
  written_out(text).into_owned()
}

fn all_visible(value: &Value, hidden: &Hidden) -> Value {
  let mut value = value.clone();
  hidden.json(&mut value);
  each_visible(&value)
}

fn each_visible(value: &Value) -> Value {
  match value {
    Value::String(text) => visible(text).into(),
    Value::Array(items) => items.iter().map(each_visible).collect(),
    // Of two names that become the same one would be lost.
    Value::Object(fields) => {
      let fields = fields
        .iter()
        .map(|(field, value)| (name_written_out(field), each_visible(value)));
      Value::Object(fields.collect())
    }
    other => other.clone(),
  }
}

#[derive(Clone, Debug)]
pub struct Request {
  pub call: ToolCall,
  pub needs: Vec<Need>,
  special: Vec<Option<shown::Special>>,
  pub changes: Arc<Vec<FileChange>>,
  pub offers: Vec<Grant>,
  /// Keys-holding files named by the call, so a retry after the decision still leaves them out of the log.
  pub keys: BTreeSet<String>,
  works_in: PathBuf,
  hidden: Hidden,
}

impl Request {
  /// It looks at the disk, so it may block.
  pub fn new(
    call: ToolCall,
    needs: Vec<Need>,
    changes: Arc<Vec<FileChange>>,
    offers: Vec<Grant>,
    works_in: &Path,
  ) -> Self {
    Self {
      works_in: works_in.to_owned(),
      special: look_at(&needs).into_iter().map(|looked| looked.special).collect(),
      call,
      needs,
      changes,
      offers,
      keys: BTreeSet::new(),
      hidden: Hidden::default(),
    }
  }

  /// The question is saved with the chat, and so are the texts of the files in it.
  pub fn with_hidden(mut self, hidden: Hidden) -> Self {
    self.hidden = hidden;
    self
  }

  pub fn hides(&mut self, hidden: Hidden) {
    self.hidden = hidden;
  }

  pub fn with_keys(mut self, keys: BTreeSet<String>) -> Self {
    self.keys = keys;
    self
  }

  /// What hides in it is [written out](written_out), but not in the texts of files.
  pub fn shown(&self) -> shown::Approval {
    let mut room = Room(MOST_SHOWN);
    let secrets = self.needs.iter().filter_map(|need| match need {
      Need::Secret(secret) => Some(visible(&secret.name)),
      _ => None,
    });
    let secrets: Vec<_> = secrets.collect();
    let needs = self.needs.iter().zip(&self.special);
    let needs = needs
      .filter_map(|(need, special)| need.shown(special.clone(), &self.works_in, &secrets, &self.hidden, &mut room));
    let needs = needs.collect();
    let changes = self
      .changes
      .iter()
      .map(|change| room.change(change, &self.hidden))
      .collect();
    let arguments = all_visible(&self.call.arguments, &self.hidden);
    // Last, for whatever a call of ours takes is in one of the others already.
    let fits = room.takes(&arguments);
    shown::Approval {
      call: ToolCall {
        // Not written out: by this a window finds the call among the steps of the agent.
        id: self.call.id.clone(),
        tool: visible(&self.call.tool),
        arguments: if fits { arguments } else { Value::Null },
      },
      needs,
      changes,
      offers: self
        .offers
        .iter()
        .filter_map(|offer| offer.shown(&self.hidden))
        .collect(),
    }
  }

  fn granted_by_a_yes(&self) -> Option<Grant> {
    match &self.needs[..] {
      [need] => need.granted_by_a_yes(),
      _ => None,
    }
  }

  pub fn decided(&self, decision: shown::Decision) -> Option<Decision> {
    Some(match decision {
      shown::Decision::Allow { offer: None } => Decision::Allow { grant: None },
      shown::Decision::Allow { offer: Some(offer) } => Decision::Allow {
        grant: Some(self.offers.get(offer)?.clone()),
      },
      shown::Decision::Deny { why } => Decision::Deny { why },
    })
  }
}

/// In bytes as they are sent: the escapes in a text of JSON can make it six times as long.
struct Room(usize);

impl Room {
  fn takes(&mut self, what: &impl Serialize) -> bool {
    let mut rest = Self(self.0);
    let fits = serde_json::to_writer(&mut rest, what).is_ok();
    if fits {
      *self = rest;
    }
    fits
  }

  fn part<T: Serialize>(&mut self, what: T, size: usize) -> shown::Part<T> {
    match self.takes(&what) {
      true => shown::Part::Whole(what),
      false => shown::Part::LeftOut { bytes: size as u64 },
    }
  }

  fn change(&mut self, change: &FileChange, hidden: &Hidden) -> shown::FileChange {
    let unread = (change.before.is_none() && change.place.outside)
      .then(|| {
        std::fs::metadata(&change.place.full)
          .ok()
          .filter(|found| !found.is_dir())
      })
      .flatten()
      .map(|found| found.len());
    let sides =
      [&change.before, &change.after].map(|side| side.as_ref().map(|text| hidden.text(text.whole.to_string())));
    let fits = self.takes(&sides);
    let [before, after] = sides.map(|side| {
      side.map(|text| match fits {
        true => shown::Part::Whole(text),
        false => shown::Part::LeftOut {
          bytes: text.len() as u64,
        },
      })
    });
    let before = match (before, unread) {
      (None, Some(bytes)) => Some(shown::Part::LeftOut { bytes }),
      (before, _) => before,
    };
    shown::FileChange {
      path: name_written_out(&hidden.text(change.place.shown.clone())),
      before,
      after,
    }
  }
}

impl io::Write for Room {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.0 = self.0.checked_sub(bytes.len()).ok_or(io::ErrorKind::FileTooLarge)?;
    Ok(bytes.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
  Allow { grant: Option<Grant> },
  Deny { why: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grant {
  Command {
    command: String,
    shell: String,
    folder: PathBuf,
  },
  File {
    path: PathBuf,
    change: bool,
  },
  Tool(String),
  ServerTool {
    server: SetUp,
    tool: String,
  },
  Server(SetUp),
  /// With the port, `example.com:443`.
  Site(String),
  Folder(PathBuf),
  Secrets(Vec<secrets::Named>),
  /// This one and the next are kept by whoever writes the message, for they hold for the other chat as well.
  WithItsAnswer,
  AllBetween,
  App {
    digest: Option<[u8; 32]>,
    program: Program,
    signer: Option<String>,
  },
  MouseAndKeyboard,
}

impl Grant {
  fn is_of_programs(&self) -> bool {
    matches!(self, Self::App { .. } | Self::MouseAndKeyboard)
  }

  /// A folder never does by itself: once it is trusted, what is in it is no longer outside.
  fn covers(&self, called: &str, looked: &Looked) -> bool {
    match (self, looked.need) {
      (
        Self::Command { command, shell, folder },
        Need::Command {
          command: wanted,
          shell: its_shell,
          folder: its_folder,
          ..
        },
      ) => command == wanted && shell == its_shell && folder == its_folder,
      (Self::File { path, .. }, Need::Read(place)) => *path == place.full,
      (Self::File { path, change }, Need::Change(place)) => *change && *path == place.full,
      (Self::Tool(tool), Need::Change(place)) => tool == called && !place.outside && looked.special.is_none(),
      (Self::Tool(tool), Need::Search { .. }) => tool == called,
      (
        Self::ServerTool { server, tool },
        Need::ServerTool {
          server: its_server,
          tool: wanted,
          ..
        },
      ) => server == its_server && tool == wanted,
      (Self::Server(allowed), Need::ServerTool { server, .. } | Need::ServerResource { server, .. }) => {
        allowed == server
      }
      (Self::Secrets(allowed), Need::Secret(secret)) => allowed.iter().any(|allowed| allowed.id == secret.id),
      (Self::WithItsAnswer | Self::AllBetween, Need::Message { may_do_more: None, .. }) => true,
      (Self::Site(allowed), Need::Page { url } | Need::Open { url, .. }) => site(url).as_ref() == Some(allowed),
      (
        Self::App {
          program,
          signer,
          digest,
        },
        Need::App {
          app, digest: current, ..
        },
      ) => digest == current && *signer == app.signer && is_same_program(program, &app.program),
      (Self::MouseAndKeyboard, Need::MouseAndKeyboard { .. }) => true,
      _ => false,
    }
  }

  /// `None` if it is never offered.
  fn shown(&self, hidden: &Hidden) -> Option<shown::Offer> {
    let visible = |text: &str| visible(&hidden.text(text.into()));
    let name_written_out = |name: &str| name_written_out(&hidden.text(name.into()));
    Some(match self {
      Self::Command { command, .. } => shown::Offer::Command(visible(command)),
      Self::File { path, .. } => shown::Offer::File(name_written_out(&plain(path))),
      Self::Tool(tool) => shown::Offer::Tool(visible(tool)),
      Self::ServerTool { server, tool } => shown::Offer::ServerTool {
        server: visible(&server.name),
        tool: visible(tool),
      },
      Self::Server(server) => shown::Offer::Server(visible(&server.name)),
      Self::Site(site) => shown::Offer::Site(site.strip_suffix(":443").unwrap_or(site).into()),
      Self::Folder(folder) => shown::Offer::Folder(name_written_out(&plain(folder))),
      Self::Secrets(secrets) => shown::Offer::Secrets(
        secrets
          .iter()
          .map(|secret| written_out(&secret.name).into_owned())
          .collect(),
      ),
      Self::WithItsAnswer => shown::Offer::WithItsAnswer,
      Self::AllBetween => shown::Offer::AllBetween,
      Self::App { .. } | Self::MouseAndKeyboard => return None,
    })
  }
}

fn site(url: &Url) -> Option<String> {
  Some(format!("{}:{}", url.host_str()?, url.port_or_known_default()?))
}

fn offers(workspace: &Workspace, tool: &str, asking: &[&Looked]) -> Vec<Grant> {
  let mut offers = Vec::new();
  let secrets = asking.iter().filter_map(|looked| match looked.need {
    Need::Secret(secret) => Some(secret.clone()),
    _ => None,
  });
  let secrets: Vec<_> = secrets.collect();
  if !secrets.is_empty() {
    offers.push(Grant::Secrets(secrets));
  }
  for grant in asking.iter().flat_map(|looked| looked.need.grants(tool)) {
    if !offers.contains(&grant) && asking.iter().all(|looked| grant.covers(tool, looked)) {
      offers.push(grant);
    }
  }
  let places = asking.iter().filter_map(|looked| looked.need.place());
  let outside: Vec<_> = places.filter(|place| place.outside).collect();
  let mut folders = outside.iter().filter_map(|place| match place.full.is_dir() {
    true => Some(place.full.as_path()),
    false => place.full.parent(),
  });
  let folder = folders.find(|folder| outside.iter().all(|place| place.full.starts_with(folder)));
  // The runner's own data stays outside whatever is trusted.
  let is_data = outside.iter().any(|place| workspace.is_data(&place.full));
  if let Some(folder) = folder.filter(|folder| !is_data && is_no_more_than_a_folder(folder)) {
    offers.push(Grant::Folder(folder.into()));
  }
  offers
}

/// A folder is not in here but in the [`Workspace`].
#[derive(Clone)]
pub struct Kept {
  grant: Grant,
  asked_in: PathBuf,
  was_asked_beside: bool,
  /// In milliseconds since 1970, as an entry of the chat has it.
  given_at: u64,
}

impl Kept {
  /// In the worktree of a helper, and in one that the chat has made, a yes holds at the same place, or the person would be asked for
  /// each of them. It does not lead back from there into the folder of the chat: they have said it about a copy.
  fn covers(&self, called: &str, looked: &Looked, workspace: &Workspace) -> bool {
    let leads_back = self.was_asked_beside && !workspace.is_beside();
    let here = |folder: &Path| Some(workspace.root().join(folder.strip_prefix(&self.asked_in).ok()?));
    match &self.grant {
      Grant::Tool(_) if leads_back && matches!(looked.need, Need::Change(_)) => false,
      Grant::Command { command, shell, folder } if !leads_back && let Some(folder) = here(folder) => {
        let (command, shell) = (command.clone(), shell.clone());
        self.grant.covers(called, looked)
          || Grant::Command { command, shell, folder }.covers(called, looked)
          || self.covers_in_made(looked, workspace)
      }
      grant => grant.covers(called, looked),
    }
  }

  fn covers_in_made(&self, looked: &Looked, workspace: &Workspace) -> bool {
    let Need::Command {
      command, shell, folder, ..
    } = looked.need
    else {
      return false;
    };
    let as_in_the_root = workspace.as_in_the_root(folder);
    as_in_the_root.is_some_and(|folder| {
      let (command, shell) = (command.clone(), shell.clone());
      self.grant == Grant::Command { command, shell, folder }
    })
  }
}

pub struct Approval {
  mode: Mutex<Mode>,
  wants_plan: AtomicBool,
  grants: watch::Sender<Vec<Kept>>,
  questions: Questions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
  Runs(Decided),
  Asks(Vec<Grant>),
  Refuses(&'static str),
}

#[derive(Debug, thiserror::Error)]
pub enum NotAllowed {
  #[error("{0}")]
  Denied(String),
  #[error("{0}")]
  Rule(&'static str),
  #[error("{0}")]
  Failed(String),
}

impl Approval {
  pub fn new(mode: Mode, questions: Questions) -> Self {
    Self {
      mode: Mutex::new(mode),
      wants_plan: AtomicBool::new(false),
      grants: watch::Sender::default(),
      questions,
    }
  }

  pub fn mode(&self) -> Mode {
    *self.mode.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// A call that is already asking goes on asking.
  pub fn set_mode(&self, mode: Mode) {
    *self.mode.lock().unwrap_or_else(PoisonError::into_inner) = mode;
  }

  pub(crate) fn wants_plan(&self) -> bool {
    self.wants_plan.load(Ordering::SeqCst)
  }

  /// The mode stays as it is, and counts again after that.
  pub fn set_wants_plan(&self, wants: bool) {
    self.wants_plan.store(wants, Ordering::SeqCst);
  }

  /// It looks at the disk, so it may block.
  pub fn verdict(&self, workspace: &Workspace, call: &ToolCall, needs: &[Need]) -> Verdict {
    self.verdict_in(self.mode(), workspace, call, needs)
  }

  pub(crate) fn verdict_in(&self, mode: Mode, workspace: &Workspace, call: &ToolCall, needs: &[Need]) -> Verdict {
    if self.wants_plan() && !plan_first::only_reads(call, needs) {
      return Verdict::Refuses(plan_first::REFUSED);
    }
    if mode == Mode::Autopilot && !needs.iter().any(Need::asks_in_every_mode) {
      return Verdict::Runs(Decided::Mode(mode));
    }
    let looked = look_at(needs);
    let asking: Vec<_> = looked.iter().filter(|looked| looked.asks(mode)).collect();
    let mut open = asking.clone();
    let grants = self.grants.borrow().clone();
    open.retain(|looked| !grants.iter().any(|grant| grant.covers(&call.tool, looked, workspace)));
    if !open.is_empty() {
      return Verdict::Asks(offers(workspace, &call.tool, &open));
    }
    let in_new_folder = |need: &Need| need.place().is_some_and(|place| workspace.is_newly_trusted(place));
    let earlier = !asking.is_empty() || needs.iter().any(in_new_folder);
    Verdict::Runs(if earlier { Decided::Earlier } else { Decided::Mode(mode) })
  }

  /// A question that is there already stays when somebody changes only the mode.
  pub(super) fn is_granted(&self, workspace: &Workspace, call: &ToolCall, needs: &[Need]) -> bool {
    let asks = self.mode() != Mode::Autopilot || needs.iter().any(Need::asks_in_every_mode);
    asks && matches!(self.verdict(workspace, call, needs), Verdict::Runs(_))
  }

  pub(super) fn granting(&self) -> watch::Receiver<Vec<Kept>> {
    self.grants.subscribe()
  }

  /// Nothing that was allowed to an agent in this chat holds for a command, and a yes is always for one call. It looks at the disk,
  /// so it may block.
  pub fn verdict_of_script(&self, call: &ToolCall, needs: &[Need], uses: &Uses) -> Verdict {
    if self.wants_plan() && !plan_first::only_reads(call, needs) {
      return Verdict::Refuses(plan_first::REFUSED_FOR_A_SCRIPT);
    }
    let mode = self.mode();
    match look_at(needs).iter().any(|looked| looked.asks_of_script(mode, uses)) {
      true => Verdict::Asks(Vec::new()),
      false => Verdict::Runs(Decided::Earlier),
    }
  }

  pub(super) fn verdict_of_called_script(&self, call: &ToolCall, needs: &[Need], uses: &Uses) -> Verdict {
    let verdict = self.verdict_of_script(call, needs, uses);
    if matches!(verdict, Verdict::Refuses(_)) {
      return verdict;
    }
    let grants = self.grants.borrow();
    let looked = look_at(needs);
    let secrets = looked.iter().filter_map(|looked| match looked.need {
      Need::Secret(secret) if !grants.iter().any(|kept| kept.grant.covers(&call.tool, looked)) => Some(secret.clone()),
      _ => None,
    });
    let secrets: Vec<_> = secrets.collect();
    match secrets.is_empty() {
      true => verdict,
      false => Verdict::Asks(vec![Grant::Secrets(secrets)]),
    }
  }

  /// What else they allow with it comes back, and does not hold before the caller keeps it.
  pub async fn ask(&self, who: &Who, request: &Request) -> Result<Option<Grant>, NotAllowed> {
    match self.questions.approve(who, request.clone()).await {
      Some(Decision::Allow { grant }) => {
        let picked = grant.filter(|grant| request.offers.contains(grant));
        Ok(picked.or_else(|| request.granted_by_a_yes()))
      }
      Some(Decision::Deny { why: Some(why) }) => {
        Err(NotAllowed::Denied(format!("The user said no to this call: {why}")))
      }
      Some(Decision::Deny { why: None }) | None => Err(NotAllowed::Denied(
        "The user said no to this call. Do not try the same in another way; ask them how to go on.".into(),
      )),
    }
  }

  pub(super) fn keep(&self, grant: Grant, workspace: &Workspace) {
    let kept = Kept {
      grant,
      asked_in: workspace.root().to_owned(),
      was_asked_beside: workspace.is_beside(),
      given_at: millis(Timestamp::now()),
    };
    self.grants.send_modify(|grants| grants.push(kept));
  }

  /// Once somebody has gone back in the chat to before the yes.
  pub(crate) fn forget_programs_allowed_since(&self, at: u64) {
    self
      .grants
      .send_modify(|grants| grants.retain(|kept| !kept.grant.is_of_programs() || kept.given_at < at));
  }
}
