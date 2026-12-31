use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::SignIn;
use simpleharness_link::chat::{Compacted, Message, SuggestionStage};
use simpleharness_link::commands::Command;
use simpleharness_link::turn::{SumsUp, Usage};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::sign_in::{World, signed_in};
use crate::support::program::until_there;

const WORDS: &str = "Commit this and push";

#[derive(Clone, Copy, Debug)]
enum Way {
  CompactsByItself,
  AfterCompact,
  OnlyTheEnd,
}

#[tokio::test]
async fn suggestion_sends_no_secret_of_the_project_or_for_all() {
  const OF_PROJECT: &str = "made-up/Project.4711";
  const FOR_ALL: &str = "made-up/Everywhere.0815";
  for way in [Way::CompactsByItself, Way::AfterCompact, Way::OnlyTheEnd] {
    let office = Office::new(&[]).await;
    let api = NewAccount {
      agent: simpleharness_link::settings::deepseek(),
      name: "Main".into(),
      key: Some(Typed::new("sk-made-up")),
      model: None,
      effort: None,
    };
    let api = office.parts.settings.change(Change::AddAccount(api)).await;
    let api = api.unwrap().unwrap();
    let (account, cached) = match way {
      Way::CompactsByItself => (CLAUDE, 900),
      Way::AfterCompact => (CLAUDE, 0),
      Way::OnlyTheEnd => (&*api, 0),
    };
    let does = |words: &str, holds: u64| {
      let words = words.to_owned();
      let used = Usage {
        input: 1000,
        cached_input: cached,
        context_window: Some(1000),
        ..Usage::default()
      };
      scene(async move |stage: Stage| {
        for step in [
          Step::Session("a".into()),
          Step::Text(words),
          Step::Context(holds),
          Step::Usage(used),
        ] {
          stage.step(step).await;
        }
      })
    };
    for (name, value, project) in [
      ("HERE", OF_PROJECT, Some(office.project.clone())),
      ("ALL", FOR_ALL, None),
    ] {
      let secret = Change::AddSecret(NewSecret {
        name: name.into(),
        value: Typed::new(value),
        purpose: String::new(),
        project,
      });
      office.change(secret).await;
    }
    let room = office.room(Mode::Autopilot).await;
    let mut screen = Screen::of(&room);
    office.cast.plays(account, does(&format!("I took {FOR_ALL}."), 100));
    screen
      .say(&room, &format!("Take {OF_PROJECT} and {FOR_ALL}."), account)
      .await;
    let is_memory = |what: &What| matches!(what, What::Compacted(Compacted::Memory(_)));
    match way {
      Way::CompactsByItself => {
        office.cast.plays(account, does("Done.", 950));
        office.cast.plays(account, says("aside", "All is well."));
        let (with, given_up) = (with(account), CancellationToken::new());
        in_time(room.say(message("Go on."), &with, None, &given_up))
          .await
          .unwrap();
        screen.until(is_memory).await;
      }
      Way::AfterCompact => {
        office.cast.plays(account, says("aside", "All is well."));
        let compact = Message {
          command: Some(Command::Compact),
          ..message("/compact")
        };
        in_time(room.say(compact, &with(account), None, &CancellationToken::new()))
          .await
          .unwrap();
        screen.until(is_memory).await;
        office.cast.plays(account, does("Done.", 100));
        screen.say(&room, "Go on.", account).await;
      }
      Way::OnlyTheEnd => {
        office.cast.plays(account, does("Done.", 100));
        screen.say(&room, "Go on.", account).await;
      }
    }
    let before = office.cast.given().len();
    office.cast.plays(account, does(WORDS, 100));
    suggests(&room).await;
    until(|| stage(&room) == Some(SuggestionStage::Words(WORDS.into()))).await;
    let given = office.cast.given();
    assert_eq!(given.len(), before + 1, "{way:?}");
    let sent = &given[before];
    assert_eq!(sent.session, None, "{way:?}");
    let prompt = &sent.prompt;
    assert!(
      prompt.contains("Take [hidden] and [hidden].") && prompt.contains("I took [hidden]."),
      "{way:?}\n\n{prompt}"
    );
    assert!(
      !prompt.contains("4711") && !prompt.contains("0815"),
      "{way:?}\n\n{prompt}"
    );
  }
}

