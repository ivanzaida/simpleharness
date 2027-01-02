use simpleharness_link::approval::Part;
use simpleharness_link::changes::{How, Returns, Stays};
use simpleharness_link::chat::Message;
use simpleharness_link::commands::Command;
use simpleharness_link::goal::State;
use simpleharness_link::helper::MOST_AT_WORK;
use simpleharness_link::scripts::{Allows, ScriptEnded, ScriptNews};
use tokio_util::task::AbortOnDropHandle;

use super::office::Given;
use super::scripts::{TIDY, allows, ends, script, starts, write};
use super::waking::goes_on_as_in_rooms;
use super::*;
use crate::support::repository::{commit, git};

const OF_PROJECT: &str = "made-up/Project.4711";
const FOR_ALL: &str = "made-up/Everywhere.0815";

fn both(text: &str) -> String {
  text.replace("{1}", OF_PROJECT).replace("{2}", FOR_ALL)
}

fn is_hidden(told: &str) {
  assert!(!told.contains("made-up"), "{told}");
}

fn has(told: &str, part: &str) {
  assert!(told.contains(part), "{part}\n\n{told}");
}

async fn knows_both(office: &Office) {
  for (name, value, project) in [
    ("HERE", OF_PROJECT, Some(office.project.clone())),
    ("ALL", FOR_ALL, None),
  ] {
    let secret = NewSecret {
      name: name.into(),
      value: Typed::new(value),
      purpose: String::new(),
      project,
    };
    office.change(Change::AddSecret(secret)).await;
  }
}

fn answers(text: &str) -> Scene {
  let text = both(text);
  scene(async move |stage: Stage| {
    stage.step(Step::Session("s".into())).await;
    stage.step(Step::Text(text)).await;
  })
}

async fn begins(office: &Office) -> (Arc<Room>, Screen, AbortOnDropHandle<()>) {
  let room = office.room(Mode::Autopilot).await;
  let screen = Screen::of(&room);
  let goes_on = goes_on_as_in_rooms(&room);
  (room, screen, goes_on)
}

fn given_to(office: &Office, account: &str) -> Vec<Given> {
  let given = office.cast.given().into_iter();
  given.filter(|given| given.account == account).collect()
}

#[tokio::test]
async fn no_secret_that_is_known_later_goes_to_an_agent_that_joins() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  office.cast.plays(CLAUDE, answers("I take {1}."));
  screen.say(&room, &both("Take {1} and {2}."), CLAUDE).await;
  knows_both(&office).await;
  office.cast.plays(CODEX, answers("Done."));
  let new = both("Now use {1} and {2}.");
  screen.say(&room, &new, CODEX).await;
  let prompt = office.cast.last().prompt;
  has(&prompt, "Take [hidden] and [hidden].");
  has(&prompt, "I take [hidden].");
  is_hidden(prompt.strip_suffix(&new).expect("the new message as it is"));
}

#[tokio::test]
async fn no_secret_goes_to_the_judge_of_a_goal() {
  let office = Office::new(&[]).await;
  knows_both(&office).await;
  let room = office.room(Mode::Autopilot).await;
  let chat = room.chat().clone();
  let follows = {
    let room = Arc::downgrade(&room);
    AbortOnDropHandle::new(tokio::spawn(async move {
      while chat.follows().await
        && let Some(room) = room.upgrade()
      {
        let given_up = CancellationToken::new();
        let _ = room.go_on(&given_up).await;
        room.checks_goal(&given_up).await;
      }
    }))
  };
  for (holds, why) in [(false, "{1} is not used yet."), (true, "{1} is used.")] {
    let why = both(why);
    let judge = scene(async move |stage: Stage| {
      succeeds(stage.uses("judge", json!({"holds": holds, "why": why})).await);
    });
    office.cast.plays_for(CLAUDE, "Is the goal reached?", judge);
  }
  for round in 0..2 {
    let works = scene(async move |stage: Stage| {
      let write = json!({"path": format!("{round}.txt"), "content": FOR_ALL});
      succeeds(stage.uses("write_file", write).await);
      stage.step(Step::Text(both("I have used {2}."))).await;
    });
    office.cast.plays(CLAUDE, works);
  }
  let goal = Message {
    command: Some(Command::Goal),
    ..message(&both("/goal Everything uses {1}"))
  };
  let (with, given_up) = (with(CLAUDE), CancellationToken::new());
  in_time(room.say(goal, &with, None, &given_up)).await.unwrap();
  until(|| room.chat().goal().is_some_and(|goal| goal.state == State::Reached)).await;
  let given = given_to(&office, CLAUDE);
  let judged: Vec<_> = given
    .iter()
    .filter(|given| given.prompt.contains("Is the goal reached?"))
    .collect();
  assert_eq!(judged.len(), 2);
  for judged in &judged {
    is_hidden(&judged.prompt);
    has(&judged.prompt, "Everything uses [hidden]");
    has(&judged.prompt, "I have used [hidden].");
  }
  has(
    &judged[1].prompt,
    "The last time you said that this was missing:\n\n[hidden] is not used yet.",
  );
  // The first is what the person has written to the agent.
  let goes_on = &given[2].prompt;
  has(goes_on, "[hidden] is not used yet.");
  is_hidden(goes_on);
  let last = room.chat().goal().and_then(|goal| goal.last).expect("a last check");
  assert_eq!(last.said, "[hidden] is used.");
  drop(follows);
}

