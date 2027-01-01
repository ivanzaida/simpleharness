use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::core::Effect;
use serde_json::{Value, json};
use simpleharness::desk::Desk;
use simpleharness::known::{Seen, WindowPlace};
use simpleharness::place::{Page, Pane, Place};
use simpleharness_link::chat::{ChatId, What};
use simpleharness_link::commands::{Command, Offered, Whose};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::told::Told;
use simpleharness_link::turn::Ended;
use simpleharness_ui::rows::Mark;

use super::{closes, follow, hidden_window, listed, new_chat, open, page};
use crate::support::conversation::Conversation;
use crate::support::scene::{
  self, CLAUDE, CSV, FERRY_TIMES, HEIC, NOTES_SITE, PHOTO_SORTER, ROUTES, attached, codex, skill,
};
use crate::support::stage::{Reach, Stage};

const WORKTREE: &str = r"C:\Projects\a-worktree";
const SECOND: Duration = Duration::from_secs(1);

fn saved(ask: &Ask) -> Option<Value> {
  match ask {
    Ask::Remember { value, .. } => Some(value.clone()),
    _ => None,
  }
}

/// The pointer, the project and the words.
pub fn behind_commands(ask: &Ask) -> Option<Vec<(String, String, String)>> {
  let Ask::Remember { value, behind_commands } = ask else {
    return None;
  };
  let all = behind_commands.iter().map(|one| {
    let text = value.pointer(&one.text).and_then(Value::as_str).unwrap();
    (
      one.text.clone(),
      one.project.clone(),
      text[one.words.clone()].to_owned(),
    )
  });
  Some(all.collect())
}

fn remembering(value: Value) -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| world.remembered = Some(value));
  stage
}

#[test]
fn known_window_finds_again_how_it_was_left() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let (remembered, side) = (desk.known.remembered(), &desk.side);
  let new = new_chat(&desk);
  new.draft.text.set("For later".to_owned());
  new.draft.pictures.set([attached()].into());
  open(&stage, &desk, HEIC).draft.text.set("Half a sent".to_owned());
  let chat = open(&stage, &desk, ROUTES);
  chat.draft.text.set("Another half".to_owned());
  chat.draft.pictures.set([attached()].into());

  let window = WindowPlace {
    x: 40,
    y: 60,
    width: 1200,
    height: 800,
    is_maximized: true,
  };
  remembered.window.set(Some(window));
  remembered.folded.set(Arc::new([PHOTO_SORTER.to_owned()].into()));
  let typed = Arc::new([("ollama-main".to_owned(), vec!["qwen3".to_owned()])].into());
  remembered.typed.set(Arc::clone(&typed));
  let used: Arc<[With]> = [With {
    account: CLAUDE.to_owned(),
    model: None,
    effort: None,
  }]
  .into();
  remembered.used.set(used.clone());
  let error = Pane::File {
    path: "src/error.rs".to_owned(),
  };
  side.sidebar().set(false);
  side.details().set(false);
  side.open(Pane::Changes { file: None });
  side.open(error.clone());
  side.open(Pane::Proposed { question: 7 });
  let seen = remembered.seen.get_untracked();
  assert!(seen.chats.contains_key(&ROUTES), "{seen:?}");
  closes(&stage, desk);

  let desk = stage.desk();
  let (remembered, side) = (desk.known.remembered(), &desk.side);
  assert_eq!(page(&desk), Place::Chat(ROUTES));
  assert!(!desk.places.leads().get_untracked().back);
  assert_eq!(remembered.window.get_untracked(), Some(window));
  assert_eq!(*remembered.folded.get_untracked(), [PHOTO_SORTER.to_owned()].into());
  assert_eq!(remembered.typed.get_untracked(), typed);
  assert_eq!(remembered.used.get_untracked(), used);
  for chat in [ROUTES, HEIC] {
    let shown = listed(&desk, chat).unwrap();
    assert!(remembered.seen.get_untracked().knows(&shown.chat), "{chat}");
  }
  assert!(!side.sidebar().get_untracked() && !side.details().get_untracked());
  let opened = side.opened().get_untracked();
  assert_eq!(*opened.tabs, [Pane::Changes { file: None }, error.clone()]);
  assert_eq!(opened.shown(), Some(&error));
  for (chat, text) in [
    (desk.known.shown().get_untracked(), "Another half"),
    (open(&stage, &desk, HEIC), "Half a sent"),
    (new_chat(&desk), "For later"),
  ] {
    assert_eq!(chat.draft.text.get_untracked(), text);
    assert!(chat.draft.pictures.get_untracked().is_empty());
  }
}

