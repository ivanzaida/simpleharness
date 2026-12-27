use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use simpleharness_core::hands::Program;
use simpleharness_core::tools::ToolAnswer;
use simpleharness_core::tools::computer::{Form, Means, Named, Proof};
use simpleharness_core::work::on_screen::{Pace, Stopped};
use simpleharness_link::on_screen::{Act, Order};
use simpleharness_link::settings::{Change, Theme};

use super::tool::{SCRIPTS, SLOW_HANDS, made_up};
use crate::support::computer::Bench;
use crate::support::project::{Project, refused, succeeds};

const SHORT: Duration = Duration::from_millis(200);
const LONG: Duration = Duration::from_secs(60);
const SETS: &str = "computer.open('Notes').window().set(2, 'typed');";
const LOOKS: &str = "const win = computer.open('Notes').window(); show(win.look());";

struct Shown {
  bench: Bench,
  project: Project,
}

impl Shown {
  async fn new(pace: Pace) -> Self {
    let bench = Bench::with_pace(made_up(SCRIPTS), notes_only(), pace).await;
    let project = Project::with_tools(vec![bench.tool(None)]);
    Self { bench, project }
  }

  async fn runs(&self, code: &str) -> ToolAnswer {
    let given = json!({"code": code, "description": "a test"});
    self.project.call("computer", given).await
  }

  fn acts(&self) -> Vec<Act> {
    let orders = self.bench.drawn.all_orders().into_iter();
    let acts = orders.filter_map(|order| match order {
      Order::Does { act, .. } => Some(act),
      _ => None,
    });
    acts.collect()
  }
}

fn notes_only() -> Proof {
  Proof {
    allow: Arc::new(Named(vec![Program::File(r"C:\Program Files\Notes\Notes.exe".into())])),
    form: Form::Script,
    sees: None,
  }
}

fn is_use(act: &Act) -> bool {
  matches!(act, Act::Uses { app, .. } if app == "Notes")
}

fn is_used(order: &Order) -> bool {
  matches!(order, Order::Does { act, .. } if is_use(act))
}

#[test]
fn computer_waits_no_longer_than_the_person_is_told() {
  let seconds = Duration::from_secs;
  let Means { pace, patience, .. } = Means::default();
  assert_eq!(patience, seconds(30));
  assert_eq!(pace.a_call_waits, seconds(10));
  assert_eq!(pace.silent_for, seconds(3));
  assert_eq!(pace.failures_within, seconds(60));
  assert_eq!(pace.stays_after_a_call, seconds(30));
  assert_eq!(pace.unused_for, seconds(5 * 60));
}

#[tokio::test]
async fn computer_is_seen_from_the_first_program_until_a_while_after_the_last_call() {
  let shown = Shown::new(Pace {
    stays_after_a_call: SHORT,
    ..Pace::default()
  })
  .await;
  succeeds(shown.runs("return 1").await);
  succeeds(shown.runs(&format!("{LOOKS} {SETS}")).await);
  let drawn = &shown.bench.drawn;
  let who = drawn.who();
  drawn.hears(&Order::Ends { who }).await;
  assert_eq!(drawn.starts(), 1);
  let orders = drawn.orders();
  assert_eq!(orders[0], Order::Theme(Theme::Dark));
  let begun = orders.iter().filter_map(|order| match order {
    Order::Begins(at_work) => Some(at_work.clone()),
    _ => None,
  });
  let begun: Vec<_> = begun.collect();
  assert!(begun.iter().all(|at_work| *at_work == begun[0]), "{begun:?}");
  assert_eq!((&*begun[0].agent, &*begun[0].chat_name), ("tester", "app"));
  assert!(shown.acts().iter().any(is_use) && shown.acts().ends_with(&[Act::Rests]));

  shown.bench.settings.change(Change::Theme(Theme::Light)).await.unwrap();
  drawn.hears(&Order::Theme(Theme::Light)).await;
  // Whoever comes back is somebody new.
  succeeds(shown.runs(LOOKS).await);
  drawn.until("it begins again", |drawn| drawn.who() != who).await;
  shown.bench.close().await;
}

#[tokio::test]
async fn computer_counts_the_wait_for_the_sign_from_when_the_hands_start() {
  let pace = Pace {
    a_call_waits: Duration::from_secs(1),
    ..Pace::default()
  };
  let bench = Bench::with_pace(made_up(SLOW_HANDS), notes_only(), pace).await;
  let project = Project::with_tools(vec![bench.tool(None)]);
  let shown = Shown { bench, project };
  shown.bench.drawn.begins("slow");
  refused(shown.runs(SETS).await, "is not there yet");
  assert!(shown.project.log()[1].actions.is_empty() && !shown.acts().iter().any(is_use));
  shown.bench.close().await;
}

