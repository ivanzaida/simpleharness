use std::collections::HashSet;
use std::path::Path;
use std::time::SystemTime;

use simpleharness_core::agent::AgentError;
use simpleharness_link::chat::{Compacted, Message};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::{By, Check, Checked, Goal, OfGoal, Run, State, Why};
use tokio::sync::oneshot;
use tokio_util::task::AbortOnDropHandle;

use super::*;
use crate::support::program::{is_running, leaves_running, until_there};

const GOAL: &str = "/goal All tests pass";
const ASKS_JUDGE: &str = "Is the goal reached?";
const STOOD: &str = "Two tests fail.";

fn follows(room: &Arc<Room>) -> AbortOnDropHandle<()> {
  let chat = room.chat().clone();
  let room = Arc::downgrade(room);
  AbortOnDropHandle::new(tokio::spawn(async move {
    while chat.follows().await
      && let Some(room) = room.upgrade()
    {
      let given_up = CancellationToken::new();
      let _ = room.go_on(&given_up).await;
      room.checks_goal(&given_up).await;
    }
  }))
}

fn picked(command: Command, text: &str) -> Message {
  Message {
    command: Some(command),
    ..message(text)
  }
}

async fn sends(room: &Room, message: Message, account: &str) {
  let (with, given_up) = (with(account), CancellationToken::new());
  in_time(room.say(message, &with, None, &given_up)).await.unwrap();
}

async fn sets_goal(room: &Room) {
  sends(room, picked(Command::Goal, GOAL), CLAUDE).await;
}

fn goal(room: &Room) -> Goal {
  room.chat().goal().unwrap()
}

async fn is(room: &Room, state: State) {
  until(|| room.chat().goal().is_some_and(|goal| goal.state == state)).await;
}

async fn does(room: &Room, does: OfGoal) {
  in_time(room.chat().change_goal(does, None)).await.unwrap();
}

fn command(command: &str) -> OfGoal {
  OfGoal::CheckWith(Check::Command(Run::in_folder_of_chat(command)))
}

fn checks(seen: &[(u64, What)]) -> Vec<Checked> {
  let checked = seen.iter().filter_map(|(_, what)| match what {
    What::Checked(checked) => Some(checked.clone()),
    _ => None,
  });
  checked.collect()
}

fn judges(office: &Office, holds: bool, why: &'static str) {
  let judge = scene(async move |stage: Stage| {
    assert_eq!(stage.offered(), ["judge"]);
    assert!(stage.turn.leaves_no_trace);
    succeeds(stage.uses("judge", json!({"holds": holds, "why": why})).await);
  });
  office.cast.plays_for(CLAUDE, ASKS_JUDGE, judge);
}

fn works(office: &Office, account: &str, round: usize) {
  let work = scene(async move |stage: Stage| {
    let content = format!("Round {round}");
    let write = json!({"path": format!("round-{round}.txt"), "content": content});
    succeeds(stage.uses("write_file", write).await);
  });
  office.cast.plays_for(account, "All tests pass", work);
}

fn idles(office: &Office, account: &str) {
  office
    .cast
    .plays_for(account, "All tests pass", says("a", "Nothing new."));
}

fn is_there(file: &str) -> String {
  here(
    &format!("if (Test-Path {file}) {{ 'All pass.' }} else {{ '2 tests fail.'; exit 3 }}"),
    &format!("if [ -e {file} ]; then echo 'All pass.'; else echo '2 tests fail.'; exit 3; fi"),
  )
  .to_owned()
}

/// The first turn ends once the sender is dropped, so that the check can be chosen before.
fn waits(office: &Office) -> oneshot::Sender<()> {
  let (go, gone) = oneshot::channel::<()>();
  let waits = scene(async move |_: Stage| {
    let _ = gone.await;
  });
  office.cast.plays(CLAUDE, waits);
  go
}

