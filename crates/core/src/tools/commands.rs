use std::io;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tokio::time::sleep;

use super::ToolDefinition;
use super::approval::Need;
use super::path::{Place, plain, shortened};
use super::search;
use super::steered::Steered;
use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Tool};
use crate::hidden::Hidden;
use crate::process::{Launch, find};
use crate::question::Who;
use crate::scripts::uses::{QUIET_GIT, known};
use crate::secrets::{Named, Secrets};
use crate::tasks::wake::Wake;
use crate::tasks::{Order, Task, TaskError, TaskState, Tasks, now};

mod check;
pub mod shell;

pub use check::RunCheck;

use shell::{ABOUT, COMPUTER, LONGEST_COMMAND, MISSING, SYSTEM, Shell, Shells, where_nobody_answers};

/// In milliseconds.
const WAIT: u64 = 120_000;
const LONGEST_WAIT: u64 = 600_000;
const NAMED_AFTERWARDS: usize = 10;
const NEVER: &str = "never";

/// Between the two stands what is particular to the shells.
const RUN_COMMAND: [&str; 2] = [
  "\
The answer has the exit code, the time and what was printed, \
stdout and stderr together; of a long output you get the beginning and the end.
- Each call has a new shell. A folder or variable set in an earlier call is not set any more; use `workdir`.",
  "\
- A command that takes longer than `timeout` is not ended. It goes on as a background task, and so does whatever a \
command leaves running. So does one that you wait for when the user writes to you meanwhile: its answer comes early and \
says so. Read what they want, and do not start that command again.
- Start servers, watchers and other things that do not end with `run_in_background`. `task_output` reads what they \
print.
- When a background task ends you are told, with what it has printed, also when your turn is over by then. So if nothing \
else is left to do, say what you wait for and end your turn: you go on when it has ended. With `wake` you are told of lines \
that it prints as well, or of nothing.
- Nobody can answer a question of the command, so give it all it needs, such as `git commit -m`. Only a command \
started with `run_in_background` can be typed into, with `send_to_task`.
- The input of such a background command stays open. One that reads it to its end, like `sort`, or `rg` without a path, \
waits until `send_to_task` closes it.
- Use file tools to read, search or change files. Rename, move or delete text files with `apply_patch`, never with \
Remove-Item, del, rm or mv. Builds, git and formatters are fine.",
];
const TASK_OUTPUT: &str = "\
Reads what a background task has printed since you last read it, and says whether it still runs. Of much output you \
get the beginning and the end. It answers at once unless you say what to wait for. When the task ends you are told \
anyway, so wait for that only if you need it within this turn, and never ask again and again. If you do not have what was read before, read `from_start`.";
const SEND_TO_TASK: &str = "\
Types into a background task that was started with `run_in_background`, as if at its keyboard. Read what it answers \
with `task_output`. For a command that reads its input to the end, `close_input` is that end. Keys such as Ctrl+C \
cannot be sent; `stop_task` ends a task.";
const LIST_TASKS: &str = "\
Lists the background tasks of this chat, those that run and the last ones that are over. The user and other agents in \
this chat may have started or stopped some of them.";

const LET_GO_OF_COMMAND: &str = " You were let go before its time because the user has written to you: read that first. The command was \
                                 not stopped, so do not start it again. You can end your turn while it runs.";
const LET_GO_OF_TASK: &str = " You were let go before that because the user has written to you: read that first.";

fn wait(asked: Option<u64>) -> Duration {
  Duration::from_millis(asked.unwrap_or(WAIT).min(LONGEST_WAIT))
}

async fn is_let_go_after(at_most: Duration, steered: Steered, is_let_go: &mut bool) {
  tokio::select! {
    () = sleep(at_most) => {}
    () = steered.lets_go() => *is_let_go = true,
  }
}

pub struct RunCommand {
  tasks: Tasks,
  shells: Shells,
  secrets: Secrets,
}

impl RunCommand {
  /// `tasks` has to hide what `secrets` gives.
  pub fn new(tasks: Tasks, shells: Shells, secrets: Secrets) -> Self {
    Self { tasks, shells, secrets }
  }
}