#[tokio::test]
async fn no_secret_goes_to_a_helper_or_back_from_it() {
  let office = Office::new(&[]).await;
  knows_both(&office).await;
  let (room, mut screen, _goes_on) = begins(&office).await;
  let asks = scene(async |stage: Stage| {
    let question = json!({"message": both("Is it {2}?")});
    let answer = succeeds(stage.uses("send_message", question).await);
    has(&answer, "It is [hidden].");
    is_hidden(&answer);
    stage.step(Step::Text("I have used made-up/".into())).await;
    stage.step(Step::Text("Project.4711.".into())).await;
  });
  office.cast.plays(CODEX, asks);
  let gives = scene(async |stage: Stage| {
    let order = json!({"agent": "Codex", "task": both("{1} is to be used.")});
    let asked = succeeds(stage.uses("delegate", order).await);
    has(&asked, "Is it [hidden]?");
    is_hidden(&asked);
    let answer = json!({"helper": 1, "message": both("It is {2}.")});
    let said = succeeds(stage.uses("send_message", answer).await);
    has(&said, "I have used [hidden].");
    is_hidden(&said);
    let list = succeeds(stage.uses("helpers", json!({})).await);
    has(&list, "[hidden] is to be used");
    is_hidden(&list);
  });
  office.cast.plays(CLAUDE, gives);
  screen.say(&room, "Use it.", CLAUDE).await;
  let prompt = &given_to(&office, CODEX)[0].prompt;
  has(prompt, "[hidden] is to be used.");
  is_hidden(prompt);
}

#[tokio::test]
async fn no_secret_goes_to_a_helper_at_work_or_comes_from_one_in_the_background() {
  let office = Office::new(&[]).await;
  knows_both(&office).await;
  let (room, mut screen, _goes_on) = begins(&office).await;
  let written = CancellationToken::new();
  let reads = written.clone();
  let works = scene(async move |stage: Stage| {
    reads.cancelled().await;
    succeeds(stage.uses("list_files", json!({})).await);
    let heard = stage.hears().await;
    assert_eq!(heard.len(), 1);
    has(&heard[0].text, "Take [hidden] as well.");
    is_hidden(&heard[0].text);
    stage.step(Step::Text(both("I have used {1}."))).await;
  });
  office.cast.plays(CODEX, works);
  let gives = scene(async move |stage: Stage| {
    let order = json!({"agent": "Codex", "name": "use", "task": "Use it.", "background": true});
    succeeds(stage.uses("delegate", order).await);
    let more = json!({"helper": 1, "message": both("Take {2} as well.")});
    succeeds(stage.uses("send_message", more).await);
    written.cancel();
  });
  office.cast.plays(CLAUDE, gives);
  office.cast.plays(CLAUDE, answers("Good."));
  screen.say(&room, "Use it.", CLAUDE).await;
  until(|| given_to(&office, CLAUDE).len() == 2).await;
  let prompt = &given_to(&office, CLAUDE)[1].prompt;
  has(prompt, "I have used [hidden].");
  is_hidden(prompt);
  until(|| !room.works()).await;
}

#[tokio::test]
async fn no_secret_goes_to_a_helper_that_is_told_its_past_again() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office).await;
  let breaks: Scene = Box::new(|stage: Stage| {
    Box::pin(async move {
      stage.step(Step::Text(both("I begin with {1}."))).await;
      let write = json!({"path": "a.txt", "content": FOR_ALL});
      succeeds(stage.uses("write_file", write).await);
      stage.step(Step::Text("I go on with made-up/Every".into())).await;
      stage.step(Step::Text("where.0815.".into())).await;
      Err(simpleharness_core::agent::AgentError::Failed(
        simpleharness_link::told::Told::said("The connection broke."),
      ))
    })
  });
  office.cast.plays(CODEX, breaks);
  let gives = scene(async |stage: Stage| {
    let order = json!({"agent": "Codex", "name": "use", "task": both("Use {1} and {2}.")});
    assert!(stage.uses("delegate", order).await.failed);
  });
  office.cast.plays(CLAUDE, gives);
  screen.say(&room, "Use it.", CLAUDE).await;
  until(|| !room.works()).await;
  knows_both(&office).await;
  office.cast.plays(CODEX, answers("It is used."));
  office.cast.plays(CLAUDE, answers("Good."));
  let given_up = CancellationToken::new();
  room.go_on_helper(1, None, &given_up).await.unwrap();
  until(|| given_to(&office, CODEX).len() == 2).await;
  let prompt = &given_to(&office, CODEX)[1].prompt;
  has(prompt, "Use [hidden] and [hidden].");
  has(prompt, "I go on with [hidden].");
  is_hidden(prompt);
  assert!(
    !prompt.contains("Everywhere") && !prompt.contains("where.0815"),
    "{prompt}"
  );
  until(|| !room.works()).await;
}

