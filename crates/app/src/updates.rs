use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::messages::Ask;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Changed, Offer, Stands, Update};
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{WIDTH, buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{card, folding};
use simpleharness_ui::update::{self, Line, notes, versions};

use crate::closing::{self, ChatThatGoesOn, busy_chats};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::{Dialog, Opened};

const AT_FIRST: usize = 3;

pub fn line(now: &Update) -> Option<Line> {
  let (version, stands) = match (&now.stands, &now.offer) {
    (Stands::NotInstalled { version, .. }, _) => (version, update::Stands::NotInstalled),
    (Stands::AtRest, Some(offer)) => (&offer.version, update::Stands::Offered),
    (Stands::Downloading | Stands::Installing, Some(offer)) => (&offer.version, update::Stands::Downloading),
    (Stands::WhenDone, Some(offer)) => (&offer.version, update::Stands::WhenDone),
    (_, None) => return None,
  };
  Some(Line {
    version: version.as_str().into(),
    stands,
  })
}

pub fn open(desk: &Desk) {
  let is_under_way = desk.known.update().with_untracked(|now| now.stands.is_under_way());
  desk.dialogs.open(match is_under_way {
    true => Dialog::UpdateWaits,
    false => Dialog::Update,
  });
}

pub fn closes_and_shows_what_changed(ctx: &mut Ctx, desk: &Desk) {
  let (desk, has_shown) = (desk.clone(), AtomicBool::new(false));
  ctx.on_effect(move || {
    let (closes, is_new) = desk.known.update().with(|now| {
      let is_new = now.changed.as_ref().is_some_and(|changed| !changed.is_seen);
      (now.stands == Stands::Installing, is_new)
    });
    if closes {
      closing::close(&desk);
    } else if is_new && !has_shown.swap(true, Ordering::Relaxed) {
      desk.dialogs.open_over(Dialog::WhatChanged);
      let known = desk.known.clone();
      desk.spawn(async move { drop(known.ask(Ask::SawWhatChanged).await) });
    }
  });
}

#[derive(Clone, PartialEq)]
pub struct OfUpdate {
  pub opened: Opened,
}

#[derive(Clone, PartialEq)]
enum Shows {
  Offer(Offer),
  Failure {
    version: String,
    why: Told,
    /// What came out meanwhile, which nobody has said yes to.
    newer: Option<Offer>,
  },
  Nothing,
}

impl Shows {
  fn of(now: &Update) -> Self {
    match (&now.stands, &now.offer) {
      (Stands::NotInstalled { version, why }, offer) => Self::Failure {
        version: version.clone(),
        why: why.clone(),
        newer: offer.clone().filter(|offer| offer.version != *version),
      },
      (Stands::AtRest, Some(offer)) => Self::Offer(offer.clone()),
      _ => Self::Nothing,
    }
  }
}

fn wanted_of(now: &Update) -> Option<&String> {
  match (&now.offer, &now.stands) {
    (Some(offer), _) => Some(&offer.version),
    (None, Stands::NotInstalled { version, .. }) => Some(version),
    (None, _) => None,
  }
}

pub struct WhatIsNew {
  desk: Desk,
  shows: Memo<Shows>,
  has: Memo<String>,
  asking: Errand,
}

impl Component for WhatIsNew {
  type Props = OfUpdate;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (now, has) = (desk.known.update().clone(), desk.known.update().clone());
    let shows = ctx.memo(move || now.with(|now| Shows::of(now)));
    closes_if(ctx, &desk, {
      let shows = shows.clone();
      move || shows.with(|shows| *shows == Shows::Nothing)
    });
    Self {
      desk,
      shows,
      has: ctx.memo(move || has.with(|now| now.version.clone())),
      asking: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<OfUpdate>().opened.clone();
    let (words, shows) = (Words::of(ctx), self.shows.get());
    let has = [("version", self.has.get())];
    let (title, label, wanted) = match &shows {
      Shows::Offer(offer) => (
        words.t_args("updates.general.version", [("version", &*offer.version)]),
        words.t("updates.new.update"),
        offer.version.clone(),
      ),
      Shows::Failure { version, newer, .. } => (
        words.t_args("updates.not_installed.title", [("version", &**version)]),
        match newer {
          Some(_) => words.t("updates.new.update"),
          None => words.t("common.try_again"),
        },
        newer.as_ref().map_or(version, |offer| &offer.version).clone(),
      ),
      Shows::Nothing => Default::default(),
    };
    let written = |offer: &Offer| match offer.notes.trim() {
      "" => says(&words.t("update.nothing_said")).into(),
      written => notes(written).into(),
    };
    let body: Vec<Element> = match &shows {
      Shows::Offer(offer) => vec![written(offer), says(&words.t_args("updates.new.says", has)).into()],
      Shows::Failure { why, newer, .. } => {
        let why = refused(&words.told(why)).into();
        let stays = says(&words.t_args("updates.not_installed.stays", has)).into();
        [why]
          .into_iter()
          .chain(newer.as_ref().map(written))
          .chain([stays])
          .collect()
      }
      Shows::Nothing => Vec::new(),
    };
    let presses = self.desk.keys.presses();
    let later = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      quiet(&words.t("updates.new.later"))
        .id("update-later")
        .on_click(presses.once("update-later", move || dialogs.close(&opened)))
    };
    let begin = {
      let (desk, asking, opened) = (self.desk.clone(), self.asking.clone(), opened.clone());
      let begins = move || match busy_chats(&desk.known).is_empty() {
        true => asks_to_update(&desk, &asking, &opened, &wanted, false),
        false => desk.dialogs.open(Dialog::UpdateWaits),
      };
      main(&label)
        .id("update-begin")
        .loading(self.asking.is_busy())
        .disabled(self.desk.known.is_away())
        .on_click(presses.once("update-begin", begins))
    };
    question(ctx, &opened, &title)
      .id("update")
      .children(body)
      .children(self.asking.refused().map(|refusal| refused(&words.told(&refusal.told))))
      .footer(buttons([later, begin]))
  }
}

