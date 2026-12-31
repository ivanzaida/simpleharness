use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::messages::Ask;
use simpleharness_link::storage::{Stands, Target};
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{self, buttons, progress, question, says, whole_path};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{come_and_go, grows};
use simpleharness_ui::rows::{card, show_more};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::closing::{self, ChatThatGoesOn, busy_chats};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::{Dialog, Opened};
use crate::settings::choice::refused;
use crate::updates::closes_if;

const AT_FIRST: usize = 3;
/// Until then the pages can still be drawn, and the browser ends only once nothing draws them.
const DRAWS_WITHOUT_PAGES: Duration = Duration::from_millis(300);

fn stands(desk: &Desk) -> Stands {
  let now = desk.known.storage();
  now.with(|now| now.as_ref().map_or(Stands::AtRest, |now| now.stands.clone()))
}

#[derive(Clone, PartialEq)]
enum Turn {
  Nothing,
  Begins,
  Moves,
  Closes,
  NotMoved(Told),
}

pub fn follows_the_move(ctx: &mut Ctx, desk: &Desk) {
  let watched = desk.clone();
  let turn = ctx.memo(move || match stands(&watched) {
    Stands::AtRest | Stands::WhenDone { .. } => Turn::Nothing,
    Stands::Begins => Turn::Begins,
    Stands::Moving { .. } => Turn::Moves,
    Stands::Over => Turn::Closes,
    Stands::NotMoved { why } => Turn::NotMoved(why),
  });
  let (desk, has_left, closes) = (desk.clone(), AtomicBool::new(false), AtomicBool::new(false));
  ctx.on_effect(move || match turn.get() {
    // It can still reach the runner that moves them, which speaks to the window that comes after this one.
    _ if closes.load(Ordering::Relaxed) => {}
    Turn::Begins => {
      closes.store(true, Ordering::Relaxed);
      desk.dialogs.open_over(Dialog::MovingData);
      closes_to_come_back(&desk);
    }
    Turn::Moves => {
      if !has_left.swap(true, Ordering::Relaxed) {
        let is_shown = |opened: &Opened| *opened.dialog() == Dialog::MovingData;
        if !desk.dialogs.all().with_untracked(|all| all.iter().any(is_shown)) {
          desk.dialogs.open_over(Dialog::MovingData);
        }
        ends_the_browser(&desk);
      }
    }
    Turn::Closes => {
      closes.store(true, Ordering::Relaxed);
      closes_to_come_back(&desk);
    }
    after @ (Turn::Nothing | Turn::NotMoved(_)) => {
      // Another runner is there: the one that moved them has fallen, and nobody opens the app again.
      if has_left.swap(false, Ordering::Relaxed) {
        desk.pages.begin_again();
      }
      if let Turn::NotMoved(why) = after {
        desk.dialogs.open_over(Dialog::DataNotMoved { why });
        desk.known.tells(Ask::SawNotMoved);
      }
    }
  });
}

/// Its browser goes on for as long as this program, and the runner opens the app again.
fn closes_to_come_back(desk: &Desk) {
  let own = desk.clone();
  desk.spawn(async move {
    own.known.leaves_for_a_moment().await;
    closing::close(&own);
  });
}

fn ends_the_browser(desk: &Desk) {
  let own = desk.clone();
  desk.spawn(async move {
    own.pages.end();
    own.clock.after(DRAWS_WITHOUT_PAGES).await;
    own.pages.end_the_browser();
    let _ = own.known.ask(Ask::LeavesData).await;
  });
}

#[derive(Clone, PartialEq)]
pub struct OfMove {
  pub opened: Opened,
  pub target: Target,
}

pub struct MoveData {
  desk: Desk,
  asking: Errand,
}

