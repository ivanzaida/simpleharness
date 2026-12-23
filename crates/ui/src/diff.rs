mod compared;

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
use crate::clock::Clock;
use crate::code::{ALL, Item, Opens, Place, Reading, Stands, copied, list};
use crate::controls::spinner;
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
      && self.shown.0.id() == other.shown.0.id()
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
    Element::component_keyed::<DiffView>(format!("{} {}", diff.id, diff.shown.0.id()), diff)
  }
}

/// Made once, in `create`, by whoever shows the change.
#[derive(Clone)]
pub struct Shown(Signal<Option<Seen>>);

#[derive(Clone)]
struct Seen {
  compared: Arc<Compared>,
  opened: Opened,
  items: Arc<Vec<Item>>,
  has_cut: bool,
}

impl Default for Shown {
  fn default() -> Self {
    Self(Signal::new(None))
  }
}

impl Shown {
  pub fn is_there(&self, change: &FileChange) -> bool {
    let is_it = |seen: &Seen| *seen.compared.wanted.change == *change;
    self.0.with(|seen| seen.as_ref().is_some_and(is_it))
  }

  /// `None` also for a change of which a text was left out.
  pub fn lines(&self) -> Option<Lines> {
    self.0.with(|seen| seen.as_ref()?.compared.lines)
  }

  /// Whether a line on the screen is cut. One that is folded does not count, nor one that a person has opened.
  pub fn has_cut(&self) -> bool {
    self.0.with(|seen| seen.as_ref().is_some_and(|seen| seen.has_cut))
  }

  fn holds(&self, wanted: &Wanted) -> bool {
    self
      .0
      .with_untracked(|seen| seen.as_ref().is_some_and(|seen| seen.compared.wanted == *wanted))
  }

  fn show(&self, compared: Compared) {
    let opened = self.0.with_untracked(|seen| {
      let same = seen.as_ref().filter(|seen| seen.compared.is_of(&compared.wanted));
      same.map(|seen| seen.opened.clone())
    });
    self
      .0
      .set(Some(Seen::of(Arc::new(compared), opened.unwrap_or_default())));
  }

  fn open(&self, place: &Place) {
    let seen = self.0.with_untracked(Clone::clone);
    if let Some(Seen {
      compared, mut opened, ..
    }) = seen
    {
      opened.open(place);
      self.0.set(Some(Seen::of(compared, opened)));
    }
  }
}

impl Seen {
  fn of(compared: Arc<Compared>, opened: Opened) -> Self {
    let (items, has_cut) = compared.items(&opened);
    Self {
      compared,
      opened,
      items: Arc::new(items),
      has_cut,
    }
  }
}

struct DiffView {
  reading: Reading,
  one_by_one: Arc<Mutex<()>>,
}

impl Component for DiffView {
  type Props = Diff;

  fn create(ctx: &mut Ctx) -> Self {
    let (id, shown) = {
      let diff = ctx.props::<Diff>();
      (diff.id.clone(), diff.shown.clone())
    };
    ctx.provide(Opens(Arc::new(move |place| shown.open(place))));
    Self {
      reading: Reading::provide(ctx, id),
      one_by_one: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let diff = ctx.props::<Diff>().clone();
    let wanted = diff.wanted();
    let comparing: FutureHandle<(), ()> = ctx.future(wanted.clone(), {
      let (shown, one_by_one) = (diff.shown.clone(), self.one_by_one.clone());
      move |wanted| compare(wanted, shown.clone(), one_by_one.clone())
    });
    let is_comparing = comparing.state().with(|state| state.is_pending());
    let seen = diff.shown.0.get().filter(|seen| seen.compared.is_of(&wanted));
    let mut stack = Stack::new().size(ALL, ALL).stack_align(StackAlignment::TopEnd);
    if let Some(Seen { compared, items, .. }) = seen {
      let lines = list(ctx, &self.reading, &items, compared.clone(), |list| {
        Stands::InPane.holds(list, 0.0)
      });
      let region = self
        .reading
        .region(Stands::InPane.frame(), &diff.label, move || copied(&items, &*compared));
      stack = stack.child(region.child(lines));
    }
    if is_comparing {
      stack = stack.child(Element::component_keyed::<Awaited>("awaited", diff.id));
    }
    stack
  }
}

/// A newer change ends this at its `await`, but nothing ends the comparing itself. So it has its turn with it: else each change
/// of a large file that an agent goes on changing would add another one.
async fn compare(wanted: Wanted, shown: Shown, one_by_one: Arc<Mutex<()>>) -> Result<(), ()> {
  if shown.holds(&wanted) {
    return Ok(());
  }
  let turn = one_by_one.lock_owned().await;
  let compared = spawn_blocking(move || (Compared::of(wanted), turn)).await;
  let (compared, _turn) = compared.map_err(|_| ())?;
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
      let clock = clock.clone();
      async move {
        clock.after(MOMENT).await;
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
      .describe("a11y_name", "Comparing")
      .padding(Space::Md)
      .child(spinner())
  }
}
