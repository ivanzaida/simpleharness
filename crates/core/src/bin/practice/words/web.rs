use serde_json::json;

use crate::scene::Scene;
use crate::site::{ABOUT_CSV, FIGMA, GITHUB, TICKETS, TIMETABLE};

pub async fn page(scene: &mut Scene<'_>) {
  scene.say("The timetable is on the web too. I read it there.").await;
  if scene.try_to("web_fetch", json!({"url": TIMETABLE})).await.is_some() {
    scene
      .say("The page has four departures. The first ferry leaves the harbour at 07:40.")
      .await;
  }
}

pub async fn browser(scene: &mut Scene<'_>) {
  scene.say("I try whether one can book a ticket.").await;
  let look = format!(
    "await page.goto({});\nshow(await page.look());\nawait page.screenshot();",
    json!(TICKETS)
  );
  if scene.try_to("browser", json!({"code": look})).await.is_none() {
    return;
  }
  let book = "await page.fill(\"#who\", \"Ada\");\nawait page.selectOption(\"#route\", \"B1\");\nawait \
              page.click(\"text=Book\");\nawait page.waitForSelector(\"text=Booked\");\nshow(await \
              page.look(\"#said\"));\nawait page.screenshot();";
  if scene.try_to("browser", json!({"code": book})).await.is_some() {
    scene.say("It works: Ada has a ticket for the lighthouse.").await;
  }
}

pub async fn link(scene: &mut Scene<'_>) {
  scene
    .say("The tickets have a link to a map at another site. I follow it.")
    .await;
  let there = format!(
    "await page.goto({});\nawait page.click(\"text=Map of the island\");\nshow(await page.look());",
    json!(TICKETS)
  );
  let back = "await page.click(\"text=Back to the tickets\");\nshow(await page.look());".into();
  for (code, said) in [
    (
      there,
      "The lighthouse stands in the north. I look once more where the page is.",
    ),
    ("show(await page.look());".into(), "Now back to the tickets."),
    (back, "Both links work."),
  ] {
    if scene.try_to("browser", json!({ "code": code })).await.is_none() {
      return;
    }
    scene.say(said).await;
  }
}

/// The window has a browser of its own, which does not find our made-up names, so this page has the address of our site.
pub async fn pane(scene: &mut Scene<'_>) {
  let tickets = json!(scene.site.at("tickets"));
  scene
    .say("I look out of your sight whether the tickets are there, and then I show them to you.")
    .await;
  let look = format!("await page.goto({tickets});\nshow(await page.look());");
  if scene.try_to("browser", json!({"code": look})).await.is_none() {
    return;
  }
  let shows = format!(
    "const shown = await browser.show({tickets});\nshow(await shown.look());\nawait shown.click(\"text=Book\");"
  );
  if scene.try_to("browser", json!({"code": shows})).await.is_none() {
    return;
  }
  scene.say("One can book there. For whom is yours to say.").await;
  let ask = "const shown = (await browser.shown()).at(-1);\nif (await shown.ask(\"Please write your name there and press \
             Book. Then I look at it.\")) {\n  show(await shown.look());\n  await shown.screenshot();\n} else {\n  \
             show(\"Not now.\");\n}";
  let Some(said) = scene.try_to("browser", json!({"code": ask})).await else {
    return;
  };
  let end = match said.contains("Booked: ") {
    true => "You have a ticket. The page stays open for you.",
    false => "Then I leave it at that. The page stays open for you.",
  };
  scene.say(end).await;
}

pub async fn search(scene: &mut Scene<'_>) {
  scene.say("I look up what the rule is.").await;
  let query = json!({"query": "csv last record without line end"});
  if scene.try_to("web_search", query).await.is_none() {
    return;
  }
  if scene.try_to("web_fetch", json!({"url": ABOUT_CSV})).await.is_some() {
    scene
      .say("The last record may or may not have a line end, so the import has to take both.")
      .await;
  }
}

pub async fn server(scene: &mut Scene<'_>) {
  let issues = format!("{GITHUB}__list_issues");
  if !scene.has(&issues) {
    let why = format!("I have no tools of {GITHUB} here: it is switched off, removed or not connected yet.");
    return scene.say(&why).await;
  }
  scene.say("I look whether somebody has reported it already.").await;
  let open = json!({"repo": "ferry-times", "state": "open"});
  if scene.try_to(&issues, open).await.is_none() {
    return;
  }
  let issue = json!({
    "repo": "ferry-times",
    "title": "The last row of a CSV file gets lost",
    "body": "A file whose last line has no line end is read without that line.\n\nTo see it:\n\n1. Export the timetable \
             from the spreadsheet.\n2. Import it.\n3. The last departure is missing.\n\nExpected: all departures are there.",
    "labels": "bug, import",
  });
  if scene.try_to(&format!("{GITHUB}__create_issue"), issue).await.is_some() {
    scene
      .say("I have opened #42 for it. It is only made up, like all that this server says.")
      .await;
  }
  // Only once somebody has signed in there.
  let design = format!("{FIGMA}__get_design_context");
  if scene.has(&design) && scene.try_to(&design, json!({"frame": "Departures"})).await.is_some() {
    scene.say(&format!("{FIGMA} answers as well.")).await;
  }
}
