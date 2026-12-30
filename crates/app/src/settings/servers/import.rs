use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::import::{Found, Importable};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::told::Told;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{WIDTH, buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::imports::row;
use simpleharness_ui::rows::card;
use simpleharness_ui::signals::{set, until};
use tokio_util::task::AbortOnDropHandle;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Known;
use crate::place::{Dialog, Opened};

const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// Whoever writes a message stops in it to think.
const CALM: usize = 5;

/// Once in the life of a window. The runner knows whether the person has seen it before.
pub fn offers_at_start(desk: &Desk) -> AbortOnDropHandle<()> {
  let desk_of_it = desk.clone();
  AbortOnDropHandle::new(desk.runtime().spawn(async move {
    let desk = desk_of_it;
    until(desk.known.has_begun(), |has_begun| *has_begun).await;
    let found = importable(&desk.known, true).await.unwrap_or_default();
    if found.servers.is_empty() {
      return;
    }
    let is_free = || !desk.dialogs.is_open() && desk.keys.are_at_rest();
    let writes = || {
      let chat = desk.known.shown().get_untracked();
      chat.in_box_untracked().text.with_untracked(|text| !text.is_empty())
    };
    let mut calm = if is_free() && !writes() { CALM } else { 0 };
    while calm < CALM {
      desk.clock.after(LOOKS_EVERY).await;
      calm = if is_free() { calm + 1 } else { 0 };
    }
    desk.dialogs.open_over(Dialog::ImportServers { found: found.into() });
  }))
}

async fn importable(known: &Known, at_start: bool) -> Result<Importable, Refusal> {
  match known.ask(Ask::Importable { at_start }).await? {
    Reply::Importable(found) => Ok(found),
    _ => Ok(Importable::default()),
  }
}

/// The files are read when the page opens, and again only once there are other servers or the window for the import is closed.
pub(super) fn looks_what_is_left(ctx: &mut Ctx, desk: &Desk, names: Memo<Vec<Arc<str>>>) -> Signal<Arc<Importable>> {
  let left = ctx.signal(Arc::<Importable>::default());
  let (desk, shown, asks) = (desk.clone(), left.clone(), Arc::new(AtomicU64::new(0)));
  let imports = {
    let dialogs = desk.dialogs.clone();
    ctx.memo(move || {
      let is_import = |opened: &Opened| matches!(opened.dialog(), Dialog::ImportServers { .. });
      dialogs.all().with(|all| all.iter().any(is_import))
    })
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
  desk: Desk,
  found: Signal<Arc<Importable>>,
  ticked: Signal<BTreeSet<String>>,
  told: Signal<Vec<Told>>,
  imports: Errand,
}

fn ticked_at_first(found: &Importable) -> BTreeSet<String> {
  let all = found.servers.iter().filter(|one| one.hurdle.is_none());
  all.map(|one| one.id.clone()).collect()
}

impl Component for ImportServers {
  type Props = ImportServersProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let found = ctx.props::<ImportServersProps>().found.clone();
    let known = desk.known.clone();
    desk.spawn(async move { drop(known.ask(Ask::SawImport).await) });
    Self {
      desk,
      ticked: ctx.signal(ticked_at_first(&found)),
      found: ctx.signal(found),
      told: ctx.signal(Vec::new()),
      imports: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<ImportServersProps>().opened.clone();
    let words = Words::of(ctx);
    let (found, ticked, is_busy) = (self.found.get(), self.ticked.get(), self.imports.is_busy());
    let rows: Vec<Element> = found
      .servers
      .iter()
      .map(|one| self.row(&words, one, ticked.contains(&one.id), is_busy))
      .collect();
    let refusal = self.imports.refused().map(|refusal| refusal.told);
    let told = self.told.get().into_iter().chain(refusal);
    let told: Vec<Element> = told.map(|told| refused(&words.told(&told)).into()).collect();
    let presses = self.desk.keys.presses();
    let not_now = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      quiet(&words.t("servers.import.not_now"))
        .id("not-now")
        .disabled(is_busy)
        .on_click(presses.once("not-now", move || dialogs.close(&opened)))
    };
    let label = match ticked.len() {
      0 => words.t("servers.import.go"),
      many => words.t_count("servers.import.go_many", many),
    };
    let import = main(&label)
      .id("import")
      .loading(is_busy)
      .disabled(ticked.is_empty())
      .on_click(presses.once("import", self.goes(&opened)));
    question(ctx, &opened, &words.t("servers.import.title"))
      .id("import-dialog")
      .width(WIDTH)
      .child(says(&words.t("servers.import.note")))
      .children((!rows.is_empty()).then(|| card().with_children(rows)))
      .child(says(&words.t("servers.import.keys")))
      .children(told)
      .footer(buttons([not_now, import]))
  }
}

impl ImportServers {
  fn row(&self, words: &Words, one: &Found, is_ticked: bool, is_busy: bool) -> Element {
    let row = row(words, one, is_ticked).id(format!("import-{}", one.id));
    if !one.can_be_imported() {
      return row.into();
    }
    let (ticked, id) = (self.ticked.clone(), one.id.clone());
    let turns = move |_| {
      ticked.update(|ticked| {
        if !ticked.remove(&id) {
          ticked.insert(id.clone());
        }
      });
    };
    row.disabled(is_busy).on_click(turns).into()
  }

  fn goes(&self, opened: &Opened) -> impl Fn() + Send + Sync + use<> {
    let (desk, imports, opened) = (self.desk.clone(), self.imports.clone(), opened.clone());
    let (found, ticked, told) = (self.found.clone(), self.ticked.clone(), self.told.clone());
    move || {
      let (known, ids) = (desk.known.clone(), ticked.get_untracked());
      let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
      let (found, ticked, told) = (found.clone(), ticked.clone(), told.clone());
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
        ticked.set(ticked_at_first(&left));
        found.set(left.into());
        told.set(refused);
      });
    }
  }
}
