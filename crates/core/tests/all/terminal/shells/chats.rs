use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::select;
use serde_json::json;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::{Mode, Need, Part, Typed};
use simpleharness_link::chat::{ChatId, Compacted, Message, Question, What};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::settings::{Change, NewSecret, Typed as Secret};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::terminal::{Answer, Input, Look, Runs, Shell, Size, Terminal, TerminalId, Types, View, Wish};
use simpleharness_link::turn::{Step, ToolAnswer};
use simpleharness_link::worktree::Stand;
use tokio::time::sleep;

use super::{PAUSE, started};
use crate::runner::near::{Near, near_in};
use crate::runner::screen::{Screen, soon, with};
use crate::runner::stage::Stage;
use crate::runner::{WITH_PLAYED_SHELL, means, project};
use crate::support::keys::MemoryKeys;
use crate::support::model::{Model, Say};
use crate::support::repository::{commit, git};
use crate::terminal::played::shell;
use crate::terminal::played::system::CODE_OF_KILLED;
use crate::terminal::{SIZE, lines};

struct Set {
  screen: Screen,
  chat: ChatId,
  account: String,
  project: String,
  model: Model,
}

fn with_shell(test: impl AsyncFnOnce(&Near, &Stage)) {
  with_shell_and(Arc::default(), test);
}

fn with_shell_and(keys: Arc<MemoryKeys>, test: impl AsyncFnOnce(&Near, &Stage)) {
  let (stage, folder) = (Stage::new(), tempfile::tempdir().unwrap());
  let means = Means {
    shell: Some(shell(stage.port())),
    keys,
    ..means(Arc::new(OfSettings))
  };
  near_in(folder.path(), means, async |near| test(near, &stage).await);
}

impl Set {
  async fn up(near: &Near, script: impl IntoIterator<Item = Say>) -> Self {
    Self::up_in(Mode::Autopilot, near, script).await
  }

  async fn up_in(mode: Mode, near: &Near, script: impl IntoIterator<Item = Say>) -> Self {
    let (mut screen, model, account, project) = near.set_up(script).await;
    let chat = screen.begin(&project, Some(mode)).await;
    screen.open(chat).await;
    assert!(screen.terminal_is_possible);
    Self {
      screen,
      chat,
      account,
      project,
      model,
    }
  }

  async fn wishes(&self, wish: Wish) -> Answer {
    wishes(&self.screen, self.chat, wish).await
  }

  async fn opens(&self) -> Terminal {
    opened(self.wishes(Wish::Open(SIZE)).await)
  }

  async fn types(&self, terminal: TerminalId, keys: &str) -> Answer {
    let input = Input::Typed(keys.into());
    self.wishes(Wish::Type { terminal, input }).await
  }

  async fn view(&self, terminal: TerminalId, top: Option<u64>) -> View {
    let look = Look {
      terminal,
      seen: None,
      top,
    };
    match self.wishes(Wish::Look(look)).await {
      Answer::View(view) => *view,
      other => panic!("{other:?}"),
    }
  }

  async fn says(&self, terminal: TerminalId, line: &str) {
    soon(async {
      while !lines(&[self.view(terminal, None).await])
        .iter()
        .any(|there| there == line)
      {
        sleep(PAUSE).await;
      }
    })
    .await;
  }

  async fn until_shell(&mut self, is_so: impl Fn(&Shell) -> bool) {
    let chat = self.chat;
    let is_so = |screen: &Screen| {
      screen
        .terminals
        .get(&chat)
        .is_some_and(|terminal| is_so(&terminal.shell))
    };
    self.screen.until(is_so).await;
  }

  async fn until_runs(&mut self) {
    self
      .until_shell(|shell| matches!(shell, Shell::Works(Runs::Programs(_))))
      .await;
  }

  async fn until_types(&mut self, is_so: impl Fn(&Types) -> bool) {
    let chat = self.chat;
    let is_so = |screen: &Screen| screen.terminals.get(&chat).is_some_and(|there| is_so(&there.types));
    self.screen.until(is_so).await;
  }

  fn answers(&self) -> Vec<ToolAnswer> {
    let entries = self.screen.open[&self.chat].entries.iter();
    let answers = entries.filter_map(|entry| match &entry.what {
      What::Step(Step::ToolResult { answer, .. }) => Some(answer.clone()),
      _ => None,
    });
    answers.collect()
  }

  async fn has_secret(&self, name: &str, value: &str) {
    let secret = NewSecret {
      name: name.into(),
      value: Secret::new(value),
      purpose: String::new(),
      project: None,
    };
    self.screen.change(Change::AddSecret(secret)).await;
  }

  async fn turn(&mut self, number: usize) {
    self.screen.say(self.chat, &self.account, "Go.").await;
    self.screen.until_ended(self.chat, number).await;
  }

