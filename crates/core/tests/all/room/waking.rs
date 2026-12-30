use crate::support::program::{SLEEPS, is_running, leaves_running, until_there};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use simpleharness_core::agent::Meanwhile;
use simpleharness_core::work::room::Gathering;
use simpleharness_link::woken::{Became, Held, OfTask};
use tokio_util::task::AbortOnDropHandle;

use super::*;

const FROM_APP: &str = "[This comes from the app that you are in, and not from the user.]";

pub fn goes_on_as_in_rooms(room: &Arc<Room>) -> AbortOnDropHandle<()> {
  let room = Arc::downgrade(room);
  let chat = room.upgrade().unwrap().chat().clone();
  AbortOnDropHandle::new(tokio::spawn(async move {
    while chat.follows().await
      && let Some(room) = room.upgrade()
    {
      let _ = room.go_on(&CancellationToken::new()).await;
    }
  }))
}

fn starts(command: &str) -> Value {
  json!({"command": command, "run_in_background": true})
}

fn starts_and_ends(command: &'static str) -> Scene {
  scene(async move |stage: Stage| {
    let said = succeeds(stage.uses("run_command", starts(command)).await);
    assert!(said.contains(" You are told when it ends. "), "{said}");
  })
}

fn of_tasks(seen: &[What]) -> Vec<&OfTask> {
  let all = seen.iter().filter_map(|what| match what {
    What::Woken(all) | What::WokenMeanwhile(all) => Some(all),
    _ => None,
  });
  all.flatten().filter_map(Became::task).collect()
}

async fn say(room: &Room, text: &str) {
  room
    .say(message(text), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
}

async fn allowed(office: &Office) -> (Arc<Room>, Screen, AbortOnDropHandle<()>) {
  let room = office.room(Mode::Autopilot).await;
  let screen = Screen::of(&room);
  let goes_on = goes_on_as_in_rooms(&room);
  (room, screen, goes_on)
}

async fn is_quiet(room: &Room) {
  until(|| !room.works()).await;
}

#[tokio::test]
async fn waking_begins_a_turn_as_the_one_that_started_the_task_was() {
  let office = Office::new(&[]).await;
  let account = |model: &str| Change::AccountModel {
    account: CLAUDE.into(),
    model: Some(model.into()),
    effort: Some("high".into()),
  };
  office.change(account("large")).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let command = "echo one; sleep 1; echo two; exit 3";
  office.cast.plays(CLAUDE, starts_and_ends(command));
  office.cast.plays(CLAUDE, says("a", "It has failed."));
  say(&room, "Start it.").await;
  screen.done().await;
  office.change(account("small")).await;
  room.set_mode(Mode::Read).await.unwrap();

  let seen = screen.done().await;
  let [of] = of_tasks(&seen)[..] else { panic!("{seen:?}") };
  assert_eq!((of.task, &*of.command, &*of.who.agent), (1, command, "Claude Code"));
  assert_eq!(of.ended.unwrap().code, 3);
  assert_eq!(of.printed.replace("\r\n", "\n"), "one\ntwo\n");
  assert!(matches!(seen[..2], [What::Woken(_), What::Begun(_)]), "{seen:?}");
  let given = office.cast.last();
  assert_eq!(
    (given.model.as_deref(), given.effort.as_deref()),
    (Some("large"), Some("high"))
  );
  assert!(
    given.prompt.contains(FROM_APP) && given.prompt.contains("one"),
    "{}",
    given.prompt
  );
  assert!(
    given.instructions.contains("Before you change a file"),
    "it has the mode of now: {}",
    given.instructions
  );
  is_quiet(&room).await;
  assert_eq!(office.cast.given().len(), 2);
}

#[tokio::test]
async fn waking_tells_of_ten_tasks_that_end_together_in_one_turn() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let gathering = Gathering::new();
  gathering.arm();
  room.gathers_through(gathering.clone());
  let mut screen = Screen::of(&room);
  let _goes_on = goes_on_as_in_rooms(&room);
  let go = office.path("go");
  let command = until_there(&go);
  office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      for _ in 0..10 {
        succeeds(stage.uses("run_command", starts(&command)).await);
      }
    }),
  );
  let told = Arc::new(AtomicUsize::new(0));
  let looks = |told: Arc<AtomicUsize>| {
    scene(async move |stage: Stage| {
      told.fetch_add(stage.turn.prompt.matches("Background task").count(), Ordering::SeqCst);
    })
  };
  for _ in 0..2 {
    office.cast.plays(CLAUDE, looks(told.clone()));
  }
  say(&room, "Start them.").await;
  screen.done().await;
  fs::write(&go, "").unwrap();
  gathering.entered().await;
  until(|| {
    let list = room.tasks().watch();
    let list = list.borrow();
    list.len() == 10 && list.iter().all(|task| task.state.is_over())
  })
  .await;
  until(|| !room.tasks().are_about_to_wake()).await;
  gathering.lets_go();
  until(|| told.load(Ordering::SeqCst) == 10).await;
  is_quiet(&room).await;
  assert_eq!(office.cast.given().len(), 2, "one turn tells of all ten");
}

