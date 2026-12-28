use std::env;
use std::future::Future;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use simpleharness_core::hands::{Largest, Program};
use simpleharness_link::chat::ChatId;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::arguments::{By, Trials};
use super::trial::Trial;
use super::window::{Source, Trouble};
use agent::{About, Agent};
use apps::{App, Opened, UNSEEN, windows};
use keyboard::Keyboard;
pub use means::means;
use measure::{Tokens, counts};
use table::{Ran, Row, table};
use tasks::{ALL, Task};

mod agent;
mod apps;
mod by_hand;
mod keyboard;
mod means;
mod measure;
mod results;
mod table;
mod tasks;

const LIMIT: Duration = Duration::from_secs(5 * 60);
const LIMIT_OF_TESTS: &str = "SIMPLEHARNESS_SECONDS";

const NOTICE: &str = "\
The agent works in real apps on this computer now, and may use the mouse and the keyboard for that.
Leave them alone meanwhile: when you touch them it waits. A sign at the lower left says what it does, and Stop there ends
it. While it has the mouse Esc does too, and Ctrl+C in this window always.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
  pub apps: Vec<Program>,
  pub list: bool,
  /// `None` if the model sees no pictures.
  pub sees: Option<Largest>,
  pub without_input: bool,
}

#[derive(Default)]
struct Worked {
  took: Duration,
  is_late: bool,
  answer: String,
  /// `None` for an app of somebody else.
  chat: Option<ChatId>,
  tokens: Option<Tokens>,
  failed: bool,
  why_all_is_over: Option<&'static str>,
}

enum Doer<'a> {
  Agent(Agent<'a>),
  Hand { app: String },
}

fn limit() -> Duration {
  let set = env::var(LIMIT_OF_TESTS).ok().and_then(|seconds| seconds.parse().ok());
  set.map_or(LIMIT, Duration::from_secs)
}

pub async fn prove(trials: &Trials, source: &Source) -> Result<bool, Trouble> {
  let over = CancellationToken::new();
  let stop = over.clone();
  let _heard = AbortOnDropHandle::new(tokio::spawn(async move {
    // Windows ends us with the next Ctrl+C if nobody listens, and then nothing would be cleared away.
    while tokio::signal::ctrl_c().await.is_ok() {
      stop.cancel();
    }
  }));
  let mut keyboard = Keyboard::listen();
  let doer = match &trials.by {
    By::Agent { agent, list, .. } => Doer::Agent(Agent {
      actor: agent,
      source,
      list: *list,
      without_input: unseen(),
      about: About::ask(agent, source, &over).await?,
    }),
    By::Hand => {
      let which = "Which app does it, in which version and with which model? Write it in one line, for the table.";
      Doer::Hand {
        app: unless(&over, answer(&mut keyboard, which)).await??,
      }
    }
  };
  unless(&over, begin(trials, &mut keyboard)).await??;

  let row = |&number: &usize| Row {
    number,
    name: ALL[number - 1].name(),
    runs: Vec::new(),
  };
  let mut rows: Vec<Row> = trials.numbers.iter().map(row).collect();
  let runs = (0..rows.len()).flat_map(|row| (1..=trials.times).map(move |time| (row, time)));
  for (row, time) in runs {
    let row = &mut rows[row];
    let times = match trials.times {
      1 => String::new(),
      times => format!(", {time} of {times}"),
    };
    println!("\n=== {}. {}{times}", row.number, row.name);
    let (ran, goes_on) = run(ALL[row.number - 1], &doer, &mut keyboard, &over).await;
    match &ran.why_not {
      None => println!("\n=== done"),
      Some(why) => println!("\n=== not done: {why}"),
    }
    row.runs.push(ran);
    if !goes_on {
      break;
    }
  }

  let table = format!("{}\n{}", head(&doer, trials), table(&rows, trials.times));
  println!("\n{table}");
  let who = match &doer {
    Doer::Agent(agent) => agent.actor.who.name().to_lowercase().replace(' ', "-"),
    Doer::Hand { .. } => "by-hand".into(),
  };
  println!("It is also in `{}`.", table::write(&who, &table)?.display());
  let all = |row: &Row| row.runs.len() == trials.times && row.runs.iter().all(Ran::is_done);
  Ok(rows.iter().all(all))
}

fn unseen() -> bool {
  env::var_os(UNSEEN).is_some()
}

async fn unless<T>(over: &CancellationToken, work: impl Future<Output = T>) -> Result<T, Trouble> {
  tokio::select! {
    done = work => Ok(done),
    () = over.cancelled() => Err("It was stopped.".into()),
  }
}

