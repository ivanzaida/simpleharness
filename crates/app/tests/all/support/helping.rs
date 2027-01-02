use serde_json::json;
use simpleharness_link::approval::{Approval, Need, Offer};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{Begun, Question, What};
use simpleharness_link::helper::{Left, OfHelper, Stopper, Terms};
use simpleharness_link::messages::Ask;
use simpleharness_link::project::Surroundings;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews, ToolCall};
use simpleharness_link::worktree::{Contents, WorktreeId};

use super::conversation::{Conversation, helper};
use super::scene::{CSV, FERRY_TIMES, begins, claude, codex, csv_server_runs, deepseek_flash, now, world_with};
use super::stage::Stage;
use super::worktrees::{contents, names};
use super::world::World;

pub const LAST_ROW: u32 = 1;
pub const WINTER: u32 = 2;
pub const ROUTES: u32 = 3;
pub const REVIEW: u32 = 4;

const ASKED: &str = "Fix the lost row, read the winter timetable and make the route search faster. Let helpers do them \
                     side by side.";
const APART: &str = "The three don’t touch each other, so three helpers build them, each in a worktree of its own.";
const WINTER_TASK: &str = "Read the winter timetable: its files have a second line of headings and times past \
                           midnight, such as 24:10. Write tests with the three files in tests/winter.";
const WINTER_PRINTED: &str = "test last_ferry_is_last ... FAILED\n\n  left: \"00:10\"\n right: \"23:40\"\n\ntest \
                              result: FAILED. 11 passed; 1 failed";

#[derive(Clone)]
pub struct Order<'o> {
  pub name: &'o str,
  pub by: Begun,
  pub task: &'o str,
  pub terms: Terms,
}

impl<'o> Order<'o> {
  pub fn of(name: &'o str, by: Begun) -> Self {
    Self {
      name,
      by,
      task: "Do what its name says.",
      terms: Terms {
        works_for: Some(claude()),
        in_background: true,
        ..Terms::default()
      },
    }
  }

  pub fn in_worktree(mut self, worktree: WorktreeId) -> Self {
    self.terms.worktree = Some(worktree);
    self
  }

  pub fn only_reads(mut self) -> Self {
    self.terms.read_only = true;
    self
  }

  pub fn waited_for(mut self) -> Self {
    self.terms.in_background = false;
    self
  }

  pub fn task(self, task: &'o str) -> Self {
    Self { task, ..self }
  }
}

pub fn delegates(chat: &mut Conversation, number: u32, order: &Order<'_>) {
  let call = format!("d{number}-{}", chat.last());
  chat.calls(&call, "delegate", json!({"name": order.name, "task": order.task}));
  chat.helps(
    number,
    HelperNews::Begun {
      by: order.by.clone(),
      name: order.name.to_owned(),
      task: order.task.to_owned(),
      call: call.clone(),
      terms: Box::new(order.terms.clone()),
    },
  );
  if order.terms.in_background {
    chat.gives(&call, "It works in the background.");
  }
}

