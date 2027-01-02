use crate::support::files::native;
use crate::support::program::{SLEEPS, here, until_there};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::pin::pin;
use std::time::SystemTime;

use futures_util::future::select;
use simpleharness_core::agent::AgentError;
use simpleharness_core::process::ProcessError;
use simpleharness_link::agent::{Quota, UsedLimit};
use simpleharness_link::chat::{Message, Now};
use simpleharness_link::commands::Command as Slash;
use simpleharness_link::helper::{OfHelper, Stage as Stands, Stopper, Terms};
use simpleharness_link::woken::{Became, Held};
use tokio_util::task::AbortOnDropHandle;

use super::office::Given;
use super::waking::goes_on_as_in_rooms;
use super::*;
use crate::support::repository::{commit, commits, git};

mod mail;

const REVIEWER: &str =
  "---\nname: reviewer\ndescription: Reads a change.\ntools: Read, Grep\nmodel: opus\n---\nYou review.\n";
const BUILDER: &str = "---\ndescription: Builds one task.\ndisallowedTools: Bash\ncolor: blue\n---\nYou build.";

fn gives(agent: &str, name: &str, more: Value) -> Value {
  let mut order = json!({"agent": agent, "name": name, "task": format!("Do {name}.")});
  order.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
  order
}

fn in_background(name: &str) -> Value {
  gives("Codex", name, json!({"background": true}))
}

fn hands_out(orders: Vec<Value>) -> Scene {
  scene(async move |stage: Stage| {
    for order in orders {
      succeeds(stage.uses("delegate", order).await);
    }
  })
}

fn stands_still(session: &'static str) -> Scene {
  scene(async move |stage: Stage| {
    stage.step(Step::Session(session.into())).await;
    stage.step(Step::Text("I begin.".into())).await;
    pending::<()>().await;
  })
}

fn waits_for(go: &CancellationToken, text: String) -> Scene {
  let go = go.clone();
  scene(async move |stage: Stage| {
    go.cancelled().await;
    stage.step(Step::Text(text)).await;
  })
}

async fn say(room: &Room, text: &str, account: &str) {
  let given_up = CancellationToken::new();
  room.say(message(text), &with(account), None, &given_up).await.unwrap();
}

async fn begins(office: &Office, mode: Mode) -> (Arc<Room>, Screen, AbortOnDropHandle<()>) {
  let room = office.room(mode).await;
  let screen = Screen::of(&room);
  let goes_on = goes_on_as_in_rooms(&room);
  (room, screen, goes_on)
}

fn given_to(office: &Office, account: &str) -> Vec<Given> {
  let given = office.cast.given().into_iter();
  given.filter(|given| given.account == account).collect()
}

fn of_helpers(seen: &[What]) -> Vec<OfHelper> {
  let told = seen.iter().filter_map(|what| match what {
    What::Woken(all) | What::WokenMeanwhile(all) => Some(all),
    _ => None,
  });
  told.flatten().filter_map(Became::helper).cloned().collect()
}

async fn ends(screen: &mut Screen, count: usize) -> Vec<(u32, Ended)> {
  let mut ends = Vec::new();
  while ends.len() < count {
    let is_end = |what: &What| {
      matches!(
        what,
        What::Helped(Helped {
          what: HelperNews::Ended(_),
          ..
        })
      )
    };
    let (_, what) = screen.until(is_end).await.pop().unwrap();
    if let What::Helped(Helped {
      helper,
      what: HelperNews::Ended(ended),
    }) = what
    {
      ends.push((helper, ended));
    }
  }
  ends.sort_by_key(|(helper, _)| *helper);
  ends
}

async fn is_quiet(room: &Room) {
  until(|| !room.works()).await;
}

#[tokio::test]
async fn helpers_in_the_background_are_told_of_in_one_turn() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  for number in 1..=10 {
    let waits = waits_for(&go, format!("said by {number}"));
    office.cast.plays_for(CODEX, &format!("Do part {number}."), waits);
  }
  let orders = async |stage: Stage| {
    for number in 1..=10 {
      let said = succeeds(stage.uses("delegate", in_background(&format!("part {number}"))).await);
      let begins = match number {
        ..=6 => format!("Helper {number}, `part {number}`, works in the background."),
        _ => {
          format!("Helper {number}, `part {number}`, waits: 6 work already, and it begins when one of them is done.")
        }
      };
      assert!(said.starts_with(&begins), "{said}");
      assert!(said.contains("You are told when it is done"), "{said}");
    }
    let list = succeeds(stage.uses("helpers", json!({})).await);
    assert!(list.contains("- Helper 6, `part 6`, `Codex`: works, for "), "{list}");
    assert!(
      list.contains("- Helper 7, `part 7`, `Codex`: waits until one of the 6 that work is done."),
      "{list}"
    );
  };
  office.cast.plays(CLAUDE, scene(orders));
  for _ in 0..5 {
    office.cast.plays(CLAUDE, says("c", "They are done."));
  }
  say(&room, "Hand it out.", CLAUDE).await;
  screen.done().await;
  assert!(room.works() && !room.chat().is_answering());
  until(|| given_to(&office, CODEX).len() == 6).await;

  go.cancel();
  let told = || {
    let given = given_to(&office, CLAUDE);
    given
      .iter()
      .map(|given| given.prompt.matches("`Codex`), is done after ").count())
      .sum::<usize>()
  };
  until(|| told() == 10).await;
  is_quiet(&room).await;
  // On a computer that is very busy they do not all come within a second.
  let turns = given_to(&office, CLAUDE);
  assert!(turns.len() <= 5, "{}", turns.len());
  let told: String = turns.into_iter().map(|given| given.prompt).collect();
  for number in 1..=10 {
    assert!(
      told.contains(&format!("begins -----\nsaid by {number}\n-----")),
      "{told}"
    );
    assert!(
      told.contains(&format!("comes from helper {number} and not from the user.")),
      "{told}"
    );
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_time_told_counts_only_from_when_it_works() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  for number in 1..=7 {
    let waits = waits_for(&go, format!("said by {number}"));
    office.cast.plays_for(CODEX, &format!("Do part {number}."), waits);
  }
  let orders = async |stage: Stage| {
    for number in 1..=7 {
      succeeds(stage.uses("delegate", in_background(&format!("part {number}"))).await);
    }
  };
  office.cast.plays(CLAUDE, scene(orders));
  for _ in 0..10 {
    office.cast.plays(CLAUDE, says("c", "They are done."));
  }
  say(&room, "Hand it out.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 6).await;
  tokio::time::sleep(std::time::Duration::from_millis(60)).await;
  go.cancel();
  let has_seven = |what: &What| match what {
    What::Woken(all) | What::WokenMeanwhile(all) => all
      .iter()
      .filter_map(Became::helper)
      .any(|of| of.helper == 7 && of.ended == Ended::Done),
    _ => false,
  };
  let seen = screen.until(has_seven).await;
  let seven = seen
    .iter()
    .filter_map(|(_, what)| match what {
      What::Woken(all) | What::WokenMeanwhile(all) => all.iter().filter_map(Became::helper).find(|of| of.helper == 7),
      _ => None,
    })
    .next()
    .expect("helper 7 was told of");
  let waited = seven.at - seven.begun;
  let worked = seven.worked.expect("how long it worked");
  assert!(waited >= 50, "it waited {waited} ms");
  assert!(worked < waited, "it worked {worked} ms of {waited} ms");
}

pub(super) fn model(id: &str, name: &str, efforts: &[&str]) -> simpleharness_core::agent::Model {
  simpleharness_core::agent::Model {
    id: id.into(),
    name: name.into(),
    efforts: efforts.iter().map(|&value| value.into()).collect(),
    context_window: None,
    limited_as: None,
    sees_pictures: None,
  }
}

const NONE_IS_FREE: &str = "None of its other accounts is free.";

async fn second_codex(office: &Office) -> String {
  another_codex(office, "Work").await
}

async fn another_codex(office: &Office, name: &str) -> String {
  let other = NewAccount {
    name: name.into(),
    agent: AgentKind::Codex { own_folder: true },
    key: None,
    model: Some("b".into()),
    effort: None,
  };
  office
    .parts
    .settings
    .change(Change::AddAccount(other))
    .await
    .unwrap()
    .unwrap()
}

#[tokio::test]
async fn delegate_takes_account_names_only_from_the_call() {
  let role = "---\ndescription: Review.\naccount: Work\n---\nYou review.";
  let office = Office::new(&[("app/.claude/agents/reviewer.md", role)]).await;
  let other = second_codex(&office).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, says("h", "Good."));
  office.cast.plays(
    CLAUDE,
    hands_out(vec![gives("Codex", "review", json!({"role":"reviewer"}))]),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, CODEX).len(), 1);
  assert!(given_to(&office, &other).is_empty());
}

#[tokio::test]
async fn delegate_checks_the_named_account_before_starting_and_keeps_it_after_reopening() {
  let office = Office::new(&[("app/a.txt", "one")]).await;
  let other = second_codex(&office).await;
  let (room, mut screen, goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(CODEX, vec![model("a", "A", &["low"])]);
  office.cast.lists(&other, vec![model("b", "B", &["high"])]);
  office.cast.plays(
    &other,
    scene(async |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path":"a.txt"})).await);
      stage.step(Step::Text("Read.".into())).await;
    }),
  );
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      for name in ["Main", "Work"] {
        succeeds(stage.uses("helpers", json!({"models":"Codex", "account":name})).await);
      }
      let tools = stage.turn.tools.definitions();
      let delegate = tools.iter().find(|tool| tool.name == "delegate").unwrap();
      let description = delegate.parameters["properties"]["model"]["description"]
        .as_str()
        .unwrap();
      assert!(description.contains("Codex / `Main`: a (A) [low]"), "{description}");
      assert!(description.contains("Codex / `Work`: b (B) [high]"), "{description}");
      assert!(!description.contains("Claude Code /"));
      let order = |args| gives("Codex", "review", args);
      refused(
        stage
          .uses("delegate", order(json!({"account":"Missing","worktree":true})))
          .await,
        "`Main`, `Work`",
      );
      refused(
        stage
          .uses("delegate", order(json!({"account":"Work","model":"a"})))
          .await,
        "b (B) [high]",
      );
      refused(
        stage
          .uses("delegate", order(json!({"account":"Work","effort":"low"})))
          .await,
        "Available efforts: high",
      );
      let answer = succeeds(
        stage
          .uses("delegate", order(json!({"account":"Work","effort":"high"})))
          .await,
      );
      assert!(
        answer.contains("Helper 1 (`Codex`, account `Work`, model `b`, effort `high`)"),
        "{answer}"
      );
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  is_quiet(&room).await;
  let id = room.chat().id();
  assert!(
    office
      .log(id)
      .iter()
      .any(|record| record.tool == "read_file" && record.account.as_deref() == Some("Work"))
  );
  drop((room, screen, goes_on));
  let room = office.open(id).await;
  let mut screen = Screen::of(&room);
  screen.done().await;
  office.cast.plays(&other, says("h", "Done."));
  office
    .cast
    .plays(CLAUDE, hands_out(vec![gives("Codex", "again", json!({"helper":1}))]));
  say(&room, "Again.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, &other).len(), 2);
  office.change(Change::RemoveAccount(other)).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      refused(
        stage
          .uses("delegate", gives("Codex", "again", json!({"helper":1})))
          .await,
        "`Main`",
      );
    }),
  );
  say(&room, "Again.", CLAUDE).await;
  assert!(helped(&screen.done().await).is_empty());
  assert!(given_to(&office, CODEX).is_empty());
}

#[tokio::test]
async fn delegate_refuses_signed_out_and_limited_accounts_before_a_helper_begins() {
  let office = Office::new(&[]).await;
  let other = second_codex(&office).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(&other, vec![model("b", "B", &[])]);
  office
    .reaches_limit(&other, None, SystemTime::now() + Duration::from_secs(3600))
    .await;
  office.cast.sign_out(CODEX);
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      for (account, reason, others) in [
        ("Main", "codex login", "`Main`, `Work`"),
        ("Work", "at its limit", NONE_IS_FREE),
      ] {
        let order = gives("Codex", "review", json!({"account":account,"background":true}));
        let answer = stage.uses("delegate", order).await;
        assert!(answer.text.contains(others), "{}", answer.text);
        refused(answer, reason);
      }
    }),
  );
  say(&room, "Go.", CLAUDE).await;
  assert!(helped(&screen.done().await).is_empty());
  assert!(given_to(&office, CODEX).is_empty() && given_to(&office, &other).is_empty());
}

#[tokio::test]
async fn helper_is_kept_from_a_limited_account_only_if_an_agent_asks_and_the_end_is_known() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.reaches_limit(CODEX, None, None).await;
  office.cast.plays(CODEX, never_begins());
  office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;
  in_time(room.stop_helper(1)).await;

  let shown = Office::new(&[]).await;
  let mut without_end = used_up(None);
  without_end.limits[0].resets = None;
  shown.shows_usage(CODEX, without_end).await;
  let (other_room, mut other_screen, _goes_on) = begins(&shown, Mode::Autopilot).await;
  shown.cast.plays(CODEX, says("h", "Done."));
  shown
    .cast
    .plays(CLAUDE, hands_out(vec![gives("Codex", "docs", json!({}))]));
  say(&other_room, "Go.", CLAUDE).await;
  other_screen.done().await;
  assert_eq!(given_to(&shown, CODEX).len(), 1);

  // The one of a model is noted beside the one of the account.
  office.cast.lists(CODEX, vec![model("astra", "Astra", &[])]);
  let later = SystemTime::now() + Duration::from_secs(3600);
  office.reaches_limit(CODEX, Some("astra"), later).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let answer = stage
        .uses("delegate", gives("Codex", "docs", json!({"model":"astra"})))
        .await;
      assert!(answer.text.contains("It can be used again at "), "{}", answer.text);
      refused(answer, "The model is at its limit");
    }),
  );
  say(&room, "Again.", CLAUDE).await;
  let begun = |news: &Helped| matches!(news.what, HelperNews::Begun { .. });
  assert!(!helped(&screen.done().await).iter().any(begun));

  office.reaches_limit(CODEX, None, later).await;
  let limits: [fn() -> AgentError; 2] = [
    || AgentError::AtLimit {
      agent: "Codex".into(),
      model: None,
      until: Some(SystemTime::now() + Duration::from_secs(3600)),
    },
    || AgentError::OutOfMoney { agent: "Codex".into() },
  ];
  for (tried, limit) in limits.into_iter().enumerate() {
    office.cast.cannot_read_models(CODEX, limit);
    office.cast.plays(CODEX, never_begins());
    room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap();
    until(|| given_to(&office, CODEX).len() == tried + 2).await;
    in_time(room.stop_helper(1)).await;
  }
}

fn used_up(model: Option<&str>) -> Quota {
  let resets = SystemTime::now() + Duration::from_secs(3600);
  let resets = resets.duration_since(SystemTime::UNIX_EPOCH).unwrap();
  Quota {
    limits: vec![UsedLimit {
      length_in_minutes: Some(300),
      model: model.map(Into::into),
      percent: 100,
      resets: Some(resets.as_millis().try_into().unwrap()),
    }],
    ..Quota::default()
  }
}

