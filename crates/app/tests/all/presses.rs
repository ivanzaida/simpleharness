use std::sync::{Arc, Mutex};

use lurq::core::Effect;
use simpleharness::errand::Errand;
use simpleharness_link::messages::Ask;

use crate::support::scene::CSV;
use crate::support::stage::Stage;
use crate::support::words;

#[derive(Clone, Default)]
struct Pressed(Arc<Mutex<Vec<String>>>);

impl Pressed {
  fn add(&self, what: &str) {
    self.0.lock().unwrap().push(what.to_owned());
  }

  fn take(&self) -> Vec<String> {
    std::mem::take(&mut self.0.lock().unwrap())
  }
}

fn rename() -> Ask {
  Ask::Rename {
    chat: CSV,
    title: "Winter".to_owned(),
  }
}

type State = (bool, Option<String>);

struct States {
  noted: Arc<Mutex<Vec<State>>>,
  _watching: Effect,
}

impl States {
  fn of(errand: &Errand) -> Self {
    let noted = Arc::new(Mutex::new(Vec::new()));
    let (errand, notes) = (errand.clone(), noted.clone());
    let watching = Effect::new(move || {
      let refused = errand.refused().map(|refusal| words().told(&refusal.told).to_string());
      notes.lock().unwrap().push((errand.is_busy(), refused));
    });
    Self {
      noted,
      _watching: watching,
    }
  }

  /// Most are noted on the runner's thread, each a moment after the errand has it.
  fn once_there_are(&self, count: usize, stage: &Stage) -> Vec<State> {
    let are_there = || self.noted.lock().unwrap().len() >= count;
    stage.until(&format!("{count} states are noted"), are_there);
    self.noted.lock().unwrap().clone()
  }
}

#[test]
fn presses_that_ask_the_runner_are_busy_until_all_is_done() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let errand = Errand::default();
  let states = States::of(&errand);
  let was_busy = Pressed::default();
  let held = stage.holds(|ask| matches!(ask, Ask::Rename { .. }));
  for _ in 0..3 {
    let (own, is_busy) = (errand.clone(), was_busy.clone());
    errand.ask(&desk, rename(), move |_| {
      is_busy.add(if own.is_busy() { "busy" } else { "free" });
    });
  }
  stage.until("it was asked", || {
    !stage
      .asked(|ask| matches!(ask, Ask::Rename { .. }).then_some(()))
      .is_empty()
  });
  held.go();
  assert_eq!(
    states.once_there_are(3, &stage),
    [(false, None), (true, None), (false, None)]
  );
  assert_eq!(was_busy.take(), ["busy"], "the other two presses were none");
}

#[test]
fn presses_that_are_refused_say_so_when_they_are_over() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let errand = Errand::default();
  let states = States::of(&errand);
  stage.refuses(
    |ask| matches!(ask, Ask::Rename { .. }),
    "There is a chat `Winter` already.",
  );
  errand.ask(&desk, rename(), |_| unreachable!("it was refused"));
  states.once_there_are(3, &stage);
  errand.forget();
  let why = Some("There is a chat Winter already.".to_owned());
  assert_eq!(
    states.once_there_are(4, &stage),
    [(false, None), (true, None), (false, why), (false, None)],
    "it was never free without a reason"
  );
}
