use lurq::core::{Effect, Signal};
use simpleharness::desk::Desk;
use simpleharness::known::{AtLimit, Room, SignInTo, allowances};
use simpleharness_link::agent::{Amount, Credits, Limit, Money, Quota};
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Change, Typed};
use simpleharness_ui::usage::{Allowance, Credits as ShownCredits};

use crate::support::scene::{CLAUDE, DEEPSEEK, NORTHWIND, PERSONAL, TEAM, time};
use crate::support::stage::{Reach, Stage};
use crate::support::usage::{
  self, asked, at_limit, dollars, extra, five_hours, limits, money, once, says, week, week_of, with_credits, with_extra,
};
use crate::support::words;

const OPUS: Option<&str> = Some("claude-opus-5-6");
const SONNET: Option<&str> = Some("claude-sonnet-5-6");

fn in_words(counts: Option<Allowance>) -> String {
  let words = words();
  counts.map_or_else(String::new, |counts| {
    format!("{} · {}", words.allowance(&counts), words.used_or_left(&counts))
  })
}

fn counts(desk: &Desk, account: &str, model: Option<&str>) -> Option<Allowance> {
  desk.known.room(account, model)?.counts()
}

fn work() -> Quota {
  limits([
    five_hours(46, "2026-03-12 16:40"),
    week(71, "2026-03-16 09:00"),
    week_of("Opus", 92, "2026-03-16 09:00"),
  ])
}

fn full() -> Quota {
  limits([five_hours(100, "2026-03-12 16:40"), week(71, "2026-03-16 09:00")])
}

#[test]
fn usage_counts_the_fullest_limit_of_the_model() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let with_extra = |spent, of, quota| Quota {
    extra: extra(spent, of),
    ..quota
  };
  let of_opus = |percent| {
    limits([
      week(71, "2026-03-16 09:00"),
      week_of("Opus", percent, "2026-03-16 09:00"),
    ])
  };
  for (what, quota, model, expected) in [
    ("its own limit", work(), OPUS, "Week, Opus · 92% used"),
    ("that of another model does not", work(), SONNET, "Week · 71% used"),
    ("no model is chosen", work(), None, "Week · 71% used"),
    (
      "only others have one",
      limits([week_of("Opus", 92, "2026-03-16 09:00")]),
      SONNET,
      "",
    ),
    (
      "one has reset",
      limits([five_hours(100, "2026-03-12 14:20"), week(3, "2026-03-16 09:00")]),
      OPUS,
      "Week · 3% used",
    ),
    (
      "all have reset",
      with_extra(320, Some(2000), limits([week(100, "2026-03-12 14:20")])),
      OPUS,
      "",
    ),
    (
      "extra usage waits",
      with_extra(320, Some(2000), work()),
      OPUS,
      "Week, Opus · 92% used",
    ),
    (
      "it goes on with money",
      with_extra(320, Some(2000), full()),
      OPUS,
      "Extra usage · $16.80 left",
    ),
    (
      "without an end",
      with_extra(320, None, full()),
      OPUS,
      "Extra usage · $3.20 spent",
    ),
    (
      "that is spent as well",
      with_extra(2000, Some(2000), full()),
      OPUS,
      "5 hours · 100% used",
    ),
    (
      "only Opus goes on with it",
      with_extra(320, Some(2000), of_opus(100)),
      OPUS,
      "Extra usage · $16.80 left",
    ),
    (
      "and Sonnet with the plan",
      with_extra(320, Some(2000), of_opus(100)),
      SONNET,
      "Week · 71% used",
    ),
    (
      "it goes on with credits",
      with_credits(full()),
      OPUS,
      "Credits · 587 left",
    ),
    (
      "nobody has said how much of the plan is used",
      with_extra(320, Some(2000), Quota::default()),
      OPUS,
      "Extra usage · $16.80 left",
    ),
    ("no plan at all", money(842), OPUS, "Balance · $8.42 left"),
    ("nothing is said", Quota::default(), OPUS, ""),
  ] {
    says(&stage, CLAUDE, quota.clone());
    stage.until(what, || {
      let known = desk.known.usage_of(CLAUDE);
      known.and_then(|own| own.said).is_some_and(|said| said.quota == quota)
    });
    assert_eq!(in_words(counts(&desk, CLAUDE, model)), expected, "{what}");
  }
}