#[tokio::test]
async fn helper_is_kept_from_an_account_that_only_its_usage_shows_at_its_limit() {
  let office = Office::new(&[]).await;
  let other = second_codex(&office).await;
  let newest = simpleharness_core::agent::Model {
    limited_as: Some("Astra".into()),
    ..model("newest", "Newest", &[])
  };
  let models = vec![model("b", "B", &[]), model("astra-6", "Astra 6", &[]), newest];
  office.cast.lists(CODEX, models.clone());
  office.cast.lists(&other, models.clone());
  let team = another_codex(&office, "Team").await;
  office.cast.lists(&team, models);
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, never_begins());
  office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;
  in_time(room.stop_helper(1)).await;

  office.shows_usage(CODEX, used_up(None)).await;
  office.shows_usage(&other, used_up(Some("Astra"))).await;
  office.cast.plays(&other, says("h", "Done."));
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let gives = async |more| stage.uses("delegate", gives("Codex", "docs", more)).await;
      for (more, reason, free) in [
        (json!({}), "The account is at its limit.", "Free: `Work`, `Team`."),
        (
          json!({"helper": 1}),
          "The account is at its limit.",
          "Free: `Work`, `Team`.",
        ),
        (
          json!({"account": "Work", "model": "astra-6"}),
          "The model is at its limit",
          "Free: `Team`.",
        ),
        (
          json!({"account": "Work", "model": "newest"}),
          "The model is at its limit",
          "Free: `Team`.",
        ),
      ] {
        let answer = gives(more).await;
        for part in ["It can be used again at ", free] {
          assert!(answer.text.contains(part), "{}", answer.text);
        }
        refused(answer, reason);
      }
      succeeds(gives(json!({"account": "Work"})).await);
    }),
  );
  say(&room, "Again.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, &other).len(), 1);
  assert_eq!(given_to(&office, CODEX).len(), 1);

  office.shows_usage(&team, used_up(None)).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let order = gives("Codex", "docs", json!({"account": "Work", "model": "astra-6"}));
      let answer = stage.uses("delegate", order).await;
      assert!(!answer.text.contains("`Main`"), "{}", answer.text);
      assert!(!answer.text.contains("`Team`"), "{}", answer.text);
      refused(answer, NONE_IS_FREE);
    }),
  );
  say(&room, "Once more.", CLAUDE).await;
  screen.done().await;

  office.cast.plays(CODEX, never_begins());
  room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap();
  until(|| given_to(&office, CODEX).len() == 2).await;
  in_time(room.stop_helper(1)).await;
}

#[tokio::test]
async fn helper_kept_from_an_account_is_taken_as_ordered_by_those_that_are_named_as_free() {
  let office = Office::new(&[]).await;
  let b = model("b", "B", &[]);
  let wanted = |efforts| vec![b.clone(), model("astra", "Astra", efforts)];
  office.cast.lists(CODEX, wanted(&["high"]));
  let without_model = another_codex(&office, "Work").await;
  office.cast.lists(&without_model, vec![b.clone()]);
  let without_effort = another_codex(&office, "Team").await;
  office.cast.lists(&without_effort, wanted(&["low"]));
  let fitting = another_codex(&office, "Spare").await;
  office.cast.lists(&fitting, wanted(&["high"]));
  office.shows_usage(CODEX, used_up(None)).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(&fitting, says("h", "Done."));
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let mut order = gives("Codex", "docs", json!({"model": "astra", "effort": "high"}));
      refused(stage.uses("delegate", order.clone()).await, "Free: `Spare`.");
      for (account, reason) in [("Work", "has no model"), ("Team", "has no effort")] {
        order["account"] = json!(account);
        refused(stage.uses("delegate", order.clone()).await, reason);
      }
      order["account"] = json!("Spare");
      succeeds(stage.uses("delegate", order).await);
    }),
  );
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  let given = given_to(&office, &fitting).pop().unwrap();
  assert_eq!(
    (given.model.as_deref(), given.effort.as_deref()),
    (Some("astra"), Some("high"))
  );
}

#[tokio::test]
async fn delegate_refused_for_want_of_money_names_only_accounts_that_are_free() {
  let office = Office::new(&[]).await;
  let used = second_codex(&office).await;
  office.shows_usage(&used, used_up(None)).await;
  let last = another_codex(&office, "Spare").await;
  for account in [&used, &last] {
    office.cast.lists(account, vec![model("b", "B", &[])]);
  }
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  for free in ["Free: `Spare`.", NONE_IS_FREE] {
    if free == NONE_IS_FREE {
      office.shows_usage(&last, used_up(None)).await;
    }
    let cast = office.cast.clone();
    office.cast.plays(
      CLAUDE,
      scene(async move |stage: Stage| {
        for more in [json!({}), json!({"account": "Main"})] {
          cast.cannot_read_models(CODEX, || AgentError::OutOfMoney { agent: "Codex".into() });
          let answer = stage.uses("delegate", gives("Codex", "docs", more)).await;
          assert!(answer.text.contains("no money left"), "{}", answer.text);
          for other in ["`Work`", "Accounts in order"] {
            assert!(!answer.text.contains(other), "{}", answer.text);
          }
          refused(answer, free);
        }
      }),
    );
    say(&room, "Go.", CLAUDE).await;
    assert!(helped(&screen.done().await).is_empty());
  }
}

#[tokio::test]
async fn helper_that_meets_its_limit_at_work_names_only_accounts_that_take_the_same_order() {
  for (background, is_one_free) in [(false, true), (false, false), (true, true), (true, false)] {
    let office = Office::new(&[]).await;
    let wanted = vec![model("astra", "Astra", &["high"])];
    office.cast.lists(CODEX, wanted.clone());
    let without_model = another_codex(&office, "Work").await;
    office.cast.lists(&without_model, vec![model("b", "B", &[])]);
    let at_limit = another_codex(&office, "Team").await;
    office.cast.lists(&at_limit, wanted.clone());
    office.shows_usage(&at_limit, used_up(None)).await;
    let last = another_codex(&office, "Spare").await;
    office.cast.lists(&last, wanted);
    if !is_one_free {
      office.shows_usage(&last, used_up(None)).await;
    }
    let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
    let later = SystemTime::now() + Duration::from_secs(3600);
    office.cast.plays(CODEX, is_at_limit(Some(later)));
    let (tell, answered) = tokio::sync::oneshot::channel();
    office.cast.plays(
      CLAUDE,
      scene(async move |stage: Stage| {
        let more = json!({"model": "astra", "effort": "high", "background": background});
        let answer = stage.uses("delegate", gives("Codex", "docs", more)).await;
        assert_eq!(answer.failed, !background, "{}", answer.text);
        if !background {
          let list = succeeds(stage.uses("helpers", json!({})).await);
          assert!(list.contains("at its limit") && !list.contains("`Work`"), "{list}");
        }
        tell.send(answer.text).unwrap();
      }),
    );
    office.cast.plays(CLAUDE, says("c", "I see."));
    say(&room, "Go.", CLAUDE).await;
    screen.done().await;
    let mut told = answered.await.unwrap();
    if background {
      screen.done().await;
      told = given_to(&office, CLAUDE).pop().unwrap().prompt;
    }
    let free = if is_one_free { "Free: `Spare`." } else { NONE_IS_FREE };
    for part in ["at its limit", "It can be used again at ", free] {
      assert!(told.contains(part), "{part} missing from {told}");
    }
    for other in ["`Work`", "`Team`", "Accounts in order"] {
      assert!(!told.contains(other), "{told}");
    }
    is_quiet(&room).await;
  }
}

#[tokio::test]
async fn helper_at_its_limit_never_names_its_own_account_as_free() {
  for gets_another in [false, true] {
    let office = Office::new(&[]).await;
    office.cast.tells_balance(CODEX);
    let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
    let go = CancellationToken::new();
    let goes = go.clone();
    office.cast.plays(
      CODEX,
      Box::new(move |stage: Stage| {
        Box::pin(async move {
          goes.cancelled().await;
          is_at_limit(None)(stage).await
        })
      }),
    );
    office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
    office.cast.plays(CLAUDE, says("c", "I see."));
    say(&room, "Go.", CLAUDE).await;
    screen.done().await;
    if gets_another {
      let other = second_codex(&office).await;
      office.shows_usage(&other, used_up(None)).await;
    }
    go.cancel();
    screen.done().await;
    let told = given_to(&office, CLAUDE).pop().unwrap().prompt;
    assert!(told.contains(NONE_IS_FREE), "{told}");
  }
}

#[tokio::test]
async fn helper_at_its_limit_can_be_stopped_while_the_other_accounts_are_looked_at() {
  let office = Office::new(&[]).await;
  second_codex(&office).await;
  let other = another_codex(&office, "Team").await;
  let (asked, _never) = office.cast.hold_next_list(&other);
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, is_at_limit(None));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
  office.cast.plays(CLAUDE, says("c", "I see."));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  in_time(asked).await.unwrap();
  in_time(room.stop_helper(1)).await;
  screen.done().await;
  let told = given_to(&office, CLAUDE).pop().unwrap().prompt;
  assert!(told.contains("for the look at them was interrupted."), "{told}");
  assert!(
    !told.contains("`Team`") && !told.contains("Accounts in order"),
    "{told}"
  );
}

#[tokio::test]
async fn helper_is_kept_from_a_used_up_model_that_only_the_list_knows_by_the_name_of_the_account() {
  let office = Office::new(&[]).await;
  let default = simpleharness_core::agent::Model {
    limited_as: Some("Opus".into()),
    ..model("default", "Default", &[])
  };
  office.cast.lists(CODEX, vec![default, model("sonnet", "Sonnet", &[])]);
  let begins_with = Change::AccountModel {
    account: CODEX.into(),
    model: Some("default".into()),
    effort: None,
  };
  office.change(begins_with).await;
  office.shows_usage(CODEX, used_up(Some("Opus"))).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, says("h", "Done."));
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let gives = async |more| stage.uses("delegate", gives("Codex", "docs", more)).await;
      refused(gives(json!({})).await, "The model is at its limit");
      succeeds(gives(json!({"model": "sonnet"})).await);
    }),
  );
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
}

fn documented_by_claude() -> AgentError {
  AgentError::ModelsUnsaid {
    agent: "Claude Code",
    documented: vec![
      model("default", "Default", &["low", "high"]),
      model("opus", "Opus", &["low", "high"]),
    ],
  }
}

#[tokio::test]
async fn delegate_takes_the_documented_models_if_claude_code_does_not_list_its_own() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(CLAUDE, vec![model("opus[1m]", "Opus", &["max"])]);
  for _ in 0..5 {
    office.cast.plays(CLAUDE, says("h", "Done."));
  }
  let cast = office.cast.clone();
  office.cast.plays(
    CODEX,
    scene(async move |stage: Stage| {
      let order = |more| gives("Claude Code", "review", more);
      succeeds(
        stage
          .uses("delegate", order(json!({"model":"opus[1m]","effort":"max"})))
          .await,
      );
      cast.cannot_read_models(CLAUDE, documented_by_claude);
      let page = succeeds(stage.uses("helpers", json!({"models":"Claude Code"})).await);
      assert!(page.contains("opus (Opus) [low,high]"), "{page}");
      succeeds(stage.uses("delegate", order(json!({"helper":1}))).await);
      succeeds(stage.uses("delegate", order(json!({}))).await);
      succeeds(stage.uses("delegate", order(json!({"helper":2}))).await);
      succeeds(
        stage
          .uses("delegate", order(json!({"helper":2,"model":"opus","effort":"high"})))
          .await,
      );
      for (more, why) in [
        (json!({"model":"missing"}), "opus (Opus) [low,high]"),
        (
          json!({"model":"opus","effort":"missing"}),
          "Available efforts: low, high",
        ),
      ] {
        refused(stage.uses("delegate", order(more)).await, why);
      }
    }),
  );
  say(&room, "Review.", CODEX).await;
  screen.done().await;
  let given = given_to(&office, CLAUDE);
  let choices: Vec<_> = given
    .iter()
    .map(|turn| (turn.model.as_deref(), turn.effort.as_deref()))
    .collect();
  assert_eq!(
    choices,
    [
      (Some("opus[1m]"), Some("max")),
      (Some("opus[1m]"), Some("max")),
      (Some("default"), None),
      (Some("default"), None),
      (Some("opus"), Some("high")),
    ]
  );
}

#[tokio::test]
async fn helper_goes_on_by_the_person_with_the_default_of_an_account_that_lists_no_models() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.cannot_read_models(CLAUDE, documented_by_claude);
  office.cast.plays(CLAUDE, never_begins());
  office.cast.plays(
    CODEX,
    hands_out(vec![gives("Claude Code", "docs", json!({"background":true}))]),
  );
  say(&room, "Go.", CODEX).await;
  screen.done().await;
  until(|| given_to(&office, CLAUDE).len() == 1).await;
  in_time(room.stop_helper(1)).await;
  office.cast.plays(CLAUDE, never_begins());
  room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap();
  until(|| given_to(&office, CLAUDE).len() == 2).await;
  in_time(room.stop_helper(1)).await;
  assert!(
    given_to(&office, CLAUDE)
      .iter()
      .all(|turn| turn.model.as_deref() == Some("default"))
  );
}

#[tokio::test]
async fn delegate_works_with_an_account_that_refuses_only_its_list_of_models() {
  let office = Office::new(&[]).await;
  let account = NewAccount {
    model: Some("own".into()),
    ..local_account("Main")
  };
  let id = office.parts.settings.change(Change::AddAccount(account)).await;
  let id = id.unwrap().unwrap();
  let refuses = || {
    AgentError::Failed(simpleharness_link::told!(
      "chat_api.refused",
      name = "Local",
      status = "403 Forbidden"
    ))
  };
  for account in [&*id, CODEX] {
    office.cast.cannot_read_models(account, refuses);
    for _ in 0..3 {
      office.cast.plays(account, says("h", "Done."));
    }
  }
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(
    CLAUDE,
    hands_out(vec![
      gives("Local", "one", json!({})),
      gives("Local", "one", json!({"helper":1})),
      gives("Local", "one", json!({"helper":1,"model":"typed","effort":"high"})),
      gives("Codex", "two", json!({})),
      gives("Codex", "two", json!({"helper":2,"effort":"low"})),
      gives("Codex", "two", json!({"helper":2,"model":"typed"})),
    ]),
  );
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  let choices = |account| {
    let given = given_to(&office, account).into_iter();
    given.map(|turn| (turn.model, turn.effort)).collect::<Vec<_>>()
  };
  let some = |text: &str| Some(text.to_owned());
  assert_eq!(
    choices(&id),
    [(some("own"), None), (some("own"), None), (some("typed"), some("high"))]
  );
  assert_eq!(
    choices(CODEX),
    [(None, None), (None, some("low")), (some("typed"), some("low"))]
  );
}

#[tokio::test]
async fn delegate_is_stopped_by_what_no_turn_could_work_with() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  type Problem = fn() -> AgentError;
  let cases: [(&str, Problem); 5] = [
    ("codex login", || AgentError::SignedOut {
      agent: "Codex",
      command: "codex login",
    }),
    ("refused the account key", || AgentError::KeyRefused {
      provider: "Codex".into(),
    }),
    ("not installed", || {
      AgentError::Process(ProcessError::NotFound {
        program: "codex".into(),
      })
    }),
    ("no money left", || AgentError::OutOfMoney { agent: "Codex".into() }),
    ("It can be used again at ", || AgentError::AtLimit {
      agent: "Codex".into(),
      model: None,
      until: Some(SystemTime::now() + Duration::from_secs(3600)),
    }),
  ];
  let cast = office.cast.clone();
  office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      for (why, error) in cases {
        cast.cannot_read_models(CODEX, error);
        let answer = stage.uses("delegate", gives("Codex", "docs", json!({}))).await;
        let is_of_a_limit = ["no money left", "It can be used again at "].contains(&why);
        assert_eq!(answer.text.contains(NONE_IS_FREE), is_of_a_limit, "{}", answer.text);
        refused(answer, why);
      }
    }),
  );
  say(&room, "Go.", CLAUDE).await;
  assert!(helped(&screen.done().await).is_empty());
  assert!(given_to(&office, CODEX).is_empty());
}

