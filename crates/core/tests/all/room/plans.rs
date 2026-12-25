use simpleharness_link::question::ProposedPlan;
use simpleharness_link::turn::ToolAnswer;

use super::*;

const TITLE: &str = "Skip blank lines";
const PLAN: &str = "1. Skip them.\n2. Say so in `import.log`.";

fn plan() -> Value {
  json!({"title": TITLE, "plan": PLAN})
}

fn start(allow_edits: bool) -> Reply {
  Reply::Plan(PlanReply::Start { allow_edits })
}

fn send_back(different: &str) -> Reply {
  Reply::Plan(PlanReply::SendBack {
    different: different.into(),
  })
}

fn writes() -> Value {
  json!({"path": "a.txt", "content": "a"})
}

async fn begins(office: &Office, room: &Arc<Room>, account: &str, play: Scene) -> Screen {
  office.cast.plays(account, play);
  let screen = Screen::of(room);
  room
    .say(message("Fix it."), &with(account), None, &CancellationToken::new())
    .await
    .unwrap();
  screen
}

async fn shown(screen: &mut Screen) -> (u64, ProposedPlan) {
  match screen.asked().await {
    (number, Question::Plan(plan)) => (number, plan),
    other => panic!("{other:?}"),
  }
}

async fn mode(office: &Office, room: &Room) -> Mode {
  office.parts.chats.listed(room.chat().id()).await.unwrap().mode
}

async fn shows(stage: Stage) {
  stage.uses("present_plan", plan()).await;
}

fn presents_and_writes(heard: oneshot::Sender<ToolAnswer>) -> Scene {
  scene(async move |stage: Stage| {
    let answer = stage.uses("present_plan", plan()).await;
    heard.send(answer).unwrap();
    stage.uses("write_file", writes()).await;
  })
}

#[tokio::test]
async fn present_plan_waits_for_the_yes_and_says_what_it_allows() {
  let still_asks = "Each change of a file still asks them.";
  let without_asking = "change the files in the workspace now without asking.";
  for (before, allow_edits, after, says) in [
    (Mode::Read, true, Mode::Write, without_asking),
    (Mode::Read, false, Mode::Read, still_asks),
    (Mode::Write, false, Mode::Write, without_asking),
    (Mode::Write, true, Mode::Write, without_asking),
    (Mode::Autopilot, false, Mode::Autopilot, "Whatever you call runs"),
    (Mode::Autopilot, true, Mode::Autopilot, "Whatever you call runs"),
  ] {
    let office = Office::new(&[]).await;
    let room = office.room(before).await;
    let (hears, mut heard) = oneshot::channel();
    let mut screen = begins(&office, &room, CLAUDE, presents_and_writes(hears)).await;
    let (number, proposed) = shown(&mut screen).await;
    assert_eq!((&*proposed.title, &*proposed.plan), (TITLE, PLAN));
    assert_eq!(
      office.parts.chats.listed(room.chat().id()).await.unwrap().now,
      Now::Waiting
    );
    assert!(heard.try_recv().is_err(), "it waits");

    room.answer(number, start(allow_edits)).await.unwrap();
    let said = succeeds(in_time(heard).await.unwrap());
    assert!(
      said.starts_with("The user approved the plan.") && said.contains(says),
      "{said}"
    );
    assert_eq!(mode(&office, &room).await, after, "{before:?} {allow_edits}");
    if after == Mode::Read {
      screen.allow(|_| false).await;
    }
    let seen = screen.done().await;
    let asked = |what: &What| matches!(what, What::Asked { .. });
    assert!(!seen.iter().any(asked), "{after:?}: {seen:#?}");
    assert_eq!(fs::read_to_string(office.path("app/a.txt")).unwrap(), "a");
  }
}

