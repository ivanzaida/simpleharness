use simpleharness_link::mail::{Mail, Party};

use super::*;

const ALONE: &str = "Nobody can answer you now";

fn asks(question: &'static str) -> Scene {
  scene(async move |stage: Stage| {
    let answer = succeeds(stage.uses("send_message", json!({"message": question})).await);
    stage.step(Step::Text(format!("I was told: {answer}"))).await;
  })
}

fn to_helper(helper: u32, message: &str) -> Value {
  json!({"helper": helper, "message": message})
}

fn news_of(seen: &[What], helper: u32) -> Vec<HelperNews> {
  let news = helped(seen).into_iter().filter(|helped| helped.helper == helper);
  news.map(|helped| helped.what).collect()
}

fn mail_in(seen: &[What]) -> Vec<Mail> {
  let told = seen.iter().filter_map(|what| match what {
    What::Woken(all) | What::WokenMeanwhile(all) => Some(all),
    _ => None,
  });
  told.flatten().filter_map(Became::mail).cloned().collect()
}

fn read_by_helpers(seen: &[What]) -> Vec<String> {
  let read = helped(seen).into_iter().filter_map(|helped| match helped.what {
    HelperNews::Read(mail) => Some(mail),
    _ => None,
  });
  read.flatten().map(|mail| mail.text).collect()
}

fn asked_nobody(seen: &[What]) {
  assert!(!seen.iter().any(|what| matches!(what, What::Asked { .. })), "{seen:?}");
}

#[tokio::test]
async fn helper_mail_asks_the_one_that_waits_for_it_as_often_as_it_needs() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Read).await;
  let asks_twice = async |stage: Stage| {
    for (question, answer) in [("Which colour?", "Red."), ("How large?", "Small.")] {
      let said = succeeds(stage.uses("send_message", json!({"message": question})).await);
      assert_eq!(said, format!("Your agent answers:\n\n{answer}"));
    }
    stage.step(Step::Text("Red and small it is.".into())).await;
  };
  office.cast.plays(CODEX, scene(asks_twice));
  let answers = async |stage: Stage| {
    let said = succeeds(stage.uses("delegate", gives("Codex", "paint", json!({}))).await);
    assert!(
      said.starts_with("Helper 1, `paint`, is not done. It has a question"),
      "{said}"
    );
    assert!(said.ends_with("\n\nWhich colour?"), "{said}");
    let list = succeeds(stage.uses("helpers", json!({})).await);
    assert!(list.contains("waits for your answer"), "{list}");
    let said = succeeds(stage.uses("send_message", to_helper(1, "Red.")).await);
    assert!(said.ends_with("\n\nHow large?"), "{said}");
    let said = succeeds(stage.uses("send_message", to_helper(1, "Small.")).await);
    assert!(
      said.starts_with("Helper 1 (`Codex`) is done.") && said.ends_with("Red and small it is."),
      "{said}"
    );
  };
  office.cast.plays(CLAUDE, scene(answers));
  say(&room, "Paint it.", CLAUDE).await;
  let seen = screen.done().await;
  asked_nobody(&seen);
  let asked = mail_in(&seen);
  assert_eq!(
    asked.iter().map(|mail| &*mail.text).collect::<Vec<_>>(),
    ["Which colour?", "How large?"]
  );
  let from = Party::Helper {
    helper: 1,
    name: "paint".into(),
  };
  assert!(asked.iter().all(|mail| mail.from == from && mail.waits), "{asked:?}");
  assert_eq!(read_by_helpers(&seen), ["Red.", "Small."]);
  let stages: Vec<_> = news_of(&seen, 1)
    .into_iter()
    .filter_map(|news| match news {
      HelperNews::Stage(stage) => Some(stage),
      _ => None,
    })
    .collect();
  let asks = [Stands::WaitsForAgent, Stands::Works];
  assert_eq!(stages, [asks, asks].concat());
  is_quiet(&room).await;
  assert!(of_helpers(&seen).is_empty());
  assert_eq!(given_to(&office, CLAUDE).len(), 1);
}