async fn with_secrets(launch: Launch, secrets: &Secrets, wanted: Vec<Named>) -> Result<Launch, String> {
  let taken = secrets.take(wanted).await?;
  Ok(
    taken
      .into_iter()
      .fold(launch, |launch, (name, value)| launch.env(name, value.reveal())),
  )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
  command: String,
  description: Option<String>,
  workdir: Option<String>,
  shell: Option<Shell>,
  timeout: Option<u64>,
  run_in_background: Option<bool>,
  wake: Option<String>,
  #[serde(default)]
  secrets: Vec<String>,
}

impl Tool for RunCommand {
  fn definition(&self) -> ToolDefinition {
    let [before, after] = RUN_COMMAND;
    let names = self.shells.names();
    let shells: Vec<_> = names.iter().map(|(name, what)| format!("`{name}`: {what}")).collect();
    let names: Vec<_> = names.iter().map(|(name, _)| name).collect();
    let mut definition = ToolDefinition {
      name: "run_command".into(),
      description: format!("Runs a command in a shell on the user's {COMPUTER}. {before}\n{ABOUT}\n{after}"),
      parameters: json!({
        "type": "object",
        "properties": {
          "command": {"type": "string"},
          "description": {
            "type": "string",
            "description": "What it does, in five to ten words, for the user: \"Runs the tests of the parser\".",
          },
          "workdir": {
            "type": "string",
            "description": "The folder to run it in, relative to the workspace or absolute. The workspace if left out.",
          },
          "shell": {
            "type": "string",
            "enum": names,
            "description": format!("{}. `{}` if left out.", shells.join(", "), Shell::default().name().to_lowercase()),
          },
          "timeout": {
            "type": "integer",
            "minimum": 0,
            "maximum": LONGEST_WAIT,
            "description": format!("How long to wait for its end, in milliseconds. {WAIT} if left out."),
          },
          "run_in_background": {"type": "boolean", "description": "Do not wait for it at all."},
          "wake": {
            "type": "string",
            "description": format!(
              "What you are told of it while it runs in the background, besides its end: a regular expression, as `search` \
               takes it, for the lines that you want to hear of as soon as they are printed, such as `Listening on|error`. \
               `{NEVER}`: nothing, not even its end."
            ),
          },
        },
        "required": ["command"],
        "additionalProperties": false,
      }),
    };
    if let Some(secrets) = told_of(&self.secrets) {
      definition.parameters["properties"]["secrets"] = secrets;
    }
    definition
  }

  /// Nobody knows what a command does to the files, so changes wait for it until it goes to the background.
  fn changes_files(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let run: Run = arguments(call.arguments)?;
    if run.command.trim().is_empty() {
      return Err("`command` is empty. Give the command to run.".into());
    }
    let shell = run.shell.unwrap_or_default();
    let length = shell.length_of(&run.command);
    if length > LONGEST_COMMAND {
      return Err(format!(
        "The command has about {length} characters, and {SYSTEM} takes no more than {LONGEST_COMMAND}. Write it into a \
         file with `write_file` and run that."
      ));
    }
    let place = call.workspace.find(run.workdir.as_deref().unwrap_or("."))?;
    // What is outside the workspace is not looked at before the person has said yes.
    if !place.outside {
      is_folder(&place)?;
    }
    let background = run.run_in_background.unwrap_or(false);
    let wake = wake(run.wake.as_deref())?;
    let folder = plain(&place.full);
    let launch = self
      .shells
      .launch(shell, &run.command, Path::new(&folder), background)
      .ok_or(MISSING)?;
    let order = Order {
      who: call.who.clone(),
      call: call.id.into(),
      command: run.command.clone(),
      shell: shell.name().into(),
      folder,
      description: run.description,
      background,
      ends_what_it_leaves: false,
    };
    let need = Need::Command {
      command: run.command,
      shell: shell.name().into(),
      folder: place.full.clone(),
      background,
    };
    let wanted = self.secrets.find(&run.secrets)?;
    let needs = [need].into_iter().chain(wanted.iter().cloned().map(Need::Secret));
    let (tasks, secrets, wait) = (self.tasks.clone(), self.secrets.clone(), wait(run.timeout));
    let steered = call.steered.clone();
    Ok(Plan {
      needs: needs.collect(),
      act: Act::run(async move {
        is_folder(&place)?;
        let launch = with_secrets(launch, &secrets, wanted).await?;
        let front = tasks
          .start(launch, order)
          .map_err(|error| format!("The command could not be started: {error}."))?;
        if background {
          let id = front.task.id;
          let woken = woken(&tasks, &front.task, wake);
          return Ok(
            format!(
              "It runs in the background, as task {id}.{woken} `task_output` reads what it prints, `send_to_task` types \
               into it, and `stop_task` ends it."
            )
            .into(),
          );
        }
        let mut is_let_go = false;
        let task = front.wait_until(is_let_go_after(wait, steered, &mut is_let_go)).await;
        let printed = tasks.read(&task, &task.who, false).await;
        let woken = match (&task.state, &wake) {
          (TaskState::Running, _) | (TaskState::LeftRunning { .. }, Wake::With(_)) => woken(&tasks, &task, wake),
          _ => String::new(),
        };
        let let_go = match task.state {
          TaskState::Running if is_let_go => LET_GO_OF_COMMAND,
          _ => "",
        };
        let said = with_output(came_back(&task) + &woken + let_go, printed, "It printed nothing.");
        match task.state {
          TaskState::Running | TaskState::LeftRunning { code: 0, .. } | TaskState::Ended { code: 0, .. } => {
            Ok(said.into())
          }
          _ => Err(said),
        }
      }),
    })
  }
}