  async fn to_background(&self, terminal: TerminalId, closes: bool) -> u32 {
    self.to_background_since(terminal, closes).await.0
  }

  async fn to_background_since(&self, terminal: TerminalId, closes: bool) -> (u32, u64) {
    match self.wishes(Wish::ToBackground { terminal, closes }).await {
      Answer::InBackground {
        task: Some(task),
        begun: Some(begun),
        begins,
      } => {
        assert_eq!(begins.is_none(), closes, "{begins:?}");
        assert_ne!(begins.map(|begins| begins.id), Some(terminal));
        (task, begun)
      }
      other => panic!("{other:?}"),
    }
  }

  async fn back(&self, task: u32) -> Answer {
    self.wishes(Wish::BringBack { task, size: SIZE }).await
  }

  fn tasks(&self) -> Vec<Task> {
    self.screen.open[&self.chat].tasks.clone().unwrap_or_default()
  }

  async fn until_tasks(&mut self, is_so: impl Fn(&[Task]) -> bool) {
    let chat = self.chat;
    let is_so = |screen: &Screen| screen.open[&chat].tasks.as_deref().is_some_and(&is_so);
    self.screen.until(is_so).await;
  }

  async fn output(&self, task: u32, until: &str) -> String {
    let (mut all, mut from) = (String::new(), 0);
    loop {
      let chat = self.chat;
      match self
        .screen
        .ask(Ask::Output {
          chat,
          task,
          begun: None,
          from,
        })
        .await
      {
        Ok(Reply::Output(Some(printed))) => {
          all.push_str(&printed.text);
          from = printed.next;
          if printed.over || all.contains(until) {
            return all;
          }
        }
        other => panic!("{other:?}"),
      }
    }
  }
}

async fn wishes(screen: &Screen, chat: ChatId, wish: Wish) -> Answer {
  match screen.ask(Ask::Terminal { chat, wish }).await {
    Ok(Reply::Terminal(answer)) => answer,
    other => panic!("{other:?}"),
  }
}

fn opened(answer: Answer) -> Terminal {
  match answer {
    Answer::Opened(terminal) => *terminal,
    other => panic!("{other:?}"),
  }
}

fn numbers<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<u32> {
  let numbers = lines.filter_map(|line| line.strip_prefix("number ")?.strip_suffix('.')?.parse().ok());
  numbers.collect()
}

fn is_whole(numbers: &[u32]) {
  assert!(numbers.len() > 5, "{numbers:?}");
  assert!(numbers.iter().copied().eq(1..=numbers.len() as u32), "{numbers:?}");
}

#[test]
fn terminal_of_a_chat_is_one_and_is_closed_only_with_a_yes_while_something_runs() {
  with_shell(async |near, stage| {
    let mut set = Set::up(near, []).await;
    let first = set.opens().await;
    assert_eq!(
      (first.folder.as_str(), &first.types),
      (set.project.as_str(), &Types::All)
    );
    let id = first.id;
    set.types(id, "say one\r").await;
    set.says(id, "one").await;
    let other = Screen::following(near).await;
    let again = Wish::Open(Size { columns: 60, rows: 10 });
    assert_eq!(opened(wishes(&other, set.chat, again).await).id, id);
    set.says(id, "one").await;
    assert_eq!(set.view(id, None).await.size.columns, 60);

    assert_eq!(set.types(id + 1, "say two\r").await, Answer::Gone);
    assert_eq!(set.wishes(Wish::TakeOver(id)).await, Answer::Done);
    let chat = set.chat;
    set
      .screen
      .until(|screen| {
        let terminal = screen.terminals.get(&chat);
        terminal.is_some_and(|terminal| terminal.types == Types::OnlyThePerson)
      })
      .await;
    assert_eq!(set.wishes(Wish::SayWhatRuns(id)).await, Answer::Runs(Runs::Nothing));
    set.types(id, "start waits\r").await;
    set.until_runs().await;
    let runs = set.wishes(Wish::SayWhatRuns(id)).await;
    assert!(matches!(runs, Answer::Runs(Runs::Programs(_))), "{runs:?}");
    let close = |even_if_it_runs| Wish::Close {
      terminal: id,
      even_if_it_runs,
    };
    assert!(matches!(
      set.wishes(close(false)).await,
      Answer::StillRuns(Runs::Programs(_))
    ));
    assert_eq!(set.wishes(close(true)).await, Answer::Done);
    set.screen.until(|screen| screen.terminals.is_empty()).await;
    for program in stage.started() {
      stage.ended(program).await;
    }
    for wish in [close(true), Wish::SayWhatRuns(id)] {
      assert_eq!(set.wishes(wish).await, Answer::Gone);
    }

    let next = set.opens().await.id;
    assert!(next > id);
    set.types(next, "exit 4\r").await;
    set.until_shell(|shell| *shell == Shell::Ended(Some(4))).await;
    set.says(next, "ferries> exit 4").await;
    assert!(set.opens().await.id > next);
  });
}

