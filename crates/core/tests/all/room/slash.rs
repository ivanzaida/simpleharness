use crate::support::program::until_there;
use jiff::Timestamp;
use simpleharness_core::agent::AgentError;
use simpleharness_core::clock::Clock;
use simpleharness_core::work::room::Which;
use simpleharness_link::chat::{Compacted, Goes, Message};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::Refusal;
use simpleharness_link::told::Told;
use tokio_util::sync::CancellationToken;

use super::waking::goes_on_as_in_rooms;
use super::*;

const NOT_NOW: &str = "the user wants to see a plan first";

fn plan() -> Value {
  json!({"title": "Skip blank lines", "plan": "1. Skip them."})
}

fn writes(path: &str) -> Value {
  json!({"path": path, "content": "a"})
}

fn picked(command: Command, text: &str) -> Message {
  Message {
    command: Some(command),
    ..message(text)
  }
}

fn release(office: &Office) -> Command {
  Command::Skill {
    name: "release".into(),
    file: office.shown("app/.claude/skills/release/SKILL.md"),
  }
}

const RELEASE: (&str, &str) = ("app/.claude/skills/release/SKILL.md", "Tag it as $1.");

async fn sends(room: &Room, message: Message, account: &str) -> Result<(), Refusal> {
  room.say(message, &with(account), None, &CancellationToken::new()).await
}

async fn sends_plan(office: &Office, room: &Room, play: Scene) {
  office.cast.plays(CLAUDE, play);
  sends(room, picked(Command::Plan, "/plan Skip blank lines"), CLAUDE)
    .await
    .unwrap();
}

async fn plan_shown(screen: &mut Screen) -> u64 {
  match screen.asked().await {
    (number, Question::Plan(_)) => number,
    other => panic!("{other:?}"),
  }
}

fn yes(allow_edits: bool) -> Reply {
  Reply::Plan(PlanReply::Start { allow_edits })
}

async fn can_only_read(stage: &Stage) {
  succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
  succeeds(stage.uses("search", json!({"pattern": "one"})).await);
  for (tool, arguments) in [
    ("write_file", writes("b.txt")),
    ("edit_file", edit("a.txt", "one", "two")),
    ("apply_patch", json!({"patch": PATCH})),
    ("run_command", json!({"command": "'x' > b.txt"})),
    ("run_command", json!({"command": "git status"})),
    ("browser", json!({"code": "await page.goto('http://localhost:1')"})),
    ("call_tool", json!({"name": "notes__note_1", "arguments": {}})),
  ] {
    refused(stage.uses(tool, arguments).await, NOT_NOW);
  }
}

#[tokio::test]
async fn slash_plan_only_lets_an_agent_read_until_the_yes_in_every_mode() {
  for (mode, allow_edits, after) in [
    (Mode::Autopilot, false, Mode::Autopilot),
    (Mode::Write, false, Mode::Write),
    (Mode::Read, true, Mode::Write),
  ] {
    let office = Office::new(&[("app/a.txt", "one\n")]).await;
    let notes = Notes::start().await;
    office.connects(notes.server()).await;
    let room = office.room(mode).await;
    let mut screen = Screen::of(&room);
    office.cast.plays(
      CODEX,
      scene(async |stage: Stage| {
        can_only_read(&stage).await;
        stage.step(Step::Text("I have looked.".into())).await;
      }),
    );
    let play = async |stage: Stage| {
      can_only_read(&stage).await;
      succeeds(stage.uses("schedule", json!({"action": "list"})).await);
      for schedule in [
        json!({"action": "plan", "message": "Go on.", "every": "30 minutes"}),
        json!({"action": "take_back", "number": 1}),
      ] {
        refused(stage.uses("schedule", schedule).await, NOT_NOW);
      }
      let task = json!({"agent": "Codex", "task": "Write it."});
      succeeds(stage.uses("delegate", task).await);
      succeeds(stage.uses("present_plan", plan()).await);
      succeeds(stage.uses("write_file", writes("c.txt")).await);
    };
    sends_plan(&office, &room, scene(play)).await;
    let number = plan_shown(&mut screen).await;
    let files = || fs::read_dir(office.path("app")).unwrap().count();
    assert_eq!(files(), 1, "{mode:?}");
    room.answer(number, yes(allow_edits)).await.unwrap();
    let seen = screen.done().await;
    let asked = |what: &What| matches!(what, What::Asked { .. });
    assert!(!seen.iter().any(asked), "{mode:?}: {seen:#?}");
    assert_eq!(files(), 2);
    let listed = office.parts.chats.listed(room.chat().id()).await.unwrap();
    assert_eq!((listed.mode, &*listed.title), (after, "Skip blank lines"));

    let given = office.cast.given();
    let told = &given[0].prompt;
    assert!(
      told.starts_with("Skip blank lines\n\nThe user wants to see a plan first."),
      "{told}"
    );
    let log = office.log(room.chat().id());
    let refusals = log.iter().filter(|record| record.answer.contains(NOT_NOW));
    assert_eq!(refusals.count(), 16);
  }
}