/// For a command in JavaScript, which has no shell: whatever stands in an argument is a part of that argument.
pub struct RunProgram {
  /// They have to hide what `secrets` gives.
  pub tasks: Tasks,
  pub secrets: Secrets,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
  program: String,
  args: Vec<String>,
  /// Made of the two, for whoever reads the log.
  #[serde(rename = "command")]
  _command: Option<String>,
  workdir: Option<String>,
  timeout: Option<u64>,
  run_in_background: Option<bool>,
  #[serde(default)]
  secrets: Vec<String>,
}

impl Tool for RunProgram {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "run_command".into(),
      description: "Runs a program without a shell, for a command in JavaScript.".into(),
      parameters: json!({"type": "object"}),
    }
  }

  fn changes_files(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Start {
      program,
      args,
      workdir,
      timeout,
      run_in_background,
      secrets,
      ..
    } = arguments(call.arguments)?;
    let words: Vec<_> = [program].into_iter().chain(args).collect();
    let command = command_line(&words);
    if command.encode_utf16().count() > LONGEST_COMMAND {
      return Err(format!(
        "This has more than {LONGEST_COMMAND} characters, and {SYSTEM} starts nothing with so many. Write a part of it into a file."
      ));
    }
    let place = call.workspace.find(workdir.as_deref().unwrap_or("."))?;
    let background = run_in_background.unwrap_or(false);
    let need = Need::Program {
      words: words.clone(),
      shown: command,
      folder: place.clone(),
      background,
    };
    let order = Order {
      who: call.who.clone(),
      call: call.id.into(),
      command: shown_line(&words, self.secrets.hidden()),
      shell: String::new(),
      folder: plain(&place.full),
      description: None,
      background,
      ends_what_it_leaves: false,
    };
    let wanted = self.secrets.find(&secrets)?;
    let needs = [need].into_iter().chain(wanted.iter().cloned().map(Need::Secret));
    let (tasks, at_most) = (self.tasks.clone(), timeout.map(Duration::from_millis));
    let secrets = self.secrets.clone();
    Ok(Plan {
      needs: needs.collect(),
      act: Act::run(async move {
        is_folder(&place)?;
        let launch = without_a_shell(&words, &order.folder)?;
        let launch = with_secrets(launch, &secrets, wanted).await?;
        let front = tasks
          .start(launch, order)
          .map_err(|error| format!("The program could not be started: {error}."))?;
        let id = front.task.id;
        if background {
          return Ok(Answer {
            value: Some(json!({"code": null, "output": ""})),
            ..format!("It runs in the background, as task {id}.").into()
          });
        }
        let task = front.wait(at_most.unwrap_or(Duration::MAX)).await;
        if task.state == TaskState::Running {
          return Ok(Answer::too_much_for_a_script(format!(
            "It still runs after {}, and goes on in the background as task {id}.",
            ran_for(&task)
          )));
        }
        let (code, stopped) = match task.state {
          TaskState::LeftRunning { code, .. } | TaskState::Ended { code, .. } => (Some(code), false),
          _ => (None, true),
        };
        let output = tasks.read_for_script(id).await.unwrap_or_default();
        let printed = tasks.read(&task, &task.who, false).await;
        Ok(Answer {
          text: with_output(came_back(&task), printed, "It printed nothing."),
          failed: stopped || code != Some(0),
          value: Some(json!({"code": code, "output": output})),
          ..Answer::default()
        })
      }),
    })
  }
}