#[tokio::test]
async fn waking_is_not_needed_by_who_has_read_it_or_wants_no_word() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let plays = async |stage: Stage| {
    succeeds(stage.uses("run_command", starts("echo read")).await);
    let read = json!({"task": 1, "wait_for": "end"});
    let said = succeeds(stage.uses("task_output", read).await);
    assert!(said.contains("read"), "{said}");
    let never = json!({"command": "echo never", "run_in_background": true, "wake": "never"});
    let said = succeeds(stage.uses("run_command", never).await);
    assert!(!said.contains("You are told"), "{said}");
    let stopped = json!({"command": SLEEPS, "run_in_background": true});
    succeeds(stage.uses("run_command", stopped).await);
    succeeds(stage.uses("stop_task", json!({"task": 3})).await);
    for (pattern, says) in [
      ("(a", "not a regular expression"),
      ("a\\n", "each line is looked at alone"),
    ] {
      let wrong = json!({"command": "echo x", "run_in_background": true, "wake": pattern});
      refused(stage.uses("run_command", wrong).await, says);
    }
  };
  office.cast.plays(CLAUDE, scene(plays));
  say(&room, "Start them.").await;
  let seen = screen.done().await;
  assert!(of_tasks(&seen).is_empty());
  is_quiet(&room).await;
  assert_eq!(office.cast.given().len(), 1);
}

#[tokio::test]
async fn waking_tells_of_a_command_that_took_too_long_and_of_what_was_not_read() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let go = office.path("go");
  let command = format!("echo 'early'; {}; echo 'late'", until_there(&go));
  let plays = async move |stage: Stage| {
    let run = json!({"command": command, "timeout": 3000});
    let said = succeeds(stage.uses("run_command", run).await);
    assert!(said.contains(" You are told when it ends."), "{said}");
    let read = json!({"task": 1, "wait_for": "output"});
    if !said.contains("early") {
      assert!(succeeds(stage.uses("task_output", read).await).contains("early"));
    }
  };
  office.cast.plays(CLAUDE, scene(plays));
  let hears = async |stage: Stage| {
    let again = json!({"task": 1});
    let said = succeeds(stage.uses("task_output", again).await);
    assert!(said.contains("It has printed nothing new."), "{said}");
  };
  office.cast.plays(CLAUDE, scene(hears));
  say(&room, "Start it.").await;
  screen.done().await;
  fs::write(&go, "").unwrap();
  let seen = screen.done().await;
  let [of] = of_tasks(&seen)[..] else { panic!("{seen:?}") };
  assert_eq!(of.printed.trim(), "late");
}

#[tokio::test]
async fn waking_waits_for_the_step_and_for_the_answer_of_the_person() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let (tell, told) = oneshot::channel();
  let plays = async move |stage: Stage| {
    succeeds(stage.uses("run_command", starts("'done'")).await);
    let asks = json!({"questions": [{"question": "Which one?"}]});
    succeeds(stage.uses("ask_user", asks).await);
    let all: Vec<Meanwhile> = stage.hears().await;
    let _ = tell.send(all);
  };
  office.cast.plays(CLAUDE, scene(plays));
  say(&room, "Start it.").await;
  let (question, _) = screen.asked().await;
  until(|| !room.tasks().are_about_to_wake()).await;
  let untold = screen.untold(|_| true).await;
  assert_eq!((untold.len(), untold[0].held.as_ref()), (1, None));
  let picked = Picked {
    labels: Vec::new(),
    words: Some("The second.".into()),
  };
  room.answer(question, Reply::Picked(vec![picked])).await.unwrap();
  let all = in_time(told).await.unwrap();
  assert!(all.len() == 1 && all[0].is_from_app, "{all:?}");
  let seen = screen.done().await;
  let place = |wanted: fn(&What) -> bool| seen.iter().position(wanted).unwrap();
  let answered = place(|what| matches!(what, What::Answered { .. }));
  assert!(place(|what| matches!(what, What::WokenMeanwhile(_))) > answered);
}

#[tokio::test]
async fn waking_does_not_begin_at_a_limit_and_says_so() {
  for (model, is_held, says) in [
    (None, true, "Claude Code is at its limit."),
    (Some("Opus"), true, "Claude Code (Opus) is at its limit."),
    (Some("Haiku"), false, ""),
  ] {
    is_held_at_a_limit_of(model, is_held, says).await;
  }
}