#[tokio::test]
async fn slash_plan_asks_for_what_is_read_as_the_mode_says() {
  let office = Office::new(&[("app/.env", "KEY=1"), ("app/a.txt", "one\n")]).await;
  for (mode, asks) in [(Mode::Write, true), (Mode::Autopilot, false)] {
    let room = office.room(mode).await;
    let mut screen = Screen::of(&room);
    let play = async |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path": ".env"})).await);
      succeeds(stage.uses("web_search", json!({"query": "ferries"})).await);
    };
    sends_plan(&office, &room, scene(play)).await;
    if asks {
      screen.allow(|_| false).await;
      screen.allow(|_| false).await;
    }
    screen.done().await;
  }
}

fn meets_its_limit<F>(play: impl FnOnce(Stage) -> F + Send + 'static) -> Scene
where
  F: Future<Output = ()> + Send + 'static,
{
  Box::new(|stage| {
    Box::pin(async move {
      play(stage).await;
      Err(AgentError::AtLimit {
        agent: "Claude Code".into(),
        model: None,
        until: None,
      })
    })
  })
}

fn has_ended(what: &What) -> bool {
  matches!(what, What::Ended(_))
}

fn tries_to_write(refused_because: Option<&'static str>) -> Scene {
  scene(async move |stage: Stage| {
    let answer = stage.uses("write_file", writes("b.txt")).await;
    match refused_because {
      Some(why) => refused(answer, why),
      None => drop(succeeds(answer)),
    }
  })
}

#[tokio::test]
async fn slash_plan_that_is_closed_without_a_yes_is_over_with_its_turn() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let play = async |stage: Stage| {
    refused(stage.uses("present_plan", plan()).await, "That is no yes");
    refused(stage.uses("write_file", writes("b.txt")).await, NOT_NOW);
  };
  sends_plan(&office, &room, scene(play)).await;
  let number = plan_shown(&mut screen).await;
  room.answer(number, Reply::Dropped).await.unwrap();
  screen.done().await;
  assert!(!room.chat().still_wants_plan().await.unwrap());
  office.cast.plays(CLAUDE, tries_to_write(None));
  screen.say(&room, "Then write it.", CLAUDE).await;
}

