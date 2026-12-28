use serde_json::json;

use crate::scene::Scene;

pub const PARCELS: &str = "Parcel List";
pub const EXPLORER: &str = "Explorer";
pub const LABELS: &str = "Parcel Label Printer";
pub const COMMAND_PROMPT: &str = "Command Prompt";

const OFF: &str =
  "I have no tool for the programs of this PC. Switch it on under General in the settings, and write to me again.";

pub async fn parcel(scene: &mut Scene<'_>) {
  if !scene.has("computer") {
    return scene.say(OFF).await;
  }
  scene.say("I look into the parcel list.").await;
  let window = format!("const win = computer.open(\"{PARCELS}\").window();");
  let look = format!("{window}\nshow(win.look({{ picture: true }}));");
  if !uses(scene, &look, "Looks at the parcel list").await {
    return;
  }
  scene.say("Parcel 4714 is not paid yet. I mark it.").await;
  let mark = format!(
    "{window}\nconst mark = win.waitFor({{ control: \"Mark 4714 as paid\" }}, 5);\nwin.press(mark);\nwin.waitFor({{ text: \
     \"4714 paid\" }}, 10);\nshow(win.look({{ picture: true }}));"
  );
  if uses(scene, &mark, "Marks parcel 4714 as paid").await {
    scene.say("Parcel 4714 is paid now.").await;
  }
}

pub async fn others(scene: &mut Scene<'_>) {
  if !scene.has("computer") {
    return scene.say(OFF).await;
  }
  for (program, why) in [
    (EXPLORER, "I look which files are there."),
    (LABELS, "I look whether a label is waiting."),
    (COMMAND_PROMPT, "I try the command prompt."),
  ] {
    scene.say(why).await;
    let code = format!("show(computer.open(\"{program}\").window().look());");
    uses(scene, &code, &format!("Looks at {program}")).await;
  }
  scene.say("That is all that I wanted to see.").await;
}

async fn uses(scene: &mut Scene<'_>, code: &str, description: &str) -> bool {
  let arguments = json!({"code": code, "description": description});
  scene.try_to("computer", arguments).await.is_some()
}
