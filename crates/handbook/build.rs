//! Windows gives the first thread one megabyte. Without optimization lurq needs more to lay out a page of many parts.

fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
    println!("cargo:rustc-link-arg-bins=/STACK:8388608");
  }
  if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "macos") {
    // `crates/ui/src/screen/first_thread.rs`: a Mac draws the pictures of the tests on the first thread alone.
    println!("cargo:rustc-link-arg-tests=-Wl,-e,_begins_with_the_tests_beside");
  }
}