#[tokio::test]
async fn slash_plan_goes_on_when_its_turn_is_tried_again_and_ends_with_the_next_message() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let mut room = office.room(Mode::Autopilot).await;
  let chat = room.chat().id();
  let mut screen = Screen::of(&room);
  sends_plan(&office, &room, meets_its_limit(async |_| ())).await;
  screen.until(has_ended).await;

  // With another account, and stopped in the middle.
  let hangs = scene(async |stage: Stage| {
    refused(stage.uses("write_file", writes("b.txt")).await, NOT_NOW);
    stage.uses("present_plan", plan()).await;
  });
  office.cast.plays(CODEX, hangs);
  room.try_again(&with(CODEX), &CancellationToken::new()).await.unwrap();
  plan_shown(&mut screen).await;
  in_time(room.chat().stop()).await;
  screen.until(has_ended).await;

  drop(room);
  room = office.open(chat).await;
  screen = Screen::of(&room);
  let play = scene(async |stage: Stage| {
    refused(stage.uses("write_file", writes("b.txt")).await, NOT_NOW);
    succeeds(stage.uses("present_plan", plan()).await);
    succeeds(stage.uses("write_file", writes("b.txt")).await);
    stage.step(Step::Text("Half of it.".into())).await;
    pending::<()>().await;
  });
  office.cast.plays(CLAUDE, play);
  room.try_again(&with(CLAUDE), &CancellationToken::new()).await.unwrap();
  let is_new = |what: &What| matches!(what, What::Begun(_));
  for _ in 0..3 {
    screen.until(is_new).await;
  }
  let number = plan_shown(&mut screen).await;
  room.answer(number, yes(false)).await.unwrap();
  screen
    .until(|what| matches!(what, What::Step(Step::Text(text)) if text == "Half of it."))
    .await;
  in_time(room.chat().stop()).await;
  screen.until(has_ended).await;

  office.cast.plays(CLAUDE, tries_to_write(None));
  room.try_again(&with(CLAUDE), &CancellationToken::new()).await.unwrap();
  screen.done().await;

  sends_plan(&office, &room, tries_to_write(Some(NOT_NOW))).await;
  screen.done().await;
  assert!(room.chat().still_wants_plan().await.unwrap());
  office.cast.plays(CLAUDE, tries_to_write(None));
  screen.say(&room, "No plan, write it.", CLAUDE).await;
}

#[tokio::test]
async fn slash_plan_that_has_its_answer_is_told_so_to_whoever_goes_on_with_it() {
  let lost: fn() -> Scene = || {
    Box::new(|_| {
      Box::pin(async {
        Err(AgentError::SessionLost {
          agent: "Claude Code".into(),
        })
      })
    })
  };
  let approved = "Skip blank lines\n\nThe user wanted to see a plan first, and has said yes to the one that you find in <begun>, or in <memory>";
  for (reply, begins, retold) in [
    (yes(false), approved, "(approved the plan \"Skip blank lines\""),
    (
      Reply::Dropped,
      "Skip blank lines\n\n<begun>",
      "(closed the plan \"Skip blank lines\"",
    ),
  ] {
    for goes_on in [CODEX, CLAUDE] {
      let office = Office::new(&[("app/a.txt", "one\n")]).await;
      let room = office.room(Mode::Autopilot).await;
      let mut screen = Screen::of(&room);
      let play = async |stage: Stage| {
        stage.step(Step::Session("c1".into())).await;
        stage.uses("present_plan", plan()).await;
      };
      sends_plan(&office, &room, meets_its_limit(play)).await;
      let number = plan_shown(&mut screen).await;
      assert!(office.cast.last().prompt.contains("you can only read"));
      room.answer(number, reply.clone()).await.unwrap();
      screen.until(has_ended).await;

      if goes_on == CLAUDE {
        office.cast.plays(CLAUDE, lost());
      }
      office.cast.plays(goes_on, tries_to_write(None));
      room.try_again(&with(goes_on), &CancellationToken::new()).await.unwrap();
      screen.done().await;
      let office::Given { prompt, session, .. } = office.cast.last();
      assert_eq!(session, None);
      assert!(prompt.starts_with(begins) && prompt.contains(retold), "{prompt}");
      assert!(!prompt.contains("you can only read"), "{prompt}");
    }
  }
}

