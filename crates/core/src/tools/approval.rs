//! Which calls run by themselves and which ones the person is asked about.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use simpleharness_link::approval as shown;
pub use simpleharness_link::approval::Mode;
use simpleharness_link::wire::LONGEST;
use url::Url;

use super::ToolCall;
use super::change::FileChange;
use super::log::Decided;
use super::path::{Place, Workspace, is_no_more_than_a_folder, plain};
use crate::question::{Questions, Who};

/// How much of a request a window gets, in bytes as they are sent. It has to fit into a message, and that has more in it.
const MOST_SHOWN: usize = LONGEST / 4;

/// Something a call takes. A tool names it, the door decides about it, and the person sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum Need {
  /// To read a file, or to look into a folder and those below it.
  Read(Place),
  /// To write, move or delete a file.
  Change(Place),
  Command {
    command: String,
    /// The shell that runs it, as the person knows it: `PowerShell`.
    shell: String,
    folder: PathBuf,
    background: bool,
  },
  /// To type into a command that runs.
  Input {
    command: String,
    text: String,
    /// Whether nothing more can be typed after that. Then a program that reads to the end begins.
    close: bool,
  },
  Search {
    query: String,
  },
  Page {
    url: Url,
  },
  /// A tool of one of the person's MCP servers.
  ServerTool {
    server: String,
    tool: String,
    arguments: Value,
  },
  /// A document of one of them, or their list if there is no address.
  ServerResource {
    server: String,
    uri: Option<String>,
  },
}

impl Need {
  /// Whether the person is asked about it in this mode.
  fn asks(&self, mode: Mode) -> bool {
    match (mode, self) {
      (Mode::Autopilot, _) => false,
      (_, Self::Read(place)) => place.outside || place.holds_keys(),
      (Mode::Write, Self::Change(place)) => place.outside || place.is_in_git(),
      _ => true,
    }
  }

  pub(super) fn place(&self) -> Option<&Place> {
    match self {
      Self::Read(place) | Self::Change(place) => Some(place),
      _ => None,
    }
  }

  /// What would allow this for the rest of the chat, a folder aside. Commands are allowed one by one, and typing into
  /// one only once: whoever could run or type anything would no longer be asked about anything.
  fn grants(&self, tool: &str) -> Vec<Grant> {
    let tool = || Grant::Tool(tool.into());
    match self.clone() {
      Self::Read(place) if place.full.is_dir() => Vec::new(),
      Self::Read(Place { full: path, .. }) => vec![Grant::File { path, change: false }],
      Self::Change(Place { full: path, .. }) => vec![Grant::File { path, change: true }, tool()],
      Self::Command {
        command, shell, folder, ..
      } => vec![Grant::Command { command, shell, folder }],
      Self::Input { .. } => Vec::new(),
      Self::Search { .. } => vec![tool()],
      Self::Page { url } => site(&url).map(Grant::Site).into_iter().collect(),
      Self::ServerTool { server, tool, .. } => vec![
        Grant::ServerTool {
          server: server.clone(),
          tool,
        },
        Grant::Server(server),
      ],
      Self::ServerResource { server, .. } => vec![Grant::Server(server)],
    }
  }

  fn shown(&self, room: &mut Room) -> shown::Need {
    match self.clone() {
      Self::Read(Place {
        shown: path, outside, ..
      }) => shown::Need::Read { path, outside },
      Self::Change(Place {
        shown: path, outside, ..
      }) => shown::Need::Change { path, outside },
      Self::Command {
        command,
        shell,
        folder,
        background,
      } => shown::Need::Command {
        command,
        shell,
        folder: plain(&folder),
        background,
      },
      Self::Input { command, text, close } => shown::Need::Input {
        command,
        text: room.part(text, String::len),
        close,
      },
      Self::Search { query } => shown::Need::Search { query },
      Self::Page { url } => shown::Need::Page { url },
      Self::ServerTool {
        server,
        tool,
        arguments,
      } => shown::Need::ServerTool {
        server,
        tool,
        arguments: room.part(arguments, |arguments| arguments.to_string().len()),
      },
      Self::ServerResource { server, uri } => shown::Need::ServerResource { server, uri },
    }
  }
}

