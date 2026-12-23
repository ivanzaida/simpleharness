//! What this program starts ends with it, however it ends.

use std::{io, mem, ptr};

use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
  JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Puts this program into a job, in which every child is from its first moment.
///
/// The core gives each child a job of its own, but only once it is made, and until then the child stands still. A runner
/// that is killed in between, as `dev.py stop` can do it, would leave it standing there for ever. It keeps our program file
/// open, so that nobody can build it again, and the output of whoever has started us.
pub fn end_with_us() -> io::Result<()> {
  // SAFETY: all of it is numbers, and zero is a value of each.
  let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { mem::zeroed() };
  limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
  // SAFETY: `limits` lives until the call is over and has the size that is given. The handle of the job is never closed
  // here: Windows does that when this program ends, and then ends all the others in it.
  let done = unsafe {
    let job = CreateJobObjectW(ptr::null(), ptr::null());
    SetInformationJobObject(
      job,
      JobObjectExtendedLimitInformation,
      ptr::from_ref(&limits).cast(),
      size_of_val(&limits) as u32,
    ) != 0
      && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
  };
  match done {
    true => Ok(()),
    false => Err(io::Error::last_os_error()),
  }
}