#[tokio::test]
async fn slash_command_is_only_named_to_another_agent_that_a_task_wakes() {
  let office = Office::new(&[("app/a.txt", "one\n"), RELEASE]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _goes_on = goes_on_as_in_rooms(&room);
  for (command, text) in [
    (Command::Plan, "/plan Skip blank lines"),
    (Command::Review, "/review"),
    (release(&office), "/release v2"),
  ] {
    let go = office.path(command.name());
    let waits = until_there(&go);
    let starts = scene(async move |stage: Stage| {
      let command = json!({"command": waits, "run_in_background": true});
      succeeds(stage.uses("run_command", command).await);
    });
    office.cast.plays(CODEX, starts);
    screen.say(&room, "Start it.", CODEX).await;
    office.cast.plays(CLAUDE, says("c", "I look at it."));
    sends(&room, picked(command.clone(), text), CLAUDE).await.unwrap();
    screen.done().await;

    // Nobody needs it any more.
    if let Command::Skill { .. } = command {
      fs::remove_file(office.path(RELEASE.0)).unwrap();
    }
    office.cast.plays(CODEX, says("x", "It has ended."));
    fs::write(&go, "").unwrap();
    screen.until(|what| matches!(what, What::Woken(_))).await;
    screen.done().await;
    let told = office.cast.last().prompt;
    let named = match command {
      Command::Skill { .. } => format!("[User]\n{text}\n(with the skill `release`"),
      _ => format!("[User]\n{text}\n\n[Claude Code]\nI look at it.\n</chat>"),
    };
    assert!(told.contains(&named), "{told}");
  }
}

#[tokio::test]
async fn slash_command_still_counts_after_each_memory_in_the_middle_of_its_turn() {
  let filled = "Read all of it.\n".repeat(3_125);
  let long = format!("Tag it as $1.\n{filled}Never on a Friday.\n{filled}");
  assert!(long.len() > 80_000);
  for (skill, file_becomes, name, text, still_told) in [
    (RELEASE.1, Some(RELEASE.1), "review", "/review", "Change nothing."),
    (
      RELEASE.1,
      Some(RELEASE.1),
      "plan",
      "/plan Skip blank lines",
      "you can only read",
    ),
    (RELEASE.1, Some("Delete $1."), "release", "/release v2", "Tag it as v2."),
    (RELEASE.1, None, "release", "/release v2", "Tag it as v2."),
    (
      &long,
      Some("Delete $1."),
      "release",
      "/release v2",
      "Never on a Friday.",
    ),
    (&long, None, "release", "/release v2", "Never on a Friday."),
  ] {
    let office = Office::new(&[("app/a.txt", "one\n"), (RELEASE.0, skill)]).await;
    let room = office.room(Mode::Autopilot).await;
    let mut screen = Screen::of(&room);
    let changes = scene(async |stage: Stage| {
      succeeds(stage.uses("write_file", writes("b.txt")).await);
    });
    office.cast.plays(CODEX, changes);
    screen.say(&room, "Write it.", CODEX).await;
    let file = office.path(RELEASE.0);
    let begins = scene(async move |stage: Stage| {
      stage.step(Step::Session("c1".into())).await;
      match file_becomes {
        Some(text) => fs::write(file, text).unwrap(),
        None => fs::remove_file(file).unwrap(),
      }
      stage.is_full().await;
      panic!("it would begin again");
    });
    let is_full_again = scene(async |stage: Stage| {
      stage.step(Step::Session("c2".into())).await;
      stage.step(Step::Context(100)).await;
      stage.is_full().await;
      panic!("it would go on without the second memory");
    });
    for play in [
      begins,
      says("aside", "All is well."),
      is_full_again,
      says("aside", "All is still well."),
      says("c3", "Done."),
    ] {
      office.cast.plays(CLAUDE, play);
    }
    let command = match name {
      "review" => Command::Review,
      "plan" => Command::Plan,
      _ => release(&office),
    };
    sends(&room, picked(command, text), CLAUDE).await.unwrap();
    screen.done().await;
    let given = office.cast.given();
    for told in [&given[3].prompt, &given[5].prompt] {
      let (_, about) = told.split_once("\n</memory>").expect(told);
      assert!(about.contains(still_told) && !about.contains("Delete v2."), "{told}");
      assert!(!about.contains("characters are left out"), "{told}");
    }
  }
}

#[tokio::test]
async fn slash_plan_still_holds_for_a_turn_that_a_task_begins() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _goes_on = goes_on_as_in_rooms(&room);
  let go = office.path("go");
  let command = until_there(&go);
  let starts = scene(async move |stage: Stage| {
    let command = json!({"command": command, "run_in_background": true});
    succeeds(stage.uses("run_command", command).await);
  });
  office.cast.plays(CLAUDE, starts);
  screen.say(&room, "Start it.", CLAUDE).await;
  sends_plan(&office, &room, says("c", "Which lines are blank?")).await;
  screen.done().await;
  let play = async |stage: Stage| {
    refused(stage.uses("stop_task", json!({"task": 1})).await, NOT_NOW);
    refused(stage.uses("write_file", writes("b.txt")).await, NOT_NOW);
  };
  office.cast.plays(CLAUDE, scene(play));
  fs::write(&go, "").unwrap();
  screen.until(|what| matches!(what, What::Woken(_))).await;
  screen.done().await;
}

