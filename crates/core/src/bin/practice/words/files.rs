use std::path::Path;
use std::time::Duration;

use serde_json::json;

use crate::project;
use crate::scene::Scene;

/// For a project in which there is nothing that the agents know how to change.
pub const NOTES: &str = "practice.md";

pub async fn read(scene: &mut Scene<'_>) {
  scene.say("I look around in the project first.").await;
  if scene.try_to("list_files", json!({})).await.is_none() {
    return;
  }
  let texts = find(scene, "*.{rs,md,toml,py,js,ts,cs,java,go,txt,csv,json}").await;
  let _ = scene
    .call("search", json!({"pattern": r"fn |def |class |function |^# "}))
    .await;
  let pictures = find(scene, "*.{png,jpg,jpeg,gif,webp}").await;
  let mut read = String::new();
  for path in texts.iter().take(3).chain(pictures.first()) {
    // It asks for a file with keys, and a picture can be broken.
    if scene.try_to("read_file", json!({"path": path})).await.is_some() {
      read += &format!("- `{path}`\n");
    }
  }
  let said = match read.is_empty() {
    true => "I have read nothing in this project.".into(),
    false => format!(
      "There are **{} files with text** and {} with pictures. I have read these:\n\n{read}\nThe rest looks alike.",
      texts.len(),
      pictures.len()
    ),
  };
  scene.say(&said).await;
  if let Some(path) = pictures.first() {
    scene.say(&format!("\n\n![First picture](<{path}>)")).await;
  }
}

/// Those that were changed last come first.
async fn find(scene: &mut Scene<'_>, pattern: &str) -> Vec<String> {
  let found = scene.call("list_files", json!({"pattern": pattern})).await;
  if found.failed || found.text.starts_with("No file matches") {
    return Vec::new();
  }
  // Behind an empty line come notes about what is not in the list.
  let paths = found
    .text
    .lines()
    .take_while(|line| !line.is_empty() && !line.starts_with('['));
  paths.map(Into::into).collect()
}

pub async fn cleanup(scene: &mut Scene<'_>) {
  let path = "practice-cleanup.txt";
  let patch = format!("*** Begin Patch\n*** Add File: {path}\n+temporary\n*** End Patch");
  if !scene
    .try_to("apply_patch", json!({"patch": patch}))
    .await
    .is_some_and(|answer| answer.starts_with("Added "))
  {
    return;
  }
  let remove = if cfg!(windows) {
    "Remove-Item -LiteralPath"
  } else {
    "rm"
  };
  let run = json!({"command": format!("{remove} {path}"), "description": "Deletes the temporary practice file"});
  if scene.try_to("run_command", run).await.is_some() {
    scene.say("The temporary file is gone.").await;
  }
}

pub async fn edit(scene: &mut Scene<'_>) {
  scene.say("I read the import first.").await;
  let code = scene.call("read_file", json!({"path": project::CODE})).await;
  if code.failed || !code.text.contains(project::WRONG_LINE) {
    return take_notes(scene, NOTES).await;
  }
  let _ = scene
    .call("search", json!({"pattern": "read_rows", "path": "src"}))
    .await;
  scene
    .say(
      "The loop only keeps lines that end with a newline, so a file without one at the end loses its last row. I'll \
       remove that check.",
    )
    .await;
  let edit = json!({"path": project::CODE, "old_string": project::WRONG_LINE, "new_string": project::RIGHT_LINE});
  if scene.try_to("edit_file", edit).await.is_none() {
    return;
  }
  let tests = json!({"path": project::TESTS, "content": project::CSV_ROWS});
  if scene.try_to("write_file", tests).await.is_none() {
    return;
  }
  let said = format!(
    "The last row is kept now, with and without a line end behind it.\n\n- `{}`: the loop ends when nothing more \
     comes\n- `{}`: three new tests",
    project::CODE,
    project::TESTS
  );
  scene.say(&said).await;
}

