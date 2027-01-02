use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::chat::{ChatId, Listed, Question};
use simpleharness_link::messages::Ask;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, Mark, card, folding, row};
use simpleharness_ui::signals::set;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::connection::refusal;
use crate::known::{Busy, Connection};
use crate::place::{Dialog, Opened};
use crate::story::Asked;
use crate::web::pages::Use;

const AT_FIRST: usize = 3;

pub fn ask(desk: &Desk) {
  // What goes on there is up to that computer, and this window is not the one that keeps it.
  if desk.known.elsewhere().is_some() {
    close(desk);
  } else if GoesOn::now(desk).is_asked_about {
    asks(desk, None);
  } else if !desk.known.terminals().are_there() {
    close(desk);
  } else {
    looks_into_the_terminals_and_closes(desk);
  }
}

fn looks_into_the_terminals_and_closes(desk: &Desk) {
  let Some(one_at_a_time) = desk.terminals.looked_into_once() else {
    return;
  };
  let (desk, known) = (desk.clone(), desk.known.clone());
  desk.clone().spawn(async move {
    let _one_at_a_time = one_at_a_time;
    let runs = known.something_runs_in_a_terminal().await;
    let ends = match runs {
      Ok(runs) if runs || GoesOn::now(&desk).is_asked_about => return asks(&desk, None),
      Ok(_) => known.ends_the_terminals_at_rest().await,
      Err(why) => Err(why),
    };
    match ends {
      Ok(()) => close(&desk),
      Err(_) if GoesOn::now(&desk).is_asked_about => asks(&desk, None),
      Err(why) => asks(&desk, Some(why.told)),
    }
  });
}

fn asks(desk: &Desk, why_not_closed: Option<Told>) {
  set(desk.terminals.why_not_closed(), why_not_closed);
  desk.window.set_minimized(false);
  desk.dialogs.open_over(Dialog::Closing);
  // This one question is about all of it.
  desk.pages.asks_nothing_more();
}

pub fn watch(desk: &Desk) {
  let window = desk.window.clone();
  let desk = desk.clone();
  window.on_close_requested(move |request| {
    request.cancel();
    ask(&desk);
  });
}

pub(crate) fn close(desk: &Desk) {
  desk.pages.end();
  // The handler holds the desk, and the desk the window with its handler: nobody would ever free them.
  desk.window.clear_close_requested_handler();
  desk.window.close();
}

pub(crate) fn busy_chats(desk: &Desk) -> Vec<ChatThatGoesOn> {
  let mut chats = GoesOn::now(desk).chats;
  chats.retain(|chat| matches!(chat.what, What::IsBusy(_)));
  chats
}

#[derive(Clone, PartialEq)]
struct GoesOn {
  chats: Vec<ChatThatGoesOn>,
  have_planned: usize,
  agent_of_each_page_in_use: Vec<String>,
  is_asked_about: bool,
}

#[derive(Clone, PartialEq)]
pub(crate) struct ChatThatGoesOn {
  chat: Listed,
  project: String,
  what: What,
  waits_only_in_a_page: bool,
}

/// The order counts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum What {
  IsBusy(Busy),
  HasPlanned { next: u64 },
}

