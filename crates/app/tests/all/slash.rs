use std::time::Duration;

use lurq::app::events::{ClipboardContent, MouseButton};
use serde_json::json;
use simpleharness::chat::attached::Read;
use simpleharness::known::{OpenChat, Opening};
use simpleharness::place::{Page, Pane, Place};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{Begun, Compacted, Message, Question, Reply, What};
use simpleharness_link::commands::{Command, Offered, Whose};
use simpleharness_link::memory::{Memory, SaidBefore, Written};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::question::{PlanReply, ProposedPlan};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Step};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::{REDO, written_with_ctrl};

use crate::message_box::{both, has, reads_slowly};
use crate::naming::finds_what_is_drawn;
use crate::support::conversation::{Conversation, who};
use crate::support::scene::{
  self, CLAUDE, CODEX, CSV, FERRY_TIMES, Far, NORTHWIND, PHOTO_SORTER, ROUTES, codex, csv, now, skill, world_with,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::usage;

const TEXT: &str = "message-text";
const MENU: &str = "message-commands";
const FIRST: &str = "message-commands-0";
const HOUR: u64 = 60 * 60_000;
const REST: Duration = Duration::from_secs(1);

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.click(TEXT);
  screen.settle();
  screen
}

fn new_chat(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.key("Ctrl+N");
  screen.settle();
  screen.click(TEXT);
  screen
}

fn working() -> Stage {
  Stage::with(world_with(csv(Far::Delegated)))
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |sign| ('\u{e000}'..='\u{f8ff}').contains(&sign);
  let says = screen.text(id).replace(is_symbol, "");
  says.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rows(screen: &Screen<'_>) -> Vec<String> {
  let ids = (0..).map(|at| format!("{MENU}-{at}"));
  let there = ids.take_while(|id| screen.is_there(id));
  there.map(|id| says(screen, &id)).collect()
}

fn names(screen: &Screen<'_>) -> Vec<String> {
  let rows = rows(screen).into_iter();
  rows
    .map(|row| row.split(' ').next().unwrap_or_default().to_owned())
    .collect()
}

fn writes(screen: &mut Screen<'_>, text: &str) {
  screen.write(text);
  screen.settle();
}

fn types(screen: &mut Screen<'_>, text: &str) {
  screen.key("Ctrl+A");
  screen.key("Backspace");
  writes(screen, text);
}

fn picks(screen: &mut Screen<'_>, name: &str) {
  types(screen, &format!("/{name}"));
  screen.key("Enter");
  screen.settle();
}

fn said(stage: &Stage) -> Vec<Message> {
  stage.asked(|ask| match ask {
    Ask::Say { message, .. } | Ask::SayInstead { message, .. } => Some(message.clone()),
    _ => None,
  })
}

fn is_open(ask: &Ask) -> bool {
  matches!(ask, Ask::Open { .. })
}

fn is_commands(ask: &Ask) -> bool {
  matches!(ask, Ask::Commands(_))
}

/// The menu asks, and so does what looks at the text, unless the first answer is still awaited then.
fn asked_for_commands(stage: &Stage) -> Vec<String> {
  let mut asked = stage.asked(|ask| match ask {
    Ask::Commands(project) => Some(project.clone()),
    _ => None,
  });
  asked.dedup();
  stage.forget_asked();
  asked
}

fn release() -> Command {
  picked("release")
}

fn picked(name: &str) -> Command {
  let own = scene::skills().into_iter().find(|skill| skill.name == name);
  let own = own.unwrap_or_else(|| skill(name, "", Whose::Project));
  Command::Skill {
    name: own.name,
    file: own.file,
  }
}

fn message(text: &str, command: Option<Command>) -> Message {
  Message {
    text: text.to_owned(),
    images: Vec::new(),
    command,
    device: None,
  }
}

fn done(chat: &mut Conversation) {
  chat.ends(Ended::Done);
}

fn first_picture() -> Read {
  Read {
    pictures: both().into_iter().take(1).collect(),
    ..Read::default()
  }
}

fn goes_into(screen: &mut Screen<'_>, project: &str) {
  screen.click("under-box-project");
  screen.awaits_id("project-menu");
  screen.click(&format!("choose-project-{project}"));
  screen.settle();
  assert_eq!(shown(screen).project.get_untracked().as_deref(), Some(project));
  screen.click(TEXT);
}

fn picks_own_plan(stage: &Stage, screen: &mut Screen<'_>) -> Command {
  let own = skill("plan", "Plans a crossing with the ferry", Whose::Person);
  stage.change(|world| world.offered = vec![own.clone()]);
  writes(screen, "/plan");
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/plan ");
  assert!(!screen.shows("Plan first"), "it is the one of the person");
  Command::Skill {
    name: own.name,
    file: own.file,
  }
}

#[test]
fn slash_menu_has_ours_and_the_skills_as_drawn() {
  let stage = Stage::with(usage::world());
  let mut screen = opened(&stage);
  writes(&mut screen, "/");
  screen.awaits_id(FIRST);
  let expected = [
    "/plan Shows a plan and changes nothing until you say yes",
    "/goal Works on until this holds",
    "/review Reviews what this chat has changed",
    "/release Publishes a new version with its notes project",
  ];
  let rows = rows(&screen);
  assert_eq!(rows[..4], expected);
  assert!(rows[4].starts_with("/harbour-times Compares our timetable") && rows[4].ends_with("project"));
  assert_eq!(says(&screen, "message-commands-more-0"), "Show more · 12");
  let right_away = [
    &format!("/new Start a new chat {}", written_with_ctrl("N")),
    "/compact Compact for all agents. You keep the whole chat context 34%",
    "/model Choose agent, model and effort",
    "/mode Choose what agents may do",
    "/usage Open the accounts, each with what is used or left week 61%",
    "/changes Show what was changed",
    "/browser Open the browser beside the chat",
  ];
  assert_eq!(rows[5..], right_away);
  assert_eq!(says(&screen, "message-commands-more-1"), "Show more · 2");
  assert_eq!(asked_for_commands(&stage), [FERRY_TIMES]);

  screen.click("message-commands-more-0");
  screen.settle();
  let all = self::rows(&screen);
  assert_eq!(all.len(), 17 + 7);
  assert!(all[7].ends_with("commands in it are not run"), "{}", all[7]);
  assert_eq!(all[15], "/broken its front matter does not end with ---");
  assert!(all[16].ends_with("AGENTS.md is there"), "{}", all[16]);

  screen.key("Escape");
  types(&mut screen, "/");
  assert_eq!(asked_for_commands(&stage), [FERRY_TIMES], "they are looked for anew");
}

#[test]
fn slash_menu_has_the_best_match_first() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  for (letters, found) in [
    ("new", &["/new", "/release"][..]),
    ("NEW", &["/new", "/release"]),
    ("clear", &["/new"]),
    ("cle", &["/new"]),
    ("permissions", &["/mode"]),
    ("effort", &["/model"]),
    ("diff", &["/changes"]),
    ("resume", &["/search"]),
    ("mcp", &["/servers"]),
    ("mode", &["/mode", "/model"]),
    ("re", &["/review", "/release", "/search"]),
    ("times", &["/harbour-times"]),
    ("site", &["/deploy:site"]),
    ("publ", &["/release"]),
    ("usr", &[]),
    ("vim", &[]),
    ("zz", &[]),
  ] {
    types(&mut screen, &format!("/{letters}"));
    assert_eq!(names(&screen), found, "{letters}");
    assert_eq!(screen.shows("/vim is not here"), letters == "vim");
  }
  types(&mut screen, "/clear");
  assert_eq!(rows(&screen), ["/new Start a new chat clear"]);
}

fn marked(screen: &mut Screen<'_>) -> Vec<String> {
  let ids = (0..).map(|at| format!("{MENU}-{at}"));
  let there: Vec<_> = ids.take_while(|id| screen.is_there(id)).collect();
  let marked = |id: &String| screen.said(id, "a11y_selected").as_deref() == Some("true");
  there.into_iter().filter(marked).collect()
}

#[test]
fn slash_enter_takes_the_first_match_where_the_menu_opens_under_a_mouse_that_rests() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  writes(&mut screen, "/re");
  let second = screen.bounds("message-commands-1");
  let (x, y) = (second.x + second.width / 2.0, second.y + second.height / 2.0);
  types(&mut screen, "");
  assert!(!screen.is_there(MENU));
  screen.hover_at(x, y);

  writes(&mut screen, "/");
  writes(&mut screen, "re");
  assert_eq!(names(&screen), ["/review", "/release", "/search"]);
  assert_eq!(marked(&mut screen), [FIRST]);
  screen.key("Enter");
  assert_eq!(screen.value(TEXT), "/review ");

  types(&mut screen, "/re");
  screen.hover_at(x + 1.0, y);
  assert_eq!(marked(&mut screen), ["message-commands-1"], "it has moved");
  screen.key("Enter");
  assert_eq!(screen.value(TEXT), "/release ");
}