async fn is_held_at_a_limit_of(model: Option<&'static str>, is_held: bool, sentence: &str) {
  let office = Office::new(&[]).await;
  let takes = Change::AccountModel {
    account: CLAUDE.into(),
    model: Some("claude-opus-5".into()),
    effort: None,
  };
  office.change(takes).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let go = office.path("go");
  let command = until_there(&go);
  office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      succeeds(stage.uses("run_command", starts(&command)).await);
    }),
  );
  say(&room, "Start it.").await;
  screen.done().await;
  // Somebody else has used it up in the meantime.
  let until_later = SystemTime::now() + Duration::from_secs(600);
  office.reaches_limit(CLAUDE, model, until_later).await;
  office.cast.plays(CLAUDE, says("a", "It is done."));
  fs::write(&go, "").unwrap();
  if !is_held {
    screen.done().await;
    return;
  }
  let untold = screen.untold(|untold| untold.held.is_some()).await;
  let Some(Held::Refused(why)) = &untold[0].held else {
    panic!("{untold:?}")
  };
  assert!(matches!(why.kind, FailureKind::AtLimit { until: Some(_) }), "{why:?}");
  assert_eq!(why.told.sentence, sentence);
  is_quiet(&room).await;
  assert_eq!(office.cast.given().len(), 1);
}

#[tokio::test]
async fn waking_tells_of_lines_that_fit_while_the_task_goes_on() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let go = office.path("go");
  let command = format!(
    "echo 'Starting'; echo 'Listening on 8080'; {}; echo 'over'",
    until_there(&go)
  );
  let plays = async move |stage: Stage| {
    let run = json!({"command": command, "run_in_background": true, "wake": "^Listening on|^error"});
    let said = succeeds(stage.uses("run_command", run).await);
    let when = " You are told when it prints a line that fits, and when it ends. ";
    assert!(said.contains(when), "{said}");
  };
  office.cast.plays(CLAUDE, scene(plays));
  for answer in ["It listens.", "It is over."] {
    office.cast.plays(CLAUDE, says("a", answer));
  }
  say(&room, "Serve it.").await;
  screen.done().await;
  let seen = screen.done().await;
  let [of] = of_tasks(&seen)[..] else { panic!("{seen:?}") };
  assert_eq!((of.ended, &of.lines[..]), (None, &["Listening on 8080".to_owned()][..]));
  assert!(room.works(), "the task still runs");
  fs::write(&go, "").unwrap();
  let seen = screen.done().await;
  let [of] = of_tasks(&seen)[..] else { panic!("{seen:?}") };
  assert!(
    of.ended.is_some() && of.lines.is_empty() && of.printed.contains("over"),
    "{of:?}"
  );
}

#[tokio::test]
async fn waking_tells_of_lines_of_what_a_command_has_left_running() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let go = office.path("go");
  let serve = format!(
    "(until [ -e '{}' ]; do sleep 0.1; done; echo 'Listening on 8080'; sleep 300) & echo up",
    go.display().to_string().replace('\\', "/")
  );
  let plays = async move |stage: Stage| {
    let run = json!({"command": serve, "shell": "bash", "wake": "^Listening on"});
    let said = succeeds(stage.uses("run_command", run).await);
    assert!(
      said.starts_with("Exit code 0 after ") && said.contains(" You are told when it prints a line that fits.\n"),
      "{said}"
    );
    let without = json!({"command": "sleep 300 & echo up", "shell": "bash"});
    let said = succeeds(stage.uses("run_command", without).await);
    assert!(
      said.contains("in the background as task 2.") && !said.contains("You are told"),
      "{said}"
    );
  };
  office.cast.plays(CLAUDE, scene(plays));
  office.cast.plays(CLAUDE, says("a", "It listens."));
  say(&room, "Serve it.").await;
  screen.done().await;
  fs::write(go, "").unwrap();
  let seen = screen.done().await;
  let [of] = of_tasks(&seen)[..] else { panic!("{seen:?}") };
  assert_eq!(
    (of.task, of.ended, &of.lines[..]),
    (1, None, &["Listening on 8080".to_owned()][..])
  );
}

fn helped_by_codex() -> Value {
  json!({"agent": "Codex", "name": "tests", "task": "Test it."})
}