async fn answer(keyboard: &mut Keyboard, question: &str) -> Result<String, Trouble> {
  let line = keyboard.ask(question).await;
  line.ok_or_else(|| "Nobody has pressed Enter, so nothing was begun.".into())
}

async fn begin(trials: &Trials, keyboard: &mut Keyboard) -> Result<(), Trouble> {
  let is_somebody_there = match &trials.by {
    By::Agent { asks_first, .. } => *asks_first,
    By::Hand => true,
  };
  if let By::Agent { asks_first: true, .. } = trials.by {
    answer(keyboard, &format!("{NOTICE}\n\nPress Enter to begin.")).await?;
  }
  let mut in_use: Vec<String> = Vec::new();
  for number in &trials.numbers {
    let apps = ALL[number - 1].apps(Path::new(""));
    for why in apps.iter().filter_map(|app| app.in_use()) {
      if !in_use.contains(&why.advice) {
        in_use.push(why.advice);
      }
    }
  }
  if !in_use.is_empty() {
    println!("\n{}", in_use.join("\n"));
    println!("A task does not begin while one of its apps is in use.");
    if is_somebody_there {
      answer(keyboard, "Press Enter to go on.").await?;
    }
  }
  Ok(())
}

async fn run(task: &dyn Task, doer: &Doer<'_>, keyboard: &mut Keyboard, over: &CancellationToken) -> (Ran, bool) {
  if let Some(used) = task.apps(Path::new("")).iter().find_map(|app| app.in_use()) {
    println!("{}", used.advice);
    return (Ran::not_done(used.for_table), true);
  }
  for name in that_take_more_in(task) {
    println!(
      "Open nothing in {name} until this task is over. It can come into the same window and is then closed with it, saved or \
       not."
    );
  }
  let (trial, folder) = match Trial::begin().and_then(|trial| trial.folder().map(|folder| (trial, folder))) {
    Ok(begun) => begun,
    Err(why) => {
      println!("A folder for the task could not be made: {why}.");
      return (Ran::not_done("It could not be prepared."), false);
    }
  };
  let mut opened = Opened::new(unseen(), folder);
  let worked = unless(over, work(task, doer, keyboard, &trial, &mut opened)).await;
  // While it works it could open an app again.
  let place = trial.stop().await;
  let done = match worked {
    Err(_) => (Ran::not_done("It was stopped."), false),
    Ok(Err(Broken {
      for_table,
      why,
      goes_on,
    })) => {
      println!("\n{why}");
      (Ran::not_done(for_table), goes_on)
    }
    Ok(Ok((worked, judged))) => {
      let goes_on = worked.why_all_is_over.is_none();
      (measured(task, &trial, worked, judged), goes_on)
    }
  };
  let closed = opened.close().await;
  for name in closed.still_open {
    println!("{name} still has a window that this did not open or could not close. Look whether you need it.");
  }
  match closed.tabs {
    None => {}
    Some(Ok(folder)) => println!(
      "What Notepad has kept of its tabs since the task began is now in `{}`. If you have opened one meanwhile, what it \
       kept of that is in there too.",
      folder.display()
    ),
    Some(Err(why)) => {
      println!("What Notepad has kept of its tabs since the task began could not be moved away: {why}.")
    }
  }
  let removed = match place {
    Ok(place) => trial.remove(place).await,
    Err(left) => Err(left),
  };
  if let Err(left) = removed {
    println!("\n{left}");
  }
  done
}

fn that_take_more_in(task: &dyn Task) -> Vec<&'static str> {
  let mut apps = task.apps(Path::new(""));
  apps.retain(App::ends_with_all_its_windows);
  apps.iter().map(|app| app.name).collect()
}

struct Broken {
  for_table: String,
  why: String,
  goes_on: bool,
}

async fn work(
  task: &dyn Task,
  doer: &Doer<'_>,
  keyboard: &mut Keyboard,
  trial: &Trial,
  opened: &mut Opened,
) -> Result<(Worked, Result<(), String>), Broken> {
  let not_prepared = |why: &dyn std::fmt::Display| Broken {
    for_table: "It could not be prepared.".into(),
    why: why.to_string(),
    goes_on: true,
  };
  let folder = trial.files().map_err(|why| not_prepared(&why))?;
  task.prepare(&folder).map_err(|why| not_prepared(&why))?;
  let mut windows = Vec::new();
  for app in task.apps(&folder) {
    windows.push(opened.open(&app).await.map_err(|why| Broken {
      for_table: format!("{} did not start.", app.name),
      why,
      goes_on: true,
    })?);
  }
  if let (true, [behind, .., front]) = (task.covers_the_first(), &*windows) {
    windows::cover(*front, *behind).map_err(|why| not_prepared(&why))?;
  }
  let worked = match doer {
    Doer::Agent(agent) => agent.work(task, trial, &folder).await.map_err(|why| Broken {
      for_table: "The agent could not be asked.".into(),
      why: why.to_string(),
      goes_on: true,
    })?,
    Doer::Hand { .. } => by_hand::work(keyboard, task, &folder).await.ok_or_else(|| Broken {
      for_table: "Nobody has said when it was over.".into(),
      why: "Nobody is at the keyboard.".into(),
      goes_on: false,
    })?,
  };
  let judged = task.judge(&folder, &worked.answer);
  Ok((worked, judged))
}