#[tokio::test]
async fn goal_goes_on_until_its_command_ends_well() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let go = waits(&office);
  sets_goal(&room).await;
  let checks_with = is_there("done.txt");
  does(&room, command(&checks_with)).await;
  let work = async |stage: Stage| {
    succeeds(
      stage
        .uses("write_file", json!({"path": "done.txt", "content": "a"}))
        .await,
    );
  };
  office.cast.plays(CLAUDE, scene(work));
  drop(go);
  let is_reached = |what: &What| matches!(what, What::Checked(checked) if checked.holds);
  let seen = screen.until(is_reached).await;
  let checked = checks(&seen);
  let of = |checked: &Checked| (checked.by.clone(), checked.said.trim().to_owned());
  let by = |code| By::Command {
    command: checks_with.clone(),
    folder: None,
    code,
  };
  assert_eq!(
    checked.iter().map(of).collect::<Vec<_>>(),
    [(by(3), "2 tests fail.".into()), (by(0), "All pass.".into())]
  );
  is(&room, State::Reached).await;
  until(|| !room.works()).await;

  let given = office.cast.given();
  assert_eq!(given.len(), 2);
  assert!(given[0].prompt.contains("All tests pass"), "{}", given[0].prompt);
  let told = &given[1].prompt;
  for part in [
    "[This comes from the app",
    "All tests pass",
    "exit code 3",
    "2 tests fail.",
  ] {
    assert!(told.contains(part), "{part} is not in {told}");
  }
  assert_eq!(goal(&room).since, None);
  does(&room, OfGoal::End).await;
  assert_eq!(room.chat().goal(), None);
}

#[tokio::test]
async fn goal_is_judged_by_a_model_that_sees_the_chat_and_can_do_nothing() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  judges(&office, false, STOOD);
  let in_words = says("j", r#"{"holds": true, "why": "All pass."}"#);
  office.cast.plays_for(CLAUDE, ASKS_JUDGE, in_words);
  office
    .cast
    .plays_for(CLAUDE, "All tests pass", says("a", "I begin with the import."));
  office.cast.plays_for(CLAUDE, STOOD, says("a", "It is done."));
  let own = With {
    model: Some("b".into()),
    effort: Some("high".into()),
    ..with(CLAUDE)
  };
  let given_up = CancellationToken::new();
  in_time(room.say(picked(Command::Goal, GOAL), &own, None, &given_up))
    .await
    .unwrap();
  let seen = screen
    .until(|what| matches!(what, What::Checked(checked) if checked.holds))
    .await;
  let said: Vec<_> = checks(&seen).into_iter().map(|checked| checked.said).collect();
  assert_eq!(said, [STOOD, "All pass."]);
  is(&room, State::Reached).await;
  let given = office.cast.given();
  let judged: Vec<_> = given.iter().filter(|given| given.prompt.contains(ASKS_JUDGE)).collect();
  assert_eq!((given.len(), judged.len()), (4, 2));
  assert!(
    judged[0].prompt.contains("I begin with the import."),
    "{}",
    judged[0].prompt
  );
  assert!(judged.iter().all(|judged| judged.session.is_none()));
  assert!(
    judged
      .iter()
      .all(|judged| (judged.model.as_deref(), judged.effort.as_deref()) == (Some("b"), Some("high")))
  );
  assert!(judged[1].prompt.contains("The last time you said"));
}

#[tokio::test]
async fn goal_has_no_limit_of_turns_as_long_as_files_change() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let _follows = follows(&room);
  const TURNS: usize = 25;
  for round in 0..TURNS {
    works(&office, CLAUDE, round);
    judges(&office, false, STOOD);
  }
  for _ in 0..3 {
    idles(&office, CLAUDE);
    judges(&office, false, STOOD);
  }
  sets_goal(&room).await;
  is(&room, State::StandsStill(Why::NoProgress)).await;
  assert_eq!(office.cast.given().len(), 2 * (TURNS + 3));

  office.cast.plays(CLAUDE, says("a", "Once more."));
  judges(&office, true, "All pass.");
  sends(&room, message("Look at the import."), CLAUDE).await;
  is(&room, State::Reached).await;
}

