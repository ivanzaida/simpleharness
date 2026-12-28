use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::timeout;

const SOON: Duration = Duration::from_secs(60);

/// What this system understands of the two: commands for a `.cmd` file, or for `sh`. In the first `%~dp0` is the folder of the
/// program, and in the second `$here`; there `$given` is besides that of the ninth argument, and `all` gives all arguments as
/// `%*` does.
pub fn here<'a>(cmd: &'a str, sh: &'a str) -> &'a str {
  if cfg!(windows) { cmd } else { sh }
}

/// The shell of a command that names none, as it is called in a call, and as the person sees it.
pub const USUAL_SHELL: &str = if cfg!(windows) { "powershell" } else { "zsh" };
pub const USUAL_SHELL_SHOWN: &str = if cfg!(windows) { "PowerShell" } else { "zsh" };

/// For [`USUAL_SHELL`], as the next one.
pub const SLEEPS: &str = if cfg!(windows) { "Start-Sleep 600" } else { "sleep 600" };

/// Also for [`USUAL_SHELL`]. Its number is in `number` once the command that has started it goes on.
pub fn leaves_running(number: &Path) -> String {
  let number = number.display();
  here(
    &format!(
      "$p = Start-Process powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 300' -PassThru -NoNewWindow; \
       Set-Content '{number}' $p.Id"
    ),
    &format!("sleep 300 & echo $! > '{number}'"),
  )
  .to_owned()
}

pub fn until_there(file: &Path) -> String {
  let file = file.display();
  here(
    &format!("while (!(Test-Path '{file}')) {{ Start-Sleep -Milliseconds 20 }}"),
    &format!("until [ -e '{file}' ]; do sleep 0.02; done"),
  )
  .to_owned()
}

