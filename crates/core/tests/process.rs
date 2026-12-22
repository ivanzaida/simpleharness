//! Programs are found, fed, read and ended. The programs here come with Windows.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use simpleharness_core::process::{Launch, ProcessError, Running, find, find_in};
use tokio::time::{Instant, sleep, timeout};

fn launch(program: &str) -> Launch {
  Launch::new(find(program).unwrap(), Path::new("C:\\"))
}

fn powershell(script: &str) -> Launch {
  let program = find_in("powershell", "C:\\Windows\\System32\\WindowsPowerShell\\v1.0".as_ref()).unwrap();
  Launch::new(program, Path::new("C:\\")).args(["-NoProfile", "-NonInteractive", "-Command", script])
}

async fn lines(running: &mut Running) -> Vec<String> {
  let mut lines = Vec::new();
  while let Some(line) = timeout(Duration::from_secs(30), running.next_line())
    .await
    .expect("a line in time")
    .unwrap()
  {
    lines.push(line);
  }
  lines
}

fn is_running(process: &str) -> bool {
  let listed = Command::new("tasklist")
    .args(["/FI", &format!("PID eq {process}"), "/NH", "/FO", "CSV"])
    .output();
  String::from_utf8_lossy(&listed.unwrap().stdout).contains(&format!("\"{process}\""))
}

async fn ends(process: &str) -> bool {
  let deadline = Instant::now() + Duration::from_secs(10);
  while is_running(process) {
    if Instant::now() > deadline {
      return false;
    }
    sleep(Duration::from_millis(20)).await;
  }
  true
}

/// Starts a program that starts `ping` and prints its number.
async fn with_grandchild(then: &str) -> (Running, String) {
  let start = "$p = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -NoNewWindow; \
               [Console]::Out.WriteLine('pid ' + $p.Id);";
  let mut running = powershell(&format!("{start} {then}")).start().unwrap();
  loop {
    let line = timeout(Duration::from_secs(30), running.next_line())
      .await
      .unwrap()
      .unwrap()
      .expect("its number");
    if let Some(process) = line.strip_prefix("pid ") {
      return (running, process.to_owned());
    }
  }
}

#[test]
fn process_finds_exe_and_cmd_but_not_in_a_relative_folder() {
  let folder = tempfile::tempdir().unwrap();
  let touch = |name: &str| std::fs::write(folder.path().join(name), "").unwrap();
  touch("one.cmd");
  touch("two.cmd");
  touch("two.exe");
  touch("three.txt");
  let found = |name| find_in(name, folder.path().as_os_str()).map(|path| path.file_name().unwrap().to_owned());
  assert_eq!(found("one").unwrap(), "one.cmd");
  assert_eq!(found("two").unwrap(), "two.exe");
  assert!(matches!(found("three"), Err(ProcessError::NotFound { program }) if program == "three"));
  // The tests run in the crate's folder, where `src\lib.rs` is; so a relative PATH could find something here.
  assert!(find_in("anything", "src;.;".as_ref()).is_err());
}

#[tokio::test]
async fn process_takes_more_input_and_gives_more_errors_than_a_pipe_holds() {
  // `findstr` answers while it is still being fed, and only ends when its input is closed.
  let input = "a line with an umlaut: \u{fc}\n".repeat(20_000);
  let mut running = launch("findstr").arg("^").input(&input).start().unwrap();
  let read = lines(&mut running).await;
  assert_eq!(read.len(), 20_000);
  assert!(read.iter().all(|line| line == "a line with an umlaut: \u{fc}"));
  assert_eq!(running.finish().await.code, Some(0));

  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("errors.txt");
  std::fs::write(&file, format!("{}the end", "x".repeat(300_000))).unwrap();
  let mut running = powershell(&format!(
    "[Console]::Error.Write([IO.File]::ReadAllText('{}')); [Console]::Out.Write('no line end'); exit 3",
    file.display()
  ))
  .start()
  .unwrap();
  assert_eq!(lines(&mut running).await, ["no line end"]);
  let exit = running.finish().await;
  assert_eq!(exit.code, Some(3));
  assert!(
    exit.errors.ends_with("xthe end") && exit.errors.len() <= 8 * 1024,
    "{} bytes",
    exit.errors.len()
  );
}

#[tokio::test]
async fn process_keeps_a_half_read_line() {
  let script = "[Console]::Out.Write('first '); Start-Sleep -Milliseconds 700; [Console]::Out.WriteLine('second')";
  let mut running = powershell(script).start().unwrap();
  let mut given_up = 0;
  let line = loop {
    match timeout(Duration::from_millis(50), running.next_line()).await {
      Ok(line) => break line.unwrap().unwrap(),
      Err(_) => given_up += 1,
    }
    assert!(given_up < 600, "no line in 30 seconds");
  };
  assert!(given_up > 0);
  assert_eq!(line, "first second");
}

#[tokio::test]
async fn process_sees_the_environment_it_is_given() {
  // `USERNAME` is in every session of Windows; the others are made up here.
  let mut running = powershell("[Console]::Out.WriteLine(\"[$env:USERNAME][$env:USERNAME_OF_TEST][$env:windir]\")")
    .hide_env("USERNAME")
    .env("USERNAME_OF_TEST", "kept")
    .start()
    .unwrap();
  let read = lines(&mut running).await;
  assert!(read[0].starts_with("[][kept][") && !read[0].ends_with("[]"), "{read:?}");
}

#[tokio::test]
async fn process_ends_with_everything_it_started_when_dropped() {
  let (running, grandchild) = with_grandchild("Start-Sleep 60").await;
  assert!(is_running(&grandchild));
  drop(running);
  assert!(ends(&grandchild).await, "{grandchild} is still running");
}

#[tokio::test]
async fn process_does_not_wait_for_what_it_left_behind() {
  // The grandchild inherits stdout, so the pipe stays open after the program is gone.
  let (mut running, grandchild) = with_grandchild("exit 7").await;
  lines(&mut running).await;
  assert!(is_running(&grandchild));
  assert_eq!(running.finish().await.code, Some(7));
  assert!(ends(&grandchild).await, "{grandchild} is still running");
}

#[tokio::test]
async fn process_that_does_not_end_is_ended() {
  let running = powershell("Start-Sleep 60").start().unwrap();
  let exit = timeout(Duration::from_secs(20), running.finish())
    .await
    .expect("it is ended");
  assert_eq!(exit.code, None);
}

#[tokio::test]
async fn process_says_which_program_did_not_start() {
  let missing = Launch::new(PathBuf::from("C:\\nowhere\\claude.exe"), Path::new("C:\\")).start();
  assert!(matches!(missing, Err(ProcessError::Start { program, .. }) if program == "claude"));
}
