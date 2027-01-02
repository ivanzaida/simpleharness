use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::import::{Found, Importable};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::told::Told;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{WIDTH, buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::imports::row;
use simpleharness_ui::motion::{come_and_go, unfolds};
use simpleharness_ui::rows::card;
use simpleharness_ui::signals::{set, until};
use simpleharness_ui::theme::Space;
use tokio_util::task::AbortOnDropHandle;

use crate::computers::names;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Known;
use crate::place::{Dialog, Opened};

const LOOKS_EVERY: Duration = Duration::from_secs(1);
const STOPS_TO_THINK: Duration = Duration::from_secs(5);

pub fn offers_at_start(desk: &Desk) -> AbortOnDropHandle<()> {
  let (desk, runtime) = (desk.clone(), desk.runtime().clone());
  AbortOnDropHandle::new(runtime.spawn(async move {
    tokio::select! {
      // The person can open it themselves meanwhile.
      () = until(desk.dialogs.all(), |all| all.iter().any(is_import)) => {}
      () = offers(&desk) => {}
    }
  }))
}

async fn offers(desk: &Desk) {
  until(desk.known.has_begun(), |has_begun| *has_begun).await;
  let is_busy = || desk.dialogs.is_open() || !desk.keys.have_rested(STOPS_TO_THINK);
  loop {
    let found = importable(&desk.known, true).await.unwrap_or_default();
    if found.servers.is_empty() {
      return;
    }
    if !is_busy() {
      return desk.dialogs.open_over(Dialog::ImportServers { found: found.into() });
    }
    while is_busy() {
      desk.clock.after(LOOKS_EVERY).await;
    }
  }
}

fn is_import(opened: &Opened) -> bool {
  matches!(opened.dialog(), Dialog::ImportServers { .. })
}

async fn importable(known: &Known, at_start: bool) -> Result<Importable, Refusal> {
  match known.ask(Ask::Importable { at_start }).await? {
    Reply::Importable(found) => Ok(found),
    _ => Ok(Importable::default()),
  }
}

pub(super) fn looks_what_is_left(ctx: &mut Ctx, desk: &Desk, names: Memo<Vec<Arc<str>>>) -> Signal<Arc<Importable>> {
  let left = ctx.signal(Arc::<Importable>::default());
  let (desk, shown, asks) = (desk.clone(), left.clone(), Arc::new(AtomicU64::new(0)));
  let imports = {
    let dialogs = desk.dialogs.clone();
    ctx.memo(move || dialogs.all().with(|all| all.iter().any(is_import)))
  };
  let is_there = {
    let known = desk.known.clone();
    ctx.memo(move || known.is_there())
  };
  ctx.on_effect(move || {
    names.with(|_| ());
    let (imports, is_there) = (imports.get(), is_there.get());
    if imports || !is_there {
      return;
    }
    let number = asks.fetch_add(1, Ordering::Relaxed) + 1;
    let (known, shown, asks) = (desk.known.clone(), shown.clone(), asks.clone());
    desk.spawn(async move {
      let found = importable(&known, false).await.unwrap_or_else(|refusal| Importable {
        unread: vec![refusal.told],
        ..Importable::default()
      });
      // Another one may have been asked for since, and its answer have come first.
      if asks.load(Ordering::Relaxed) == number {
        set(&shown, found.into());
      }
    });
  });
  left
}

#[derive(Clone, PartialEq)]
pub struct ImportServersProps {
  pub opened: Opened,
  pub found: Arc<Importable>,
}

pub struct ImportServers {
  state: State,
  told: Signal<Vec<Told>>,
}

#[derive(Clone)]
struct State {
  found: Signal<Arc<Importable>>,
  ticked: Signal<BTreeSet<String>>,
  imports: Errand,
}

/// One dialog has one.
impl PartialEq for State {
  fn eq(&self, other: &Self) -> bool {
    self.ticked.id() == other.ticked.id()
  }
}

impl Component for ImportServers {
  type Props = ImportServersProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let found = ctx.props::<ImportServersProps>().found.clone();
    let known = desk.known.clone();
    desk.spawn(async move { drop(known.ask(Ask::SawImport).await) });
    let all = found.servers.iter().filter(|one| one.hurdle.is_none());
    Self {
      state: State {
        ticked: Signal::new(all.map(|one| one.id.clone()).collect()),
        found: Signal::new(found),
        imports: Errand::default(),
      },
      told: ctx.signal(Vec::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<ImportServersProps>().opened.clone();
    let words = Words::of(ctx);
    let refusal = self.state.imports.refused().map(|refusal| refusal.told);
    let told = self.told.get().into_iter().chain(refusal);
    let told = told.map(|told| words.told(&told));
    let told = told.map(|told| (told.to_string(), refused(&told)));
    let below = come_and_go("below")
      .gap(Space::Lg)
      .row("keys", says(&words.t("servers.import.keys")))
      .rows(told);
    let bottom = BottomProps {
      state: self.state.clone(),
      opened: opened.clone(),
      told: self.told.clone(),
    };
    let desk = Desk::of(ctx);
    let title = names::title(
      &words,
      &desk,
      "servers.import.title",
      "computers.dialogs.import_servers",
    );
    question(ctx, &opened, &title)
      .id("import-dialog")
      .width(WIDTH)
      .child(says(&words.t("servers.import.note")))
      .child(Element::component_keyed::<List>("list", self.state.clone()))
      .child(below)
      .footer(Element::component_keyed::<Bottom>("bottom", bottom))
  }
}

struct List(State);

impl Component for List {
  type Props = State;

  fn create(ctx: &mut Ctx) -> Self {
    Self(ctx.props::<State>().clone())
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let found = self.0.found.get();
    let rows = found.servers.iter().map(|one| {
      let props = LineProps {
        one: one.clone(),
        state: self.0.clone(),
      };
      (one.id.as_str(), Element::component_keyed::<Line>(one.id.clone(), props))
    });
    let is_there = !found.servers.is_empty();
    // Without a server the failure below says what became of them.
    Column::new().width(Dimension::Pct(100.0)).child(unfolds(
      "found",
      is_there.then(|| card().child(come_and_go("rows").rows(rows)).into()),
    ))
  }
}

#[derive(Clone, PartialEq)]
struct LineProps {
  one: Found,
  state: State,
}

struct Line {
  is_ticked: Memo<bool>,
}

impl Component for Line {
  type Props = LineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let LineProps { one, state } = ctx.props::<LineProps>().clone();
    Self {
      is_ticked: ctx.memo(move || state.ticked.with(|ticked| ticked.contains(&one.id))),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LineProps { one, state } = ctx.props::<LineProps>().clone();
    let row = row(&Words::of(ctx), &one, self.is_ticked.get()).id(format!("import-{}", one.id));
    if !one.can_be_imported() {
      return Element::from(row);
    }
    let turns = move |_| {
      state.ticked.update(|ticked| {
        if !ticked.remove(&one.id) {
          ticked.insert(one.id.clone());
        }
      });
    };
    row.disabled(state.imports.is_busy()).on_click(turns).into()
  }
}

#[derive(Clone)]
struct BottomProps {
  state: State,
  opened: Opened,
  told: Signal<Vec<Told>>,
}

impl PartialEq for BottomProps {
  fn eq(&self, other: &Self) -> bool {
    self.state == other.state && self.opened == other.opened
  }
}

struct Bottom {
  desk: Desk,
}

impl Component for Bottom {
  type Props = BottomProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<BottomProps>().clone();
    let words = Words::of(ctx);
    let (many, is_busy) = (props.state.ticked.with(BTreeSet::len), props.state.imports.is_busy());
    let presses = self.desk.keys.presses();
    let not_now = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), props.opened.clone());
      quiet(&words.t("servers.import.not_now"))
        .id("not-now")
        .disabled(is_busy)
        .on_click(presses.once("not-now", move || dialogs.close(&opened)))
    };
    let label = match many {
      0 => words.t("servers.import.go"),
      many => words.t_count("servers.import.go_many", many),
    };
    let import = main(&label)
      .id("import")
      .loading(is_busy)
      .disabled(many == 0)
      .on_click(presses.once("import", self.goes(props)));
    buttons([not_now, import])
  }
}

impl Bottom {
  fn goes(&self, props: BottomProps) -> impl Fn() + Send + Sync + use<> {
    let desk = self.desk.clone();
    move || {
      let BottomProps { state, opened, told } = props.clone();
      let State { found, ticked, imports } = state;
      let (known, ids) = (desk.known.clone(), ticked.get_untracked());
      let dialogs = desk.dialogs.clone();
      let imported = async move {
        let told = match known.ask(Ask::Import(ids.into_iter().collect())).await? {
          Reply::Imported(told) => told,
          _ => Vec::new(),
        };
        let left = match told.is_empty() {
          true => Importable::default(),
          false => importable(&known, false).await?,
        };
        Ok((told, left))
      };
      imports.run(&desk, imported, move |(refused, left): (Vec<Told>, Importable)| {
        if refused.is_empty() {
          return dialogs.close(&opened);
        }
        ticked.update(|ticked| {
          ticked.retain(|id| left.servers.iter().any(|one| one.id == *id && one.can_be_imported()));
        });
        found.set(left.into());
        told.set(refused);
      });
    }
  }
}