fn measured(task: &dyn Task, trial: &Trial, worked: Worked, judged: Result<(), String>) -> Ran {
  let counts = worked.chat.map(|chat| {
    let log = trial.log(chat).unwrap_or_else(|why| {
      println!("The tool log cannot be read: {why}.");
      Vec::new()
    });
    counts(&log)
  });
  // A script can work out by itself what the answer is to be, and such a call has not failed.
  let has_used_the_app = counts.as_ref().is_none_or(|counts| counts.inputs() > 0);
  let why_not = match judged {
    _ if worked.is_late => Some("It was not over in time.".into()),
    Ok(()) if task.is_a_question() && !has_used_the_app => Some("It has answered without the app.".into()),
    Ok(()) => None,
    Err(why) => Some(match (worked.why_all_is_over, worked.failed) {
      (Some(over), _) => format!("{over} {why}"),
      (None, true) => format!("The agent failed. {why}"),
      (None, false) => why,
    }),
  };
  Ran {
    why_not,
    seconds: Some(worked.took.as_secs_f64()),
    counts,
    tokens: worked.tokens,
  }
}

fn head(doer: &Doer, trials: &Trials) -> String {
  let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M");
  let times = match trials.times {
    1 => "once".into(),
    times => format!("{times} times, and the numbers are the middle ones"),
  };
  let each = format!("- each task {times}, with at most {} seconds", limit().as_secs());
  match doer {
    Doer::Hand { app } => format!("# Computer use by hand: {app}\n\n- {now}\n{each}\n"),
    Doer::Agent(agent) => {
      let version = agent.about.version.as_ref().map(|version| format!(" {version}"));
      let sees = match agent.about.sees {
        Some(Largest { side, pixels }) => format!("pictures of at most {pixels} pixels, {side} on a side"),
        None => "no pictures".into(),
      };
      format!(
        "# Computer use: {}{}\n\n- {now}\n- model: {}\n- it writes {} and gets {sees}\n{each}\n",
        agent.actor.who.name(),
        version.unwrap_or_default(),
        agent.about.model,
        if agent.list { "a list of actions" } else { "a script" }
      )
    }
  }
}

#[cfg(test)]
mod tests {
  use std::fs;

  use serde_json::{Value, json};

  use super::super::arguments::TASKS;
  use super::*;

  #[test]
  fn prove_computer_takes_no_answer_of_an_agent_that_has_done_nothing_in_the_app() {
    let trial = Trial::begin().unwrap();
    let calls = trial.data().join("calls");
    fs::create_dir_all(&calls).unwrap();
    let chat = ChatId::default();
    let judged = |number: usize, actions: Value| {
      let call = json!({
        "time": 0, "agent": "DeepSeek", "tool": "computer", "arguments": {"code": "show(Math.sqrt(73620483 * 48205917) / 7919)"},
        "answer": "7522.793879741174", "failed": false, "actions": actions,
      });
      fs::write(calls.join(format!("{chat}.jsonl")), format!("{call}\n")).unwrap();
      let worked = Worked {
        chat: Some(chat),
        ..Worked::default()
      };
      measured(ALL[number - 1], &trial, worked, Ok(())).why_not
    };
    let started = json!({"app": "Calculator", "what": "start", "done": null});
    let pressed = json!({"app": "Calculator", "what": "press 3", "done": {"way": "control", "arrived": true}});
    let questions: Vec<usize> = (1..=TASKS).filter(|number| ALL[number - 1].is_a_question()).collect();
    assert_eq!(questions, [3, 9]);
    for number in questions {
      for nothing in [json!([]), json!([started])] {
        assert_eq!(&*judged(number, nothing).unwrap(), "It has answered without the app.");
      }
      assert_eq!(judged(number, json!([started, pressed])), None);
    }
    // Whether it is done is seen by its file.
    assert_eq!(judged(1, json!([])), None);
  }

  #[test]
  fn prove_computer_warns_before_each_task_that_could_close_what_the_person_opens() {
    let warned = ALL.map(that_take_more_in).concat();
    assert_eq!(warned, ["Notepad", "Notepad", "Calculator", "Paint", "Notepad"]);
  }
}