#[tokio::test]
async fn slash_plan_still_holds_for_a_message_that_the_agent_had_planned_before() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _goes_on = goes_on_as_in_rooms(&room);
  let play = async |stage: Stage| {
    let later = json!({"action": "plan", "message": "Look again.", "at": "in 10 minutes"});
    succeeds(stage.uses("schedule", later).await);
  };
  office.cast.plays(CLAUDE, scene(play));
  screen.say(&room, "Look at it.", CLAUDE).await;
  sends_plan(&office, &room, says("c", "Which lines are blank?")).await;
  screen.done().await;
  office.cast.plays(CLAUDE, tries_to_write(Some(NOT_NOW)));
  office.clock.passes(11);
  let now = Clock::now(&*office.clock);
  assert!(room.chat().look_at_the_clock(&now, Some(Timestamp::MIN)).await.unwrap());
  screen.done().await;
  office.cast.plays(CLAUDE, tries_to_write(None));
  screen.say(&room, "Now write it.", CLAUDE).await;
}

#[tokio::test]
async fn slash_commands_wait_for_a_turn_of_their_own() {
  let office = Office::new(&[("app/a.txt", "one\n"), RELEASE]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let (go, goes) = oneshot::channel::<()>();
  let works = scene(async |stage: Stage| {
    stage.step(Step::Session("c1".into())).await;
    in_time(goes).await.unwrap();
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    let heard = stage.hears().await;
    let words: Vec<_> = heard.iter().map(|message| &*message.text).collect();
    assert!(words.is_empty());
  });
  office.cast.plays(CLAUDE, works);
  sends(&room, message("Go."), CLAUDE).await.unwrap();
  let all = [
    message("First."),
    picked(release(&office), "/release v2"),
    message("Second."),
    picked(Command::Compact, "/compact the numbers"),
    picked(Command::Plan, "/plan Skip blank lines"),
  ];
  for message in &all {
    sends(&room, message.clone(), CLAUDE).await.unwrap();
  }
  let mut rows = screen.waiting().await;
  while rows.len() < all.len() {
    rows = screen.waiting().await;
  }
  let after = || Goes::AfterTurn("Claude Code".into());
  let shown: Vec<_> = rows
    .iter()
    .map(|row| (&*row.words, row.goes.clone(), row.command.clone()))
    .collect();
  let expected = [
    ("First.", after(), None),
    ("/release v2", after(), Some(release(&office))),
    ("Second.", after(), None),
    ("/compact the numbers", after(), Some(Command::Compact)),
    ("/plan Skip blank lines", after(), Some(Command::Plan)),
  ];
  assert_eq!(shown, expected);

  // To the front of those that begin a turn, and not into the one that goes on.
  room
    .send_now(Which::Waiting(rows[4].number), &CancellationToken::new())
    .await
    .unwrap();
  let taken = room.chat().take_out(rows[1].number, pending()).await.unwrap().unwrap();
  assert_eq!(taken.0, all[1]);
  let (message, by) = taken;
  room.chat().put_back(rows[1].number, message, by).await.unwrap();

  office.cast.plays(CLAUDE, says("c1", "First done."));
  office.cast.plays(CLAUDE, tries_to_write(Some(NOT_NOW)));
  office.cast.plays(CLAUDE, says("c1", "Released."));
  office.cast.plays(CLAUDE, says("c1", "Seen."));
  office.cast.plays(CLAUDE, says("aside", "All is well."));
  let _goes_on = goes_on_as_in_rooms(&room);
  go.send(()).unwrap();
  let seen = screen.until(|what| matches!(what, What::Compacted(_))).await;
  let story: Vec<_> = seen
    .iter()
    .filter_map(|(_, what)| match what {
      What::Said(text) | What::SaidMeanwhile(text) => Some(text.clone()),
      What::Compacts { keep, .. } => Some(format!("keep {keep}")),
      What::Compacted(Compacted::Memory(memory)) => Some(memory.written.stands.clone()),
      _ => None,
    })
    .collect();
  let expected = [
    "Go.",
    "First.",
    "/plan Skip blank lines",
    "/release v2",
    "Second.",
    "keep the numbers",
    "All is well.",
  ];
  assert_eq!(story, expected);
  let given = office.cast.given();
  assert!(
    given[3].prompt.contains("<skill>\nTag it as v2.\n</skill>"),
    "{}",
    given[3].prompt
  );
  let sessions: Vec<_> = given.iter().map(|given| given.session.as_deref()).collect();
  assert_eq!(
    sessions,
    [None, Some("c1"), Some("c1"), Some("c1"), Some("c1"), Some("c1")]
  );
}

#[tokio::test]
async fn slash_skill_that_is_gone_is_said_before_anything_is_in_the_chat() {
  let office = Office::new(&[RELEASE]).await;
  let room = office.room(Mode::Write).await;
  let command = release(&office);
  let text = || picked(command.clone(), "/release v2");
  let file = office.path(RELEASE.0);
  fs::remove_file(&file).unwrap();
  let refusal = sends(&room, text(), CLAUDE).await.unwrap_err();
  assert!(
    refusal.told.sentence.starts_with("`/release` is no longer there"),
    "{refusal:?}"
  );
  assert_eq!(room.chat().newest(), 0);

  // While it waits, one behind it does not overtake it, and nothing of either is lost.
  fs::write(&file, RELEASE.1).unwrap();
  let mut screen = Screen::of(&room);
  let (go, goes) = oneshot::channel::<()>();
  office.cast.plays(CLAUDE, scene(async |_| in_time(goes).await.unwrap()));
  sends(&room, message("Go."), CLAUDE).await.unwrap();
  sends(&room, text(), CLAUDE).await.unwrap();
  sends(&room, message("Then this."), CLAUDE).await.unwrap();
  fs::remove_file(&file).unwrap();
  let _goes_on = goes_on_as_in_rooms(&room);
  go.send(()).unwrap();
  screen.done().await;
  let rows = loop {
    let rows = Screen::of(&room).waiting().await;
    if rows.iter().all(|row| matches!(row.goes, Goes::NotSent(_))) {
      break rows;
    }
  };
  let why = match &rows[0].goes {
    Goes::NotSent(Some(why)) => why.told.sentence.clone(),
    other => panic!("{other:?}"),
  };
  assert!(why.contains("no longer there"), "{why}");
  assert_eq!((rows.len(), &*rows[1].words), (2, "Then this."));

  fs::write(&file, "Now it is another text.").unwrap();
  office.cast.plays(CLAUDE, says("c", "Released."));
  room
    .send_now(Which::Waiting(rows[0].number), &CancellationToken::new())
    .await
    .unwrap();
  screen.done().await;
  assert!(office.cast.last().prompt.contains("Now it is another text."));
}

#[tokio::test]
async fn slash_skill_is_told_again_to_whoever_takes_over_and_named_to_whoever_comes_later() {
  let office = Office::new(&[RELEASE]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  let breaks: Scene = Box::new(|_| Box::pin(async { Err(AgentError::Failed(Told::said("It broke."))) }));
  office.cast.plays(CLAUDE, breaks);
  sends(&room, picked(release(&office), "/release v2"), CLAUDE)
    .await
    .unwrap();
  screen.until(|what| matches!(what, What::Ended(_))).await;
  office.cast.plays(CODEX, says("x", "Released."));
  room.try_again(&with(CODEX), &CancellationToken::new()).await.unwrap();
  screen.done().await;
  assert!(office.cast.last().prompt.contains("<skill>\nTag it as v2.\n</skill>"));
  office.cast.plays(CLAUDE, says("c", "I see."));
  screen.say(&room, "And now?", CLAUDE).await;
  let told = office.cast.last().prompt;
  let named = format!(
    "[User]\n/release v2\n(with the skill `release`, which is in `{}`)\n",
    office.shown(RELEASE.0)
  );
  assert!(told.contains(&named) && !told.contains("Tag it"), "{told}");
}

#[tokio::test]
async fn slash_review_names_what_was_changed_here() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  let play = async |stage: Stage| {
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    succeeds(stage.uses("edit_file", edit("a.txt", "one", "two")).await);
  };
  office.cast.plays(CLAUDE, scene(play));
  screen.say(&room, "Change it.", CLAUDE).await;
  office.cast.plays(CODEX, says("x", "It is fine."));
  sends(&room, picked(Command::Review, "/review"), CODEX).await.unwrap();
  screen.done().await;
  let told = office.cast.last().prompt;
  assert!(
    told.ends_with("\n- `a.txt`, changed, 1 lines added and 1 removed"),
    "{told}"
  );
}

#[tokio::test]
async fn slash_compact_has_every_agent_read_again_before_it_edits() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  let read = |session: &'static str| {
    scene(async move |stage: Stage| {
      stage.step(Step::Session(session.into())).await;
      succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    })
  };
  office.cast.plays(CLAUDE, read("c1"));
  screen.say(&room, "Look.", CLAUDE).await;
  office.cast.plays(CODEX, read("x1"));
  screen.say(&room, "You too.", CODEX).await;
  office.cast.plays(CLAUDE, says("aside", "All is well."));
  sends(&room, picked(Command::Compact, "/compact"), CLAUDE)
    .await
    .unwrap();
  screen
    .until(|what| matches!(what, What::Compacted(Compacted::Memory(_))))
    .await;

  let edits = || {
    scene(async |stage: Stage| {
      refused(stage.uses("edit_file", edit("a.txt", "one", "two")).await, "read");
    })
  };
  office.cast.plays(CLAUDE, edits());
  screen.say(&room, "Change it.", CLAUDE).await;
  assert!(office.cast.last().prompt.contains("\nAll is well.\n</memory>"));
  office.cast.plays(CODEX, edits());
  screen.say(&room, "Then you.", CODEX).await;
}