#[test]
fn usage_goes_beyond_the_plan_only_once_that_is_known_to_be_used_up() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  for (quota, goes_beyond) in [
    (with_extra(Quota::default()), false),
    (with_credits(Quota::default()), false),
    (with_extra(work()), false),
    (with_extra(full()), true),
    (with_credits(full()), true),
  ] {
    says(&stage, CLAUDE, quota.clone());
    stage.until("it is said", || {
      let known = desk.known.usage_of(CLAUDE);
      known.and_then(|own| own.said).is_some_and(|said| said.quota == quota)
    });
    let room = desk.known.room(CLAUDE, OPUS).unwrap();
    assert_eq!(matches!(room, Room::BeyondThePlan(_)), goes_beyond, "{room:?}");
    assert_eq!(desk.known.used_up(CLAUDE, OPUS), None);
  }
}

#[test]
fn usage_of_several_currencies_counts_the_one_that_is_paid_with() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let yuan = |left| Money {
    currency: "CNY".to_owned(),
    ..dollars(left)
  };
  for (money, expected) in [
    (vec![yuan(0), dollars(842)], "Balance · $8.42 left"),
    (vec![yuan(5610), dollars(842)], "Balance · ¥56.10 left"),
    (vec![yuan(0), dollars(42)], "Balance · $0.42 left"),
    (vec![yuan(0), dollars(0)], "Balance · ¥0.00 left"),
  ] {
    let quota = Quota {
      money,
      ..Quota::default()
    };
    says(&stage, DEEPSEEK, quota.clone());
    stage.until("it is said", || {
      desk
        .known
        .usage_of(DEEPSEEK)
        .is_some_and(|own| own.said.unwrap().quota == quota)
    });
    assert_eq!(in_words(counts(&desk, DEEPSEEK, None)), expected);
  }
}

#[test]
fn usage_of_credits_shows_whole_ones() {
  for (credits, expected) in [
    (Credits::Left(Amount(587_999_999)), ShownCredits::Left(587)),
    (Credits::Left(Amount(999_999)), ShownCredits::Left(0)),
    (Credits::Left(Amount(-5_000_000)), ShownCredits::Left(0)),
    (Credits::Unlimited, ShownCredits::Unlimited),
  ] {
    let quota = Quota {
      credits: Some(credits),
      ..Quota::default()
    };
    assert_eq!(*allowances(&quota), [Allowance::Credits(expected)]);
  }
}