#[test]
fn known_drafts_say_what_stands_behind_a_command_once_it_is_known_what_is_offered() {
  let stage = Stage::drawn();
  let script = |name: &str| Offered {
    is_script: true,
    ..skill(name, "", Whose::Project)
  };
  let broken = Offered {
    why_not: Some(Told::said("it is broken")),
    ..script("broken")
  };
  stage.change(|world| {
    let notes = skill("notes", "", Whose::Project);
    world.offered = vec![script("deploy"), script("plan"), broken, notes];
  });
  let desk = stage.desk();
  let chat = open(&stage, &desk, HEIC);
  let project = chat.project.get_untracked().unwrap();
  chat.folder_of_worktree.set(Some(WORKTREE.to_owned()));
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Commands(_)));
  let remembered = |words: &str| {
    let words = words.to_owned();
    (format!("/unsent/{HEIC}"), project.clone(), words)
  };
  let saves = |text: &str| {
    chat.draft.text.set(text.to_owned());
    stage.block_on(desk.known.leave());
    stage.asked(behind_commands).pop().unwrap()
  };
  assert_eq!(saves("/notes it"), [remembered(" it")]);
  assert_eq!(saves("/plan it"), []);
  held.go();
  stage.until("it is saved again", || {
    stage.asked(behind_commands).pop().unwrap().is_empty()
  });
  let folders = stage.asked(|ask| match ask {
    Ask::Commands(folder) => Some(folder.clone()),
    _ => None,
  });
  assert!(folders.contains(&WORKTREE.to_owned()), "{folders:?}");
  for text in ["/notes it", "/plan it", "/broken it", "/deploy ", "deploy it"] {
    assert_eq!(saves(text), [], "{text}");
  }
  assert_eq!(saves(" /Deploy it"), [remembered(" it")]);
  chat.draft.picked.set(Some(Command::Script {
    name: "plan".into(),
    file: "plan.js".into(),
  }));
  assert_eq!(saves("/plan it"), [remembered(" it")]);
}

#[test]
fn known_window_finds_the_tabs_of_every_chat_again() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  open(&stage, &desk, HEIC);
  desk.side.open(Pane::Browser);
  desk.side.open(Pane::Changes { file: None });
  desk.side.open(Pane::Browser);
  desk.side.put_away();
  new_chat(&desk);
  desk.side.open(Pane::Browser);
  open(&stage, &desk, ROUTES);
  closes(&stage, desk);

  let desk = stage.desk();
  let opened = |desk: &Desk| desk.side.opened().get_untracked();
  assert!(opened(&desk).tabs.is_empty());
  open(&stage, &desk, HEIC);
  assert_eq!(*opened(&desk).tabs, [Pane::Browser, Pane::Changes { file: None }]);
  assert_eq!(
    (opened(&desk).front(), opened(&desk).is_open),
    (Some(&Pane::Browser), false)
  );
  new_chat(&desk);
  assert_eq!(opened(&desk).shown(), Some(&Pane::Browser));
}

#[test]
fn known_finds_no_empty_pane_again_where_a_proposed_change_had_opened_it() {
  let stage = Stage::with(scene::world_with(scene::csv_edit_asked()));
  let desk = stage.desk();
  let opened = |desk: &Desk| desk.side.opened().get_untracked();
  open(&stage, &desk, CSV);
  stage.until("the change is proposed", || opened(&desk).shown().is_some());
  let Some(Pane::Proposed { question }) = opened(&desk).shown().cloned() else {
    unreachable!("nothing else is open")
  };
  open(&stage, &desk, ROUTES);
  stage.chat(CSV, |chat| chat.add(What::Withdrawn { question }));
  stage.settle();
  closes(&stage, desk);

  let desk = stage.desk();
  open(&stage, &desk, CSV);
  stage.settle();
  assert!(!opened(&desk).is_open && opened(&desk).tabs.is_empty());
}