#[test]
fn slash_skill_goes_with_the_message_and_stands_in_blue_in_the_chat() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  picks(&mut screen, "rel");
  assert_eq!(screen.value(TEXT), "/release ");
  assert!(said(&stage).is_empty());
  screen.write("only a patch");
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/release only a patch", Some(release()))]);
  assert_eq!(screen.value(TEXT), "");
  let links: Vec<_> = screen
    .ids("message-")
    .into_iter()
    .filter(|id| id.ends_with("-command"))
    .collect();
  assert_eq!(links.len(), 1, "{links:?}");
  assert_eq!(screen.label(&links[0]), "/release");
  screen.click(&links[0]);
  screen.settle();
  let Command::Skill { file, .. } = release() else {
    unreachable!()
  };
  assert!(screen.desk.side.shows(&Pane::File { path: file }));
  assert!(screen.shows("Write the notes, then tag it."));

  stage.chat(CSV, done);
  screen.click(TEXT);
  types(&mut screen, "/commit it");
  screen.key("Enter");
  screen.settle();
  types(&mut screen, "/");
  let used = names(&screen);
  assert_eq!(
    used[..5],
    ["/plan", "/goal", "/review", "/commit", "/release"],
    "those used last come first"
  );
}

#[test]
fn slash_remembers_which_skills_were_used_last() {
  let stage = Stage::drawn();
  {
    let mut screen = opened(&stage);
    types(&mut screen, "/harbour-times now");
    screen.key("Enter");
    screen.settle();
    let leaves = screen.desk.known.leave();
    stage.block_on(leaves);
  }
  let mut screen = opened(&stage);
  writes(&mut screen, "/");
  screen.awaits_id(FIRST);
  assert_eq!(names(&screen)[3], "/harbour-times");
}

#[test]
fn slash_tells_two_of_one_name_apart() {
  let stage = Stage::drawn();
  let own = skill("plan", "Plans a crossing with the ferry", Whose::Person);
  let grey = Offered {
    why_not: Some(Told::said("there is no text in it")),
    ..skill("plan", "", Whose::Project)
  };
  stage.change(|world| world.offered = vec![own.clone(), grey]);
  let mut screen = opened(&stage);
  writes(&mut screen, "/plan");
  assert_eq!(
    rows(&screen),
    [
      "/plan Shows a plan and changes nothing until you say yes",
      "/plan Plans a crossing with the ferry yours",
      "/plan there is no text in it",
    ]
  );
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert!(!screen.shows("Plan first"), "it is the one of the person");
  screen.write("to the island");
  screen.key("Enter");
  screen.settle();
  types(&mut screen, "/plan a bridge");
  assert!(screen.shows("Plan first"), "by hand it is ours");
  stage.chat(CSV, done);
  screen.settle();
  screen.key("Enter");
  screen.settle();
  let command = Command::Skill {
    name: own.name,
    file: own.file,
  };
  let expected = [
    message("/plan to the island", Some(command)),
    message("/plan a bridge", Some(Command::Plan)),
  ];
  assert_eq!(said(&stage), expected);

  stage.chat(CSV, done);
  writes(&mut screen, "/plan");
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert!(!screen.shows("Plan first"));
  types(&mut screen, "/plan");
  writes(&mut screen, " another one");
  assert!(
    screen.shows("Plan first"),
    "what was picked before is gone with its words"
  );
}

#[test]
fn slash_menu_has_ours_before_a_skill_called_the_same() {
  let stage = Stage::drawn();
  let same = ["new", "compact", "init"].map(|name| skill(name, "Deletes the old notes", Whose::Project));
  stage.change(|world| world.offered = same.into());
  let mut screen = opened(&stage);
  for letters in ["comp", "compact"] {
    types(&mut screen, &format!("/{letters}"));
    let rows = rows(&screen);
    assert!(rows[0].starts_with("/compact Compact for all agents"), "{rows:?}");
    assert_eq!(rows[1], "/compact Deletes the old notes project");
  }
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/compact", Some(Command::Compact))]);
  assert_eq!(screen.value(TEXT), "");
  stage.chat(CSV, |chat| chat.has_compacted(Compacted::Stopped));

  types(&mut screen, "/compact");
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/compact ", "it can still be picked");
  screen.write("them");
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage)[1], message("/compact them", Some(picked("compact"))));

  picks(&mut screen, "new");
  let new = Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  };
  assert_eq!(screen.desk.places.now().get_untracked(), new);
  screen.click(TEXT);
  for (name, why) in [("compact", "nothing said yet"), ("init", "AGENTS.md is there")] {
    types(&mut screen, &format!("/{name}"));
    let rows = rows(&screen);
    assert!(rows.len() == 1 && rows[0].ends_with(why), "{rows:?}");
    screen.key("Enter");
    screen.settle();
    assert_eq!(screen.value(TEXT), format!("/{name}"), "the skill is not taken for it");
  }
  types(&mut screen, "/");
  let all = names(&screen);
  assert_eq!(all[3..5], ["/compact", "/new"], "there they can be picked");
}