#[tokio::test]
async fn delegate_refuses_without_repeating_a_long_account_model_or_effort() {
  let office = Office::new(&[]).await;
  second_codex(&office).await;
  office
    .cast
    .lists(CODEX, vec![model("a", "A", &["low"]), model("b", "B", &[])]);
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let long = "n".repeat(10_000);
      for more in [
        json!({"account": long}),
        json!({"model": long}),
        json!({"model": "a", "effort": long}),
        json!({"model": "b", "effort": long}),
      ] {
        let answer = stage.uses("delegate", gives("Codex", "docs", more)).await;
        assert!(answer.failed && answer.text.len() < 1000, "{} bytes", answer.text.len());
      }
    }),
  );
  say(&room, "Go.", CLAUDE).await;
  assert!(helped(&screen.done().await).is_empty());
}

#[tokio::test]
async fn delegate_offers_and_takes_a_model_id_with_an_at_sign() {
  const MODEL: &str = "qwen3-8b@q4_k_m";
  let office = Office::new(&[("app/a.txt", "one")]).await;
  let id = office
    .parts
    .settings
    .change(Change::AddAccount(local_account("Main")))
    .await
    .unwrap()
    .unwrap();
  office.cast.lists(&id, vec![model(MODEL, MODEL, &[])]);
  office.cast.plays(
    &id,
    scene(async |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path":"a.txt"})).await);
      stage.step(Step::Text("Read.".into())).await;
    }),
  );
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let page = succeeds(stage.uses("helpers", json!({"models":"Local"})).await);
      assert!(page.contains("qwen3-8b@q4_k_m [any]"), "{page}");
      let order = gives("Local", "review", json!({"model":MODEL}));
      let answer = succeeds(stage.uses("delegate", order).await);
      assert!(answer.contains("model `qwen3-8b@q4_k_m`"), "{answer}");
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, &id)[0].model.as_deref(), Some(MODEL));
  let log = office.log(room.chat().id());
  let read = log.iter().find(|record| record.tool == "read_file").unwrap();
  assert_eq!(read.model.as_deref(), Some(MODEL));
}

#[tokio::test]
async fn delegate_rejects_a_late_effort_change_after_an_account_and_model_switch() {
  let office = Office::new(&[]).await;
  let other = second_codex(&office).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  for account in [CODEX, &other] {
    office.cast.lists(
      account,
      vec![model("a", "A", &["low", "high"]), model("b", "B", &["low", "high"])],
    );
  }
  office.cast.plays(CODEX, says("first", "Previous findings."));
  office.cast.plays(&other, says("second", "Switched."));
  office.cast.plays(&other, says("second", "Done."));
  let cast = office.cast.clone();
  office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      let order = |args| gives("Codex", "review", args);
      succeeds(stage.uses("delegate", order(json!({"model":"a","effort":"low"}))).await);
      let (asked, release) = cast.hold_next_list(CODEX);
      let first = stage.uses("delegate", order(json!({"helper":1,"effort":"high"})));
      let second = async {
        in_time(asked).await.unwrap();
        succeeds(
          stage
            .uses("delegate", order(json!({"helper":1,"account":"Work","model":"b"})))
            .await,
        );
        release.send(()).unwrap();
      };
      let (late, ()) = tokio::join!(first, second);
      refused(late, "newer turn");
      let answer = succeeds(stage.uses("delegate", order(json!({"helper":1,"effort":"high"}))).await);
      assert!(answer.contains("account `Work`, model `b`, effort `high`"), "{answer}");
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, CODEX).len(), 1);
  let turns = given_to(&office, &other);
  assert_eq!(turns.len(), 2);
  assert_eq!(turns[0].session, None);
  assert!(turns[0].prompt.contains("Previous findings."), "{}", turns[0].prompt);
  assert_eq!(turns[1].session.as_deref(), Some("second"));
  assert_eq!(turns[1].model.as_deref(), Some("b"));
  assert_eq!(turns[1].effort.as_deref(), Some("high"));
}

#[tokio::test]
async fn delegate_lists_validates_and_remembers_the_model_of_each_helper() {
  let office = Office::new(&[]).await;
  let (room, mut screen, goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(
    CODEX,
    vec![
      model("small", "Small", &["low"]),
      model("gpt-6.3-astra", "GPT-6.3-Astra", &["low", "high"]),
    ],
  );
  for _ in 0..4 {
    office.cast.plays(CODEX, says("session", "Done."));
  }
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let description = || {
        let tools = stage.turn.tools.definitions();
        let tool = tools.iter().find(|tool| tool.name == "delegate").unwrap();
        tool.parameters["properties"]["model"]["description"]
          .as_str()
          .unwrap()
          .to_owned()
      };
      assert!(description().contains("Codex: not yet listed"));
      let list = succeeds(stage.uses("helpers", json!({"models":"Codex"})).await);
      let line = "gpt-6.3-astra (GPT-6.3-Astra) [low,high]";
      assert!(list.contains(line) && description().contains(line), "{list}");
      let order = |more| gives("Codex", "review", more);
      refused(
        stage
          .uses("delegate", order(json!({"model":"GPT-6.3-Astra", "worktree":true})))
          .await,
        line,
      );
      refused(
        stage
          .uses(
            "delegate",
            order(json!({"model":"small","effort":"high","background":true})),
          )
          .await,
        "Available efforts: low",
      );
      refused(
        stage.uses("delegate", order(json!({"effort":" "}))).await,
        "`effort` is empty",
      );
      let said = succeeds(
        stage
          .uses("delegate", order(json!({"model":"gpt-6.3-astra","effort":"high"})))
          .await,
      );
      assert!(
        said.contains("Helper 1 (`Codex`, model `gpt-6.3-astra`, effort `high`)"),
        "{said}"
      );
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  let seen = screen.done().await;
  assert_eq!(
    helped(&seen)
      .iter()
      .filter(|news| matches!(news.what, HelperNews::Begun { .. }))
      .count(),
    1
  );
  is_quiet(&room).await;
  let id = room.chat().id();
  drop((room, screen, goes_on));
  let room = office.open(id).await;
  let mut screen = Screen::of(&room);
  screen.done().await;
  office.cast.plays(
    CLAUDE,
    hands_out(vec![
      gives("Codex", "again", json!({"helper":1})),
      gives("Codex", "switch", json!({"helper":1, "model":"small"})),
      gives("Codex", "effort", json!({"helper":1, "effort":"low"})),
    ]),
  );
  say(&room, "Continue.", CLAUDE).await;
  screen.done().await;
  let given = given_to(&office, CODEX);
  let choices: Vec<_> = given
    .iter()
    .map(|turn| (turn.model.as_deref(), turn.effort.as_deref(), turn.session.as_deref()))
    .collect();
  assert_eq!(
    choices,
    [
      (Some("gpt-6.3-astra"), Some("high"), None),
      (Some("gpt-6.3-astra"), Some("high"), Some("session")),
      (Some("small"), None, Some("session")),
      (Some("small"), Some("low"), Some("session")),
    ]
  );
}

#[tokio::test]
async fn helper_keeps_the_default_it_started_with_when_the_settings_change() {
  let office = Office::new(&[("app/a.txt", "one")]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office
    .cast
    .lists(CODEX, vec![model("a", "A", &[]), model("b", "B", &[])]);
  office.cast.plays(
    CODEX,
    scene(async |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path":"a.txt"})).await);
      stage.step(Step::Text("Read.".into())).await;
    }),
  );
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let answer = succeeds(stage.uses("delegate", gives("Codex", "review", json!({}))).await);
      assert!(answer.contains("model `a`"), "{answer}");
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  let news = helped(&screen.done().await);
  let HelperNews::Begun { by, .. } = &news[0].what else {
    panic!()
  };
  assert_eq!(by.model.as_deref(), Some("a"));
  let log = office.log(room.chat().id());
  assert!(
    log
      .iter()
      .any(|record| record.tool == "read_file" && record.model.as_deref() == Some("a"))
  );
  office
    .change(Change::AccountModel {
      account: CODEX.into(),
      model: Some("b".into()),
      effort: None,
    })
    .await;
  office.cast.plays(CODEX, says("h", "Done."));
  office
    .cast
    .plays(CLAUDE, hands_out(vec![gives("Codex", "again", json!({"helper":1}))]));
  say(&room, "Continue.", CLAUDE).await;
  screen.done().await;
  let turns = given_to(&office, CODEX);
  assert_eq!(turns.len(), 2);
  assert!(turns.iter().all(|turn| turn.model.as_deref() == Some("a")));
}

#[tokio::test]
async fn helper_uses_the_providers_default_even_when_it_is_not_first_in_the_list() {
  let office = Office::new(&[]).await;
  let api = NewAccount {
    name: "Main".into(),
    agent: simpleharness_link::settings::deepseek(),
    key: Some(Typed::new("a-key")),
    model: None,
    effort: None,
  };
  let account = office
    .parts
    .settings
    .change(Change::AddAccount(api))
    .await
    .unwrap()
    .unwrap();
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(
    CLAUDE,
    vec![model("opus", "Opus", &[]), model("default", "Default", &[])],
  );
  office.cast.lists(&account, vec![model("other", "Other", &[])]);
  office.cast.plays(CLAUDE, says("claude", "Done."));
  office.cast.plays(&account, says("api", "Done."));
  office.cast.plays(
    CODEX,
    hands_out(vec![
      gives("Claude Code", "one", json!({})),
      gives("DeepSeek", "two", json!({})),
    ]),
  );
  say(&room, "Review.", CODEX).await;
  screen.done().await;
  assert_eq!(given_to(&office, CLAUDE)[0].model.as_deref(), Some("default"));
  assert_eq!(given_to(&office, &account)[0].model.as_deref(), Some("deepseek-flash"));
}

#[tokio::test]
async fn helper_can_no_longer_use_a_model_that_has_gone_from_the_account() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(CLAUDE, vec![model("opus", "Opus", &["high"])]);
  office.cast.plays(CLAUDE, says("h", "Good."));
  office.cast.plays(
    CODEX,
    hands_out(vec![gives(
      "Claude Code",
      "review",
      json!({"model":"opus","effort":"high"}),
    )]),
  );
  say(&room, "Review.", CODEX).await;
  screen.done().await;
  office.cast.lists(CLAUDE, vec![model("sonnet", "Sonnet", &[])]);
  office.cast.plays(
    CODEX,
    scene(async |stage: Stage| {
      let order = gives("Claude Code", "review", json!({"helper":1}));
      refused(stage.uses("delegate", order).await, "sonnet (Sonnet)");
      let order = gives(
        "Claude Code",
        "review",
        json!({"helper":1,"model":"sonnet","effort":"high"}),
      );
      refused(stage.uses("delegate", order).await, "none (omit effort)");
    }),
  );
  say(&room, "Continue.", CODEX).await;
  assert!(helped(&screen.done().await).is_empty());
  assert_eq!(given_to(&office, CLAUDE).len(), 1);
}

#[tokio::test]
async fn delegate_and_helpers_resolve_private_aliases_and_log_distinct_accounts() {
  let office = Office::new(&[("app/a.txt", "one")]).await;
  let mut ids = Vec::new();
  for (name, model_id, calls) in [
    ("team@a.example", "one", 2),
    ("team@b.example", "two", 1),
    ("[private]", "three", 1),
  ] {
    let id = office
      .parts
      .settings
      .change(Change::AddAccount(local_account(name)))
      .await
      .unwrap()
      .unwrap();
    office.cast.lists(&id, vec![model(model_id, model_id, &[])]);
    for _ in 0..calls {
      office.cast.plays(
        &id,
        scene(async |stage: Stage| {
          succeeds(stage.uses("read_file", json!({"path":"a.txt"})).await);
          stage.step(Step::Text("Read.".into())).await;
        }),
      );
    }
    ids.push(id);
  }
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let (send, labels) = tokio::sync::oneshot::channel();
  office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      let tools = stage.turn.tools.definitions();
      let delegate = tools.iter().find(|tool| tool.name == "delegate").unwrap();
      let description = delegate.parameters["properties"]["model"]["description"]
        .as_str()
        .unwrap();
      assert!(!description.contains("team@"));
      let names: Vec<_> = description
        .lines()
        .filter_map(|row| {
          let (name, _) = row.strip_prefix("Local / `")?.split_once("`: ")?;
          Some(name.to_owned())
        })
        .collect();
      assert_eq!(names.len(), 3, "{description}");
      assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), 3);
      assert_ne!(names[2], "[private]");
      for (name, label, id) in [
        (names[0].as_str(), &names[0], "one"),
        (names[1].as_str(), &names[1], "two"),
        (names[2].as_str(), &names[2], "three"),
        ("team@a.example", &names[0], "one"),
      ] {
        let page = succeeds(stage.uses("helpers", json!({"models":"Local","account":name})).await);
        assert!(
          page.contains(&format!("account `{label}`")) && page.contains(&format!("{id} [any]")),
          "{page}"
        );
        assert!(!page.contains("team@"));
        let task = gives("Local", "review", json!({"account":name,"model":id}));
        let reply = succeeds(stage.uses("delegate", task).await);
        assert!(
          reply.contains(&format!("account `{label}`")) && !reply.contains("team@"),
          "{reply}"
        );
      }
      send.send(names).unwrap();
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  let labels = labels.await.unwrap();
  let mut read_by = BTreeSet::new();
  for record in office.log(room.chat().id()) {
    assert!(!record.arguments.to_string().contains("team@"));
    if record.tool == "read_file" {
      read_by.insert(record.account.unwrap());
    }
  }
  assert_eq!(read_by, labels.into_iter().collect());
  assert_eq!(
    ids.iter().map(|id| given_to(&office, id).len()).collect::<Vec<_>>(),
    [2, 1, 1]
  );
}

#[tokio::test]
async fn helpers_and_delegate_offer_other_accounts_without_disclosing_connection_details() {
  let office = Office::new(&[]).await;
  let id = office
    .parts
    .settings
    .change(Change::AddAccount(local_account("Main")))
    .await
    .unwrap()
    .unwrap();
  office.change(Change::AddAccount(local_account("Backup"))).await;
  office.cast.unreachable(&id);
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      for reply in [
        stage.uses("helpers", json!({"models":"Local"})).await,
        stage
          .uses(
            "delegate",
            gives("Local", "review", json!({"account":"Main","model":"review"})),
          )
          .await,
      ] {
        assert!(reply.failed);
        assert!(
          reply.text.contains("could not be reached") && reply.text.contains("`Main`, `Backup`"),
          "{}",
          reply.text
        );
        assert!(!reply.text.contains("127.0.0.1") && !reply.text.contains("private"));
      }
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  assert!(given_to(&office, &id).is_empty());
}

