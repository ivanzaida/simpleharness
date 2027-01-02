use std::os::unix::process::CommandExt;
use std::process::Command;

/// Both are for the shell of the person, and start no program.
#[expect(dead_code, reason = "no terminal starts a shell on a Mac yet")]
pub const SAYS_ITS_FOLDER: &str = "echo \"in ${PWD##*/}\"";
#[expect(dead_code, reason = "no terminal starts a shell on a Mac yet")]
pub const LOOPS: &str = "while true; do echo loops; done";
/// What the system says of a file that is no program.
#[expect(dead_code, reason = "no terminal starts a shell on a Mac yet")]
pub const NAMES_WHAT_IS_BROKEN: bool = false;
/// The system tells it only to whoever has started the program, and that is the shell.
#[expect(dead_code, reason = "no terminal starts a shell on a Mac yet")]
pub const CODE_OF_KILLED: i32 = 0;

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

pub fn cannot_be_ended() {
  unimplemented!("no program can forbid it here");
}
