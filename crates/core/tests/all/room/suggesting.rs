use simpleharness_link::chat::{Message, SuggestionStage};
use simpleharness_link::commands::Command;
use simpleharness_link::turn::Usage;

use super::*;

const WORDS: &str = "Commit this and push";

fn replies(words: &'static str) -> Scene {
  scene(async move |stage: Stage| {
    stage.step(Step::Session("a".into())).await;
    stage.step(Step::Text(words.into())).await;
    let used = Usage {
      input: 1000,
      cached_input: 900,
      ..Usage::default()
    };
    stage.step(Step::Usage(used)).await;
  })
}

async fn with_two_replies(office: &Office) -> Arc<Room> {
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  for _ in 0..2 {
    office.cast.plays(CLAUDE, replies("Done."));
    screen.say(&room, "Go on.", CLAUDE).await;
  }
  room
}

fn stage(room: &Room) -> Option<SuggestionStage> {
  room.chat().suggestion().map(|suggestion| suggestion.stage)
}

async fn suggests(room: &Room) {
  let reply = room.chat().suggestion().unwrap().reply;
  in_time(room.suggests(reply, &CancellationToken::new())).await.unwrap();
}

#[tokio::test]
async fn suggestion_goes_to_the_agent_of_the_chat_with_what_its_turn_had() {
  let office = Office::new(&[]).await;
  let room = with_two_replies(&office).await;
  office.cast.plays(CLAUDE, replies(WORDS));
  suggests(&room).await;
  until(|| stage(&room) == Some(SuggestionStage::Words(WORDS.into()))).await;
  let given = office.cast.given();
  let (turn, request) = (&given[1], &given[2]);
  assert_eq!(request.session.as_deref(), Some("a"));
  assert_eq!(
    (&request.instructions, &request.model, &request.effort),
    (&turn.instructions, &turn.model, &turn.effort)
  );
}

#[tokio::test]
async fn suggestion_is_none_at_a_limit() {
  let office = Office::new(&[]).await;
  let room = with_two_replies(&office).await;
  office.reaches_limit(CLAUDE, None, None).await;
  let reply = room.chat().suggestion().unwrap().reply;
  in_time(room.suggests(reply, &CancellationToken::new())).await.unwrap_err();
  assert_eq!(stage(&room), None);
  assert_eq!(office.cast.given().len(), 2);
}

#[tokio::test]
async fn suggestion_is_none_while_a_plan_is_wanted() {
  let office = Office::new(&[]).await;
  let room = with_two_replies(&office).await;
  office.cast.plays(CLAUDE, replies("I have looked."));
  let plan = Message {
    command: Some(Command::Plan),
    ..message("/plan Skip blank lines")
  };
  let mut screen = Screen::of(&room);
  in_time(room.say(plan, &with(CLAUDE), None, &CancellationToken::new()))
    .await
    .unwrap();
  while screen.done().await.len() > 0 && office.cast.given().len() < 3 {}
  until(|| !room.works()).await;
  suggests(&room).await;
  assert_eq!(office.cast.given().len(), 3);
}