#[test]
fn usage_at_the_limit_says_when_it_is_back() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let until = |until: &str, model: Option<&str>| {
    Some(Ok(AtLimit {
      until: Some(time(until)),
      model: model.map(str::to_owned),
    }))
  };
  let no_time = Some(Ok(AtLimit {
    until: None,
    model: None,
  }));
  let has = |says: &str| Some(Err(says.to_owned()));
  let hit = |model, until| vec![at_limit(CLAUDE, model, until)];
  type Case<'c> = (&'c str, Quota, Vec<Limit>, Option<Result<AtLimit, String>>);
  let cases: [Case<'_>; 15] = [
    ("much is left", work(), Vec::new(), has("Week, Opus · 92% used")),
    (
      "only the numbers say so",
      full(),
      Vec::new(),
      until("2026-03-12 16:40", None),
    ),
    (
      "a turn has hit it",
      work(),
      hit(None, Some("2026-03-12 16:00")),
      until("2026-03-12 16:00", None),
    ),
    (
      "nothing but the turn",
      Quota::default(),
      hit(None, None),
      no_time.clone(),
    ),
    (
      "the later one counts",
      limits([week_of("Opus", 100, "2026-03-18 01:00")]),
      hit(None, Some("2026-03-12 16:00")),
      until("2026-03-18 01:00", Some("Opus")),
    ),
    (
      "the numbers know the time",
      full(),
      hit(None, None),
      until("2026-03-12 16:40", None),
    ),
    (
      "extra usage is on",
      with_extra(full()),
      Vec::new(),
      has("Extra usage · $16.80 left"),
    ),
    (
      "extra usage has not helped",
      with_extra(work()),
      hit(None, Some("2026-03-12 16:00")),
      until("2026-03-12 16:00", None),
    ),
    (
      "nor where the numbers say so too",
      with_extra(full()),
      hit(None, None),
      until("2026-03-12 16:40", None),
    ),
    (
      "extra usage has not helped another model",
      with_extra(full()),
      hit(Some("Sonnet"), Some("2026-03-12 16:40")),
      has("Extra usage · $16.80 left"),
    ),
    (
      "credits have not helped",
      with_credits(limits([week(61, "2026-03-15 13:30")])),
      hit(None, None),
      no_time.clone(),
    ),
    ("no money", money(0), hit(None, None), no_time.clone()),
    (
      "too many at once, for how long is not said",
      money(842),
      hit(None, None),
      no_time.clone(),
    ),
    (
      "too many at once",
      money(842),
      hit(None, Some("2026-03-12 14:35")),
      until("2026-03-12 14:35", None),
    ),
    (
      "another model",
      work(),
      hit(Some("Sonnet"), Some("2026-03-12 16:00")),
      has("Week, Opus · 92% used"),
    ),
  ];
  for (what, quota, hit, expected) in cases {
    stage.change(|world| world.limits = hit.clone());
    says(&stage, CLAUDE, quota.clone());
    stage.until(what, || {
      let known = desk.known.usage_of(CLAUDE);
      let is_said = known.and_then(|own| own.said).is_some_and(|said| said.quota == quota);
      is_said && *desk.known.limits().get_untracked() == hit
    });
    let room = desk.known.room(CLAUDE, OPUS).map(|room| match room {
      Room::UsedUp { limit, .. } => Ok(limit),
      room => Err(in_words(room.counts())),
    });
    assert_eq!(room, expected, "{what}");
    assert_eq!(desk.known.used_up(CLAUDE, OPUS), room.and_then(Result::ok), "{what}");
  }
}

fn asks(desk: &Desk, shown: &Signal<Vec<&'static str>>) -> Effect {
  let shown = shown.clone();
  desk
    .known
    .asks_for_usage(move || shown.get().into_iter().map(str::to_owned).collect())
}

#[test]
fn usage_is_asked_once_for_what_is_shown() {
  let stage = Stage::with(usage::world());
  let desk = stage.desk();
  let shown = Signal::new(vec![CLAUDE]);
  let asking = asks(&desk, &shown);
  stage.until("it is told", || {
    desk.known.usage_of(CLAUDE).is_some_and(|own| own.said.is_some())
  });
  assert_eq!(asked(&stage), once(&[CLAUDE]));

  shown.set(vec![CLAUDE]);
  says(&stage, CLAUDE, work());
  shown.set(vec![PERSONAL, CLAUDE]);
  shown.set(vec![DEEPSEEK, "nobody"]);
  shown.set(vec![CLAUDE]);
  stage.rests();
  assert_eq!(asked(&stage), once(&[CLAUDE, PERSONAL, DEEPSEEK, CLAUDE]));

  stage.forget_asked();
  shown.set(Vec::new());
  drop(asking);
  shown.set(vec![PERSONAL]);
  stage.rests();
  assert_eq!(asked(&stage), [], "nobody shows it any more");
}

#[test]
fn usage_is_asked_again_once_the_window_is_in_front() {
  let stage = Stage::with(usage::world());
  let desk = stage.desk();
  let shown = Signal::new(vec![CLAUDE]);
  let in_front = desk.places.in_front().clone();
  in_front.set(false);
  let _asking = asks(&desk, &shown);
  shown.set(vec![CLAUDE, PERSONAL]);
  stage.rests();
  assert_eq!(asked(&stage), [], "nobody sees it");
  in_front.set(true);
  stage.rests();
  assert_eq!(asked(&stage), once(&[CLAUDE, PERSONAL]));
}