#[tokio::test]
async fn helper_mail_of_one_in_the_background_begins_a_turn_for_its_question() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Write).await;
  office.cast.plays(CODEX, asks("Which colour?"));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("paint")]));
  let answers = async |stage: Stage| {
    assert!(
      stage
        .turn
        .prompt
        .contains("Helper 1, `paint`, has a question, and does nothing until it has your answer."),
      "{}",
      stage.turn.prompt
    );
    assert!(stage.turn.prompt.contains("Which colour?"), "{}", stage.turn.prompt);
    let said = succeeds(stage.uses("send_message", to_helper(1, "Red.")).await);
    assert!(said.starts_with("Helper 1 has your answer and goes on."), "{said}");
  };
  office.cast.plays(CLAUDE, scene(answers));
  office.cast.plays(CLAUDE, says("c", "Good."));
  say(&room, "Paint it.", CLAUDE).await;
  screen.done().await;
  let asked = screen.done().await;
  asked_nobody(&asked);
  assert!(
    matches!(&asked[0], What::Helped(_) | What::Begun(_) | What::Woken(_)),
    "{asked:?}"
  );
  assert_eq!(mail_in(&asked).len(), 1);
  let mut rest = screen.done().await;
  if of_helpers(&rest).is_empty() {
    rest.extend(screen.done().await);
  }
  assert_eq!(of_helpers(&rest)[0].said, "I was told: Your agent answers:\n\nRed.");
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_mail_answers_six_that_ask_at_once_and_a_seventh_works_meanwhile() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  for number in 1..=6 {
    let asks = async move |stage: Stage| {
      let question = format!("Which one is part {number}?");
      let said = succeeds(stage.uses("send_message", json!({"message": question})).await);
      assert_eq!(said, format!("Your agent answers:\n\nNumber {number}."));
      stage.step(Step::Text(format!("Part {number} is done."))).await;
    };
    office.cast.plays_for(CODEX, &format!("Do part {number}."), scene(asks));
  }
  office
    .cast
    .plays_for(CODEX, "Do part 7.", says("h7", "Part 7 is done."));
  let answers = async |stage: Stage| {
    let stage = &stage;
    let gives = |number| gives("Codex", &format!("part {number}"), json!({}));
    let asked = join_all((1..=6).map(|number| stage.uses("delegate", gives(number)))).await;
    for said in asked {
      let said = succeeds(said);
      assert!(said.contains("It has a question"), "{said}");
    }
    let said = succeeds(stage.uses("delegate", gives(7)).await);
    assert!(said.ends_with("Part 7 is done."), "{said}");
    let list = succeeds(stage.uses("helpers", json!({})).await);
    let numbers = (1..=6).map(|number| {
      let line = list
        .lines()
        .find(|line| line.starts_with(&format!("- Helper {number},")))
        .unwrap();
      let (_, part) = line.split_once("`part ").unwrap();
      part.split_once('`').unwrap().0.parse::<u32>().unwrap()
    });
    let parts: Vec<_> = numbers.collect();
    let told = parts.iter().enumerate().rev().map(async |(at, part)| {
      let answer = to_helper(at as u32 + 1, &format!("Number {part}."));
      succeeds(stage.uses("send_message", answer).await)
    });
    for (said, part) in join_all(told).await.iter().zip(parts.iter().rev()) {
      assert!(said.ends_with(&format!("Part {part} is done.")), "{said}");
    }
  };
  office.cast.plays(CLAUDE, scene(answers));
  say(&room, "Do all.", CLAUDE).await;
  let seen = screen.done().await;
  assert_eq!(mail_in(&seen).len(), 6);
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_mail_goes_on_alone_once_its_agent_has_had_two_turns_without_an_answer() {
  for in_the_background in [false, true] {
    let office = Office::new(&[]).await;
    let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
    office.cast.plays(CODEX, asks("Which colour?"));
    let order = gives("Codex", "paint", json!({"background": in_the_background}));
    office.cast.plays(CLAUDE, hands_out(vec![order]));
    office.cast.plays(CLAUDE, says("c", "I do not know."));
    if in_the_background {
      office.cast.plays(CLAUDE, says("c", "I still do not know."));
    }
    let hears = async |stage: Stage| {
      assert!(stage.turn.prompt.contains(ALONE), "{}", stage.turn.prompt);
    };
    office.cast.plays(CLAUDE, scene(hears));
    say(&room, "Paint it.", CLAUDE).await;
    let mut seen = Vec::new();
    while of_helpers(&seen).is_empty() {
      seen.extend(screen.done().await);
    }
    let questions = mail_in(&seen);
    assert_eq!(questions.len(), 2, "{questions:?}");
    is_quiet(&room).await;
  }
}