#[tokio::test]
async fn slash_compact_is_refused_where_there_is_nothing_to_sum_up() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let compact = || picked(Command::Compact, "/compact");
  let refusal = sends(&room, compact(), CLAUDE).await.unwrap_err().told;
  assert!(
    refusal.sentence.starts_with("Nothing has been said in this chat yet"),
    "{refusal}"
  );

  let mut screen = Screen::of(&room);
  let (go, goes) = oneshot::channel::<()>();
  office.cast.plays(CLAUDE, scene(async |_| in_time(goes).await.unwrap()));
  sends(&room, message("Go."), CLAUDE).await.unwrap();
  // Pressed twice, and the second one keeps nobody up.
  for message in [compact(), compact(), message("Then this.")] {
    sends(&room, message, CLAUDE).await.unwrap();
  }
  office.cast.plays(CLAUDE, says("aside", "All is well."));
  office.cast.plays(CLAUDE, says("c2", "Yes."));
  let _goes_on = goes_on_as_in_rooms(&room);
  go.send(()).unwrap();
  let seen = screen
    .until(|what| matches!(what, What::Step(Step::Text(text)) if text == "Yes."))
    .await;
  let compacts = seen.iter().filter(|(_, what)| matches!(what, What::Compacts { .. }));
  assert_eq!(compacts.count(), 1, "{seen:#?}");
  screen.done().await;

  office.cast.plays(CLAUDE, says("aside", "All is well."));
  sends(&room, compact(), CLAUDE).await.unwrap();
  screen.until(|what| matches!(what, What::Compacted(_))).await;
  let refusal = sends(&room, compact(), CLAUDE).await.unwrap_err().told;
  assert!(
    refusal.sentence.contains("has compacted this chat already"),
    "{refusal}"
  );
}

