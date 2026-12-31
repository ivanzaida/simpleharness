use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::core::{Effect, Memo};
use lurq::node::Element;
use simpleharness_link::settings::{Change, CrashReports as Reports};
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::page::{section, setting, settings};

use crate::desk::Desk;
use crate::settings::choice::{Choice, closes_without_a_runner, with_menu, with_refusal};

pub struct CrashReports {
  kept: Memo<Reports>,
  choice: Choice<Reports>,
  menu: Handle,
  _closes: Effect,
}

impl Component for CrashReports {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (settings, menu) = (desk.known.settings().clone(), Handle::new(ctx));
    Self {
      kept: ctx.memo(move || settings.with(|settings| settings.general.crash_reports)),
      choice: Choice::of(&desk, "crash-reports"),
      _closes: closes_without_a_runner(&desk, &menu),
      menu,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let chosen = self.choice.or(self.kept.get());
    let name = |reports| match reports {
      Reports::Ask => words.t("crashed.reports.ask"),
      Reports::Always => words.t("crashed.reports.always"),
      Reports::Never => words.t("crashed.reports.never"),
    };
    let button = self.menu.on(menu_button(&name(chosen))).id("crash-reports");
    let lines = [
      (Reports::Ask, "crash-reports-ask"),
      (Reports::Always, "crash-reports-always"),
      (Reports::Never, "crash-reports-never"),
    ];
    let lines = lines.map(|(reports, id)| {
      let choice = self.choice.clone();
      item(&name(reports))
        .id(id)
        .checked(chosen == reports)
        .disabled(self.choice.is_busy())
        .on_select(move || {
          choice.choose(reports, Change::CrashReports(reports), move |settings| {
            settings.general.crash_reports == reports
          });
        })
    });
    let menu = menu(&self.menu)
      .id("crash-reports-menu")
      .placement(Placement::BottomEnd)
      .items(lines);
    let title = words.t("crashed.reports.name");
    let row = setting(
      &title,
      &words.t("crashed.reports.says"),
      with_menu(&title, button, menu),
    );
    with_refusal(
      section(&words.t("crashed.reports.title"), None, settings([row])),
      self.choice.refused(&words),
    )
  }
}