pub async fn take_notes(scene: &mut Scene<'_>, path: &str) {
  let notes = scene.call("read_file", json!({"path": path})).await;
  // Each line comes with its number and a tab.
  let count = |line: &str| {
    line
      .split_once('\t')?
      .1
      .strip_prefix("Edited ")?
      .strip_suffix(" times.")?
      .parse()
      .ok()
  };
  let times: Option<u32> = notes.text.lines().find_map(count);
  let change = match times {
    Some(times) => {
      let edit = json!({
        "path": path,
        "old_string": format!("Edited {times} times."),
        "new_string": format!(
          "- Round {}: looked at it once more in `{}`\n\nEdited {} times.",
          times + 1,
          scene.workspace.display(),
          times + 1
        ),
      });
      scene.try_to("edit_file", edit).await
    }
    None => {
      let content = format!(
        "# Notes\n\nThis file is for practising, and can be removed.\n\n- Round 1: made this file in `{}`\n\nEdited 1 times.\n",
        scene.workspace.display()
      );
      scene
        .try_to("write_file", json!({"path": path, "content": content}))
        .await
    }
  };
  if change.is_some() {
    scene
      .say(&format!("There is nothing to repair here, so I wrote into `{path}`."))
      .await;
  }
}

pub async fn of_project(scene: &mut Scene<'_>) {
  let worktrees = Path::new(".simpleharness").join("worktrees");
  let place = scene.workspace.ancestors().find(|folder| folder.ends_with(&worktrees));
  let project = place.and_then(|place| place.ancestors().nth(2));
  let project = project.unwrap_or(&scene.workspace).to_owned();
  scene.say("I write into the folder of the project.").await;
  take_notes(scene, &project.join(NOTES).to_string_lossy()).await;
}

pub async fn in_a_worktree(scene: &mut Scene<'_>) {
  const BRANCH: &str = "practice-beside";
  scene.say("I try it in a worktree of its own, beside this chat.").await;
  let Some(made) = scene.try_to("worktree_add", json!({"branch_name": BRANCH})).await else {
    return;
  };
  let folder = made.split('`').nth(1).unwrap_or_default();
  take_notes(scene, &Path::new(folder).join(NOTES).to_string_lossy()).await;
  if let Some(deleted) = scene.try_to("worktree_delete", json!({"branch_name": BRANCH})).await {
    scene.say(&deleted).await;
  }
}

pub async fn in_two_worktrees(scene: &mut Scene<'_>) {
  const DELETED: &str = "practice-csv-crate";
  const KEPT: &str = "practice-own-reader";
  if scene
    .try_to("worktree_add", json!({"branch_name": DELETED}))
    .await
    .is_none()
  {
    return;
  }
  // It is still there from the last time.
  let is_refused = scene
    .try_to("worktree_add", json!({"branch_name": KEPT}))
    .await
    .is_none();
  if !is_refused {
    scene
      .say("Each version gets a folder and a branch of its own. The project stays as it is.")
      .await;
  }
  let mut told = String::new();
  for branch in [DELETED, KEPT].into_iter().take(1 + usize::from(is_refused)) {
    if let Some(deleted) = scene.try_to("worktree_delete", json!({"branch_name": branch})).await {
      told += &format!("{deleted}\n\n");
    }
  }
  if !told.is_empty() {
    scene.say(told.trim_end()).await;
  }
}

pub async fn outside(scene: &mut Scene<'_>) {
  let file = scene.place.outside().to_string_lossy().into_owned();
  scene.say("The timetable is in another folder. I read it there.").await;
  if let Some(text) = scene.try_to("read_file", json!({"path": file})).await {
    let lines = text.lines().count();
    scene.say(&format!("I could read it. It has {lines} lines.")).await;
  }
}

pub async fn glance(scene: &mut Scene<'_>, at: usize) {
  scene.think(Duration::from_millis(300)).await;
  let _ = match at % 3 {
    0 => scene.call("list_files", json!({})).await,
    1 => scene.call("search", json!({"pattern": "TODO|FIXME"})).await,
    _ => scene.call("list_files", json!({"pattern": "*.md"})).await,
  };
}