#[tokio::test]
async fn helper_mail_goes_on_alone_if_no_turn_can_begin_for_its_question() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let (begun, begins) = (CancellationToken::new(), CancellationToken::new());
  let (asked, go) = (begun.clone(), begins.clone());
  let asks = async move |stage: Stage| {
    asked.cancel();
    go.cancelled().await;
    let said = succeeds(stage.uses("send_message", json!({"message": "Which colour?"})).await);
    assert!(said.starts_with(ALONE), "{said}");
    stage.step(Step::Text("I took red.".into())).await;
  };
  office.cast.plays(CODEX, scene(asks));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("paint")]));
  say(&room, "Paint it.", CLAUDE).await;
  screen.done().await;
  in_time(begun.cancelled()).await;
  office.cast.sign_out(CLAUDE);
  begins.cancel();
  assert_eq!(ends(&mut screen, 1).await, [(1, Ended::Done)]);
  let untold = screen.untold(|untold| untold.of.helper().is_some()).await;
  assert_eq!(untold.len(), 1, "{untold:?}");
  assert_eq!(untold[0].of.helper().unwrap().said, "I took red.");
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_mail_ends_with_a_stop_and_nobody_waits_any_more() {
  for in_the_background in [false, true] {
    let office = Office::new(&[]).await;
    let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
    let asks = async |stage: Stage| {
      stage.uses("send_message", json!({"message": "Which colour?"})).await;
      pending::<()>().await;
    };
    office.cast.plays(CODEX, scene(asks));
    let order = gives("Codex", "paint", json!({"background": in_the_background}));
    let stands = async move |stage: Stage| {
      succeeds(stage.uses("delegate", order).await);
      pending::<()>().await;
    };
    office.cast.plays(CLAUDE, scene(stands));
    say(&room, "Paint it.", CLAUDE).await;
    let is_asking = |what: &What| {
      matches!(
        what,
        What::Helped(Helped {
          what: HelperNews::Stage(Stands::WaitsForAgent),
          ..
        })
      )
    };
    screen.until(is_asking).await;
    in_time(room.stop()).await;
    is_quiet(&room).await;
    let seen = screen.until(|what| matches!(what, What::Ended(_))).await;
    assert_eq!(seen.last().unwrap().1, What::Ended(Ended::Stopped));
    assert_eq!(given_to(&office, CLAUDE).len(), 1);
    office.cast.plays(CLAUDE, says("c", "Good."));
    let seen = screen.say(&room, "And now?", CLAUDE).await;
    assert!(mail_in(&seen).is_empty(), "{seen:?}");
  }
}

