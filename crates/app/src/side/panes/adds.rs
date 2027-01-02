use std::sync::Arc;

use simpleharness_link::changes::{Edited, Lines};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::Choice;

use super::works::Count;
use crate::known::{Known, OpenChat};
use crate::place::Pane;
use crate::side::changes::all_lines;

#[derive(Clone, PartialEq)]
pub struct CanOpen {
  terminal: bool,
  changes: Option<Lines>,
  helpers: usize,
  tasks: Count,
}

impl CanOpen {
  pub fn now(known: &Known, chat: &OpenChat) -> Self {
    let lines = |files: &[Arc<Edited>]| all_lines(files.iter().filter_map(|file| file.lines));
    Self {
      terminal: known.terminals().possible().get(),
      changes: chat.files.with(|files| (!files.is_empty()).then(|| lines(files))),
      helpers: chat.helpers.with(|helpers| helpers.len()),
      tasks: Count::of_tasks_in(chat),
    }
  }

  pub fn choices(self, words: &Words) -> Arc<[Choice]> {
    let choice = |pane: Pane, symbol, name, value: Option<Arc<str>>| Choice {
      key: pane.key(),
      symbol,
      name: words.t(name),
      value,
      lines: None,
    };
    let changes = self.changes.map(|lines| Choice {
      lines: Some(lines),
      ..choice(Pane::Changes { file: None }, "file-diff", "panes.changes", None)
    });
    let terminal = self
      .terminal
      .then(|| choice(Pane::Terminal, "terminal", "panes.terminal", None));
    let browser = choice(Pane::Browser, "globe", "browser.title", None);
    let helpers = (self.helpers > 0).then(|| {
      let many = words.number(self.helpers);
      choice(
        Pane::Helpers { helper: None },
        "bot",
        "panes.helpers",
        Some(many.into()),
      )
    });
    let tasks = self.tasks.says(words).map(|says| {
      let pane = Pane::Tasks { task: None };
      choice(pane, "square-terminal", "panes.background_tasks", Some(says))
    });
    let all = [terminal, changes, Some(browser), helpers, tasks];
    all.into_iter().flatten().collect()
  }
}

pub fn pane_of(key: &str) -> Option<Pane> {
  let all = [
    Pane::Terminal,
    Pane::Changes { file: None },
    Pane::Browser,
    Pane::Helpers { helper: None },
    Pane::Tasks { task: None },
  ];
  all.into_iter().find(|pane| &*pane.key() == key)
}