impl Component for MoveData {
  type Props = OfMove;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      asking: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OfMove { opened, target } = ctx.props::<OfMove>().clone();
    let words = Words::of(ctx);
    let now = self.desk.known.storage();
    let from = now.with(|now| now.as_ref().map(|now| now.folder.clone()).unwrap_or_default());
    let free = words.t_args("storage.move.free", [("size", words.size(target.free))]);
    let from = whole_path(
      "move-from",
      &words.t("storage.move.from"),
      &written_out(&from),
      &words.size(target.size),
    );
    let to = whole_path(
      "move-to",
      &words.t("storage.move.to"),
      &written_out(&target.folder),
      &free,
    );
    let presses = self.desk.keys.presses();
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      quiet(&words.t("common.cancel"))
        .id("move-cancel")
        .on_click(presses.once("move-cancel", move || dialogs.close(&opened)))
    };
    let begin = {
      let (desk, asking, opened, to) = (self.desk.clone(), self.asking.clone(), opened.clone(), target.folder);
      let begins = move || match busy_chats(&desk).is_empty() {
        true => asks_to_move(&desk, &asking, &opened, &to, false),
        false => {
          desk.dialogs.close(&opened);
          desk.dialogs.open(Dialog::MoveDataWaits { to: to.clone() });
        }
      };
      main(&words.t("storage.move.move"))
        .id("move-begin")
        .loading(self.asking.is_busy())
        .disabled(self.desk.known.is_away())
        .on_click(presses.once("move-begin", begins))
    };
    question(ctx, &opened, &words.t("storage.move.title"))
      .id("move")
      .child(
        come_and_go("body")
          .gap(Space::Lg)
          .row("folders", card().child(from).child(to))
          .row("says", says(&words.t("storage.move.says")))
          .row_if("refused", refused(&words, self.asking.refused())),
      )
      .footer(buttons([cancel, begin]))
  }
}

#[derive(Clone, PartialEq)]
pub struct OfWaiting {
  pub opened: Opened,
  pub to: String,
}

pub struct MoveDataWaits {
  desk: Desk,
  is_under_way: Memo<bool>,
  chats: Memo<Vec<ChatThatGoesOn>>,
  has_all: Signal<bool>,
  asking: Errand,
}

impl Component for MoveDataWaits {
  type Props = OfWaiting;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (waits, watched) = (desk.clone(), desk.clone());
    let is_under_way = ctx.memo(move || stands(&waits).is_under_way());
    let opened = ctx.props::<OfWaiting>().opened.clone();
    closes_if(ctx, &desk, opened, {
      let (is_under_way, was_under_way) = (is_under_way.clone(), AtomicBool::new(false));
      move || {
        let is_now = is_under_way.get();
        was_under_way.fetch_or(is_now, Ordering::Relaxed) && !is_now
      }
    });
    Self {
      desk,
      is_under_way,
      chats: ctx.memo(move || busy_chats(&watched)),
      has_all: ctx.signal(false),
      asking: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OfWaiting { opened, to } = ctx.props::<OfWaiting>().clone();
    let words = Words::of(ctx);
    let (is_under_way, chats) = (self.is_under_way.get(), self.chats.get());
    let is_off = self.asking.is_busy() || self.desk.known.is_away();
    let is_busy = !chats.is_empty();
    let waits_for = is_busy.then(|| self.waits_for(&chats, &words));
    let presses = self.desk.keys.presses();
    let press = |id: &'static str, does: fn(&Desk, &Errand, &Opened, &str)| {
      let (desk, asking, opened, to) = (self.desk.clone(), self.asking.clone(), opened.clone(), to.clone());
      presses.once(id, move || does(&desk, &asking, &opened, &to))
    };
    let take_back = is_under_way.then(|| {
      quiet(&words.t("storage.waits.take_back"))
        .id("move-take-back")
        .disabled(is_off)
        .on_click(press("move-take-back", |desk, asking, opened, _| {
          let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
          asking.ask(desk, Ask::DoNotMove, move |_| dialogs.close(&opened));
        }))
    });
    let stop = is_busy.then(|| {
      quiet(&words.t("storage.waits.stop"))
        .id("move-stop")
        .disabled(is_off)
        .on_click(press("move-stop", |desk, asking, opened, to| {
          asks_to_move(desk, asking, opened, to, true);
        }))
    });
    let wait = match is_under_way {
      true => main(&words.t("storage.waits.keep"))
        .id("move-keep")
        .on_click(press("move-keep", |desk, _, opened, _| desk.dialogs.close(opened))),
      false => main(&words.t("storage.waits.when_done"))
        .id("move-when-done")
        .disabled(is_off)
        .on_click(press("move-when-done", |desk, asking, opened, to| {
          asks_to_move(desk, asking, opened, to, false);
        })),
    };
    let title = match is_under_way {
      true => "storage.waits.under_way",
      false => "storage.waits.title",
    };
    let what = match is_busy {
      true => "storage.waits.says",
      false => "storage.waits.nobody",
    };
    question(ctx, &opened, &words.t(title))
      .id("move-waits")
      .child(
        come_and_go("body")
          .gap(Space::Lg)
          .row_if("chats", waits_for)
          .row("says", grows("says", says(&words.t(what))))
          .row_if("refused", refused(&words, self.asking.refused())),
      )
      .footer(buttons(take_back.into_iter().chain(stop).chain([wait])))
  }
}