fn path_of(chat: &Conversation, number: u32, path: &str) -> (String, String) {
  let begun = chat.entries.iter().rev().find_map(|entry| match &entry.what {
    What::Helped(Helped {
      helper,
      what: HelperNews::Begun { by, name, terms, .. },
    }) if *helper == number => Some((by.agent.clone(), name, terms.worktree.is_some())),
    _ => None,
  });
  let (agent, name, has_worktree) = begun.expect("the helper has begun");
  let path = match has_worktree {
    true => format!(r"{}\{}", folder_of(name), path.replace('/', r"\")),
    false => path.to_owned(),
  };
  (agent, path)
}

pub fn changes(chat: &mut Conversation, number: u32, path: &str, added: u64, removed: u64) {
  edits(chat, number, "elsewhere", path, Lines { added, removed });
}

fn edits(chat: &mut Conversation, number: u32, call: &str, path: &str, lines: Lines) {
  let (agent, path) = path_of(chat, number, path);
  chat.edits(
    call,
    Edited {
      path,
      from: None,
      how: How::Changed,
      lines: Some(lines),
      who: helper(&agent, "Claude Code", number),
    },
  );
}

pub fn at_its_limit(until: Option<u64>) -> Ended {
  Ended::Failed(Failure {
    kind: FailureKind::AtLimit { until },
    told: Told::said("The account is at its limit."),
  })
}

pub fn has_failed() -> Ended {
  Ended::Failed(Failure {
    kind: FailureKind::Other,
    told: Told::said("It ran out of words."),
  })
}

pub fn ended(chat: &mut Conversation, number: u32, how: Ended, by: Option<Stopper>) {
  if let Some(by) = by {
    chat.helps(number, HelperNews::StoppedBy(by));
  }
  chat.helps(number, HelperNews::Ended(how));
}

pub fn became(
  number: u32,
  order: &Order<'_>,
  how: Ended,
  by: Option<Stopper>,
  commits: &[&str],
  files: &[&str],
) -> What {
  let left = order.terms.worktree.map(|worktree| Left {
    worktree,
    folder: String::new(),
    branch: Some(order.name.to_owned()),
    is_unknown: false,
    commits: names(commits),
    unmerged: commits.len() as u64,
    lines: None,
    uncommitted: names(files),
  });
  let of = OfHelper {
    account_name: None,
    agent_alias: None,
    accounts: Vec::new(),
    free: None,
    helper: number,
    name: order.name.to_owned(),
    by: order.by.clone(),
    call: format!("d{number}"),
    begun: now() - 252_000,
    at: now(),
    worked: None,
    ended: how,
    stopped_by: by,
    left: left.map(Box::new),
    changed: names(&[]),
    may_have_changed_more: false,
    said: "Done.".to_owned(),
  };
  What::Woken(vec![of.into()])
}

pub fn asks_to_run(chat: &mut Conversation, number: u32, agent: &str, folder: &str, command: &str) -> u64 {
  let call = ToolCall {
    id: format!("r{number}-{command}"),
    tool: "run_command".to_owned(),
    arguments: json!({"command": command}),
  };
  let needs = vec![Need::Command {
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: folder.to_owned(),
    is_own_folder: true,
    background: false,
    secrets: Vec::new(),
  }];
  let question = Question::Approval(Approval {
    call,
    needs,
    changes: Vec::new(),
    offers: vec![Offer::Command(command.to_owned())],
  });
  chat.asks(helper(agent, "Claude Code", number), question)
}

pub fn folder_of(branch: &str) -> String {
  format!(r"{FERRY_TIMES}\.simpleharness\worktrees\{branch}")
}

pub fn with_lines(contents: Contents, added: u64, removed: u64) -> Contents {
  Contents {
    lines: Some(Lines { added, removed }),
    ..contents
  }
}

pub fn side_by_side() -> World {
  let last_row = Order::of("last-row", codex()).in_worktree(11);
  let winter = Order::of("winter", claude()).in_worktree(12).task(WINTER_TASK);
  let routes = Order::of("routes", deepseek_flash()).in_worktree(13);
  let review = Order::of("review of last-row", deepseek_flash()).only_reads();

  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said(ASKED);
  begins(&mut chat, &claude());
  for number in 0..9 {
    let path = format!("src/{number}.rs");
    chat.uses(&format!("a{number}"), "read_file", json!({"path": path}), "");
  }
  for number in 0..3 {
    chat.uses(
      &format!("s{number}"),
      "search",
      json!({"pattern": "row"}),
      "src/import/csv.rs",
    );
  }
  chat.wait(30);
  chat.text(APART);
  delegates(&mut chat, LAST_ROW, &last_row);
  changes(&mut chat, LAST_ROW, "src/import/csv.rs", 23, 1);
  delegates(&mut chat, WINTER, &winter);
  works_on_the_winter(&mut chat);
  delegates(&mut chat, ROUTES, &routes);
  changes(&mut chat, ROUTES, "src/routes.rs", 38, 12);
  chat.ends(Ended::Done);
  chat.wait(252);
  ended(&mut chat, LAST_ROW, Ended::Done, None);
  let commits = ["8597913 Keep a last line without a newline", "506288c Test it"];
  chat.add(became(LAST_ROW, &last_row, Ended::Done, None, &commits, &[]));
  begins(&mut chat, &claude());
  chat.wait(52);
  chat.text("Before I merge it, somebody else reads it.");
  delegates(&mut chat, REVIEW, &review);
  chat.ends(Ended::Done);
  chat.wait(48);
  asks_to_run(&mut chat, ROUTES, "DeepSeek", &folder_of("routes"), "cargo bench");
  chat.ends_at(now());

  let mut world = world_with(chat);
  world.has_worktree(
    11,
    CSV,
    Some(LAST_ROW),
    with_lines(contents("last-row", 2, 2, &[]), 23, 1),
  );
  world.has_worktree(
    12,
    CSV,
    Some(WINTER),
    with_lines(contents("winter", 2, 2, &["src/time.rs"]), 212, 40),
  );
  world.has_worktree(
    13,
    CSV,
    Some(ROUTES),
    with_lines(contents("routes", 0, 0, &["src/routes.rs"]), 38, 12),
  );
  world
}

fn works_on_the_winter(chat: &mut Conversation) {
  chat.as_helper(WINTER, |chat| {
    for number in 0..5 {
      let path = format!("tests/winter/{number}.csv");
      chat.uses(&format!("w{number}"), "read_file", json!({"path": path}), "");
    }
    chat.text(
      "The parser takes the second line of headings for a ferry. I’ll skip it by its first column, which is empty there.",
    );
    chat.calls("w-edit", "edit_file", json!({"path": "src/import/winter.rs"}));
    let lines = Lines { added: 64, removed: 9 };
    edits(chat, WINTER, "w-edit", "src/import/winter.rs", lines);
    chat.gives("w-edit", "Changed `src/import/winter.rs`.");
    let command = "cargo test winter";
    chat.calls("w-test", "run_command", json!({"command": command}));
    chat.runs(Task {
      id: 9,
      who: helper("Claude Code", "Claude Code", WINTER),
      call: "w-test".to_owned(),
      command: command.to_owned(),
      shell: "PowerShell".to_owned(),
      folder: folder_of("winter"),
      description: None,
      background: false,
      begun: chat.at,
      state: TaskState::Running,
      from_terminal: false,
    });
    chat.prints(9, WINTER_PRINTED);
    chat.wait(8);
    chat.is_over(9, 101);
    chat.fails("w-test", &format!("Exit code 101 after 8.0 s.\n\n{WINTER_PRINTED}"));
    chat.text("24:10 is read as 0:10 of the same day, so the last ferry goes first. The day has to go with the time.");
    chat.calls("w-time", "edit_file", json!({"path": "src/time.rs"}));
  });
  changes(chat, WINTER, "tests/winter.rs", 148, 31);
}

pub fn in_a_worktree() -> World {
  let mut world = world_with(csv_server_runs());
  world.has_worktree(1, CSV, None, contents("last-csv-row", 2, 2, &[]));
  let around = Surroundings {
    branch: Some("last-csv-row".to_owned()),
    instructions: vec!["AGENTS.md".to_owned()],
  };
  world.surroundings.insert(folder_of("last-csv-row"), around);
  world
}

pub fn went_on(stage: &Stage) -> Vec<(u32, Option<String>)> {
  stage.asked(|ask| match ask {
    Ask::GoOnHelper { helper, with, .. } => Some((*helper, with.as_ref().map(|with| with.account.clone()))),
    _ => None,
  })
}