#[test]
fn usage_is_asked_again_for_another_key_and_after_a_sign_in() {
  let stage = Stage::with(usage::world());
  let desk = stage.desk();
  let shown = Signal::new(vec![TEAM, NORTHWIND]);
  let _asking = asks(&desk, &shown);
  let failed = |account: &str| desk.known.usage_of(account).is_some_and(|own| own.unsaid.is_some());
  stage.until("both do not answer", || failed(TEAM) && failed(NORTHWIND));
  stage.forget_asked();

  let change = Change::AccountKey {
    account: TEAM.to_owned(),
    key: Some(Typed::new("another key")),
  };
  stage.change(|world| world.quotas.insert(TEAM.to_owned(), money(300)));
  let changed = stage.block_on(desk.known.ask(Ask::Change(change)));
  assert!(changed.is_ok(), "{changed:?}");
  stage.until("the new key says how much there is", || {
    in_words(counts(&desk, TEAM, None)) == "Balance · $3.00 left"
  });
  assert_eq!(asked(&stage), once(&[TEAM]));

  stage.change(|world| {
    world
      .quotas
      .insert(NORTHWIND.to_owned(), limits([week(5, "2026-03-16 09:00")]))
  });
  let to = SignInTo::Account(NORTHWIND.to_owned());
  desk.known.sign_in(to.clone());
  stage.signs_in(&to);
  stage.until("the account says how much is used", || {
    in_words(counts(&desk, NORTHWIND, None)) == "Week · 5% used"
  });
  assert_eq!(asked(&stage), once(&[TEAM, NORTHWIND]));
}

#[test]
fn usage_is_asked_again_when_the_runner_is_back() {
  let stage = Stage::with(usage::world());
  let desk = stage.desk();
  let _asking = asks(&desk, &Signal::new(vec![CLAUDE]));
  let is_known = || !in_words(counts(&desk, CLAUDE, OPUS)).is_empty();
  stage.until("it is known", is_known);
  stage.forget_asked();

  let held = stage.holds(|ask| matches!(ask, Ask::Usage { .. }));
  stage.crash();
  stage.until("the next runner is asked", || asked(&stage) == once(&[CLAUDE]));
  assert!(is_known(), "what was said before stays until something newer is said");
  held.go();
  says(&stage, CLAUDE, limits([week(75, "2026-03-16 09:00")]));
  stage.until("the newest counts", || {
    in_words(counts(&desk, CLAUDE, OPUS)) == "Week · 75% used"
  });
}

#[test]
fn usage_of_an_account_that_is_removed_is_gone() {
  let stage = Stage::with(usage::world());
  let desk = stage.desk();
  let _asking = asks(&desk, &Signal::new(vec![CLAUDE, DEEPSEEK]));
  stage.until("it is known", || desk.known.usage().get().len() == 2);
  stage.forget_asked();
  let removed = stage.block_on(desk.known.ask(Ask::Change(Change::RemoveAccount(CLAUDE.to_owned()))));
  assert!(removed.is_ok(), "{removed:?}");
  stage.until("it is gone", || desk.known.usage_of(CLAUDE).is_none());
  stage.rests();
  assert_eq!(asked(&stage), []);
  assert_eq!(desk.known.room(CLAUDE, None), None);
}

#[test]
fn usage_is_refreshed_for_every_account() {
  let stage = Stage::with(usage::world());
  let desk = stage.desk();
  desk.known.refresh_usage();
  let accounts = stage.world(|world| world.settings.accounts.clone());
  let all: Vec<_> = accounts.iter().map(|account| (account.id.clone(), true)).collect();
  stage.until("all are asked", || asked(&stage) == all);

  stage.forget_asked();
  stage.reach(Reach::Waits);
  stage.crash();
  stage.until("the runner is gone", || !desk.known.is_there());
  desk.known.refresh_usage();
  stage.rests();
  assert_eq!(asked(&stage), []);
}