const BEFORE_SH: &str = r#"#!/bin/sh
here=${0%/*}
given=${9%/*}
all() {
  between=
  for word; do
    case $word in ''|*' '*) word="\"$word\"" ;; esac
    printf '%s%s' "$between" "$word"
    between=' '
  done
  echo
}
"#;

/// It is called by its name without an ending.
pub fn install(folder: &Path, name: &str, does: &str) {
  if cfg!(windows) {
    return fs::write(folder.join(format!("{name}.cmd")), does).unwrap();
  }
  let program = folder.join(name);
  fs::write(&program, format!("{BEFORE_SH}{does}")).unwrap();
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
  }
}

/// Gives what is in a file beside the program.
pub fn types(file: &str) -> String {
  here(&format!("type \"%~dp0{file}\"\r\n"), &format!("cat \"$here/{file}\"\n")).to_owned()
}

pub fn waits_for(file: &str) -> String {
  here(
    &format!(":{file}\r\nif not exist \"%~dp0{file}\" (ping -n 1 127.0.0.1 >nul & goto {file})\r\n"),
    &format!("until [ -e \"$here/{file}\" ]; do sleep 0.02; done\n"),
  )
  .to_owned()
}

/// For a minute, unless it is ended: see [`has_let_go`].
pub const HANGS: &str = if cfg!(windows) {
  "ping -n 60 127.0.0.1 >\"%~dp0held\""
} else {
  "echo $$ >\"$here/held.new\"; mv \"$here/held.new\" \"$here/held\"; exec sleep 60"
};

/// Whether a program that [`HANGS`] is no longer there. On Windows nobody can delete the file that it writes to.
pub fn has_let_go(held: &Path) -> bool {
  if cfg!(windows) {
    return fs::remove_file(held).is_ok();
  }
  let Ok(number) = fs::read_to_string(held) else {
    return false;
  };
  !is_running(number.trim())
}

#[cfg(windows)]
pub fn is_running(process: &str) -> bool {
  use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
  use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
  use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

  // Many ask again and again on the thread that has to end the process: starting `tasklist` each time held it up.
  let Ok(number) = process.parse() else {
    return false;
  };
  // SAFETY: the call borrows nothing, and only a handle that is open gets an owner.
  unsafe {
    let opened = OpenProcess(PROCESS_SYNCHRONIZE, 0, number);
    if opened.is_null() {
      return false;
    }
    let opened = OwnedHandle::from_raw_handle(opened);
    WaitForSingleObject(opened.as_raw_handle(), 0) == WAIT_TIMEOUT
  }
}

/// One that has ended, and whose end nobody has taken, is not.
#[cfg(target_os = "macos")]
pub fn is_running(process: &str) -> bool {
  let listed = std::process::Command::new("ps")
    .args(["-o", "stat=", "-p", process])
    .output();
  let state = String::from_utf8(listed.unwrap().stdout).unwrap();
  !state.trim().is_empty() && !state.starts_with('Z')
}

pub struct Programs(TcpListener);

impl Programs {
  pub async fn new() -> Self {
    Self(TcpListener::bind(("127.0.0.1", 0)).await.unwrap())
  }

  /// For a program that is [installed](install). It ends with its input, as Claude Code does, or when its [`Program`] is dropped.
  pub fn line(&self) -> String {
    let both = "$in = [Console]::OpenStandardInput().CopyToAsync($test); \
                $out = $test.CopyToAsync([Console]::OpenStandardOutput()); \
                [void][Threading.Tasks.Task]::WaitAny([Threading.Tasks.Task[]]@($in, $out))";
    here(
      &self.in_powershell(both),
      &self.in_perl(
        "my ($in, $both) = (\"\", \"\"); vec($in, 0, 1) = 1; vec($both, fileno($test), 1) = 1; $both |= $in;
while (select(my $ready = $both, undef, undef, undef)) {
  copies(\\*STDIN, $test) if vec($ready, 0, 1);
  copies($test, \\*STDOUT) if vec($ready, fileno($test), 1);
}",
      ),
    )
    .to_owned()
  }

  /// For one whose input was read before.
  pub fn line_without_input(&self) -> String {
    here(
      &self.in_powershell("$test.CopyTo([Console]::OpenStandardOutput())"),
      &self.in_perl("while (1) { copies($test, \\*STDOUT) }"),
    )
    .to_owned()
  }

  fn in_powershell(&self, does: &str) -> String {
    let port = self.0.local_addr().unwrap().port();
    format!(
      "powershell -NoProfile -NonInteractive -InputFormat None -Command \
       \"$test = [Net.Sockets.TcpClient]::new('127.0.0.1', {port}).GetStream(); {does}\"\r\n"
    )
  }

  /// A Mac has it always, and `nc` there does not end with its input.
  fn in_perl(&self, does: &str) -> String {
    let port = self.0.local_addr().unwrap().port();
    format!(
      "/usr/bin/perl -MIO::Socket::INET -e '
sub copies {{ sysread($_[0], my $piece, 65536) or exit; syswrite($_[1], $piece) }}
my $test = IO::Socket::INET->new(PeerAddr => \"127.0.0.1\", PeerPort => {port}) or die;
{does}'\n"
    )
  }

  pub async fn next(&self) -> Program {
    let program = timeout(SOON, self.0.accept()).await;
    let (hears, says) = program.expect("a program in time").unwrap().0.into_split();
    Program {
      hears: BufReader::new(hears),
      says,
    }
  }
}

pub struct Program {
  hears: BufReader<OwnedReadHalf>,
  says: OwnedWriteHalf,
}

impl Program {
  pub async fn says(&mut self, line: Value) {
    self.says.write_all(format!("{line}\n").as_bytes()).await.unwrap();
  }

  /// `None` once it is over, whether by itself or not.
  pub async fn hears(&mut self) -> Option<Value> {
    let mut line = String::new();
    let read = timeout(SOON, self.hears.read_line(&mut line)).await;
    match read.expect("a line in time") {
      Ok(1..) => Some(serde_json::from_str(&line).unwrap()),
      Ok(0) | Err(_) => None,
    }
  }
}