#[tokio::test]
async fn helper_mail_is_read_after_a_step_and_asks_nobody() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Read).await;
  let go = CancellationToken::new();
  let reads = go.clone();
  let works = async move |stage: Stage| {
    reads.cancelled().await;
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    let heard = stage.hears().await;
    assert_eq!(heard.len(), 1);
    assert!(
      heard[0].is_from_app && heard[0].text.contains("Only the second line."),
      "{}",
      heard[0].text
    );
    assert!(stage.hears().await.is_empty());
    stage.step(Step::Text("Only that.".into())).await;
  };
  office.cast.plays(CODEX, scene(works));
  let writes = async move |stage: Stage| {
    refused(
      stage.uses("send_message", to_helper(2, "Hello.")).await,
      "There is no helper 2 in this chat.",
    );
    succeeds(stage.uses("delegate", in_background("read")).await);
    let said = succeeds(stage.uses("send_message", to_helper(1, "Only the second line.")).await);
    assert_eq!(said, "Helper 1, `read`, gets this after its step. It works on.");
    refused(
      stage.uses("send_message", to_helper(1, " ")).await,
      "`message` is empty.",
    );
    let both = json!({"helper": 1, "chat": 1, "message": "x"});
    refused(stage.uses("send_message", both).await, "Say with either");
    go.cancel();
  };
  office.cast.plays(CLAUDE, scene(writes));
  office.cast.plays(CLAUDE, says("c", "Good."));
  say(&room, "Read it.", CLAUDE).await;
  let mut seen = screen.done().await;
  seen.extend(screen.done().await);
  asked_nobody(&seen);
  assert_eq!(read_by_helpers(&seen), ["Only the second line."]);
  assert!(mail_in(&seen).is_empty());
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_mail_lets_one_that_is_done_begin_again() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, says("h1", "It is red."));
  // It says its last words without having looked at what came.
  let go = CancellationToken::new();
  office.cast.plays(CODEX, waits_for(&go, "It is blue.".into()));
  let writes = async move |stage: Stage| {
    succeeds(stage.uses("delegate", gives("Codex", "paint", json!({}))).await);
    let said = succeeds(stage.uses("send_message", to_helper(1, "Make it blue.")).await);
    assert!(said.contains("works in the background"), "{said}");
    succeeds(stage.uses("send_message", to_helper(1, "Then look at it.")).await);
    go.cancel();
  };
  office.cast.plays(CLAUDE, scene(writes));
  let (last, told) = oneshot::channel();
  let looks = async move |stage: Stage| {
    let _ = last.send(());
    stage.step(Step::Text("It looks good.".into())).await;
  };
  office.cast.plays(CODEX, scene(looks));
  let good = || says("c", "Good.");
  office.cast.plays(CLAUDE, good());
  office.cast.plays(CLAUDE, good());
  say(&room, "Paint it.", CLAUDE).await;
  assert_eq!(
    ends(&mut screen, 3).await,
    [(1, Ended::Done), (1, Ended::Done), (1, Ended::Done)]
  );
  in_time(told).await.unwrap();
  let given: Vec<_> = given_to(&office, CODEX).into_iter().map(|given| given.prompt).collect();
  assert!(given[1].ends_with("Make it blue."), "{given:?}");
  assert!(given[2].ends_with("Then look at it."), "{given:?}");
  is_quiet(&room).await;
}

async fn writes_with_the_same_id(stage: &Stage, message: &str) {
  // Two of one millisecond would be the same message.
  let now = SystemTime::now();
  until(|| now.elapsed().is_ok_and(|since| since > Duration::from_millis(1))).await;
  let call = stage.uses_with("reused".into(), "send_message", to_helper(1, message));
  succeeds(call.await);
}