#[tokio::test]
async fn present_plan_is_changed_and_shown_again() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Read).await;
  let play = async |stage: Stage| {
    let said = succeeds(stage.uses("present_plan", plan()).await);
    assert!(said.contains("has not approved") && said.contains("\n\nOnly the last ones.\nNot in the middle.\n\n"));
    assert!(said.contains("show the whole of it again"), "{said}");

    let another = json!({"title": "Skip blank lines at the end", "plan": "1. Skip the last ones."});
    let answer = stage.uses("present_plan", another).await;
    refused(answer, "without an answer. That is no yes");

    succeeds(stage.uses("present_plan", plan()).await);
    succeeds(stage.uses("present_plan", plan()).await);
  };
  let mut screen = begins(&office, &room, CODEX, scene(play)).await;
  let (first, _) = shown(&mut screen).await;
  for wrong in [send_back(" \n"), Reply::Picked(Vec::new())] {
    let refusal = room.answer(first, wrong).await.unwrap_err();
    assert!(refusal.told.sentence.contains("no answer to that question"));
  }
  room
    .answer(first, send_back(" Only the last ones.\nNot in the middle. "))
    .await
    .unwrap();
  let (second, proposed) = shown(&mut screen).await;
  assert_eq!(proposed.title, "Skip blank lines at the end");
  assert_eq!(mode(&office, &room).await, Mode::Read);
  room.answer(second, Reply::Dropped).await.unwrap();
  for allow_edits in [true, false] {
    let (again, _) = shown(&mut screen).await;
    room.answer(again, start(allow_edits)).await.unwrap();
  }
  screen.done().await;
  assert_eq!(mode(&office, &room).await, Mode::Write);
}

#[tokio::test]
async fn present_plan_refuses_what_nobody_can_decide_about() {
  const WRITTEN_OUT: usize = r"\u{202E}".len();
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let play = async |stage: Stage| {
    for (title, plan, why) in [
      (" \n", "Do it.", "`title` is empty"),
      (TITLE, " \n\n", "`plan` is empty"),
      (&*"ü".repeat(201), "Do it.", "`title` has 201 characters"),
      (&*"\u{200b}".repeat(200), "Do it.", "`title` has 1600 characters"),
      (TITLE, &*"a".repeat(32 * 1024 + 1), "`plan` has 32769 bytes"),
      (TITLE, &*"\u{200b}".repeat(10_000), "`plan` has 80000 bytes"),
    ] {
      let answer = stage.uses("present_plan", json!({"title": title, "plan": plan})).await;
      refused(answer.clone(), why);
      refused(answer, "The plan was not shown");
    }
    let rows = "    | a | b |\n    |---|---|\n";
    let longest = format!("{rows}\u{202e}{}", "a".repeat(32 * 1024 - rows.len() - WRITTEN_OUT));
    let title = format!(" Skip\r\n blank\tlines\u{202e}{}", "ü".repeat(200 - 16 - WRITTEN_OUT));
    let answer = stage.uses(
      "present_plan",
      json!({"title": title, "plan": format!("\r\n\n{longest}\n \n")}),
    );
    succeeds(answer.await);
  };
  let mut screen = begins(&office, &room, CLAUDE, scene(play)).await;
  let (number, proposed) = shown(&mut screen).await;
  assert!(
    proposed.title.starts_with(r"Skip blank lines\u{202E}ü"),
    "{}",
    proposed.title
  );
  assert_eq!(proposed.title.chars().count(), 200);
  assert!(proposed.plan.starts_with("    | a | b |\n"));
  assert!(proposed.plan.contains("|\n\\u{202E}aa"));
  assert_eq!(proposed.plan.len(), 32 * 1024);
  room.answer(number, start(false)).await.unwrap();
  screen.done().await;
}

#[tokio::test]
async fn present_plan_shows_one_at_a_time() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let play = async |stage: Stage| {
    let (one, other) = join(
      stage.uses("present_plan", plan()),
      stage.uses("present_plan", json!({"title": "Another", "plan": "At all."})),
    )
    .await;
    succeeds(one);
    refused(other, "has not answered your last plan yet");
    succeeds(stage.uses("present_plan", plan()).await);
  };
  let mut screen = begins(&office, &room, CLAUDE, scene(play)).await;
  let refused = screen
    .until(|what| matches!(what, What::Step(Step::ToolResult { answer, .. }) if answer.failed))
    .await;
  let shown_one = refused.iter().find_map(|(number, what)| match what {
    What::Asked { .. } => Some(*number),
    _ => None,
  });
  room.answer(shown_one.unwrap(), start(false)).await.unwrap();
  let (number, _) = shown(&mut screen).await;
  room.answer(number, start(false)).await.unwrap();
  screen.done().await;
}