#[test]
fn terminal_keeps_one_look_of_a_window_waiting() {
  with_shell(async |near, _| {
    let set = Set::up(near, []).await;
    let id = set.opens().await.id;
    set.types(id, "say one\r").await;
    set.says(id, "one").await;
    let seen = Some(set.view(id, None).await.number);
    let look = || {
      let look = Look {
        terminal: id,
        seen,
        top: None,
      };
      Box::pin(set.wishes(Wish::Look(look)))
    };
    let (answer, waits) = soon(select(look(), look())).await.factor_first();
    assert!(matches!(answer, Answer::View(_)), "{answer:?}");
    set.types(id, "say two\r").await;
    assert!(matches!(soon(waits).await, Answer::View(_)));
  });
}

#[test]
fn terminal_is_never_larger_than_a_screen() {
  with_shell(async |near, _| {
    let set = Set::up(near, []).await;
    let far_too_large = Size {
      columns: u16::MAX,
      rows: u16::MAX,
    };
    let terminal = opened(set.wishes(Wish::Open(far_too_large)).await).id;
    assert_eq!(set.view(terminal, None).await.size, Size::MOST);
    let without_any = Size { columns: 0, rows: 0 };
    for (size, held) in [(without_any, Size { columns: 1, rows: 1 }), (far_too_large, Size::MOST)] {
      assert_eq!(set.wishes(Wish::Resize { terminal, size }).await, Answer::Done);
      assert_eq!(set.view(terminal, None).await.size, held);
    }
  });
}

#[test]
fn terminal_says_that_its_folder_is_gone() {
  with_shell(async |near, stage| {
    let set = Set::up(near, []).await;
    std::fs::remove_dir(&set.project).unwrap();
    assert_eq!(set.opens().await.shell, Shell::FolderGone);
    assert!(stage.started().is_empty());
    std::fs::create_dir(&set.project).unwrap();
    assert!(matches!(set.opens().await.shell, Shell::Works(_)));
  });
}

