//! Whose something is. Windows names a person by a text such as `S-1-5-21-1004336348-1177238915-682003330-512`.

use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::slice;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT};
use windows_sys::Win32::Security::{
  GetTokenInformation, OWNER_SECURITY_INFORMATION, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::core::BOOL;

/// Most functions of Windows return zero when they fail, and keep the reason elsewhere.
pub fn check(done: BOOL) -> io::Result<()> {
  if done == 0 {
    return Err(io::Error::last_os_error());
  }
  Ok(())
}

/// The person this program runs for.
pub fn me() -> io::Result<String> {
  // SAFETY: this handle always stands for the program itself and is not to be closed.
  runs(unsafe { BorrowedHandle::borrow_raw(GetCurrentProcess()) })
}

/// The person another program runs for.
pub fn runs(process: BorrowedHandle) -> io::Result<String> {
  let mut token = null_mut();
  // SAFETY: the process is open, and the token is ours to close if there is no error.
  let token = unsafe {
    check(OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token))?;
    OwnedHandle::from_raw_handle(token)
  };
  // A name takes 68 bytes at most and stands behind the structure that points to it. As `u64` it all lies as it has to.
  let mut user = [0u64; 32];
  let mut length = 0;
  // SAFETY: Windows writes no more than the size given, and then the structure is there and points into the same memory.
  unsafe {
    check(GetTokenInformation(
      token.as_raw_handle(),
      TokenUser,
      user.as_mut_ptr().cast(),
      size_of_val(&user) as u32,
      &mut length,
    ))?;
    text((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid)
  }
}

/// The owner of a pipe. Only the owner's own programs can have put that name there, or Windows itself.
pub fn owns(pipe: BorrowedHandle) -> io::Result<String> {
  let (mut owner, mut descriptor) = (null_mut(), null_mut());
  // SAFETY: the pipe is open. The owner points into the descriptor, which is ours to free.
  unsafe {
    let done = GetSecurityInfo(
      pipe.as_raw_handle(),
      SE_KERNEL_OBJECT,
      OWNER_SECURITY_INFORMATION,
      &mut owner,
      null_mut(),
      null_mut(),
      null_mut(),
      &mut descriptor,
    );
    if done != ERROR_SUCCESS {
      return Err(io::Error::from_raw_os_error(done as i32));
    }
    let owner = text(owner);
    LocalFree(descriptor);
    owner
  }
}

/// # Safety
///
/// It has to point to the name of a person or a group.
unsafe fn text(sid: PSID) -> io::Result<String> {
  let mut text = null_mut();
  // SAFETY: as above; the text ends with a zero and is ours to free.
  unsafe {
    check(ConvertSidToStringSidW(sid, &mut text))?;
    let length = (0..).take_while(|&at| *text.add(at) != 0).count();
    let name = String::from_utf16_lossy(slice::from_raw_parts(text, length));
    LocalFree(text.cast());
    Ok(name)
  }
}
