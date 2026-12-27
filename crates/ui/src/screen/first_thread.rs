//! AppKit and WebKit work on the first thread of a program alone, and Rust waits there for the tests, which have others. A test
//! program that is to have windows begins with [`begins_with_the_tests_beside`]: its `build.rs` says so to the linker.

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Once, mpsc};
use std::time::Duration;
use std::{env, fs, process, thread};

use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{class, msg_send};

const STACK: usize = 8 << 20;
/// What `CFRunLoopRunInMode` says where it has nothing to wait for.
const NOTHING_TO_DO: i32 = 1;

static IS_FREE: AtomicBool = AtomicBool::new(false);
static IS_AN_APPS: AtomicBool = AtomicBool::new(false);

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
  static kCFRunLoopDefaultMode: *const c_void;
  safe fn CFRunLoopGetMain() -> *mut c_void;
  fn CFRunLoopStop(of: *mut c_void);
  fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, one: u8) -> i32;
}

unsafe extern "C" {
  static _dispatch_main_q: c_void;
  fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
  fn atexit(does: extern "C" fn()) -> c_int;
  fn main(count: c_int, given: *const *const c_char) -> c_int;
}

/// # Safety
/// For the system alone, in place of `main`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn begins_with_the_tests_beside(count: c_int, given: *const *const c_char) -> c_int {
  IS_FREE.store(true, Ordering::Relaxed);
  let given = given as usize;
  let tests = thread::Builder::new().stack_size(STACK).spawn(move || {
    // SAFETY: Rust has made it to be called once, with what the system gives, which is there as long as the program.
    process::exit(unsafe { main(count, given as *const *const c_char) })
  });
  tests.expect("the system gives a thread");
  while !IS_AN_APPS.load(Ordering::Relaxed) {
    // SAFETY: the name is the system's own.
    if unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1.0, 0) } == NOTHING_TO_DO {
      thread::sleep(Duration::from_millis(10));
    }
  }
  // Not where it is asked for: that is within the queue of this thread, which would do nothing else as long as the app runs.
  // SAFETY: this is the first thread.
  unsafe {
    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
    let _: () = msg_send![app, run];
  }
  0
}

pub fn is_free() -> bool {
  IS_FREE.load(Ordering::Relaxed)
}

type Work = Box<dyn FnOnce() + Send>;

extern "C" fn run(work: *mut c_void) {
  // SAFETY: it comes from `asks`, once.
  let work = unsafe { Box::from_raw(work.cast::<Work>()) };
  autoreleasepool(|_| work());
}

fn does(work: impl FnOnce() + Send + 'static) {
  let work: Work = Box::new(work);
  // SAFETY: the queue is there as long as the program, and `run` takes the box over.
  unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(Box::new(work)).cast(), run) };
}

pub fn asks<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
  let (tells, told) = mpsc::channel();
  does(move || drop(tells.send(work())));
  told.recv().expect("the first thread answers")
}

fn name() -> String {
  format!("simpleharness-tests-{}", process::id())
}

/// From here on the first thread runs an app, which has no icon in the Dock.
pub fn is_an_apps() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    // SAFETY: a function that takes and gives nothing.
    unsafe { atexit(forgets) };
    let name = CString::new(name()).expect("it has no zero");
    asks(move || {
      const WITHOUT_AN_ICON: isize = 1;
      // SAFETY: this is the first thread, and what is made here lasts as long as the program.
      unsafe {
        let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
        let own: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        // By this name the system keeps what the pages do.
        let _: () = msg_send![own, setProcessName: name];
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app, setActivationPolicy: WITHOUT_AN_ICON];
        IS_AN_APPS.store(true, Ordering::Relaxed);
        CFRunLoopStop(CFRunLoopGetMain());
      }
    });
  });
}

extern "C" fn forgets() {
  let Some(home) = env::home_dir() else { return };
  for of in ["WebKit", "Caches", "HTTPStorages"] {
    let _ = fs::remove_dir_all(home.join("Library").join(of).join(name()));
  }
}

/// Of the pages of the browser that this program has.
pub fn processes_of_pages() -> Vec<i32> {
  asks(|| {
    // SAFETY: this is the first thread, and each is asked for what a view, a window or a list has, or a page in this system.
    let mut processes = unsafe {
      let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
      let windows = all(msg_send![app, windows]);
      let inside = windows.into_iter().flat_map(|window| {
        let content: *mut AnyObject = msg_send![window, contentView];
        all(msg_send![content, subviews])
      });
      let page = AnyClass::get(c"WKWebView");
      let is_a_page = |view: &*mut AnyObject| page.is_some_and(|page| msg_send![*view, isKindOfClass: page]);
      let process = |page: *mut AnyObject| -> i32 { msg_send![page, _webProcessIdentifier] };
      inside.filter(is_a_page).map(process).collect::<Vec<_>>()
    };
    processes.retain(|process| *process > 0);
    processes.sort_unstable();
    processes.dedup();
    processes
  })
}

/// # Safety
/// It is an `NSArray`, or nothing, which says that it has none.
unsafe fn all(list: *mut AnyObject) -> Vec<*mut AnyObject> {
  // SAFETY: as above.
  unsafe {
    let many: usize = msg_send![list, count];
    (0..many).map(|at| msg_send![list, objectAtIndex: at]).collect()
  }
}