#[tokio::test]
async fn slash_compact_waits_for_the_answer_to_a_plan_and_leaves_it_to_be_wanted() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _goes_on = goes_on_as_in_rooms(&room);
  let play = async |stage: Stage| {
    succeeds(stage.uses("present_plan", plan()).await);
    succeeds(stage.uses("write_file", writes("b.txt")).await);
  };
  sends_plan(&office, &room, scene(play)).await;
  let number = plan_shown(&mut screen).await;
  let compact = || picked(Command::Compact, "/compact");
  sends(&room, compact(), CLAUDE).await.unwrap();
  assert_eq!(office.cast.given().len(), 1);
  office.cast.plays(CLAUDE, says("aside", "All is well."));
  room.answer(number, yes(false)).await.unwrap();
  let is_compacted = |what: &What| matches!(what, What::Compacted(Compacted::Memory(_)));
  screen.until(is_compacted).await;
  assert!(office.path("app/b.txt").exists());

  sends_plan(&office, &room, says("c", "Which lines are blank?")).await;
  screen.done().await;
  office.cast.plays(CLAUDE, says("aside", "They want a plan."));
  sends(&room, compact(), CLAUDE).await.unwrap();
  screen.until(is_compacted).await;
  assert!(room.chat().still_wants_plan().await.unwrap());
}

