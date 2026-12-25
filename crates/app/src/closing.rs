use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::chat::Listed;
use simpleharness_link::messages::Ask;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, Mark, card, folding, row};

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
  chat: Listed,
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
      chat: shown.chat.clone(),
      project: written_out(project).into_owned(),
      busy: Busy::of(shown)?,
    })
  });
  let mut busy: Vec<_> = busy.collect();
  busy.sort_by_key(|chat| chat.busy);
  busy
}

impl BusyChat {
  fn row(&self, words: &Words) -> Element {
    let row = row(&words.chat_name(&self.chat)).detail(self.project.as_str());
    with_state(row.key(self.chat.id.to_string()), self.busy, words).into()
  }
}

pub(crate) fn with_state(row: Entry, busy: Busy, words: &Words) -> Entry {
  let says = busy.says(words).to_string();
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
    let rows: Vec<_> = chats.iter().map(|chat| chat.row(&words)).collect();
    let card = (!rows.is_empty()).then(|| card().child(folding(ctx, "closing-more", &self.has_all, AT_FIRST, rows)));
    let presses = self.desk.keys.presses();
    let stop = {
      let (desk, stopping, opened) = (self.desk.clone(), self.stopping.clone(), opened.clone());
      quiet(&words.t("closing.stop"))
        .id("closing-stop")
        .loading(is_stopping)
        .on_click(presses.once("closing-stop", move || stop_all_and_close(&desk, &stopping, &opened)))
    };
    let keep = {
      let desk = self.desk.clone();
      main(&words.t("closing.keep"))
        .id("closing-keep")
        .disabled(is_stopping)
        .on_click(presses.once("closing-keep", move || keep_working_and_close(&desk)))
    };
    question(ctx, &opened, &words.t("closing.title"))
      .id("closing")
      .children(card)
      .children(waits.then(|| says(&words.t("closing.waits"))))
      .children(refusal.map(|refusal| refused(&words.told(&refusal.told))))
      .footer(buttons([stop, keep]))
  }
}

/// Another window can have stopped everything, and then the last word counts.
fn keep_working_and_close(desk: &Desk) {
  let known = desk.known.clone();
  desk.spawn(async move { drop(known.ask(Ask::KeepWorking).await) });
  close(desk);
}

fn stop_all_and_close(desk: &Desk, stopping: &Errand, opened: &Opened) {
  let (known, closes, dialogs, opened) = (desk.known.clone(), desk.clone(), desk.dialogs.clone(), opened.clone());
  let stop = async move {
    let stopped = known.stop_all().await;
    // The cross and Esc work meanwhile, and then the window is to stay.
    let is_wanted = dialogs.all().with_untracked(|all| all.contains(&opened));
    if stopped.is_err() || !is_wanted {
      let _ = known.ask(Ask::KeepWorking).await;
    }
    stopped.map(|()| is_wanted)
  };
  stopping.run(desk, stop, move |is_wanted| {
    if is_wanted {
      close(&closes);
    }
  });
}
