use std::time::Duration;

#[cfg(windows)]
pub fn thread_time() -> Duration {
  use windows_sys::Win32::Foundation::FILETIME;
  use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
  let mut made = FILETIME::default();
  let mut exited = FILETIME::default();
  let mut kernel = FILETIME::default();
  let mut user = FILETIME::default();
  // SAFETY: these outlive the call, which only asks about the thread that makes it.
  let asked = unsafe { GetThreadTimes(GetCurrentThread(), &mut made, &mut exited, &mut kernel, &mut user) };
  assert_ne!(asked, 0);
  let time =
    |filetime: FILETIME| ((u64::from(filetime.dwHighDateTime) << 32) | u64::from(filetime.dwLowDateTime)) * 100;
  Duration::from_nanos(time(kernel) + time(user))
}

#[cfg(target_os = "macos")]
pub fn thread_time() -> Duration {
  let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
  // SAFETY: `time` outlives the call.
  let asked = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
  assert_eq!(asked, 0);
  Duration::new(time.tv_sec.cast_unsigned(), time.tv_nsec.try_into().unwrap())
}
