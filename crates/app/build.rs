use std::env;
use std::error::Error;

#[path = "../core/properties.rs"]
mod properties;

fn main() -> Result<(), Box<dyn Error>> {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rerun-if-changed=../core/properties.rs");
  if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "macos") {
    // `crates/ui/src/screen/first_thread.rs`: Rust runs its tests from the first thread, and WebKit works on no other.
    println!("cargo:rustc-link-arg-tests=-Wl,-e,_begins_with_the_tests_beside");
  }
  if env::var_os("CARGO_CFG_WINDOWS").is_none() {
    return Ok(());
  }
  // Windows gives the first thread one megabyte. Without optimization lurq needs more to lay out a page of many parts.
  println!("cargo:rustc-link-arg-bins=/STACK:8388608");

  properties::give_to(&[("simpleharness", "simpleharness")])
}