#[tokio::test]
async fn present_plan_goes_with_a_turn_that_is_stopped() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Read).await;
  let mut screen = Screen::of(&room);
  for _ in 0..2 {
    office.cast.plays(CLAUDE, scene(shows));
    room
      .say(message("Fix it."), &with(CLAUDE), None, &CancellationToken::new())
      .await
      .unwrap();
    let (number, _) = shown(&mut screen).await;
    in_time(room.chat().stop()).await;
    let seen = screen.until(|what| matches!(what, What::Ended(_))).await;
    let withdrawn = What::Withdrawn { question: number };
    assert!(seen.iter().any(|(_, what)| *what == withdrawn), "{seen:#?}");
    let late = room.answer(number, start(true)).await.unwrap_err();
    assert!(late.told.sentence.contains("no longer waits"), "{late:?}");
    assert_eq!(mode(&office, &room).await, Mode::Read);
  }
}

#[tokio::test]
async fn present_plan_leaves_the_mode_that_was_set_while_it_was_open() {
  let office = Office::new(&[]).await;
  for (before, by_hand, allow_edits, says) in [
    (Mode::Read, Mode::Autopilot, true, "Whatever you call runs"),
    (Mode::Read, Mode::Write, true, "without asking"),
    (Mode::Write, Mode::Read, false, "still asks them"),
    (Mode::Autopilot, Mode::Read, false, "still asks them"),
    (Mode::Autopilot, Mode::Write, false, "without asking"),
  ] {
    let room = office.room(before).await;
    let shows = scene(async move |stage: Stage| {
      let said = succeeds(stage.uses("present_plan", plan()).await);
      assert!(said.contains(says), "{by_hand:?}: {said}");
    });
    let mut screen = begins(&office, &room, CLAUDE, shows).await;
    let (number, _) = shown(&mut screen).await;
    room.set_mode(by_hand).await.unwrap();
    room.answer(number, start(allow_edits)).await.unwrap();
    screen.done().await;
    assert_eq!(mode(&office, &room).await, by_hand);
  }
}

#[tokio::test]
async fn present_plan_takes_the_first_of_two_answers() {
  let office = Office::new(&[]).await;
  for (one, other) in [
    (start(true), start(true)),
    (send_back("No."), start(true)),
    (start(true), Reply::Dropped),
  ] {
    let room = office.room(Mode::Read).await;
    let mut screen = begins(&office, &room, CLAUDE, scene(shows)).await;
    let (number, _) = shown(&mut screen).await;
    let answered = join(room.answer(number, one.clone()), room.answer(number, other.clone())).await;
    let (counts, late) = match answered {
      (Ok(()), Err(late)) => (one, late),
      (Err(late), Ok(())) => (other, late),
      both => panic!("{both:?}"),
    };
    assert!(late.told.sentence.contains("no longer waits"), "{late:?}");
    let seen = screen.done().await;
    let answers = seen.iter().filter(|what| matches!(what, What::Answered { .. }));
    let expected = What::Answered {
      question: number,
      reply: counts.clone(),
    };
    assert_eq!(answers.collect::<Vec<_>>(), [&expected]);
    let allowed = if counts == start(true) { Mode::Write } else { Mode::Read };
    assert_eq!(mode(&office, &room).await, allowed);
  }
}

/// All that happens in a chat is saved by one writer, which waits here until the test lets go of the database.
#[tokio::test]
async fn present_plan_saves_the_mode_with_the_answer_before_the_agent_hears_it() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Read).await;
  let (hears, mut heard) = oneshot::channel();
  let mut screen = begins(&office, &room, CLAUDE, presents_and_writes(hears)).await;
  let (number, _) = shown(&mut screen).await;
  in_time(room.chat().all_saved()).await;
  let database = office.database();
  let is_saved = || {
    let answered = "SELECT count(*) FROM chat_entries WHERE entry LIKE '%\"answered\"%'";
    let mode = "SELECT count(*) FROM chats WHERE mode = 'write'";
    [answered, mode].map(|count| database.query_row(count, [], |row| row.get::<_, u32>(0)).unwrap())
  };
  database.execute_batch("BEGIN IMMEDIATE").unwrap();
  let mut answers = Box::pin(room.answer(number, start(true)));
  assert!(futures_util::poll!(&mut answers).is_pending());
  screen.until(|what| matches!(what, What::Answered { .. })).await;
  assert!(futures_util::poll!(&mut answers).is_pending());
  assert!(heard.try_recv().is_err());
  assert_eq!(is_saved(), [0, 0]);
  // Whoever asked may leave: the answer has arrived.
  drop(answers);
  database.execute_batch("ROLLBACK").unwrap();
  succeeds(in_time(heard).await.unwrap());
  assert_eq!(is_saved(), [1, 1]);
  screen.done().await;
}