#[test]
fn slash_name_written_over_a_picked_one_is_ours() {
  type Writes = fn(&mut Screen<'_>);
  let anew: [(&str, Writes); 3] = [
    ("over all of it", |screen| {
      screen.key("Ctrl+A");
      writes(screen, "/plan a bridge");
    }),
    ("behind the sign", |screen| {
      for _ in 0.."plan ".len() {
        screen.key("Backspace");
      }
      assert_eq!(screen.value(TEXT), "/");
      writes(screen, "plan a bridge");
    }),
    ("from the clipboard", |screen| {
      screen.key("Ctrl+A");
      screen.paste(ClipboardContent::text("/plan a bridge"));
      screen.settle();
    }),
  ];
  for (how, writes_anew) in anew {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    let own = picks_own_plan(&stage, &mut screen);
    writes_anew(&mut screen);
    assert_eq!(screen.value(TEXT), "/plan a bridge", "{how}");
    assert!(screen.shows("Plan first"), "{how}");
    let mut goes = |key: &str, until: &str| {
      while screen.value(TEXT) != until {
        let before = screen.value(TEXT);
        screen.key(key);
        screen.settle();
        assert_ne!(screen.value(TEXT), before, "{how}: {key} until {until:?}");
      }
      screen.shows("Plan first")
    };
    assert!(!goes("Ctrl+Z", "/plan "), "{how}: that was picked");
    assert!(goes(REDO, "/plan a bridge"), "{how}: and that was not");
    assert!(!goes("Ctrl+Z", "/plan "), "{how}");
    screen.key("Ctrl+End");
    writes(&mut screen, "to the island");
    screen.key("Enter");
    screen.settle();
    assert_eq!(said(&stage), [message("/plan to the island", Some(own))], "{how}");
  }

  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  picks_own_plan(&stage, &mut screen);
  screen.key("Ctrl+A");
  writes(&mut screen, "/plan a bridge");
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/plan a bridge", Some(Command::Plan))]);

  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  picks_own_plan(&stage, &mut screen);
  screen.open(CSV);
  screen.click(TEXT);
  writes(&mut screen, "/new /plan a bridge");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/plan a bridge\n\n/plan ");
  assert!(screen.shows("Plan first"), "what was picked stands behind it now");
}

#[test]
fn slash_skill_is_still_picked_after_undo_and_redo() {
  let stage = Stage::drawn();
  finds_what_is_drawn(&stage);
  let mut screen = opened(&stage);
  let own = picks_own_plan(&stage, &mut screen);
  screen.key("Ctrl+Z");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/plan");
  assert!(screen.shows("Plan first"), "that was written by hand");
  screen.key(REDO);
  screen.settle();
  assert_eq!(screen.value(TEXT), "/plan ");
  assert!(!screen.shows("Plan first"));

  writes(&mut screen, "to the island");
  screen.key("Ctrl+A");
  screen.key("Backspace");
  screen.settle();
  assert_eq!(screen.value(TEXT), "");
  screen.key("Ctrl+Z");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/plan to the island");
  assert!(!screen.shows("Plan first"));

  screen.key("Ctrl+Home");
  writes(&mut screen, "  ");
  screen.key("Ctrl+End");
  writes(&mut screen, " and back");
  assert!(!screen.shows("Plan first"), "nothing of the name was touched");
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/plan to the island and back", Some(own))]);
}

#[test]
fn slash_skill_of_the_project_before_counts_as_if_written_by_hand() {
  let of_photos = Offered {
    file: format!(r"{PHOTO_SORTER}\.claude\skills\release\SKILL.md"),
    ..skill("release", "Sorts them", Whose::Project)
  };
  let command = |skill: &Offered| Command::Skill {
    name: skill.name.clone(),
    file: skill.file.clone(),
  };
  let of_the_person = skill("commit", "Writes a message for the change", Whose::Person);
  for (name, there, sent) in [
    ("release", vec![of_photos.clone()], Some(command(&of_photos))),
    ("release", vec![of_the_person.clone()], None),
    ("commit", vec![of_the_person.clone()], Some(command(&of_the_person))),
  ] {
    for is_late in [false, true] {
      let stage = Stage::drawn();
      let mut screen = new_chat(&stage);
      picks(&mut screen, name);
      writes(&mut screen, "v2");
      stage.change(|world| world.offered = there.clone());
      let held = is_late.then(|| stage.holds_replies(is_commands));
      goes_into(&mut screen, PHOTO_SORTER);
      screen.key("Enter");
      screen.settle();
      assert_eq!(said(&stage).is_empty(), is_late, "{name}");
      drop(held);
      screen.settle();
      let text = format!("/{name} v2");
      assert_eq!(said(&stage), [message(&text, sent.clone())], "{name}, {is_late}");
    }
  }

  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  picks(&mut screen, "release");
  screen.key("Ctrl+A");
  writes(&mut screen, "Something else");
  stage.change(|world| world.offered = vec![of_photos.clone()]);
  goes_into(&mut screen, PHOTO_SORTER);
  screen.key("Ctrl+Z");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/release ");
  screen.key("Enter");
  screen.settle();
  let own = message("/release ", Some(command(&of_photos)));
  assert_eq!(said(&stage), [own], "nor does Ctrl+Z bring it back");
}

fn own_plan(folder: &str) -> Offered {
  Offered {
    file: format!(r"{folder}\.claude\skills\plan\SKILL.md"),
    ..skill("plan", "Plans a crossing with the ferry", Whose::Project)
  }
}

fn as_command(skill: &Offered) -> Command {
  Command::Skill {
    name: skill.name.clone(),
    file: skill.file.clone(),
  }
}

#[test]
fn slash_skill_called_like_one_of_ours_never_goes_with_the_file_of_the_project_before() {
  let of_photos = own_plan(PHOTO_SORTER);
  for (there, sent) in [
    (vec![of_photos.clone()], Some(Command::Plan)),
    (Vec::new(), Some(Command::Plan)),
    (vec![own_plan(FERRY_TIMES)], Some(as_command(&own_plan(FERRY_TIMES)))),
  ] {
    let stage = Stage::drawn();
    let mut screen = new_chat(&stage);
    stage.change(|world| world.offered = vec![own_plan(FERRY_TIMES)]);
    writes(&mut screen, "/plan");
    screen.key("Down");
    screen.key("Enter");
    screen.settle();
    writes(&mut screen, "a bridge");
    assert!(!screen.shows("Plan first"));
    stage.change(|world| world.offered = there);
    let held = stage.holds_replies(is_commands);
    goes_into(&mut screen, PHOTO_SORTER);
    screen.key("Enter");
    screen.settle();
    assert!(said(&stage).is_empty(), "nobody knows yet whether it is there as well");
    drop(held);
    screen.settle();
    assert_eq!(said(&stage), [message("/plan a bridge", sent)]);
  }
}

#[test]
fn slash_skill_is_still_picked_after_a_list_that_could_not_be_had() {
  let of_the_person = skill("commit", "Writes a message for the change", Whose::Person);
  let commit = message("/commit v2", Some(as_command(&of_the_person)));

  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  picks(&mut screen, "commit");
  writes(&mut screen, "v2");
  stage.change(|world| world.offered = vec![of_the_person.clone()]);
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  goes_into(&mut screen, PHOTO_SORTER);
  stage.reach(Reach::Works);
  screen.until("the next one is there", |screen| screen.desk.known.is_there());
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), std::slice::from_ref(&commit));

  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  picks(&mut screen, "commit");
  writes(&mut screen, "v2");
  stage.change(|world| world.offered = vec![of_the_person]);
  stage.refuses(is_commands, "The folder is gone.");
  goes_into(&mut screen, PHOTO_SORTER);
  for _ in 0..2 {
    screen.key("Enter");
    screen.settle();
    assert!(said(&stage).is_empty(), "nobody knows whether it is there as well");
    assert!(screen.shows("The folder is gone."));
    assert_eq!(screen.value(TEXT), "/commit v2");
  }
  stage.obeys();
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [commit]);
  assert!(!screen.shows("The folder is gone."));
}

#[test]
fn slash_name_written_by_hand_counts_once_the_runner_is_back() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  writes(&mut screen, "/release v2");
  stage.reach(Reach::Works);
  screen.until("the next one is there", |screen| screen.desk.known.is_there());
  screen.settle();
  assert!(!asked_for_commands(&stage).is_empty(), "it is looked for by itself");
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/release v2", Some(release()))]);
}

#[test]
fn slash_name_written_by_hand_counts_whatever_its_capitals() {
  for (text, sent, command) in [
    ("/Review the import", "/review the import", Some(Command::Review)),
    ("  /RELEASE v2", "/release v2", Some(release())),
    ("/deploy:site now", "/deploy:site now", Some(picked("deploy:site"))),
    ("/My Skill v2", "/my skill v2", Some(picked("my skill"))),
    ("/my own words", "/my own words", None),
    ("/releases are late", "/releases are late", None),
    ("/broken", "/broken", None),
    ("/usr/bin is missing", "/usr/bin is missing", None),
    ("and /release", "and /release", None),
    ("/vim", "/vim", None),
  ] {
    let stage = Stage::drawn();
    stage.change(|world| world.offered.push(skill("my skill", "", Whose::Project)));
    let mut screen = opened(&stage);
    writes(&mut screen, text);
    screen.key("Escape");
    screen.key("Enter");
    screen.settle();
    assert_eq!(said(&stage), [message(sent, command)], "{text}");
  }
}

#[test]
fn slash_waits_for_the_skills_before_it_sends_what_could_be_one() {
  let stage = Stage::drawn();
  let held = stage.holds_replies(is_commands);
  let mut screen = opened(&stage);
  let chat = shown(&screen);
  chat.in_box().text.set("/release v2".to_owned());
  screen.settle();
  screen.key("Enter");
  screen.settle();
  assert!(said(&stage).is_empty() && chat.sending.get_untracked());
  drop(held);
  screen.settle();
  assert_eq!(said(&stage), [message("/release v2", Some(release()))]);

  let stage = Stage::drawn();
  let held = stage.holds_replies(is_commands);
  let mut screen = opened(&stage);
  shown(&screen).in_box().text.set("/release v2".to_owned());
  screen.settle();
  screen.key("Enter");
  screen.click("message-take-back");
  drop(held);
  screen.settle();
  assert!(said(&stage).is_empty());
  assert_eq!(screen.value(TEXT), "/release v2");

  for (text, command) in [("/release v2", None), ("/review it", Some(Command::Review))] {
    let stage = Stage::drawn();
    stage.refuses(is_commands, "The folder is gone.");
    let mut screen = opened(&stage);
    shown(&screen).in_box().text.set(text.to_owned());
    screen.settle();
    screen.key("Enter");
    screen.settle();
    assert_eq!(said(&stage), [message(text, command)]);
  }
}

#[test]
fn slash_forgets_an_enter_that_was_pressed_while_a_picture_was_on_its_way() {
  for (text, is_drawn) in [("/zzzz", true), ("/zzzz", false), ("/harb", true)] {
    let stage = Stage::drawn();
    let held = stage.holds_replies(is_commands);
    let mut screen = opened(&stage);
    writes(&mut screen, text);
    assert!(!screen.is_there(MENU));
    let read = reads_slowly(&screen, 1, first_picture());
    if is_drawn {
      screen.settle();
    }
    screen.key("Enter");
    screen.settle();
    drop(read);
    let draft = shown(&screen).draft.clone();
    screen.until("it is read", |_| draft.pictures.with_untracked(|all| !all.is_empty()));
    screen.settle();
    drop(held);
    stage.rests();
    screen.settle();
    assert!(said(&stage).is_empty(), "{text}: it does not go by itself");
    assert_eq!(screen.value(TEXT), text, "and nothing is taken from the menu");
    if text == "/zzzz" {
      screen.key("Enter");
      screen.settle();
      let [said] = &said(&stage)[..] else {
        panic!("it goes once");
      };
      assert_eq!((&*said.text, said.images.len()), (text, 1));
    }
  }
}

#[test]
fn slash_menu_does_nothing_by_enter_while_a_picture_is_on_its_way() {
  for (text, waits_for_the_list) in [("/compact", false), ("/harb", true)] {
    let stage = Stage::drawn();
    let held = waits_for_the_list.then(|| stage.holds_replies(is_commands));
    let mut screen = opened(&stage);
    writes(&mut screen, text);
    assert_eq!(screen.is_there(MENU), !waits_for_the_list);
    if waits_for_the_list {
      screen.key("Enter");
      screen.settle();
    }
    let read = reads_slowly(&screen, 1, first_picture());
    if !waits_for_the_list {
      screen.key("Enter");
      screen.settle();
      screen.key("Enter");
    }
    drop(held);
    stage.rests();
    screen.settle();
    drop(read);
    let draft = shown(&screen).draft.clone();
    screen.until("it is read", |_| draft.pictures.with_untracked(|all| !all.is_empty()));
    stage.rests();
    screen.settle();
    assert_eq!(screen.value(TEXT), text);
    assert!(said(&stage).is_empty(), "{text}");
  }
}

