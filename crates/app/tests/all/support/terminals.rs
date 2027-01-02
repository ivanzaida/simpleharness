use std::collections::BTreeMap;

use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{News, Refusal, Reply};
use simpleharness_link::question::Who;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::terminal::{
  Answer, Cursor, Ink, Input, Letters, Look, Modes, Piece, Row, Running, Runs, Said, Shape, Shell, Size, Terminal,
  TerminalId, Types, View, Wish,
};

use super::world::{World, refused};

const PROMPT: &str = "PS> ";

#[derive(Clone, Default)]
pub struct Terminals {
  pub are_possible: bool,
  last: TerminalId,
  of_chats: BTreeMap<ChatId, Open>,
  in_background: BTreeMap<(ChatId, u32), Open>,
  pub starts_as: Option<Shell>,
}

#[derive(Clone)]
pub struct Open {
  pub terminal: Terminal,
  pub size: Size,
  pub typed: Vec<Input>,
  lines: Vec<String>,
  number: u64,
}

impl Open {
  fn view(&self, top: Option<u64>) -> View {
    let rows = usize::from(self.size.rows);
    let screen = self.lines.len().saturating_sub(rows);
    let top = top.map_or(screen, |top| usize::try_from(top).unwrap().min(screen));
    let in_view = self.lines.iter().skip(top).take(rows);
    let rows = in_view.enumerate().map(|(place, line)| {
      let piece = Piece {
        letters: Letters::Each(line.clone()),
        ink: Ink::default(),
      };
      let row = Row {
        pieces: vec![piece],
        wraps: false,
      };
      (u16::try_from(place).unwrap(), row)
    });
    View {
      number: self.number,
      size: self.size,
      first_kept: 0,
      screen: screen as u64,
      top: top as u64,
      rows: rows.collect(),
      cursor: (top == screen).then(|| Cursor {
        row: u16::try_from(self.lines.len() - 1 - screen).unwrap(),
        column: u16::try_from(self.lines.last().map_or(0, String::len)).unwrap(),
        shape: Shape::Block,
        blinks: false,
      }),
      title: String::new(),
      modes: Modes::default(),
    }
  }
}

pub fn runs(command: &str, since: u64) -> Runs {
  Runs::Programs(Running {
    command: command.to_owned(),
    programs: 1,
    since,
  })
}

impl Terminals {
  pub fn of(&self, chat: ChatId) -> Option<&Open> {
    self.of_chats.get(&chat)
  }

  pub fn in_background(&self) -> usize {
    self.in_background.len()
  }

  fn change(&mut self, chat: ChatId, change: impl FnOnce(&mut Open)) {
    let open = self.of_chats.get_mut(&chat).expect("the chat has a terminal");
    change(open);
    open.number += 1;
  }

  pub fn is(&mut self, chat: ChatId, shell: Shell) {
    self.change(chat, |open| open.terminal.shell = shell);
  }

  pub fn is_typed_in_by(&mut self, chat: ChatId, types: Types) {
    self.change(chat, |open| open.terminal.types = types);
  }

  pub fn prints(&mut self, chat: ChatId, lines: &[&str]) {
    self.change(chat, |open| {
      let before = open.lines.len() - 1;
      open.lines.splice(before..before, lines.iter().map(|&line| line.into()));
    });
  }

  /// As if another window had closed it.
  pub fn goes(&mut self, chat: ChatId) {
    self.of_chats.remove(&chat);
  }

  /// The numbers begin anew as well.
  pub(super) fn breaks_off(&mut self) {
    (self.last, self.of_chats, self.in_background) = Default::default();
  }

  fn begins(&mut self, chat: ChatId, folder: String, size: Size) {
    self.last += 1;
    let terminal = Terminal {
      id: self.last,
      folder,
      shell: self.starts_as.clone().unwrap_or(Shell::Works(Runs::Nothing)),
      types: Types::All,
    };
    let open = Open {
      terminal,
      size,
      typed: Vec::new(),
      lines: vec![PROMPT.to_owned()],
      number: 1,
    };
    self.of_chats.insert(chat, open);
  }

  /// The view that it has now if that is newer. `None`: there is nothing new yet.
  pub(super) fn looks(&self, chat: ChatId, look: Look) -> Option<Answer> {
    let Some(open) = self.of(chat).filter(|open| open.terminal.id == look.terminal) else {
      return Some(Answer::Gone);
    };
    (look.seen != Some(open.number)).then(|| Answer::View(open.view(look.top).into()))
  }

  pub(super) fn all(&self) -> Vec<News> {
    let possible = News::Terminal {
      chat: None,
      said: Said::Possible(self.are_possible),
    };
    let all = self.of_chats.iter().map(|(chat, open)| News::Terminal {
      chat: Some(*chat),
      said: Said::Terminal(open.terminal.clone().into()),
    });
    [possible].into_iter().chain(all).collect()
  }

