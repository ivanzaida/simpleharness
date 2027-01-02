use std::marker::PhantomData;
use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;

use crate::motion::{Behind, Veils};
use crate::signals::{Truth, set};

pub trait Dialog: Clone + PartialEq + Send + Sync + 'static {
  /// Has to be mounted with `opened.number()` as its key, or one that takes the place of another keeps what was typed there.
  fn draw(ctx: &mut Ctx, opened: Opened<Self>) -> Element;

  /// Whether the title bar is dimmed as well. Not for one that leaves the page as it is and goes away with a press beside it.
  fn dims(&self) -> bool {
    true
  }
}

#[derive(Clone, Copy, Debug)]
pub struct Own {
  pub name: &'static str,
  pub draws: fn(&mut Ctx, Opened<Own>) -> Element,
}

impl PartialEq for Own {
  fn eq(&self, other: &Self) -> bool {
    self.name == other.name
  }
}

impl Dialog for Own {
  fn draw(ctx: &mut Ctx, opened: Opened<Self>) -> Element {
    (opened.dialog.draws)(ctx, opened)
  }
}

#[derive(Clone)]
pub struct Opened<D> {
  dialog: D,
  open: Signal<bool>,
  entered: Entered,
  within: Option<Within>,
}

/// What a dialog finds around it, if that is something else than what the page has.
#[derive(Clone)]
struct Within {
  number: u64,
  provides: Arc<dyn Fn(&mut Ctx) + Send + Sync>,
}

#[derive(Clone)]
pub(crate) struct Entered {
  number: u64,
  enter: Arc<Mutex<Enter>>,
}

#[derive(Default)]
struct Enter {
  does: Option<Arc<dyn Fn() + Send + Sync>>,
  is_closed: bool,
}

impl<D> Opened<D> {
  pub fn number(&self) -> u64 {
    self.entered.number
  }

  pub fn dialog(&self) -> &D {
    &self.dialog
  }

  pub fn open(&self) -> &Signal<bool> {
    &self.open
  }

  /// Say it anew in each `render`, or Enter goes on with what an earlier one knew. A button, a menu or a field that has the
  /// focus gets the key first.
  pub fn on_enter(&self, does: impl Fn() + Send + Sync + 'static) {
    let mut enter = self.entered.lock();
    // A last `render` can come after the dialog is closed.
    if !enter.is_closed {
      enter.does = Some(Arc::new(does));
    }
  }

  /// What Enter does holds the dialog itself, and often a key that was typed. Nobody would ever free them.
  fn end(&self) {
    let does = {
      let mut enter = self.entered.lock();
      enter.is_closed = true;
      enter.does.take()
    };
    drop(does);
  }
}

impl Entered {
  pub fn number(&self) -> u64 {
    self.number
  }

  pub fn enter(&self) -> bool {
    let does = self.lock().does.clone();
    does.map(|does| does()).is_some()
  }

  fn lock(&self) -> MutexGuard<'_, Enter> {
    self.enter.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl<D> PartialEq for Opened<D> {
  fn eq(&self, other: &Self) -> bool {
    self.number() == other.number()
  }
}

#[derive(Clone)]
pub struct Dialogs<D> {
  shared: Arc<Inner<D>>,
  within: Option<Within>,
}

type Open<D> = Arc<[Opened<D>]>;

struct Inner<D> {
  all: Signal<Open<D>>,
  drawn: Mutex<Open<D>>,
  open: Truth<Vec<Opened<D>>, Open<D>>,
  next: AtomicU64,
  veils: Veils,
}

impl<D: Dialog> Default for Dialogs<D> {
  fn default() -> Self {
    let all = Signal::new(Open::default());
    let show = {
      let all = all.clone();
      move |open| set(&all, open)
    };
    Self {
      shared: Arc::new(Inner {
        all,
        drawn: Mutex::default(),
        open: Truth::new(Vec::new(), |open: &Vec<Opened<D>>| open.as_slice().into(), show),
        next: AtomicU64::new(1),
        veils: Veils::default(),
      }),
      within: None,
    }
  }
}

impl<D: Dialog> Dialogs<D> {
  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the outermost component provides what is around the page")
  }

