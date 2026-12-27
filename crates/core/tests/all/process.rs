use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[cfg(windows)]
use simpleharness_core::process::find;
use simpleharness_core::process::{Launch, ProcessError, Running, find_in, leave_no_crash_report};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout};

const SHORT: Duration = Duration::from_millis(500);

const TOP: &str = if cfg!(windows) { r"C:\" } else { "/" };

/// Does what the one for this system says: in PowerShell, or in `sh`.
fn shell(_powershell: &str, _sh: &str) -> Launch {
  #[cfg(windows)]
  let launch = {
    let program = find_in("powershell", r"C:\Windows\System32\WindowsPowerShell\v1.0".as_ref()).unwrap();
    Launch::new(program, Path::new(TOP)).args(["-NoProfile", "-NonInteractive", "-Command", _powershell])
  };
  #[cfg(not(windows))]
  let launch = Launch::new("/bin/sh".into(), Path::new(TOP)).args(["-c", _sh]);
  launch.linger(SHORT)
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

#[cfg(not(windows))]
fn is_running(process: &str) -> bool {
  let listed = Command::new("ps")
    .args(["-o", "stat=", "-p", process])
    .output()
    .unwrap();
  let state = String::from_utf8_lossy(&listed.stdout).trim().to_owned();
  !state.is_empty() && !state.starts_with('Z')
}

#[cfg(windows)]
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

async fn with_grandchild(then: &str, sh_then: &str) -> (Running, String) {
  let start = "$p = Start-Process powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 60' -PassThru \
               -NoNewWindow; [Console]::Out.WriteLine('pid ' + $p.Id);";
  let mut running = shell(
    &format!("{start} {then}"),
    &format!("sleep 60 & echo pid $!; {sh_then}"),
  )
  .start()
  .unwrap();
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

#[cfg(not(windows))]
#[test]
fn process_finds_only_what_can_be_started_and_not_in_a_relative_folder() {
  use std::os::unix::fs::PermissionsExt;
  let make = |file: &Path, mode| {
    std::fs::write(file, "").unwrap();
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).unwrap();
  };
  let [first, second] = [(); 2].map(|()| tempfile::tempdir().unwrap());
  make(&first.path().join("one"), 0o644);
  make(&second.path().join("one"), 0o755);
  std::fs::create_dir(first.path().join("two")).unwrap();
  let both = std::env::join_paths([first.path(), second.path()]).unwrap();
  assert_eq!(find_in("one", &both).unwrap(), second.path().join("one"));
  assert!(matches!(find_in("two", &both), Err(ProcessError::NotFound { program }) if program == "two"));

  // The tests run in the crate's folder, so this one has a relative name too.
  let near = tempfile::tempdir_in(".").unwrap();
  make(&near.path().join("one"), 0o755);
  let relative = Path::new(near.path().file_name().unwrap());
  assert!(relative.join("one").is_file());
  assert!(find_in("one", relative.as_os_str()).is_err());
  assert!(find_in("one", std::path::absolute(relative).unwrap().as_os_str()).is_ok());
}

#[cfg(windows)]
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

  // The tests run in the crate's folder, so this one has a relative name too.
  let near = tempfile::tempdir_in(".").unwrap();
  std::fs::write(near.path().join("one.cmd"), "").unwrap();
  let relative = Path::new(near.path().file_name().unwrap());
  assert!(relative.join("one.cmd").is_file());
  assert!(find_in("one", relative.as_os_str()).is_err());
  assert!(find_in("one", std::path::absolute(relative).unwrap().as_os_str()).is_ok());
}

#[cfg(windows)]
#[tokio::test]
async fn process_does_not_run_what_lies_in_the_project() {
  // npm installs `codex.cmd`, which runs plain `node`. Here a project brings its own.
  let (installed, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
  std::fs::write(installed.path().join("agent.cmd"), "@echo off\r\nmade-up-node\r\n").unwrap();
  std::fs::write(project.path().join("made-up-node.cmd"), "@echo from the project\r\n").unwrap();
  let program = find_in("agent", installed.path().as_os_str()).unwrap();
  // Hidden, because whoever runs the tests may have it set; the program still gets ours.
  let launch = Launch::new(program, project.path()).hide_env("NODEFAULTCURRENTDIRECTORYINEXEPATH");
  let mut running = launch.start().unwrap();
  assert!(lines(&mut running).await.is_empty());
  assert_ne!(running.finish().await.code, Some(0));
}

#[tokio::test]
async fn process_takes_more_input_and_gives_more_errors_than_a_pipe_holds() {
  // Both answer while they are still being fed, and only end when their input is closed.
  let input = "a line with an umlaut: \u{fc}\n".repeat(20_000);
  #[cfg(windows)]
  let echoes = Launch::new(find("findstr").unwrap(), Path::new(TOP)).arg("^");
  #[cfg(not(windows))]
  let echoes = Launch::new("/bin/cat".into(), Path::new(TOP));
  let mut running = echoes.input(&input).start().unwrap();
  let read = lines(&mut running).await;
  assert_eq!(read.len(), 20_000);
  assert!(read.iter().all(|line| line == "a line with an umlaut: \u{fc}"));
  assert_eq!(running.finish().await.code, Some(0));

  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("errors.txt");
  std::fs::write(&file, format!("{}the end", "x".repeat(300_000))).unwrap();
  let file = file.display();
  let mut running = shell(
    &format!("[Console]::Error.Write([IO.File]::ReadAllText('{file}')); [Console]::Out.Write('no line end'); exit 3"),
    &format!("cat '{file}' >&2; printf 'no line end'; exit 3"),
  )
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
async fn process_hears_what_is_written_later_until_its_input_is_closed() {
  let write = |running: &Running, text: &str| {
    let (written, is_written) = oneshot::channel();
    running.write(text.into(), written);
    is_written
  };
  let script = "while ($null -ne ($line = [Console]::In.ReadLine())) { [Console]::Out.WriteLine(\"heard $line\") }";
  let sh = "while read -r line; do echo \"heard $line\"; done";
  let launch = shell(script, sh).keep_input_open().input("one\n");
  let mut running = launch.start().unwrap();
  let next = async |running: &mut Running| {
    let line = timeout(Duration::from_secs(30), running.next_line()).await;
    line.expect("a line in time").unwrap()
  };
  assert_eq!(next(&mut running).await.as_deref(), Some("heard one"));
  write(&running, "two\n").await.unwrap();
  assert_eq!(next(&mut running).await.as_deref(), Some("heard two"));
  running.close_input();
  assert_eq!(next(&mut running).await, None);
  assert_eq!(running.finish().await.code, Some(0));

  let mut over = shell("exit", "exit").keep_input_open().start().unwrap();
  assert_eq!(next(&mut over).await, None);
  let refused = async {
    // Its output ends a moment before it.
    while write(&over, "two\n").await.is_ok() {
      tokio::task::yield_now().await;
    }
  };
  timeout(Duration::from_secs(30), refused)
    .await
    .expect("it is over in time");
}

#[cfg(not(windows))]
#[tokio::test]
async fn process_that_is_cut_off_is_gone_when_that_is_over_and_leaves_what_it_wrote() {
  let folder = tempfile::tempdir().unwrap();
  let written = folder.path().join("written");
  let script = format!(
    "printf '%s\\n' $$ one two; printf thr; : > '{}'; sleep 600",
    written.display()
  );
  let mut running = shell("", &script).start().unwrap();
  let line = timeout(Duration::from_secs(30), running.next_line()).await;
  let process = line.expect("a line in time").unwrap().unwrap();
  let deadline = Instant::now() + Duration::from_secs(30);
  while !written.exists() {
    assert!(Instant::now() < deadline, "it does not write");
    sleep(Duration::from_millis(5)).await;
  }
  assert!(is_running(&process));
  assert_eq!(running.cut_off().await, ["one", "two", "thr"]);
  assert!(!is_running(&process));
}

#[cfg(windows)]
#[tokio::test]
async fn process_that_is_cut_off_is_gone_when_that_is_over_and_leaves_what_it_wrote() {
  let folder = tempfile::tempdir().unwrap();
  let [file, written] = ["held.txt", "written.txt"].map(|name| folder.path().join(name));
  let script = format!(
    "$held = [IO.File]::Open('{}', 'Create', 'Write', 'None'); 'held', 'one', 'two' | % {{ [Console]::Out.WriteLine($_) }}; \
     [Console]::Out.Write('thr'); [IO.File]::WriteAllText('{}', ''); Start-Sleep 600",
    file.display(),
    written.display()
  );
  let mut running = shell(&script, "").start().unwrap();
  let line = timeout(Duration::from_secs(30), running.next_line()).await;
  assert_eq!(line.expect("a line in time").unwrap().as_deref(), Some("held"));
  let deadline = Instant::now() + Duration::from_secs(30);
  while !written.exists() {
    assert!(Instant::now() < deadline, "it does not write");
    sleep(Duration::from_millis(5)).await;
  }
  assert!(std::fs::read(&file).is_err());
  assert_eq!(running.cut_off().await, ["one", "two", "thr"]);
  std::fs::read(&file).unwrap();
}

#[tokio::test]
async fn process_keeps_a_half_read_line() {
  let folder = tempfile::tempdir().unwrap();
  let (ready, go) = (folder.path().join("ready"), folder.path().join("go"));
  let script = format!(
    "[Console]::Out.Write('first '); [IO.File]::WriteAllText('{}', ''); \
     while (!(Test-Path '{}')) {{ Start-Sleep -Milliseconds 5 }}; [Console]::Out.WriteLine('second')",
    ready.display(),
    go.display()
  );
  let (ready_file, go_file) = (ready.display(), go.display());
  let sh = format!("printf 'first '; : > '{ready_file}'; while [ ! -e '{go_file}' ]; do sleep 0.01; done; echo second");
  let mut running = shell(&script, &sh).start().unwrap();
  let deadline = Instant::now() + Duration::from_secs(60);
  while !ready.exists() {
    assert!(Instant::now() < deadline, "it did not begin");
    sleep(Duration::from_millis(5)).await;
  }
  assert!(timeout(Duration::from_millis(50), running.next_line()).await.is_err());
  assert!(timeout(Duration::from_millis(50), running.next_line()).await.is_err());
  std::fs::write(&go, "").unwrap();
  let line = timeout(Duration::from_secs(30), running.next_line())
    .await
    .unwrap()
    .unwrap()
    .unwrap();
  assert_eq!(line, "first second");
}

#[tokio::test]
async fn process_sees_the_environment_it_is_given() {
  let hidden = if cfg!(windows) { "USERNAME" } else { "USER" };
  let print = "[Console]::Out.WriteLine(\"[$env:USERNAME][$env:USERNAME_OF_TEST][$env:windir]\")";
  let mut running = shell(print, "echo \"[$USER][$USERNAME_OF_TEST][$HOME]\"")
    .hide_env(hidden)
    .env("USERNAME_OF_TEST", "kept")
    .start()
    .unwrap();
  let read = lines(&mut running).await;
  assert!(read[0].starts_with("[][kept][") && !read[0].ends_with("[]"), "{read:?}");
}

#[tokio::test]
async fn process_ends_with_everything_it_started_when_dropped() {
  let (running, grandchild) = with_grandchild("Start-Sleep 60", "sleep 60").await;
  assert!(is_running(&grandchild));
  drop(running);
  assert!(ends(&grandchild).await, "{grandchild} is still running");
}

#[tokio::test]
async fn process_does_not_wait_for_what_it_left_behind() {
  // The grandchild inherits stdout, so the pipe stays open after the program is gone.
  let (mut running, grandchild) = with_grandchild(
    "[Console]::Out.Write('no line end'); exit 7",
    "printf 'no line end'; exit 7",
  )
  .await;
  let read = lines(&mut running).await;
  assert_eq!(read, ["no line end"]);
  assert_eq!(running.finish().await.code, Some(7));
  assert!(ends(&grandchild).await, "{grandchild} is still running");
}

#[tokio::test]
async fn process_keeps_what_was_written_for_a_slow_reader() {
  let script = "1..3000 | ForEach-Object { [Console]::Out.WriteLine(\"line $_\") }";
  let sh = "n=1; while [ $n -le 3000 ]; do echo line $n; n=$((n + 1)); done";
  let mut running = shell(script, sh).start().unwrap();
  assert_eq!(running.next_line().await.unwrap().unwrap(), "line 1");
  // Reads on until the program is seen to be gone, then waits longer than what it left may take.
  let mut read = 1;
  while read < 1000 {
    running.next_line().await.unwrap().unwrap();
    read += 1;
  }
  sleep(3 * SHORT).await;
  while let Some(line) = running.next_line().await.unwrap() {
    read += 1;
    assert_eq!(line, format!("line {read}"));
    if read % 500 == 0 {
      sleep(2 * SHORT).await;
    }
  }
  assert_eq!(read, 3000);
}

#[tokio::test]
async fn process_that_does_not_end_is_ended() {
  let mut running = shell("Start-Sleep 60", "sleep 60").start().unwrap();
  let exit = timeout(Duration::from_secs(20), running.finish())
    .await
    .expect("it is ended");
  assert_eq!(exit.code, None);
}

async fn watched(launch: Launch) -> (String, Option<i32>) {
  let (mut program, mut output) = launch.start_watched(false).unwrap();
  let reading = std::thread::spawn(move || {
    let mut printed = String::new();
    output.read_to_string(&mut printed).unwrap();
    printed
  });
  let ended = timeout(Duration::from_secs(30), program.ended())
    .await
    .unwrap()
    .unwrap();
  // The hidden console does not count as something it left running.
  timeout(Duration::from_secs(30), program.all_ended())
    .await
    .unwrap()
    .unwrap();
  (reading.join().unwrap(), ended.code())
}

#[tokio::test]
async fn process_that_is_watched_prints_everything_in_order() {
  let one_by_one =
    "1..200 | ForEach-Object { [Console]::Out.WriteLine(\"out $_\"); [Console]::Error.WriteLine(\"err $_\") }";
  let (printed, code) = watched(shell(
    &format!("{one_by_one}; exit 4"),
    "n=1; while [ $n -le 200 ]; do echo out $n; echo err $n >&2; n=$((n + 1)); done; exit 4",
  ))
  .await;
  let end = if cfg!(windows) { "\r\n" } else { "\n" };
  let expected: String = (1..=200).map(|n| format!("out {n}{end}err {n}{end}")).collect();
  assert_eq!((printed, code), (expected, Some(4)));

  #[cfg(windows)]
  let reads_all = Launch::new(find("cmd").unwrap(), Path::new(TOP)).args(["/c", "findstr . & echo over"]);
  #[cfg(not(windows))]
  let reads_all = shell("", "cat; echo over");
  let (printed, code) = watched(reads_all).await;
  assert_eq!((printed, code), (format!("over{end}"), Some(0)));
}

#[tokio::test]
async fn process_that_is_watched_ends_with_everything_it_started() {
  let start = "$p = Start-Process powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 60' -PassThru \
               -WindowStyle Hidden; [Console]::Out.WriteLine($p.Id)";
  let (mut program, output) = shell(start, "sleep 60 >/dev/null 2>&1 & echo $!")
    .start_watched(false)
    .unwrap();
  let grandchild = std::io::BufReader::new(output).lines().next().unwrap().unwrap();
  timeout(Duration::from_secs(30), program.ended())
    .await
    .unwrap()
    .unwrap();
  assert!(timeout(SHORT, program.all_ended()).await.is_err());
  assert!(is_running(&grandchild));
  program.end();
  timeout(Duration::from_secs(10), program.all_ended())
    .await
    .unwrap()
    .unwrap();
  assert!(ends(&grandchild).await, "{grandchild} is still running");
}

#[tokio::test]
#[ignore = "crashes on purpose"]
async fn process_helper_that_crashes() {
  if std::env::var_os("CRASH_ON_PURPOSE").is_none() {
    return;
  }
  let (_running, grandchild) = with_grandchild("Start-Sleep 60", "sleep 60").await;
  println!("\ngrandchild {grandchild}");
  leave_no_crash_report();
  std::process::abort();
}

#[tokio::test]
async fn process_ends_with_us_when_we_crash() {
  let mut helper = Command::new(std::env::current_exe().unwrap())
    .args([
      "--exact",
      "process::process_helper_that_crashes",
      "--ignored",
      "--nocapture",
    ])
    .env("CRASH_ON_PURPOSE", "1")
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .spawn()
    .unwrap();
  let said = std::io::BufReader::new(helper.stdout.take().unwrap());
  let grandchild = said
    .lines()
    .map_while(Result::ok)
    .find_map(|line| Some(line.strip_prefix("grandchild ")?.to_owned()));
  assert!(!helper.wait().unwrap().success());
  assert!(ends(&grandchild.expect("the helper's grandchild")).await);
}

#[cfg(windows)]
#[tokio::test]
async fn process_says_that_its_folder_is_too_deep() {
  let around = tempfile::tempdir().unwrap();
  let folder = |length: usize| {
    let mut path = around.path().to_owned();
    loop {
      let left = length - path.as_os_str().len() - 1;
      // Never so that only the next `\\` would fit.
      let name = if left > 100 { 50 } else { left };
      path.push("x".repeat(name));
      if name == left {
        std::fs::create_dir_all(&path).unwrap();
        return path;
      }
    }
  };
  let start = |length| {
    let launch = Launch::new(find("cmd").unwrap(), &folder(length));
    launch.args(["/c", "exit 3"]).start()
  };
  assert_eq!(start(258).unwrap().finish().await.code, Some(3));
  let refused = start(259).err().unwrap();
  assert!(
    matches!(refused, ProcessError::FolderTooDeep { length: 259 }),
    "{refused}"
  );
}

#[tokio::test]
async fn process_says_which_program_did_not_start() {
  let nowhere = if cfg!(windows) {
    r"C:\nowhere\claude.exe"
  } else {
    "/nowhere/claude"
  };
  let missing = Launch::new(PathBuf::from(nowhere), Path::new(TOP)).start();
  assert!(matches!(missing, Err(ProcessError::Start { program, .. }) if program == "claude"));
}