#[tokio::test]
async fn present_plan_allows_nothing_that_cannot_be_saved() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Read).await;
  let (hears, heard) = oneshot::channel();
  let mut screen = begins(&office, &room, CLAUDE, presents_and_writes(hears)).await;
  let (number, _) = shown(&mut screen).await;
  let database = office.database();
  let full = "CREATE TRIGGER full BEFORE UPDATE OF mode ON chats BEGIN SELECT RAISE(ABORT, 'the disk is full'); END";
  database.execute_batch(full).unwrap();
  let refusal = in_time(room.answer(number, start(true))).await.unwrap_err();
  assert!(refusal.told.sentence.contains("cannot be saved"), "{refusal:?}");
  let seen = screen.until(|what| matches!(what, What::Ended(_))).await;
  assert!(
    matches!(seen.last(), Some((_, What::Ended(Ended::Failed(_))))),
    "{seen:#?}"
  );
  assert!(heard.await.is_err(), "the agent was told of a yes");
  database.execute_batch("DROP TRIGGER full").unwrap();
  in_time(async {
    while room.chat().works() {
      tokio::time::sleep(Duration::from_millis(20)).await;
    }
  })
  .await;
  assert_eq!(mode(&office, &room).await, Mode::Read);

  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| drop(stage.uses("write_file", writes()).await)),
  );
  room
    .say(message("Write it."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  screen.allow(|_| false).await;
  screen.done().await;
}

#[tokio::test]
async fn present_plan_is_not_for_helpers() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Read).await;
  let helps = async |stage: Stage| {
    let offered = stage.offered();
    assert!(offered.contains(&"ask_user".into()) && !offered.contains(&"present_plan".into()));
    assert!(!stage.turn.instructions.contains("present_plan"));
    refused(stage.uses("present_plan", plan()).await, "There is no tool");
    stage.step(Step::Text("There is none.".into())).await;
  };
  office.cast.plays(CODEX, scene(helps));
  let play = async |stage: Stage| {
    let task = json!({"agent": "Codex", "task": "Make a plan."});
    succeeds(stage.uses("delegate", task).await);
  };
  office.cast.plays(CLAUDE, scene(play));
  Screen::of(&room).say(&room, "Fix it.", CLAUDE).await;
}

#[tokio::test]
async fn present_plan_is_known_to_an_agent_that_comes_later() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Read).await;
  let play = async |stage: Stage| {
    for answer in ["Only the last ones.", "yes", "closed"] {
      let _ = stage
        .uses(
          "present_plan",
          json!({"title": answer, "plan": format!("{PLAN} {answer}")}),
        )
        .await;
    }
  };
  let mut screen = begins(&office, &room, CLAUDE, scene(play)).await;
  for reply in [send_back("Only the last ones."), start(true), Reply::Dropped] {
    let (number, _) = shown(&mut screen).await;
    room.answer(number, reply).await.unwrap();
  }
  screen.done().await;
  office.cast.plays(CODEX, says("c", "Yes."));
  screen.say(&room, "Go on.", CODEX).await;
  let told = office.cast.last().prompt;
  let expected = format!(
    "[Claude Code]\n- present_plan: Only the last ones.\n\n[User]\n(did not approve the plan \"Only the last ones.\". \
     What should be different: Only the last ones.)\n\n(This is the plan:)\n\n{PLAN} Only the last ones.\n\n[Claude \
     Code]\n- present_plan: yes\n\n[User]\n(approved the plan \"yes\". This is the plan:)\n\n{PLAN} yes\n\n[Claude \
     Code]\n- present_plan: closed (refused or failed)\n\n[User]\n(closed the plan \"closed\" without an answer)\n"
  );
  assert!(told.contains(&expected), "{told}\n\n{expected}");
}
