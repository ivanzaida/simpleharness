use std::marker::PhantomData;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FutureHandle};
use lurq::components::Row;
use lurq::core::Signal;
use lurq::node::Element;
use tokio::task::spawn_blocking;

use super::coloured::{Coloured, LARGEST};
use super::language::Language;

pub(crate) trait Job: Clone + PartialEq + Send + Sync + 'static {
  fn run(&self, is_wanted: impl Fn() -> bool);
}

pub(crate) struct Beside<J>(PhantomData<fn() -> J>);

impl<J: Job> Component for Beside<J> {
  type Props = J;

  fn create(_: &mut Ctx) -> Self {
    Self(PhantomData)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let job = ctx.props::<J>().clone();
    let _running: FutureHandle<(), ()> = ctx.future(job, |job| async move {
      // Nothing ends a thread. It is told by this being gone.
      let wanted = Arc::new(());
      let is_wanted = Arc::downgrade(&wanted);
      let done = spawn_blocking(move || job.run(|| is_wanted.strong_count() > 0)).await;
      drop(wanted);
      done.map_err(|_| ())
    });
    Row::new()
  }
}

#[derive(Clone, Copy)]
pub(crate) enum Built {
  InView,
  /// lurq lays out text in several colours four times as long as in one. All at once would hold up the window, so they come
  /// in steps, each when the one before is drawn.
  Whole,
}

impl Built {
  fn largest(self) -> usize {
    match self {
      Self::InView => LARGEST,
      Self::Whole => 256 * 1024,
    }
  }

  fn has_room_after(self, costs: usize) -> bool {
    matches!(self, Self::InView) || costs < AT_ONCE
  }
}

/// In what lines cost. Nobody notices how long so much takes, so what is small is never plain at first.
const AT_ONCE: usize = 8 * 1024;

pub(crate) fn up_to(mut costs: usize) -> impl FnMut(usize) -> bool {
  move |line| match costs.checked_sub(line) {
    Some(left) => {
      costs = left;
      true
    }
    None => false,
  }
}

#[derive(Clone)]
pub(crate) struct Colours {
  built: Built,
  kept: Arc<Mutex<Option<Kept>>>,
  came: Signal<()>,
}

struct Kept {
  text: Arc<str>,
  coloured: Arc<Coloured>,
  awaited: Option<Awaited>,
}

/// It is not replaced by what the text has grown to since, or a text that goes on growing would never have its colours.
#[derive(Clone)]
struct Awaited {
  text: Arc<str>,
  steps: usize,
}

impl Colours {
  pub(crate) fn of(built: Built) -> Self {
    Self {
      built,
      kept: Arc::default(),
      came: Signal::new(()),
    }
  }

  /// The element works out what is still missing, and has to be in the tree for that.
  pub(crate) fn follow(&self, language: Option<Language>, text: &Arc<str>) -> (Option<Arc<Coloured>>, Option<Element>) {
    // Whoever renders with these colours does so again when more of them have come.
    self.came.get();
    let mut kept = lock(&self.kept);
    let Some(language) = language else {
      *kept = None;
      return (None, None);
    };
    if kept.as_ref().is_some_and(|kept| kept.coloured.language() != language) {
      *kept = None;
    }
    let kept = kept.get_or_insert_with(|| Kept {
      text: Arc::default(),
      coloured: Arc::new(Coloured::of(language, self.built.largest())),
      awaited: None,
    });
    kept.awaited = kept.awaited.take().filter(|awaited| text.starts_with(&*awaited.text));
    let costs = if kept.awaited.is_some() { 0 } else { AT_ONCE };
    Arc::make_mut(&mut kept.coloured).follow(&kept.text, text, up_to(costs));
    kept.text = text.clone();
    if kept.coloured.is_whole() {
      kept.awaited = None;
      return (Some(kept.coloured.clone()), None);
    }
    let awaited = kept.awaited.get_or_insert_with(|| Awaited {
      text: text.clone(),
      steps: 0,
    });
    let rest = Rest {
      language,
      awaited: awaited.clone(),
      built: self.built,
      kept: self.kept.clone(),
      came: self.came.clone(),
    };
    let rest = Element::component_keyed::<Beside<Rest>>("colours", rest);
    (Some(kept.coloured.clone()), Some(rest))
  }
}

#[derive(Clone)]
struct Rest {
  language: Language,
  awaited: Awaited,
  built: Built,
  kept: Arc<Mutex<Option<Kept>>>,
  came: Signal<()>,
}

impl PartialEq for Rest {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.kept, &other.kept) && self.language == other.language && self.awaited.is(&other.awaited)
  }
}

impl Awaited {
  fn is(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.text, &other.text) && self.steps == other.steps
  }
}

impl Job for Rest {
  fn run(&self, is_wanted: impl Fn() -> bool) {
    let begun = self
      .awaits(&mut lock(&self.kept))
      .map(|kept| (kept.text.clone(), kept.coloured.clone()));
    let Some((was, mut coloured)) = begun else { return };
    let mut costs = 0;
    // One line can cost more than a step, and has to be done as well.
    Arc::make_mut(&mut coloured).follow(&was, &self.awaited.text, |line| {
      let has_room = is_wanted() && self.built.has_room_after(costs);
      costs += line;
      has_room
    });
    if is_wanted() && self.keep(coloured) {
      self.came.set(());
    }
  }
}

impl Rest {
  fn awaits<'k>(&self, kept: &'k mut Option<Kept>) -> Option<&'k mut Kept> {
    let is_it = |kept: &&mut Kept| {
      let awaited = kept.awaited.as_ref();
      kept.coloured.language() == self.language && awaited.is_some_and(|awaited| awaited.is(&self.awaited))
    };
    kept.as_mut().filter(is_it)
  }

  fn keep(&self, coloured: Arc<Coloured>) -> bool {
    let mut kept = lock(&self.kept);
    let Some(kept) = self.awaits(&mut kept) else {
      return false;
    };
    kept.text = self.awaited.text.clone();
    kept.awaited = (!coloured.is_whole()).then(|| Awaited {
      text: self.awaited.text.clone(),
      steps: self.awaited.steps + 1,
    });
    kept.coloured = coloured;
    true
  }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
