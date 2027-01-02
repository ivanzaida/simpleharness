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

/// Both are for the shell of the person, and start no program.
pub const SAYS_ITS_FOLDER: &str = "\"in $(Split-Path -Leaf $PWD)\"";
pub const LOOPS: &str = "while ($true) { 'loops' }";
/// What the system says of a file that is no program.
pub const NAMES_WHAT_IS_BROKEN: bool = true;
/// That a task has if its program was killed.
pub const CODE_OF_KILLED: i32 = 1;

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