  pub(super) fn since(&self, before: &Self) -> Vec<News> {
    let changed = self.of_chats.iter().filter(|(chat, open)| {
      let before = before.of_chats.get(chat);
      before.is_none_or(|before| before.terminal != open.terminal)
    });
    let changed = changed.map(|(chat, open)| (*chat, Said::Terminal(open.terminal.clone().into())));
    let gone = before
      .of_chats
      .iter()
      .filter(|(chat, _)| !self.of_chats.contains_key(chat));
    let gone = gone.map(|(chat, open)| (*chat, Said::Closed(open.terminal.id)));
    let news = changed
      .chain(gone)
      .map(|(chat, said)| News::Terminal { chat: Some(chat), said });
    news.collect()
  }
}

impl World {
  fn moves_terminal(&mut self, chat: ChatId, now: u64) -> Option<u32> {
    let open = self.terminals.of(chat)?;
    let Shell::Works(Runs::Programs(running)) = &open.terminal.shell else {
      return None;
    };
    let (running, folder) = (running.clone(), open.terminal.folder.clone());
    let open = self.terminals.of_chats.remove(&chat)?;
    let own = self.chat_mut(chat).ok()?;
    let id = own.tasks.iter().map(|task| task.id).max().unwrap_or_default() + 1;
    own.at = now;
    own.runs(Task {
      id,
      who: Who {
        agent: String::new(),
        helper_of: None,
        helper: None,
        script: None,
      },
      call: String::new(),
      command: running.command,
      shell: "PowerShell".to_owned(),
      folder,
      description: None,
      background: true,
      begun: running.since,
      state: TaskState::Running,
      from_terminal: true,
    });
    own.prints(id, &(open.lines.join("\n") + "\n"));
    self.terminals.in_background.insert((chat, id), open);
    Some(id)
  }

  pub(super) fn wishes(&mut self, chat: ChatId, wish: &Wish, now: u64) -> Result<Reply, Refusal> {
    if !self.terminals.are_possible {
      return refused("There is no terminal on this system.");
    }
    let listed = &self.chat_mut(chat)?.listed;
    let folder = listed.project.clone();
    let has = |id: TerminalId| move |open: &Open| open.terminal.id == id;
    let is_there = |world: &Self, id| world.terminals.of(chat).is_some_and(has(id));
    let opened = |world: &Self| {
      let open = world.terminals.of(chat).expect("it was opened just now");
      Answer::Opened(open.terminal.clone().into())
    };
    let answer = match wish {
      Wish::Open(size) => {
        let works = |open: &Open| matches!(open.terminal.shell, Shell::Works(_));
        if !self.terminals.of(chat).is_some_and(works) {
          self.terminals.begins(chat, folder, *size);
        }
        opened(self)
      }
      Wish::BringBack { task, .. } => {
        let Some(comes) = self.terminals.in_background.remove(&(chat, *task)) else {
          return Ok(Reply::Terminal(Answer::Gone));
        };
        self.moves_terminal(chat, now);
        self.chat_mut(chat)?.tasks.retain(|own| own.id != *task);
        self.terminals.of_chats.insert(chat, comes);
        opened(self)
      }
      Wish::Look(_) => unreachable!("the runner waits for that"),
      Wish::Resize { terminal, .. }
      | Wish::Type { terminal, .. }
      | Wish::TakeOver(terminal)
      | Wish::GiveBack(terminal)
      | Wish::SayWhatRuns(terminal)
      | Wish::Close { terminal, .. }
      | Wish::ToBackground { terminal, .. }
        if !is_there(self, *terminal) =>
      {
        Answer::Gone
      }
      Wish::Resize { size, .. } => {
        self.terminals.change(chat, |open| open.size = *size);
        Answer::Done
      }
      Wish::Type { input, .. } => {
        self.terminals.change(chat, |open| open.typed.push(input.clone()));
        Answer::Done
      }
      Wish::SayWhatRuns(_) => match &self.terminals.of(chat).expect("it is there").terminal.shell {
        Shell::Works(runs) => Answer::Runs(runs.clone()),
        _ => Answer::Runs(Runs::Nothing),
      },
      Wish::TakeOver(_) => {
        self.terminals.is_typed_in_by(chat, Types::OnlyThePerson);
        Answer::Done
      }
      Wish::GiveBack(_) => {
        self.terminals.is_typed_in_by(chat, Types::All);
        Answer::Done
      }
      Wish::Close { even_if_it_runs, .. } => match &self.terminals.of(chat).expect("it is there").terminal.shell {
        Shell::Works(runs) if *runs != Runs::Nothing && !even_if_it_runs => Answer::StillRuns(runs.clone()),
        _ => {
          self.terminals.goes(chat);
          Answer::Done
        }
      },
      Wish::ToBackground { .. }
        if !matches!(
          self.terminals.of(chat).expect("it is there").terminal.shell,
          Shell::Works(_)
        ) =>
      {
        Answer::Gone
      }
      Wish::ToBackground { closes, .. } => {
        let size = self.terminals.of(chat).expect("it is there").size;
        let task = self.moves_terminal(chat, now);
        if task.is_some() && !closes {
          self.terminals.begins(chat, folder, size);
        }
        let begun = self.chat_mut(chat)?.tasks.iter().find(|own| Some(own.id) == task);
        let begun = begun.map(|own| own.begun);
        let begins = self.terminals.of(chat).filter(|_| task.is_some());
        Answer::InBackground {
          task,
          begun,
          begins: begins.map(|open| open.terminal.clone().into()),
        }
      }
    };
    Ok(Reply::Terminal(answer))
  }
}
