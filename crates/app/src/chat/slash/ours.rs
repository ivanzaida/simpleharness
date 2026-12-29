use std::sync::Arc;

use simpleharness_link::commands::Command;
use simpleharness_ui::command_menu::Takes;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::{CTRL_K, CTRL_N};
use simpleharness_ui::words::{in_one_line, split_path};

use super::has_begun;
use crate::chat::attached::queue::Queue;
use crate::desk::Desk;
use crate::known::OpenChat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ours {
  Plan,
  Goal,
  Review,
  Init,
  New,
  Compact,
  Model,
  Mode,
  Usage,
  Changes,
  Browser,
  Search,
  Servers,
}

pub const WITH_MESSAGE: [Ours; 4] = [Ours::Plan, Ours::Goal, Ours::Review, Ours::Init];
pub const RIGHT_AWAY: [Ours; 9] = [
  Ours::New,
  Ours::Compact,
  Ours::Model,
  Ours::Mode,
  Ours::Usage,
  Ours::Changes,
  Ours::Browser,
  Ours::Search,
  Ours::Servers,
];
pub const FIRST_RIGHT_AWAY: usize = 7;

pub const ONLY_ELSEWHERE: [&str; 28] = [
  "add-dir",
  "agents",
  "bashes",
  "bug",
  "config",
  "context",
  "doctor",
  "exit",
  "export",
  "feedback",
  "fork",
  "help",
  "hooks",
  "ide",
  "login",
  "logout",
  "memory",
  "output-style",
  "plugin",
  "quit",
  "rewind",
  "skills",
  "status",
  "statusline",
  "theme",
  "undo",
  "vim",
  "voice",
];

pub fn all() -> impl Iterator<Item = Ours> {
  WITH_MESSAGE.into_iter().chain(RIGHT_AWAY)
}

impl Ours {
  pub fn name(self) -> &'static str {
    match self {
      Self::Plan => "plan",
      Self::Goal => "goal",
      Self::Review => "review",
      Self::Init => "init",
      Self::New => "new",
      Self::Compact => "compact",
      Self::Model => "model",
      Self::Mode => "mode",
      Self::Usage => "usage",
      Self::Changes => "changes",
      Self::Browser => "browser",
      Self::Search => "search",
      Self::Servers => "servers",
    }
  }

  pub fn names_elsewhere(self) -> &'static [&'static str] {
    match self {
      Self::New => &["clear"],
      Self::Model => &["effort"],
      Self::Mode => &["permissions", "approvals"],
      Self::Usage => &["cost"],
      Self::Changes => &["diff"],
      Self::Search => &["resume"],
      Self::Servers => &["mcp"],
      Self::Plan | Self::Goal | Self::Review | Self::Init | Self::Compact | Self::Browser => &[],
    }
  }

  pub fn symbol(self) -> &'static str {
    match self {
      Self::Plan => "list-checks",
      Self::Goal => "target",
      Self::Review => "scan-search",
      Self::Init => "file-text",
      Self::New => "square-pen",
      Self::Compact => "fold-vertical",
      Self::Model => "bot",
      Self::Mode => "shield",
      Self::Usage => "gauge",
      Self::Changes => "file-diff",
      Self::Browser => "globe",
      Self::Search => "search",
      Self::Servers => "plug",
    }
  }

  pub fn says(self, words: &Words) -> Arc<str> {
    words.t(match self {
      Self::Plan => "slash.plan",
      Self::Goal => "slash.goal",
      Self::Review => "slash.review",
      Self::Init => "slash.init",
      Self::New => "slash.new",
      Self::Compact => "slash.compact",
      Self::Model => "slash.model",
      Self::Mode => "slash.mode",
      Self::Usage => "slash.usage",
      Self::Changes => "slash.changes",
      Self::Browser => "slash.browser",
      Self::Search => "slash.search",
      Self::Servers => "slash.servers",
    })
  }

  pub fn keys(self) -> Option<&'static str> {
    match self {
      Self::New => Some(CTRL_N),
      Self::Search => Some(CTRL_K),
      _ => None,
    }
  }

  /// From the menu. Written by hand, `/compact` goes with the words behind it, which say what to keep.
  pub fn takes(self) -> Takes {
    match self {
      Self::Plan | Self::Goal | Self::Review => Takes::Stands,
      Self::Init => Takes::Becomes,
      _ => Takes::Acts,
    }
  }

  pub fn command(self) -> Option<Command> {
    match self {
      Self::Plan => Some(Command::Plan),
      Self::Goal => Some(Command::Goal),
      Self::Review => Some(Command::Review),
      Self::Compact => Some(Command::Compact),
      _ => None,
    }
  }
}