/// `None` without any, for then there is nothing to choose from.
fn told_of(secrets: &Secrets) -> Option<serde_json::Value> {
  let all = secrets.all();
  let lines = all.iter().map(|secret| match &*secret.purpose {
    "" => format!("- `{}`", secret.name),
    purpose => format!("- `{}`: {purpose}", secret.name),
  });
  let lines: Vec<_> = lines.collect();
  let names: Vec<_> = all.iter().map(|secret| &secret.name).collect();
  (!all.is_empty()).then(|| {
    json!({
      "type": "array",
      "items": {"type": "string", "enum": names},
      "description": format!(
        "Secrets of the user that this command needs. It finds each in the environment variable of the same name, `$env:NAME` in \
         PowerShell and `$NAME` in Bash, and no other command has it. You never see a value: where one is printed you read \
         `[hidden]`. Name only those that it needs, for the user is asked about each, and never write a value to a file or into \
         the command. There are:\n{}",
        lines.join("\n")
      ),
    })
  })
}

fn without_a_shell(words: &[String], folder: &str) -> Result<Launch, String> {
  let program = find(&words[0]).map_err(|error| format!("{error}."))?;
  let launch = Launch::new(program, Path::new(folder)).args(&words[1..]);
  // What `npm.cmd` starts, for one, `cmd.exe` would look for in this folder first.
  let launch = where_nobody_answers(launch).env("NoDefaultCurrentDirectoryInExePath", "1");
  let words: Vec<_> = words.iter().map(String::as_str).collect();
  Ok(match known(&words) {
    Some(_) => QUIET_GIT
      .into_iter()
      .fold(launch, |launch, (name, value)| launch.env(name, value)),
    None => launch,
  })
}

/// Only to be read: nothing takes it apart again.
pub(crate) fn command_line<'a>(words: impl IntoIterator<Item = &'a String>) -> String {
  let quoted = words.into_iter().map(|word| {
    let is_plain = |letter: char| letter.is_alphanumeric() || "-_./:=@+,~^%".contains(letter);
    match !word.is_empty() && word.chars().all(is_plain) {
      true => word.clone(),
      false => format!("\"{}\"", word.replace('"', "\\\"")),
    }
  });
  quoted.collect::<Vec<_>>().join(" ")
}

/// Word by word first, for a quoted value is written in another way.
pub(crate) fn shown_line(words: &[String], hidden: &Hidden) -> String {
  let words: Vec<_> = words.iter().map(|word| hidden.text(word.clone())).collect();
  hidden.text(command_line(&words))
}

fn wake(asked: Option<&str>) -> Result<Wake, String> {
  match asked {
    None | Some("") => Ok(Wake::AtItsEnd),
    Some(NEVER) => Ok(Wake::Never),
    Some(pattern) => search::of_lines(pattern).map(Wake::With),
  }
}

/// Says only what holds: where nobody listens, nobody is told.
fn woken(tasks: &Tasks, task: &Task, wake: Wake) -> String {
  let when = match (&wake, &task.state) {
    (Wake::With(_), TaskState::Running) => "when it prints a line that fits, and when it ends",
    (Wake::With(_), _) => "when it prints a line that fits",
    _ => "when it ends",
  };
  if !tasks.wakes(task.id, wake) {
    return String::new();
  }
  match task.who {
    Who { helper: Some(_), .. } => {
      format!(" You are told {when}, as long as you work; after that the one who gave you the task is told.")
    }
    _ => format!(" You are told {when}."),
  }
}

fn is_folder(place: &Place) -> Result<(), String> {
  match place.full.is_dir() {
    true => Ok(()),
    false => Err(format!(
      "There is no folder `{}` to run the command in.",
      shortened(&place.shown)
    )),
  }
}