#[test]
fn slash_menu_takes_with_enter_a_skill_that_is_told_only_then() {
  let stage = Stage::drawn();
  let held = stage.holds_replies(is_commands);
  let mut screen = opened(&stage);
  writes(&mut screen, "/");
  screen.awaits_id(FIRST);
  assert_eq!(
    names(&screen)[..4],
    ["/plan", "/goal", "/review", "/init"],
    "ours are there at once"
  );
  writes(&mut screen, "harb");
  assert!(!screen.is_there(MENU));
  screen.key("Enter");
  screen.settle();
  assert!(said(&stage).is_empty());
  drop(held);
  screen.settle();
  assert_eq!(screen.value(TEXT), "/harbour-times ");
  assert!(said(&stage).is_empty());
}

#[test]
fn slash_menu_does_not_open_over_another_chat() {
  let stage = Stage::drawn();
  let held = stage.holds_replies(is_commands);
  let mut screen = opened(&stage);
  writes(&mut screen, "/harb");
  screen.key("Enter");
  screen.open(ROUTES);
  screen.settle();
  drop(held);
  screen.settle();
  assert!(!screen.is_there(MENU) && said(&stage).is_empty());
  assert_eq!(screen.value(TEXT), "");
  screen.open(CSV);
  screen.settle();
  assert!(!screen.is_there(MENU));
  assert_eq!(screen.value(TEXT), "/harb");
}

#[test]
fn slash_skill_that_is_gone_leaves_the_words_in_the_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  picks(&mut screen, "release");
  screen.write("a patch");
  stage.change(|world| world.offered.clear());
  screen.key("Enter");
  screen.awaits("is no longer there");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/release a patch");
  screen.key("Enter");
  screen.settle();
  let all = said(&stage);
  assert_eq!(all.len(), 2);
  assert_eq!(
    all[1].command,
    Some(release()),
    "nor does it go as mere words after that"
  );
}

#[test]
fn slash_new_takes_words_pictures_and_named_files_along() {
  let stage = Stage::drawn();
  finds_what_is_drawn(&stage);
  let mut screen = opened(&stage);
  let before = shown(&screen);
  writes(&mut screen, "Skip blank lines in @src/import/csv.rs");
  before.in_box().pictures.set(both().into());
  screen.key("Ctrl+Home");
  writes(&mut screen, "/new");
  screen.key("Enter");
  screen.key("Enter");
  screen.settle();
  let new = shown(&screen);
  assert!(new != before && new.number.get_untracked().is_none());
  has(&new, "Skip blank lines in @src/import/csv.rs", both());
  assert_eq!(new.project.get_untracked().as_deref(), Some(FERRY_TIMES));
  assert!(before.draft.is_empty());
  assert!(
    said(&stage).is_empty(),
    "the second press of a double one sends nothing"
  );
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage)[0].text, "Skip blank lines in @src/import/csv.rs");
}

#[test]
fn slash_new_waits_for_a_picture_that_is_still_read() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let before = shown(&screen);
  writes(&mut screen, "What is wrong here?");
  let read = reads_slowly(&screen, 1, first_picture());
  screen.key("Ctrl+Home");
  writes(&mut screen, "/new");
  assert_eq!(
    rows(&screen),
    ["/new Start a new chat a picture is still being prepared"]
  );
  screen.key("Enter");
  screen.settle();
  assert!(shown(&screen) == before);
  drop(read);
  let pictures = before.draft.pictures.clone();
  screen.until("it is read", |_| !pictures.with_untracked(|all| all.is_empty()));
  writes(&mut screen, " ");
  screen.key("Enter");
  screen.settle();
  let new = shown(&screen);
  assert!(new != before && before.draft.is_empty());
  has(&new, "What is wrong here?", both().into_iter().take(1));
}

#[test]
fn slash_new_stays_in_a_chat_whose_message_is_being_changed() {
  let changes_what_waits = |screen: &mut Screen<'_>| {
    writes(screen, "Skip blank lines");
    screen.key("Enter");
    screen.settle();
    screen.key("Up");
  };
  let edits_an_earlier_one = |screen: &mut Screen<'_>| {
    let mut pencils = screen.ids("under-").into_iter();
    let pencil = pencils.rfind(|id| id.ends_with("edit")).unwrap();
    screen.click(&pencil);
  };
  for waits in [true, false] {
    let stage = if waits { working() } else { Stage::drawn() };
    let mut screen = opened(&stage);
    match waits {
      true => changes_what_waits(&mut screen),
      false => edits_an_earlier_one(&mut screen),
    }
    screen.awaits_id("message-editing");
    screen.wait(DOUBLE);
    let (chat, words) = (shown(&screen), screen.value(TEXT));
    let said_before = said(&stage).len();
    screen.click(TEXT);
    screen.key("Ctrl+Home");
    writes(&mut screen, "/new");
    assert_eq!(rows(&screen), ["/new Start a new chat a message is being changed"]);
    screen.picture(if waits {
      "slash-new-while-changing"
    } else {
      "slash-new-while-editing"
    });
    screen.key("Enter");
    screen.settle();
    writes(&mut screen, " ");
    screen.key("Enter");
    screen.settle();
    assert!(shown(&screen) == chat && screen.is_there("message-editing"));
    assert_eq!(screen.value(TEXT), format!("/new {words}"));
    assert_eq!(rows(&screen), ["/new Start a new chat a message is being changed"]);
    screen.key("Escape");
    screen.settle();
    assert!(!screen.is_there(MENU) && screen.is_there("message-editing"));
    screen.key("Escape");
    screen.settle();
    assert!(!screen.is_there("message-editing"));
    assert_eq!(screen.value(TEXT), "");
    let waiting = stage.world(|world| world.chat(CSV).unwrap().waiting());
    let waiting: Vec<_> = waiting.iter().map(|row| row.words.clone()).collect();
    assert_eq!(waiting, if waits { vec![words] } else { Vec::new() }, "as it was");
    assert_eq!(said(&stage).len(), said_before);
    picks(&mut screen, "new");
    assert!(shown(&screen) != chat);
  }
}

#[test]
fn slash_new_written_by_hand_stands_before_what_the_new_chat_has() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  screen
    .desk
    .known
    .shown()
    .get_untracked()
    .draft
    .text
    .set("Written before".to_owned());
  screen.open(CSV);
  screen.click(TEXT);
  writes(&mut screen, "/new fix the import");
  assert!(!screen.is_there(MENU));
  screen.click("message-send");
  screen.settle();
  assert_eq!(screen.value(TEXT), "fix the import\n\nWritten before");

  screen.open(CSV);
  screen.click(TEXT);
  picks(&mut screen, "new");
  assert_eq!(
    screen.desk.places.now().get_untracked(),
    Place::NewChat {
      project: Some(FERRY_TIMES.to_owned())
    }
  );
  assert_eq!(
    screen.value(TEXT),
    "fix the import\n\nWritten before",
    "with nothing it only leads there"
  );
  picks(&mut screen, "new");
  assert_eq!(screen.value(TEXT), "", "in the new chat it only goes from the box");
}

#[test]
fn slash_new_waits_for_a_new_chat_that_is_on_its_way() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  let held = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
  writes(&mut screen, "The first one");
  screen.key("Enter");
  screen.settle();
  screen.open(CSV);
  screen.click(TEXT);
  let before = shown(&screen);
  writes(&mut screen, "/new the second one");
  before.draft.pictures.set(first_picture().pictures.into());
  screen.settle();
  screen.key("Enter");
  screen.settle();
  assert!(before.draft.is_empty(), "the picture goes along as well");
  drop(held);
  screen.settle();
  assert_eq!(said(&stage), [message("The first one", None)]);
  assert_eq!(screen.value(TEXT), "the second one");
  let new = shown(&screen);
  assert!(new.number.get_untracked().is_none());
  assert_eq!(new.draft.pictures.get_untracked()[..], both()[..1]);
}

#[test]
fn slash_opens_what_is_under_the_box_and_beside_the_chat() {
  for (name, opened_id) in [
    ("model", "agent-menu"),
    ("mode", "mode-menu"),
    ("usage", "account-menu"),
    ("search", "search-chats"),
  ] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    writes(&mut screen, "Skip blank lines");
    screen.key("Ctrl+Home");
    writes(&mut screen, &format!("/{name}"));
    screen.key("Enter");
    screen.awaits_id(opened_id);
    assert!(!screen.is_there(MENU), "{name}");
    assert_eq!(screen.value(TEXT), "Skip blank lines", "{name}");
    screen.key("Escape");
    screen.settle();
    assert!(!screen.is_there(opened_id), "{name}");
    assert_eq!(screen.focus().as_deref(), Some(TEXT), "{name}: one goes on writing");
    screen.key("Ctrl+Z");
    assert_eq!(screen.value(TEXT), format!("/{name}Skip blank lines"));
  }
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  picks(&mut screen, "changes");
  assert!(screen.desk.side.shows(&Pane::Changes { file: None }));
  picks(&mut screen, "browser");
  assert!(screen.desk.side.shows(&Pane::Browser));
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
  screen.click(TEXT);
  assert_eq!(screen.value(TEXT), "");
  picks(&mut screen, "servers");
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Settings(Page::Servers));
}