impl GoesOn {
  fn now(desk: &Desk) -> Self {
    let known = &desk.known;
    // All are read before anything is decided: a memo follows only what its first run has read.
    let (settings, chats, connection) = (known.settings().get(), known.chats().get(), known.connection().get());
    let (used, shown) = (desk.pages.used().get(), known.shown().get());
    let is_another = |asked: &Arc<Asked>| !matches!(asked.question, Question::InPage(_));
    let shown_asks_more = shown.asked.with(|asked| asked.iter().any(is_another));
    let shown = shown.number.get();
    // Of a chat that is not shown the window knows only its own pages.
    let waits_only_in_a_page = |chat: ChatId| {
      let asks = |used: &Use| used.chat == Some(chat) && used.waits_for_you;
      used.iter().any(asks) && !(shown == Some(chat) && shown_asks_more)
    };
    // What ran in a runner went with it. What is planned goes with the next one, and that is being started already.
    let is_there = connection == Connection::There;
    let has_runner = !matches!(connection, Connection::Gone { .. });
    let (mut have_planned, mut is_asked_about) = (0, false);
    let goes_on = chats.iter().filter_map(|shown| {
      let (chat, project) = (&shown.chat, settings.project(&shown.chat.project));
      let busy = Busy::of(&known.with_its_terminal(shown)).filter(|_| is_there);
      // In a project that was removed nothing goes.
      let next = chat.next_planned.filter(|_| has_runner && project.is_some());
      have_planned += usize::from(next.is_some());
      // What only the person has planned goes without the window, as they wanted it.
      is_asked_about |= busy.is_some() || (next.is_some() && chat.agent_has_planned);
      let what = busy.map(What::IsBusy);
      let project = project.map_or(chat.project.as_str(), |project| project.name());
      Some(ChatThatGoesOn {
        chat: chat.clone(),
        project: written_out(project).into_owned(),
        what: what.or(next.map(|next| What::HasPlanned { next }))?,
        waits_only_in_a_page: waits_only_in_a_page(chat.id),
      })
    });
    let mut chats: Vec<_> = goes_on.collect();
    chats.sort_by_key(|chat| chat.what);
    let in_use = used.iter().filter(|used| used.is_named_at_the_page && is_there);
    Self {
      chats,
      have_planned,
      agent_of_each_page_in_use: in_use.map(|used| used.who.agent.clone()).collect(),
      is_asked_about,
    }
  }

  fn says_of_pages(&self, words: &Words) -> Option<Arc<str>> {
    match &*self.agent_of_each_page_in_use {
      [] => None,
      [agent] => Some(words.t_args("closing.in_page", [("agent", written_out(agent))])),
      all => Some(words.t_count("closing.in_pages", all.len())),
    }
  }

  fn says(&self, words: &Words) -> Option<Arc<str>> {
    let is_waited_for = |chat: &ChatThatGoesOn| chat.what == What::IsBusy(Busy::Waits) && !chat.waits_only_in_a_page;
    let waits = self.chats.iter().any(is_waited_for).then(|| words.t("closing.waits"));
    let planned = (self.have_planned > 0).then(|| words.t_count("closing.planned", self.have_planned));
    match (waits, planned) {
      (Some(waits), Some(planned)) => {
        Some(words.t_args("closing.waits_and_planned", [("waits", waits), ("planned", planned)]))
      }
      (waits, planned) => waits.or(planned),
    }
  }
}

impl ChatThatGoesOn {
  pub(crate) fn key(&self) -> String {
    self.chat.id.to_string()
  }

