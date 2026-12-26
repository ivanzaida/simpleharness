use std::path::Path;
use std::{fs, io};

const FILES: [(&str, &str); 4] = [
  (".claude/skills/commit/SKILL.md", COMMIT),
  // Called as a command of ours, and both can be picked.
  (".agents/skills/plan/SKILL.md", PLAN),
  (".claude/commands/greet.md", "Greet $1 and $2 in one sentence.\n"),
  (".simpleharness/commands/tally.js", include_str!("scripts/tally.js")),
];

const COMMIT: &str = "---
description: Writes a message for the change
disable-model-invocation: true
---

Look at what has changed, and write a message for it in one line.
";

const PLAN: &str = "---
name: plan
description: Plans a crossing with the ferry
---

Find the ferry that fits, and say when it leaves.
";

pub fn write(home: &Path) -> io::Result<()> {
  for (path, text) in FILES {
    let file = home.join(path);
    if !file.exists() {
      if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
      }
      fs::write(file, text)?;
    }
  }
  Ok(())
}
