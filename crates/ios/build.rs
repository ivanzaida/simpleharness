fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rerun-if-changed=simulator.entitlements");
  if std::env::var("CARGO_CFG_TARGET_ABI").is_ok_and(|abi| abi == "sim") {
    // The simulator gives a keychain only to a program that brings this. On an iPhone the signature has it.
    let folder = std::env::var("CARGO_MANIFEST_DIR").expect("cargo names the folder of the crate");
    for part in ["-sectcreate", "__TEXT", "__entitlements"] {
      println!("cargo:rustc-link-arg-bins=-Xlinker");
      println!("cargo:rustc-link-arg-bins={part}");
    }
    println!("cargo:rustc-link-arg-bins=-Xlinker");
    println!("cargo:rustc-link-arg-bins={folder}/simulator.entitlements");
  }
  if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "macos") {
    // `crates/ui/src/screen/first_thread.rs`: a Mac draws the pictures of the tests on the first thread alone.
    println!("cargo:rustc-link-arg-tests=-Wl,-e,_begins_with_the_tests_beside");
  }
}
