use std::ffi::c_void;

unsafe extern "C" {
  static _dispatch_main_q: c_void;
  fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

type Work = Box<dyn FnOnce() + Send>;

/// AppKit wants to be asked on the first thread. It is done there later, also for whoever is on it.
pub fn does(work: impl FnOnce() + Send + 'static) {
  let work: Work = Box::new(work);
  let work = Box::into_raw(Box::new(work));
  // SAFETY: the queue is there as long as the program, and `run` takes the box over.
  unsafe { dispatch_async_f(&raw const _dispatch_main_q, work.cast(), run) };
}

extern "C" fn run(work: *mut c_void) {
  // SAFETY: it comes from `does`, once.
  let work = unsafe { Box::from_raw(work.cast::<Work>()) };
  work();
}