fn breaks() -> Scene {
  Box::new(|_| {
    Box::pin(async {
      Err(simpleharness_core::agent::AgentError::Failed(
        simpleharness_link::told::Told::said("The connection broke."),
      ))
    })
  })
}

#[tokio::test]
async fn no_secret_goes_to_another_agent_that_tries_a_message_again() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let has_ended = |what: &What| matches!(what, What::Ended(_));
  let said = both("Take {1} and {2}.");
  let given_up = CancellationToken::new();
  office.cast.plays(CLAUDE, breaks());
  room.say(message(&said), &with(CLAUDE), None, &given_up).await.unwrap();
  screen.until(has_ended).await;
  knows_both(&office).await;

  office.cast.plays(CODEX, breaks());
  room.try_again(&with(CODEX), &given_up).await.unwrap();
  screen.until(has_ended).await;
  let prompt = office.cast.last().prompt;
  has(&prompt, "Take [hidden] and [hidden].");
  is_hidden(&prompt);

  office.cast.plays(CLAUDE, answers("Done."));
  room.try_again(&with(CLAUDE), &given_up).await.unwrap();
  screen.done().await;
  has(&office.cast.last().prompt, &said);
}

#[tokio::test]
async fn no_secret_is_in_the_list_of_planned_messages_also_where_it_is_cut() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let plans = scene(async |stage: Stage| {
    for message in [both("Look at {1}."), format!("{}{FOR_ALL}", "a".repeat(190))] {
      let plan = json!({"action": "plan", "at": "09:00", "message": message});
      succeeds(stage.uses("schedule", plan).await);
    }
  });
  office.cast.plays(CLAUDE, plans);
  screen.say(&room, "Plan it.", CLAUDE).await;
  knows_both(&office).await;
  let lists = scene(async |stage: Stage| {
    let list = succeeds(stage.uses("schedule", json!({"action": "list"})).await);
    has(&list, "Look at [hidden].");
    has(&list, "aaa[hidden]");
    is_hidden(&list);
  });
  office.cast.plays(CODEX, lists);
  screen.say(&room, "What is planned?", CODEX).await;
}

#[tokio::test]
async fn no_secret_is_told_when_there_is_no_helper_to_stop() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office).await;
  office.cast.plays(CODEX, answers("Done."));
  office.cast.plays(CODEX, answers("Done."));
  let gives = scene(async |stage: Stage| {
    for task in ["{1} is to be used.", "{2} as well."] {
      let order = json!({"agent": "Codex", "task": both(task)});
      succeeds(stage.uses("delegate", order).await);
    }
  });
  office.cast.plays(CLAUDE, gives);
  screen.say(&room, "Use it.", CLAUDE).await;
  knows_both(&office).await;
  let stops = scene(async |stage: Stage| {
    for (helper, says) in [(1, "does not work"), (9, "There is no helper 9")] {
      let answer = stage.uses("helpers", json!({"stop": helper})).await;
      assert!(answer.failed, "{}", answer.text);
      has(&answer.text, says);
      has(&answer.text, "`[hidden] is to be used");
      has(&answer.text, "`[hidden] as well");
      is_hidden(&answer.text);
    }
  });
  office.cast.plays(CLAUDE, stops);
  screen.say(&room, "Stop them.", CLAUDE).await;
}

#[tokio::test]
async fn no_secret_that_is_added_while_a_helper_waits_for_its_place_goes_to_it() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office).await;
  office.cast.plays(CODEX, breaks());
  let go = CancellationToken::new();
  for _ in 0..MOST_AT_WORK {
    let go = go.clone();
    let works = scene(async move |stage: Stage| {
      go.cancelled().await;
      stage.step(Step::Text("Done.".into())).await;
    });
    office.cast.plays_for(CODEX, "Keep a place.", works);
  }
  let gives = scene(async |stage: Stage| {
    let first = json!({"agent": "Codex", "name": "first", "task": both("Begin with {1}.")});
    assert!(stage.uses("delegate", first).await.failed);
    for _ in 0..MOST_AT_WORK {
      let keeps = json!({"agent": "Codex", "task": "Keep a place.", "background": true});
      succeeds(stage.uses("delegate", keeps).await);
    }
    let new = json!({"agent": "Codex", "name": "new", "task": both("Now {1} and {2}."), "background": true});
    let again = json!({"agent": "Codex", "helper": 1, "task": both("Once more, with {2}."), "background": true});
    for waits in [new, again] {
      has(&succeeds(stage.uses("delegate", waits).await), "waits");
    }
  });
  office.cast.plays(CLAUDE, gives);
  screen.say(&room, "Use it.", CLAUDE).await;
  knows_both(&office).await;
  let before = 1 + MOST_AT_WORK;
  until(|| given_to(&office, CODEX).len() == before).await;
  for _ in 0..2 {
    office.cast.plays(CODEX, answers("Done."));
  }
  for _ in 0..=before {
    office.cast.plays(CLAUDE, answers("Good."));
  }
  go.cancel();
  until(|| given_to(&office, CODEX).len() == before + 2).await;
  let given = given_to(&office, CODEX);
  let told = |part: &str| {
    let found = given[before..].iter().find(|given| given.prompt.contains(part));
    let prompt = &found.unwrap_or_else(|| panic!("{part}: {given:?}")).prompt;
    is_hidden(prompt);
    prompt.clone()
  };
  told("Now [hidden] and [hidden].");
  has(&told("Once more, with [hidden]."), "Begin with [hidden].");
  until(|| !room.works()).await;
}

