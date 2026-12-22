//! `prove <agent>`

use super::program;

/// Our own loop, the scripted model, the real runner and the real tools, from the prompt to the verdict.
#[test]
fn prove_believes_our_own_loop_with_the_real_tools() {
  let (code, said, _) = program(&["deepseek", "--fake"]);
  assert_eq!(code, Some(0), "{said}");
  assert!(said.contains("\nproven: DeepSeek repaired the sample"), "{said}");
  // Without this it would be judged like a run with a real model, where the offer cannot be seen.
  assert!(
    said.contains("--- tools DeepSeek was offered\napply_patch, ask_user, "),
    "{said}"
  );
}