#[tokio::test]
async fn helper_mail_with_the_id_of_an_earlier_one_waits_until_the_helper_begins_again_with_it() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  office.cast.plays(CODEX, waits_for(&go, "It is red.".into()));
  office.cast.plays(CODEX, says("h1", "It is blue."));
  office.cast.plays(CODEX, says("h1", "It looks good."));
  let writes = async move |stage: Stage| {
    succeeds(stage.uses("delegate", in_background("paint")).await);
    writes_with_the_same_id(&stage, "Make it blue.").await;
    writes_with_the_same_id(&stage, "Then look at it.").await;
    go.cancel();
  };
  office.cast.plays(CLAUDE, scene(writes));
  for _ in 0..3 {
    office.cast.plays(CLAUDE, says("c", "Good."));
  }
  say(&room, "Paint it.", CLAUDE).await;
  let mut seen = Vec::new();
  let ends = |seen: &[What]| {
    let news = news_of(seen, 1).into_iter();
    news.filter(|news| matches!(news, HelperNews::Ended(_))).count()
  };
  while ends(&seen) < 3 {
    let is_end = |what: &What| {
      matches!(
        what,
        What::Helped(Helped {
          what: HelperNews::Ended(_),
          ..
        })
      )
    };
    seen.extend(screen.until(is_end).await.into_iter().map(|(_, what)| what));
  }
  let begun: Vec<_> = news_of(&seen, 1)
    .into_iter()
    .filter_map(|news| match news {
      HelperNews::Begun { task, terms, .. } => Some((task, terms.sent_at)),
      _ => None,
    })
    .collect();
  let [(_, None), (first, Some(first_at)), (second, Some(second_at))] = &begun[..] else {
    panic!("{begun:?}")
  };
  assert_eq!([first, second], ["Make it blue.", "Then look at it."]);
  assert!(first_at < second_at, "{begun:?}");
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_mail_with_the_id_of_an_earlier_one_is_still_read_after_that() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let steps = [(); 3].map(|()| CancellationToken::new());
  let [is_written, is_given, is_written_again] = steps.clone();
  let paints = async move |stage: Stage| {
    is_written.cancelled().await;
    let given = stage.steps.mail().waiting().await;
    is_given.cancel();
    is_written_again.cancelled().await;
    for message in given {
      stage.steps.took(message.number).await;
    }
    breathes().await;
    stage.hears().await;
  };
  office.cast.plays(CODEX, scene(paints));
  let [is_written, is_given, is_written_again] = steps;
  let writes = async move |stage: Stage| {
    succeeds(stage.uses("delegate", in_background("paint")).await);
    writes_with_the_same_id(&stage, "Make it blue.").await;
    is_written.cancel();
    is_given.cancelled().await;
    writes_with_the_same_id(&stage, "Then look at it.").await;
    is_written_again.cancel();
  };
  office.cast.plays(CLAUDE, scene(writes));
  office.cast.plays(CLAUDE, says("c", "Good."));
  say(&room, "Paint it.", CLAUDE).await;
  let mut seen = screen.done().await;
  seen.extend(screen.done().await);
  assert_eq!(read_by_helpers(&seen), ["Make it blue.", "Then look at it."]);
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_mail_that_nobody_has_read_says_why() {
  for fails in [false, true] {
    let office = Office::new(&[]).await;
    let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
    let go = CancellationToken::new();
    let ends_so = go.clone();
    office.cast.plays(
      CODEX,
      Box::new(move |_| {
        Box::pin(async move {
          ends_so.cancelled().await;
          Err(AgentError::Failed(simpleharness_link::told!("agent.fault")))
        })
      }),
    );
    let writes = async |stage: Stage| {
      succeeds(stage.uses("delegate", in_background("paint")).await);
      succeeds(stage.uses("send_message", to_helper(1, "Make it blue.")).await);
    };
    office.cast.plays(CLAUDE, scene(writes));
    office.cast.plays(CLAUDE, says("c", "I see."));
    say(&room, "Paint it.", CLAUDE).await;
    screen.done().await;
    until(|| given_to(&office, CODEX).len() == 1).await;
    match fails {
      true => go.cancel(),
      false => in_time(room.stop_helper(1)).await,
    }
    let seen = match fails {
      true => screen.done().await,
      false => {
        let untold = screen
          .untold(|untold| untold.of.mail().is_some_and(|mail| mail.unread.is_some()))
          .await;
        assert!(untold.iter().all(|untold| untold.held.is_none()), "{untold:?}");
        is_quiet(&room).await;
        assert_eq!(given_to(&office, CLAUDE).len(), 1);
        screen.say(&room, "And now?", CLAUDE).await
      }
    };
    let mail = mail_in(&seen);
    let [mail] = &mail[..] else { panic!("{mail:?}") };
    let key = if fails {
      "helper.failed_unread"
    } else {
      "helper.stopped_unread"
    };
    assert_eq!(mail.unread.as_ref().unwrap().key, key);
    assert_eq!(mail.text, "Make it blue.");
    let prompt = given_to(&office, CLAUDE).pop().unwrap().prompt;
    assert!(
      prompt.contains("What you wrote to helper 1, `paint`, was not read:"),
      "{prompt}"
    );
    is_quiet(&room).await;
  }
}

