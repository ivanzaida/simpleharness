use std::env;
use std::error::Error;

mod properties;

fn main() -> Result<(), Box<dyn Error>> {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rerun-if-changed=properties.rs");
  if env::var_os("CARGO_CFG_WINDOWS").is_none() {
    return Ok(());
  }
  properties::give_to(&[
    ("simpleharness-runner", "Runs the agents of simpleharness"),
    ("simpleharness-pdf", "Reads PDF files for simpleharness"),
    (
      "simpleharness-hands",
      "Uses other programs for the agents of simpleharness",
    ),
    ("simpleharness-remote", "Connects your other devices to simpleharness"),
  ])
}