#[tokio::test]
async fn helpers_and_delegate_list_safe_model_ids_without_private_provider_metadata() {
  let office = Office::new(&[]).await;
  let id = office
    .parts
    .settings
    .change(Change::AddAccount(local_account("Main")))
    .await
    .unwrap()
    .unwrap();
  office.cast.lists(
    &id,
    vec![
      model("short", "person@example.org", &["high", "https://example.org/effort"]),
      model("other", "https://example.org/model", &[]),
      model("id@example.org", "Private", &[]),
    ],
  );
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let page = succeeds(stage.uses("helpers", json!({"models":"Local"})).await);
      let tools = stage.turn.tools.definitions();
      let delegate = tools.iter().find(|tool| tool.name == "delegate").unwrap();
      let description = delegate.parameters["properties"]["model"]["description"]
        .as_str()
        .unwrap();
      let missing = stage
        .uses("delegate", gives("Local", "review", json!({"model":"missing"})))
        .await;
      assert!(missing.failed);
      let order = gives("Local", "review", json!({"model":"short","effort":"missing"}));
      let effort = stage.uses("delegate", order).await;
      assert!(
        effort.failed && effort.text.contains("short [high]") && !effort.text.contains("example.org"),
        "{}",
        effort.text
      );
      for text in [page.as_str(), description, missing.text.as_str()] {
        assert!(!text.contains("example.org"), "{text}");
        assert!(text.contains("short [high]") && text.contains("other [any]"), "{text}");
      }
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
}

fn local_account(name: &str) -> NewAccount {
  NewAccount {
    name: name.into(),
    agent: AgentKind::Api {
      name: "Local".into(),
      address: "http://127.0.0.1/".parse().unwrap(),
      images: false,
    },
    key: Some(Typed::new("a-key")),
    model: None,
    effort: None,
  }
}

#[tokio::test]
async fn delegate_and_helpers_resolve_private_api_and_account_addresses() {
  let office = Office::new(&[]).await;
  let id = review_account(&office, "https://private.example.org", "192.0.2.81:8080").await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(&id, says("h", "Reviewed."));
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let definition = || {
        stage
          .turn
          .tools
          .definitions()
          .into_iter()
          .find(|tool| tool.name == "delegate")
          .unwrap()
          .parameters
      };
      let clean = |text: &str| assert!(!text.contains("example.org") && !text.contains("192.0.2.81"), "{text}");
      let before = definition();
      clean(&before.to_string());
      let properties = &before["properties"];
      let agent = properties["agent"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .find(|name| name.starts_with("API "))
        .unwrap();
      let description = properties["model"]["description"].as_str().unwrap();
      let prefix = format!("{agent} / `");
      let (account, _) = description
        .lines()
        .find_map(|row| row.strip_prefix(&prefix)?.split_once("`: "))
        .unwrap();
      assert_ne!(account, "Backup");
      let page = succeeds(stage.uses("helpers", json!({"models":agent, "account":account})).await);
      clean(&page);
      assert!(
        page.contains(agent) && page.contains(account) && page.contains("review (Review) [high]"),
        "{page}"
      );
      let cached = definition().to_string();
      clean(&cached);
      assert!(cached.contains("review (Review) [high]"));
      let order = |id| gives(agent, "review", json!({"account":account,"model":id}));
      let missing = stage.uses("delegate", order("missing")).await;
      clean(&missing.text);
      refused(missing, "review (Review) [high]");
      let reply = succeeds(stage.uses("delegate", order("review")).await);
      clean(&reply);
      assert!(reply.contains(agent) && reply.contains(account), "{reply}");
      clean(&succeeds(stage.uses("helpers", json!({})).await));
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, &id).len(), 1);
}

async fn review_account(office: &Office, agent: &str, name: &str) -> String {
  let api = AgentKind::Api {
    name: agent.into(),
    address: "http://127.0.0.1/".parse().unwrap(),
    images: false,
  };
  let account = NewAccount {
    agent: api.clone(),
    ..local_account(name)
  };
  let id = office
    .parts
    .settings
    .change(Change::AddAccount(account))
    .await
    .unwrap()
    .unwrap();
  office
    .change(Change::AddAccount(NewAccount {
      agent: api,
      ..local_account("Backup")
    }))
    .await;
  office.cast.lists(&id, vec![model("review", "Review", &["high"])]);
  id
}

fn offered_review(stage: &Stage) -> (String, String) {
  let tools = stage.turn.tools.definitions();
  let tool = tools.iter().find(|tool| tool.name == "delegate").unwrap();
  let description = tool.parameters["properties"]["model"]["description"].as_str().unwrap();
  let row = description
    .lines()
    .find(|line| line.starts_with("Local /") || line.starts_with("API "))
    .unwrap();
  let (agent, rest) = row.split_once(" / `").unwrap();
  let (account, _) = rest.split_once("`: ").unwrap();
  assert!(
    tool.parameters["properties"]["agent"]["enum"]
      .as_array()
      .unwrap()
      .iter()
      .any(|value| value == agent)
  );
  (agent.into(), account.into())
}

#[tokio::test]
async fn delegate_keeps_names_from_discovery_even_without_a_helper_turn() {
  let office = Office::new(&[]).await;
  let id = review_account(&office, "Local", "Studio").await;
  let (room, mut screen, goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      assert_eq!(offered_review(&stage), ("Local".into(), "Studio".into()));
    }),
  );
  say(&room, "List.", CLAUDE).await;
  screen.done().await;
  is_quiet(&room).await;
  let chat = room.chat().id();
  drop((room, screen, goes_on));

  office
    .change(Change::RenameAccount {
      account: id.clone(),
      name: "First".into(),
    })
    .await;
  let replacement = office
    .parts
    .settings
    .change(Change::AddAccount(local_account("Studio")))
    .await
    .unwrap()
    .unwrap();
  office
    .cast
    .lists(&replacement, vec![model("review", "Replacement", &[])]);
  let room = office.open(chat).await;
  let mut screen = Screen::of(&room);
  screen.done().await;
  office.cast.plays(&id, says("h", "Done."));
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      assert_eq!(offered_review(&stage), ("Local".into(), "First".into()));
      let task = gives("Local", "review", json!({"account":"Studio","model":"review"}));
      let reply = succeeds(stage.uses("delegate", task).await);
      assert!(reply.contains("account `First`"), "{reply}");
    }),
  );
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, &id).len(), 1);
  assert!(given_to(&office, &replacement).is_empty());
}

#[tokio::test]
async fn helper_can_resume_by_the_alias_in_its_background_notice_after_reopening() {
  let office = Office::new(&[]).await;
  let id = review_account(&office, "https://private.example.org", "team@example.org").await;
  let (room, mut screen, goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  office.cast.plays(&id, waits_for(&go, "Done.".into()));
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let (agent, account) = offered_review(&stage);
      let task = gives(
        &agent,
        "review",
        json!({"account":account, "model":"review", "background":true}),
      );
      succeeds(stage.uses("delegate", task).await);
    }),
  );
  office.cast.plays(CLAUDE, says("c", "Read."));
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  go.cancel();
  screen.done().await;
  is_quiet(&room).await;
  let chat = room.chat().id();
  let prompt = &given_to(&office, CLAUDE)[1].prompt;
  let (_, names) = prompt.split_once("(`API ").unwrap();
  let (agent, names) = names.split_once("`, account `").unwrap();
  let agent = format!("API {agent}");
  let account = names.split_once('`').unwrap().0.to_owned();

  let settings = office.parts.settings.now();
  let backup = settings.accounts.iter().find(|a| a.name == "Backup").unwrap();
  office
    .change(Change::RenameAccount {
      account: backup.id.clone(),
      name: account.clone(),
    })
    .await;
  office
    .cast
    .lists(&backup.id, vec![model("review", "Backup model", &["high"])]);
  let other = office
    .parts
    .settings
    .change(Change::AddAccount(NewAccount {
      agent: AgentKind::Api {
        name: agent.clone(),
        address: "http://127.0.0.1/".parse().unwrap(),
        images: false,
      },
      ..local_account(&account)
    }))
    .await
    .unwrap()
    .unwrap();
  office.cast.lists(&other, vec![model("review", "Other API", &["high"])]);
  let resume = |agent: String, account: String| {
    scene(async move |stage: Stage| {
      assert_eq!(offered_review(&stage), (agent.clone(), account.clone()));
      let page = succeeds(stage.uses("helpers", json!({"models":agent,"account":account})).await);
      assert!(page.contains("review (Review)") && page.contains("`Backup`"), "{page}");
      let status = succeeds(stage.uses("helpers", json!({})).await);
      assert!(status.contains(&agent) && status.contains(&account), "{status}");
      let task = gives(&agent, "again", json!({"account":account, "helper":1}));
      succeeds(stage.uses("delegate", task).await);
    })
  };
  office.cast.plays(&id, says("h", "Again."));
  office.cast.plays(CLAUDE, resume(agent.clone(), account.clone()));
  say(&room, "Continue.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, &id).len(), 2);
  is_quiet(&room).await;
  drop((room, screen, goes_on));

  let room = office.open(chat).await;
  let mut screen = Screen::of(&room);
  screen.done().await;
  let notices = of_helpers(&screen.done().await);
  assert_eq!(notices[0].agent_alias.as_ref(), Some(&agent));
  assert_eq!(notices[0].account_name.as_ref(), Some(&account));
  screen.done().await;
  office.cast.plays(&id, says("h", "Once more."));
  office.cast.plays(CLAUDE, resume(agent.clone(), account.clone()));
  say(&room, "Again.", CLAUDE).await;
  screen.done().await;
  assert_eq!(given_to(&office, &id).len(), 3);

  office.change(Change::RemoveAccount(id)).await;
  office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      let task = gives(&agent, "missing", json!({"account":account, "helper":1}));
      refused(stage.uses("delegate", task).await, "no account with that name");
      refused(
        stage.uses("helpers", json!({"models":agent,"account":account})).await,
        "no account with that name",
      );
    }),
  );
  say(&room, "Do not switch.", CLAUDE).await;
  screen.done().await;
  assert!(given_to(&office, &backup.id).is_empty());
  assert!(given_to(&office, &other).is_empty());
}

fn check_failure(text: &str, agent: &str, account: &str, reason: &str) {
  for wanted in [agent, account, reason, "`Backup`"] {
    assert!(text.contains(wanted), "{wanted} missing from {text}");
  }
  for hidden in [
    "example.org",
    "://",
    "SyntheticKey",
    "@",
    "[private]",
    "The helper failed.",
  ] {
    assert!(!text.contains(hidden), "{text}");
  }
  if reason == "at its limit" {
    assert!(
      text.contains("It can be used again at ") && text.contains("2099"),
      "{text}"
    );
  }
}

#[tokio::test]
async fn delegate_explains_helper_failures_for_named_and_aliased_accounts() {
  use simpleharness_link::told;
  const ADDRESS: &str = "https://private.example.org";
  type Problem = fn(&'static str) -> AgentError;
  let cases: &[(&str, Problem)] = &[
    ("signed out", |agent| AgentError::SignedOut {
      agent,
      command: "login",
    }),
    ("refused the account key", |agent| AgentError::KeyRefused {
      provider: agent.into(),
    }),
    ("could not be reached", |name| {
      AgentError::Failed(told!(
        "chat_api.not_reached",
        name,
        address = ADDRESS,
        why = "SyntheticKey"
      ))
    }),
    ("not installed", |_| {
      AgentError::Process(ProcessError::NotFound {
        program: ADDRESS.into(),
      })
    }),
    ("too old", |_| {
      AgentError::Failed(told!(
        "codex.too_old",
        version = "1",
        oldest = "2",
        path = "SyntheticKey"
      ))
    }),
    ("model is unavailable", |agent| {
      AgentError::Failed(told!("helper.no_model", agent, model = "m", models = ADDRESS))
    }),
    ("effort is unavailable", |_| {
      AgentError::Failed(told!("helper.no_effort", model = "m", effort = "x", efforts = ADDRESS))
    }),
    ("model is unavailable", |_| {
      AgentError::Failed(told!("codex.no_such_model", model = "retired@v1"))
    }),
    ("effort is unavailable", |_| {
      AgentError::Failed(told!(
        "codex.no_such_effort",
        model = "m",
        effort = "retired@v1",
        efforts = "high"
      ))
    }),
    ("no longer available", |_| AgentError::Failed(told!("account.gone"))),
    ("at its limit", |agent| AgentError::AtLimit {
      agent: agent.into(),
      model: None,
      until: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(4_080_000_000)),
    }),
  ];
  for (name, account_name) in [
    ("Local", "Studio"),
    (ADDRESS, "team@example.org"),
    ("[private]", "Studio"),
  ] {
    for background in [false, true] {
      let office = Office::new(&[]).await;
      let id = review_account(&office, name, account_name).await;
      let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
      for &(reason, problem) in cases {
        let go = CancellationToken::new();
        let start = go.clone();
        office.cast.plays(
          &id,
          Box::new(move |_: Stage| {
            Box::pin(async move {
              if background {
                start.cancelled().await;
              }
              Err(problem(name))
            })
          }),
        );
        let cast = office.cast.clone();
        let selected = id.clone();
        let (send, receive) = tokio::sync::oneshot::channel();
        office.cast.plays(
          CLAUDE,
          scene(async move |stage: Stage| {
            let (agent, account) = offered_review(&stage);
            let order = gives(
              &agent,
              "review",
              json!({"account":account, "model":"review", "background":background}),
            );
            if ["signed out", "refused the account key", "not installed"].contains(&reason) {
              cast.refuse_once(&selected, problem(name));
              let refused = stage.uses("delegate", order.clone()).await;
              assert!(refused.failed);
              check_failure(&refused.text, &agent, &account, reason);
            }
            let reply = stage.uses("delegate", order).await;
            assert_eq!(reply.failed, !background, "{}", reply.text);
            if background {
              assert!(
                reply.text.contains(&agent) && reply.text.contains(&account),
                "{}",
                reply.text
              );
            } else {
              check_failure(&reply.text, &agent, &account, reason);
            }
            send.send((agent, account)).unwrap();
          }),
        );
        if background {
          office.cast.plays(CLAUDE, says("c", "Read."));
        }
        say(&room, "Review.", CLAUDE).await;
        screen.done().await;
        let (agent, account) = receive.await.unwrap();
        if background {
          go.cancel();
          let heard = of_helpers(&screen.done().await);
          assert_eq!(heard[0].by.agent, name);
          assert_eq!(heard[0].by.account, id);
          check_failure(
            &given_to(&office, CLAUDE).last().unwrap().prompt,
            &agent,
            &account,
            reason,
          );
        }
      }
      office.cast.plays(
        CLAUDE,
        scene(async move |stage: Stage| {
          let (agent, account) = offered_review(&stage);
          for (args, reason) in [
            (json!({"account":"Missing"}), "no account with that name"),
            (json!({"account":account,"model":"missing"}), "has no model"),
            (
              json!({"account":account,"model":"review","effort":"invalid"}),
              "has no effort",
            ),
            (json!({"account":account,"model":"review"}), "at its limit"),
          ] {
            let mut task = gives(&agent, "next", args);
            task["background"] = json!(background);
            let reply = stage.uses("delegate", task).await;
            assert!(reply.failed);
            check_failure(&reply.text, &agent, &account, reason);
          }
        }),
      );
      say(&room, "Try again.", CLAUDE).await;
      screen.done().await;
      assert_eq!(given_to(&office, &id).len(), cases.len());
    }
  }
}

