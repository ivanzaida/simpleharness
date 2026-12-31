use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::core::{Effect, Memo};
use lurq::node::Element;
use lurq::ui::MenuItem;
use simpleharness_link::settings::{AgentKind, Change};
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu, item, menu};
use simpleharness_ui::page::{section, setting, settings};

use crate::desk::Desk;
use crate::settings::choice::{Choice, closes_without_a_runner, with_menu, with_refusal};
use crate::settings::start_with::{Named, adds_account, looks_when_opened, named};

pub struct SearchWith {
  desk: Desk,
  searches: Memo<Searches>,
  choice: Choice<Option<String>>,
  menu: Handle,
  _closes: Effect,
}

#[derive(Clone, PartialEq)]
struct Searches {
  accounts: Arc<[Named]>,
  chosen: Option<String>,
}

impl Component for SearchWith {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, menu) = (Desk::of(ctx), Handle::new(ctx));
    let known = desk.known.clone();
    let searches = ctx.memo(move || Searches {
      accounts: Named::all(&known, AgentKind::can_search),
      chosen: known.settings().with(|settings| settings.general.search_with.clone()),
    });
    Self {
      searches,
      choice: Choice::of(&desk, "search-with"),
      _closes: closes_without_a_runner(&desk, &menu),
      menu,
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let Searches { accounts, chosen } = self.searches.get();
    let title = words.t("general.search_with");
    let row = if accounts.is_empty() {
      let add = adds_account(&self.desk, &words, "add-search-account");
      setting(&title, &words.t("general.search_no_account"), add)
    } else {
      let chosen = self.choice.or(chosen);
      let chosen = named(&accounts, chosen.as_deref());
      let (says, note) = match chosen {
        Some(account) => (account.says(&words), "general.search_chosen_says"),
        None => (words.t("general.search_automatic"), "general.search_automatic_says"),
      };
      let button = self
        .menu
        .on(menu_button(&says))
        .on_click(looks_when_opened(&self.desk.known, &self.menu))
        .id("search-with");
      let menu = self.menu(&words, &accounts, chosen);
      setting(&title, &words.t(note), with_menu(&title, button, menu))
    };
    with_refusal(
      section(&words.t("general.web"), None, settings([row])),
      self.choice.refused(&words),
    )
  }
}

impl SearchWith {
  fn menu(&self, words: &Words, accounts: &[Named], chosen: Option<&Named>) -> Menu {
    let menu = menu(&self.menu)
      .id("search-with-menu")
      .placement(Placement::BottomEnd)
      .grows();
    if !self.menu.is_open() {
      return menu;
    }
    let automatic = item(&words.t("general.search_automatic"))
      .icon("settings-2")
      .checked(chosen.is_none());
    let menu = menu.item(self.chooses(automatic, None).id("search-with-automatic"));
    menu.separator().lines(accounts.iter().map(|account| {
      let line = account.line(words, &self.desk.known);
      let line = line.checked(chosen == Some(account));
      self
        .chooses(line, Some(account.id.clone()))
        .id(format!("search-with-{}", account.id))
    }))
  }

  fn chooses(&self, item: MenuItem, account: Option<String>) -> MenuItem {
    let choice = self.choice.clone();
    item.disabled(self.choice.is_busy()).on_select(move || {
      let wanted = account.clone();
      choice.choose(account.clone(), Change::SearchWith(account.clone()), move |settings| {
        settings.general.search_with == wanted
      });
    })
  }
}