#[test]
fn terminal_ends_with_its_chat_its_project_and_the_runner() {
  with_shell(async |near, stage| {
    let set = Set::up(near, []).await;
    let others = [(); 2].map(|()| set.screen.begin(&set.project, None));
    let mut chats = vec![set.chat];
    for other in others {
      chats.push(other.await);
    }
    let beside = project(&near.folder.join("beside"));
    let beside = set.screen.add_project(&beside).await;
    chats.push(set.screen.begin(&beside, None).await);
    for (place, chat) in chats.iter().enumerate() {
      let terminal = opened(wishes(&set.screen, *chat, Wish::Open(SIZE)).await).id;
      let input = Input::Typed("start ignores\r".into());
      wishes(&set.screen, *chat, Wish::Type { terminal, input }).await;
      started(stage, 2 * place + 1).await;
      if place == 3 {
        let closes = Wish::ToBackground { terminal, closes: true };
        let moved = wishes(&set.screen, *chat, closes).await;
        assert!(matches!(moved, Answer::InBackground { task: Some(_), .. }), "{moved:?}");
      }
    }
    let started = stage.started();
    set.screen.done(Ask::Delete(chats[0])).await;
    set.screen.change(Change::RemoveProject(beside)).await;
    for program in started[..2].iter().chain(&started[6..]) {
      stage.ended(*program).await;
    }
    assert!(started[2..6].iter().all(|program| stage.works(*program)));
    // It would stay for them without a window.
    sleep(Duration::from_millis(700)).await;
    near.work.close().await;
    for program in &started[2..6] {
      stage.ended(*program).await;
    }
  });
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_leaves_only_programs_with_a_window_when_the_runner_crashes() {
  let stage = Stage::new();
  let folder = tempfile::tempdir().unwrap();
  let screen = Screen::following(&stage.local(WITH_PLAYED_SHELL)).await;
  let project = screen.add_project(&project(folder.path())).await;
  let chat = screen.begin(&project, None).await;
  let terminal = opened(wishes(&screen, chat, Wish::Open(SIZE)).await).id;
  let mut started_so_far = vec![started(&stage, 0).await, started(&stage, 1).await];
  for line in ["beside elsewhere\r", "start waits\r", "start ignores\r"] {
    let input = Input::Typed(line.into());
    wishes(&screen, chat, Wish::Type { terminal, input }).await;
    started_so_far.push(started(&stage, started_so_far.len()).await);
  }
  let [runner, shell, beside, waits, ignores] = started_so_far[..] else {
    panic!()
  };
  stage.kill(runner);
  for program in [shell, waits, ignores] {
    stage.ended(program).await;
  }
  assert!(stage.works(beside));
}

#[test]
fn terminal_waits_for_the_worktree_of_its_chat_and_keeps_it_only_while_something_runs() {
  with_shell(async |near, stage| {
    let mut set = Set::up(near, [Say::text("Done.")]).await;
    let folder = Path::new(&set.project);
    git(folder, &["init", "--quiet", "--initial-branch=main"]);
    commit(folder, &[("a.txt", "one\n")]);
    let ask = Ask::BeginInWorktree {
      project: set.project.clone(),
      mode: Some(Mode::Autopilot),
      from: None,
      servers: Default::default(),
    };
    let Ok(Reply::Begun(chat)) = set.screen.ask(ask).await else {
      panic!()
    };
    set.chat = chat;
    set.screen.open(chat).await;
    assert!(matches!(set.opens().await.shell, Shell::NotStarted(_)));
    assert!(stage.started().is_empty());
    set.screen.say(chat, &set.account, "Go.").await;
    set.screen.until_ended(chat, 1).await;
    let worktree = set.screen.shown(chat).chat.worktree.clone().unwrap();
    let terminal = set.opens().await;
    assert_eq!(terminal.folder, worktree.folder);

    let Ok(Reply::Worktree(look)) = set.screen.ask(Ask::LookAtWorktree(worktree.id)).await else {
      panic!()
    };
    let Stand::There(contents) = look.stand else { panic!() };
    let remove = || Ask::RemoveWorktree {
      worktree: worktree.id,
      seen: contents.seen.clone(),
    };
    set.types(terminal.id, "start waits\r").await;
    set.until_runs().await;
    set.screen.refused(remove()).await;
    stage.kill(started(stage, 1).await);
    set.until_shell(|shell| *shell == Shell::Works(Runs::Nothing)).await;
    set.screen.ask(remove()).await.unwrap();
    stage.ended(started(stage, 0).await).await;
    assert!(!Path::new(&terminal.folder).exists());
    set.screen.until(|screen| screen.terminals.is_empty()).await;
  });
}

/// It prints all the time, so whatever is lost or doubled on the way is seen.
#[test]
fn terminal_goes_to_the_background_and_back_twice_and_loses_nothing() {
  with_shell(async |near, _| {
    let mut set = Set::up(near, []).await;
    let id = set.opens().await.id;
    set.types(id, "run counts\r").await;
    set.until_runs().await;
    for round in 1..=2 {
      set.says(id, &format!("number {}.", round * 200)).await;
      let task = set.to_background(id, round == 1).await;
      let output = set.output(task, &format!("number {}.", round * 200 + 100)).await;
      is_whole(&numbers(
        output.lines().map(|line| line.rsplit("\r\x1b[K").next().unwrap()),
      ));
      assert_eq!(opened(set.back(task).await).id, id);
    }
    let now = set.view(id, None).await;
    let mut views = Vec::new();
    for top in (now.first_kept..=now.screen).step_by(24) {
      views.push(set.view(id, Some(top)).await);
    }
    let all = lines(&views);
    let mut numbers = numbers(all.iter().map(String::as_str));
    // The last view goes over what the one before it had.
    numbers.dedup();
    numbers.truncate(400);
    is_whole(&numbers);
  });
}

#[test]
fn terminal_in_the_background_is_a_task_until_its_program_is_over() {
  with_shell(async |near, stage| {
    let mut set = Set::up(near, []).await;
    let first = set.opens().await.id;
    let nothing = Wish::ToBackground {
      terminal: first,
      closes: true,
    };
    set.until_shell(|shell| *shell == Shell::Works(Runs::Nothing)).await;
    let stays = Answer::InBackground {
      task: None,
      begun: None,
      begins: None,
    };
    assert_eq!(set.wishes(nothing).await, stays);
    set.types(first, "say before\r").await;
    set.types(first, "run hears\r").await;
    set.says(first, "hears is here").await;
    set.wishes(Wish::TakeOver(first)).await;
    let (task, begun) = set.to_background_since(first, false).await;
    set
      .until_tasks(|tasks| tasks.len() == 1 && tasks[0].from_terminal)
      .await;
    let shown = set.tasks().remove(0);
    assert_eq!((shown.id, shown.begun), (task, begun));
    assert!(
      shown.command.ends_with("hears") && shown.can_go_to_terminal(),
      "{shown:?}"
    );
    assert_eq!(set.types(first, "x").await, Answer::Gone);
    let chat = set.chat;
    let other = |screen: &Screen| Some(screen.terminals.get(&chat)?.id).filter(|id| *id != first);
    set.screen.until(|screen| other(screen).is_some()).await;
    let second = other(&set.screen).unwrap();
    assert!(second > first);
    set.types(second, "say new\r").await;
    set.says(second, "new").await;
    assert_eq!(set.screen.terminals[&chat].types, Types::All);
    let printed = set.output(task, "hears is here").await;

    // Something runs in neither of the two, so the second one just ends.
    let more = Ask::Output {
      chat,
      task,
      begun: Some(begun),
      from: printed.len() as u64,
    };
    let (back, more) = soon(async { tokio::join!(set.back(task), set.screen.ask(more)) }).await;
    let back = opened(back);
    assert_eq!((back.id, back.types), (first, Types::OnlyThePerson));
    // Nothing if it was asked only once the task was gone.
    assert!(
      match &more {
        Ok(Reply::Output(printed)) => printed.as_ref().is_none_or(|printed| printed.over),
        _ => false,
      },
      "{more:?}"
    );
    assert_eq!(set.wishes(Wish::GiveBack(first)).await, Answer::Done);
    set.types(first, "harbour\r").await;
    set.says(first, "heard harbour.").await;
    let task = set.to_background(first, true).await;
    set.screen.until(|screen| screen.terminals.is_empty()).await;
    assert!(set.output(task, "heard harbour.").await.contains("\nheard harbour."));
    assert_eq!(opened(set.back(task).await).id, first);
    set.types(first, "start waits\r").await;
    set.says(first, "heard start waits.").await;

    let task = set.to_background(first, false).await;
    let third = set.opens().await.id;
    set.types(third, "run waits\r").await;
    let runs = |screen: &Screen| {
      let now = screen.terminals.get(&chat).filter(|now| now.id == third);
      now.is_some_and(|now| matches!(now.shell, Shell::Works(Runs::Programs(_))))
    };
    set.screen.until(runs).await;
    // Both have something that runs, so they change places.
    assert_eq!(opened(set.back(task).await).id, first);
    set
      .until_tasks(|tasks| matches!(tasks, [one] if one.command.ends_with("waits")))
      .await;
    let other = set.tasks().remove(0).id;
    set.screen.done(Ask::StopTask { chat, task: other }).await;
    set
      .until_tasks(|tasks| matches!(tasks[0].state, TaskState::Stopped { .. }))
      .await;
    assert_eq!(set.back(other).await, Answer::Gone);

    let task = set.to_background(first, true).await;
    opened(set.back(task).await);
    set.types(first, "end\r").await;
    set.says(first, "hears ended badly").await;
    assert!(stage.started().len() > 3);
  });
}

#[test]
fn terminal_task_ends_with_its_program_and_has_all_of_its_output() {
  with_shell(async |near, stage| {
    let script = [
      Say::call("list_tasks", json!({})),
      Say::call("task_output", json!({"task": 1})),
      Say::call("send_to_task", json!({"task": 1, "text": "x"})),
      Say::call("stop_task", json!({"task": 1})),
      Say::text("Done."),
    ];
    let mut set = Set::up(near, script).await;
    let id = set.opens().await.id;
    set.types(id, "say before\r").await;
    set.types(id, "run counts\r").await;
    set.says(id, "number 40.").await;
    set.until_runs().await;
    let task = set.to_background(id, true).await;
    set.output(task, "number 200.").await;
    set.screen.say(set.chat, &set.account, "Go.").await;
    set.screen.until_ended(set.chat, 1).await;
    let answers = set.answers().into_iter().map(|answer| answer.text);
    let [listed, read, sent, stopped] = answers.collect::<Vec<_>>().try_into().unwrap();
    assert!(listed.contains("started by the user in their terminal"), "{listed}");
    assert!(
      read.contains("you can only read it") && read.contains("number 200."),
      "{read}"
    );
    assert!(sent.contains("cannot type into it"), "{sent}");
    assert!(stopped.contains("Ask them to stop it"), "{stopped}");

    stage.kill(started(stage, 1).await);
    set
      .until_tasks(|tasks| {
        matches!(
          tasks[0].state,
          TaskState::Ended {
            code: CODE_OF_KILLED,
            ..
          }
        )
      })
      .await;
    stage.ended(started(stage, 0).await).await;
    let output = set.output(task, "nothing of this").await;
    let lines = output.lines().map(|line| line.rsplit("\r\x1b[K").next().unwrap());
    let lines: Vec<_> = lines.collect();
    assert_eq!(lines.iter().filter(|line| **line == "before").count(), 1, "{output}");
    is_whole(&numbers(lines.into_iter()));
  });
}

#[test]
fn terminal_in_the_background_is_named_to_no_model_that_did_not_ask() {
  with_shell(async |near, _| {
    let script = ["Hello.", "1. All is well.", "Done."].map(Say::text);
    let mut set = Set::up(near, script).await;
    set.screen.say(set.chat, &set.account, "Go.").await;
    set.screen.until_ended(set.chat, 1).await;
    let id = set.opens().await.id;
    set.types(id, "start waits\r").await;
    set.until_runs().await;
    set.to_background(id, true).await;
    let compact = Ask::Say {
      thinking_since: None,
      chat: set.chat,
      message: Message {
        text: "/compact".into(),
        images: Vec::new(),
        command: Some(Command::Compact),
        device: None,
      },
      with: with(&set.account),
      place: None,
    };
    set.screen.done(compact).await;
    let chat = set.chat;
    let is_memory = |what: &What| matches!(what, What::Compacted(Compacted::Memory(_)));
    let has_memory = |screen: &Screen| screen.open[&chat].entries.iter().any(|entry| is_memory(&entry.what));
    set.screen.until(has_memory).await;
    set.screen.say(chat, &set.account, "Go on.").await;
    set.screen.until(|screen| screen.open[&chat].ends().len() == 2).await;
    let asked: Vec<_> = set.model.asked().iter().map(|asked| asked.body.to_string()).collect();
    assert!(asked.last().unwrap().contains("All is well."), "{asked:?}");
    assert!(
      !asked.iter().any(|body| body.contains("terminal_helper_that_plays")),
      "{asked:?}"
    );
  });
}

#[test]
fn terminal_is_read_and_typed_into_by_an_agent_until_the_person_takes_over() {
  with_shell(async |near, _| {
    let types = |text: &str| Say::call("send_to_terminal", json!({"text": text}));
    let reads = |arguments| Say::call("terminal_output", arguments);
    let script = [
      reads(json!({})),
      types("say one"),
      Say::text("Done."),
      Say::text("I have not looked."),
      reads(json!({})),
      reads(json!({"lines": 30})),
      types("run hears"),
      types("harbour"),
      Say::text("Done."),
      reads(json!({"lines": 1})),
      types("say never"),
      Say::text("Done."),
      types("end"),
      Say::text("Done."),
    ];
    let mut set = Set::up(near, script).await;
    set.has_secret("TOKEN", "made-up/Value.4711").await;
    set.turn(1).await;
    for answer in set.answers() {
      assert!(
        answer.failed && answer.text.contains("Only the user can open one"),
        "{answer:?}"
      );
    }

    let id = set.opens().await.id;
    set.types(id, "lines 40\r").await;
    set.types(id, "say with made-up/Value.4711\r").await;
    set.says(id, "with made-up/Value.4711").await;
    set.turn(2).await;
    let asked = set.model.asked();
    assert!(!asked.iter().any(|asked| asked.body.to_string().contains("line 40")));
    set.turn(3).await;
    let [screen, more, _, heard] = &set.answers()[2..] else {
      panic!()
    };
    assert!(
      screen.text.starts_with("What stands between the two lines with ")
        && screen.text.contains("the terminal of the user"),
      "{screen:?}"
    );
    assert!(
      screen.text.contains("line 40\n") && !screen.text.contains("line 12\n"),
      "{screen:?}"
    );
    assert!(
      screen.text.contains("with [hidden]") && !screen.text.contains("4711"),
      "{screen:?}"
    );
    assert!(screen.text.contains("More lines are above the screen"), "{screen:?}");
    assert!(
      more.text.contains("line 15\n") && !more.text.contains("line 12\n"),
      "{more:?}"
    );
    assert!(heard.text.contains("\nheard harbour."), "{heard:?}");
    let who = |types: &Types| matches!(types, Types::Agent(who) if who.helper.is_none());
    let types = set.screen.terminals[&set.chat].types.clone();
    assert!(who(&types), "{types:?}");
    set.until_types(|types| *types == Types::All).await;

    assert_eq!(set.wishes(Wish::TakeOver(id)).await, Answer::Done);
    set.turn(4).await;
    let [read, typed] = &set.answers()[6..] else { panic!() };
    assert!(!read.failed && read.text.contains("has taken it over"), "{read:?}");
    assert!(
      typed.failed && typed.text.contains("no agent can type there until they give it back"),
      "{typed:?}"
    );
    set.types(id, "mine\r").await;
    set.says(id, "heard mine.").await;
    assert_eq!(set.wishes(Wish::GiveBack(id)).await, Answer::Done);
    set.turn(5).await;
    set.says(id, "hears ended badly").await;
    let all = lines(&[set.view(id, None).await]);
    assert!(!all.iter().any(|line| line.contains("never")), "{all:?}");
  });
}

#[test]
fn terminal_is_told_only_if_each_secret_in_it_can_be_hidden() {
  let keys = Arc::new(MemoryKeys::default());
  with_shell_and(keys.clone(), async |near, _| {
    let types = |text: &str| Say::call("send_to_terminal", json!({"text": text}));
    let script = [
      Say::call("terminal_output", json!({})),
      types("say typed"),
      Say::text("Done."),
      Say::call("terminal_output", json!({})),
      Say::text("Done."),
    ];
    let mut set = Set::up(near, script).await;
    let folder = Path::new(&set.project)
      .file_name()
      .unwrap()
      .to_str()
      .unwrap()
      .to_owned();
    set.has_secret("TOKEN", &folder).await;
    keys.lock(true);
    let id = set.opens().await.id;
    set.types(id, &format!("say in {folder}\r")).await;
    set.says(id, &format!("in {folder}")).await;
    set.turn(1).await;
    set.says(id, "typed").await;
    let [read, typed] = &set.answers()[..] else { panic!() };
    assert!(
      read.failed && read.text.contains("cannot be read now") && read.text.contains("it is locked"),
      "{read:?}"
    );
    assert!(!typed.failed && typed.text.contains("It is typed."), "{typed:?}");
    for answer in [read, typed] {
      assert!(!answer.text.contains(&folder), "{answer:?}");
    }

    keys.lock(false);
    set.turn(2).await;
    let read = &set.answers()[2];
    assert!(read.text.contains("\nin [hidden]"), "{read:?}");
    assert!(
      read.text.contains("[hidden]`.") && !read.text.contains(&folder),
      "{read:?}"
    );
  });
}

#[test]
fn terminal_in_the_background_is_told_only_if_each_secret_in_it_can_be_hidden() {
  let keys = Arc::new(MemoryKeys::default());
  with_shell_and(keys.clone(), async |near, _| {
    let looks = || {
      [
        Say::call("task_output", json!({"task": 1})),
        Say::call("list_tasks", json!({})),
        Say::text("Done."),
      ]
    };
    let mut set = Set::up(near, [looks(), looks(), looks()].concat()).await;
    let folder = Path::new(&set.project).file_name().unwrap().to_str().unwrap();
    let folder = folder.to_owned();
    set.has_secret("TOKEN", &folder).await;
    keys.lock(true);
    let id = set.opens().await.id;
    set.types(id, &format!("say in {folder}\r")).await;
    set.types(id, "start waits\r").await;
    set.says(id, "waits is here").await;
    set.until_runs().await;
    let task = set.to_background(id, true).await;
    set.output(task, "waits is here").await;
    set.turn(1).await;
    let [read, listed] = &set.answers()[..] else { panic!() };
    assert!(
      read.failed && read.text.contains("cannot be read now") && read.text.contains("it is locked"),
      "{read:?}"
    );
    assert!(
      !listed.failed && listed.text.contains("Task 1 is running") && listed.text.contains("cannot be told now"),
      "{listed:?}"
    );
    for answer in [read, listed] {
      assert!(!answer.text.contains(&folder), "{answer:?}");
    }

    keys.lock(false);
    set.turn(2).await;
    let [read, listed] = &set.answers()[2..] else { panic!() };
    assert!(
      read.text.contains("in [hidden]") && !read.text.contains(&folder),
      "{read:?}"
    );
    assert!(
      listed.text.contains("[hidden]`, started by the user") && !listed.text.contains(&folder),
      "{listed:?}"
    );

    // It stands in the command line, which was taken down before anybody called it a secret.
    set.has_secret("OTHER", "terminal_helper_that_plays").await;
    set.turn(3).await;
    // What the window shows is masked once more on its way there, and what the model gets is not.
    let asked = set.model.asked();
    let messages = asked.last().unwrap().body["messages"].as_array().unwrap().iter();
    let listed = messages.rev().find(|message| message["role"] == "tool").unwrap()["content"].to_string();
    assert!(
      listed.contains("[hidden]") && !listed.contains("helper_that_plays"),
      "{listed}"
    );
  });
}

#[test]
fn terminal_that_came_back_says_as_long_that_an_agent_types() {
  with_shell(async |near, _| {
    let types = |text: &str| Say::call("send_to_terminal", json!({"text": text}));
    let script = [
      types("run hears"),
      Say::text("Done."),
      types("harbour"),
      Say::text("Done."),
    ];
    let mut set = Set::up(near, script).await;
    let id = set.opens().await.id;
    set.turn(1).await;
    set.until_runs().await;
    let task = set.to_background(id, true).await;
    assert_eq!(opened(set.back(task).await).id, id);
    let types_again = Instant::now();
    set.turn(2).await;
    set.until_types(|types| matches!(types, Types::Agent(_))).await;
    set.until_types(|types| *types == Types::All).await;
    assert!(types_again.elapsed() >= Duration::from_secs(5));
  });
}

#[test]
fn terminal_is_typed_into_only_with_a_yes_for_this_one_and_this_time() {
  with_shell(async |near, _| {
    let types = |text: &str| Say::call("send_to_terminal", json!({"text": text}));
    let script = [
      types("say taken"),
      Say::text("Done."),
      types("say other"),
      Say::text("Done."),
      types("say third"),
      types("say third"),
      Say::text("Done."),
      Say::call("terminal_output", json!({})),
      types("say beside"),
      Say::text("Done."),
    ];
    let mut set = Set::up_in(Mode::Write, near, script).await;
    let (chat, account) = (set.chat, set.account.clone());
    let first = set.opens().await.id;
    set.screen.say(chat, &account, "Go.").await;
    let question = set.screen.until_asked(chat).await;
    let asked = set.screen.open[&chat].entries.iter();
    let mut asked = asked.filter_map(|entry| match &entry.what {
      What::Asked {
        question: Question::Approval(approval),
        ..
      } => Some(approval.clone()),
      _ => None,
    });
    let approval = asked.next_back().unwrap();
    let typed = vec![Typed::Text("say taken".into()), Typed::Key("Enter".into())];
    let typed = Part::Whole(typed);
    assert_eq!(approval.needs, [Need::Terminal { typed }]);
    assert!(approval.offers.is_empty());
    set.wishes(Wish::TakeOver(first)).await;
    set.screen.allow(chat, question).await;
    set.screen.until_ended(chat, 1).await;

    set.wishes(Wish::GiveBack(first)).await;
    set.screen.say(chat, &account, "Go.").await;
    let question = set.screen.until_asked(chat).await;
    let closes = Wish::Close {
      terminal: first,
      even_if_it_runs: true,
    };
    assert_eq!(set.wishes(closes).await, Answer::Done);
    let second = set.opens().await.id;
    set.screen.allow(chat, question).await;
    set.screen.until_ended(chat, 2).await;

    set.screen.say(chat, &account, "Go.").await;
    for _ in 0..2 {
      let question = set.screen.until_asked(chat).await;
      set.screen.allow(chat, question).await;
      set.screen.until(|screen| screen.open[&chat].asked().is_empty()).await;
    }
    set.screen.until_ended(chat, 3).await;
    let [taken, other, third, again] = &set.answers()[..] else {
      panic!()
    };
    assert!(taken.failed && taken.text.contains("has taken over"), "{taken:?}");
    assert!(
      other.failed && other.text.contains("has changed while the user was asked"),
      "{other:?}"
    );
    for typed in [third, again] {
      assert!(!typed.failed && typed.text.contains("\nthird"), "{typed:?}");
    }
    let shown = lines(&[set.view(second, None).await]);
    let says = shown.iter().filter(|line| line.contains("say "));
    assert!(
      says.clone().count() == 2 && says.clone().all(|line| line.ends_with("say third")),
      "{shown:?}"
    );

    set.chat = set.screen.begin(&set.project, Some(Mode::Autopilot)).await;
    set.screen.open(set.chat).await;
    set.turn(1).await;
    let answers = set.answers();
    assert_eq!(answers.len(), 2);
    for answer in answers {
      assert!(
        answer.failed && answer.text.contains("No terminal is open in this chat"),
        "{answer:?}"
      );
    }
  });
}

/// Only here one of our own programs can forbid us to end it.
#[cfg(windows)]
#[test]
fn terminal_tasks_that_do_not_end_are_all_named_and_keep_their_chat() {
  with_shell(async |near, stage| {
    let mut set = Set::up(near, []).await;
    let chat = set.chat;
    let mut stay = Vec::new();
    for place in [1, 3] {
      let id = set.opens().await.id;
      set.types(id, "start stays\r").await;
      set.says(id, "stays is here").await;
      let task = set.to_background(id, true).await;
      stay.push((task, started(stage, place).await));
    }
    let [(task, first), (_, second)] = stay[..] else {
      panic!()
    };
    for (ask, names_both) in [
      (Ask::StopTask { chat, task }, false),
      (Ask::Delete(chat), true),
      (Ask::StopAll, true),
    ] {
      let why = set.screen.refused(ask).await.told.sentence;
      assert!(why.contains(&format!("({first})")), "{why}");
      assert_eq!(why.contains(&format!("({second})")), names_both, "{why}");
    }
    set
      .until_tasks(|tasks| tasks.len() == 2 && tasks.iter().all(|task| task.state == TaskState::Running))
      .await;
    stage.kill(first);
    stage.kill(second);
    set
      .until_tasks(|tasks| tasks.len() == 2 && tasks.iter().all(|task| task.state.is_over()))
      .await;
    for ask in [Ask::StopAll, Ask::Delete(chat)] {
      set.screen.done(ask).await;
    }
  });
}