#[tokio::test]
async fn helper_keeps_private_defaults_for_execution_only() {
  const MODEL: &str = "id@example.org";
  const EFFORT: &str = "https://example.org/effort";
  let office = Office::new(&[("app/a.txt", "one")]).await;
  let account = NewAccount {
    model: Some(MODEL.into()),
    effort: Some(EFFORT.into()),
    ..local_account("Main")
  };
  let id = office
    .parts
    .settings
    .change(Change::AddAccount(account))
    .await
    .unwrap()
    .unwrap();
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(&id, vec![model(MODEL, MODEL, &[EFFORT])]);
  office.cast.plays(
    &id,
    scene(async |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path":"a.txt"})).await);
      stage.step(Step::Text("Read.".into())).await;
    }),
  );
  let go = CancellationToken::new();
  office.cast.plays(&id, waits_for(&go, "Reviewed.".into()));
  office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      let review = gives("Local", "review", json!({}));
      let again = gives(
        "Local",
        "check",
        json!({"background":true,"model":MODEL,"effort":EFFORT}),
      );
      for reply in [
        stage.uses("delegate", review).await,
        stage.uses("delegate", again).await,
        stage.uses("helpers", json!({})).await,
      ] {
        let answer = succeeds(reply);
        assert!(
          answer.contains("model id withheld, effort id withheld") && !answer.contains("example.org"),
          "{answer}"
        );
      }
    }),
  );
  office.cast.plays(CLAUDE, says("c", "Done."));
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  go.cancel();
  screen.done().await;
  let notice = &given_to(&office, CLAUDE)[1].prompt;
  assert!(
    notice.contains("model id withheld, effort id withheld") && !notice.contains("example.org"),
    "{notice}"
  );
  let turns = given_to(&office, &id);
  assert_eq!(turns.len(), 2);
  for turn in turns {
    assert_eq!(turn.model.as_deref(), Some(MODEL));
    assert_eq!(turn.effort.as_deref(), Some(EFFORT));
  }
  let log = office.log(room.chat().id());
  assert!(!serde_json::to_string(&log).unwrap().contains("example.org"));
  let read = log.iter().find(|record| record.tool == "read_file").unwrap();
  assert!(read.model.is_none());
  assert!(read.effort.is_none());
}

#[tokio::test]
async fn helper_uses_the_exact_api_names_and_reports_them_in_the_background() {
  let office = Office::new(&[]).await;
  let local = local_account("Main");
  office.change(Change::AddAccount(local.clone())).await;
  let id = office
    .parts
    .settings
    .change(Change::AddAccount(NewAccount {
      name: "Studio".into(),
      ..local
    }))
    .await
    .unwrap()
    .unwrap();
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(&id, says("h", "Good."));
  let order = gives(
    "Local",
    "review",
    json!({"account":"Studio", "model":"My/Name", "effort":"custom", "background":true}),
  );
  office.cast.plays(CLAUDE, hands_out(vec![order]));
  office.cast.plays(CLAUDE, says("c", "Done."));
  say(&room, "Review.", CLAUDE).await;
  screen.done().await;
  let told = of_helpers(&screen.done().await);
  assert_eq!(told[0].by.account, id);
  assert_eq!(told[0].account_name.as_deref(), Some("Studio"));
  assert_eq!(told[0].by.model.as_deref(), Some("My/Name"));
  assert_eq!(told[0].by.effort.as_deref(), Some("custom"));
  assert!(
    given_to(&office, CLAUDE)[1]
      .prompt
      .contains("account `Studio`, model `My/Name`, effort `custom`")
  );
}

#[tokio::test]
async fn helpers_answer_the_one_call_of_today_as_before() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, says("h1", "It is a list."));
  let asks = async |stage: Stage| {
    let order = json!({"agent": "Codex", "name": "list", "task": "What is it?"});
    let expected =
      "Helper 1 (`Codex`) is done. To go on with it, call `delegate` with `helper` 1. It says:\n\nIt is a list.";
    assert_eq!(succeeds(stage.uses("delegate", order).await), expected);
    assert!(stage.hears().await.is_empty());
  };
  office.cast.plays(CLAUDE, scene(asks));
  say(&room, "Ask.", CLAUDE).await;
  let seen = screen.done().await;
  let kinds: Vec<_> = helped(&seen).into_iter().map(|news| news.what).collect();
  let [
    HelperNews::Begun { terms, .. },
    HelperNews::Step(_),
    HelperNews::Step(_),
    HelperNews::Ended(Ended::Done),
  ] = &kinds[..]
  else {
    panic!("{kinds:?}")
  };
  let works_for = terms.works_for.clone().unwrap();
  assert_eq!((&*works_for.agent, &*works_for.account), ("Claude Code", CLAUDE));
  assert_eq!(
    **terms,
    Terms {
      works_for: Some(works_for),
      ..Terms::default()
    }
  );
  is_quiet(&room).await;
  assert!(of_helpers(&seen).is_empty());
  assert_eq!(given_to(&office, CLAUDE).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn helpers_ask_beside_each_other_and_what_one_is_allowed_holds_for_all() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Write).await;
  let command = |command: &'static str, says: &'static str| {
    scene(async move |stage: Stage| {
      let answer = stage.uses("run_command", json!({"command": command})).await;
      let said = if answer.failed { "refused" } else { says };
      stage.step(Step::Text(said.into())).await;
    })
  };
  for name in ["one", "two"] {
    office
      .cast
      .plays_for(CODEX, &format!("Do {name}."), command("echo same", "ran"));
  }
  office.cast.plays_for(CODEX, "Do three.", command("'other'", "never"));
  let asks = async |stage: Stage| {
    for name in ["one", "two", "three"] {
      succeeds(stage.uses("delegate", in_background(name)).await);
    }
    let question = json!({"questions": [{"question": "Which one?"}]});
    succeeds(stage.uses("ask_user", question).await);
  };
  office.cast.plays(CLAUDE, scene(asks));
  office.cast.plays(CLAUDE, says("c", "Good."));
  say(&room, "Go.", CLAUDE).await;
  let mut open = Vec::new();
  while open.len() < 4 {
    let (number, what) = screen
      .until(|what| matches!(what, What::Asked { .. }))
      .await
      .pop()
      .unwrap();
    let What::Asked { who, question } = what else { panic!() };
    open.push((who.helper, number, question));
  }
  let of = |helper: Option<u32>| open.iter().find(|(own, ..)| *own == helper).unwrap();
  let (_, first, Question::Approval(approval)) = of(Some(1)) else {
    panic!()
  };
  let offer = approval
    .offers
    .iter()
    .position(|offer| matches!(offer, Offer::Command(_)));
  let allow = Reply::Decision(Decision::Allow { offer });
  room.answer(*first, allow).await.unwrap();
  let second = of(Some(2)).1;
  let seen = screen.until(|what| *what == What::Withdrawn { question: second }).await;
  assert!(
    !seen
      .iter()
      .any(|(_, what)| matches!(what, What::Withdrawn { question } if *question != second))
  );

  // The turn of the agent is over, and the third still asks.
  let picked = Picked {
    words: Some("The second.".into()),
    ..Picked::default()
  };
  room.answer(of(None).1, Reply::Picked(vec![picked])).await.unwrap();
  screen.done().await;
  let third = of(Some(3)).1;
  assert!(room.chat().is_asking(3));
  in_time(room.stop_helper(3)).await;
  let seen = screen.until(|what| *what == What::Withdrawn { question: third }).await;
  assert!(!seen.iter().any(|(_, what)| matches!(what, What::Asked { .. })));
  assert!(room.answer(third, Reply::Dropped).await.is_err());
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_that_only_reads_can_change_nothing_and_asks_about_nothing() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Write).await;
  let reviews = async |stage: Stage| {
    let expected = "read_file list_files search task_output list_tasks terminal_output web_search web_fetch ask_user update_plan \
                    skill list_mcp_resources read_mcp_resource chat_history send_message";
    let mut offered = stage.offered();
    let mut expected: Vec<_> = expected.split_whitespace().collect();
    offered.sort_unstable();
    expected.sort_unstable();
    assert_eq!(offered, expected);
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    for (tool, arguments) in [
      ("run_command", json!({"command": "Set-Content a.txt two"})),
      ("write_file", json!({"path": "a.txt", "content": "two"})),
      ("call_tool", json!({"name": "notes__note_7", "arguments": {}})),
      (
        "call_tool",
        json!({"name": "write_file", "arguments": {"path": "a.txt", "content": "two"}}),
      ),
      ("delegate", in_background("more")),
      ("helpers", json!({})),
    ] {
      refused(stage.uses(tool, arguments).await, "There is no tool");
    }
    stage.step(Step::Text("It is fine.".into())).await;
  };
  office.cast.plays(CODEX, scene(reviews));
  office.cast.plays(CODEX, says("h1", "Still fine."));
  let gives_it = async |stage: Stage| {
    let order = gives("Codex", "review", json!({"read_only": true}));
    let said = succeeds(stage.uses("delegate", order).await);
    assert!(said.ends_with("It is fine."), "{said}");
    let again = json!({"agent": "Codex", "helper": 1, "task": "Change it.", "read_only": false});
    refused(
      stage.uses("delegate", again).await,
      "Helper 1 keeps to what it could do at first, which is only to read.",
    );
    succeeds(
      stage
        .uses("delegate", json!({"agent": "Codex", "helper": 1, "task": "Again."}))
        .await,
    );
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  say(&room, "Review it.", CLAUDE).await;
  let seen = screen.done().await;
  assert!(!seen.iter().any(|what| matches!(what, What::Asked { .. })), "{seen:?}");
  assert_eq!(fs::read_to_string(office.path("app/a.txt")).unwrap(), "one\n");
  for given in given_to(&office, CODEX) {
    assert!(
      given.instructions.contains("You can only read here"),
      "{}",
      given.instructions
    );
    assert!(!given.instructions.contains("`run_command`"), "{}", given.instructions);
  }
}

#[tokio::test]
async fn helper_takes_a_role_that_only_takes_away() {
  let own = "---\nname: mine\ndescription: Mine.\n---\nYou are mine.";
  let office = Office::new(&[
    ("app/a.txt", "one\n"),
    ("app/.claude/agents/reviewer.md", REVIEWER),
    ("app/.agents/agents/deep/builder.md", BUILDER),
    ("app/.claude/agents/broken.md", "No front matter."),
    ("home/.claude/agents/mine.md", own),
    ("home/.claude/agents/reviewer.md", own),
  ])
  .await;
  fs::write(
    office.path("app/.claude/agents/bytes.md"),
    [0x2d, 0x2d, 0x2d, 0xff, 0xfe],
  )
  .unwrap();
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let reads = |text: &'static str| {
    scene(async move |stage: Stage| {
      assert_eq!(stage.offered(), ["read_file", "search", "chat_history", "send_message"]);
      refused(
        stage.uses("run_command", json!({"command": "echo x"})).await,
        "There is no tool",
      );
      stage.step(Step::Text(text.into())).await;
    })
  };
  office.cast.plays(CODEX, reads("first"));
  office.cast.plays(CODEX, reads("second"));
  let builds = async |stage: Stage| {
    let offered = stage.offered();
    assert!(offered.contains(&"edit_file".to_owned()), "{offered:?}");
    assert!(
      !offered
        .iter()
        .any(|tool| tool == "run_command" || tool == "task_output"),
      "{offered:?}"
    );
  };
  office.cast.plays(CODEX, scene(builds));
  office.cast.plays(CODEX, says("h", "changed"));
  let file = office.path("app/.claude/agents/reviewer.md");
  let gives_it = async move |stage: Stage| {
    let definitions = stage.turn.tools.definitions();
    let delegate = definitions.iter().find(|tool| tool.name == "delegate").unwrap();
    let roles = &delegate.parameters["properties"]["role"];
    assert_eq!(roles["enum"], json!(["reviewer", "builder", "mine"]));
    assert!(
      roles["description"]
        .as_str()
        .unwrap()
        .contains("`reviewer`: Reads a change."),
      "{roles}"
    );
    let order = |role: &str| gives("Codex", role, json!({"role": role}));
    let said = succeeds(stage.uses("delegate", order("reviewer")).await);
    let once = " In the file of its role this does not count here: `model: opus`.";
    assert!(said.contains(once), "{said}");
    let said = succeeds(stage.uses("delegate", order("Reviewer")).await);
    assert!(!said.contains("does not count"), "{said}");
    succeeds(stage.uses("delegate", order("builder")).await);

    refused(
      stage.uses("delegate", order("tester")).await,
      "There is no role `tester`. There are `reviewer`, `builder`, `mine`.",
    );
    refused(
      stage.uses("delegate", order("broken")).await,
      "The file `broken.md` was left out: it does not begin with",
    );
    refused(
      stage.uses("delegate", order("bytes")).await,
      "The file `bytes.md` was left out: it is not UTF-8 text.",
    );
    fs::write(
      &file,
      REVIEWER.replace("You review.", "You look.").replace("opus", "haiku"),
    )
    .unwrap();
    let said = succeeds(stage.uses("delegate", order("reviewer")).await);
    assert!(said.contains("`model: haiku`"), "{said}");
    fs::write(&file, REVIEWER.replace("Read, Grep", "Frobnicate")).unwrap();
    refused(
      stage.uses("delegate", order("reviewer")).await,
      "it allows only tools that nobody has here.",
    );
    fs::remove_file(&file).unwrap();
    refused(stage.uses("delegate", order("reviewer")).await, "its file is gone.");
    let again = json!({"agent": "Codex", "helper": 1, "task": "Go on.", "role": "mine"});
    refused(
      stage.uses("delegate", again).await,
      "Helper 1 keeps its role, `reviewer`.",
    );
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  say(&room, "Use them.", CLAUDE).await;
  let seen = screen.done().await;
  let prompts: Vec<_> = given_to(&office, CODEX).into_iter().map(|given| given.prompt).collect();
  assert_eq!(prompts[0], "You review.\n\nThis is your task:\n\nDo reviewer.");
  assert!(
    prompts[2].starts_with("You build.\n") && prompts[3].starts_with("You look.\n"),
    "{prompts:?}"
  );
  let news = helped(&seen);
  let HelperNews::Begun { terms, task, name, .. } = &news[0].what else {
    panic!()
  };
  let role = terms.role.as_ref().unwrap();
  assert_eq!(
    (role.name.as_str(), task.as_str(), name.as_str()),
    ("reviewer", "Do reviewer.", "reviewer")
  );
  assert_eq!(role.only.as_deref().unwrap(), ["read_file", "search"]);
  assert_eq!(role.not_followed, ["model: opus"]);
}