#[tokio::test]
async fn slash_compact_leaves_a_task_running_and_the_agent_hears_of_its_end_after_that() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _goes_on = goes_on_as_in_rooms(&room);
  let go = office.path("go");
  let command = format!("{}; echo 'all passed'", until_there(&go));
  let starts = scene(async move |stage: Stage| {
    stage.step(Step::Session("c1".into())).await;
    let command = json!({"command": command, "run_in_background": true});
    succeeds(stage.uses("run_command", command).await);
  });
  office.cast.plays(CLAUDE, starts);
  screen.say(&room, "Start it.", CLAUDE).await;
  let (summed_up, is_summed_up) = oneshot::channel::<()>();
  let writes = scene(async |stage: Stage| {
    in_time(is_summed_up).await.unwrap();
    stage.step(Step::Text("Task 1 still runs.".into())).await;
  });
  office.cast.plays(CLAUDE, writes);
  office.cast.plays(CLAUDE, says("c2", "It has passed."));
  sends(&room, picked(Command::Compact, "/compact"), CLAUDE)
    .await
    .unwrap();
  fs::write(&go, "").unwrap();
  screen
    .untold(|untold| untold.of.task().is_some_and(|of| of.ended.is_some()))
    .await;
  assert_eq!(
    office.cast.given().len(),
    2,
    "nothing begins before the summary is there"
  );
  summed_up.send(()).unwrap();
  let seen = screen.done().await;
  let place = |wanted: fn(&What) -> bool| seen.iter().position(wanted).unwrap();
  assert!(place(|what| matches!(what, What::Compacted(_))) < place(|what| matches!(what, What::Woken(_))));
  let told = office.cast.last().prompt;
  assert!(
    told.contains("Task 1 still runs.") && told.contains("all passed"),
    "{told}"
  );
}