  /// The same ones, but what is opened with these finds around it what `provides` gives, and is no other's of the same kind.
  /// `number` tells them apart.
  pub fn within(&self, number: u64, provides: impl Fn(&mut Ctx) + Send + Sync + 'static) -> Self {
    Self {
      shared: self.shared.clone(),
      within: Some(Within {
        number,
        provides: Arc::new(provides),
      }),
    }
  }

  pub fn open(&self, dialog: D) {
    let opened = self.opened(dialog);
    let gone = self.shared.open.change(|open| mem::replace(open, vec![opened]));
    gone.iter().for_each(Opened::end);
  }

  pub fn open_over(&self, dialog: D) {
    let opened = self.opened(dialog);
    self.shared.open.change(|open| {
      if open.last().is_none_or(|last| !self.is_it(last, &opened.dialog)) {
        open.push(opened);
      }
    });
  }

  fn opened(&self, dialog: D) -> Opened<D> {
    Opened {
      dialog,
      open: Signal::new(true),
      entered: Entered {
        number: self.shared.next.fetch_add(1, Ordering::Relaxed),
        enter: Arc::default(),
      },
      within: self.within.clone(),
    }
  }

  fn is_it(&self, opened: &Opened<D>, dialog: &D) -> bool {
    let number = |within: &Option<Within>| within.as_ref().map(|within| within.number);
    opened.dialog == *dialog && number(&opened.within) == number(&self.within)
  }

  pub fn close(&self, opened: &Opened<D>) {
    self.shared.open.change(|open| open.retain(|open| open != opened));
    opened.end();
  }

  pub fn close_all(&self) {
    let gone = self.shared.open.change(mem::take);
    gone.iter().for_each(Opened::end);
  }

  pub(crate) fn close_topmost(&self) {
    if let Some(topmost) = self.shared.all.with_untracked(|open| open.last().cloned()) {
      self.close(&topmost);
    }
  }

  /// The topmost one last.
  pub fn all(&self) -> &Signal<Arc<[Opened<D>]>> {
    &self.shared.all
  }

  pub fn is_open(&self) -> bool {
    self.topmost().is_some()
  }

  pub fn has(&self, dialog: &D) -> bool {
    self
      .shared
      .all
      .with_untracked(|open| open.iter().any(|opened| self.is_it(opened, dialog)))
  }

  /// One that another thread closes can be drawn for some frames more, and the focus is in it until then.
  pub fn has_or_still_draws(&self, dialog: &D) -> bool {
    self.has(dialog) || self.drawn().iter().any(|opened| self.is_it(opened, dialog))
  }

  pub(crate) fn veils(&self) -> &Veils {
    &self.shared.veils
  }

  pub(crate) fn dims_and_moves(&self, ctx: &Ctx, open: &[Opened<D>]) -> bool {
    let dimming = open.iter().filter(|opened| opened.dialog.dims());
    let dimming: Vec<_> = dimming.map(Opened::number).collect();
    self.shared.veils.follow_and_move(ctx, &dimming)
  }

  fn drawn(&self) -> MutexGuard<'_, Open<D>> {
    self.shared.drawn.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub(crate) fn topmost(&self) -> Option<Entered> {
    self
      .shared
      .all
      .with_untracked(|open| open.last().map(|opened| opened.entered.clone()))
  }
}

pub(crate) struct Host<D> {
  dialogs: Dialogs<D>,
}

impl<D: Dialog> Component for Host<D> {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let open = self.dialogs.all().get();
    self.dialogs.drawn().clone_from(&open);
    self.dialogs.dims_and_moves(ctx, &open);
    Column::new().with_children(
      open
        .iter()
        .map(|opened| Element::component_keyed::<Place<D>>(opened.number().to_string(), opened.clone())),
    )
  }
}

struct Place<D>(PhantomData<D>);

impl<D: Dialog> Component for Place<D> {
  type Props = Opened<D>;

  fn create(ctx: &mut Ctx) -> Self {
    let Opened { entered, within, .. } = ctx.props::<Opened<D>>().clone();
    let number = entered.number;
    if let Some(within) = within {
      (within.provides)(ctx);
    }
    let veils = Dialogs::<D>::of(ctx).veils().clone();
    ctx.provide(Behind { number, veils });
    Self(PhantomData)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<D>>().clone();
    D::draw(ctx, opened)
  }
}