#[tokio::test]
async fn helper_keeps_to_its_role_also_with_tools_that_come_later() {
  let role = |limits: &str| format!("---\ndescription: Looks.\n{limits}\n---\nYou look.");
  let careful = role("disallowedTools: mcp__Notes__note_7, mcp__github__delete_repo");
  let (reader, blind) = (
    role("tools: Read, mcp__notes__note_8"),
    role("disallowedTools: ToolSearch"),
  );
  let (closed, open) = (role("disallowedTools: mcp__*"), role("tools: Read, mcp__*"));
  let office = Office::new(&[
    ("app/.claude/agents/careful.md", &careful),
    ("app/.claude/agents/reader.md", &reader),
    ("app/.claude/agents/blind.md", &blind),
    ("app/.claude/agents/closed.md", &closed),
    ("app/.claude/agents/open.md", &open),
  ])
  .await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let connected = CancellationToken::new();
  let note = |number: u32| json!({"name": format!("notes__note_{number}"), "arguments": {}});
  for (name, has) in [
    ("careful", &[8][..]),
    ("reader", &[8]),
    ("closed", &[]),
    ("open", &[7, 8]),
  ] {
    let is_there = connected.clone();
    let looks = async move |stage: Stage| {
      refused(stage.uses("call_tool", note(8)).await, "There is no tool");
      is_there.cancelled().await;
      for number in [7, 8] {
        let answer = stage.uses("call_tool", note(number)).await;
        match has.contains(&number) {
          true => drop(succeeds(answer)),
          false => refused(answer, &format!("There is no tool `notes__note_{number}`")),
        }
      }
      let finds = stage.offered().contains(&"find_tools".to_owned());
      assert_eq!(finds, !has.is_empty(), "nothing else has to be found");
      stage.step(Step::Text(format!("{name} keeps to it."))).await;
    };
    office.cast.plays_for(CODEX, &format!("Do {name}."), scene(looks));
  }
  let is_there = connected.clone();
  let finds_none = async move |stage: Stage| {
    is_there.cancelled().await;
    let offered = stage.offered();
    assert!(offered.contains(&"read_file".to_owned()), "{offered:?}");
    assert!(
      !offered.iter().any(|tool| tool == "find_tools" || tool == "call_tool"),
      "{offered:?}"
    );
    stage.step(Step::Text("blind keeps to it.".into())).await;
  };
  office.cast.plays_for(CODEX, "Do blind.", scene(finds_none));
  let gives_it = async |stage: Stage| {
    for (role, not_here) in [
      (
        "careful",
        "`disallowedTools: mcp__Notes__note_7`, `disallowedTools: mcp__github__delete_repo`.",
      ),
      ("reader", "`tools: mcp__notes__note_8`."),
      ("blind", ""),
      ("closed", "`disallowedTools: mcp__*`."),
      ("open", "`tools: mcp__*`."),
    ] {
      let order = gives("Codex", role, json!({"role": role, "background": true}));
      let said = succeeds(stage.uses("delegate", order).await);
      assert!(
        said.contains(not_here) && !said.contains("does not count here"),
        "{said}"
      );
      assert_eq!(
        said.contains("they count once somebody has"),
        !not_here.is_empty(),
        "{said}"
      );
    }
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  for _ in 0..5 {
    office.cast.plays(CLAUDE, says("c", "Good."));
  }
  say(&room, "Look.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 5).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  connected.cancel();
  is_quiet(&room).await;
  let seen = all_turns(&room, given_to(&office, CLAUDE).len()).await;
  let mut said: Vec<_> = of_helpers(&seen).into_iter().map(|of| of.said).collect();
  said.sort_unstable();
  assert_eq!(
    said,
    ["blind", "careful", "closed", "open", "reader"].map(|name| format!("{name} keeps to it."))
  );
}

fn never_begins() -> Scene {
  scene(async |_: Stage| pending::<()>().await)
}

#[tokio::test]
async fn helper_keeps_the_text_of_its_role_whatever_becomes_of_the_file() {
  let office = Office::new(&[("app/.claude/agents/reviewer.md", REVIEWER)]).await;
  let (room, mut screen, goes_on) = begins(&office, Mode::Autopilot).await;
  let file = office.path("app/.claude/agents/reviewer.md");
  let order = json!({"role": "reviewer", "background": true});
  office.cast.plays(CODEX, never_begins());
  office
    .cast
    .plays(CLAUDE, hands_out(vec![gives("Codex", "review", order)]));
  say(&room, "Review it.", CLAUDE).await;
  screen.done().await;
  let turns = || given_to(&office, CODEX);
  until(|| turns().len() == 1).await;
  in_time(room.stop_helper(1)).await;

  let changed = REVIEWER.replace("You review.", "You look.").replace("Grep", "Bash");
  fs::write(&file, changed).unwrap();
  office.cast.plays(CODEX, never_begins());
  room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap();
  until(|| turns().len() == 2).await;
  let works = room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap_err();
  assert_eq!(works.told.sentence, "`review` still works.");
  in_time(room.stop_helper(1)).await;

  fs::remove_file(&file).unwrap();
  office.cast.plays(CODEX, never_begins());
  room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap();
  until(|| turns().len() == 3).await;
  in_time(room.stop_helper(1)).await;
  is_quiet(&room).await;

  // Nothing but the chat knows it now.
  let chat = room.chat().id();
  drop((room, screen, goes_on));
  let room = office.open(chat).await;
  let _goes_on = goes_on_as_in_rooms(&room);
  let looks = async |stage: Stage| {
    assert_eq!(stage.offered(), ["read_file", "search", "chat_history", "send_message"]);
    stage.step(Step::Text("It is fine.".into())).await;
  };
  office.cast.plays(CODEX, scene(looks));
  let goes_on = async |stage: Stage| {
    let on = json!({"agent": "Codex", "helper": 1, "task": "Go on.", "role": "reviewer"});
    let said = succeeds(stage.uses("delegate", on).await);
    assert!(
      said.ends_with("It is fine.") && !said.contains("does not count"),
      "{said}"
    );
  };
  office.cast.plays(CLAUDE, scene(goes_on));
  say(&room, "Go on.", CLAUDE).await;
  is_quiet(&room).await;
  let turns = turns();
  assert_eq!(turns.len(), 4);
  for turn in turns {
    assert!(turn.prompt.starts_with("You review.\n"), "{}", turn.prompt);
    assert!(!turn.prompt.contains("You look."), "{}", turn.prompt);
  }
}

#[tokio::test]
async fn helper_go_on_refuses_a_missing_model_or_effort_before_another_turn() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.lists(CODEX, vec![model("a", "A", &["high"])]);
  office.cast.plays(CODEX, never_begins());
  let order = gives(
    "Codex",
    "review",
    json!({"background":true,"model":"a","effort":"high"}),
  );
  office.cast.plays(CLAUDE, hands_out(vec![order]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;
  in_time(room.stop_helper(1)).await;
  office.cast.lists(CODEX, vec![model("b", "B", &["high"])]);
  let why = room
    .go_on_helper(1, None, &CancellationToken::new())
    .await
    .unwrap_err()
    .told;
  assert_eq!(why.key, "helper.no_model");
  assert!(
    why.sentence.contains("`a`") && why.sentence.contains("Available models: b"),
    "{why:?}"
  );
  office.cast.lists(CODEX, vec![model("a", "A", &["low"])]);
  let why = room
    .go_on_helper(1, None, &CancellationToken::new())
    .await
    .unwrap_err()
    .told;
  assert_eq!(why.key, "helper.no_effort");
  assert!(
    why.sentence.contains("`high`") && why.sentence.contains("Available efforts: low"),
    "{why:?}"
  );
  assert_eq!(given_to(&office, CODEX).len(), 1);
}

#[tokio::test]
async fn helper_without_an_account_is_refused_in_words_for_the_person() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, never_begins());
  office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;
  in_time(room.stop_helper(1)).await;
  office.change(Change::RemoveAccount(CODEX.into())).await;
  let refused = room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap_err();
  assert_eq!(refused.told.key, "helper.no_account");
  assert_eq!(
    refused.told.sentence,
    "There is no account for Codex any more. It needs one in the settings."
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn helpers_are_all_stopped_and_each_can_go_on() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Write).await;
  room.set_mode(Mode::Autopilot).await.unwrap();
  let runs = async |stage: Stage| {
    stage.step(Step::Session("h1".into())).await;
    let server = json!({"command": SLEEPS, "run_in_background": true});
    succeeds(stage.uses("run_command", server).await);
    stage.uses("run_command", json!({"command": SLEEPS})).await;
  };
  office.cast.plays_for(CODEX, "Do one.", scene(runs));
  let asks = async |stage: Stage| {
    stage.step(Step::Session("h2".into())).await;
    stage
      .uses("ask_user", json!({"questions": [{"question": "Which one?"}]}))
      .await;
  };
  office.cast.plays_for(CODEX, "Do two.", scene(asks));
  for (session, name) in [("h3", "three"), ("h4", "four"), ("h5", "five"), ("h6", "six")] {
    office
      .cast
      .plays_for(CODEX, &format!("Do {name}."), stands_still(session));
  }
  let names = ["one", "two", "three", "four", "five", "six", "seven"];
  office.cast.plays(CLAUDE, hands_out(names.map(in_background).into()));
  say(&room, "Hand it out.", CLAUDE).await;
  screen.done().await;
  let running = |room: &Room| {
    let tasks = room.tasks().watch();
    let tasks = tasks.borrow();
    tasks.iter().filter(|task| !task.state.is_over()).count()
  };
  until(|| running(&room) == 2 && room.chat().is_asking(2) && given_to(&office, CODEX).len() == 6).await;

  in_time(room.stop()).await;
  assert_eq!(running(&room), 0);
  assert!(!room.chat().is_asking(2));
  is_quiet(&room).await;
  let ended = ends(&mut screen, 7).await;
  assert_eq!(
    ended,
    (1..=7).map(|helper| (helper, Ended::Stopped)).collect::<Vec<_>>()
  );
  let untold = screen
    .untold(|untold| untold.of.helper().is_some_and(|of| of.helper == 7))
    .await;
  assert_eq!(untold.len(), 7);
  assert!(
    untold.iter().all(|untold| untold.held == Some(Held::UntilAWord)),
    "{untold:?}"
  );
  assert_eq!(given_to(&office, CLAUDE).len(), 1);

  office.cast.plays(CODEX, says("h1", "I went on."));
  office.cast.plays(CODEX, says("h7", "I began."));
  let goes_on = async |stage: Stage| {
    let on = |helper: u32| json!({"agent": "Codex", "helper": helper, "task": "Go on."});
    assert!(succeeds(stage.uses("delegate", on(1)).await).ends_with("I went on."));
    assert!(succeeds(stage.uses("delegate", on(7)).await).ends_with("I began."));
  };
  office.cast.plays(CLAUDE, scene(goes_on));
  say(&room, "Let them go on.", CLAUDE).await;
  let seen = screen.done().await;
  let told = of_helpers(&seen);
  let helpers: BTreeSet<_> = told.iter().map(|of| of.helper).collect();
  assert!(told.len() == 7 && helpers == (1..=7).collect(), "{told:?}");
  assert!(told.iter().all(|of| of.stopped_by.is_none()));
  let prompt = &given_to(&office, CLAUDE)[1].prompt;
  assert_eq!(prompt.matches("was stopped by the user after ").count(), 7, "{prompt}");
  let given = given_to(&office, CODEX);
  let [.., first, seventh] = &given[..] else { panic!() };
  assert_eq!(
    (first.session.as_deref(), first.prompt.as_str()),
    (Some("h1"), "Go on.")
  );
  assert_eq!(seventh.session, None);
  assert!(
    seventh.prompt.contains("[Whoever gave you the task]\nDo seven."),
    "{}",
    seventh.prompt
  );
  assert!(
    seventh.prompt.ends_with("This is the new message to you:\n\nGo on."),
    "{}",
    seventh.prompt
  );
}

#[tokio::test]
async fn helper_that_is_stopped_alone_begins_no_turn() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  office.cast.plays_for(CODEX, "Do docs.", stands_still("h1"));
  office
    .cast
    .plays_for(CODEX, "Do tests.", waits_for(&go, "Done.".into()));
  office
    .cast
    .plays(CLAUDE, hands_out(vec![in_background("docs"), in_background("tests")]));
  say(&room, "Hand it out.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 2).await;
  in_time(room.stop_helper(1)).await;
  assert_eq!(ends(&mut screen, 1).await, [(1, Ended::Stopped)]);
  let untold = screen.untold(|_| true).await;
  assert_eq!((untold.len(), &untold[0].held), (1, &None));
  assert!(!room.chat().is_answering());

  // It is told with the next one.
  office.cast.plays(CLAUDE, says("c", "One is missing."));
  go.cancel();
  let told = of_helpers(&screen.done().await);
  assert_eq!(
    told.iter().map(|of| (of.helper, of.ended.clone())).collect::<Vec<_>>(),
    [(1, Ended::Stopped), (2, Ended::Done)]
  );
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_is_stopped_by_its_agent_without_a_word_of_the_app() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, stands_still("h1"));
  let stops = async |stage: Stage| {
    succeeds(stage.uses("delegate", in_background("docs")).await);
    let busy = json!({"agent": "Codex", "helper": 1, "task": "More."});
    refused(stage.uses("delegate", busy).await, "Helper 1 still works.");
    refused(
      stage.uses("helpers", json!({"stop": 2})).await,
      "There is no helper 2 in this chat.",
    );
    let said = succeeds(stage.uses("helpers", json!({"stop": 1})).await);
    assert!(
      said.starts_with("Helper 1 is stopped, with the commands that it had started. It changed no files."),
      "{said}"
    );
    refused(
      stage.uses("helpers", json!({"stop": 1})).await,
      "Helper 1 does not work",
    );
    let list = succeeds(stage.uses("helpers", json!({})).await);
    assert_eq!(list, "- Helper 1, `docs`, `Codex`: was stopped.");
    assert!(stage.hears().await.is_empty());
  };
  office.cast.plays(CLAUDE, scene(stops));
  say(&room, "Go.", CLAUDE).await;
  let news = helped(&screen.done().await);
  let [.., by, end] = &news[..] else { panic!() };
  assert_eq!(by.what, HelperNews::StoppedBy(Stopper::Agent));
  assert_eq!(end.what, HelperNews::Ended(Ended::Stopped));
  is_quiet(&room).await;
}

fn is_at_limit(until: Option<SystemTime>) -> Scene {
  Box::new(move |stage: Stage| {
    Box::pin(async move {
      stage.step(Step::Session("h1".into())).await;
      stage.step(Step::Text("I begin.".into())).await;
      Err(AgentError::AtLimit {
        agent: "Codex".into(),
        model: None,
        until,
      })
    })
  })
}

#[tokio::test]
async fn helper_at_its_limit_is_told_of_and_goes_on_with_another_account() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let until_later = SystemTime::now() + Duration::from_secs(3600);
  office.cast.plays(CODEX, is_at_limit(Some(until_later)));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("importer")]));
  office.cast.plays(CLAUDE, says("c", "I wait."));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  let told = of_helpers(&screen.done().await);
  let [of] = &told[..] else { panic!("{told:?}") };
  let Ended::Failed(failure) = &of.ended else {
    panic!("{of:?}")
  };
  assert!(matches!(failure.kind, FailureKind::AtLimit { until: Some(_) }));
  let prompt = given_to(&office, CLAUDE)[1].prompt.clone();
  assert!(
    prompt.contains("has failed after ") && prompt.contains(" It can be used again at "),
    "{prompt}"
  );
  assert!(prompt.contains(NONE_IS_FREE), "{prompt}");
  is_quiet(&room).await;

  let other = NewAccount {
    name: "Second".into(),
    agent: AgentKind::Codex { own_folder: true },
    key: None,
    model: Some("small".into()),
    effort: None,
  };
  let settings = office.parts.settings.change(Change::AddAccount(other)).await;
  let other = settings.unwrap().unwrap();
  let of_another = room
    .go_on_helper(1, Some(&with(CLAUDE)), &CancellationToken::new())
    .await
    .unwrap_err();
  assert!(
    of_another.told.sentence.contains("take an account of its own agent"),
    "{of_another:?}"
  );
  office.cast.lists(&other, vec![model("small", "Small", &[])]);
  office.cast.plays(&other, says("h2", "It is imported."));
  office.cast.plays(CLAUDE, says("c", "Good."));
  room
    .go_on_helper(1, Some(&with(&other)), &CancellationToken::new())
    .await
    .unwrap();
  let told = of_helpers(&screen.done().await);
  assert_eq!(
    (told[0].ended.clone(), &*told[0].said, &*told[0].by.account),
    (Ended::Done, "It is imported.", &*other)
  );
  let given = given_to(&office, &other).pop().unwrap();
  assert_eq!((given.session, given.model.as_deref()), (None, Some("small")));
  for part in [
    "Do importer.",
    "I begin.",
    "was already done for this message, and then cut off.",
  ] {
    assert!(given.prompt.contains(part), "{part}\n\n{}", given.prompt);
  }
  is_quiet(&room).await;
  let done = room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap_err();
  assert!(done.told.sentence.contains("`importer` is done"), "{done:?}");
  assert!(room.go_on_helper(9, None, &CancellationToken::new()).await.is_err());
}