/// What the person is asked when a call asks.
#[derive(Clone, Debug)]
pub struct Request {
  pub call: ToolCall,
  /// All that it takes, also what would not have asked by itself.
  pub needs: Vec<Need>,
  /// What the files will be, if it changes any.
  pub changes: Arc<Vec<FileChange>>,
  /// What else can be allowed together with it, for the menu beside Allow.
  pub offers: Vec<Grant>,
}

impl Request {
  /// As a window gets it. What is too large is left out, and says so.
  pub fn shown(&self) -> shown::Approval {
    let mut room = Room(MOST_SHOWN);
    let needs = self.needs.iter().map(|need| need.shown(&mut room)).collect();
    let changes = self.changes.iter().map(|change| room.change(change)).collect();
    let ToolCall { id, tool, arguments } = &self.call;
    // At last, for whatever a call of ours takes is in one of the others already.
    let fits = room.takes(arguments);
    shown::Approval {
      call: ToolCall {
        id: id.clone(),
        tool: tool.clone(),
        arguments: if fits { arguments.clone() } else { Value::Null },
      },
      needs,
      changes,
      offers: self.offers.iter().map(Grant::shown).collect(),
    }
  }

  /// What a window answered. `None` if it took an offer that was not made.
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

/// The bytes that a request can still have, as they are sent: the escapes in a text of JSON can make it six times as long.
struct Room(usize);

impl Room {
  /// Whether this fits as well. If not, there may still be room for something smaller.
  fn takes(&mut self, what: &impl Serialize) -> bool {
    let mut rest = Self(self.0);
    let fits = serde_json::to_writer(&mut rest, what).is_ok();
    if fits {
      *self = rest;
    }
    fits
  }

  fn part<T: Serialize>(&mut self, what: T, size: impl FnOnce(&T) -> usize) -> shown::Part<T> {
    if self.takes(&what) {
      shown::Part::Whole(what)
    } else {
      let bytes = size(&what) as u64;
      shown::Part::LeftOut { bytes }
    }
  }

  /// A file before and after, or neither: one alone does not show what is changed.
  fn change(&mut self, change: &FileChange) -> shown::FileChange {
    let sides = [&change.before, &change.after].map(|side| side.as_ref().map(|text| &*text.whole));
    let fits = self.takes(&sides);
    let [before, after] = sides.map(|side| {
      side.map(|text| match fits {
        true => shown::Part::Whole(text.to_owned()),
        false => shown::Part::LeftOut {
          bytes: text.len() as u64,
        },
      })
    });
    shown::FileChange {
      path: change.place.shown.clone(),
      before,
      after,
    }
  }
}

/// Only counts. It fails as soon as there is no more room, so that nothing is gone through that is left out anyway.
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
  Allow {
    /// One of the offers, if the person took one.
    grant: Option<Grant>,
  },
  Deny {
    /// What the person wrote about it, for the model.
    why: Option<String>,
  },
}

/// Something that does not ask again in this chat.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
  /// Exactly this command, in this folder and shell, in front or in the background.
  Command {
    command: String,
    shell: String,
    folder: PathBuf,
  },
  /// This file, by [`Place::full`]. To read it, and only if that was what asked, also to change it.
  File { path: PathBuf, change: bool },
  /// This tool of ours, for everything but files outside the workspace and in a `.git`.
  Tool(String),
  /// This tool of a server.
  ServerTool { server: String, tool: String },
  /// Everything of this server.
  Server(String),
  /// Every page of this host and port, `example.com:443`.
  Site(String),
  /// This folder and all that is in it, like the workspace itself. The project's settings keep it for later chats.
  Folder(PathBuf),
}

impl Grant {
  /// Whether this allows what a call of this tool needs. A folder never does by itself: once it is trusted, what is in
  /// it is no longer outside.
  fn covers(&self, called: &str, need: &Need) -> bool {
    match (self, need) {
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
      (Self::Tool(tool), Need::Change(place)) => tool == called && !place.outside && !place.is_in_git(),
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
      (Self::Site(allowed), Need::Page { url }) => site(url).as_ref() == Some(allowed),
      _ => false,
    }
  }