#[tokio::test]
async fn goal_counts_no_file_as_progress_that_only_another_chat_in_its_folder_has_written() {
  let office = Office::new(&[]).await;
  let [room, other] = [office.room(Mode::Autopilot).await, office.room(Mode::Autopilot).await];
  let _follows = follows(&room);
  let (asks, mut asked) = tokio::sync::mpsc::channel::<oneshot::Sender<()>>(1);
  let writes = scene(async move |stage: Stage| {
    let mut nth = 0;
    while let Some(done) = asked.recv().await {
      nth += 1;
      let _ = stage.uses("read_file", json!({"path": "theirs.txt"})).await;
      let write = json!({"path": "theirs.txt", "content": format!("Theirs {nth}")});
      succeeds(stage.uses("write_file", write).await);
      let write = json!({"path": format!("theirs-{nth}.txt"), "content": "New"});
      succeeds(stage.uses("write_file", write).await);
      let _ = done.send(());
    }
  });
  office.cast.plays_for(CODEX, "Write.", writes);
  sends(&other, message("Write."), CODEX).await;

  let by_command = json!({"command": "echo a >> ours.txt"});
  let in_the_same = json!({"path": "theirs.txt", "old_string": "Theirs", "new_string": "Ours"});
  let works = [
    None,
    Some(("run_command", by_command.clone())),
    Some(("edit_file", in_the_same)),
    Some(("run_command", by_command)),
    None,
    None,
    None,
  ];
  let turns = works.len();
  for work in works {
    let asks = asks.clone();
    let turn = scene(async move |stage: Stage| {
      let (done, is_done) = oneshot::channel();
      asks.send(done).await.unwrap();
      is_done.await.unwrap();
      if let Some((tool, arguments)) = work {
        if tool == "edit_file" {
          succeeds(stage.uses("read_file", json!({"path": "theirs.txt"})).await);
        }
        succeeds(stage.uses(tool, arguments).await);
      }
    });
    office.cast.plays_for(CLAUDE, "All tests pass", turn);
    judges(&office, false, STOOD);
  }
  sets_goal(&room).await;
  is(&room, State::StandsStill(Why::NoProgress)).await;
  assert_eq!(office.cast.given().len(), 1 + 2 * turns);
}

#[tokio::test]
async fn goal_sees_progress_in_what_the_check_prints() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let _follows = follows(&room);
  let go = waits(&office);
  sets_goal(&room).await;
  // What git ignores is no change of a file, and here nothing is in git: the log lies outside of the project.
  let log = office.path("log.txt");
  let log = log.display();
  let counts = here(
    &format!(
      "Add-Content '{log}' a; $n = @(Get-Content '{log}').Count; if ($n -gt 5) {{ $n = 5 }}; \"$n of 9 in $n.1s\"; exit 1"
    ),
    &format!("echo a >> '{log}'; n=$(grep -c a '{log}'); [ $n -gt 5 ] && n=5; echo \"$n of 9 in $n.1s\"; exit 1"),
  )
  .to_owned();
  does(&room, command(&counts)).await;
  // Five that differ, and then three more that say the same as the fifth.
  for _ in 1..8 {
    office.cast.plays(CLAUDE, says("a", "I try."));
  }
  drop(go);
  is(&room, State::StandsStill(Why::NoProgress)).await;
  assert_eq!(office.cast.given().len(), 8);
}

#[tokio::test]
async fn goal_runs_its_command_only_as_the_mode_allows() {
  for mode in [Mode::Read, Mode::Write] {
    let office = Office::new(&[]).await;
    let room = office.room(mode).await;
    let mut screen = Screen::of(&room);
    let _follows = follows(&room);
    let go = waits(&office);
    sets_goal(&room).await;
    let checks_with = is_there("done.txt");
    does(&room, command(&checks_with)).await;
    drop(go);
    let (question, approval) = screen.approval().await;
    let [Need::Command { command: asked, .. }] = &approval.needs[..] else {
      panic!("{approval:?}")
    };
    assert_eq!(*asked, checks_with);
    let deny = Reply::Decision(Decision::Deny { why: None });
    room.chat().answer(question, deny).unwrap();
    until(|| matches!(goal(&room).state, State::StandsStill(Why::CannotCheck(_)))).await;
    assert_eq!(office.cast.given().len(), 1);
  }
}

#[tokio::test]
async fn goal_is_not_checked_while_a_command_works_in_the_background() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let go = office.path("go");
  let runs = until_there(&go);
  let starts = async move |stage: Stage| {
    let start = json!({"command": runs, "run_in_background": true});
    succeeds(stage.uses("run_command", start).await);
  };
  office.cast.plays(CLAUDE, scene(starts));
  office
    .cast
    .plays_for(CLAUDE, "Background task 1", says("a", "It is over."));
  judges(&office, true, "All pass.");
  sets_goal(&room).await;
  is(&room, State::WaitsForOthers).await;
  assert_eq!(office.cast.given().len(), 1);
  fs::write(&go, "").unwrap();
  let seen = screen.until(|what| matches!(what, What::Checked(_))).await;
  let place = |wanted: fn(&What) -> bool| seen.iter().position(|(_, what)| wanted(what)).unwrap();
  assert!(place(|what| matches!(what, What::Woken(_))) < place(|what| matches!(what, What::Checked(_))));
  is(&room, State::Reached).await;
}

