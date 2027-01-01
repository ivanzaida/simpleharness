use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::Column;
use lurq::core::{Effect, Memo};
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::settings::{Change, Notify, Theme};
use simpleharness_ui::controls::{menu_button, switch};
use simpleharness_ui::dialog;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::page::{heading, note, section, setting, settings};
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::mode_symbol;

use crate::desk::Desk;
use crate::settings::choice::{Choice, closes_without_a_runner, with_menu, with_refusal};
use crate::settings::crash_reports::CrashReports;
use crate::settings::search_with::SearchWith;
use crate::settings::secrets::{Secrets, SecretsProps};
use crate::settings::start_with::StartWith;
use crate::settings::storage::Storage;
use crate::settings::updates::Updates;

pub const MODES: [Mode; 3] = [Mode::Read, Mode::Write, Mode::Autopilot];

pub fn id_of(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "mode-read",
    Mode::Write => "mode-write",
    Mode::Autopilot => "mode-autopilot",
  }
}

pub struct GeneralPage {
  is_elsewhere: bool,
}

impl Component for GeneralPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_elsewhere: Desk::of(ctx).known.elsewhere().is_some(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    Column::new()
      .spacing(Space::Xl)
      .child(heading(&words.t("general.heading"), "", None))
      .child(ctx.mount::<NewChats>(()))
      .child(ctx.mount::<Modes>(()))
      .child(ctx.mount::<Suggestions>(()))
      .child(ctx.mount::<Notifications>(()))
      .child(ctx.mount::<SearchWith>(()))
      .child(ctx.mount::<Programs>(()))
      .child(ctx.mount::<Look>(()))
      .child(ctx.mount::<Secrets>(SecretsProps { project: None }))
      .child(ctx.mount_keyed::<super::scripts::Scripts>("personal-commands", None))
      .child(ctx.mount::<Storage>(()))
      .with_children((!self.is_elsewhere).then(|| ctx.mount::<Updates>(())))
      .with_children((!IS_A_MAC).then(|| ctx.mount::<CrashReports>(())))
  }
}

struct NewChats {
  start_with: StartWith,
}

impl Component for NewChats {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Self {
      start_with: StartWith::new(ctx, &desk, None),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let start_with = settings([self.start_with.setting(&words)]);
    with_refusal(
      section(&words.t("general.new_chats"), None, start_with),
      self.start_with.refused(&words),
    )
  }
}

struct Modes {
  desk: Desk,
  kept: Memo<Mode>,
  choice: Choice<Mode>,
}

impl Component for Modes {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    Self {
      kept: ctx.memo(move || settings.with(|settings| settings.general.mode)),
      choice: Choice::of(&desk, "mode"),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let chosen = self.choice.or(self.kept.get());
    let title = words.t("general.mode_for_new_chats");
    let modes = MODES.map(|this| {
      let choice = self.choice.clone();
      let control = self.desk.keys.presses().control(id_of(this));
      let chooses = move || {
        if control.hears() {
          choice.choose(this, Change::Mode(this), move |settings| settings.general.mode == this);
        }
      };
      dialog::choice(
        id_of(this),
        mode_symbol(this),
        &words.mode(this),
        &words.mode_says(this),
        chosen == this,
        chooses,
      )
    });
    come_and_go("modes")
      .gap(Space::Sm)
      .row("modes", section(&title, None, dialog::choices(&title, modes)))
      .row_if("refused", self.choice.refused(&words))
      .row("note", note(&words.t("general.workspace")))
  }
}

struct Suggestions {
  desk: Desk,
  is_on: Memo<bool>,
  turns: Choice<bool>,
}

impl Component for Suggestions {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    Self {
      is_on: ctx.memo(move || settings.with(|settings| settings.general.suggest_next)),
      turns: Choice::of(&desk, "suggest-next"),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let name = words.t("general.suggest_next");
    let turns = self.turns.clone();
    let control = self.desk.keys.presses().control("suggest-next");
    let turn = switch(&name)
      .id("suggest-next")
      .on(self.turns.or(self.is_on.get()))
      .on_change(move |is_on| {
        if control.hears() {
          turns.choose(is_on, Change::SuggestNext(is_on), move |settings| {
            settings.general.suggest_next == is_on
          });
        }
      });
    let setting = setting(&name, &words.t("general.suggest_next_says"), turn);
    with_refusal(
      section(&words.t("general.message_box"), None, settings([setting])),
      self.turns.refused(&words),
    )
  }
}