#[tokio::test]
async fn no_secret_that_is_added_while_a_helper_waits_names_its_worktree() {
  const CREDENTIAL: &str = "0123abcd4567ef";
  let office = Office::new(&[]).await;
  let app = office.path("app");
  git(&app, &["init", "--quiet", "--initial-branch=main"]);
  commit(&app, &[("a.txt", "one\n")]);
  let (room, mut screen, _goes_on) = begins(&office).await;
  let go = CancellationToken::new();
  for _ in 0..MOST_AT_WORK {
    let go = go.clone();
    let works = scene(async move |stage: Stage| {
      go.cancelled().await;
      stage.step(Step::Text("Done.".into())).await;
    });
    office.cast.plays_for(CODEX, "Keep a place.", works);
  }
  let cut = format!("{}-{CREDENTIAL}-is-to-go", "w".repeat(30));
  let tasks = [
    format!("Remove {CREDENTIAL} from a.txt"),
    cut.clone(),
    format!("x{cut}"),
  ];
  let gives = scene(async move |stage: Stage| {
    for _ in 0..MOST_AT_WORK {
      let keeps = json!({"agent": "Codex", "task": "Keep a place.", "background": true});
      succeeds(stage.uses("delegate", keeps).await);
    }
    for task in tasks {
      let waits = json!({"agent": "Codex", "task": task, "background": true, "worktree": true});
      has(&succeeds(stage.uses("delegate", waits).await), "waits");
    }
    succeeds(stage.uses("helpers", json!({"stop": MOST_AT_WORK + 3})).await);
  });
  office.cast.plays(CLAUDE, gives);
  screen.say(&room, "Clean up.", CLAUDE).await;
  until(|| given_to(&office, CODEX).len() == MOST_AT_WORK).await;
  let secret = NewSecret {
    name: "ALL".into(),
    value: Typed::new(CREDENTIAL),
    purpose: String::new(),
    project: None,
  };
  office.change(Change::AddSecret(secret)).await;
  for _ in 0..3 {
    office.cast.plays(CODEX, answers("Done."));
  }
  for _ in 0..MOST_AT_WORK + 3 {
    office.cast.plays_for(CLAUDE, "Helper", answers("Good."));
  }
  go.cancel();
  until(|| given_to(&office, CODEX).len() == MOST_AT_WORK + 2).await;
  until(|| !room.works()).await;
  let goes_on = scene(async |stage: Stage| {
    let on = json!({"agent": "Codex", "helper": MOST_AT_WORK + 3, "task": "Go on."});
    succeeds(stage.uses("delegate", on).await);
  });
  office.cast.plays_for(CLAUDE, "Let the last one go on.", goes_on);
  let again = message("Let the last one go on.");
  room
    .say(again, &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  until(|| given_to(&office, CODEX).len() == MOST_AT_WORK + 3).await;
  until(|| !room.works()).await;
  let given = given_to(&office, CODEX);
  let names = given[MOST_AT_WORK..].iter().map(|given| {
    let name = given.workspace.file_name().unwrap().to_string_lossy().into_owned();
    has(&given.instructions, &name);
    for told in [&given.instructions, &given.prompt, &*given.workspace.to_string_lossy()] {
      assert!(!told.contains("0123"), "{told}");
    }
    name
  });
  let names: std::collections::BTreeSet<_> = names.collect();
  let cut = format!("{}-hidden", "w".repeat(30));
  let last = format!("helper-{}", MOST_AT_WORK + 3);
  assert_eq!(names, ["remove-hidden-from-a-txt".to_owned(), cut, last].into());
}

fn in_pieces(text: &str, piece: impl Fn(String) -> Step) -> Vec<Step> {
  let letters: Vec<_> = both(text).chars().collect();
  letters.chunks(5).map(|part| piece(part.iter().collect())).collect()
}

async fn is_nowhere_saved(office: &Office, room: &Room) {
  room.chat().all_saved().await;
  for file in ["a.db", "a.db-wal"] {
    let bytes = std::fs::read(office.path(file)).unwrap_or_default();
    assert!(!String::from_utf8_lossy(&bytes).contains("made-up"), "{file}");
  }
  is_hidden(&format!("{:?}", office.log(room.chat().id())));
}

#[tokio::test]
async fn no_secret_that_an_agent_or_its_helper_writes_is_shown_or_saved() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office).await;
  let helps = scene(async |stage: Stage| {
    for step in in_pieces("The helper took {2}.", Step::Text) {
      stage.step(step).await;
    }
    let write = json!({"path": "its.ini", "content": both("key={2}")});
    succeeds(stage.uses("write_file", write).await);
  });
  office.cast.plays(CODEX, helps);
  knows_both(&office).await;
  let works = scene(async |stage: Stage| {
    for step in in_pieces("I think of {1}.", Step::Thought) {
      stage.step(step).await;
    }
    for step in in_pieces("I take {1} and {2}.", Step::Text) {
      stage.step(step).await;
    }
    let order = json!({"agent": "Codex", "name": FOR_ALL, "task": both("{1} is to be used.")});
    succeeds(stage.uses("delegate", order).await);
    let write = json!({"path": "own.ini", "content": both("key={1}")});
    succeeds(stage.uses("write_file", write).await);
  });
  office.cast.plays(CLAUDE, works);
  let seen = screen.say(&room, "Use it.", CLAUDE).await;
  is_hidden(&format!("{seen:?}"));
  let (mut text, mut thought, mut task, mut of_helper) = Default::default();
  for what in &seen {
    let (into, said): (&mut String, _) = match what {
      What::Step(Step::Text(said)) => (&mut text, said),
      What::Step(Step::Thought(said)) => (&mut thought, said),
      What::Helped(Helped {
        what: HelperNews::Begun { task: said, .. },
        ..
      }) => (&mut task, said),
      What::Helped(Helped {
        what: HelperNews::Step(Step::Text(said)),
        ..
      }) => (&mut of_helper, said),
      _ => continue,
    };
    into.push_str(said);
  }
  assert_eq!(text, "I take [hidden] and [hidden].");
  assert_eq!(thought, "I think of [hidden].");
  assert_eq!(task, "[hidden] is to be used.");
  assert_eq!(of_helper, "The helper took [hidden].");
  has(&given_to(&office, CODEX)[0].prompt, "[hidden] is to be used.");
  is_nowhere_saved(&office, &room).await;
  let edited = room.chat().changed_files().borrow().clone();
  assert_eq!(edited.len(), 2, "{edited:?}");
  for file in edited.iter() {
    let shown = room.chat().file_change(&file.path).await.unwrap().expect("a change");
    assert!(matches!(shown.after, Some(Part::LeftOut { .. })), "{shown:?}");
  }
}