#[tokio::test]
async fn goal_is_not_checked_while_a_command_goes_on_that_was_let_go_for_a_message() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let go = office.path("go");
  let runs = until_there(&go);
  let waits = async move |stage: Stage| {
    let said = succeeds(stage.uses("run_command", json!({"command": runs})).await);
    assert!(said.contains("You were let go"), "{said}");
    stage.hears().await;
  };
  office.cast.plays(CLAUDE, scene(waits));
  office
    .cast
    .plays_for(CLAUDE, "Background task 1", says("a", "It is over."));
  judges(&office, true, "All pass.");
  sets_goal(&room).await;
  let by = screen.begun().await;
  until(|| !room.tasks().watch().borrow().is_empty()).await;
  steers(&room, &by, "Leave the roof.").await;
  is(&room, State::WaitsForOthers).await;
  assert_eq!(office.cast.given().len(), 1);
  fs::write(&go, "").unwrap();
  let seen = screen.until(|what| matches!(what, What::Checked(_))).await;
  assert!(seen.iter().any(|(_, what)| matches!(what, What::Woken(_))), "{seen:?}");
  is(&room, State::Reached).await;
}

async fn left_running(number: &Path) -> String {
  let number = || fs::read_to_string(number).unwrap_or_default().trim().to_owned();
  until(|| !number().is_empty()).await;
  number()
}

#[tokio::test]
async fn goal_ends_what_the_command_of_its_check_has_left_running() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let go = waits(&office);
  sets_goal(&room).await;
  let number = office.path("number");
  let checks_with = format!("{}; exit 3", leaves_running(&number));
  does(&room, command(&checks_with)).await;
  let hears = scene(async move |stage: Stage| {
    assert!(stage.turn.prompt.contains("exit code 3"), "{}", stage.turn.prompt);
  });
  office.cast.plays(CLAUDE, hears);
  let _still_works = waits(&office);
  drop(go);
  let seen = screen.until(|what| matches!(what, What::Checked(_))).await;
  let [checked] = &checks(&seen)[..] else {
    panic!("{seen:?}")
  };
  assert!(matches!(checked.by, By::Command { code: 3, .. }), "{checked:?}");
  let left = left_running(&number).await;
  until(|| !is_running(&left)).await;
  assert!(room.tasks().watch().borrow().iter().all(|task| !task.background));
}

#[tokio::test]
async fn goal_ends_what_its_check_has_started_when_that_is_broken_off() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let _follows = follows(&room);
  let go = waits(&office);
  sets_goal(&room).await;
  let number = office.path("number");
  does(&room, command(&leaves_running(&number))).await;
  drop(go);
  let left = left_running(&number).await;
  does(&room, OfGoal::Pause).await;
  until(|| !is_running(&left)).await;
  is(&room, State::Paused).await;
  until(|| !room.works()).await;
  assert_eq!(goal(&room).last, None);
}