fn secret(value: &str, project: Option<&str>) -> Change {
  Change::AddSecret(NewSecret {
    name: "TOKEN".into(),
    value: Typed::new(value),
    purpose: String::new(),
    project: project.map(Into::into),
  })
}

#[tokio::test]
async fn suggestion_is_none_if_the_value_of_a_secret_is_gone() {
  let office = Office::new(&[]).await;
  let before = office.keys.names();
  office.change(secret("made-up/Value.4711", None)).await;
  for key in office.keys.names().iter().filter(|key| !before.contains(key)) {
    office.keys.remove(key).unwrap();
  }
  let room = with_two_replies(&office).await;
  suggests(&room).await;
  until(|| stage(&room).is_none()).await;
  assert_eq!(office.cast.given().len(), 2, "nothing went out");
}

#[tokio::test]
async fn suggestion_waits_for_the_next_reply_once_something_else_is_hidden() {
  let office = Office::new(&[]).await;
  let project = Some(&*office.project);
  let room = with_two_replies(&office).await;
  let given_up = CancellationToken::new();
  let new = |value| Typed::new(value);
  office.change(secret("made-up/Value.0", project)).await;
  let id = office.parts.settings.now().secrets[0].id.clone();
  let api = NewAccount {
    agent: simpleharness_link::settings::deepseek(),
    name: "Main".into(),
    key: Some(new("sk-made-up-1")),
    model: None,
    effort: None,
  };
  let changes = [
    secret("made-up/Value.1", None),
    Change::ReplaceSecret {
      secret: id.clone(),
      value: new("made-up/Value.2"),
    },
    Change::RemoveSecret(id),
    Change::AddAccount(api),
  ];
  for change in changes {
    let which = format!("{change:?}");
    for is_changed in [false, true] {
      let mut sent = office.cast.given().len();
      office.cast.plays(CLAUDE, replies("Done."));
      let with = with(CLAUDE);
      let said = room.say(message("Go on."), &with, None, &given_up);
      in_time(said).await.unwrap();
      sent += 1;
      until(|| office.cast.given().len() == sent && stage(&room) == Some(SuggestionStage::Wanted)).await;
      if is_changed {
        office.change(change.clone()).await;
      } else {
        office.cast.plays(CLAUDE, replies(WORDS));
        sent += 1;
      }
      suggests(&room).await;
      let expected = (!is_changed).then(|| SuggestionStage::Words(WORDS.into()));
      until(|| stage(&room) == expected).await;
      assert_eq!(office.cast.given().len(), sent, "{which}");
    }
  }
}

#[tokio::test]
async fn suggestion_does_not_mind_what_is_hidden_elsewhere_and_when_a_secret_was_used() {
  let office = Office::new(&[]).await;
  office.change(secret("made-up/Value.0", None)).await;
  let room = with_two_replies(&office).await;
  let other = office.path("other");
  std::fs::create_dir(&other).unwrap();
  let other = other.to_str().unwrap().to_owned();
  let settings = &office.parts.settings;
  let other = settings.change(Change::AddProject(other)).await.unwrap().unwrap();
  office.change(secret("made-up/Value.1", Some(&other))).await;
  let id = settings.now().secrets[0].id.clone();
  settings.have_been_used(vec![id], 100_000);
  until(|| settings.now().secrets[0].used.is_some()).await;
  office.cast.plays(CLAUDE, replies(WORDS));
  suggests(&room).await;
  until(|| stage(&room) == Some(SuggestionStage::Words(WORDS.into()))).await;
}