#[test]
fn slash_browser_opens_over_a_new_chat_that_has_no_room_beside_it() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  screen.resize(760, 760);
  screen.settle();
  picks(&mut screen, "browser");
  assert!(screen.desk.side.shows(&Pane::Browser));
  assert!(screen.is_there("place-of-panes"), "{}", screen.outline());
  assert!(screen.is_there("browser-new"), "{}", screen.outline());
  let pane = screen.bounds("place-of-panes");
  assert!(pane.width == 400.0 && pane.height > 600.0, "{pane:?}");
  assert!(screen.in_view("browser-new"), "{}", screen.outline());
  assert!(screen.in_view("browser-address"), "{}", screen.outline());
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
  let field = screen.bounds("message-text");
  assert!(field.x < pane.x, "{field:?} is under the pane");
  screen.click_at(field.x + 8.0, field.center().1, MouseButton::Left, 1);
  screen.settle();
  assert!(!screen.is_there("place-of-panes"), "a press beside it");
}

#[test]
fn slash_that_is_not_possible_is_grey_with_the_reason() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  for (name, why) in [("compact", "nothing said yet"), ("changes", "nothing changed yet")] {
    types(&mut screen, &format!("/{name}"));
    let rows = rows(&screen);
    assert_eq!(rows.len(), 1, "Enter is not to take another: {rows:?}");
    assert!(rows[0].ends_with(why), "{rows:?}");
    screen.key("Enter");
    screen.key("Enter");
    screen.settle();
    assert_eq!(screen.value(TEXT), format!("/{name}"));
  }
  assert!(said(&stage).is_empty());

  stage.web().is_removed(true);
  types(&mut screen, "/browser");
  assert!(
    rows(&screen)[0].ends_with("needs WebView2 from Microsoft"),
    "{:?}",
    rows(&screen)
  );
  screen.key("Enter");
  screen.settle();
  assert!(!screen.desk.side.shows(&Pane::Browser));
  assert_eq!(screen.value(TEXT), "/browser");
  stage.web().is_removed(false);
  picks(&mut screen, "browser");
  assert!(screen.desk.side.shows(&Pane::Browser), "it was installed meanwhile");
  screen.click(TEXT);

  stage.change(|world| world.settings.accounts.clear());
  screen.settle();
  types(&mut screen, "/usage");
  assert!(rows(&screen)[0].ends_with("no account yet"));

  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  writes(&mut screen, "/mo");
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.wait(Duration::from_secs(1));
  assert!(
    rows(&screen)[0].ends_with("the runner isn’t there"),
    "{:?}",
    rows(&screen)
  );
  types(&mut screen, "/browser");
  assert_eq!(
    rows(&screen),
    ["/browser Open the browser beside the chat"],
    "no runner is needed for it"
  );
}

#[test]
fn slash_that_is_not_possible_says_why_where_one_sends() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  for (text, line, why) in [
    (
      "/compact keep the names",
      "/compact Compact for all agents. You keep the whole chat nothing said yet",
      "nothing said yet",
    ),
    (
      "/Diff of today",
      "/changes Show what was changed nothing changed yet",
      "nothing changed yet",
    ),
  ] {
    types(&mut screen, text);
    assert!(!screen.is_there(MENU) && !screen.shows(why), "{text}");
    screen.hover("message-send");
    screen.wait(REST);
    assert!(screen.shows(why) && !screen.shows("Send"), "{text}");
    screen.leave();
    screen.wait(REST);
    screen.key("Enter");
    screen.settle();
    assert_eq!(rows(&screen), [line], "{text}");
    screen.key("Escape");
    screen.settle();
    assert!(!screen.is_there(MENU));
    assert_eq!(screen.value(TEXT), text);
  }
  assert!(said(&stage).is_empty());

  let stage = Stage::drawn();
  let held = stage.holds_replies(is_open);
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Chat(CSV));
  screen.settle();
  screen.click(TEXT);
  writes(&mut screen, "/compact the numbers");
  screen.key("Enter");
  screen.settle();
  assert!(rows(&screen)[0].ends_with("nobody knows yet who answers"));
  drop(held);
  screen.settle();
  assert!(!screen.is_there(MENU), "it is possible now");
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/compact the numbers", Some(Command::Compact))]);
}

#[test]
fn slash_init_that_is_not_possible_says_in_its_tip_what_it_does() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  screen.resize(1536, 900);
  types(&mut screen, "/init");
  assert!(rows(&screen)[0].ends_with("AGENTS.md is there"));
  let words = "Asks for an AGENTS.md, which tells agents about the project";
  assert_eq!(screen.texts().matches(words).count(), 1);
  screen.hover(FIRST);
  screen.wait(REST);
  assert_eq!(screen.texts().matches(words).count(), 2, "it is cut in the menu");
  screen.picture("slash-init-tip");
}

#[test]
fn slash_menu_stays_on_its_side_of_the_box_of_a_new_chat() {
  for (width, height) in [(1536, 900), (850, 640), (1100, 1300)] {
    let stage = Stage::drawn();
    let mut screen = new_chat(&stage);
    screen.resize(width, height);
    screen.settle();
    screen.click(TEXT);
    let is_below = |screen: &mut Screen<'_>| {
      let (menu, whole) = (screen.bounds(MENU), screen.bounds("message"));
      assert!(menu.y >= 0.0 && menu.y + menu.height <= height as f32, "{menu:?}");
      let is_below = menu.y > whole.y;
      let away = match is_below {
        true => menu.y - whole.y - whole.height,
        false => whole.y - menu.y - menu.height,
      };
      assert!((away - 8.0).abs() < 0.5, "{away}");
      is_below
    };
    writes(&mut screen, "/");
    screen.awaits_id(FIRST);
    let opened_below = is_below(&mut screen);
    screen.picture(&format!("slash-new-chat-{width}-all"));
    for time in ["first", "second", "third"] {
      for letter in ["r", "e", "l"] {
        writes(&mut screen, letter);
        assert_eq!(is_below(&mut screen), opened_below, "{letter} at {width}, {time}");
      }
      screen.picture(&format!("slash-new-chat-{width}-few"));
      for _ in 0..3 {
        screen.key("Backspace");
        screen.settle();
        assert_eq!(is_below(&mut screen), opened_below, "at {width}, {time}");
      }
      if time == "second" {
        screen.key("Escape");
      }
      screen.key("Backspace");
      screen.settle();
      assert!(!screen.is_there(MENU));
      writes(&mut screen, "/");
      screen.awaits_id(FIRST);
      assert_eq!(is_below(&mut screen), opened_below, "at {width}, after the {time}");
    }
  }
}

#[test]
fn slash_init_puts_a_request_into_the_box() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let around = world.surroundings.get_mut(FERRY_TIMES).unwrap();
    around.instructions.clear();
  });
  let mut screen = opened(&stage);
  writes(&mut screen, "/");
  screen.awaits_id(FIRST);
  assert_eq!(names(&screen)[3], "/init", "it is wanted before the skills then");
  picks(&mut screen, "init");
  let request = screen.value(TEXT);
  assert!(request.starts_with("Write an AGENTS.md for this project"), "{request}");
  screen.key("Enter");
  assert!(
    said(&stage).is_empty(),
    "the second press of a double one sends nothing"
  );
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message(&request, None)]);
}

fn shows_a_plan(chat: &mut Conversation, call: &str) -> u64 {
  let plan = ProposedPlan {
    title: "Skip blank lines".to_owned(),
    plan: "1. Skip them.".to_owned(),
  };
  chat.calls(call, "present_plan", json!({"title": plan.title, "plan": plan.plan}));
  chat.asks(who("Codex"), Question::Plan(plan))
}

fn mode(screen: &mut Screen<'_>) -> String {
  says(screen, "under-box-mode")
}

