use std::collections::HashSet;

use simpleharness_core::browser::{Browser, Options};
use simpleharness_core::tools::ToolAnswer;
use simpleharness_core::tools::approval::Mode;
use simpleharness_link::chat::{Entry, Next};

use super::*;
use crate::web::Site;

pub async fn number(room: &Room, text: &str) -> u64 {
  let is_it = |what: &What| *what == What::Said(text.into());
  let mut watch = room.chat().watch(0);
  loop {
    match in_time(watch.next()).await.unwrap() {
      Next::Entries(entries) | Next::Waiting { entries, .. } => {
        if let Some(Entry { number, .. }) = entries.iter().find(|entry| is_it(&entry.what)) {
          return *number;
        }
      }
      back => panic!("{back:?}"),
    }
  }
}

fn gives(helper: Option<u32>, task: &str) -> Value {
  let mut order = json!({"agent": "Codex", "task": task});
  if let Some(helper) = helper {
    order["helper"] = helper.into();
  }
  order
}

#[tokio::test]
async fn room_forgets_what_its_helpers_did_behind_where_one_goes_back() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  office.cast.lists(
    CODEX,
    vec![helpers::model("a", "A", &["low"]), helpers::model("b", "B", &["high"])],
  );
  for (session, text) in [
    ("h1", "First."),
    ("h1", "Second."),
    ("h2", "Third."),
    ("h4", "Anew."),
    ("h4", "Anew."),
    ("h3", "Fourth."),
  ] {
    office.cast.plays(CODEX, says(session, text));
  }
  let first = async |stage: Stage| {
    stage.step(Step::Session("c1".into())).await;
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    let order = json!({"agent":"Codex", "task":"Look.", "model":"a","effort":"low"});
    succeeds(stage.uses("delegate", order).await);
  };
  let second = async |stage: Stage| {
    let order = json!({"agent":"Codex", "task":"Look again.", "helper":1,"model":"b","effort":"high"});
    succeeds(stage.uses("delegate", order).await);
    let said = succeeds(stage.uses("delegate", gives(None, "Look elsewhere.")).await);
    assert!(said.contains("Helper 2"), "{said}");
  };
  let third = async |stage: Stage| {
    let edit = json!({"path": "a.txt", "old_string": "one", "new_string": "two"});
    refused(stage.uses("edit_file", edit).await, "read");
    let none = "There is no helper 2";
    refused(stage.uses("delegate", gives(Some(2), "Go on.")).await, none);
    succeeds(stage.uses("delegate", gives(Some(1), "Go on.")).await);
  };
  office.cast.plays(CLAUDE, scene(first));
  office.cast.plays(CLAUDE, scene(second));
  screen.say(&room, "One.", CLAUDE).await;
  screen.say(&room, "Two.", CLAUDE).await;
  until(|| !room.works()).await;
  let two = number(&room, "Two.").await;
  let went_back = in_time(room.go_back(two, HashSet::new())).await;
  assert_eq!(went_back.unwrap(), (message("Two."), Vec::new()));

  // A new room hears from the chat what this one knows.
  let chat = room.chat().id();
  office.cast.plays(CLAUDE, scene(third));
  office.cast.plays(CLAUDE, scene(third));
  let mut screen = Screen::of(&room);
  screen.done().await;
  screen.say(&room, "Three.", CLAUDE).await;
  let given = office.cast.given();
  let [.., agent, helper] = &given[..] else {
    panic!("{given:?}")
  };
  assert_eq!((agent.account.as_str(), &agent.session), (CLAUDE, &None));
  assert_eq!(helper.model.as_deref(), Some("a"));
  assert_eq!(helper.effort.as_deref(), Some("low"));
  // Its own conversation has what is gone here.
  assert_eq!((helper.account.as_str(), &helper.session), (CODEX, &None));
  assert!(
    helper.prompt.contains("First.") && !helper.prompt.contains("Second."),
    "{}",
    helper.prompt
  );
  until(|| !room.works()).await;
  drop(room);
  let log = office.path(&format!("logs/{chat}.jsonl"));
  until(|| ToolLog::open(&log).is_ok()).await;
  let room = office.open(chat).await;
  screen.say(&room, "Four.", CLAUDE).await;
  let helper = office.cast.last();
  assert_eq!(helper.model.as_deref(), Some("a"));
  assert_eq!(helper.effort.as_deref(), Some("low"));

  let new = async |stage: Stage| {
    let said = succeeds(stage.uses("delegate", gives(None, "Look elsewhere.")).await);
    assert!(said.contains("Helper 2") && said.contains("Fourth."), "{said}");
  };
  office.cast.plays(CLAUDE, scene(new));
  screen.say(&room, "Five.", CLAUDE).await;
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_room_closes_the_pages_of_whoever_no_longer_knows_of_them() {
  let page =
    "<title>Shop</title><p id=who></p><script>who.textContent = `Here is ${document.cookie || 'nobody'}`;</script>";
  let site = Site::of(&[("/", page)]).await;
  let profiles = tempfile::tempdir().unwrap();
  let mut office = Office::new(&[]).await;
  let options = Options {
    profiles: profiles.path().into(),
    ..Options::default()
  };
  Arc::get_mut(&mut office.parts).unwrap().browser = Browser::with(options);
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);

  let opens = json!({"code": format!(
    "await page.goto('{}'); await page.evaluate(() => {{ document.cookie = 'name=ada'; }});",
    site.url("/")
  )});
  let looks = json!({"code": "show(await page.look());"});
  let helper = |session: &'static str, uses: &Value, ends: fn(ToolAnswer)| {
    let uses = uses.clone();
    scene(async move |stage: Stage| {
      stage.step(Step::Session(session.into())).await;
      ends(stage.uses("browser", uses).await);
      stage.step(Step::Text("Done.".into())).await;
    })
  };
  let is_opened = |answer| drop(succeeds(answer));
  let is_there = |answer| assert!(succeeds(answer).contains("begins -----\nHere is nobody\n"));
  let is_new = |answer| refused(answer, "The page is empty still.");
  for played in [
    helper("h1", &opens, is_opened),
    helper("h2", &opens, is_opened),
    helper("h1", &looks, is_there),
    helper("h3", &looks, is_new),
  ] {
    office.cast.plays(CODEX, played);
  }

  let main = opens.clone();
  let first = async |stage: Stage| {
    succeeds(stage.uses("browser", main).await);
    succeeds(stage.uses("delegate", gives(None, "Open it.")).await);
  };
  let second = async |stage: Stage| {
    let said = succeeds(stage.uses("delegate", gives(None, "Open it too.")).await);
    assert!(said.contains("Helper 2"), "{said}");
  };
  let third = async |stage: Stage| {
    let why = "What was open before is gone, for the user has gone back in the conversation.";
    refused(stage.uses("browser", looks).await, why);
    succeeds(stage.uses("delegate", gives(Some(1), "Look at it.")).await);
    let said = succeeds(stage.uses("delegate", gives(None, "Look at it.")).await);
    assert!(said.contains("Helper 2"), "{said}");
  };
  office.cast.plays(CLAUDE, scene(first));
  office.cast.plays(CLAUDE, scene(second));
  office.cast.plays(CLAUDE, scene(third));
  screen.say(&room, "One.", CLAUDE).await;
  screen.say(&room, "Two.", CLAUDE).await;
  until(|| !room.works()).await;
  let two = number(&room, "Two.").await;
  in_time(room.go_back(two, HashSet::new())).await.unwrap();
  let mut screen = Screen::of(&room);
  screen.done().await;
  screen.say(&room, "Three.", CLAUDE).await;
}