/// The chat hears nothing as long as it cannot take its note of the file that is written.
async fn with_a_chat_that_is_behind(ends_by_itself: bool) -> (usize, Vec<What>) {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let (is_behind, go) = (CancellationToken::new(), CancellationToken::new());
  let paints = {
    let go = go.clone();
    scene(async move |stage: Stage| {
      stage.step(Step::Session("h1".into())).await;
      go.cancelled().await;
      if ends_by_itself {
        assert_eq!(stage.hears().await.len(), 1);
      } else {
        pending::<()>().await;
      }
    })
  };
  office.cast.plays(CODEX, paints);
  office.cast.plays(CODEX, says("h1", "Once more."));
  let writes = {
    let is_behind = is_behind.clone();
    scene(async move |stage: Stage| {
      succeeds(stage.uses("delegate", in_background("paint")).await);
      succeeds(stage.uses("send_message", to_helper(1, "Make it blue.")).await);
      is_behind.cancelled().await;
      succeeds(stage.uses("write_file", json!({"path": "a.txt", "content": "a"})).await);
    })
  };
  office.cast.plays(CLAUDE, writes);
  office.cast.plays(CLAUDE, says("c", "I see."));
  say(&room, "Paint it.", CLAUDE).await;
  let kept = || {
    let count = "SELECT count(*) FROM chat_untold WHERE news LIKE '%\"written_by\"%'";
    let database = office.database();
    database.query_row(count, [], |row| row.get::<_, i64>(0)).unwrap()
  };
  until(|| kept() == 1 && given_to(&office, CODEX).len() == 1).await;
  let database = office.database();
  database.execute_batch("BEGIN IMMEDIATE").unwrap();
  is_behind.cancel();
  let is_writing = |what: &What| matches!(what, What::Step(Step::ToolCall(call)) if call.tool == "write_file");
  let mut seen = screen.until(is_writing).await;
  breathes().await;
  go.cancel();
  if !ends_by_itself {
    in_time(room.stop_helper(1)).await;
  }
  breathes().await;
  database.execute_batch("COMMIT").unwrap();
  seen.extend(screen.until(|what| matches!(what, What::Ended(_))).await);
  is_quiet(&room).await;
  let times = given_to(&office, CODEX).len();
  seen.extend(
    screen
      .say(&room, "And now?", CLAUDE)
      .await
      .into_iter()
      .map(|what| (0, what)),
  );
  (times, seen.into_iter().map(|(_, what)| what).collect())
}

/// Long enough for whatever does not wait for the chat.
async fn breathes() {
  for _ in 0..2000 {
    tokio::task::yield_now().await;
  }
}

#[tokio::test]
async fn helper_mail_lets_no_stopped_one_begin_again_if_the_chat_is_behind() {
  let (times, seen) = with_a_chat_that_is_behind(false).await;
  assert_eq!(times, 1, "it was stopped");
  let mail = mail_in(&seen);
  let [mail] = &mail[..] else { panic!("{mail:?}") };
  assert_eq!(mail.unread.as_ref().unwrap().key, "helper.stopped_unread");
}

