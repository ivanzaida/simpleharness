use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, Mark, card, folding, row};
use simpleharness_ui::words;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Busy, Known};
use crate::place::{Dialog, Opened};

const AT_FIRST: usize = 3;

pub fn ask(desk: &Desk) {
  if busy_chats(&desk.known).is_empty() {
    close(desk);
    return;
  }
  desk.window.set_minimized(false);
  desk.dialogs.open_over(Dialog::Closing);
}

pub fn watch(desk: &Desk) {
  let window = desk.window.clone();
  let desk = desk.clone();
  window.on_close_requested(move |request| {
    request.cancel();
    ask(&desk);
  });
}

fn close(desk: &Desk) {
  // The handler holds the desk, and the desk the window with its handler: nobody would ever free them.
  desk.window.clear_close_requested_handler();
  desk.window.close();
}

#[derive(Clone, PartialEq)]
struct BusyChat {
  id: ChatId,
  name: String,
  project: String,
  busy: Busy,
}

/// What ran in a runner went with it, so without one there are none.
fn busy_chats(known: &Known) -> Vec<BusyChat> {
  // All are read before anything is decided: a memo follows only what its first run has read.
  let (is_there, settings, chats) = (known.is_there(), known.settings().get(), known.chats().get());
  if !is_there {
    return Vec::new();
  }
  let busy = chats.iter().filter_map(|shown| {
    let folder = &shown.chat.project;
    let project = settings
      .project(folder)
      .map_or(folder.as_str(), |project| project.name());
    Some(BusyChat {
      id: shown.chat.id,
      name: words::chat_name(&shown.chat).to_owned(),
      project: written_out(project).into_owned(),
      busy: Busy::of(shown)?,
    })
  });
  let mut busy: Vec<_> = busy.collect();
  busy.sort_by_key(|chat| chat.busy);
  busy
}

impl BusyChat {
  fn row(&self) -> Element {
    let row = row(&self.name).detail(self.project.as_str()).key(self.id.to_string());
    with_state(row, self.busy).into()
  }
}

pub(crate) fn with_state(row: Entry, busy: Busy) -> Entry {
  let says = busy.words();
  match busy {
    Busy::Waits => row.leading(Mark::Needs).trouble(says),
    Busy::Works => row.leading(Mark::Works).note(says),
    Busy::Runs(_) => row.symbol("square-terminal").note(says),
  }
}

#[derive(Clone, PartialEq)]
pub struct ClosingProps {
  pub opened: Opened,
}

pub struct Closing {
  desk: Desk,
  chats: Memo<Vec<BusyChat>>,
  has_all: Signal<bool>,
  stopping: Errand,
}

impl Component for Closing {
  type Props = ClosingProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let known = desk.known.clone();
    Self {
      desk,
      chats: ctx.memo(move || busy_chats(&known)),
      has_all: ctx.signal(false),
      stopping: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<ClosingProps>().opened.clone();
    let words = Words::of(ctx);
    let (is_stopping, refusal) = (self.stopping.is_busy(), self.stopping.refused());
    let chats = self.chats.get();
    let waits = chats.first().is_some_and(|first| first.busy == Busy::Waits);
    let rows: Vec<_> = chats.iter().map(BusyChat::row).collect();
    let card = (!rows.is_empty()).then(|| card().child(folding(&words, "closing-more", &self.has_all, AT_FIRST, rows)));
    let stop = {
      let (desk, stopping, opened) = (self.desk.clone(), self.stopping.clone(), opened.clone());
      quiet(&words.t("closing.stop"))
        .id("closing-stop")
        .loading(is_stopping)
        .on_click(move |_| stop_all_and_close(&desk, &stopping, &opened))
    };
    let keep = {
      let desk = self.desk.clone();
      main(&words.t("closing.keep"))
        .id("closing-keep")
        .disabled(is_stopping)
        .on_click(move |_| close(&desk))
    };
    question(ctx, &opened, &words.t("closing.title"))
      .id("closing")
      .children(card)
      .children(waits.then(|| says(&words.t("closing.waits"))))
      .children(refusal.map(|refusal| refused(&refusal.told.sentence)))
      .footer(buttons([stop, keep]))
  }
}

fn stop_all_and_close(desk: &Desk, stopping: &Errand, opened: &Opened) {
  if busy_chats(&desk.known).is_empty() {
    close(desk);
    return;
  }
  let (asks, opened) = (desk.clone(), opened.clone());
  stopping.ask(desk, Ask::StopAll, move |_| {
    // The cross and Esc work meanwhile, and then the window is to stay.
    if asks.dialogs.all().with_untracked(|all| all.contains(&opened)) {
      close(&asks);
    }
  });
}
