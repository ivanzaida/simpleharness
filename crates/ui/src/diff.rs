mod compared;
mod sides;

use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FutureHandle};
use lurq::components::{Row, Stack};
use lurq::core::Signal;
use lurq::layout::StackAlignment;
use lurq::node::Element;
use simpleharness_link::approval::FileChange;
use simpleharness_link::changes::Lines;
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;

use self::compared::{Compared, Opened, Wanted};
use self::sides::{Painted, Rest, Sides};
use crate::clock::Clock;
use crate::code::{ALL, Beside, Item, Opens, Place, Reading, Stands, Stood, copied, list};
use crate::controls::spinner;
use crate::i18n::Words;
use crate::signals::Truth;
use crate::theme::Space;

/// Most changes are compared before anybody sees that they are awaited.
const MOMENT: Duration = Duration::from_millis(300);

/// It fills the room that it is given, which has to have a height.
#[derive(Clone)]
pub struct Diff {
  pub id: Arc<str>,
  pub label: Arc<str>,
  pub change: Arc<FileChange>,
  pub moved_from: Option<Arc<str>>,
  /// Then a line that is too long opens whole, for a person decides about it.
  pub is_proposed: bool,
  pub shown: Shown,
}

impl PartialEq for Diff {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id
      && self.label == other.label
      && self.wanted() == other.wanted()
      && self.shown.seen.id() == other.shown.seen.id()
  }
}

impl Diff {
  fn wanted(&self) -> Wanted {
    Wanted {
      change: self.change.clone(),
      moved_from: self.moved_from.clone(),
      is_proposed: self.is_proposed,
    }
  }
}

impl From<Diff> for Element {
  fn from(diff: Diff) -> Self {
    Element::component_keyed::<DiffView>(format!("{} {}", diff.id, diff.shown.seen.id()), diff)
  }
}

/// Made once by whoever shows the change, and kept as long as it is to be scrolled and opened as it was.
#[derive(Clone)]
pub struct Shown {
  source_only: bool,
  seen: Signal<Option<Seen>>,
  /// A comparison is done on another thread than the one on which a person opens something.
  kept: Arc<Truth<Kept, Option<Seen>>>,
  /// What was compared last. Whoever compares holds this until it is shown.
  last: Arc<Mutex<Option<Wanted>>>,
  stood: Stood,
}

#[derive(Default)]
struct Kept {
  compared: Option<Arc<Compared>>,
  sides: Arc<Sides>,
  opened: Opened,
}

#[derive(Clone)]
struct Seen {
  compared: Arc<Compared>,
  sides: Arc<Sides>,
  items: Arc<Vec<Item>>,
  has_cut: bool,
}

impl Default for Shown {
  fn default() -> Self {
    let seen = Signal::new(None);
    let kept = Truth::new(Kept::default(), Seen::of, {
      let seen = seen.clone();
      move |now| seen.set(now)
    });
    Self {
      source_only: false,
      seen,
      kept: Arc::new(kept),
      last: Arc::default(),
      stood: Stood::default(),
    }
  }
}

impl Shown {
  pub fn source() -> Self {
    Self {
      source_only: true,
      ..Self::default()
    }
  }

  pub fn is_there(&self, change: &FileChange) -> bool {
    let is_it = |seen: &Seen| *seen.compared.wanted.change == *change;
    self.seen.with(|seen| seen.as_ref().is_some_and(is_it))
  }

  /// `None` also for a change of which a text was left out.
  pub fn lines(&self) -> Option<Lines> {
    self.seen.with(|seen| seen.as_ref()?.compared.lines)
  }

  /// Whether a line on the screen is cut. One that is folded does not count, nor one that a person has opened.
  pub fn has_cut(&self) -> bool {
    self.seen.with(|seen| seen.as_ref().is_some_and(|seen| seen.has_cut))
  }

  fn show(&self, compared: Compared) {
    let sides = Sides::of(&compared, self.seen.get_untracked().as_ref());
    self.kept.change(|kept| {
      let before = kept.compared.as_ref();
      if !before.is_some_and(|before| before.is_of(&compared.wanted)) {
        kept.opened = Opened::default();
      }
      kept.compared = Some(Arc::new(compared));
      kept.sides = Arc::new(sides);
    });
  }

  fn colour(&self, compared: &Arc<Compared>, sides: Sides) {
    self.kept.change(|kept| {
      if kept.compared.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, compared)) {
        kept.sides = Arc::new(sides);
      }
    });
  }

  fn open(&self, place: &Place) {
    self.kept.change(|kept| kept.opened.open(place));
  }
}

impl Seen {
  fn of(kept: &Kept) -> Option<Self> {
    let compared = kept.compared.clone()?;
    let (items, has_cut) = compared.items(&kept.opened);
    Some(Self {
      compared,
      sides: kept.sides.clone(),
      items: Arc::new(items),
      has_cut,
    })
  }
}

struct DiffView {
  reading: Reading,
}

impl Component for DiffView {
  type Props = Diff;