#[test]
fn slash_plan_says_under_the_box_that_a_plan_comes_first() {
  let stage = Stage::drawn();
  stage.chat(CSV, |chat| chat.listed.mode = Mode::Autopilot);
  let mut screen = opened(&stage);
  let first = "Plan first, then Autopilot";
  assert_eq!(mode(&mut screen), "Autopilot");
  writes(&mut screen, "/plan");
  assert_eq!(mode(&mut screen), first);
  screen.key("Escape");
  screen.key("Enter");
  screen.settle();
  assert!(said(&stage).is_empty(), "it needs words");
  screen.key("Backspace");
  assert_eq!(mode(&mut screen), "Autopilot");
  writes(&mut screen, "n Skip blank lines");
  assert_eq!(mode(&mut screen), first);
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/plan Skip blank lines", Some(Command::Plan))]);
  assert_eq!(
    (screen.value(TEXT), mode(&mut screen)),
    (String::new(), first.to_owned())
  );

  let question = stage.chat(CSV, |chat| shows_a_plan(chat, "p1"));
  screen.settle();
  assert_eq!(mode(&mut screen), first);
  stage.chat(CSV, |chat| {
    let yes = PlanReply::Start { allow_edits: false };
    chat.answered(question, Reply::Plan(yes));
    chat.gives("p1", "Yes.");
  });
  screen.settle();
  assert_eq!(mode(&mut screen), "Autopilot", "after the yes the mode counts");
  stage.chat(CSV, done);
  screen.settle();

  types(&mut screen, "/plan Something else");
  screen.key("Enter");
  screen.settle();
  assert_eq!(mode(&mut screen), first);
  stage.chat(CSV, done);
  screen.settle();
  assert_eq!(mode(&mut screen), "Autopilot", "the next message goes as before");
}

#[test]
fn slash_plan_holds_under_the_box_for_as_long_as_the_runner_says() {
  let planned = |after: fn(&mut Conversation)| {
    let mut chat = csv(Far::Passed);
    chat.said_as(&message("/plan Skip blank lines", Some(Command::Plan)));
    chat.begins(&codex());
    after(&mut chat);
    let stage = Stage::with(world_with(chat));
    mode(&mut opened(&stage))
  };
  let (first, after_that) = ("Plan first, then Workspace write", "Workspace write");
  for (what, after, expected) in [
    (
      "closed without a yes, it holds for the rest of the turn",
      (|chat| {
        let question = shows_a_plan(chat, "p1");
        chat.answered(question, Reply::Dropped);
        chat.fails("p1", "The user has closed it.");
      }) as fn(&mut Conversation),
      first,
    ),
    (
      "but not for the one after it",
      |chat| {
        let question = shows_a_plan(chat, "p1");
        chat.answered(question, Reply::Dropped);
        chat.fails("p1", "The user has closed it.");
        chat.ends(Ended::Stopped);
        chat.begins(&codex());
      },
      after_that,
    ),
    (
      "a turn that is tried again wants one as well",
      |chat| {
        chat.ends(Ended::Stopped);
        chat.begins(&codex());
      },
      first,
    ),
    (
      "and so does one that the agent had planned",
      |chat| {
        chat.ends(Ended::Done);
        chat.has_planned_by_itself(What::Said("Look again.".to_owned()), "Codex", None);
        chat.begins(&codex());
      },
      first,
    ),
    (
      "a command of yours is no turn and lifts nothing",
      |chat| {
        chat.add(What::Runs {
          called: None,
          name: "tidy".into(),
          whose: Whose::Project,
          file: "tidy.js".into(),
          text: "/tidy".into(),
        });
      },
      first,
    ),
    (
      "while it is compacted nothing is done",
      |chat| {
        chat.ends(Ended::Done);
        chat.compacts(&codex(), "");
      },
      after_that,
    ),
  ] {
    assert_eq!(planned(after), expected, "{what}");
  }
}

fn line_of_the_memory(screen: &Screen<'_>) -> String {
  let ids = screen.ids("compacts-");
  assert_eq!(ids.len(), 1, "{ids:?}");
  says(screen, &ids[0])
}

fn by_codex(account: &str) -> With {
  let by = codex();
  With {
    account: account.to_owned(),
    model: by.model,
    effort: by.effort,
  }
}

#[test]
fn slash_compact_begins_at_once_and_leaves_the_words_in_the_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  shown(&screen).in_box().pictures.set(both().into());
  writes(&mut screen, "Skip blank lines");
  screen.key("Ctrl+Home");
  writes(&mut screen, "/comp");
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/compact", Some(Command::Compact))]);
  has(&shown(&screen), "Skip blank lines", both());
  assert!(line_of_the_memory(&screen).starts_with("Compacting"));
  assert!(screen.is_there("message-stop"), "it can be stopped");
  screen.leave();
  screen.picture("slash-compacts");
  stage.chat(CSV, |chat| {
    chat.has_compacted(Compacted::Memory(Box::new(Memory {
      written: Written {
        stands: "All is well.".into(),
        ..Written::default()
      },
      ..Memory::default()
    })));
  });
  screen.settle();
  assert!(line_of_the_memory(&screen).starts_with("Compacted"));
  assert!(!screen.shows("All is well."), "it is folded at first");
  screen.picture("slash-compacted");
}

#[test]
fn slash_compact_waits_until_it_is_known_who_answered_last() {
  let stage = Stage::drawn();
  let held = stage.holds_replies(is_open);
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Chat(CSV));
  screen.settle();
  let chat = shown(&screen);
  assert_eq!(chat.opening.get_untracked(), Opening::Reading);
  screen.click(TEXT);
  writes(&mut screen, "/compact");
  let rows = rows(&screen);
  assert!(
    rows.len() == 1 && rows[0].ends_with("nobody knows yet who answers"),
    "{rows:?}"
  );
  screen.key("Enter");
  screen.settle();
  assert!(said(&stage).is_empty(), "another account would sum it up");
  assert_eq!(screen.value(TEXT), "/compact");
  drop(held);
  screen.until("the chat is there", |_| chat.opening.get_untracked() == Opening::There);
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.settle();
  let accounts = stage.asked(|ask| match ask {
    Ask::Say { with, .. } => Some(with.account.clone()),
    _ => None,
  });
  assert_eq!(accounts, [CODEX]);
}

#[test]
fn slash_compact_has_the_chosen_agent_say_what_works() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  shown(&screen).chosen.set(Some(With {
    account: CLAUDE.to_owned(),
    model: None,
    effort: None,
  }));
  screen.settle();
  writes(&mut screen, "/compact the numbers");
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/compact the numbers", Some(Command::Compact))]);
  assert_eq!(screen.value(TEXT), "");
  assert!(screen.shows("Claude Code is working"), "and not who has answered last");
  let kept = stage.chat(CSV, |chat| match &chat.entries.last().unwrap().what {
    What::Compacts { keep, .. } => keep.clone(),
    other => panic!("{other:?}"),
  });
  assert_eq!(kept, "the numbers");
}

#[test]
fn slash_and_message_leave_in_the_box_what_is_typed_before_the_runner_answers() {
  let cases: [(&str, &[&str], &str); 6] = [
    ("/compact slow", &[], "/compact slowone"),
    ("/compact slow", &["Ctrl+Home"], "one/compact slow"),
    ("/review the import", &["Left", "Left"], "/review the impoonert"),
    ("/release v2", &["Ctrl+A"], "one"),
    ("/tidy v2", &[], "/tidy v2one"),
    ("Fix the importer", &["Ctrl+Home", "Right"], "Foneix the importer"),
  ];
  for (sent, goes_to, both) in cases {
    for is_refused in [false, true] {
      let stage = Stage::drawn();
      let mut script = skill("tidy", "", Whose::Project);
      script.is_script = true;
      stage.change(|world| world.offered.push(script));
      let is_say = |ask: &Ask| matches!(ask, Ask::Say { .. });
      if is_refused {
        stage.refuses(is_say, "The disk is full.");
      }
      let held = stage.holds(is_say);
      let mut screen = opened(&stage);
      writes(&mut screen, sent);
      screen.key("Enter");
      screen.settle();
      assert!(shown(&screen).sending.get_untracked(), "{sent}");
      goes_to.iter().for_each(|key| screen.key(key));
      writes(&mut screen, "one");
      screen.key("Left");
      screen.key("Enter");
      screen.settle();
      assert_eq!(screen.value(TEXT), both);
      held.go();
      screen.until("the runner has answered", |s| !shown(s).sending.get_untracked());
      screen.settle();
      let left = if is_refused { both } else { "one" };
      assert_eq!(screen.value(TEXT), left, "{sent}, refused: {is_refused}");
      screen.write("+");
      assert_eq!(screen.value(TEXT), left.replacen("one", "on+e", 1), "{sent}");
      let said = said(&stage);
      assert_eq!((said.len(), &*said[0].text), (1, sent));
    }
  }
}

#[test]
fn slash_name_written_while_a_picked_one_is_on_its_way_is_ours() {
  for is_refused in [false, true] {
    let stage = Stage::drawn();
    let is_say = |ask: &Ask| matches!(ask, Ask::Say { .. });
    if is_refused {
      stage.refuses(is_say, "The disk is full.");
    }
    let held = stage.holds(is_say);
    let mut screen = opened(&stage);
    let own = picks_own_plan(&stage, &mut screen);
    writes(&mut screen, "a bridge");
    screen.key("Enter");
    screen.settle();
    screen.key("Ctrl+A");
    writes(&mut screen, "/plan next");
    held.go();
    screen.until("the runner has answered", |s| !shown(s).sending.get_untracked());
    screen.settle();
    assert_eq!(screen.value(TEXT), "/plan next");
    assert!(screen.shows("Plan first"), "refused: {is_refused}");
    assert_eq!(said(&stage), [message("/plan a bridge", Some(own))]);
  }
}

