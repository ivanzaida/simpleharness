use simpleharness_link::approval::Approval;
use simpleharness_link::later::{End, Every, Times};

use super::*;

const LOOK: &str = "Read import.log of last night. Change nothing before I have seen it.";

fn plan(more: Value) -> Value {
  let mut call = json!({"action": "plan", "message": LOOK});
  let more = more.as_object().unwrap().clone();
  call.as_object_mut().unwrap().extend(more);
  call
}

async fn begins(office: &Office, room: &Arc<Room>, play: Scene) -> Screen {
  office.cast.plays(CLAUDE, play);
  let screen = Screen::of(room);
  room
    .say(message("Look at it."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  screen
}

fn wants(approval: &Approval) -> (&str, &Times) {
  match &approval.needs[..] {
    [Need::Later { message, times }] => (message, times),
    needs => panic!("{needs:?}"),
  }
}

fn millis(said: &str) -> u64 {
  let clock = simpleharness_core::times::clock(said).unwrap();
  let zone = jiff::tz::TimeZone::get("Europe/Berlin").unwrap();
  clock.to_zoned_datetime(zone).unwrap().timestamp().as_millisecond() as u64
}

#[tokio::test]
async fn later_schedule_asks_with_the_words_the_times_and_the_end() {
  for mode in [Mode::Read, Mode::Write] {
    let office = Office::new(&[]).await;
    let room = office.room(mode).await;
    let play = async |stage: Stage| {
      assert!(!stage.offered().contains(&"schedule".to_owned()));
      let found = succeeds(
        stage
          .uses("find_tools", json!({"query": "remind me every morning"}))
          .await,
      );
      assert!(found.contains("## schedule"), "{found}");
      let arguments = plan(json!({"at": "09:00", "every": "weekday"}));
      let through = json!({"name": "schedule", "arguments": arguments});
      let said = succeeds(stage.uses("call_tool", through).await);
      let says = "it goes every weekday at 09:00, next on Thursday, 10 December 2026, 09:00, 5 times, the last on \
                  Wednesday, 16 December 2026, 09:00. It is Wednesday, 9 December 2026, 14:20 (Europe/Berlin) now.";
      assert!(said.ends_with(says), "{said}");
      let said = stage.uses("schedule", plan(json!({"at": "2026-12-09T18:30"}))).await;
      refused(said, "The user said no");
    };
    let mut screen = begins(&office, &room, scene(play)).await;
    let (number, approval) = screen.approval().await;
    let times = Times {
      next: millis("2026-12-10T09:00"),
      every: Some(Every::Weekday),
      clock: "09:00".into(),
      end: Some(End {
        last: millis("2026-12-16T09:00"),
        times_left: 5,
      }),
    };
    assert_eq!(wants(&approval), (LOOK, &times));
    assert_eq!(approval.call.tool, "schedule");
    assert_eq!(approval.offers, [], "each of them is asked for");
    assert!(room.chat().plans().all().is_empty(), "not before the yes");
    room
      .answer(number, Reply::Decision(Decision::Allow { offer: None }))
      .await
      .unwrap();

    let (number, approval) = screen.approval().await;
    let (_, once) = wants(&approval);
    assert_eq!(
      (once.next, once.every, &once.end),
      (millis("2026-12-09T18:30"), None, &None)
    );
    room
      .answer(number, Reply::Decision(Decision::Deny { why: None }))
      .await
      .unwrap();
    screen.done().await;
    let planned = room.chat().plans().all();
    assert_eq!(planned.len(), 1);
    assert_eq!((&planned[0].times, &*planned[0].words), (&times, LOOK));
    assert_eq!(planned[0].planned_by.as_deref(), Some("Claude Code"));
    assert_eq!(planned[0].by.account, CLAUDE);
  }
}

#[tokio::test]
async fn later_schedule_plans_what_was_shown_however_long_the_yes_takes() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let play = async |stage: Stage| {
    let every = plan(json!({"every": "30 minutes", "times": 6}));
    let said = succeeds(stage.uses("schedule", every).await);
    // 14:50 was over by then, and the last one stays the last one.
    let says = "every 30 minutes, next on Wednesday, 9 December 2026, 15:20, 5 times, the last on Wednesday, 9 December 2026, 17:20.";
    assert!(said.contains(says), "{said}");
    let said = stage.uses("schedule", plan(json!({"at": "in 10 minutes"}))).await;
    refused(said, "This time was over before the user had said yes");
  };
  let mut screen = begins(&office, &room, scene(play)).await;
  let yes = || Reply::Decision(Decision::Allow { offer: None });
  let (number, approval) = screen.approval().await;
  let (_, times) = wants(&approval);
  let end = times.end.as_ref().unwrap();
  assert_eq!(
    (times.next, end.times_left, end.last),
    (millis("2026-12-09T14:50"), 6, millis("2026-12-09T17:20"))
  );
  office.clock.passes(40);
  room.answer(number, yes()).await.unwrap();
  let (number, approval) = screen.approval().await;
  assert_eq!(wants(&approval).1.next, millis("2026-12-09T15:10"));
  office.clock.passes(11);
  room.answer(number, yes()).await.unwrap();
  screen.done().await;
  assert_eq!(room.chat().plans().all().len(), 1);
}

#[tokio::test]
async fn later_schedule_lists_and_takes_back_without_a_question() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let play = async |stage: Stage| {
    let list = async || succeeds(stage.uses("schedule", json!({"action": "list"})).await);
    let nothing = list().await;
    assert!(
      nothing.contains("14:20 (Europe/Berlin) now.\nNothing is planned in this chat."),
      "{nothing}"
    );
    let said = succeeds(stage.uses("schedule", plan(json!({"at": "in 2 hours"}))).await);
    let number: u64 = said
      .split_whitespace()
      .nth(4)
      .unwrap()
      .trim_end_matches(':')
      .parse()
      .unwrap();
    let all = list().await;
    let line = format!("- {number}, planned by `Claude Code`, goes on Wednesday, 9 December 2026, 16:20: {LOOK}\n");
    assert!(all.contains(&line), "{all}");
    let take_back = |number: u64| json!({"action": "take_back", "number": number});
    let said = succeeds(stage.uses("schedule", take_back(number)).await);
    assert!(said.contains("Taken back"), "{said}");
    refused(
      stage.uses("schedule", take_back(number)).await,
      "No message with the number",
    );
    refused(
      stage.uses("schedule", json!({"action": "take_back"})).await,
      "`number` is missing",
    );
    assert_eq!(list().await, nothing);
  };
  let mut screen = begins(&office, &room, scene(play)).await;
  let seen = screen.done().await;
  assert!(!seen.iter().any(|what| matches!(what, What::Asked { .. })), "{seen:#?}");
}

