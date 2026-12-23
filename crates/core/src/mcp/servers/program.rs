//! A server that is a program on this computer: started in a job of its own, and spoken with over its pipes, one message
//! per line.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, CreationFlags, JobObject, KillOnDrop};
use rmcp::RoleClient;
use rmcp::service::{RxJsonRpcMessage, TxJsonRpcMessage};
use rmcp::transport::Transport;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::message;
use super::values::{Hidden, Tail};
use crate::secret::Secret;
use crate::{halves, process};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// A picture or a document comes as one line. A program that never ends its line would otherwise fill the memory.
const LONGEST_LINE: usize = 32 * 1024 * 1024;
/// How long a program may take to end once we have hung up, and its pipes to close once it is gone.
const LINGER: Duration = Duration::from_secs(2);

/// What to start. It has no `Debug`: its environment holds keys.
pub struct Launch<'a> {
  pub command: &'a str,
  pub arguments: &'a [String],
  /// `None` is the person's own folder.
  pub folder: Option<&'a str>,
  pub environment: Vec<(String, Secret)>,
}

/// The messages of a program that runs. Dropping it closes the program's stdin, which asks it to end.
pub struct Pipe {
  stdout: BufReader<ChildStdout>,
  /// What has been read of the next line. It stays here when [`Transport::receive`] is dropped halfway.
  line: Vec<u8>,
  input: Option<mpsc::Sender<String>>,
  hung_up: Option<oneshot::Sender<String>>,
  /// Something outside the program's job holds the pipe open, and nobody is left who would write to it.
  silent: CancellationToken,
  written: Arc<Mutex<Tail>>,
  hidden: Hidden,
}

/// How a program ended, both in words for the person.
pub struct End {
  pub why: String,
  /// The end of what it wrote about itself.
  pub output: String,
}

/// The program itself. Dropping this ends it at once, with everything it started.
pub type Guard = AbortOnDropHandle<End>;

/// Starts the program. It blocks for a moment and has to be called inside tokio. The error is for the person.
pub fn start(launch: Launch, hidden: Hidden) -> Result<(Pipe, Guard), String> {
  let folder = match launch.folder {
    Some(folder) => PathBuf::from(folder),
    None => std::env::home_dir().ok_or("Windows does not say where your user folder is. Name a folder to start in.")?,
  };
  if !folder.is_absolute() || !folder.is_dir() {
    return Err(format!(
      "The folder to start in, `{}`, does not exist. Give its full path.",
      folder.display()
    ));
  }
  let path = launch
    .environment
    .iter()
    // Windows does not tell `Path` and `PATH` apart.
    .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
    .map(|(_, path)| OsString::from(path.reveal()))
    .or_else(|| std::env::var_os("PATH"))
    .unwrap_or_default();
  let program = locate(launch.command, &folder, &path).ok_or_else(|| {
    format!(
      "There is no program `{}`. Check the command: it is a full path, or a name that is in the PATH.",
      launch.command
    )
  })?;

  let mut command = Command::new(program);
  command
    .args(launch.arguments)
    .current_dir(&folder)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    // A script like `npx.cmd` runs plain `node`, which `cmd.exe` would look for in the current folder first.
    .env("NoDefaultCurrentDirectoryInExePath", "1")
    .envs(launch.environment.iter().map(|(name, value)| (name, value.reveal())));
  let mut child = CommandWrap::from(command)
    .wrap(CreationFlags(CREATE_NO_WINDOW))
    // The job ends the whole tree when its last handle closes, so also when we crash.
    .wrap(KillOnDrop)
    .wrap(JobObject)
    .spawn()
    .map_err(|error| match process::too_deep(&folder, &error) {
      Some(too_deep) => format!("{too_deep}."),
      None => hidden.text(format!("`{}` did not start: {error}.", launch.command)),
    })?;

  let stdin = child.stdin().take().expect("stdin was piped above");
  let stdout = child.stdout().take().expect("stdout was piped above");
  let stderr = child.stderr().take().expect("stderr was piped above");
  let written = Arc::new(Mutex::new(Tail::new(hidden.clone())));
  let (input, messages) = mpsc::channel(64);
  let (hang_up, hung_up) = oneshot::channel();
  let silent = CancellationToken::new();
  let pipe = Pipe {
    stdout: BufReader::new(stdout),
    line: Vec::new(),
    input: Some(input),
    hung_up: Some(hang_up),
    silent: silent.clone(),
    written: written.clone(),
    hidden,
  };
  let guard = watch(Watched {
    child,
    hung_up,
    silent,
    writer: AbortOnDropHandle::new(tokio::spawn(write(stdin, messages))),
    errors: AbortOnDropHandle::new(tokio::spawn(read_errors(stderr, written.clone()))),
    written,
  });
  Ok((pipe, AbortOnDropHandle::new(tokio::spawn(guard))))
}