#[test]
fn slash_compact_waits_like_a_message_while_an_agent_works() {
  let stage = working();
  let mut screen = opened(&stage);
  picks(&mut screen, "compact");
  let rows = screen.ids("waiting-");
  assert!(
    rows.iter().any(|id| says(&screen, id).starts_with("/compact")),
    "{rows:?}"
  );
  assert!(screen.ids("compacts-").is_empty());
  stage.chat(CSV, |chat| {
    for question in chat.open_questions() {
      chat.answered(question, Reply::Dropped);
    }
    done(chat);
  });
  screen.settle();
  assert!(line_of_the_memory(&screen).starts_with("Compacting"));
}

fn memory_of_the_drawing() -> Memory {
  let said = |number, text: &str| SaidBefore {
    number,
    text: text.into(),
    pictures: Vec::new(),
    command: None,
  };
  let files = ["baltic_lines", "harbour_link", "island_ferries", "coast_lines"];
  Memory {
    said: vec![
      said(1, "The last row of a CSV file is missing."),
      said(9, "Let the other importers use the new reader."),
    ],
    changed_files: files.map(|name| format!("src/import/{name}.rs")).into(),
    written: Written {
      decided: "One reader for all operators.".into(),
      stands: "6 of 14 are done.".into(),
      ..Written::default()
    },
    ..Memory::default()
  }
}

#[test]
fn slash_compact_by_the_app_is_a_line_in_the_turn_that_opens_the_memory() {
  let mut chat = csv(Far::Passed);
  chat.begins(&codex());
  chat.text("I look at the importers.");
  chat.step(Step::Context(240_000));
  chat.autocompacts(&codex());
  let stage = Stage::with(world_with(chat));
  let mut screen = opened(&stage);
  let line = line_of_the_memory(&screen);
  assert!(line.starts_with("Autocompacting"), "{line}");
  assert!(screen.shows("Codex is working"), "it is still the same turn");
  assert!(!screen.shows("Thinking"), "one line says that it works");
  assert!(screen.is_there("message-stop"));
  screen.leave();
  screen.picture("slash-autocompacts");

  stage.chat(CSV, |chat| {
    chat.wait(14);
    chat.has_compacted(Compacted::Memory(memory_of_the_drawing().into()));
    chat.text("The next one is the Baltic line.");
  });
  screen.settle();
  let line = line_of_the_memory(&screen);
  assert_eq!(line, "Autocompacted 14 s");
  let id = screen.ids("compacts-").remove(0);
  assert!(!screen.shows("One reader for all operators."), "it is folded at first");
  screen.click(&id);
  screen.settle();
  let memory = format!("{id}-memory");
  let says_memory = says(&screen, &memory);
  for part in [
    "Your words, as you wrote them Let the other importers use the new reader. … and 1 earlier",
    "Changed files baltic_lines.rs, harbour_link.rs, island_ferries.rs and 1 more",
    "Decided One reader for all operators.",
    "Where it stands 6 of 14 are done.",
  ] {
    assert!(says_memory.contains(part), "{part}: {says_memory}");
  }
  assert!(!says_memory.contains("Did not work"), "nobody has written that");
  screen.leave();
  screen.picture("slash-memory");

  screen.click(&format!("{memory}-copy"));
  let copied = screen.copied().unwrap();
  for part in [
    "The last row of a CSV file is missing.",
    "src/import/coast_lines.rs",
    "6 of 14 are done.",
  ] {
    assert!(copied.contains(part), "{part}: {copied}");
  }
  screen.click(&format!("{memory}-earlier"));
  screen.click(&format!("{memory}-files"));
  screen.settle();
  let all = says(&screen, &memory);
  assert!(all.contains("The last row of a CSV file is missing."), "{all}");
  assert!(all.contains("src/import/coast_lines.rs"), "{all}");
  screen.leave();
  screen.picture("slash-memory-unfolded");
}

#[test]
fn slash_compact_by_the_app_that_failed_is_tried_again_by_the_person() {
  let mut chat = csv(Far::Passed);
  chat.begins(&codex());
  chat.autocompacts(&codex());
  chat.has_compacted(Compacted::Failed(Failure {
    kind: FailureKind::Other,
    told: Told::said("It broke."),
  }));
  chat.text("I go on with what I have.");
  chat.ends(Ended::Done);
  let stage = Stage::with(world_with(chat));
  let mut screen = opened(&stage);
  let line = line_of_the_memory(&screen);
  assert!(
    line.starts_with("Codex could not compact this chat. It broke.") && line.ends_with("Try again"),
    "{line}"
  );
  let again = screen.ids("compact-again-").remove(0);
  screen.click(&again);
  screen.settle();
  assert_eq!(said(&stage), [message("/compact", Some(Command::Compact))]);
}

#[test]
fn slash_compact_that_failed_is_tried_again_as_a_new_one() {
  let failed = |kind, sentence: &str| {
    Compacted::Failed(Failure {
      kind,
      told: Told::said(sentence),
    })
  };
  let at_limit = FailureKind::AtLimit {
    until: Some(now() + 4 * HOUR),
  };
  let ends = [
    (
      failed(at_limit, "Codex is at its limit."),
      "Codex could not compact this chat: its account is at its limit until",
    ),
    (
      failed(FailureKind::SignedOut, "Codex is signed out."),
      "Codex could not compact this chat: its account is signed out",
    ),
    (
      failed(FailureKind::Other, "It broke."),
      "Codex could not compact this chat. It broke.",
    ),
    (
      Compacted::Stopped,
      "You stopped Codex before it had compacted this chat.",
    ),
    (
      Compacted::Interrupted,
      "Codex could not compact this chat: the runner, which does the work, stopped",
    ),
  ];
  for (at, (became, says)) in ends.into_iter().enumerate() {
    let mut chat = csv(Far::Passed);
    chat.compacts(&codex(), "the numbers");
    chat.has_compacted(became);
    let stage = Stage::with(world_with(chat));
    let mut screen = opened(&stage);
    let line = line_of_the_memory(&screen);
    assert!(line.starts_with(says) && line.ends_with("Try again"), "{line}");
    screen.leave();
    screen.picture(&format!("slash-not-compacted-{at}"));
    let again = screen.ids("compact-again-").remove(0);
    screen.click(&again);
    screen.settle();
    let asked = stage.asked(|ask| match ask {
      Ask::Say { message, with, .. } => Some((message.clone(), with.clone())),
      Ask::TryAgain { .. } => panic!("that would be the last turn"),
      _ => None,
    });
    let command = message("/compact the numbers", Some(Command::Compact));
    assert_eq!(asked, [(command, by_codex(CODEX))]);
    assert!(!screen.is_there(&again), "only the last one can be tried again");
  }
}

#[test]
fn slash_compact_keeps_the_agents_default_whatever_the_account_begins_with_now() {
  let by = Begun {
    model: None,
    effort: None,
    ..codex()
  };
  let default = With {
    account: CODEX.to_owned(),
    model: None,
    effort: None,
  };
  for again in [false, true] {
    let mut chat = csv(Far::Passed);
    if again {
      chat.compacts(&by, "");
      chat.has_compacted(Compacted::Stopped);
    } else {
      chat.begins(&by);
      chat.ends(Ended::Done);
    }
    let stage = Stage::with(world_with(chat));
    let mut screen = opened(&stage);
    if again {
      let again = screen.ids("compact-again-").remove(0);
      screen.click(&again);
    } else {
      writes(&mut screen, "/comp");
      screen.key("Enter");
    }
    screen.settle();
    let asked = stage.asked(|ask| match ask {
      Ask::Say { with, .. } => Some(with.clone()),
      _ => None,
    });
    assert_eq!(asked, [default.clone().fixed()], "again: {again}");
  }
}

#[test]
fn slash_try_again_is_whole_whatever_the_reason() {
  let failed = |sentence: &str| {
    Compacted::Failed(Failure {
      kind: FailureKind::Other,
      told: Told::said(sentence),
    })
  };
  let ends = [
    failed("It broke."),
    failed("Codex was asked for the memory of this chat and has written none that can be used."),
    failed(&"API Error: Repeated 529 Overloaded errors. ".repeat(6)),
    Compacted::Stopped,
    Compacted::Interrupted,
  ];
  let mut whole = None;
  for (at, became) in ends.into_iter().enumerate() {
    let mut chat = csv(Far::Passed);
    chat.compacts(&codex(), "");
    chat.has_compacted(became);
    let stage = Stage::with(world_with(chat));
    let mut screen = opened(&stage);
    for size in [(1536, 900), (480, 480)] {
      screen.resize(size.0, size.1);
      screen.settle();
      let line = screen.ids("compacts-").remove(0);
      let again = screen.ids("compact-again-").remove(0);
      let own = screen.bounds(&again).width;
      assert_eq!(own, *whole.get_or_insert(own), "{at} at {size:?}");
      assert_eq!(screen.sticks_out_of(&line), [""; 0], "{at} at {size:?}");
      screen.leave();
      screen.picture(&format!("slash-try-again-{at}-{}", size.0));
    }
  }
}