fn came_back(task: &Task) -> String {
  let (id, time) = (task.id, ran_for(task));
  match task.state {
    TaskState::Running => format!(
      "It is still running after {time}, and goes on in the background as task {id}. `task_output` reads what it \
       prints from now on and can wait for its end, `stop_task` ends it. Nothing can be typed into it."
    ),
    TaskState::LeftRunning { code, at } => format!(
      "Exit code {code} after {}. Something that the command started is still running, in the background as task {id}. \
       `task_output` reads what it prints from now on, `stop_task` ends it.",
      long(at.saturating_sub(task.begun))
    ),
    TaskState::Ended { code, .. } => format!("Exit code {code} after {time}."),
    TaskState::Stopped { .. } => format!("The user stopped it after {time}. Ask them before you run it again."),
  }
}

fn stands(task: &Task) -> String {
  let time = ran_for(task);
  match task.state {
    TaskState::Running => format!("is running, for {time} so far"),
    TaskState::LeftRunning { code, .. } => {
      format!("ended with exit code {code}, and something that it started is still running, for {time} so far")
    }
    TaskState::Ended { code, .. } => format!("ended with exit code {code} after {time}"),
    TaskState::Stopped { .. } => format!("was stopped after {time}"),
  }
}

fn ran_for(task: &Task) -> String {
  let end = match task.state {
    TaskState::Ended { at, .. } | TaskState::Stopped { at } => at,
    _ => now(),
  };
  long(end.saturating_sub(task.begun))
}

pub(crate) fn long(milliseconds: u64) -> String {
  match milliseconds / 1000 {
    seconds @ ..60 => format!("{seconds}.{} s", milliseconds % 1000 / 100),
    seconds @ 60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
    seconds => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
  }
}

fn with_output(said: String, printed: io::Result<String>, nothing: &str) -> String {
  match printed {
    Ok(printed) if printed.trim().is_empty() => format!("{said} {nothing}"),
    Ok(printed) => format!("{said}\n\n{printed}"),
    Err(error) => format!("{said} What it printed cannot be read: {error}."),
  }
}

fn meant(tasks: &Tasks, id: u32) -> Result<Task, String> {
  if let Some(task) = tasks.get(id).filter(|task| task.background) {
    return Ok(task);
  }
  let list = tasks.watch();
  let running: Vec<_> = list
    .borrow()
    .iter()
    .filter(|task| task.background && !task.state.is_over())
    .map(|task| task.id.to_string())
    .collect();
  let running = match running.is_empty() {
    true => "None runs at the moment.".into(),
    false => format!("Those that run are {}.", running.join(", ")),
  };
  Err(format!(
    "This chat has no background task {id}. {running} `list_tasks` tells more."
  ))
}

pub struct TaskOutput(pub Tasks);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
  task: u32,
  from_start: Option<bool>,
  wait_for: Option<WaitFor>,
  timeout: Option<u64>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WaitFor {
  Output,
  End,
}

impl Tool for TaskOutput {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "task_output".into(),
      description: TASK_OUTPUT.into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "task": {"type": "integer", "description": "The number of the task."},
          "from_start": {
            "type": "boolean",
            "description": "Read all it has printed since it began, also what was read before.",
          },
          "wait_for": {
            "type": "string",
            "enum": ["output", "end"],
            "description": "`output` waits until there is something new, or the command has ended. `end` waits until the \
                            command has ended. If you were told that it has, and that something is still running, `end` waits \
                            for that.",
          },
          "timeout": {
            "type": "integer",
            "minimum": 0,
            "maximum": LONGEST_WAIT,
            "description": format!("How long to wait, in milliseconds. {WAIT} if left out. The task goes on after it."),
          },
        },
        "required": ["task"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let read: Read = arguments(call.arguments)?;
    let id = meant(&self.0, read.task)?.id;
    let (tasks, who, steered) = (self.0.clone(), call.who.clone(), call.steered.clone());
    let from_start = read.from_start.unwrap_or(false);
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(async move {
        let come = async {
          match read.wait_for {
            Some(WaitFor::Output) => tokio::select! {
              () = tasks.news(id, &who, from_start) => {}
              () = tasks.end(id, &who, from_start) => {}
            },
            Some(WaitFor::End) => tasks.end(id, &who, from_start).await,
            None => {}
          }
        };
        let mut is_let_go = false;
        tokio::select! {
          biased;
          () = come => {}
          () = is_let_go_after(wait(read.timeout), steered, &mut is_let_go) => {}
        }
        let task = meant(&tasks, id)?;
        let let_go = if is_let_go && !task.state.is_over() {
          LET_GO_OF_TASK
        } else {
          ""
        };
        let said = format!("Task {id} {}.{let_go}", stands(&task));
        let printed = tasks.read(&task, &who, from_start).await;
        Ok(with_output(said, printed, "It has printed nothing new.").into())
      }),
    })
  }
}

