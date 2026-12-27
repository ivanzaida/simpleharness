use std::cell::RefCell;
use std::mem::take;
use std::panic::resume_unwind;
use std::rc::Rc;

use self::known::Kept;
use self::session::Session;
use super::{Call, End, Run, Work, World};

mod answer;
mod engine;
mod heard;
mod known;
mod list;
mod session;
mod words;

pub use list::words;

/// It lives as long as the program, and holds one [`Look`](super::Look) for all agents.
pub struct Scripts {
  world: Rc<dyn World>,
  kept: Kept,
}

impl Scripts {
  pub fn new(world: Box<dyn World>) -> Self {
    Self {
      world: world.into(),
      kept: Kept::default(),
    }
  }

  pub fn run(&mut self, run: Run, call: &Call) -> End {
    let Run {
      who,
      work,
      sees,
      memory,
      last_number,
      ..
    } = run;
    let counts_in = match work {
      Work::Script(_) => "line",
      Work::List(_) => "action",
    };
    let session = Session::new(
      self.world.clone(),
      take(&mut self.kept),
      last_number,
      who,
      sees,
      counts_in,
      call.clone(),
    );
    let session = Rc::new(RefCell::new(session));
    super::timing::begin();
    let (failure, memory) = match &work {
      Work::Script(code) => engine::run(&session, code, &memory),
      Work::List(actions) => (list::run(&mut session.borrow_mut(), actions), Ok(None)),
    };
    let mut session = session.borrow_mut();
    if let Some(broken) = session.broken.take() {
      session.let_go();
      resume_unwind(broken);
    }
    let end = session.end(failure, memory);
    self.kept = take(&mut session.kept);
    let parts = super::timing::take();
    if !parts.is_empty() {
      call.parts_us(&parts);
    }
    end
  }
}