#[tokio::test]
async fn no_secret_is_in_a_question_of_an_agent_and_its_answer_still_fits() {
  let office = Office::new(&[]).await;
  knows_both(&office).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let asks = scene(async |stage: Stage| {
    let options = json!([{"label": both("Take {1}")}, {"label": "Neither"}, {"label": both("Take {2}")}]);
    let question = json!({"question": both("Is it {2}?"), "options": options, "multi_select": true});
    let answer = succeeds(stage.uses("ask_user", json!({"questions": [question]})).await);
    has(&answer, r#""Take [hidden]", "Take [hidden] (2)""#);
  });
  office.cast.plays(CLAUDE, asks);
  room
    .say(message("Ask me."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let (number, Question::Choices(choices)) = screen.asked().await else {
    panic!("no choices")
  };
  assert_eq!(choices[0].question, "Is it [hidden]?");
  let labels: Vec<_> = choices[0].options.iter().map(|option| option.label.clone()).collect();
  assert_eq!(labels, ["Take [hidden]", "Neither", "Take [hidden] (2)"]);
  let picked = Picked {
    labels: vec![labels[0].clone(), labels[2].clone()],
    ..Picked::default()
  };
  room.answer(number, Reply::Picked(vec![picked])).await.unwrap();
  screen.done().await;
  is_nowhere_saved(&office, &room).await;
}

fn says_with_thoughts(thought: &str, text: &str) -> Say {
  let said = |delta: Value, finish: Value| {
    let line = json!({"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
    format!("data: {line}\n\n").into_bytes()
  };
  Say::Raw {
    status: 200,
    headers: vec![("content-type", "text/event-stream".into())],
    pieces: vec![
      said(json!({"reasoning_content": both(thought)}), Value::Null),
      said(json!({"content": both(text)}), json!("stop")),
      b"data: [DONE]\n\n".to_vec(),
    ],
  }
}

#[tokio::test]
async fn no_secret_is_saved_in_the_session_of_an_agent_that_is_an_api() {
  let breaks_off = CancellationToken::new();
  let config = |key: &str, size: u32| format!("key={key}\nsize={size}\n");
  let whole = json!({"path": "app.ini", "content": config("[hidden]", 2)});
  let model = Model::start([
    Say::call("read_file", json!({"path": FOR_ALL})),
    Say::call("read_file", json!({"path": "app.ini"})),
    says_with_thoughts("I think of {1}.", "I have read {1}."),
    Say::call("write_file", whole),
    Say::text("It is refused."),
    Say::call("edit_file", edit("app.ini", "size=1", "size=3")),
    Say::text("It is changed."),
    Say::half("Now made-up/Everywhere", &breaks_off),
    Say::text("Done."),
  ])
  .await;
  let files = [("app/app.ini", &*config(OF_PROJECT, 1))];
  let office = Office::with(Arc::new(OfSettings), Cast::default(), &files).await;
  knows_both(&office).await;
  let account = NewAccount {
    name: "Main".into(),
    agent: AgentKind::Api {
      name: "Local".into(),
      address: model.url.parse().unwrap(),
      images: false,
    },
    key: Some(Typed::new("a-key")),
    model: Some("small".into()),
    effort: None,
  };
  let account = office.parts.settings.change(Change::AddAccount(account)).await;
  let account = account.unwrap().unwrap();
  let (room, mut screen, _goes_on) = begins(&office).await;
  screen.say(&room, "Use it.", &account).await;
  is_nowhere_saved(&office, &room).await;
  let now = || std::fs::read_to_string(office.path("app/app.ini")).unwrap();
  let seen = format!("{:?}", screen.say(&room, "Make it larger.", &account).await);
  has(&seen, "The file has a secret of the user in it");
  assert_eq!(now(), config(OF_PROJECT, 1));
  screen.say(&room, "Change only the size.", &account).await;
  assert_eq!(now(), config(OF_PROJECT, 3));
  is_nowhere_saved(&office, &room).await;

  room
    .say(message("Go on."), &with(&account), None, &CancellationToken::new())
    .await
    .unwrap();
  screen.until(|what| matches!(what, What::Step(Step::Text(_)))).await;
  breaks_off.cancel();
  screen.until(|what| matches!(what, What::Ended(_))).await;
  is_nowhere_saved(&office, &room).await;
  screen.say(&room, "Once more.", &account).await;
  let asked = model.asked();
  let told = asked.last().unwrap().body["messages"].to_string();
  is_hidden(&told);
  for part in ["I have read [hidden].", "I think of [hidden].", "Now [hidden]"] {
    has(&told, part);
  }
}

#[tokio::test]
async fn secrets_that_could_not_be_read_are_hidden_as_soon_as_they_can() {
  let office = Office::new(&[]).await;
  knows_both(&office).await;
  office.keys.lock(true);
  let (room, mut screen, _goes_on) = begins(&office).await;
  let keys = office.keys.clone();
  let seen_hidden = CancellationToken::new();
  let is_hidden_again = seen_hidden.clone();
  let uses = scene(async move |stage: Stage| {
    stage.step(Step::Text(both("First {1}."))).await;
    keys.lock(false);
    let run = json!({"command": "echo done", "secrets": ["HERE"]});
    succeeds(stage.uses("run_command", run).await);
    keys.lock(true);
    stage.step(Step::Text(both("Second {1}."))).await;
    keys.lock(false);
    while !is_hidden_again.is_cancelled() {
      stage.step(Step::Text(both("Third {2}."))).await;
      tokio::time::sleep(Duration::from_millis(10)).await;
    }
  });
  office.cast.plays(CLAUDE, uses);
  room
    .say(message("Use it."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  screen.allow(|_| true).await;
  let second = screen
    .until(|what| matches!(what, What::Step(Step::Text(text)) if text.contains("Second")))
    .await;
  has(&format!("{second:?}"), "Second [hidden].");
  let third = screen.until(|what| matches!(what, What::Step(Step::Text(text)) if text.contains("Third [hidden].")));
  in_time(third).await;
  seen_hidden.cancel();
  screen.done().await;
}

#[tokio::test]
async fn no_secret_typed_after_a_command_is_shown_or_saved_and_the_command_gets_it() {
  let office = Office::new(&[]).await;
  knows_both(&office).await;
  let body = "await project.write('out.txt', args.text); await store.set('said', args.text); return args.text;";
  write(&office, "tidy", &script(TIDY, body));
  office.keys.lock(true);
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let refusal = starts(&office, &room, &both("/tidy {1}")).await.unwrap_err();
  has(&refusal.told.sentence, "it is locked");
  assert_eq!(room.chat().newest(), 0);
  office.keys.lock(false);

  starts(&office, &room, &both("/tidy {1} and {2}")).await.unwrap();
  let seen = screen.until(|what| matches!(what, What::Runs { .. })).await;
  let Some((run, What::Runs { text, .. })) = seen.last() else {
    panic!("{seen:?}")
  };
  let shown = "/tidy [hidden] and [hidden]";
  assert_eq!(text, shown);
  allows(&room, &mut screen, Allows::Once).await;
  let (told, how) = ends(&mut screen).await;
  assert_eq!((told, how), (vec!["[hidden] and [hidden]".into()], ScriptEnded::Done));
  let written = std::fs::read_to_string(office.path("app/out.txt")).unwrap();
  assert_eq!(written, both("{1} and {2}"));
  let listed = office.parts.chats.listed(room.chat().id()).await.unwrap();
  assert_eq!(listed.title, shown);
  is_nowhere_saved(&office, &room).await;

  let (back, _) = room.go_back(*run, Default::default()).await.unwrap();
  assert_eq!(back.text, shown);
  let before = room.chat().newest();
  let refusal = starts(&office, &room, &back.text).await.unwrap_err();
  assert_eq!(refusal.told.key, "script.value_missing");
  assert_eq!(room.chat().newest(), before);
}

#[tokio::test]
async fn no_secret_that_a_command_has_made_a_number_of_is_kept_for_another_chat() {
  let office = Office::new(&[]).await;
  for (name, value) in [("PIN", "471108"), ("ZEROS", "00815123")] {
    let secret = NewSecret {
      name: name.into(),
      value: Typed::new(value),
      purpose: String::new(),
      project: None,
    };
    office.change(Change::AddSecret(secret)).await;
  }
  let body = "if (args.text) await store.set('last', [...args.words.map(Number), 471109]);
    return JSON.stringify(await store.get('last'));";
  write(&office, "tidy", &script("", body));
  for text in ["/tidy 471108 00815123", "/tidy"] {
    let room = office.room(Mode::Autopilot).await;
    let mut screen = Screen::of(&room);
    starts(&office, &room, text).await.unwrap();
    allows(&room, &mut screen, Allows::Once).await;
    let (told, how) = ends(&mut screen).await;
    assert_eq!(how, ScriptEnded::Done);
    assert_eq!(told, [r#"["[hidden]","[hidden]",471109]"#], "{text}");
  }
}

#[tokio::test]
async fn no_secret_that_no_command_has_had_is_in_the_list_of_tasks_or_in_what_a_command_shows() {
  let keys = both("one {1}\ntwo {2}\n");
  let office = Office::new(&[("app/keys.txt", &keys)]).await;
  let of_agent = scene(async |stage: Stage| {
    let run = json!({
      "command": both("echo \"{1}\"; echo \"{2}\""),
      "description": both("Prints {1}"),
      "run_in_background": true,
    });
    succeeds(stage.uses("run_command", run).await);
  });
  office.cast.plays(CLAUDE, of_agent);
  let program = here("cmd", "sh");
  let given = here("['/c', 'rem', keys]", "['-c', ':', keys]");
  let body = format!(
    "show('made' + '-up/Project.4711');
    const keys = (await project.read('keys.txt')).trim();
    show(keys);
    show({{ markdown: keys }});
    await project.run('{program}', {given});
    await store.set('keys', keys);
    show(await store.get('keys'));
    throw new Error(keys);"
  );
  let uses = format!("project: {{ read: ['keys.txt'], run: ['{program}'] }}");
  write(&office, "tidy", &script(&uses, &body));
  let (room, mut screen, _goes_on) = begins(&office).await;
  // Only now, so that the command is the first to look for them.
  knows_both(&office).await;
  starts(&office, &room, "/tidy").await.unwrap();
  allows(&room, &mut screen, Allows::Once).await;
  let seen = screen
    .until(|what| {
      matches!(
        what,
        What::OfScript {
          what: ScriptNews::Ended(_),
          ..
        }
      )
    })
    .await;
  let seen = format!("{seen:?}");
  is_hidden(&seen);
  has(&seen, "Shows(\"[hidden]\")");
  has(&seen, "one [hidden]\\ntwo [hidden]");

  screen.say(&room, "Run it.", CLAUDE).await;
  let tasks = room.tasks().watch().borrow().clone();
  assert_eq!(tasks.len(), 2, "{tasks:?}");
  is_hidden(&format!("{tasks:?}"));
  has(&tasks[1].command, "echo \"[hidden]\"; echo \"[hidden]\"");
  assert_eq!(tasks[1].description.as_deref(), Some("Prints [hidden]"));
  let (mut printed, mut from) = (String::new(), 0);
  loop {
    let piece = in_time(room.tasks().output(tasks[1].id, from)).await.expect("a task");
    printed.push_str(&piece.text);
    from = piece.next;
    if piece.over {
      break;
    }
  }
  assert_eq!(printed.split_whitespace().collect::<Vec<_>>(), ["[hidden]"; 2]);
  is_nowhere_saved(&office, &room).await;
}

#[tokio::test]
async fn no_secret_is_in_the_name_of_a_file_that_an_agent_makes_or_that_the_chat_keeps() {
  let (edited, moved) = (both("{1}.txt"), both("{2}.txt"));
  let files = [
    (&*format!("app/{edited}"), "one\n"),
    (&*format!("app/{moved}"), "here\n"),
    ("app/own.txt", "one\n"),
  ];
  let office = Office::new(&files).await;
  knows_both(&office).await;
  let (room, mut screen, _goes_on) = begins(&office).await;
  let (of_edited, of_moved) = (edited.clone(), moved.clone());
  let works = scene(async move |stage: Stage| {
    for path in [&*of_edited, &*of_moved, "own.txt"] {
      succeeds(stage.uses("read_file", json!({"path": path})).await);
    }
    let named = "The name of the file has a secret of the user in it";
    let write = json!({"path": both("new/{1}.md"), "content": "a"});
    refused(stage.uses("write_file", write).await, named);
    let patch = |lines: String| json!({"patch": format!("*** Begin Patch\n{lines}\n*** End Patch")});
    let to_secret = patch(both("*** Update File: own.txt\n*** Move to: {2}.md\n@@\n-one\n+two"));
    refused(stage.uses("apply_patch", to_secret).await, named);
    let over_one = patch(format!(
      "*** Update File: own.txt\n*** Move to: {of_moved}\n@@\n-one\n+two"
    ));
    refused(stage.uses("apply_patch", over_one).await, named);

    succeeds(stage.uses("edit_file", edit(&of_edited, "one", "two")).await);
    succeeds(stage.uses("edit_file", edit("own.txt", "one", "two")).await);
    let away = patch(format!(
      "*** Update File: {of_moved}\n*** Move to: moved.txt\n@@\n-here\n+there"
    ));
    succeeds(stage.uses("apply_patch", away).await);
    let as_covered = json!({"path": "[hidden].txt", "content": "a"});
    refused(
      stage.uses("write_file", as_covered).await,
      "The chat shows another file by this name",
    );
  });
  office.cast.plays(CLAUDE, works);
  room
    .say(message("Use it."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let seen = screen.until(|what| matches!(what, What::Ended(_))).await;
  is_hidden(&format!("{seen:?}"));
  let said = seen.iter().find(|(_, what)| matches!(what, What::Said(_))).unwrap().0;
  let on_disk = |path: &str| std::fs::read_to_string(office.path(&format!("app/{path}"))).ok();
  assert!(!office.path("app/new").exists());
  assert_eq!(on_disk(&both("{2}.md")), None);

  room.chat().refresh_changes();
  let changed = room.chat().changed_files().borrow().clone();
  let changed: Vec<_> = changed
    .iter()
    .map(|file| (&*file.path, file.from.as_deref(), file.how))
    .collect();
  let expected = [
    ("[hidden].txt", None, How::Changed),
    ("own.txt", None, How::Changed),
    ("moved.txt", Some("[hidden].txt (2)"), How::Changed),
  ];
  assert_eq!(changed, expected);
  is_nowhere_saved(&office, &room).await;

  let all = changed.iter().map(|(path, ..)| (*path).to_owned()).collect();
  let (_, stay) = room.go_back(said, all).await.unwrap();
  let stay: Vec<_> = stay.iter().map(|file| (&*file.path, &file.what)).collect();
  let why = &Returns::Stays(Stays::MayHoldKeys);
  assert_eq!(stay, [("[hidden].txt", why), ("moved.txt", why)]);
  let now = [&*edited, &*moved, "moved.txt", "own.txt"].map(on_disk);
  let expected = [Some("two\n"), None, Some("there\n"), Some("one\n")];
  assert_eq!(now.each_ref().map(Option::as_deref), expected);
  is_nowhere_saved(&office, &room).await;
}

#[tokio::test]
async fn no_secret_in_the_name_of_a_file_is_kept_in_any_spelling_or_taken_for_another_after_a_start() {
  const IN_FOLDERS: &str = if cfg!(windows) { "alpha\\beta99" } else { "alpha/beta99" };
  let named = format!("{}.txt", IN_FOLDERS.replace('\\', "/"));
  let office = Office::new(&[]).await;
  let app = office.path("app");
  git(&app, &["init", "--quiet", "--initial-branch=main"]);
  commit(&app, &[(&named, "one\n")]);
  let secret = NewSecret {
    name: "FOLDERS".into(),
    value: Typed::new(IN_FOLDERS),
    purpose: String::new(),
    project: None,
  };
  office.change(Change::AddSecret(secret)).await;
  let edits = |from: &'static str, to: &'static str| {
    let named = named.clone();
    scene(async move |stage: Stage| {
      let new = json!({"path": named.replace("99", "99-new"), "content": "a"});
      refused(stage.uses("write_file", new).await, "The name of the file has a secret");
      succeeds(stage.uses("read_file", json!({"path": named})).await);
      succeeds(stage.uses("edit_file", edit(&named, from, to)).await);
      if from == "one" {
        let order = json!({"agent": "Codex", "task": "Change it as well.", "worktree": true});
        succeeds(stage.uses("delegate", order).await);
      }
    })
  };
  let of_helper = named.clone();
  let helps = scene(async move |stage: Stage| {
    succeeds(stage.uses("read_file", json!({"path": of_helper})).await);
    succeeds(stage.uses("edit_file", edit(&of_helper, "one", "its")).await);
  });
  office.cast.plays(CODEX, helps);
  office.cast.plays(CLAUDE, edits("one", "two"));
  let (room, mut screen, _goes_on) = begins(&office).await;
  screen.say(&room, "Change it.", CLAUDE).await;
  let id = room.chat().id();
  let paths = |room: &Room| {
    let changed = room.chat().changed_files().borrow().clone();
    changed.iter().map(|file| file.path.clone()).collect::<Vec<_>>()
  };
  let before = paths(&room);
  assert_eq!(before.len(), 2, "{before:?}");
  assert_eq!(before[0], "[hidden].txt");
  assert!(
    before[1].ends_with("[hidden].txt") && before[1] != before[0],
    "{before:?}"
  );
  room.chat().all_saved().await;
  drop((screen, _goes_on, room));

  let room = office.open(id).await;
  let mut screen = Screen::of(&room);
  // It hears all from the beginning again.
  screen.done().await;
  office.cast.plays(CLAUDE, edits("two", "three"));
  screen.say(&room, "Change it again.", CLAUDE).await;
  let after = paths(&room);
  assert_eq!(after, [&*before[0], &before[1], "[hidden].txt (2)"]);
  room.chat().all_saved().await;
  let in_json = IN_FOLDERS.replace('\\', "\\\\");
  let in_path = IN_FOLDERS.replace('\\', "/");
  for file in ["a.db", "a.db-wal"] {
    let bytes = std::fs::read(office.path(file)).unwrap_or_default();
    let saved = String::from_utf8_lossy(&bytes);
    for spelling in [IN_FOLDERS, &in_json, &in_path] {
      assert!(!saved.contains(spelling), "{file} has {spelling}");
    }
  }
}
