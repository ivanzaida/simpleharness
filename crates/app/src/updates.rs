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
    (Stands::Downloading { version } | Stands::Installing { version }, _) => (version, update::Stands::Downloading),
    (Stands::WhenDone { version }, _) => (version, update::Stands::WhenDone),
    (Stands::AtRest, None) => return None,
  };
  Some(Line {
    version: version.as_str().into(),
    stands,
  })
}

pub fn open(desk: &Desk) {
  let dialog = desk.known.update().with_untracked(|now| match now.wanted() {
    Some(version) if now.stands.is_under_way() => Dialog::UpdateWaits {
      version: version.to_owned(),
    },
    _ => Dialog::Update,
  });
  desk.dialogs.open(dialog);
}

pub fn closes_and_shows_what_changed(ctx: &mut Ctx, desk: &Desk) {
  let (desk, has_shown) = (desk.clone(), AtomicBool::new(false));
  ctx.on_effect(move || {
    let (closes, is_new) = desk.known.update().with(|now| {
      let is_new = now.changed.as_ref().is_some_and(|changed| !changed.is_seen);
      (matches!(now.stands, Stands::Installing { .. }), is_new)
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
pub struct OfWaiting {
  pub opened: Opened,
  /// The one whose notes were read. It is the only one that is asked for here.
  pub version: String,
}

#[derive(Clone, PartialEq)]
enum Shows {
  Offer(Offer),
  Failure {
    version: String,
    why: Told,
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

pub struct WhatIsNew {
  desk: Desk,
  no_way_back: Memo<Option<String>>,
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
    let opened = ctx.props::<OfUpdate>().opened.clone();
    closes_if(ctx, &desk, opened, {
      let shows = shows.clone();
      move || shows.with(|shows| *shows == Shows::Nothing)
    });
    Self {
      no_way_back: no_way_back(ctx, &desk),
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
    let no_way_back = self.no_way_back.get();
    let presses = self.desk.keys.presses();
    let later = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      quiet(&words.t("updates.new.later"))
        .id("update-later")
        .on_click(presses.once("update-later", move || dialogs.close(&opened)))
    };
    let begin = {
      let (desk, asking, opened) = (self.desk.clone(), self.asking.clone(), opened.clone());
      let yes = Yes {
        version: wanted.clone(),
        stops_everything: false,
        goes_without_way_back: no_way_back.is_some(),
      };
      let begins = move || match busy_chats(&desk.known).is_empty() {
        true => asks_to_update(&desk, &asking, &opened, yes.clone()),
        false => desk.dialogs.open(Dialog::UpdateWaits {
          version: wanted.clone(),
        }),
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
      .children(says_no_way_back(&words, &self.has.get(), no_way_back.as_deref()))
      .children(self.asking.refused().map(|refusal| refused(&words.told(&refusal.told))))
      .footer(buttons([later, begin]))
  }
}

#[derive(Clone, PartialEq)]
struct Wanted {
  version: String,
  is_under_way: bool,
}

pub struct UpdateWaits {
  desk: Desk,
  has: Memo<String>,
  no_way_back: Memo<Option<String>>,
  wanted: Memo<Option<Wanted>>,
  chats: Memo<Vec<ChatThatGoesOn>>,
  has_all: Signal<bool>,
  asking: Errand,
}

impl Component for UpdateWaits {
  type Props = OfWaiting;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (update, known) = (desk.known.update().clone(), desk.known.clone());
    let wanted = ctx.memo(move || {
      update.with(|now| {
        now.wanted().map(|version| Wanted {
          version: version.to_owned(),
          is_under_way: now.stands.is_under_way(),
        })
      })
    });
    let OfWaiting { opened, version } = ctx.props::<OfWaiting>().clone();
    closes_if(ctx, &desk, opened, {
      let (wanted, was_under_way) = (wanted.clone(), AtomicBool::new(false));
      move || {
        let is_another = wanted.with(|wanted| wanted.as_ref().is_none_or(|wanted| wanted.version != version));
        let is_under_way = wanted.with(|wanted| wanted.as_ref().map(|wanted| wanted.is_under_way));
        let was_under_way = was_under_way.fetch_or(is_under_way == Some(true), Ordering::Relaxed);
        is_another || (was_under_way && is_under_way == Some(false))
      }
    });
    let has = desk.known.update().clone();
    Self {
      has: ctx.memo(move || has.with(|now| now.version.clone())),
      no_way_back: no_way_back(ctx, &desk),
      desk,
      wanted,
      chats: ctx.memo(move || busy_chats(&known)),
      has_all: ctx.signal(false),
      asking: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OfWaiting { opened, version } = ctx.props::<OfWaiting>().clone();
    let words = Words::of(ctx);
    let is_under_way = self
      .wanted
      .with(|wanted| wanted.as_ref().is_some_and(|wanted| wanted.is_under_way));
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
    let no_way_back = self.no_way_back.get();
    let press = |id: &'static str, does: fn(&Desk, &Errand, &Opened, Yes)| {
      let (desk, asking, opened) = (self.desk.clone(), self.asking.clone(), opened.clone());
      let yes = Yes {
        version: version.clone(),
        stops_everything: id == "update-stop",
        goes_without_way_back: no_way_back.is_some(),
      };
      presses.once(id, move || does(&desk, &asking, &opened, yes.clone()))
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
        .on_click(press("update-stop", asks_to_update))
    });
    let wait = match is_under_way {
      true => main(&words.t("updates.waits.keep"))
        .id("update-keep")
        .on_click(press("update-keep", |desk, _, opened, _| desk.dialogs.close(opened))),
      false => main(&words.t("updates.waits.when_done"))
        .id("update-when-done")
        .disabled(is_asking || is_away)
        .on_click(press("update-when-done", asks_to_update)),
    };
    let what = match is_busy {
      true => "updates.waits.says",
      false => "updates.waits.nobody",
    };
    question(ctx, &opened, &title)
      .id("update-waits")
      .children(waits_for)
      .child(says(&words.t(what)))
      .children(says_no_way_back(&words, &self.has.get(), no_way_back.as_deref()))
      .children(self.asking.refused().map(|refusal| refused(&words.told(&refusal.told))))
      .footer(buttons(take_back.into_iter().chain(stop).chain([wait])))
  }
}

fn no_way_back(ctx: &mut Ctx, desk: &Desk) -> Memo<Option<String>> {
  let update = desk.known.update().clone();
  ctx.memo(move || update.with(|now| now.no_way_back.clone()))
}

fn says_no_way_back(words: &Words, has: &str, address: Option<&str>) -> Option<Element> {
  let args = [("version", has), ("address", address?)];
  Some(says(&words.t_args("updates.no_way_back", args)).into())
}

/// To what was shown when it was pressed.
#[derive(Clone)]
struct Yes {
  version: String,
  stops_everything: bool,
  goes_without_way_back: bool,
}

fn asks_to_update(desk: &Desk, asking: &Errand, opened: &Opened, yes: Yes) {
  let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
  let update = Ask::Update {
    version: yes.version,
    stops_everything: yes.stops_everything,
    goes_without_way_back: yes.goes_without_way_back,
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

fn closes_if(ctx: &mut Ctx, desk: &Desk, opened: Opened, is_over: impl Fn() -> bool + Send + Sync + 'static) {
  let dialogs = desk.dialogs.clone();
  ctx.on_effect(move || {
    if is_over() {
      dialogs.close(&opened);
    }
  });
}