#[tokio::test]
async fn waking_tells_a_helper_as_long_as_it_works() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let (tell, told) = oneshot::channel();
  let helps = async move |stage: Stage| {
    let said = succeeds(stage.uses("run_command", starts("'by the helper'")).await);
    let when = " You are told when it ends, as long as you work; after that the one who gave you the task is told.";
    assert!(said.contains(when), "{said}");
    let all = async {
      loop {
        let all = stage.hears().await;
        if !all.is_empty() {
          return all;
        }
        succeeds(stage.uses("list_tasks", json!({})).await);
      }
    };
    let _ = tell.send(in_time(all).await);
    stage.step(Step::Text("They pass.".into())).await;
  };
  office.cast.plays(CODEX, scene(helps));
  let gives = async |stage: Stage| {
    succeeds(stage.uses("delegate", helped_by_codex()).await);
    assert!(stage.hears().await.is_empty());
  };
  office.cast.plays(CLAUDE, scene(gives));
  say(&room, "Test it.").await;
  let seen = screen.done().await;
  let all = in_time(told).await.unwrap();
  assert!(all.len() == 1 && all[0].is_from_app, "{all:?}");
  assert!(all[0].text.contains("by the helper") && !all[0].text.contains("had started it"));
  assert!(of_tasks(&seen).is_empty(), "{seen:?}");
  let told = helped(&seen).into_iter().filter_map(|news| match news.what {
    HelperNews::Woken(all) => Some(all),
    _ => None,
  });
  let told: Vec<_> = told.flatten().collect();
  assert_eq!((told.len(), told[0].task, told[0].who.helper), (1, 1, Some(1)));
  is_quiet(&room).await;
  assert_eq!(office.cast.given().len(), 2);
}

#[tokio::test]
async fn waking_tells_the_agent_of_the_chat_once_its_helper_is_done() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let go = office.path("go");
  let command = format!("{}; echo 'by the helper'", until_there(&go));
  let helps = async move |stage: Stage| {
    succeeds(stage.uses("run_command", starts(&command)).await);
    stage.step(Step::Text("They run.".into())).await;
  };
  office.cast.plays(CODEX, scene(helps));
  let gives = async |stage: Stage| {
    succeeds(stage.uses("delegate", helped_by_codex()).await);
  };
  office.cast.plays(CLAUDE, scene(gives));
  office.cast.plays(CLAUDE, says("a", "They pass."));
  say(&room, "Test it.").await;
  screen.done().await;
  fs::write(&go, "").unwrap();
  let seen = screen.done().await;
  let [of] = of_tasks(&seen)[..] else { panic!("{seen:?}") };
  assert_eq!((&*of.who.agent, of.who.helper), ("Codex", Some(1)));
  let given = office.cast.last();
  assert_eq!(given.account, CLAUDE);
  assert!(
    given.prompt.contains("Helper 1 (`Codex`) had started it.") && given.prompt.contains("by the helper"),
    "{}",
    given.prompt
  );
}

#[tokio::test]
async fn waking_stop_ends_only_the_command_that_its_own_turn_has_let_go() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = allowed(&office).await;
  let waits = |command: String| {
    async move |stage: Stage| {
      let said = succeeds(stage.uses("run_command", json!({"command": command})).await);
      assert!(said.contains("You were let go"), "{said}");
      stage.hears().await;
    }
  };
  let before = waits(SLEEPS.into());
  let first = async move |stage: Stage| {
    succeeds(stage.uses("run_command", starts(SLEEPS)).await);
    before(stage).await;
  };
  office.cast.plays(CLAUDE, scene(first));
  let number = office.path("number");
  let long = waits(format!("{}; {SLEEPS}", leaves_running(&number)));
  let (tells, has_let_go) = oneshot::channel();
  let second = async move |stage: Stage| {
    long(stage).await;
    let _ = tells.send(());
    pending::<()>().await;
  };
  office.cast.plays(CLAUDE, scene(second));
  let number_of = || fs::read_to_string(&number).unwrap_or_default().trim().to_owned();

  say(&room, "Start them.").await;
  let by = screen.begun().await;
  until(|| room.tasks().watch().borrow().len() == 2).await;
  steers(&room, &by, "Go on.").await;
  screen.done().await;
  say(&room, "Now the next.").await;
  let by = screen.begun().await;
  until(|| !number_of().is_empty()).await;
  steers(&room, &by, "Hurry.").await;
  in_time(has_let_go).await.unwrap();
  let child = number_of();
  assert!(is_running(&child));

  in_time(room.stop()).await;
  let list = room.tasks().watch();
  let states: Vec<_> = list.borrow().iter().map(|task| task.state.clone()).collect();
  assert!(
    matches!(
      states[..],
      [TaskState::Running, TaskState::Running, TaskState::Stopped { .. }]
    ),
    "{states:?}"
  );
  until(|| !is_running(&child)).await;
  assert_eq!(office.cast.given().len(), 2);
}