  fn shown(&self) -> shown::Offer {
    match self.clone() {
      Self::Command { command, .. } => shown::Offer::Command(command),
      Self::File { path, .. } => shown::Offer::File(plain(&path)),
      Self::Tool(tool) => shown::Offer::Tool(tool),
      Self::ServerTool { server, tool } => shown::Offer::ServerTool { server, tool },
      Self::Server(server) => shown::Offer::Server(server),
      // Of `https`, which nearly every page has, the port says nothing.
      Self::Site(site) => shown::Offer::Site(site.strip_suffix(":443").unwrap_or(&site).into()),
      Self::Folder(folder) => shown::Offer::Folder(plain(&folder)),
    }
  }
}

fn site(url: &Url) -> Option<String> {
  Some(format!("{}:{}", url.host_str()?, url.port_or_known_default()?))
}

/// What can be allowed together with a call of which this asks. Each is enough for all of it, or is not offered; only a
/// folder does no more than to become a part of the workspace.
fn offers(tool: &str, asking: &[&Need]) -> Vec<Grant> {
  let mut offers = Vec::new();
  for grant in asking.iter().flat_map(|need| need.grants(tool)) {
    if !offers.contains(&grant) && asking.iter().all(|need| grant.covers(tool, need)) {
      offers.push(grant);
    }
  }
  let places = asking.iter().filter_map(|need| need.place());
  let outside: Vec<_> = places.filter(|place| place.outside).collect();
  let mut folders = outside.iter().filter_map(|place| match place.full.is_dir() {
    true => Some(place.full.as_path()),
    false => place.full.parent(),
  });
  let folder = folders.find(|folder| outside.iter().all(|place| place.full.starts_with(folder)));
  if let Some(folder) = folder.filter(|folder| is_no_more_than_a_folder(folder)) {
    offers.push(Grant::Folder(folder.into()));
  }
  offers
}

/// What the mode and the person have allowed in one chat. Its helpers have the same one.
pub struct Approval {
  mode: Mutex<Mode>,
  /// What does not ask again. A folder is not in here but in the [`Workspace`].
  grants: Mutex<Vec<Grant>>,
  questions: Questions,
}

/// Whether a call can go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
  Runs(Decided),
  /// With what can be allowed together with it.
  Asks(Vec<Grant>),
}

impl Approval {
  pub fn new(mode: Mode, questions: Questions) -> Self {
    Self {
      mode: Mutex::new(mode),
      grants: Mutex::default(),
      questions,
    }
  }

  pub fn mode(&self) -> Mode {
    *self.mode.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Counts from the next call on. One that is already asking goes on asking.
  pub fn set_mode(&self, mode: Mode) {
    *self.mode.lock().unwrap_or_else(PoisonError::into_inner) = mode;
  }

  /// Decides without asking anybody. It looks at the disk, so it may block.
  pub fn verdict(&self, workspace: &Workspace, call: &ToolCall, needs: &[Need]) -> Verdict {
    let mode = self.mode();
    let asking: Vec<_> = needs.iter().filter(|need| need.asks(mode)).collect();
    let mut open = asking.clone();
    let grants = self.grants.lock().unwrap_or_else(PoisonError::into_inner).clone();
    open.retain(|need| !grants.iter().any(|grant| grant.covers(&call.tool, need)));
    if !open.is_empty() {
      return Verdict::Asks(offers(&call.tool, &open));
    }
    // In Autopilot it would run without that folder too.
    let in_new_folder = |need: &Need| need.place().is_some_and(|place| workspace.is_newly_trusted(place));
    let earlier = !asking.is_empty() || mode != Mode::Autopilot && needs.iter().any(in_new_folder);
    Verdict::Runs(if earlier { Decided::Earlier } else { Decided::Mode(mode) })
  }

  /// Asks the person, and waits for as long as they take. What else they allow with it comes back, to be kept by the
  /// caller. The error is for the model.
  pub async fn ask(&self, who: &Who, request: &Request) -> Result<Option<Grant>, String> {
    match self.questions.approve(who, request.clone()).await {
      Some(Decision::Allow { grant }) => Ok(grant.filter(|grant| request.offers.contains(grant))),
      Some(Decision::Deny { why: Some(why) }) => Err(format!("The user said no to this call: {why}")),
      Some(Decision::Deny { why: None }) | None => {
        Err("The user said no to this call. Do not try the same in another way; ask them how to go on.".into())
      }
    }
  }

  /// Holds for the rest of the chat.
  pub(super) fn keep(&self, grant: Grant) {
    self.grants.lock().unwrap_or_else(PoisonError::into_inner).push(grant);
  }
}