  pub(crate) fn row(&self, words: &Words, clock: &Clock) -> Element {
    let row = row(&words.chat_name(&self.chat)).detail(self.project.as_str());
    let row = row.key(self.key());
    match self.what {
      What::IsBusy(busy) => with_state(row, busy, words).into(),
      What::HasPlanned { next } => {
        let next = words.for_time(next, clock.by_the_minute(), &clock.zone());
        row.symbol("clock").note(&*next).into()
      }
    }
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
  goes_on: Memo<GoesOn>,
  has_all: Signal<bool>,
  stopping: Errand,
  keeping: Errand,
  has_no_answer: Arc<AtomicBool>,
}

impl Component for Closing {
  type Props = ClosingProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let now = desk.clone();
    Self {
      desk,
      goes_on: ctx.memo(move || GoesOn::now(&now)),
      has_all: ctx.signal(false),
      stopping: Errand::default(),
      keeping: Errand::default(),
      has_no_answer: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<ClosingProps>().opened.clone();
    let words = Words::of(ctx);
    let (is_stopping, is_keeping) = (self.stopping.is_busy(), self.keeping.is_busy());
    let refusal = self.stopping.refused().or(self.keeping.refused());
    let refusal = refusal.map(|refusal| refusal.told);
    let refusal = refusal.or(self.desk.terminals.why_not_closed().get());
    let goes_on = self.goes_on.get();
    let rows = goes_on.chats.iter().map(|chat| chat.row(&words, &self.desk.clock));
    let rows: Vec<_> = rows.collect();
    let card = (!rows.is_empty()).then(|| card().child(folding(ctx, "closing-more", &self.has_all, AT_FIRST, rows)));
    let presses = self.desk.keys.presses();
    let stop = {
      let (desk, opened) = (self.desk.clone(), opened.clone());
      let (stopping, keeping) = (self.stopping.clone(), self.keeping.clone());
      let has_no_answer = self.has_no_answer.clone();
      quiet(&words.t("closing.stop"))
        .id("closing-stop")
        .loading(is_stopping)
        .disabled(is_keeping)
        .on_click(presses.once("closing-stop", move || {
          keeping.forget();
          has_no_answer.store(false, Ordering::Relaxed);
          set(desk.terminals.why_not_closed(), None);
          stop_all_and_close(&desk, &stopping, &opened);
        }))
    };
    let keep = {
      let (desk, opened) = (self.desk.clone(), opened.clone());
      let (stopping, keeping) = (self.stopping.clone(), self.keeping.clone());
      let has_no_answer = self.has_no_answer.clone();
      main(&words.t("closing.keep"))
        .id("closing-keep")
        .loading(is_keeping)
        .disabled(is_stopping)
        .on_click(presses.once("closing-keep", move || {
          stopping.forget();
          set(desk.terminals.why_not_closed(), None);
          keep_working_and_close(&desk, &keeping, &has_no_answer, &opened);
        }))
    };
    question(ctx, &opened, &words.t("closing.title"))
      .id("closing")
      .children(card)
      .children(goes_on.says_of_pages(&words).map(|what| says(&what)))
      .children(goes_on.says(&words).map(|what| says(&what)))
      .children(refusal.map(|refusal| refused(&words.told(&refusal))))
      .footer(buttons([stop, keep]))
  }
}

/// Another window can have stopped everything, and then the last word counts.
fn keep_working_and_close(desk: &Desk, keeping: &Errand, has_no_answer: &Arc<AtomicBool>, opened: &Opened) {
  let known = desk.known.clone();
  if !known.terminals().are_there() {
    desk.spawn(async move { drop(known.ask(Ask::KeepWorking).await) });
    close(desk);
    return;
  }
  // Nobody has to end the app by force because the runner hangs.
  if has_no_answer.swap(false, Ordering::Relaxed) {
    desk.spawn(async move { drop(known.keeps_working_without_terminals().await) });
    close(desk);
    return;
  }
  let (closes, opened, has_no_answer) = (desk.clone(), opened.clone(), has_no_answer.clone());
  let keep = async move {
    let gone = known.keeps_working_without_terminals().await;
    has_no_answer.store(gone.is_none(), Ordering::Relaxed);
    gone.unwrap_or_else(|| Err(refusal(told!("terminal_of_window.no_answer"))))
  };
  keeping.run(desk, keep, move |()| {
    if closes.dialogs.all().with_untracked(|all| all.contains(&opened)) {
      close(&closes);
    }
  });
}

fn stop_all_and_close(desk: &Desk, stopping: &Errand, opened: &Opened) {
  let (known, closes, dialogs, opened) = (desk.known.clone(), desk.clone(), desk.dialogs.clone(), opened.clone());
  let stop = async move {
    // The cross and Esc work meanwhile, and then the window is to stay.
    let is_wanted = || dialogs.all().with_untracked(|all| all.contains(&opened));
    known.stop_all(is_wanted).await
  };
  stopping.run(desk, stop, move |has_stopped| {
    if has_stopped {
      close(&closes);
    }
  });
}