struct Notifications {
  kept: Memo<Notify>,
  choice: Choice<Notify>,
  menu: Handle,
  _closes: Effect,
}

impl Component for Notifications {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (settings, menu) = (desk.known.settings().clone(), Handle::new(ctx));
    Self {
      kept: ctx.memo(move || settings.with(|settings| settings.general.notify)),
      choice: Choice::of(&desk, "notify"),
      _closes: closes_without_a_runner(&desk, &menu),
      menu,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let chosen = self.choice.or(self.kept.get());
    let name = |notify| match notify {
      Notify::DoneOrNeeds => words.t("general.notify_done_or_needs"),
      Notify::OnlyNeeds => words.t("general.notify_only_needs"),
      Notify::Never => words.t("general.notify_never"),
    };
    let button = self.menu.on(menu_button(&name(chosen))).id("notify");
    let lines = [
      (Notify::DoneOrNeeds, "notify-done-or-needs"),
      (Notify::OnlyNeeds, "notify-only-needs"),
      (Notify::Never, "notify-never"),
    ];
    let lines = lines.map(|(notify, id)| {
      let choice = self.choice.clone();
      item(&name(notify))
        .id(id)
        .checked(chosen == notify)
        .disabled(self.choice.is_busy())
        .on_select(move || {
          choice.choose(notify, Change::Notify(notify), move |settings| {
            settings.general.notify == notify
          });
        })
    });
    let menu = menu(&self.menu)
      .id("notify-menu")
      .placement(Placement::BottomEnd)
      .items(lines);
    let title = words.t("general.notify");
    let row = setting(&title, &words.t("general.notify_says"), with_menu(&title, button, menu));
    with_refusal(
      section(&words.t("general.notifications"), None, settings([row])),
      self.choice.refused(&words),
    )
  }
}

struct Programs {
  desk: Desk,
  is_on: Memo<bool>,
  turns: Choice<bool>,
}

impl Component for Programs {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    Self {
      is_on: ctx.memo(move || settings.with(|settings| settings.general.programs)),
      turns: Choice::of(&desk, "programs"),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let name = words.t("general.programs.name");
    let turn = {
      let turns = self.turns.clone();
      let control = self.desk.keys.presses().control("programs");
      switch(&name)
        .id("programs")
        .on(self.turns.or(self.is_on.get()))
        .on_change(move |is_on| {
          if control.hears() {
            turns.choose(is_on, Change::Programs(is_on), move |settings| {
              settings.general.programs == is_on
            });
          }
        })
    };
    let (title, note) = match IS_A_MAC {
      true => ("general.programs.title_on_a_mac", "general.programs.note_on_a_mac"),
      false => ("general.programs.title", "general.programs.note"),
    };
    let row = setting(&name, &words.t(note), turn);
    with_refusal(
      section(&words.t(title), None, settings([row])),
      self.turns.refused(&words),
    )
  }
}

struct Look {
  kept: Memo<Theme>,
  choice: Choice<Theme>,
  menu: Handle,
  _closes: Effect,
}

impl Component for Look {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (settings, menu) = (desk.known.settings().clone(), Handle::new(ctx));
    Self {
      kept: ctx.memo(move || settings.with(|settings| settings.general.theme)),
      choice: Choice::of(&desk, "theme"),
      _closes: closes_without_a_runner(&desk, &menu),
      menu,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let chosen = self.choice.or(self.kept.get());
    let name = |theme| match theme {
      Theme::Dark => words.t("general.dark"),
      Theme::Light => words.t("general.light"),
    };
    let button = self.menu.on(menu_button(&name(chosen))).id("theme");
    let lines = [(Theme::Dark, "theme-dark"), (Theme::Light, "theme-light")].map(|(theme, id)| {
      let choice = self.choice.clone();
      item(&name(theme))
        .id(id)
        .checked(chosen == theme)
        .disabled(self.choice.is_busy())
        .on_select(move || {
          choice.choose(theme, Change::Theme(theme), move |settings| {
            settings.general.theme == theme
          });
        })
    });
    let menu = menu(&self.menu)
      .id("theme-menu")
      .placement(Placement::BottomEnd)
      .items(lines);
    let title = words.t("general.theme");
    let theme = setting(&title, "", with_menu(&title, button, menu));
    with_refusal(
      section(&words.t("general.look"), None, settings([theme])),
      self.choice.refused(&words),
    )
  }
}