#[tokio::test]
async fn helpers_go_on_while_their_agent_is_at_its_limit() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  office.cast.plays(CODEX, waits_for(&go, "Done.".into()));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  let later = SystemTime::now() + Duration::from_secs(600);
  office.reaches_limit(CLAUDE, None, later).await;
  go.cancel();
  let untold = screen.untold(|untold| untold.held.is_some()).await;
  let Some(Held::Refused(why)) = &untold[0].held else {
    panic!("{untold:?}")
  };
  assert!(matches!(why.kind, FailureKind::AtLimit { .. }), "{why:?}");
  is_quiet(&room).await;
  assert_eq!(given_to(&office, CLAUDE).len(), 1);
}

#[tokio::test]
async fn helper_is_told_of_to_the_agent_that_gave_it_the_task() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  let help = waits_for(&go, "Done.".into());
  office.cast.plays(
    CLAUDE,
    hands_out(vec![gives("Claude Code", "docs", json!({"background": true}))]),
  );
  office.cast.plays(CLAUDE, help);
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CLAUDE).len() == 2).await;

  // Somebody has turned to another agent meanwhile.
  let lets_go = go.clone();
  let other = async move |stage: Stage| {
    lets_go.cancel();
    until(|| !stage.offered().is_empty()).await;
    for _ in 0..5 {
      succeeds(stage.uses("list_tasks", json!({})).await);
      assert!(stage.hears().await.is_empty());
    }
  };
  office.cast.plays(CODEX, scene(other));
  office.cast.plays(CLAUDE, says("c", "Good."));
  say(&room, "Something else.", CODEX).await;
  let seen = screen.done().await;
  assert!(of_helpers(&seen).is_empty(), "{seen:?}");
  let seen = screen.done().await;
  assert_eq!(of_helpers(&seen).len(), 1);
  assert!(
    seen
      .iter()
      .any(|what| matches!(what, What::Begun(by) if by.agent == "Claude Code"))
  );
  is_quiet(&room).await;
}

fn in_the_background(command: &str) -> Value {
  json!({"command": command, "run_in_background": true})
}

fn runs_two_commands(begin: &CancellationToken, end: PathBuf) -> Scene {
  let begin = begin.clone();
  scene(async move |stage: Stage| {
    begin.cancelled().await;
    let said = succeeds(stage.uses("run_command", in_the_background("'the first'")).await);
    assert!(
      said
        .contains(" You are told when it ends, as long as you work; after that the one who gave you the task is told."),
      "{said}"
    );
    let told = async {
      loop {
        if let Some(told) = stage.hears().await.pop() {
          return told.text;
        }
        succeeds(stage.uses("list_tasks", json!({})).await);
      }
    };
    let told = in_time(told).await;
    assert!(told.contains("the first"), "{told}");
    let last = format!("{}; echo 'the last'", until_there(&end));
    succeeds(stage.uses("run_command", in_the_background(&last)).await);
  })
}

fn commands_told_to(agent: &str, seen: &[What]) -> Vec<String> {
  let mut told = Vec::new();
  let mut works = None;
  let mut waits = Vec::new();
  for what in seen {
    match what {
      What::Woken(all) => waits.extend(all.iter().filter_map(Became::task).cloned()),
      What::WokenMeanwhile(all) if works == Some(agent) => {
        told.extend(all.iter().filter_map(Became::task).cloned());
      }
      What::Begun(by) => {
        works = Some(by.agent.as_str());
        let waited = std::mem::take(&mut waits);
        told.extend(waited.into_iter().filter(|_| by.agent == agent));
      }
      _ => {}
    }
  }
  told.into_iter().map(|of| of.printed.trim().to_owned()).collect()
}

async fn all_turns(room: &Arc<Room>, count: usize) -> Vec<What> {
  let mut screen = Screen::of(room);
  let mut seen = Vec::new();
  for _ in 0..count {
    seen.extend(screen.done().await);
  }
  seen
}

#[tokio::test]
async fn helper_is_told_of_its_commands_after_the_turn_and_then_the_one_it_works_for() {
  for another_works in [false, true] {
    let office = Office::new(&[]).await;
    let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
    let (begin, other_ends) = (CancellationToken::new(), CancellationToken::new());
    let end = office.path("end");
    office
      .cast
      .plays_for(CODEX, "Do tests.", runs_two_commands(&begin, end.clone()));
    office.cast.plays(CLAUDE, hands_out(vec![in_background("tests")]));
    for _ in 0..2 {
      office.cast.plays(CLAUDE, says("c", "Good."));
    }
    say(&room, "Go.", CLAUDE).await;
    screen.done().await;
    if another_works {
      let ends = other_ends.clone();
      let other = async move |stage: Stage| {
        ends.cancelled().await;
        assert!(stage.hears().await.is_empty());
      };
      office.cast.plays_for(CODEX, "Something else.", scene(other));
      say(&room, "Something else.", CODEX).await;
      until(|| given_to(&office, CODEX).len() == 2).await;
    }
    begin.cancel();
    assert_eq!(ends(&mut screen, 1).await, [(1, Ended::Done)]);
    fs::write(end, "").unwrap();
    if another_works {
      let untold = screen.untold(|untold| untold.of.task().is_some()).await;
      assert!(
        untold.iter().all(|untold| untold.by.agent == "Claude Code"),
        "{untold:?}"
      );
    }
    other_ends.cancel();
    is_quiet(&room).await;

    let turns = given_to(&office, CLAUDE).len() + usize::from(another_works);
    let seen = all_turns(&room, turns).await;
    let heard = helped(&seen).into_iter().filter_map(|news| match news.what {
      HelperNews::Woken(all) => Some(all),
      _ => None,
    });
    assert_eq!(heard.flatten().map(|of| of.task).collect::<Vec<_>>(), [1]);
    assert_eq!(commands_told_to("Claude Code", &seen), ["the last"]);
    assert!(commands_told_to("Codex", &seen).is_empty());
  }
}

#[tokio::test]
async fn helper_that_the_person_lets_go_on_is_told_of_its_commands_too() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, stands_still("h1"));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("tests")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;
  in_time(room.stop_helper(1)).await;
  is_quiet(&room).await;

  let (begin, end) = (CancellationToken::new(), office.path("end"));
  begin.cancel();
  office.cast.plays(CODEX, runs_two_commands(&begin, end.clone()));
  for _ in 0..2 {
    office.cast.plays(CLAUDE, says("c", "Good."));
  }
  room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap();
  assert_eq!(ends(&mut screen, 2).await, [(1, Ended::Stopped), (1, Ended::Done)]);
  fs::write(end, "").unwrap();
  is_quiet(&room).await;
  let seen = all_turns(&room, given_to(&office, CLAUDE).len()).await;
  assert_eq!(commands_told_to("Claude Code", &seen), ["the last"]);
}

async fn is_listed(office: &Office, now: Now, agent: Option<&str>) {
  in_time(async {
    loop {
      let listed = office.parts.chats.all().await.unwrap().remove(0);
      if (listed.now, listed.agent_at_work.as_deref()) == (now, agent) {
        return;
      }
      tokio::task::yield_now().await;
    }
  })
  .await;
}

#[tokio::test]
async fn helper_that_goes_on_after_a_restart_has_the_chat_name_the_agent_it_works_for() {
  let office = Office::new(&[]).await;
  let (room, mut screen, goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, stands_still("h1"));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("tests")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;
  is_listed(&office, Now::Working, Some("Claude Code")).await;
  in_time(room.stop_helper(1)).await;
  is_quiet(&room).await;
  is_listed(&office, Now::Idle, None).await;
  let chat = room.chat().id();
  drop((room, screen, goes_on));

  let office = office.restart().await;
  let room = office.open(chat).await;
  office.cast.plays(CODEX, stands_still("h1"));
  room.go_on_helper(1, None, &CancellationToken::new()).await.unwrap();
  is_listed(&office, Now::Working, Some("Claude Code")).await;
  in_time(room.stop()).await;
  is_listed(&office, Now::Idle, None).await;
}

#[tokio::test]
async fn helper_that_outlasts_the_turn_of_another_agent_has_the_chat_name_its_own() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays_for(CODEX, "Do tests.", stands_still("h1"));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("tests")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;

  let go = CancellationToken::new();
  office
    .cast
    .plays_for(CODEX, "Something else.", waits_for(&go, "Done.".into()));
  say(&room, "Something else.", CODEX).await;
  is_listed(&office, Now::Working, Some("Codex")).await;
  go.cancel();
  screen.done().await;
  is_listed(&office, Now::Working, Some("Claude Code")).await;
  in_time(room.stop()).await;
}

#[tokio::test]
async fn helper_that_is_done_as_the_person_writes_is_told_with_that() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  office.cast.plays(CODEX, waits_for(&go, "Done.".into()));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  until(|| given_to(&office, CODEX).len() == 1).await;
  go.cancel();
  screen.untold(|_| true).await;
  office.cast.plays(CLAUDE, says("c", "Good."));
  office.cast.plays(CLAUDE, says("c", "Good."));
  say(&room, "And now?", CLAUDE).await;
  let seen = screen.done().await;
  assert_eq!(of_helpers(&seen).len(), 1);
  is_quiet(&room).await;
  let all: Vec<_> = given_to(&office, CLAUDE)
    .into_iter()
    .map(|given| given.prompt)
    .collect();
  assert_eq!(all.concat().matches("`Codex`), is done after ").count(), 1, "{all:?}");
}

#[tokio::test]
async fn helper_that_says_five_megabytes_is_told_in_short_and_shown_whole() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let much = format!("the beginning {} the end", "\u{e4}".repeat(5 << 19));
  let length = much.len();
  let go = CancellationToken::new();
  go.cancel();
  office.cast.plays(CODEX, waits_for(&go, much));
  office.cast.plays(CLAUDE, hands_out(vec![in_background("much")]));
  office.cast.plays(CLAUDE, says("c", "That is much."));
  say(&room, "Go.", CLAUDE).await;
  let mut seen = screen.done().await;
  seen.extend(screen.done().await);
  let prompt = given_to(&office, CLAUDE).pop().unwrap().prompt;
  assert!(prompt.len() < 40 * 1024, "{}", prompt.len());
  assert!(prompt.contains("the beginning \u{e4}") && prompt.contains("\u{e4} the end\n-----"));
  assert!(prompt.contains(" KB in the middle are left out here. Ask the helper for what you miss."));
  let whole = helped(&seen).into_iter().filter_map(|news| match news.what {
    HelperNews::Step(Step::Text(text)) => Some(text.len()),
    _ => None,
  });
  assert_eq!(whole.sum::<usize>(), length);
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_ends_with_a_turn_that_has_failed_and_its_agent_is_told() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  office.cast.plays(CODEX, stands_still("h1"));
  let cast = office.cast.clone();
  let fails: Scene = Box::new(move |stage: Stage| {
    Box::pin(async move {
      let begun = until(|| cast.given().iter().any(|given| given.account == CODEX));
      let gives_it = stage.uses("delegate", gives("Codex", "docs", json!({})));
      let _ = select(pin!(gives_it), pin!(begun)).await;
      Err(AgentError::AtLimit {
        agent: "Claude Code".into(),
        model: None,
        until: None,
      })
    })
  });
  office.cast.plays(CLAUDE, fails);
  say(&room, "Go.", CLAUDE).await;
  let is_stopped = |what: &What| {
    matches!(
      what,
      What::Helped(Helped {
        what: HelperNews::StoppedBy(Stopper::EndOfTurn),
        ..
      })
    )
  };
  screen.until(is_stopped).await;
  is_quiet(&room).await;
  office.cast.plays(CLAUDE, says("c", "I see."));
  say(&room, "Go on.", CLAUDE).await;
  let seen = screen.until(|what| matches!(what, What::Ended(Ended::Done))).await;
  let seen: Vec<_> = seen.into_iter().map(|(_, what)| what).collect();
  assert_eq!(of_helpers(&seen)[0].stopped_by, Some(Stopper::EndOfTurn));
  let prompt = given_to(&office, CLAUDE).pop().unwrap().prompt;
  assert!(prompt.contains("for nobody waited for it any more"), "{prompt}");
}

async fn with_repository(files: &[(&str, &str)]) -> Office {
  let office = Office::new(files).await;
  let project = office.path("app");
  git(&project, &["init", "--quiet", "--initial-branch=main"]);
  commit(&project, &[("a.txt", "one\n"), (".gitignore", ".env\n")]);
  office
}