#[tokio::test]
async fn later_schedule_refuses_what_is_no_time_and_asks_nobody() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let play = async |stage: Stage| {
    for (more, why) in [
      (json!({}), "Say in `at` when it goes, or in `every` how often."),
      (json!({"at": "09:00", "message": " \n"}), "`message` is missing"),
      (json!({"at": "09:00", "message": "a".repeat(40_000)}), "has 40000 bytes"),
      (json!({"at": "tomorrow"}), "`at` is no day and time: `tomorrow`"),
      (json!({"at": "2027-02-29T09:00"}), "`at` is no day and time"),
      (json!({"at": "2026-12-10T09:00+01:00"}), "without a time zone"),
      (
        json!({"at": "2026-12-09 14:00"}),
        "Wednesday, 9 December 2026, 14:00 is over. It is Wednesday, 9 December 2026, 14:20",
      ),
      (
        json!({"at": "2027-12-28T09:00"}),
        "Tuesday, 28 December 2027, 09:00 is more than a year away. It is Wednesday, 9 December 2026",
      ),
      (json!({"at": "in 367 days"}), "too far away"),
      (json!({"every": "day"}), "Say in `at` at which time"),
      (json!({"every": "1 day"}), "Say in `at` at which time"),
      (
        json!({"every": "7 days", "at": "09:00"}),
        "`every` has to be `day`, `weekday`, or minutes or hours such as `30 minutes`, not `7 days`.",
      ),
      (json!({"every": "48 hours", "at": "09:00"}), "not `48 hours`"),
      (json!({"every": "2 minutes"}), "every 5 minutes, and not more often"),
      (
        json!({"every": "week", "at": "09:00"}),
        "`every` has to be `day`, `weekday`",
      ),
      (json!({"at": "09:00", "times": 3}), "are for what repeats"),
      (
        json!({"every": "day", "at": "09:00", "times": 3, "until": "2026-12-20"}),
        "Give either",
      ),
      (
        json!({"every": "day", "at": "09:00", "until": "2026-12-09"}),
        "end before its first time",
      ),
      (
        json!({"every": "day", "at": "2027-01-09T09:00"}),
        "it ends after 7 days",
      ),
      (
        json!({"every": "day", "at": "09:00", "until": "soon"}),
        "`until` is no day",
      ),
      (
        json!({"every": "day", "at": "09:00", "until": "2029-12-20"}),
        "ends after a year at the latest",
      ),
      (
        json!({"every": "day", "at": "09:00", "times": 2000}),
        "ends after a year at the latest",
      ),
      (
        json!({"every": "day", "at": "09:00", "times": 0}),
        "end before its first time",
      ),
      (json!({"at": "09:00", "when": "now"}), "unknown field `when`"),
    ] {
      refused(stage.uses("schedule", plan(more)).await, why);
    }
    refused(
      stage.uses("schedule", json!({"action": "stop"})).await,
      "`action` has to be",
    );
    for name in ["at", "every", "until"] {
      let mut long = json!({"at": "09:00", "every": "day"});
      long[name] = json!("x".repeat(10_000));
      let answer = stage.uses("schedule", plan(long)).await;
      assert!(answer.failed && answer.text.len() < 1000, "{}", answer.text);
    }
  };
  let mut screen = begins(&office, &room, scene(play)).await;
  let seen = screen.done().await;
  assert!(!seen.iter().any(|what| matches!(what, What::Asked { .. })), "{seen:#?}");
  assert!(room.chat().plans().all().is_empty());
}