/// A name in the PATH, or a path, which may leave out its ending like in a shell.
fn locate(command: &str, folder: &Path, path: &std::ffi::OsStr) -> Option<PathBuf> {
  let given = Path::new(command);
  let runs = |file: &Path| {
    let ending = file.extension().unwrap_or_default();
    ["exe", "cmd", "bat", "com"]
      .iter()
      .any(|known| ending.eq_ignore_ascii_case(known))
  };
  let is_name = given.components().count() == 1 && !given.is_absolute();
  if is_name && !runs(given) {
    return process::find_in(command, path).ok();
  }
  let folders = match is_name {
    // A relative folder would mean whichever one we happen to be in.
    true => std::env::split_paths(path)
      .filter(|folder| folder.is_absolute())
      .collect(),
    false => vec![folder.to_owned()],
  };
  folders
    .into_iter()
    .map(|folder| folder.join(given))
    .flat_map(|file| {
      let endings = ["exe", "cmd"].map(|ending| format!("{}.{ending}", file.display()).into());
      [file].into_iter().chain(endings)
    })
    .find(|file| runs(file) && file.is_file())
}

/// What belongs to a program that runs, beside its messages.
struct Watched {
  child: Box<dyn ChildWrapper>,
  hung_up: oneshot::Receiver<String>,
  silent: CancellationToken,
  writer: AbortOnDropHandle<()>,
  errors: AbortOnDropHandle<()>,
  written: Arc<Mutex<Tail>>,
}

/// Waits until the program ends or we hang up, and then ends all that is left of it.
async fn watch(mut program: Watched) -> End {
  let (reason, status) = tokio::select! {
    // The inner child is the program alone; the job would wait for everything it started.
    status = program.child.inner_mut().wait() => (None, status.ok()),
    reason = &mut program.hung_up => {
      // Its stdin is closed now, by which a server knows that it is no longer needed.
      let status = timeout(LINGER, program.child.inner_mut().wait()).await;
      (reason.ok(), status.ok().and_then(Result::ok))
    }
  };
  if let Err(error) = program.child.start_kill() {
    tracing::warn!(%error, "could not end the program of an MCP server");
  }
  drop(program.writer);
  // With the whole tree gone the pipes close, so this is only a moment. What is still in them is read.
  let _ = timeout(LINGER, &mut program.errors).await;
  if !program.hung_up.is_terminated() {
    let _ = timeout(LINGER, &mut program.hung_up).await;
  }
  program.silent.cancel();

  let output = tail(&program.written).text();
  let why = reason.unwrap_or_else(|| match status.as_ref().map(ExitStatus::code) {
    Some(Some(0)) => "The program has ended.".into(),
    Some(Some(code)) => format!("The program has ended with the exit code {code}."),
    Some(None) | None => "The program has closed its output, and was ended.".into(),
  });
  End { why, output }
}

async fn write(mut stdin: ChildStdin, mut messages: mpsc::Receiver<String>) {
  while let Some(message) = messages.recv().await {
    // A program that has ended says more with its exit code than this error does.
    if stdin.write_all(message.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
      return;
    }
  }
}

/// Reads to the end, so that the program never waits for us.
async fn read_errors(mut pipe: impl AsyncRead + Unpin, written: Arc<Mutex<Tail>>) {
  let mut buffer = [0; 4096];
  while let Ok(read @ 1..) = pipe.read(&mut buffer).await {
    tail(&written).add(&buffer[..read]);
  }
}

fn tail(written: &Mutex<Tail>) -> MutexGuard<'_, Tail> {
  written.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Transport<RoleClient> for Pipe {
  type Error = io::Error;

  fn send(
    &mut self,
    message: TxJsonRpcMessage<RoleClient>,
  ) -> impl Future<Output = Result<(), io::Error>> + Send + 'static {
    let input = self.input.clone();
    async move {
      let mut line = serde_json::to_string(&message)?;
      line.push('\n');
      let gone = || io::Error::from(io::ErrorKind::BrokenPipe);
      input.ok_or_else(gone)?.send(line).await.map_err(|_| gone())
    }
  }

  async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
    loop {
      let room = (LONGEST_LINE - self.line.len()) as u64;
      let mut stdout = (&mut self.stdout).take(room);
      let read = tokio::select! {
        biased;
        read = stdout.read_until(b'\n', &mut self.line) => read,
        () = self.silent.cancelled() => return None,
      };
      let ended = !self.line.ends_with(b"\n");
      if ended && self.line.len() == LONGEST_LINE {
        if let Some(hung_up) = self.hung_up.take() {
          let _ = hung_up.send(format!("The program wrote a line of over {} MB.", LONGEST_LINE >> 20));
        }
        return None;
      }
      // A last line without an end is a line too. The next reading then finds nothing.
      let line = std::mem::take(&mut self.line);
      if read.is_err() || line.is_empty() {
        return None;
      }
      if let Some(message) = self.understand(&line) {
        return Some(message);
      }
    }
  }

  async fn close(&mut self) -> Result<(), io::Error> {
    self.input = None;
    self.hung_up = None;
    Ok(())
  }
}

impl Pipe {
  /// `None` for a line that is no message. Many programs greet the person or log to stdout.
  fn understand(&self, line: &[u8]) -> Option<RxJsonRpcMessage<RoleClient>> {
    let json = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
    // Python writes its letters in the old code page of Windows if nobody has told it otherwise. Those are lost then, but
    // not the answer that they are in.
    let json = String::from_utf8_lossy(json);
    match halves::read::<serde_json::Value>(&*json) {
      Ok(message) if message.is_object() => message::read(message, &self.hidden),
      _ => {
        tail(&self.written).add_line(line);
        None
      }
    }
  }
}
