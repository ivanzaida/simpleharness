use std::sync::Arc;

use super::compared::Compared;
use super::{Seen, Shown};
use crate::code::{Coloured, Job, LARGEST, Language, Sign, Texts, up_to};

/// In what lines cost. The change is not shown before so much has its colours.
const WITH_THE_CHANGE: usize = 64 * 1024;

/// Each is read as a whole, so that of a comment whose beginning is folded the rest is known as one.
#[derive(Clone, Default)]
pub(super) struct Sides([Option<Coloured>; 2]);

impl Sides {
  pub(super) fn of(compared: &Compared, seen: Option<&Seen>) -> Self {
    let mut may = up_to(WITH_THE_CHANGE);
    let mut side = |at: usize| {
      let language = Language::of_file(compared.names_by_side()[at])?;
      let before = seen.and_then(|seen| Some((seen.compared.texts_by_side()[at], seen.sides.0[at].clone()?)));
      let known = before.filter(|(_, coloured)| coloured.language() == language);
      let (was, mut coloured) = known.unwrap_or_else(|| ("", Coloured::of(language, LARGEST)));
      coloured.follow(was, compared.texts_by_side()[at], &mut may);
      Some(coloured)
    };
    let before = side(0);
    Self([before, side(1)])
  }

  fn is_whole(&self) -> bool {
    self.0.iter().flatten().all(Coloured::is_whole)
  }
}

#[derive(Clone)]
pub(super) struct Painted {
  pub(super) compared: Arc<Compared>,
  pub(super) sides: Arc<Sides>,
}

impl Texts for Painted {
  fn of(&self, sign: Sign) -> &str {
    self.compared.texts_by_side()[self.compared.side(sign)]
  }

  fn coloured(&self, sign: Sign) -> Option<&Coloured> {
    self.sides.0[self.compared.side(sign)].as_ref()
  }
}

#[derive(Clone)]
pub(super) struct Rest {
  compared: Arc<Compared>,
  shown: Shown,
}

impl PartialEq for Rest {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.compared, &other.compared)
  }
}

impl Rest {
  pub(super) fn of(seen: &Seen, shown: &Shown) -> Option<Self> {
    (!seen.sides.is_whole()).then(|| Self {
      compared: seen.compared.clone(),
      shown: shown.clone(),
    })
  }
}

impl Job for Rest {
  fn run(&self, is_wanted: impl Fn() -> bool) {
    let seen = self.shown.seen.get_untracked();
    let Some(seen) = seen.filter(|seen| Arc::ptr_eq(&seen.compared, &self.compared)) else {
      return;
    };
    let mut sides = (*seen.sides).clone();
    for (side, text) in sides.0.iter_mut().zip(self.compared.texts_by_side()) {
      if let Some(side) = side {
        side.follow(text, text, |_| is_wanted());
      }
    }
    if sides.is_whole() {
      self.shown.colour(&self.compared, sides);
    }
  }
}