pub struct SendToTask(pub Tasks);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Send {
  task: u32,
  text: Option<String>,
  enter: Option<bool>,
  close_input: Option<bool>,
}

impl Tool for SendToTask {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "send_to_task".into(),
      description: SEND_TO_TASK.into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "task": {"type": "integer", "description": "The number of the task."},
          "text": {"type": "string", "description": "What to type."},
          "enter": {"type": "boolean", "description": "Press Enter after the text, which it does if this is left out."},
          "close_input": {
            "type": "boolean",
            "description": "Close its input after that. Nothing more can be typed then. It can be closed without a text.",
          },
        },
        "required": ["task"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Send {
      task,
      text,
      enter,
      close_input,
    } = arguments(call.arguments)?;
    let close = close_input.unwrap_or(false);
    let task = meant(&self.0, task)?;
    let id = task.id;
    if task.state.is_over() {
      return Err(format!(
        "Task {id} {}. Nothing can be typed into it any more.",
        stands(&task)
      ));
    }
    // To close the input is no reason to type an empty line first.
    let enter = enter.unwrap_or(text.as_ref().is_some_and(|text| !text.is_empty() || !close));
    let mut text = text.unwrap_or_default();
    if enter {
      text.push('\n');
    }
    if text.is_empty() && !close {
      return Err("There is nothing to type. Give a `text`, press `enter` or `close_input`.".into());
    }
    let tasks = self.0.clone();
    Ok(Plan {
      needs: vec![Need::Input {
        command: task.command,
        text: text.clone(),
        close,
      }],
      act: Act::run(async move {
        match tasks.type_into(id, text, close).await {
          Ok(()) => {
            let closed = if close { " Its input is closed now." } else { "" };
            Ok(format!("Task {id} got it.{closed} `task_output` reads what it answers.").into())
          }
          Err(TaskError::Closed) => Err(format!(
            "Nothing can be typed into task {id} any more, for its input is closed."
          )),
          Err(TaskError::NotRead) => Ok(
            format!(
              "It is typed, but task {id} has not read it so far. `task_output` tells what it does instead. Do not \
               type it again."
            )
            .into(),
          ),
          Err(TaskError::NoInput) => Err(format!(
            "Nothing can be typed into task {id}, since it was not started with `run_in_background`. End it with \
             `stop_task` and start it again with that."
          )),
          Err(error) => Err(format!("Nothing was typed into task {id}: {error}.")),
        }
      }),
    })
  }
}

pub struct ListTasks(pub Tasks);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

impl Tool for ListTasks {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "list_tasks".into(),
      description: LIST_TASKS.into(),
      parameters: json!({"type": "object", "properties": {}, "additionalProperties": false}),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Nothing {} = arguments(call.arguments)?;
    let tasks = self.0.clone();
    Ok(Plan {
      needs: Vec::new(),
      act: Act::look(move |_| Ok(listed(&tasks.watch().borrow()).into())),
    })
  }
}

pub(crate) fn first_line(command: &str) -> String {
  let command = command.trim();
  let first = command.lines().next().unwrap_or_default();
  let shown = &first[..first.floor_char_boundary(200)];
  let more = if shown.len() < command.len() { " ..." } else { "" };
  format!("`{shown}`{more}")
}

fn listed(tasks: &[Task]) -> String {
  let line = |task: &Task| {
    let what = task
      .description
      .as_deref()
      .map(|what| format!(" ({what})"))
      .unwrap_or_default();
    format!(
      "- Task {} {}: {}{what}. {} in `{}`, started by {}.\n",
      task.id,
      stands(task),
      first_line(&task.command),
      task.shell,
      task.folder,
      task.who.agent
    )
  };
  let (over, running): (Vec<_>, Vec<_>) = tasks
    .iter()
    .filter(|task| task.background)
    .partition(|task| task.state.is_over());
  if running.is_empty() && over.is_empty() {
    return "There are no background tasks in this chat.".into();
  }
  let last = over.iter().rev().take(NAMED_AFTERWARDS);
  let lines: String = running.iter().chain(last).map(|task| line(task)).collect();
  lines.trim_end().into()
}

