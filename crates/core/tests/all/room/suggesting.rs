use simpleharness_link::chat::{Message, SuggestionStage};
use simpleharness_link::commands::Command;
use simpleharness_link::turn::{SumsUp, Usage};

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

async fn opened_anew(office: &Office, room: Arc<Room>) -> Arc<Room> {
  let chat = room.chat().id();
  drop(room);
  let log = office.path(&format!("logs/{chat}.jsonl"));
  until(|| ToolLog::open(&log).is_ok()).await;
  office.open(chat).await
}

#[tokio::test]
async fn suggestion_offers_what_the_turn_of_the_reply_did_if_that_was_summed_up_in_it() {
  const HISTORY: &str = "chat_history";
  for is_opened_anew in [false, true] {
    let office = Office::new(&[]).await;
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
    let plays = |words: &'static str, sums_up: bool| {
      let tell = tell.clone();
      scene(async move |stage: Stage| {
        tell.send((stage.offered(), stage.turn.instructions.clone())).unwrap();
        if sums_up {
          stage.step(Step::SumsUp(SumsUp::Done)).await;
        }
        replies(words)(stage).await.unwrap();
      })
    };
    let mut room = office.room(Mode::Autopilot).await;
    for (said, sums_up) in [("Hello.", false), ("It is long.", true), ("Go on.", false)] {
      office.cast.plays(CLAUDE, plays("Done.", sums_up));
      Screen::of(&room).say(&room, said, CLAUDE).await;
      let of_reply = told.recv().await.unwrap();
      assert_eq!(of_reply.0.contains(&HISTORY.to_owned()), said == "Go on.");
      until(|| !room.works() && stage(&room) == Some(SuggestionStage::Wanted)).await;
      if said == "Hello." {
        continue;
      }
      if is_opened_anew {
        room = opened_anew(&office, room).await;
      }
      office.cast.plays(CLAUDE, plays(WORDS, false));
      suggests(&room).await;
      until(|| stage(&room) == Some(SuggestionStage::Words(WORDS.into()))).await;
      assert_eq!(told.recv().await.unwrap(), of_reply, "{said} {is_opened_anew}");
    }
  }
}

#[tokio::test]
async fn suggestion_is_none_at_a_limit() {
  let office = Office::new(&[]).await;
  let room = with_two_replies(&office).await;
  office.reaches_limit(CLAUDE, None, None).await;
  let reply = room.chat().suggestion().unwrap().reply;
  in_time(room.suggests(reply, &CancellationToken::new()))
    .await
    .unwrap_err();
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
  in_time(room.say(plan, &with(CLAUDE), None, &CancellationToken::new()))
    .await
    .unwrap();
  until(|| office.cast.given().len() == 3 && !room.works()).await;
  suggests(&room).await;
  assert_eq!(office.cast.given().len(), 3);
}