#[tokio::test]
async fn goal_lets_a_message_go_first_and_goes_on_with_whoever_answered_it() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let go = waits(&office);
  sets_goal(&room).await;
  does(&room, command(&until_there(&office.path("never")))).await;
  drop(go);
  is(&room, State::Checking).await;

  let (go, gone) = oneshot::channel::<()>();
  let answers = scene(async move |_: Stage| {
    let _ = gone.await;
  });
  office.cast.plays_for(CODEX, "Use the other parser.", answers);
  sends(&room, message("Use the other parser."), CODEX).await;
  is(&room, State::AtWork).await;
  does(&room, OfGoal::CheckWith(Check::ByModel)).await;
  let judge = says("j", r#"{"holds": false, "why": "Two tests fail."}"#);
  office.cast.plays_for(CODEX, ASKS_JUDGE, judge);
  let last = says("j", r#"{"holds": true, "why": "All pass."}"#);
  office.cast.plays_for(CODEX, ASKS_JUDGE, last);
  office.cast.plays_for(CODEX, STOOD, says("b", "Done."));
  drop(go);
  is(&room, State::Reached).await;
  let seen = screen
    .until(|what| matches!(what, What::Checked(checked) if checked.holds))
    .await;
  assert_eq!(checks(&seen).len(), 2, "the check that was broken off says nothing");
  let who: Vec<_> = office.cast.given().into_iter().map(|given| given.account).collect();
  assert_eq!(who, [CLAUDE, CODEX, CODEX, CODEX, CODEX]);
}

#[tokio::test]
async fn goal_pauses_with_stop_and_counts_only_the_time_that_it_was_at_work() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let _follows = follows(&room);
  let _go = waits(&office);
  sets_goal(&room).await;
  until(|| office.cast.given().len() == 1).await;
  office.clock.passes(18);
  in_time(room.stop()).await;
  is(&room, State::Paused).await;
  let worked = goal(&room).worked;
  assert_eq!((worked, goal(&room).since), (18 * 60_000, None));
  office.clock.passes(60);

  // Whoever has paused it is asked nothing by a message that is about something else.
  office.cast.plays_for(CLAUDE, "Hello.", says("a", "Hello."));
  sends(&room, message("Hello."), CLAUDE).await;
  until(|| !room.works()).await;
  assert_eq!(goal(&room).state, State::Paused);

  judges(&office, true, "All pass.");
  let go_on = OfGoal::GoOn(with(CLAUDE));
  does(&room, go_on).await;
  is(&room, State::Reached).await;
  assert_eq!(goal(&room).worked, worked);
}

#[tokio::test]
async fn goal_stops_at_the_limit_of_its_account() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let _follows = follows(&room);
  office.cast.plays(CLAUDE, says("a", "I begin."));
  let until = SystemTime::now() + Duration::from_secs(3600);
  let meets_its_limit: Scene = Box::new(move |_| {
    Box::pin(async move {
      Err(AgentError::AtLimit {
        agent: "Claude Code".into(),
        model: None,
        until: Some(until),
      })
    })
  });
  office.cast.plays(CLAUDE, meets_its_limit);
  sets_goal(&room).await;
  super::until(|| matches!(goal(&room).state, State::StandsStill(_))).await;
  let State::StandsStill(Why::AtLimit { account, until }) = goal(&room).state else {
    panic!("{:?}", goal(&room))
  };
  assert_eq!((account.as_str(), until.is_some()), (CLAUDE, true));
}

#[tokio::test]
async fn goal_says_that_a_plan_is_wanted_first() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  office.cast.plays(CLAUDE, says("a", "I have looked."));
  sends(&room, picked(Command::Plan, "/plan Skip blank lines"), CLAUDE).await;
  screen.done().await;
  let tries = scene(async move |stage: Stage| {
    let write = json!({"path": "a.txt", "content": "a"});
    refused(
      stage.uses("write_file", write).await,
      "the user wants to see a plan first",
    );
  });
  office.cast.plays(CLAUDE, tries);
  sets_goal(&room).await;
  is(&room, State::StandsStill(Why::WantsPlan)).await;
  assert_eq!(office.cast.given().len(), 2);
}

#[tokio::test]
async fn goal_goes_with_its_message_and_pauses_if_one_goes_back_to_later() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  office.cast.plays(CLAUDE, says("a", "Hello."));
  screen.say(&room, "Hello.", CLAUDE).await;
  judges(&office, true, "All pass.");
  idles(&office, CLAUDE);
  sets_goal(&room).await;
  is(&room, State::Reached).await;
  office.cast.plays(CLAUDE, says("a", "Gladly."));
  sends(&room, message("Thank you."), CLAUDE).await;
  let said = |text: &'static str| move |what: &What| *what == What::Said(text.into());
  let seen = screen.until(said("Thank you.")).await;
  let number = |text: &str| {
    let mut all = seen.iter();
    let found = all.find(|(_, what)| matches!(what, What::Said(said) if said.contains(text)));
    found.unwrap().0
  };
  let (begun, thanks) = (number(GOAL), number("Thank you."));
  until(|| !room.works()).await;
  in_time(room.go_back(thanks, HashSet::new())).await.unwrap();
  assert_eq!(goal(&room).state, State::Paused);
  in_time(room.go_back(begun, HashSet::new())).await.unwrap();
  assert_eq!(room.chat().goal(), None);
}

