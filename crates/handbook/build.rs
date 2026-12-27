//! Windows gives the first thread one megabyte. Without optimization lurq needs more to lay out a page of many parts.

fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
    println!("cargo:rustc-link-arg-bins=/STACK:8388608");
  }
}