#[tokio::test]
async fn computer_uses_no_program_before_it_can_be_seen() {
  let shown = Shown::new(Pace {
    a_call_waits: SHORT,
    starts_within: SHORT * 5,
    ..Pace::default()
  })
  .await;
  let drawn = &shown.bench.drawn;
  drawn.begins("late");
  refused(shown.runs(SETS).await, "is not there yet");
  assert!(shown.project.log()[1].actions.is_empty() && !shown.acts().iter().any(is_use));
  drawn
    .until("the first screen has read its instructions", |drawn| {
      drawn.starts() >= 1
    })
    .await;
  drawn.begins("ready");
  drawn.until("another one starts", |drawn| drawn.starts() >= 2).await;
  let began = Instant::now();
  while shown.runs(LOOKS).await.failed {
    assert!(began.elapsed() < LONG);
  }
  shown.bench.close().await;
}

#[tokio::test]
async fn computer_goes_on_once_it_is_seen_again() {
  let shown = Shown::new(Pace {
    silent_for: SHORT * 2,
    ..Pace::default()
  })
  .await;
  let drawn = &shown.bench.drawn;
  let code = format!("{LOOKS} try {{ win.waitFor({{ text: 'never' }}, 4) }} catch {{}} {SETS}");
  let breaks = async {
    drawn
      .until("it is used", |drawn| drawn.orders().iter().any(is_used))
      .await;
    drawn.breaks_off();
    drawn
      .until("a new one knows all", |drawn| {
        drawn.starts() == 2 && drawn.orders().iter().any(is_used)
      })
      .await;
    let orders = drawn.orders();
    assert!(
      matches!(&orders[..3], [Order::Theme(_), Order::Begins(_), Order::Does { .. }]),
      "{orders:?}"
    );
    drawn.says_nothing_more();
    drawn
      .until("silence is an end as well", |drawn| drawn.starts() == 3)
      .await;
  };
  let (answer, ()) = tokio::join!(shown.runs(&code), breaks);
  succeeds(answer);
  assert_eq!(shown.project.log()[1].actions.len(), 1);
  shown.bench.close().await;
}

#[tokio::test]
async fn computer_ends_the_call_after_the_third_failure() {
  let shown = Shown::new(Pace::default()).await;
  let drawn = &shown.bench.drawn;
  drawn.begins("broken");
  let began = Instant::now();
  refused(shown.runs(SETS).await, "until the next message of the user");
  assert_eq!(drawn.starts(), 3);
  assert!(shown.project.log()[1].actions.is_empty());
  // Without another try.
  drawn.begins("ready");
  refused(shown.runs(SETS).await, "until the next message of the user");
  assert_eq!(drawn.starts(), 3);
  assert!(began.elapsed() < LONG / 2, "{:?}", began.elapsed());
}

#[tokio::test]
async fn computer_leaves_nothing_running_that_nobody_uses() {
  let shown = Shown::new(Pace {
    stays_after_a_call: SHORT,
    unused_for: SHORT,
    ..Pace::default()
  })
  .await;
  let drawn = &shown.bench.drawn;
  for times in 1..=4 {
    succeeds(shown.runs(LOOKS).await);
    assert_eq!(drawn.starts(), times);
    drawn.until("it ends", |drawn| drawn.ends() == times).await;
  }
  shown.bench.close().await;
}

#[tokio::test]
async fn computer_ends_what_is_stopped_on_the_screen() {
  let mut shown = Shown::new(Pace::default()).await;
  let code = format!("{LOOKS} {SETS} win.waitFor({{ text: 'never' }}, 50)");
  let drawn = shown.bench.drawn.clone();
  let given = json!({"code": code, "description": "a test"});
  let mut call = Box::pin(shown.project.call("computer", given));
  let stops = async {
    drawn
      .until("it is used", |drawn| drawn.orders().iter().any(is_used))
      .await;
    drawn.is_pressed(drawn.who() + 1);
    drawn.is_pressed(drawn.who());
    shown.bench.stopped.recv().await.unwrap()
  };
  // Whoever hears of it ends the turn, and the call gives no answer until then.
  let Stopped { helper, .. } = tokio::select! {
    stopped = stops => stopped,
    answer = &mut call => panic!("{answer:?}"),
  };
  assert_eq!(helper, None);
  drawn.hears(&Order::Stopped { who: drawn.who() }).await;
  let too_early = tokio::time::timeout(Duration::from_secs(2), call).await;
  assert!(too_early.is_err(), "{too_early:?}");
  assert!(shown.bench.stopped.try_recv().is_err());
}
