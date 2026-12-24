use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::{App, Tree};
use lurq::core::Effect;
use lurq::node::Element;
use simpleharness::desk::Desk;
use simpleharness::place::Proposal;
use simpleharness::side::panes::{Panes, PanesProps};
use simpleharness::start::TEXTS;
use simpleharness::story::Asked;
use simpleharness_link::approval::Approval;
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::Question;
use simpleharness_ui::{i18n, theme};
use tokio::runtime::{Builder, Handle};

use super::{change, to_change, who};
use crate::support::stage::Stage;

const TIMES: u64 = 1000;
const WINDOWS: u64 = 8;
const FILES: u64 = 4;
const PATIENCE: Duration = Duration::from_secs(20);

struct Page(Desk);

impl Component for Page {
  type Props = Desk;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = ctx.props::<Desk>().clone();
    desk.around().provide(ctx);
    ctx.provide(desk.clone());
    Self(desk)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = self.0.known.shown().get();
    ctx.mount::<Panes>(PanesProps { chat })
  }
}

/// That of a stage compares on one thread, so one file is always over before the next.
struct Window {
  app: App,
  tree: Tree,
  desk: Desk,
}

impl Window {
  fn new(stage: &Stage, compares_on: Handle) -> Self {
    let mut app = App::new();
    app.set_tokio_handle(compares_on);
    theme::install(&mut app);
    i18n::install(&app, &[TEXTS]);
    let mut tree = Tree::new();
    tree.resize(520, 848);
    let desk = stage.desk_of(tree.window().handle());
    tree.mount_root::<Page>(&mut app, desk.clone());
    let mut window = Self { app, tree, desk };
    window.until("the runner is there", |desk| desk.known.is_there());
    // What it says of the chat would come over what the test puts there.
    stage.settle();
    window
  }

  #[track_caller]
  fn until(&mut self, what: &str, holds: impl Fn(&Desk) -> bool) {
    let began = Instant::now();
    while !holds(&self.desk) {
      assert!(began.elapsed() < PATIENCE, "still not: {what}");
      self.tree.tick_futures();
      if self.tree.needs_redraw() {
        self.tree.pass_headless(&mut self.app);
      }
      thread::yield_now();
    }
  }
}

fn approval(round: u64) -> Approval {
  let files = (0..FILES).map(|at| {
    let text = match at == round % FILES {
      true => "x".repeat(5000),
      false => "one\n".repeat(150),
    };
    change(&format!("src/file{at}.rs"), None, Some(&text))
  });
  to_change(files.collect(), &[])
}

#[test]
fn panes_know_when_all_of_a_proposal_is_there_and_that_a_line_is_cut() {
  let compares = Builder::new_multi_thread()
    .worker_threads(4)
    .enable_all()
    .build()
    .unwrap();
  thread::scope(|scope| {
    for _ in 0..WINDOWS {
      let compares = compares.handle().clone();
      scope.spawn(move || {
        let stage = Stage::drawn();
        let mut window = Window::new(&stage, compares);
        let said: Arc<Mutex<Vec<Proposal>>> = Arc::default();
        let _listening = {
          let (said, shown) = (said.clone(), window.desk.side.shown().clone());
          Effect::new(move || said.lock().unwrap().extend(shown.get()))
        };
        let chat = window.desk.known.shown().get_untracked();
        for question in 1..=TIMES / WINDOWS {
          let asked = Asked {
            number: question,
            who: who("Codex"),
            question: Question::Approval(approval(question)),
          };
          chat.asked.set([Arc::new(asked)].into());
          let is_said = |desk: &Desk| desk.side.shown().with_untracked(Option::is_some);
          window.until("all of it is there", is_said);
          chat.asked.set(Arc::default());
          window.until("the pane is gone", |desk| !is_said(desk));
        }
        let lines = Lines {
          added: 3 * 150 + 1,
          removed: 0,
        };
        for proposal in said.lock().unwrap().iter() {
          assert!(proposal.cut && proposal.lines == lines, "{proposal:?}");
        }
      });
    }
  });
  compares.shutdown_background();
}
