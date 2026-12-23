//! Windows gives the first thread one megabyte. Without optimization lurq needs more to lay out a page of many parts.

fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rustc-link-arg-bins=/STACK:8388608");
}