#[test]
fn known_leaves_out_tabs_before_a_text_that_has_room_without_them() {
  let saves = |length: usize| {
    let stage = Stage::drawn();
    let desk = stage.desk();
    for chat in [HEIC, ROUTES] {
      open(&stage, &desk, chat);
      for file in 0..20 {
        let path = format!("{}/{file}.rs", "deep".repeat(50));
        desk.side.open(Pane::File { path });
      }
    }
    new_chat(&desk).draft.text.set("a".repeat(length));
    stage.block_on(desk.known.leave());
    let last = stage.asked(saved).pop().unwrap();
    assert!(last.to_string().len() < 64 * 1024);
    let tabs = |chat: ChatId| last["tabs"].get(chat.to_string()).is_some();
    (last["unsent_new"].as_str().map(str::len), tabs(HEIC), tabs(ROUTES))
  };
  assert_eq!(saves(50_000), (Some(50_000), true, true));
  assert_eq!(saves(58_000), (Some(58_000), false, true));
  assert_eq!(saves(63_000), (Some(63_000), false, false));
  assert_eq!(
    saves(70_000),
    (Some(0), true, true),
    "nothing else would make room for it"
  );
}

#[test]
fn known_leaves_out_the_panes_that_were_pinned_in_an_older_version() {
  let pinned = json!([{"pane": {"Changes": {"file": null}}, "pinned": true}]);
  let stage = remembering(json!({"page": {"Chat": ROUTES}, "sidebar": false, "pinned": pinned}));
  let desk = stage.desk();
  assert_eq!(page(&desk), Place::Chat(ROUTES));
  assert!(!desk.side.sidebar().get_untracked());
  let opened = desk.side.opened().get_untracked();
  assert!(opened.tabs.is_empty() && !opened.is_open);
  stage.block_on(desk.known.leave());
  assert!(stage.asked(saved).iter().all(|value| value.get("pinned").is_none()));
}

#[test]
fn known_reads_what_is_remembered_before_the_first_page_is_shown() {
  let stage = remembering(json!({"page": {"Chat": ROUTES}}));
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Remembered));
  let desk = stage.desk_of(hidden_window());
  let first = Arc::new(Mutex::new(None));
  let _watching = {
    let (begun, places, first) = (desk.known.has_begun().clone(), desk.places.clone(), first.clone());
    Effect::new(move || {
      if begun.get() {
        first.lock().unwrap().get_or_insert(places.now().get_untracked());
      }
    })
  };
  stage.settle();
  assert!(!desk.known.has_begun().get_untracked() && !desk.known.remembered().is_read.get_untracked());
  held.go();
  stage.until("the page is shown", || desk.known.has_begun().get_untracked());
  assert_eq!(*first.lock().unwrap(), Some(Place::Chat(ROUTES)));
  assert!(desk.known.remembered().is_read.get_untracked());
}

#[test]
fn known_begins_with_a_new_chat_if_the_page_is_gone() {
  let new = Place::NewChat { project: None };
  let of_project = |folder: &str| Place::NewChat {
    project: Some(folder.to_owned()),
  };
  for (remembered, shown) in [
    (Place::Chat(ROUTES), Place::Chat(ROUTES)),
    (Place::Chat(99), new.clone()),
    (Place::Chat(HEIC), new.clone()),
    (of_project(NOTES_SITE), of_project(NOTES_SITE)),
    (of_project(PHOTO_SORTER), new.clone()),
    (Place::Settings(Page::Agents), Place::Settings(Page::Agents)),
    (Place::Settings(Page::Project(PHOTO_SORTER.to_owned())), new.clone()),
  ] {
    let stage = remembering(json!({ "page": remembered }));
    stage.change(|world| {
      let projects = &mut world.settings.projects;
      projects.retain(|project| project.folder != PHOTO_SORTER);
    });
    let desk = stage.desk();
    assert_eq!(page(&desk), shown, "{remembered:?}");
  }
}

#[test]
fn known_counts_what_it_cannot_read_as_not_there() {
  for value in [
    json!("nonsense"),
    json!([1, 2]),
    json!({"page": {"Planet": 5}, "seen": 7}),
  ] {
    let stage = remembering(value.clone());
    let desk = stage.desk();
    assert_eq!(page(&desk), Place::NewChat { project: None }, "{value}");
    assert!(desk.side.sidebar().get_untracked());
  }
  let stage = remembering(
    json!({"page": 5, "sidebar": false, "unsent": {"5": "Still here", "99": "Of nobody"},
    "changing": {"5": [{"planned": "nonsense"}]}}),
  );
  let desk = stage.desk();
  assert!(!desk.side.sidebar().get_untracked());
  assert_eq!(
    open(&stage, &desk, ROUTES).draft.text.get_untracked(),
    "Still here",
    "the rest still counts"
  );

  let stage = Stage::drawn();
  stage.refuses(|ask| matches!(ask, Ask::Remembered), "The disk is full.");
  assert_eq!(page(&stage.desk()), Place::NewChat { project: None });
}