#[derive(Clone, Default, PartialEq)]
struct Wanted {
  version: String,
  is_under_way: bool,
}

pub struct UpdateWaits {
  desk: Desk,
  wanted: Memo<Option<Wanted>>,
  chats: Memo<Vec<ChatThatGoesOn>>,
  has_all: Signal<bool>,
  asking: Errand,
}

impl Component for UpdateWaits {
  type Props = OfUpdate;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (update, known) = (desk.known.update().clone(), desk.known.clone());
    let wanted = ctx.memo(move || {
      update.with(|now| {
        wanted_of(now).map(|version| Wanted {
          version: version.clone(),
          is_under_way: now.stands.is_under_way(),
        })
      })
    });
    closes_if(ctx, &desk, {
      let (wanted, was_under_way) = (wanted.clone(), AtomicBool::new(false));
      let at_first = desk.known.update().with_untracked(|now| wanted_of(now).cloned());
      move || {
        // It does not say which version it asks about, so it stands only for the one whose notes were read.
        let is_another = wanted.with(|wanted| wanted.as_ref().map(|wanted| &wanted.version) != at_first.as_ref());
        let is_under_way = wanted.with(|wanted| wanted.as_ref().map(|wanted| wanted.is_under_way));
        let was_under_way = was_under_way.fetch_or(is_under_way == Some(true), Ordering::Relaxed);
        is_another || is_under_way.is_none() || (was_under_way && is_under_way == Some(false))
      }
    });
    Self {
      desk,
      wanted,
      chats: ctx.memo(move || busy_chats(&known)),
      has_all: ctx.signal(false),
      asking: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<OfUpdate>().opened.clone();
    let words = Words::of(ctx);
    let Wanted { version, is_under_way } = self.wanted.get().unwrap_or_default();
    let chats = self.chats.get();
    let (is_asking, is_away) = (self.asking.is_busy(), self.desk.known.is_away());
    let title = match is_under_way {
      true => words.t_args("updates.waits.under_way", [("version", &*version)]),
      false => words.t("updates.waits.title"),
    };
    let rows = chats.iter().map(|chat| chat.row(&words, &self.desk.clock));
    let rows: Vec<_> = rows.collect();
    let is_busy = !rows.is_empty();
    let waits_for = is_busy.then(|| card().child(folding(ctx, "update-more", &self.has_all, AT_FIRST, rows)));
    let presses = self.desk.keys.presses();
    let press = |id: &'static str, does: fn(&Desk, &Errand, &Opened, &str)| {
      let (desk, asking, opened) = (self.desk.clone(), self.asking.clone(), opened.clone());
      let version = version.clone();
      presses.once(id, move || does(&desk, &asking, &opened, &version))
    };
    let take_back = is_under_way.then(|| {
      quiet(&words.t("updates.waits.take_back"))
        .id("update-take-back")
        .disabled(is_asking || is_away)
        .on_click(press("update-take-back", |desk, asking, opened, _| {
          let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
          asking.ask(desk, Ask::DoNotUpdate, move |_| dialogs.close(&opened));
        }))
    });
    let stop = is_busy.then(|| {
      quiet(&words.t("updates.waits.stop"))
        .id("update-stop")
        .disabled(is_asking || is_away)
        .on_click(press("update-stop", |desk, asking, opened, version| {
          asks_to_update(desk, asking, opened, version, true);
        }))
    });
    let wait = match is_under_way {
      true => main(&words.t("updates.waits.keep"))
        .id("update-keep")
        .on_click(press("update-keep", |desk, _, opened, _| desk.dialogs.close(opened))),
      false => main(&words.t("updates.waits.when_done"))
        .id("update-when-done")
        .disabled(is_asking || is_away)
        .on_click(press("update-when-done", |desk, asking, opened, version| {
          asks_to_update(desk, asking, opened, version, false);
        })),
    };
    let what = match is_busy {
      true => "updates.waits.says",
      false => "updates.waits.nobody",
    };
    question(ctx, &opened, &title)
      .id("update-waits")
      .children(waits_for)
      .child(says(&words.t(what)))
      .children(self.asking.refused().map(|refusal| refused(&words.told(&refusal.told))))
      .footer(buttons(take_back.into_iter().chain(stop).chain([wait])))
  }
}