#[tokio::test]
async fn suggestion_waits_for_the_next_reply_once_a_token_of_a_server_is_another() {
  let office = Office::new(&[]).await;
  let world = World::new().await;
  let count = office.parts.settings.count_of_tokens();
  let sign_in = SignIn::new("web", world.server().parse().unwrap(), None, office.keys.clone()).with_count(count);
  let room = with_two_replies(&office).await;
  let given_up = CancellationToken::new();
  for change in ["signs in", "is renewed", "signs out"] {
    match change {
      "signs in" => signed_in(&sign_in).await,
      "is renewed" => {
        let old = sign_in.token().await.unwrap();
        sign_in.refused(&old).await.unwrap();
        assert_ne!(sign_in.token().await.unwrap().reveal(), old.reveal());
      }
      _ => sign_in.sign_out().await.unwrap(),
    }
    let sent = office.cast.given().len();
    suggests(&room).await;
    until(|| stage(&room).is_none()).await;
    assert_eq!(office.cast.given().len(), sent, "{change}");

    for is_asked in [true, false] {
      office.cast.plays(CLAUDE, replies("Done."));
      let with = with(CLAUDE);
      in_time(room.say(message("Go on."), &with, None, &given_up))
        .await
        .unwrap();
      until(|| stage(&room) == Some(SuggestionStage::Wanted)).await;
      if is_asked {
        office.cast.plays(CLAUDE, replies(WORDS));
        suggests(&room).await;
        until(|| stage(&room) == Some(SuggestionStage::Words(WORDS.into()))).await;
      }
    }
  }
}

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

const HISTORY: &str = "chat_history";

type Offered = (Vec<String>, String);

struct Offers {
  office: Office,
  room: Arc<Room>,
  tell: UnboundedSender<Offered>,
  told: UnboundedReceiver<Offered>,
}

impl Offers {
  async fn new() -> Self {
    let office = Office::new(&[]).await;
    let (tell, told) = unbounded_channel();
    Self {
      room: office.room(Mode::Autopilot).await,
      office,
      tell,
      told,
    }
  }

  fn plays(&self, words: &'static str, sums_up: bool) {
    let looks = CancellationToken::new();
    looks.cancel();
    self.plays_once(looks, words, sums_up);
  }

  fn plays_once(&self, looks: CancellationToken, words: &'static str, sums_up: bool) {
    let tell = self.tell.clone();
    let play = scene(async move |stage: Stage| {
      looks.cancelled().await;
      tell.send((stage.offered(), stage.turn.instructions.clone())).unwrap();
      if sums_up {
        stage.step(Step::SumsUp(SumsUp::Done)).await;
      }
      replies(words)(stage).await.unwrap();
    });
    self.office.cast.plays(CLAUDE, play);
  }

  async fn of_reply(&mut self) -> Offered {
    until(|| !self.room.works() && stage(&self.room) == Some(SuggestionStage::Wanted)).await;
    self.told.recv().await.unwrap()
  }

  async fn say(&mut self, said: &str, sums_up: bool) -> Offered {
    self.plays("Done.", sums_up);
    Screen::of(&self.room).say(&self.room, said, CLAUDE).await;
    self.of_reply().await
  }

  async fn say_instead(&mut self, of: u64, said: &str) -> Offered {
    self.plays("Done.", false);
    let given_up = CancellationToken::new();
    let with = with(CLAUDE);
    let said = self.room.say_instead(of, message(said), &with, None, &given_up);
    in_time(said).await.unwrap();
    self.of_reply().await
  }

  async fn restart(self) -> Self {
    let Self {
      office,
      room,
      tell,
      told,
    } = self;
    let chat = room.chat().id();
    room.chat().all_saved().await;
    drop(room);
    let log = office.path(&format!("logs/{chat}.jsonl"));
    until(|| ToolLog::open(&log).is_ok()).await;
    let office = office.restart().await;
    Self {
      room: office.open(chat).await,
      office,
      tell,
      told,
    }
  }

  async fn suggestion(&mut self) -> Offered {
    self.plays(WORDS, false);
    suggests(&self.room).await;
    self.of_suggestion().await
  }