/// All of it is read each time, for a memo follows only what its first run has read.
pub struct Stands {
  is_away: bool,
  has_account: bool,
  has_somebody: bool,
  has_begun: bool,
  has_changes: bool,
  changes_a_message: bool,
  awaits_pictures: bool,
  has_browser: bool,
  instructions: Option<String>,
}

pub enum WhyNot {
  NoRunner,
  ChangesAMessage,
  AwaitsPictures,
  NoAccount,
  NobodyKnown,
  NothingSaid,
  NothingChanged,
  NoWebView2,
  HasInstructions(String),
}

impl Stands {
  pub fn of(desk: &Desk, chat: &OpenChat) -> Self {
    let (known, listed, around) = (&desk.known, chat.listed.get(), chat.surroundings.get());
    let (is_known, goes_with) = (chat.is_known_who_answers(), chat.goes_with());
    // `goes_with` reads it only where nobody has answered.
    chat.project.with(|_| ());
    Self {
      is_away: known.is_away(),
      has_account: !known.has_no_account(),
      has_somebody: is_known && goes_with.is_some(),
      has_begun: listed.is_some_and(|listed| has_begun(&listed)),
      has_changes: chat.files.with(|files| !files.is_empty()),
      changes_a_message: chat.editing.with(Option::is_some),
      awaits_pictures: Queue::of(chat).with(|queue| queue.has_any(&chat.draft)),
      has_browser: desk.pages.can_be_shown(),
      instructions: around.and_then(|around| around.instructions.first().cloned()),
    }
  }

  pub fn why_not(&self, ours: Ours) -> Option<WhyNot> {
    match ours {
      Ours::Plan | Ours::Goal | Ours::Review => None,
      Ours::Init => self.instructions.clone().map(WhyNot::HasInstructions),
      Ours::Browser => (!self.has_browser).then_some(WhyNot::NoWebView2),
      _ if self.is_away => Some(WhyNot::NoRunner),
      // Its words would go along, and the message would still be sent as it was.
      Ours::New if self.changes_a_message => Some(WhyNot::ChangesAMessage),
      Ours::New if self.awaits_pictures => Some(WhyNot::AwaitsPictures),
      Ours::Compact if !self.has_begun => Some(WhyNot::NothingSaid),
      Ours::Compact | Ours::Model | Ours::Usage if !self.has_account => Some(WhyNot::NoAccount),
      Ours::Compact if !self.has_somebody => Some(WhyNot::NobodyKnown),
      Ours::Changes if !self.has_changes => Some(WhyNot::NothingChanged),
      _ => None,
    }
  }
}

impl WhyNot {
  pub fn says(&self, words: &Words) -> Arc<str> {
    match self {
      Self::NoRunner => words.t("slash.not_now.no_runner"),
      Self::ChangesAMessage => words.t("slash.not_now.changes_a_message"),
      Self::AwaitsPictures => words.t("slash.not_now.awaits_pictures"),
      Self::NoAccount => words.t("slash.not_now.no_account"),
      Self::NobodyKnown => words.t("slash.not_now.nobody_known"),
      Self::NothingSaid => words.t("slash.not_now.nothing_said"),
      Self::NothingChanged => words.t("slash.not_now.nothing_changed"),
      Self::NoWebView2 => words.t("slash.not_now.no_webview2"),
      Self::HasInstructions(path) => {
        let (name, _) = split_path(path);
        words.t_args("slash.not_now.has_instructions", [("file", in_one_line(name))])
      }
    }
  }
}