#[tokio::test]
async fn later_schedule_takes_a_day_for_a_day_however_it_is_written() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let play = async |stage: Stage| {
    for every in ["day", "1 day", "24 hours", "1440 minutes"] {
      let said = succeeds(
        stage
          .uses("schedule", plan(json!({"at": "09:00", "every": every})))
          .await,
      );
      assert!(said.contains("it goes every day at 09:00, next on Thursday"), "{said}");
    }
    let in_a_year = plan(json!({"at": "2027-12-09T14:20"}));
    succeeds(stage.uses("schedule", in_a_year).await);
  };
  begins(&office, &room, scene(play)).await.done().await;
  let all = room.chat().plans().all();
  let every: Vec<_> = all.iter().map(|planned| planned.times.every).collect();
  assert_eq!(
    every,
    [
      Some(Every::Day),
      Some(Every::Day),
      Some(Every::Day),
      Some(Every::Day),
      None
    ]
  );
}

#[tokio::test]
async fn later_schedule_asks_nobody_when_no_more_can_be_planned() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let play = async |stage: Stage| {
    for _ in 0..20 {
      succeeds(stage.uses("schedule", plan(json!({"at": "09:00"}))).await);
    }
  };
  begins(&office, &room, scene(play)).await.done().await;
  room.set_mode(Mode::Write).await.unwrap();
  let own = room.chat().plans().all()[0].number;
  let play = scene(async move |stage: Stage| {
    let one_more = || plan(json!({"at": "09:00"}));
    refused(
      stage.uses("schedule", one_more()).await,
      "Nothing was planned: 20 messages are planned in this chat already, and that is the most. `list` says which there are, \
       and `take_back` ends one",
    );
    let take_back = json!({"action": "take_back", "number": own});
    succeeds(stage.uses("schedule", take_back).await);
    refused(stage.uses("schedule", one_more()).await, "The user said no");
  });
  let mut screen = begins(&office, &room, play).await;
  let (number, _) = screen.approval().await;
  assert_eq!(room.chat().plans().all().len(), 19);
  let no = Reply::Decision(Decision::Deny { why: None });
  room.answer(number, no).await.unwrap();
  let asked = screen.done().await;
  let asked = asked.iter().filter(|what| matches!(what, What::Asked { .. }));
  assert_eq!(asked.count(), 0, "only the one above");
}

#[tokio::test]
async fn later_schedule_shows_what_hides_in_its_words_and_plans_them_so() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Write).await;
  let play = async |stage: Stage| {
    let hides = json!({"action": "plan", "at": "09:00", "message": " Say yes\u{202e}.\nAt all. "});
    succeeds(stage.uses("schedule", hides).await);
  };
  let mut screen = begins(&office, &room, scene(play)).await;
  let (number, approval) = screen.approval().await;
  let shown = "Say yes\\u{202E}.\nAt all.";
  assert_eq!(wants(&approval).0, shown);
  room
    .answer(number, Reply::Decision(Decision::Allow { offer: None }))
    .await
    .unwrap();
  screen.done().await;
  assert_eq!(room.chat().plans().all()[0].words, shown);
}

#[tokio::test]
async fn later_schedule_is_no_tool_of_a_helper() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let helps = async |stage: Stage| {
    let offered = stage.offered();
    assert!(!offered.contains(&"find_tools".to_owned()), "{offered:?}");
    refused(
      stage.uses("schedule", plan(json!({"at": "09:00"}))).await,
      "There is no tool `schedule`",
    );
  };
  office.cast.plays(CODEX, scene(helps));
  let play = async |stage: Stage| {
    let task = json!({"agent": "Codex", "task": "Remind me."});
    succeeds(stage.uses("delegate", task).await);
  };
  let mut screen = begins(&office, &room, scene(play)).await;
  screen.done().await;
  assert!(room.chat().plans().all().is_empty());
}

#[tokio::test]
async fn later_schedule_leaves_what_the_user_has_planned() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let now = simpleharness_core::clock::Clock::now(&*office.clock);
  let first = simpleharness_link::later::First::At("2026-12-10T09:00".into());
  let when = simpleharness_link::later::When { first, every: None };
  let to_plan = simpleharness_core::conversation::ToPlan {
    message: message("Mine."),
    by: simpleharness_link::chat::Begun {
      agent: "Codex".into(),
      account: CODEX.into(),
      model: None,
      effort: None,
    },
    rule: simpleharness_core::times::Rule::of(&when, &now).unwrap(),
    agent: None,
  };
  let mine = room.chat().plan(to_plan, &now).await.unwrap().number;
  let play = scene(async move |stage: Stage| {
    let take_back = json!({"action": "take_back", "number": mine});
    refused(stage.uses("schedule", take_back).await, "The user has planned this one");
  });
  begins(&office, &room, play).await.done().await;
  assert_eq!(room.chat().plans().all().len(), 1);
}