#[test]
fn known_saves_at_most_once_a_second() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  stage.settle();
  stage.wait(SECOND);
  stage.settle();
  stage.wait(SECOND);
  stage.settle();
  stage.forget_asked();
  let texts = || {
    let saved = stage.asked(saved).into_iter();
    let texts = saved.map(|value| value["unsent"]["5"].as_str().map(str::to_owned));
    texts.collect::<Vec<_>>()
  };
  for letter in 'a'..='f' {
    chat.draft.text.update(|text| text.push(letter));
    stage.settle();
  }
  assert!(texts().len() <= 1, "{:?}", texts());
  stage.wait(SECOND);
  stage.settle();
  assert_eq!(texts().last(), Some(&Some("abcdef".to_owned())));
  assert!(texts().len() <= 2, "{:?}", texts());
  let before = texts().len();
  for _ in 0..3 {
    stage.wait(SECOND);
    stage.settle();
  }
  assert_eq!(texts().len(), before, "nothing has changed");
}

#[test]
fn known_leaves_out_the_longest_texts_if_there_is_no_room() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let long = |length: usize| "ä".repeat(length / 2);
  open(&stage, &desk, HEIC).draft.text.set(long(50_000));
  open(&stage, &desk, ROUTES).draft.text.set(long(20_000));
  new_chat(&desk).draft.text.set(long(30_000));
  stage.block_on(desk.known.leave());
  let last = stage.asked(saved).pop().unwrap();
  assert!(last.to_string().len() < 64 * 1024);
  let lengths = |value: &Value| value.as_str().map(str::len);
  assert_eq!(
    (
      lengths(&last["unsent"]["4"]),
      lengths(&last["unsent"]["5"]),
      lengths(&last["unsent_new"])
    ),
    (None, Some(20_000), Some(30_000))
  );
}

#[test]
fn known_keeps_the_shorter_texts_with_an_empty_pane_open_in_a_new_chat() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  open(&stage, &desk, HEIC).draft.text.set("a".repeat(70_000));
  open(&stage, &desk, ROUTES).draft.text.set("Half a sent".to_owned());
  new_chat(&desk).draft.text.set("For later".to_owned());
  desk.side.bring_back();
  let opened = desk.side.opened().get_untracked();
  assert!(opened.is_open && opened.tabs.is_empty());
  stage.block_on(desk.known.leave());
  let last = stage.asked(saved).pop().unwrap();
  assert!(last.to_string().len() < 64 * 1024);
  assert_eq!(last["unsent"], json!({"5": "Half a sent"}));
  assert_eq!(last["unsent_new"], json!("For later"));
  assert_eq!(last["tabs_new"]["is_open"], json!(true));
}

#[test]
fn known_keeps_what_was_being_changed_in_a_chat_that_nobody_opens() {
  let with = With {
    account: CLAUDE.to_owned(),
    model: None,
    effort: None,
  };
  let changing = |length: usize| {
    let was = json!({"text_hash": "", "pictures": 0, "with": with, "times": {"next": 1, "clock": "09:00"}});
    let was: Value = serde_json::from_value(was).unwrap();
    json!([{"planned": 5, "was": was, "text": "ä".repeat(length / 2), "left_out": [0], "with": with}])
  };
  let all = json!({"changing": {"4": changing(50_000), "5": changing(20_000), "99": changing(10)}});
  let stage = remembering(all);
  let desk = stage.desk();
  new_chat(&desk).draft.text.set("ä".repeat(15_000));
  stage.block_on(desk.known.leave());
  let last = stage.asked(saved).pop().unwrap();
  let texts = |id: &str| last["changing"][id][0]["text"].as_str().map(str::len);
  assert_eq!([texts("4"), texts("5"), texts("99")], [None, Some(20_000), None]);
  assert_eq!(last["changing"]["5"][0]["left_out"], json!([0]));
  assert_eq!(last["unsent_new"].as_str().map(str::len), Some(30_000));
}