pub struct StopTask(pub Tasks);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
  task: u32,
}

impl Tool for StopTask {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "stop_task".into(),
      description: "Ends a background task with everything it started. What it printed can still be read.".into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "task": {"type": "integer", "description": "The number of the task."},
        },
        "required": ["task"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Stop { task } = arguments(call.arguments)?;
    let before = meant(&self.0, task)?;
    let id = before.id;
    let tasks = self.0.clone();
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(async move {
        if before.state.is_over() {
          return Ok(format!("Nothing to do: task {id} {}.", stands(&before)).into());
        }
        match tasks.stop(id).await {
          Ok(task) => Ok(format!("Task {id} {}.", stands(&task)).into()),
          Err(error) => Err(format!("Task {id} cannot be stopped: {error}.")),
        }
      }),
    })
  }
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;

  use serde_json::Value;

  use super::*;
  use crate::question::Who;
  use crate::tools::path::Workspace;
  use crate::tools::tool::Actions;

  #[tokio::test]
  async fn commands_name_what_the_person_has_to_allow() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("src")).unwrap();
    let workspace = Workspace::open(folder.path(), &[], None).unwrap();
    let who = Who {
      agent: "tester".into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    let needs = |tool: &dyn Tool, arguments: Value| {
      let call = Call {
        id: "1",
        who: &who,
        arguments: &arguments,
        workspace: &workspace,
        actions: &Actions::default(),
        known: &|_| None,
        account: None,
        given_up: &tokio_util::sync::CancellationToken::new(),
        asked_at: &std::sync::OnceLock::new(),
        script: None,
        steered: &Steered::default(),
      };
      tool.plan(&call).map(|plan| plan.needs)
    };
    let root = workspace.find(".").unwrap().full;
    let need = |shell: &str, folder: PathBuf, background| Need::Command {
      command: "echo x".into(),
      shell: shell.into(),
      folder,
      background,
    };

    let tasks = Tasks::new();
    let run = RunCommand::new(tasks.clone(), Shells::find(), Secrets::default());
    let [usual, other] = [Shell::default().name(), Shell::Bash.name()];
    let plain = needs(&run, json!({"command": "echo x"}));
    assert_eq!(plain, Ok(vec![need(usual, root.clone(), false)]));
    let in_bash = json!({"command": "echo x", "shell": "bash", "workdir": "src", "run_in_background": true});
    assert_eq!(needs(&run, in_bash), Ok(vec![need(other, root.join("src"), true)]));
    assert!(tasks.watch().borrow().is_empty());

    let asks = if cfg!(windows) { "Read-Host" } else { "read" };
    let launch = Shells::find()
      .launch(Shell::default(), asks, folder.path(), true)
      .unwrap();
    let order = Order {
      who: who.clone(),
      call: "1".into(),
      command: asks.into(),
      shell: usual.into(),
      folder: String::new(),
      description: None,
      background: true,
      ends_what_it_leaves: false,
    };
    let id = tasks.start(launch, order).unwrap().task.id;
    let input = |text: &str, close| {
      let (command, text) = (asks.into(), text.into());
      Ok(vec![Need::Input { command, text, close }])
    };
    let send = SendToTask(tasks.clone());
    assert_eq!(needs(&send, json!({"task": id, "text": "yes"})), input("yes\n", false));
    assert_eq!(
      needs(&send, json!({"task": id, "text": "yes", "enter": false})),
      input("yes", false)
    );
    let last = json!({"task": id, "text": "yes", "close_input": true});
    assert_eq!(needs(&send, last), input("yes\n", true));
    assert_eq!(needs(&send, json!({"task": id, "close_input": true})), input("", true));
    for tool in [&TaskOutput(tasks.clone()) as &dyn Tool, &StopTask(tasks.clone())] {
      assert_eq!(needs(tool, json!({"task": id})), Ok(Vec::new()));
    }
    assert_eq!(needs(&ListTasks(tasks), json!({})), Ok(Vec::new()));
  }
}
