use std::process::{Child, Command, Stdio};

use simpleharness_core::terminal::Shell;

use crate::runner::stage::hold_on_to_the_test;
#[cfg_attr(
  not(windows),
  expect(unused_imports, reason = "no terminal starts a shell on a Mac yet")
)]
pub use crate::support::shell::PROMPT;
use crate::support::shell::{plays, plays_shell};

#[cfg_attr(windows, path = "played/windows.rs")]
#[cfg_attr(not(windows), path = "played/mac.rs")]
pub mod system;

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
    "shell" => plays_shell(|role| starts(port, role), |word, rest| knows(port, word, rest)),
    "launches" => {
      drop(starts(port, "waits"));
      std::process::exit(0)
    }
    "stays" => system::cannot_be_ended(),
    _ => {}
  }
  plays(role)
}

fn knows(port: u16, word: &str, rest: &str) -> bool {
  match word {
    "size" => println!("size {:?}", system::size()),
    "beside" => {
      let mut beside = program(port, rest);
      system::without_console(&mut beside);
      beside.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
      drop(beside.spawn().unwrap());
    }
    _ => return false,
  }
  true
}

fn program(port: u16, role: &str) -> Command {
  let mut program = Command::new(std::env::current_exe().unwrap());
  program.args(arguments(port, role));
  program
}

fn starts(port: u16, role: &str) -> Child {
  program(port, role).spawn().unwrap()
}
