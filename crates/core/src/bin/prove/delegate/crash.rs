//! The window that is ended in the middle: a program of its own, which tells the one that started it what it hears.
//!
//! What it needs comes in a line over its stdin. The key of an account is in there, and so in no argument and in no
//! variable.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::{ExitCode, Stdio};
use std::thread;

use serde::{Deserialize, Serialize};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Entry};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Split};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::runtime::Builder;

use super::super::arguments::Actor;
use super::super::runner::{StandIns, local};
use super::super::window::{Source, Trouble, Window};
use super::{WINDOW, deny};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What the window has to do.
#[derive(Serialize, Deserialize)]
pub struct Orders {
  /// The folder of the runner.
  pub data: PathBuf,
  pub instead: StandIns,
  /// The first one gets the message, and the others can help it. Each with the address of its scripted model.
  pub agents: Vec<(Actor, Option<String>)>,
  pub source: Source,
  pub project: PathBuf,
  pub message: String,
}

/// A line of its stdout.
#[derive(Serialize, Deserialize)]
enum Told {
  Chat(ChatId),
  Entry(Box<Entry>),
  /// It cannot go on.
  Trouble(String),
}

/// The program itself.
pub fn run() -> ExitCode {
  let mut line = String::new();
  let read = io::stdin().lock().read_line(&mut line);
  let Some(orders) = read.ok().and_then(|_| serde_json::from_str(&line).ok()) else {
    eprintln!("This is the window of a proof, and only `prove` itself starts it.");
    return ExitCode::from(2);
  };
  // It goes with the one that started it. The runner would stay for it.
  thread::spawn(|| {
    let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
    std::process::exit(1)
  });
  let shown = match Builder::new_multi_thread().enable_all().build() {
    Ok(runtime) => runtime.block_on(show(orders)),
    Err(error) => Err(error.into()),
  };
  if let Err(trouble) = shown {
    let _ = tell(&Told::Trouble(trouble.to_string()));
  }
  ExitCode::FAILURE
}

/// Begins a chat and tells what happens in it, until somebody ends this program.
async fn show(orders: Orders) -> Result<(), Trouble> {
  let mut window = Window::open(&local(&orders.data, &orders.instead)?).await?;
  window.printer.quiet = true;
  let agents = orders.agents.iter().map(|(actor, address)| (actor, address.as_deref()));
  let accounts = window.hire_at(&agents.collect::<Vec<_>>(), &orders.source).await?;
  let chat = window.begin(&orders.project, Mode::Write).await?;
  tell(&Told::Chat(chat))?;
  window.say(&accounts[0], &orders.message).await?;
  let mut told = 0;
  loop {
    window
      .until(&mut deny, |window| window.view.entries.len() > told)
      .await?;
    for entry in &window.view.entries[told..] {
      tell(&Told::Entry(Box::new(entry.clone())))?;
    }
    told = window.view.entries.len();
  }
}

/// The line goes out at once: what is behind it may never come.
fn tell(told: &Told) -> io::Result<()> {
  let mut line = serde_json::to_vec(told)?;
  line.push(b'\n');
  let mut out = io::stdout().lock();
  out.write_all(&line)?;
  out.flush()
}

/// That program as the one that started it sees it. Dropping this ends it.
pub struct Crashing {
  program: Child,
  says: Split<BufReader<ChildStdout>>,
  /// It ends when this is closed.
  _orders: ChildStdin,
}

impl Crashing {
  /// Starts it, and waits until it has begun the chat.
  pub async fn start(orders: &Orders) -> Result<(Self, ChatId), Trouble> {
    let mut program = Command::new(std::env::current_exe()?)
      .arg(WINDOW)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .creation_flags(CREATE_NO_WINDOW)
      .kill_on_drop(true)
      .spawn()?;
    let (Some(mut stdin), Some(stdout)) = (program.stdin.take(), program.stdout.take()) else {
      return Err("The first window has no pipes.".into());
    };
    let mut line = serde_json::to_vec(orders)?;
    line.push(b'\n');
    stdin.write_all(&line).await?;
    stdin.flush().await?;
    let mut window = Self {
      program,
      says: BufReader::new(stdout).split(b'\n'),
      _orders: stdin,
    };
    match window.told().await? {
      Told::Chat(chat) => Ok((window, chat)),
      _ => Err("The first window has not said which chat it began.".into()),
    }
  }

  /// The next entry that it has heard. It can be dropped and called again without losing one.
  pub async fn hear(&mut self) -> Result<Entry, Trouble> {
    match self.told().await? {
      Told::Entry(entry) => Ok(*entry),
      _ => Err("The first window has begun a second chat.".into()),
    }
  }

  async fn told(&mut self) -> Result<Told, Trouble> {
    let line = self.says.next_segment().await?;
    let line = line.ok_or("The first window has ended by itself.")?;
    match serde_json::from_slice(&line)? {
      Told::Trouble(trouble) => Err(trouble.into()),
      told => Ok(told),
    }
  }

  /// Ends it at once, like a crash, and gives what it had still said. It is gone when this comes back.
  pub async fn crash(mut self) -> Result<Vec<Entry>, Trouble> {
    self.program.kill().await?;
    let mut entries = Vec::new();
    while let Some(line) = self.says.next_segment().await? {
      // The last line can be cut off.
      if let Ok(Told::Entry(entry)) = serde_json::from_slice(&line) {
        entries.push(*entry);
      }
    }
    Ok(entries)
  }
}