#[test]
fn known_leaves_out_what_was_seen_longest_ago_if_there_is_no_room() {
  let stage = Stage::drawn();
  let changed = 1_700_000_000_000;
  stage.change(|world| {
    world.chats = (1..=6000)
      .map(|id| {
        let at = changed + id * 1000;
        Conversation::new(id, FERRY_TIMES, "", at)
      })
      .collect();
  });
  let desk = stage.desk();
  let seen = Seen {
    all_before: 0,
    chats: (1..=6000).map(|id| (id, changed + id * 1000)).collect(),
    ..Seen::default()
  };
  desk.known.remembered().seen.set(Arc::new(seen));
  new_chat(&desk).draft.text.set("Kept".to_owned());
  stage.block_on(desk.known.leave());
  let last = stage.asked(saved).pop().unwrap();
  assert!(last.to_string().len() < 64 * 1024);
  let kept: Seen = serde_json::from_value(last["seen"].clone()).unwrap();
  assert!(
    kept.chats.len() > 1000 && kept.chats.contains_key(&6000),
    "{}",
    kept.chats.len()
  );
  let chats = desk.known.chats().get_untracked();
  assert!(chats.iter().all(|shown| kept.knows(&shown.chat)), "none has a dot now");
}

#[test]
fn known_sees_a_chat_as_long_as_it_is_shown_in_front() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let seen = desk.known.remembered().seen.clone();
  let last_seen = |chat| seen.get_untracked().chats.get(&chat).copied();
  let turn = |id| {
    stage.wait(SECOND);
    stage.chat(id, |chat| {
      chat.said("Go on");
      chat.begins(&codex());
      chat.wait(1);
      chat.ends(Ended::Done);
    });
    stage.until("the end is told with its time", || {
      let at_the_runner = stage.world(|world| world.chat(id).unwrap().listed.changed);
      listed(&desk, id).is_some_and(|shown| shown.chat.changed == at_the_runner)
    });
    listed(&desk, id).unwrap().chat.changed
  };
  let mark = |id| desk.known.mark(&listed(&desk, id).unwrap());

  open(&stage, &desk, ROUTES);
  let had_a_dot = Arc::new(AtomicBool::new(false));
  let _watching = {
    let (known, had_a_dot) = (desk.known.clone(), had_a_dot.clone());
    Effect::new(move || {
      let chats = known.chats().get();
      let own = chats.iter().find(|shown| shown.chat.id == ROUTES).unwrap();
      had_a_dot.fetch_or(known.mark(own) == Some(Mark::New), Ordering::Relaxed);
    })
  };
  let changed = turn(ROUTES);
  assert_eq!((last_seen(ROUTES), mark(ROUTES)), (Some(changed), None));
  assert!(!had_a_dot.load(Ordering::Relaxed));

  turn(HEIC);
  assert_eq!(mark(HEIC), Some(Mark::New), "it is not shown");
  open(&stage, &desk, HEIC);
  assert_eq!(mark(HEIC), None);

  let before = last_seen(HEIC);
  desk.places.in_front().set(false);
  turn(HEIC);
  assert_eq!((last_seen(HEIC), mark(HEIC)), (before, Some(Mark::New)));
  desk.places.in_front().set(true);
  assert_eq!(mark(HEIC), None);

  let before = last_seen(HEIC);
  desk.places.go(Place::Settings(Page::General));
  turn(HEIC);
  assert_eq!((last_seen(HEIC), mark(HEIC)), (before, Some(Mark::New)));
}

#[test]
fn known_saves_what_happened_without_a_runner_once_there_is_one() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.settle();
  stage.wait(SECOND);
  stage.settle();
  stage.wait(SECOND);
  stage.reach(Reach::Waits);
  stage.crash();
  stage.settle();
  new_chat(&desk).draft.text.set("Meanwhile".to_owned());
  stage.settle();
  let follows = stage.asked(follow).len();
  stage.reach(Reach::Works);
  stage.until("it is there again", || stage.asked(follow).len() > follows);
  stage.settle();
  stage.wait(SECOND);
  stage.until("it is saved", || {
    let remembered = stage.world(|world| world.remembered.clone());
    remembered.is_some_and(|value| value["unsent_new"] == "Meanwhile")
  });
}