impl MoveDataWaits {
  fn waits_for(&self, chats: &[ChatThatGoesOn], words: &Words) -> Column {
    const MORE: &str = "move-more";
    let has_all = self.has_all.get();
    let shown = if has_all { chats.len() } else { AT_FIRST };
    let rows = chats.iter().take(shown);
    let rows = rows.map(|chat| (chat.key(), chat.row(words, &self.desk.clock)));
    let hidden = chats.len().saturating_sub(AT_FIRST);
    let more = (hidden > 0).then(|| {
      let (control, shows_all) = (self.desk.keys.presses().control(MORE), self.has_all.clone());
      show_more(words, MORE, (!has_all).then_some(hidden), move || {
        if control.hears() {
          shows_all.set(!has_all);
        }
      })
    });
    card().child(come_and_go("chats").rows(rows).row_if("more", more))
  }
}

fn asks_to_move(desk: &Desk, asking: &Errand, opened: &Opened, to: &str, stops_everything: bool) {
  let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
  let moves = Ask::MoveData {
    to: to.to_owned(),
    stops_everything,
  };
  asking.ask(desk, moves, move |_| dialogs.close(&opened));
}

#[derive(Clone, PartialEq)]
pub struct OfMoving {
  pub opened: Opened,
}

pub struct MovingData {
  desk: Desk,
  asking: Errand,
  is_cancelled: Signal<bool>,
}

impl Component for MovingData {
  type Props = OfMoving;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (watched, opened) = (desk.clone(), ctx.props::<OfMoving>().opened.clone());
    closes_if(ctx, &desk, opened, move || {
      matches!(stands(&watched), Stands::AtRest | Stands::NotMoved { .. })
    });
    Self {
      desk,
      asking: Errand::default(),
      is_cancelled: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<OfMoving>().opened.clone();
    let words = Words::of(ctx);
    let title = words.t("storage.moving.title");
    let (percent, what) = match stands(&self.desk) {
      Stands::Moving { done, total } => {
        let size = words.size_of(done, total);
        let percent = done.saturating_mul(100) / total.max(1);
        (percent, words.t_args("storage.moving.says", [("size", size)]))
      }
      Stands::Over => (100, words.t("storage.moving.begins")),
      _ => (0, words.t("storage.moving.begins")),
    };
    let cancel = {
      let (desk, asking, is_cancelled) = (self.desk.clone(), self.asking.clone(), self.is_cancelled.clone());
      let cancels = move || {
        let is_cancelled = is_cancelled.clone();
        asking.ask(&desk, Ask::DoNotMove, move |_| set(&is_cancelled, true));
      };
      quiet(&words.t("common.cancel"))
        .id("moving-cancel")
        .loading(self.asking.is_busy() || self.is_cancelled.get())
        .disabled(self.desk.known.is_away())
        .on_click(self.desk.keys.presses().once("moving-cancel", cancels))
    };
    question(ctx, &opened, &title)
      .id("moving")
      .dismiss_on_escape(false)
      .close_button(false)
      .child(progress("moving-bar", &title, percent, &what))
      .child(
        come_and_go("body")
          .gap(Space::Lg)
          .row("says", says(&what))
          .row_if("refused", refused(&words, self.asking.refused())),
      )
      .footer(buttons([cancel]))
  }
}

#[derive(Clone, PartialEq)]
pub struct OfNotMoved {
  pub opened: Opened,
  pub why: Told,
}

pub struct DataNotMoved {
  desk: Desk,
}

impl Component for DataNotMoved {
  type Props = OfNotMoved;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OfNotMoved { opened, why } = ctx.props::<OfNotMoved>().clone();
    let words = Words::of(ctx);
    let close = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      let presses = self.desk.keys.presses();
      main(&words.t("common.close"))
        .id("not-moved-close")
        .on_click(presses.once("not-moved-close", move || dialogs.close(&opened)))
    };
    question(ctx, &opened, &words.t("storage.not_moved.title"))
      .id("not-moved")
      .child(dialog::refused(&words.told(&why)))
      .child(says(&words.t("storage.not_moved.stays")))
      .footer(buttons([close]))
  }
}
