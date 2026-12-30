use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::core::Memo;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Change;
use simpleharness_link::update::Update;
use simpleharness_ui::controls::{quiet, switch};
use simpleharness_ui::dialog::refused;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::page::{section, setting, settings};
use simpleharness_ui::theme::Space;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Dialog;
use crate::settings::choice::Choice;

pub struct Updates {
  desk: Desk,
  is_on: Memo<bool>,
  turns: Choice<bool>,
  looking: Errand,
}

impl Component for Updates {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    Self {
      is_on: ctx.memo(move || settings.with(|settings| settings.general.looks_for_updates)),
      turns: Choice::of(&desk, "looks-for-updates"),
      looking: Errand::default(),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let (now, is_on) = (self.desk.known.update().get(), self.turns.or(self.is_on.get()));
    let name = words.t("updates.general.daily");
    let turn = {
      let (turns, looking) = (self.turns.clone(), self.looking.clone());
      let control = self.desk.keys.presses().control("looks-for-updates");
      switch(&name).id("looks-for-updates").on(is_on).on_change(move |is_on| {
        if control.hears() {
          looking.forget();
          turns.choose(is_on, Change::LooksForUpdates(is_on), move |settings| {
            settings.general.looks_for_updates == is_on
          });
        }
      })
    };
    let daily = setting(&name, &words.t("updates.general.daily_says"), turn);
    let version = words.t_args("updates.general.version", [("version", &*now.version)]);
    let version = setting(
      &version,
      &self.says(&words, &now, is_on),
      self.buttons(&words, &now, is_on),
    );
    let looked = self
      .looking
      .refused()
      .map(|refusal| refused(&words.told(&refusal.told)));
    section(&words.t("updates.general.title"), None, settings([daily, version]))
      .with_children(self.turns.refused(&words))
      .with_children(looked)
  }
}

impl Updates {
  fn says(&self, words: &Words, now: &Update, is_on: bool) -> Arc<str> {
    let clock = &self.desk.clock;
    let looked = now
      .looked
      .map(|looked| words.for_time(looked, clock.by_the_minute(), &clock.zone()));
    match (looked, &now.offer) {
      _ if !now.is_installed && IS_A_MAC => words.t("updates.general.not_from_installer_on_a_mac"),
      _ if !now.is_installed => words.t("updates.general.not_from_installer"),
      _ if !is_on => words.t("updates.general.is_off"),
      (None, _) => words.t("updates.general.not_looked"),
      (Some(time), None) => words.t_args("updates.general.newest", [("time", time)]),
      (Some(time), Some(offer)) => {
        let version = offer.version.as_str().into();
        words.t_args("updates.general.newer", [("time", time), ("version", version)])
      }
    }
  }

  fn buttons(&self, words: &Words, now: &Update, is_on: bool) -> Row {
    let presses = self.desk.keys.presses();
    let changed = now.changed.is_some().then(|| {
      let dialogs = self.desk.dialogs.clone();
      quiet(&words.t("updates.general.what_changed"))
        .id("what-changed-again")
        .on_click(presses.once("what-changed-again", move || dialogs.open(Dialog::WhatChanged)))
    });
    let look = now.is_installed.then(|| {
      let (desk, looking) = (self.desk.clone(), self.looking.clone());
      let looks = move || looking.ask(&desk, Ask::LookForUpdate, |_| {});
      quiet(&words.t("updates.general.look_now"))
        .id("look-for-update")
        .loading(self.looking.is_busy())
        .disabled(!is_on || self.desk.known.is_away())
        .on_click(presses.once("look-for-update", looks))
    });
    Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(changed)
      .with_children(look)
  }
}