fn asks_to_update(desk: &Desk, asking: &Errand, opened: &Opened, version: &str, stops_everything: bool) {
  let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
  let update = Ask::Update {
    version: version.to_owned(),
    stops_everything,
  };
  asking.ask(desk, update, move |_| dialogs.close(&opened));
}

pub struct WhatChanged {
  desk: Desk,
  changed: Memo<Option<Changed>>,
}

impl Component for WhatChanged {
  type Props = OfUpdate;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let update = desk.known.update().clone();
    Self {
      changed: ctx.memo(move || update.with(|now| now.changed.clone())),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<OfUpdate>().opened.clone();
    let words = Words::of(ctx);
    let changed = self.changed.get();
    let has_several = changed
      .as_ref()
      .is_some_and(|changed| changed.releases.len() > 1 || changed.is_cut);
    let title = changed.as_ref().map(|changed| {
      let to = ("to", &*changed.to);
      match has_several {
        true => words.t_args("updates.changed.from", [("from", &*changed.from), to]),
        false => words.t_args("updates.changed.to", [to]),
      }
    });
    let clock = &self.desk.clock;
    let versions = changed.map(|changed| versions(&words, &changed, clock.by_the_minute(), &clock.zone()));
    let close = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      let presses = self.desk.keys.presses();
      main(&words.t("common.close"))
        .id("what-changed-close")
        .on_click(presses.once("what-changed-close", move || dialogs.close(&opened)))
    };
    let dialog = question(ctx, &opened, &title.unwrap_or_default())
      .id("what-changed")
      .children(versions)
      .footer(buttons([close]));
    match has_several {
      true => dialog.width(WIDTH),
      false => dialog,
    }
  }
}

fn closes_if(ctx: &mut Ctx, desk: &Desk, is_over: impl Fn() -> bool + Send + Sync + 'static) {
  let (dialogs, opened) = (desk.dialogs.clone(), ctx.props::<OfUpdate>().opened.clone());
  ctx.on_effect(move || {
    if is_over() {
      dialogs.close(&opened);
    }
  });
}