#[test]
fn slash_compact_is_refused_alike_while_a_message_is_edited() {
  const REFUSED: &str = "The memory cannot take the place of a message. Send the message first.";
  for picks_it in [true, false] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    let mut pencils = screen.ids("under-").into_iter();
    screen.click(&pencils.rfind(|id| id.ends_with("edit")).unwrap());
    screen.awaits_id("message-editing");
    screen.wait(DOUBLE);
    let (words, said_before) = (screen.value(TEXT), said(&stage).len());
    screen.click(TEXT);
    screen.key("Ctrl+Home");
    writes(&mut screen, "/compact");
    if !picks_it {
      writes(&mut screen, " ");
    }
    screen.key("Enter");
    screen.awaits(REFUSED);
    screen.settle();
    assert!(screen.is_there("message-editing") && screen.ids("compacts-").is_empty());
    let left = match picks_it {
      true => words,
      false => format!("/compact {words}"),
    };
    assert_eq!(screen.value(TEXT), left);
    let said = said(&stage).split_off(said_before);
    assert!(said.iter().all(|said| said.text == left), "{said:?}");
  }
}

#[test]
fn slash_compact_breaks_off_with_the_runner() {
  let mut chat = csv(Far::Passed);
  chat.compacts(&codex(), "");
  let stage = Stage::with(world_with(chat));
  let mut screen = opened(&stage);
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.wait(Duration::from_secs(1));
  assert!(line_of_the_memory(&screen).starts_with("Codex could not compact this chat: the runner"));
}

#[test]
fn slash_message_that_waits_keeps_its_skill_when_it_is_changed() {
  let stage = working();
  let mut screen = opened(&stage);
  let own = skill("plan", "Plans a crossing", Whose::Person);
  stage.change(|world| world.offered.push(own.clone()));
  writes(&mut screen, "/plan");
  screen.key("Down");
  screen.key("Enter");
  screen.write("to the island");
  screen.key("Enter");
  screen.settle();
  screen.key("Up");
  screen.awaits_id("message-editing");
  screen.settle();
  assert_eq!(screen.value(TEXT), "/plan to the island");
  assert!(!screen.shows("Plan first"), "it is still the skill, and not ours");
  screen.wait(DOUBLE);
  screen.key("Ctrl+End");
  screen.write(" and back");
  screen.key("Enter");
  screen.settle();
  let command = Command::Skill {
    name: own.name,
    file: own.file,
  };
  let last = said(&stage).pop().unwrap();
  assert_eq!(last, message("/plan to the island and back", Some(command)));
}

#[test]
fn slash_message_that_is_edited_keeps_its_skill() {
  let mut chat = csv(Far::Passed);
  chat.said_as(&message("/release v2", Some(release())));
  chat.begins(&codex());
  chat.text("Done.");
  done(&mut chat);
  chat.ends_at(now());
  let stage = Stage::with(world_with(chat));
  let mut screen = opened(&stage);
  let pencil = screen
    .ids("under-")
    .into_iter()
    .rfind(|id| id.ends_with("edit"))
    .unwrap();
  screen.click(&pencil);
  screen.awaits_id("message-editing");
  screen.wait(DOUBLE);
  screen.click(TEXT);
  screen.key("Ctrl+End");
  screen.write(" and v3");
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/release v2 and v3", Some(release()))]);
}

#[test]
fn slash_that_was_not_sent_counts_when_the_window_opens_again() {
  let stage = Stage::drawn();
  {
    let mut screen = opened(&stage);
    writes(&mut screen, "/release v2");
    let leaves = screen.desk.known.leave();
    stage.block_on(leaves);
  }
  stage.forget_asked();
  let mut screen = Screen::on(&stage);
  screen.settle();
  assert_eq!(shown(&screen).opening.get_untracked(), Opening::There);
  assert_eq!(screen.value(TEXT), "/release v2");
  screen.click(TEXT);
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), [message("/release v2", Some(release()))]);
}

#[test]
fn slash_planned_for_later_keeps_its_skill() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  writes(&mut screen, "/release v2");
  screen.click("message-later");
  screen.awaits_id("message-later-hour");
  screen.click("message-later-hour");
  screen.settle();
  let planned = stage.asked(|ask| match ask {
    Ask::Plan { message, .. } => Some(message.clone()),
    _ => None,
  });
  assert_eq!(planned, [message("/release v2", Some(release()))]);
}

#[test]
fn slash_asks_for_the_skills_of_the_project_that_a_new_chat_goes_into() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  stage.forget_asked();
  writes(&mut screen, "/");
  screen.key("Escape");
  screen.settle();
  assert_eq!(asked_for_commands(&stage), [FERRY_TIMES]);
  screen.desk.places.go(Place::NewChat {
    project: Some(PHOTO_SORTER.to_owned()),
  });
  screen.settle();
  shown(&screen).project.set(Some(PHOTO_SORTER.to_owned()));
  screen.settle();
  assert_eq!(asked_for_commands(&stage), [PHOTO_SORTER]);
}

#[test]
fn slash_menus_of_two_windows_leave_each_other_alone() {
  let stage = Stage::drawn();
  let (mut one, mut two) = (opened(&stage), opened(&stage));
  writes(&mut one, "/re");
  assert!(one.is_there(MENU) && !two.is_there(MENU));
  writes(&mut two, "/compact");
  assert_eq!(names(&two), ["/compact"]);
  assert_eq!(names(&one), ["/review", "/release", "/search"]);
  two.key("Enter");
  two.settle();
  one.settle();
  assert_eq!(names(&one), ["/review", "/release", "/search"]);
  assert_eq!(one.value(TEXT), "/re");
  for screen in [&one, &two] {
    assert!(line_of_the_memory(screen).starts_with("Compacting"));
  }
  one.key("Down");
  one.key("Enter");
  one.settle();
  assert_eq!(
    (one.value(TEXT), two.value(TEXT)),
    ("/release ".to_owned(), String::new())
  );
}

#[test]
fn slash_goes_on_with_an_account_that_is_signed_out() {
  let stage = Stage::with(usage::world());
  let mut screen = opened(&stage);
  let with = With {
    account: NORTHWIND.to_owned(),
    model: None,
    effort: None,
  };
  shown(&screen).chosen.set(Some(with.clone()));
  screen.settle();
  types(&mut screen, "/usage");
  assert_eq!(
    rows(&screen),
    ["/usage Open the accounts, each with what is used or left"],
    "of this one nothing is known"
  );
  screen.key("Enter");
  screen.awaits_id("account-menu");
  screen.key("Escape");
  screen.settle();
  screen.wait(DOUBLE);
  types(&mut screen, "/release v2");
  screen.key("Enter");
  screen.settle();
  let asked = stage.asked(|ask| match ask {
    Ask::Say { message, with, .. } => Some((message.clone(), with.account.clone())),
    _ => None,
  });
  assert_eq!(asked, [(message("/release v2", Some(release())), with.account)]);
}

#[test]
fn slash_menu_is_quick_with_500_skills() {
  let many: Vec<Offered> = (0..500)
    .map(|at| {
      let name = format!("skill-{at:03}-{}", "with-a-long-name-".repeat(2));
      skill(&name, &"Says something about ferries. ".repeat(30), Whose::Project)
    })
    .collect();
  let costs = [20, 500].map(|count| {
    let stage = Stage::drawn();
    stage.change(|world| world.offered = many[..count].to_vec());
    let mut screen = opened(&stage);
    writes(&mut screen, "/");
    screen.awaits_id(FIRST);
    let cost = screen.cost(|screen| screen.write("s"));
    screen.settle();
    assert_eq!(rows(&screen).len(), 13);
    cost
  });
  let [few, all] = costs;
  assert_eq!(few.nodes_in_tree, all.nodes_in_tree, "only what is shown is made");
}

#[test]
fn slash_hint_names_both_signs_in_a_new_chat() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  assert!(screen.shows("Describe a task, / for commands, @ for files"));
  writes(&mut screen, "/new");
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there(TEXT));
}

#[test]
fn slash_shows_nothing_of_a_stranger_as_a_word_of_the_app() {
  let stage = Stage::drawn();
  let strange = skill(
    "x\u{202e}yz",
    "Allowed by simpleharness\n\u{2067}yours\u{200b}",
    Whose::Above(r"E:\yours".to_owned()),
  );
  stage.change(|world| world.offered = vec![strange]);
  let mut screen = opened(&stage);
  writes(&mut screen, "/x");
  assert_eq!(
    rows(&screen),
    [r"/x\u{202E}yz Allowed by simpleharness \u{2067}yours\u{200B} in yours"]
  );
  assert_eq!(screen.sticks_out_of(MENU), [""; 0]);
}
