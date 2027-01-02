use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::hands::look::Tree;
use crate::hands::{App, Handle, Look, Mark, Picture, Program, Seen, Since};
use crate::question::Who;

/// After that it has broken off, or somebody has closed it before it was ready.
const LONGEST_START: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct Kept {
  pub look: Option<Box<dyn Look>>,
  pub last_picture: Option<(Mark, Picture)>,
  view_context: u64,
  known: Vec<Known>,
  starting: Vec<(Program, Instant)>,
}

pub struct Known {
  who: Who,
  window: Handle,
  pub last: Option<Last>,
  pub shown: Option<String>,
  /// Only one that was in an answer, for in that the model counts its points.
  pub picture: Option<Framed>,
}

#[derive(Clone)]
pub struct Last {
  pub mark: Mark,
  pub tree: Rc<Tree>,
}

impl Last {
  pub fn of(seen: &Seen) -> Self {
    Self {
      mark: seen.mark,
      tree: seen.tree.clone(),
    }
  }
}

impl From<Since> for Last {
  fn from(Since { mark, tree, .. }: Since) -> Self {
    Self { mark, tree }
  }
}

#[derive(Clone, Copy)]
pub struct Framed {
  pub mark: Mark,
  pub width: u32,
  pub height: u32,
}

impl Kept {
  pub fn in_context(&mut self, context: u64) {
    if context != self.view_context {
      self.view_context = context;
      self.known.clear();
      self.last_picture = None;
    }
  }

  pub fn marks(&self) -> impl Iterator<Item = Mark> {
    self.known.iter().flat_map(|known| {
      let picture = known.picture.map(|framed| framed.mark);
      known.last.as_ref().map(|last| last.mark).into_iter().chain(picture)
    })
  }

  pub fn known(&mut self, who: &Who, window: Handle) -> &mut Known {
    let known = &mut self.known;
    let at = known
      .iter()
      .position(|known| known.window == window && known.who == *who);
    let at = at.unwrap_or_else(|| {
      known.push(Known {
        who: who.clone(),
        window,
        last: None,
        shown: None,
        picture: None,
      });
      known.len() - 1
    });
    &mut known[at]
  }

  pub fn has_started(&mut self, app: &App) {
    self.has_shown_a_window(app);
    self.starting.push((app.program.clone(), Instant::now()));
  }

  pub fn has_shown_a_window(&mut self, app: &App) {
    self.starting.retain(|(program, _)| *program != app.program);
  }

  pub fn starts_since(&self, app: &App) -> Option<Duration> {
    let (_, started) = self.starting.iter().find(|(program, _)| *program == app.program)?;
    Some(started.elapsed()).filter(|since| *since < LONGEST_START)
  }
}
