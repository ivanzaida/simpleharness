use std::io::{Write, stdin, stdout};
use std::process::{Child, Command, Stdio, exit};
use std::thread::sleep;
use std::time::Duration;

use simpleharness_core::terminal::Shell;

use crate::runner::stage::hold_on_to_the_test;

pub const PROMPT: &str = "ferries>";
const MARK: &str = "plays";

pub fn shell(port: u16) -> Shell {
  Shell {
    program: std::env::current_exe().unwrap(),
    arguments: arguments(port, "shell").map(Into::into).into(),
    name: "Ferry shell".into(),
  }
}

fn arguments(port: u16, role: &str) -> [String; 5] {
  [
    "terminal::played::terminal_helper_that_plays".into(),
    "--exact".into(),
    "--ignored".into(),
    "--nocapture".into(),
    format!("{MARK}:{port}:{role}"),
  ]
}

#[test]
#[ignore = "started by other tests"]
fn terminal_helper_that_plays() {
  let Some(last) = std::env::args().next_back() else {
    return;
  };
  let [MARK, port, role] = last.split(':').collect::<Vec<_>>()[..] else {
    return;
  };
  let port = port.parse().unwrap();
  if ["shell", "ignores"].contains(&role) {
    system::ignores_being_interrupted();
  }
  hold_on_to_the_test(port);
  match role {
    "shell" => plays_shell(port),
    "launches" => drop(starts(port, "waits")),
    "counts" => counts(),
    "hears" => hears(),
    #[cfg(windows)]
    "stays" => {
      system::cannot_be_ended();
      println!("stays is here");
    }
    _ => println!("{role} is here"),
  }
  if !["launches", "hears"].contains(&role) {
    sleep(Duration::from_secs(600));
  }
  exit(0);
}

fn plays_shell(port: u16) {
  for line in words() {
    let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
    match word {
      "say" => println!("{rest}"),
      "lines" => (1..=rest.parse().unwrap()).for_each(|number: u32| println!("line {number}")),
      "size" => println!("size {:?}", system::size()),
      "start" => drop(starts(port, rest)),
      "beside" => {
        let mut beside = program(port, rest);
        system::without_console(&mut beside);
        beside.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        drop(beside.spawn().unwrap());
      }
      "run" => {
        let code = starts(port, rest).wait().unwrap().code();
        println!("{rest} ended {}", if code == Some(0) { "well" } else { "badly" });
      }
      "exit" => exit(rest.parse().unwrap()),
      _ => println!("what is {word}?"),
    }
  }
}

fn words() -> impl Iterator<Item = String> {
  let next = || {
    print!("{PROMPT} ");
    stdout().flush().unwrap();
    let mut line = String::new();
    stdin().read_line(&mut line).unwrap();
    Some(line.trim_end().to_owned())
  };
  std::iter::from_fn(next)
}

fn counts() {
  for number in 1.. {
    println!("number {number}.");
    sleep(Duration::from_millis(5));
  }
}

fn hears() {
  println!("hears is here");
  for line in stdin().lines() {
    match &*line.unwrap() {
      "end" => exit(3),
      line => println!("heard {line}."),
    }
  }
}

fn program(port: u16, role: &str) -> Command {
  let mut program = Command::new(std::env::current_exe().unwrap());
  program.args(arguments(port, role));
  program
}

fn starts(port: u16, role: &str) -> Child {
  program(port, role).spawn().unwrap()
}

#[cfg(windows)]
mod system {
  use std::os::windows::process::CommandExt;
  use std::process::Command;

  use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
  };
  use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, SetKernelObjectSecurity};
  use windows_sys::Win32::System::Console::{
    CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
  };
  use windows_sys::Win32::System::Threading::{DETACHED_PROCESS, ExitThread, GetCurrentProcess};

  pub fn size() -> (i16, i16) {
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: `info` lives until the call is over.
    assert_ne!(
      unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &raw mut info) },
      0
    );
    let window = info.srWindow;
    (window.Right - window.Left + 1, window.Bottom - window.Top + 1)
  }

  /// What it starts can be interrupted all the same.
  pub fn ignores_being_interrupted() {
    unsafe extern "system" fn ignores(_: u32) -> i32 {
      1
    }
    // SAFETY: the function is there for as long as the program.
    assert_ne!(unsafe { SetConsoleCtrlHandler(Some(ignores), 1) }, 0);
  }

  pub fn without_console(program: &mut Command) {
    program.creation_flags(DETACHED_PROCESS);
  }

  /// Windows would end it with its console if it answered, and after some seconds if it did not. So the answering thread ends.
  pub fn cannot_be_ended() {
    unsafe extern "system" fn answers_never(_: u32) -> i32 {
      // SAFETY: nothing of this thread is left to do, and no other waits for it.
      unsafe { ExitThread(0) }
    }
    // To look at it and to wait for it, and nothing else.
    let rights: Vec<u16> = "D:(A;;0x101000;;;WD)\0".encode_utf16().collect();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: the function is there for as long as the program, the text ends with a zero, and the descriptor is never freed.
    unsafe {
      assert_ne!(SetConsoleCtrlHandler(Some(answers_never), 1), 0);
      let made = ConvertStringSecurityDescriptorToSecurityDescriptorW(
        rights.as_ptr(),
        SDDL_REVISION_1,
        &raw mut descriptor,
        std::ptr::null_mut(),
      );
      assert_ne!(made, 0);
      assert_ne!(
        SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, descriptor),
        0
      );
    }
  }
}

#[cfg(not(windows))]
mod system {
  use std::os::unix::process::CommandExt;
  use std::process::Command;

  pub fn size() -> (i16, i16) {
    let mut size = libc::winsize {
      ws_row: 0,
      ws_col: 0,
      ws_xpixel: 0,
      ws_ypixel: 0,
    };
    // SAFETY: `size` lives until the call is over.
    assert_eq!(
      unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &raw mut size) },
      0
    );
    (size.ws_col.cast_signed(), size.ws_row.cast_signed())
  }

  /// What it starts can be interrupted all the same.
  pub fn ignores_being_interrupted() {
    extern "C" fn ignores(_: libc::c_int) {}
    let ignores: extern "C" fn(libc::c_int) = ignores;
    // SAFETY: the function does nothing.
    unsafe { libc::signal(libc::SIGINT, ignores as libc::sighandler_t) };
  }

  pub fn without_console(program: &mut Command) {
    // SAFETY: only this one call is made between the two programs.
    unsafe {
      program.pre_exec(|| match libc::setsid() {
        -1 => Err(std::io::Error::last_os_error()),
        _ => Ok(()),
      })
    };
  }
}