  async fn of_suggestion(&mut self) -> Offered {
    until(|| stage(&self.room) == Some(SuggestionStage::Words(WORDS.into()))).await;
    self.told.recv().await.unwrap()
  }
}

fn has_history((tools, _): &Offered) -> bool {
  tools.iter().any(|tool| tool == HISTORY)
}

#[tokio::test]
async fn suggestion_offers_what_the_turn_of_the_reply_did_if_that_was_summed_up_in_it() {
  let mut offers = Offers::new().await;
  offers.say("Hello.", false).await;
  for (said, sums_up) in [("It is long.", true), ("Go on.", false)] {
    let of_reply = offers.say(said, sums_up).await;
    assert_eq!(has_history(&of_reply), !sums_up);
    assert_eq!(offers.suggestion().await, of_reply, "{said}");
  }
}

#[tokio::test]
async fn suggestion_offers_what_the_turn_of_the_reply_did_if_that_took_the_summary_away() {
  let mut offers = Offers::new().await;
  offers.say("Hello.", false).await;
  let long = offers.room.chat().newest() + 1;
  offers.say("It is long.", true).await;
  let of_reply = offers.say_instead(long, "It is short.").await;
  assert!(has_history(&of_reply), "it was summed up until the message went");
  assert_eq!(offers.suggestion().await, of_reply);
  assert!(!has_history(&offers.say("Go on.", false).await));
}

#[tokio::test]
async fn suggestion_waits_for_the_next_reply_after_a_restart() {
  let mut offers = Offers::new().await;
  offers.say("Hello.", false).await;
  offers.say("Go on.", false).await;
  let reply = offers.room.chat().suggestion().unwrap().reply;
  offers.office.change(secret("made-up/Value.4711", None)).await;
  let mut offers = offers.restart().await;
  assert_eq!(stage(&offers.room), None);
  in_time(offers.room.suggests(reply, &CancellationToken::new()))
    .await
    .unwrap();
  assert_eq!(offers.office.cast.given().len(), 2);
  offers.say("Go on.", false).await;
  offers.suggestion().await;
}

#[tokio::test]
async fn suggestion_offers_what_the_turn_of_the_reply_did_if_the_room_offers_more_before_the_agent_looks() {
  let mut offers = Offers::new().await;
  offers.say("Hello.", false).await;
  let of_reply = offers.say("It is long.", true).await;
  let looks = CancellationToken::new();
  offers.plays_once(looks.clone(), WORDS, false);
  suggests(&offers.room).await;
  in_time(offers.room.try_again(&with(CLAUDE), &CancellationToken::new()))
    .await
    .unwrap_err();
  looks.cancel();
  let of_suggestion = offers.of_suggestion().await;
  assert!(!has_history(&of_suggestion));
  assert_eq!(of_suggestion, of_reply);
  assert!(has_history(&offers.say("Go on.", false).await));
}

#[tokio::test]
async fn suggestion_comes_while_a_command_works_in_the_background() {
  let office = Office::new(&[]).await;
  let room = with_two_replies(&office).await;
  let runs = until_there(&office.path("go"));
  office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      let start = json!({"command": runs, "run_in_background": true});
      succeeds(stage.uses("run_command", start).await);
      stage.step(Step::Text("It runs.".into())).await;
    }),
  );
  let before = room.chat().suggestion().unwrap().reply;
  Screen::of(&room).say(&room, "Start it.", CLAUDE).await;
  // The screen has seen the ends of the turns before.
  until(|| {
    room
      .chat()
      .suggestion()
      .is_some_and(|suggestion| suggestion.reply > before)
  })
  .await;
  assert_eq!(stage(&room), Some(SuggestionStage::Wanted));
  office.cast.plays(CLAUDE, replies(WORDS));
  suggests(&room).await;
  until(|| stage(&room) == Some(SuggestionStage::Words(WORDS.into()))).await;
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
