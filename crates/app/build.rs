//! Windows gives the first thread of a program one megabyte, and lurq builds and lays out a page on that thread: without
//! optimization a page of many parts needs more.

fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rustc-link-arg-bins=/STACK:8388608");
}
