use simpleharness_link::chat::Message;
use simpleharness_link::commands::Command;
use simpleharness_link::goal::State;
use tokio_util::task::AbortOnDropHandle;

use super::office::Given;
use super::waking::goes_on_as_in_rooms;
use super::*;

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