#[tokio::test(flavor = "multi_thread")]
async fn helpers_change_the_same_file_each_in_a_worktree_of_its_own() {
  let office = with_repository(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let work = second_codex(&office).await;
  office.cast.lists(&work, vec![model("astra", "Astra", &["high"])]);
  for text in ["first", "second"] {
    let builds = async move |stage: Stage| {
      assert_eq!(stage.turn.model.as_deref(), Some("astra"));
      assert_eq!(stage.turn.effort.as_deref(), Some("high"));
      assert!(
        stage.turn.instructions.contains("a copy with the branch `winter"),
        "{}",
        stage.turn.instructions
      );
      succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
      succeeds(stage.uses("edit_file", edit("a.txt", "one", text)).await);
      succeeds(stage.uses("run_command", commits(text)).await);
      succeeds(
        stage
          .uses("write_file", json!({"path": "left.txt", "content": "x"}))
          .await,
      );
      stage.step(Step::Text(format!("It is {text}."))).await;
    };
    office.cast.plays(&work, scene(builds));
  }
  let project = office.path("app");
  let gives_it = async move |stage: Stage| {
    let order = || {
      gives(
        "Codex",
        "winter",
        json!({"worktree": true, "account":"Work", "model":"astra", "effort":"high"}),
      )
    };
    let both = join(stage.uses("delegate", order()), stage.uses("delegate", order())).await;
    let mut both = [succeeds(both.0), succeeds(both.1)];
    both.sort_by_key(|said| said.contains("`winter-2`"));
    for (said, branch) in both.into_iter().zip(["winter", "winter-2"]) {
      let left = native(&format!("/.simpleharness/worktrees/{branch}`"))
        + &format!(", on the branch `{branch}`, with 1 commit (`");
      assert!(said.contains(&left), "{said}");
      assert!(said.contains(" 1 file in it is not committed: `left.txt`."), "{said}");
      git(&project, &["cat-file", "-e", branch]);
    }
    let merged = succeeds(
      stage
        .uses("run_command", json!({"command": "git merge --quiet winter"}))
        .await,
    );
    assert!(merged.starts_with("Exit code 0"), "{merged}");
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  say(&room, "Build it twice.", CLAUDE).await;
  let seen = screen.done().await;
  let news = helped(&seen);
  let begun = news.iter().filter_map(|news| match &news.what {
    HelperNews::Begun { name, terms, .. } => Some((name.as_str(), terms.worktree.is_some())),
    _ => None,
  });
  assert_eq!(begun.collect::<Vec<_>>(), [("winter", true), ("winter 2", true)]);
  let stages = |helper: u32| {
    let own = news.iter().filter(move |news| news.helper == helper);
    let own = own.filter_map(|news| match news.what {
      HelperNews::Stage(stage) => Some(stage),
      _ => None,
    });
    own.collect::<Vec<_>>()
  };
  assert_eq!(
    [stages(1), stages(2)],
    [
      [Stands::MakesWorktree, Stands::Works],
      [Stands::MakesWorktree, Stands::Works]
    ]
  );

  // The list of the chat has the files of both, and none is taken for that of the project.
  let files = room.chat().changed_files().borrow().clone();
  let mut paths: Vec<_> = files.iter().map(|file| file.path.clone()).collect();
  paths.sort_unstable();
  let place = office.shown("app/.simpleharness/worktrees");
  let expected = [
    r"winter-2\a.txt",
    r"winter-2\left.txt",
    r"winter\a.txt",
    r"winter\left.txt",
  ];
  assert_eq!(paths, expected.map(|file| native(&format!(r"{place}\{file}"))));

  // Going back takes nothing back in them, and they stay with the chat.
  let first = screen_number_of_the_first_message(&room).await;
  let (_, stay) = room.go_back(first, paths.iter().cloned().collect()).await.unwrap();
  assert_eq!(stay.len(), 4, "{stay:?}");
  let changed = ["winter", "winter-2"].map(|name| {
    let file = office.path(&format!("app/.simpleharness/worktrees/{name}/a.txt"));
    fs::read_to_string(file).unwrap().trim_end().to_owned()
  });
  assert_eq!(
    BTreeSet::from(changed),
    ["first", "second"].map(ToOwned::to_owned).into()
  );
  let left = office.parts.worktrees.of_helpers(room.chat().id()).await.unwrap();
  assert_eq!(left.iter().map(|own| own.helper).collect::<Vec<_>>(), [None, None]);
}

async fn screen_number_of_the_first_message(room: &Arc<Room>) -> u64 {
  let mut screen = Screen::of(room);
  let seen = screen.until(|what| matches!(what, What::Said(_))).await;
  seen.last().unwrap().0
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_goes_on_in_its_worktree_and_reads_what_its_agent_may_not_change_there() {
  let office = with_repository(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Write).await;
  let project = office.shown("app");
  let inside = async move |stage: Stage| {
    stage.step(Step::Session("h1".into())).await;
    succeeds(stage.uses("write_file", json!({"path": "b.txt", "content": "b"})).await);
    // The folder of its agent is outside for it.
    let answer = stage
      .uses(
        "write_file",
        json!({"path": format!(r"{project}\c.txt"), "content": "c"}),
      )
      .await;
    refused(answer, "The user said no");
  };
  office.cast.plays(CODEX, scene(inside));
  let again = async |stage: Stage| {
    // It has read this file before, so it may change it.
    succeeds(stage.uses("edit_file", edit("b.txt", "b", "bb")).await);
  };
  office.cast.plays(CODEX, scene(again));
  let gives_it = async |stage: Stage| {
    succeeds(
      stage
        .uses("delegate", gives("Codex", "winter", json!({"worktree": true})))
        .await,
    );
    let own = json!({"path": ".simpleharness/worktrees/winter/b.txt"});
    assert!(succeeds(stage.uses("read_file", own).await).contains("\tb"));
    let on = json!({"agent": "Codex", "helper": 1, "task": "Again.", "worktree": true});
    succeeds(stage.uses("delegate", on).await);
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  say(&room, "Build it.", CLAUDE).await;
  let (number, approval) = screen.approval().await;
  let [
    Need::Change {
      outside: true, path, ..
    },
  ] = &approval.needs[..]
  else {
    panic!("{approval:?}")
  };
  assert!(path.ends_with(r"app\c.txt"), "{path}");
  let deny = Reply::Decision(Decision::Deny { why: None });
  room.answer(number, deny).await.unwrap();
  screen.done().await;
  assert_eq!(
    fs::read_to_string(office.path("app/.simpleharness/worktrees/winter/b.txt")).unwrap(),
    "bb"
  );
  assert!(!office.path("app/b.txt").exists() && !office.path("app/c.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_in_a_worktree_gets_no_yes_for_the_folder_of_its_agent() {
  let write = json!({"path": "b.txt", "content": "b"});
  let reset = json!({"command": "git reset --hard"});
  let is_command: fn(&Offer) -> bool = |offer| matches!(offer, Offer::Command(_));
  let is_tool: fn(&Offer) -> bool = |offer| matches!(offer, Offer::Tool(_));
  for (mode, tool, arguments, for_the_chat) in [
    (Mode::Write, "run_command", reset, is_command),
    (Mode::Read, "write_file", write, is_tool),
  ] {
    let office = with_repository(&[]).await;
    let (room, mut screen, _goes_on) = begins(&office, mode).await;
    let uses = async move |stage: Stage| drop(succeeds(stage.uses(tool, arguments).await));
    for _ in 0..2 {
      office.cast.plays(CODEX, scene(uses.clone()));
    }
    let gives_it = async move |stage: Stage| {
      for _ in 0..2 {
        succeeds(
          stage
            .uses("delegate", gives("Codex", "winter", json!({"worktree": true})))
            .await,
        );
      }
      uses(stage).await;
    };
    office.cast.plays(CLAUDE, scene(gives_it));
    say(&room, "Go.", CLAUDE).await;
    let mut asked = Vec::new();
    for _ in 0..2 {
      let seen = screen.until(|what| matches!(what, What::Asked { .. })).await;
      let Some((
        number,
        What::Asked {
          who,
          question: Question::Approval(approval),
        },
      )) = seen.into_iter().last()
      else {
        panic!("it asks for an approval")
      };
      asked.push(who.helper);
      let offer = approval.offers.iter().position(for_the_chat);
      assert!(offer.is_some(), "{approval:?}");
      let allow = Reply::Decision(Decision::Allow { offer });
      room.answer(number, allow).await.unwrap();
    }
    assert_eq!(asked, [Some(1), None], "{tool}");
    let seen = screen.done().await;
    assert!(!seen.iter().any(|what| matches!(what, What::Asked { .. })), "{seen:?}");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_in_a_worktree_may_run_there_what_its_agent_may_in_the_folder_of_the_chat() {
  let office = with_repository(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Write).await;
  let runs = async |stage: Stage| {
    drop(succeeds(
      stage.uses("run_command", json!({"command": "echo same"})).await,
    ))
  };
  office.cast.plays(CODEX, scene(runs));
  let gives_it = async move |stage: Stage| {
    succeeds(stage.uses("run_command", json!({"command": "echo same"})).await);
    let order = gives("Codex", "winter", json!({"worktree": true}));
    succeeds(stage.uses("delegate", order).await);
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  say(&room, "Go.", CLAUDE).await;
  screen.allow(|offer| matches!(offer, Offer::Command(_))).await;
  let seen = screen.done().await;
  assert!(!seen.iter().any(|what| matches!(what, What::Asked { .. })), "{seen:?}");
}

#[tokio::test]
async fn helper_gets_no_worktree_where_none_can_be_made() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let gives_it = async |stage: Stage| {
    let order = gives("Codex", "winter", json!({"worktree": true}));
    let answer = stage.uses("delegate", order).await;
    refused(
      answer,
      "No worktree can be made here: A worktree needs git, and this project has no repository.",
    );
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  say(&room, "Build it.", CLAUDE).await;
  assert!(helped(&screen.done().await).is_empty());

  let office = with_repository(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let gives_it = async |stage: Stage| {
    let order = gives("Codex", "winter", json!({"worktree": true}));
    refused(
      stage.uses("delegate", order).await,
      "the user wants to see a plan first",
    );
  };
  office.cast.plays(CLAUDE, scene(gives_it));
  let plan = Message {
    command: Some(Slash::Plan),
    ..message("/plan Build it.")
  };
  let given_up = CancellationToken::new();
  room.say(plan, &with(CLAUDE), None, &given_up).await.unwrap();
  screen.done().await;
  assert!(!office.path("app/.simpleharness").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn helpers_in_one_folder_change_it_one_after_the_other_and_read_meanwhile() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let begun = CancellationToken::new();
  let begins_to_change = begun.clone();
  let changes = async move |stage: Stage| {
    let command = format!(
      "echo x > begun; {}; {} b.txt",
      until_there("go".as_ref()),
      here("Set-Content -Value first", "echo first >")
    );
    succeeds(stage.uses("run_command", json!({"command": command})).await);
    begins_to_change.cancelled().await;
  };
  let project = office.path("app");
  let also_changes = async move |stage: Stage| {
    until(|| project.join("begun").exists()).await;
    begun.cancel();
    refused(
      stage
        .uses("write_file", json!({"path": "b.txt", "content": "second"}))
        .await,
      "You have not read `b.txt`.",
    );
  };
  let project = office.path("app");
  let reads = async move |stage: Stage| {
    until(|| project.join("begun").exists()).await;
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    fs::write(project.join("go"), "").unwrap();
  };
  office.cast.plays(CODEX, scene(changes));
  office.cast.plays(CODEX, scene(also_changes));
  office.cast.plays(CODEX, scene(reads));
  let all = async |stage: Stage| {
    let order = |name: &str| stage.uses("delegate", gives("Codex", name, json!({})));
    let all = join_all([order("one"), order("two"), order("three")]).await;
    all.into_iter().for_each(|answer| drop(succeeds(answer)));
  };
  office.cast.plays(CLAUDE, scene(all));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  assert_eq!(fs::read_to_string(office.path("app/b.txt")).unwrap().trim(), "first");
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_that_is_done_as_the_turn_ends_is_told_of_once() {
  for _ in 0..12 {
    let office = Office::new(&[]).await;
    let (room, _, _goes_on) = begins(&office, Mode::Autopilot).await;
    let go = CancellationToken::new();
    office.cast.plays(CODEX, waits_for(&go, "Done.".into()));
    let ends = async move |stage: Stage| {
      succeeds(stage.uses("delegate", in_background("docs")).await);
      go.cancel();
      stage.hears().await;
    };
    office.cast.plays(CLAUDE, scene(ends));
    office.cast.plays(CLAUDE, says("c", "Good."));
    say(&room, "Go.", CLAUDE).await;
    is_quiet(&room).await;
    let mut screen = Screen::of(&room);
    let mut told = Vec::new();
    for _ in given_to(&office, CLAUDE) {
      told.extend(of_helpers(&screen.done().await));
    }
    assert_eq!(told.len(), 1, "{told:?}");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_that_is_done_as_all_is_stopped_begins_no_turn_after_that() {
  for _ in 0..12 {
    let office = Office::new(&[]).await;
    let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
    let go = CancellationToken::new();
    office.cast.plays(CODEX, waits_for(&go, "Done.".into()));
    office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
    office.cast.plays(CLAUDE, stands_still("c"));
    say(&room, "Go.", CLAUDE).await;
    screen.done().await;
    until(|| given_to(&office, CODEX).len() == 1).await;
    join(async { go.cancel() }, in_time(room.stop())).await;
    let turns = given_to(&office, CLAUDE).len();
    is_quiet(&room).await;
    assert_eq!(given_to(&office, CLAUDE).len(), turns);
  }
}

#[tokio::test]
async fn helper_whose_account_is_signed_out_is_left_to_the_person() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let signed_out: Scene = Box::new(|_| {
    Box::pin(async {
      Err(AgentError::SignedOut {
        agent: "Codex",
        command: "codex login",
      })
    })
  });
  office.cast.plays(CODEX, signed_out);
  office.cast.plays(CLAUDE, hands_out(vec![in_background("docs")]));
  office.cast.plays(CLAUDE, says("c", "Sign in first."));
  say(&room, "Go.", CLAUDE).await;
  screen.done().await;
  let told = of_helpers(&screen.done().await);
  assert!(matches!(&told[0].ended, Ended::Failed(failure) if failure.kind == FailureKind::SignedOut));
  let prompt = given_to(&office, CLAUDE).pop().unwrap().prompt;
  assert!(prompt.contains("Only the user can put that right."), "{prompt}");
}

#[tokio::test]
async fn helper_works_on_and_is_told_of_when_its_agent_is_let_go_for_a_message() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Autopilot).await;
  let go = CancellationToken::new();
  office
    .cast
    .plays_for(CODEX, "Do paint.", waits_for(&go, "It is green.".into()));
  office
    .cast
    .plays_for(CODEX, "Do sweep.", waits_for(&go, "It is clean.".into()));
  let waits = async |stage: Stage| {
    let gives = |name| stage.uses("delegate", gives("Codex", name, json!({})));
    let (paint, sweep) = tokio::join!(gives("paint"), gives("sweep"));
    for said in [succeeds(paint), succeeds(sweep)] {
      assert!(
        said.contains("`, works on in the background. You were let go before it is done"),
        "{said}"
      );
    }
    let heard = stage.hears().await;
    assert_eq!(
      heard.iter().map(|heard| &*heard.text).collect::<Vec<_>>(),
      ["Leave the roof."]
    );
    let list = succeeds(stage.uses("helpers", json!({})).await);
    assert_eq!(list.matches("`Codex`: works, for ").count(), 2, "{list}");
  };
  office.cast.plays(CLAUDE, scene(waits));
  for _ in 0..2 {
    office.cast.plays(CLAUDE, says("c", "Good."));
  }
  say(&room, "Paint it.", CLAUDE).await;
  let by = screen.begun().await;
  until(|| given_to(&office, CODEX).len() == 2).await;
  steers(&room, &by, "Leave the roof.").await;
  screen.done().await;
  assert!(room.works() && !room.chat().is_answering());

  go.cancel();
  let mut told = Vec::new();
  while told.len() < 2 {
    told.extend(of_helpers(&screen.done().await));
  }
  told.sort_by_key(|told| told.helper);
  let mut said: Vec<_> = told.iter().map(|told| &*told.said).collect();
  said.sort_unstable();
  assert_eq!(said, ["It is clean.", "It is green."]);
  assert!(told.iter().all(|told| told.ended == Ended::Done), "{told:?}");
  is_quiet(&room).await;
}

#[tokio::test]
async fn helper_is_waited_for_while_its_question_is_open_and_the_message_steers_only_after_that() {
  let office = Office::new(&[]).await;
  let (room, mut screen, _goes_on) = begins(&office, Mode::Write).await;
  let go = office.path("go");
  let runs = until_there(&go);
  let runs = async move |stage: Stage| {
    succeeds(stage.uses("run_command", json!({"command": runs})).await);
  };
  office.cast.plays(CODEX, scene(runs));
  let is_let_go = CancellationToken::new();
  let tells = is_let_go.clone();
  let waits = async move |stage: Stage| {
    let said = succeeds(stage.uses("delegate", gives("Codex", "run", json!({}))).await);
    tells.cancel();
    assert!(said.contains("You were let go"), "{said}");
    assert_eq!(stage.hears().await.len(), 1);
  };
  office.cast.plays(CLAUDE, scene(waits));
  for _ in 0..2 {
    office.cast.plays(CLAUDE, says("c", "Good."));
  }
  say(&room, "Run it.", CLAUDE).await;
  let by = screen.begun().await;
  let (question, _) = screen.asked().await;
  steers(&room, &by, "And quickly.").await;
  // Longer than anything is given that begins while a message waits.
  tokio::time::sleep(Duration::from_millis(1500)).await;
  assert!(!is_let_go.is_cancelled());
  let allow = Reply::Decision(Decision::Allow { offer: None });
  room.answer(question, allow).await.unwrap();
  screen.done().await;
  fs::write(&go, "").unwrap();
  let seen = screen.done().await;
  assert_eq!(of_helpers(&seen).len(), 1, "{seen:?}");
}