#[tokio::test]
async fn goals_of_several_chats_stand_side_by_side() {
  let office = Office::new(&[]).await;
  let one = office.room(Mode::Autopilot).await;
  let other = office.room(Mode::Autopilot).await;
  let _follow = [follows(&one), follows(&other)];
  let go = waits(&office);
  sets_goal(&one).await;
  until(|| office.cast.given().len() == 1).await;
  let _still_works = waits(&office);
  sends(&other, picked(Command::Goal, "/goal No warnings"), CLAUDE).await;
  until(|| office.cast.given().len() == 2).await;
  judges(&office, true, "All pass.");
  drop(go);
  is(&one, State::Reached).await;
  let still = goal(&other);
  assert_eq!((still.condition.as_str(), still.state), ("No warnings", State::AtWork));
}

#[tokio::test]
async fn goal_offers_the_commands_that_ran_in_the_chat_the_newest_first() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let runs = async |stage: Stage| {
    for command in ["echo one", "echo two", "echo one\necho three", "echo one"] {
      succeeds(stage.uses("run_command", json!({"command": command})).await);
    }
    let start = json!({"command": "echo four", "run_in_background": true});
    succeeds(stage.uses("run_command", start).await);
  };
  office.cast.plays(CLAUDE, scene(runs));
  screen.say(&room, "Run them.", CLAUDE).await;
  let ran = in_time(room.chat().commands_that_ran(&office.path("app")))
    .await
    .unwrap();
  assert_eq!(ran, ["echo one", "echo two"].map(Run::in_folder_of_chat));
}

#[tokio::test]
async fn goal_says_in_which_folder_a_command_ran_and_checks_there_only_if_that_one_is_chosen() {
  let office = Office::new(&[]).await;
  for folder in ["app/empty/below", "app/other"] {
    fs::create_dir_all(office.path(folder)).unwrap();
  }
  fs::write(office.path("app/empty/below/done.txt"), "").unwrap();
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let looks = is_there("done.txt");
  let whole = office.path("app").display().to_string();
  let runs = {
    let (looks, whole) = (looks.clone(), whole.clone());
    async move |stage: Stage| {
      for workdir in [
        ".",
        "./other/../empty/below/",
        &whole,
        &format!("{whole}/other"),
        "empty/below",
      ] {
        stage
          .uses("run_command", json!({"command": looks, "workdir": workdir}))
          .await;
      }
    }
  };
  office.cast.plays(CLAUDE, scene(runs));
  screen.say(&room, "Run them.", CLAUDE).await;
  let ran = in_time(room.chat().commands_that_ran(&office.path("app")))
    .await
    .unwrap();
  let folders: Vec<_> = ran.iter().map(|run| run.folder.as_deref()).collect();
  assert_eq!(folders, [Some("empty/below"), Some("other"), None]);

  let go = waits(&office);
  let (goes_on, go_on) = oneshot::channel::<()>();
  sets_goal(&room).await;
  does(&room, command(&looks)).await;
  let hears = scene(async move |stage: Stage| {
    assert!(
      !stage.turn.prompt.contains(" in `empty/below`"),
      "{}",
      stage.turn.prompt
    );
    let _ = go_on.await;
  });
  office.cast.plays(CLAUDE, hears);
  drop(go);
  let seen = screen.until(|what| matches!(what, What::Checked(_))).await;
  assert!(!checks(&seen)[0].holds, "typed, it runs in the folder of the chat");
  does(&room, OfGoal::CheckWith(Check::Command(ran[0].clone()))).await;
  drop(goes_on);
  is(&room, State::Reached).await;
  let last = goal(&room).last.unwrap();
  let By::Command { folder, .. } = &last.by else {
    panic!("{last:?}")
  };
  assert_eq!(folder.as_deref(), Some("empty/below"));
}

#[tokio::test]
async fn goal_is_not_checked_while_a_helper_works_in_the_background() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let _follows = follows(&room);
  let (go, gone) = oneshot::channel::<()>();
  let helps = scene(async move |stage: Stage| {
    let _ = gone.await;
    stage.step(Step::Text("It is the import.".into())).await;
  });
  office.cast.plays(CODEX, helps);
  let hands_out = scene(async |stage: Stage| {
    let order = json!({"agent": "Codex", "name": "import", "task": "Look at the import.", "background": true});
    succeeds(stage.uses("delegate", order).await);
  });
  office.cast.plays(CLAUDE, hands_out);
  office
    .cast
    .plays_for(CLAUDE, "It is the import.", says("a", "I have heard it."));
  judges(&office, true, "All pass.");
  sets_goal(&room).await;
  is(&room, State::WaitsForOthers).await;
  assert!(
    office
      .cast
      .given()
      .iter()
      .all(|given| !given.prompt.contains(ASKS_JUDGE))
  );
  drop(go);
  is(&room, State::Reached).await;
  assert_eq!(office.cast.given().len(), 4);
}