  fn create(ctx: &mut Ctx) -> Self {
    let (id, shown) = {
      let diff = ctx.props::<Diff>();
      (diff.id.clone(), diff.shown.clone())
    };
    let stood = shown.stood.clone();
    ctx.provide(Opens(Arc::new(move |place| shown.open(place))));
    Self {
      reading: Reading::provide(ctx, id, stood),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let diff = ctx.props::<Diff>().clone();
    let wanted = diff.wanted();
    let comparing: FutureHandle<(), ()> = ctx.future(wanted.clone(), {
      let shown = diff.shown.clone();
      move |wanted| compare(wanted, shown.clone())
    });
    let is_comparing = comparing.state().with(|state| state.is_pending());
    let seen = diff.shown.seen.get().filter(|seen| seen.compared.is_of(&wanted));
    let mut stack = Stack::new().size(ALL, ALL).stack_align(StackAlignment::TopEnd);
    if let Some(seen) = seen {
      let rest = Rest::of(&seen, &diff.shown).map(|rest| Element::component_keyed::<Beside<Rest>>("colours", rest));
      let Seen {
        compared, sides, items, ..
      } = seen;
      let texts = Arc::new(Painted { compared, sides });
      let lines = list(ctx, &self.reading, &items, texts.clone(), |list| {
        Stands::InPane.holds(list, 0.0)
      });
      let words = Words::of(ctx);
      let region = self.reading.region(Stands::InPane.frame(), &diff.label, move || {
        copied(&words, &items, &*texts)
      });
      stack = stack.child(region.child(lines).with_children(rest));
    }
    if is_comparing {
      stack = stack.child(Element::component_keyed::<Awaited>("awaited", diff.id));
    }
    stack
  }
}

/// A newer change ends this at its `await`, but nothing ends the comparing itself. So it has its turn with it: else each change
/// of a large file that an agent goes on changing would add another one.
async fn compare(wanted: Wanted, shown: Shown) -> Result<(), ()> {
  let last = shown.last.clone().lock_owned().await;
  if last.as_ref() == Some(&wanted) {
    return Ok(());
  }
  let prepare = if shown.source_only {
    Compared::source
  } else {
    Compared::of
  };
  let compared = spawn_blocking(move || (prepare(wanted), last)).await;
  let (compared, mut last) = compared.map_err(|_| ())?;
  *last = Some(compared.wanted.clone());
  shown.show(compared);
  Ok(())
}

struct Awaited {
  waiting: FutureHandle<(), ()>,
}

impl Component for Awaited {
  type Props = Arc<str>;

  fn create(ctx: &mut Ctx) -> Self {
    let clock = Clock::of(ctx);
    let waiting = ctx.future((), move |()| {
      let moment = clock.after(MOMENT);
      async move {
        moment.await;
        Ok(())
      }
    });
    Self { waiting }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let is_long = self.waiting.state().with(|state| state.is_fulfilled());
    if !is_long {
      return Row::new();
    }
    Row::new()
      .id(format!("{}-awaited", ctx.props::<Arc<str>>()))
      .describe("a11y_role", "status")
      .describe("a11y_name", Words::of(ctx).t("diff.comparing"))
      .padding(Space::Md)
      .child(spinner())
  }
}

#[cfg(test)]
mod tests {
  use std::pin::pin;
  use std::sync::{Arc, Barrier};
  use std::task::{Context, Waker};
  use std::thread;

  use simpleharness_link::approval::{FileChange, Part};
  use tokio::runtime::Runtime;

  use super::compared::{Compared, Wanted};
  use super::{Shown, compare};
  use crate::code::{Item, Place};

  fn change(changed: usize) -> Wanted {
    let text = |changed: usize| {
      let lines = (0..2000).map(|line| {
        if line == changed {
          "changed\n".to_owned()
        } else {
          format!("{line}\n")
        }
      });
      Some(Part::Whole(lines.collect()))
    };
    let change = FileChange {
      path: "src/import/csv.rs".to_owned(),
      before: text(usize::MAX),
      after: text(changed),
    };
    Wanted {
      change: Arc::new(change),
      moved_from: None,
      is_proposed: false,
    }
  }

  fn shows(shown: &Shown, wanted: &Wanted) -> bool {
    let seen = shown.seen.get_untracked();
    seen.is_some_and(|seen| seen.compared.wanted == *wanted)
  }

  #[test]
  fn code_opens_what_is_folded_while_a_newer_change_comes() {
    let (first, second) = (change(1000), change(1001));
    for _ in 0..100 {
      let shown = Shown::default();
      shown.show(Compared::of(first.clone()));
      let newer = Compared::of(second.clone());
      let both = Barrier::new(2);
      thread::scope(|scope| {
        scope.spawn(|| {
          both.wait();
          shown.show(newer);
        });
        both.wait();
        shown.open(&Place::Folded(0..997));
      });
      assert!(shows(&shown, &second), "the newer change is there");
      let items = shown.seen.get_untracked().unwrap().items;
      let folded = items.iter().filter(|item| matches!(item, Item::Folded(_)));
      assert_eq!(folded.count(), 1, "what was opened is open");
    }
  }

  #[test]
  fn code_shows_a_change_that_comes_back_while_another_one_is_nearly_there() {
    let runtime = Runtime::new().unwrap();
    let (shown, first, second) = (Shown::default(), change(1000), change(1001));
    runtime.block_on(compare(first.clone(), shown.clone())).unwrap();
    let mut nearly = runtime.block_on(shown.last.clone().lock_owned());
    let mut again = pin!(compare(first.clone(), shown.clone()));
    let is_ready = again.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready();
    assert!(!is_ready, "it has to wait for what the other one still does");
    shown.show(Compared::of(second.clone()));
    *nearly = Some(second);
    drop(nearly);
    runtime.block_on(again).unwrap();
    assert!(shows(&shown, &first));
  }
}
