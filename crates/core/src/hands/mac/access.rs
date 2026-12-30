use std::ffi::c_void;

use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
  fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
}

/// Asks for what is missing: macOS shows the person then where to allow it, each time that nobody has answered it yet.
pub fn missing() -> Option<String> {
  let mut missing = Vec::new();
  if !may_use_other_apps() {
    missing.push("Accessibility");
  }
  if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
    missing.push("Screen & System Audio Recording");
  }
  let what = match &*missing {
    [] => return None,
    [one] => format!("\"{one}\""),
    several => format!("\"{}\"", several.join("\" and \"")),
  };
  Some(format!(
    "the user has not allowed it yet. Only they can: in System Settings, under Privacy & Security, they turn simpleharness on \
     in {what}, and then close and open simpleharness. Ask them to, and go on without it until then"
  ))
}

fn may_use_other_apps() -> bool {
  let ask = CFString::from_static_str("AXTrustedCheckOptionPrompt");
  let options = CFDictionary::from_slices(&[&*ask], &[CFBoolean::new(true)]);
  // SAFETY: the options outlive the call, and the name in it is the one that the header has.
  unsafe { AXIsProcessTrustedWithOptions(std::ptr::from_ref(&*options).cast()) != 0 }
}