#[tokio::test]
async fn helper_mail_is_read_once_if_the_chat_is_behind() {
  let (times, seen) = with_a_chat_that_is_behind(true).await;
  assert_eq!(times, 1, "it has read all");
  assert_eq!(read_by_helpers(&seen), ["Make it blue."]);
  assert!(mail_in(&seen).is_empty());
}

#[tokio::test]
async fn helper_mail_after_a_crash_is_with_its_agent_again_and_no_question_is_left() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays_for(CODEX, "Do paint.", stands_still("h1"));
  office.cast.plays_for(CODEX, "Do ask.", asks("Which colour?"));
  let writes = async |stage: Stage| {
    succeeds(stage.uses("delegate", in_background("paint")).await);
    succeeds(stage.uses("delegate", in_background("ask")).await);
    succeeds(stage.uses("send_message", to_helper(1, "Make it blue.")).await);
    pending::<()>().await;
  };
  office.cast.plays(CLAUDE, scene(writes));
  say(&room, "Paint it.", CLAUDE).await;
  screen
    .untold(|untold| untold.of.mail().is_some_and(|mail| mail.waits))
    .await;
  let kept = || {
    let database = office.database();
    let count = "SELECT count(*) FROM chat_untold WHERE news LIKE '%\"written_by\"%'";
    database.query_row(count, [], |row| row.get::<_, i64>(0)).unwrap()
  };
  until(|| kept() == 2).await;
  let copy = office.path("copy.db");
  office
    .database()
    .execute("VACUUM INTO ?", [copy.to_str().unwrap()])
    .unwrap();
  let store = Arc::new(simpleharness_core::store::Store::open(&copy).unwrap());
  let chats = simpleharness_core::conversation::Chats::open(store).await.unwrap();
  let chat = chats.chat(room.chat().id()).await.unwrap();
  let mut watch = chat.watch(0);
  let untold = loop {
    if let simpleharness_link::chat::Next::Waiting { untold, .. } = in_time(watch.next()).await.unwrap() {
      break untold;
    }
  };
  let mail: Vec<_> = untold.iter().filter_map(|untold| untold.of.mail()).collect();
  let [mail] = mail[..] else { panic!("{untold:?}") };
  assert_eq!(mail.unread.as_ref().unwrap().key, "helper.stopped_unread");
  assert_eq!(mail.text, "Make it blue.");
  in_time(room.stop_all()).await;
}

#[tokio::test]
async fn helper_mail_answers_one_that_works_on_when_its_agent_is_let_go_for_a_message() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Read).await;
  let go = CancellationToken::new();
  let (goes, has_read) = (go.clone(), CancellationToken::new());
  let reads = has_read.clone();
  let paints = scene(async move |stage: Stage| {
    let said = succeeds(stage.uses("send_message", json!({"message": "Which colour?"})).await);
    assert!(said.ends_with("Red."), "{said}");
    reads.cancel();
    goes.cancelled().await;
    stage.step(Step::Text("Red it is.".into())).await;
  });
  office.cast.plays(CODEX, paints);
  let answers = async |stage: Stage| {
    succeeds(stage.uses("delegate", gives("Codex", "paint", json!({}))).await);
    let said = succeeds(stage.uses("send_message", to_helper(1, "Red.")).await);
    assert!(
      said.starts_with("Helper 1, `paint`, works on in the background. You were let go"),
      "{said}"
    );
    stage.hears().await;
  };
  office.cast.plays(CLAUDE, scene(answers));
  office.cast.plays(CLAUDE, says("c", "Good."));
  say(&room, "Paint it.", CLAUDE).await;
  let by = screen.begun().await;
  in_time(has_read.cancelled()).await;
  steers(&room, &by, "Leave the roof.").await;
  screen.done().await;
  go.cancel();
  let told = of_helpers(&screen.done().await);
  assert_eq!(told[0].said, "Red it is.");
}