#[tokio::test]
async fn goal_is_kept_when_the_chat_is_summed_up() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let (go, gone) = oneshot::channel::<()>();
  let begins = scene(async move |stage: Stage| {
    stage.step(Step::Session("c1".into())).await;
    stage.step(Step::Text("I begin.".into())).await;
    let _ = gone.await;
  });
  office.cast.plays(CLAUDE, begins);
  sets_goal(&room).await;
  sends(&room, picked(Command::Compact, "/compact"), CLAUDE).await;
  office.cast.plays(CLAUDE, says("aside", "1. The import is read."));
  judges(&office, false, STOOD);
  office.cast.plays_for(CLAUDE, STOOD, says("c2", "Done."));
  judges(&office, true, "All pass.");
  drop(go);
  let seen = screen
    .until(|what| matches!(what, What::Checked(checked) if checked.holds))
    .await;
  let summed_up = |what: &What| matches!(what, What::Compacted(Compacted::Memory(_)));
  assert!(seen.iter().any(|(_, what)| summed_up(what)));
  is(&room, State::Reached).await;
}

#[tokio::test]
async fn goal_and_all_else_that_holds_is_as_before_after_a_memory_in_the_middle_of_a_turn() {
  let office = Office::new(&[("app/a.txt", "one\n"), ("other/b.txt", "b\n")]).await;
  let room = office.room(Mode::Write).await;
  let mut screen = Screen::of(&room);
  let _follows = follows(&room);
  let go = office.path("go");
  let write = |path: &str| json!({"path": office.path(path), "content": "c"});
  let (runs, first, second) = (until_there(&go), write("other/c.txt"), write("other/d.txt"));
  let begins = scene(async move |stage: Stage| {
    stage.step(Step::Session("c1".into())).await;
    let start = json!({"command": runs, "run_in_background": true});
    succeeds(stage.uses("run_command", start).await);
    succeeds(stage.uses("write_file", first).await);
    let hold = json!({"files": ["a.txt"], "reason": "I rewrite it."});
    succeeds(stage.uses("hold_file", hold).await);
    stage.is_full().await;
    panic!("it would do all of that again");
  });
  office.cast.plays(CLAUDE, begins);
  office.cast.plays(
    CLAUDE,
    says("aside", "## Where the work stands\nThe rest is to be done."),
  );
  let goes_on = scene(async move |stage: Stage| {
    stage.step(Step::Session("c2".into())).await;
    succeeds(stage.uses("write_file", second).await);
    stage.step(Step::Text("Done.".into())).await;
  });
  office.cast.plays(CLAUDE, goes_on);
  office
    .cast
    .plays_for(CLAUDE, "Background task 1", says("c3", "It is over."));
  judges(&office, true, "All pass.");
  sets_goal(&room).await;
  screen.allow(|_| false).await;
  screen.allow(|offer| matches!(offer, Offer::Folder(_))).await;
  // If the second one were asked for as well, this would not come.
  let seen = screen.until(|what| matches!(what, What::Ended(_))).await;
  assert_eq!(seen.last().unwrap().1, What::Ended(Ended::Done));
  let given = office.cast.given();
  let told = &given[2].prompt;
  for part in ["All tests pass", "- Task 1: `", "c.txt", "The rest is to be done."] {
    assert!(told.contains(part), "{part}: {told}");
  }

  is(&room, State::WaitsForOthers).await;
  let other = office.room(Mode::Write).await;
  let changes = scene(async |stage: Stage| {
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    let write = json!({"path": "a.txt", "content": "two"});
    refused(stage.uses("write_file", write).await, "I rewrite it.");
  });
  office.cast.plays(CODEX, changes);
  Screen::of(&other).say(&other, "Change it.", CODEX).await;

  fs::write(&go, "").unwrap();
  screen
    .until(|what| matches!(what, What::Checked(checked) if checked.holds))
    .await;
  is(&room, State::Reached).await;
}
