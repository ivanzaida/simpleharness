mod begins;
mod used;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::{MenuEntry, MenuItem, MenuKeys};
use simpleharness_link::messages::With;
use simpleharness_link::settings::{Account, deepseek};
use simpleharness_ui::agent_menu::{self, trouble, waiting};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, item, more, note, search};
use simpleharness_ui::message_box::agent_picker;
use simpleharness_ui::signals::set;
use simpleharness_ui::words::{agent_symbol, in_one_line};

use crate::chat::after_choice::AfterChoice;
use crate::chat::agent_menu::begins::Begins;
use crate::chat::agent_menu::used::used_last;
use crate::chat::models::choice::{back, filled, with_model};
use crate::chat::models::in_place::Found;
use crate::chat::models::instead::{account_line, looks_again};
use crate::chat::models::{FOUND, Models, Takes};
use crate::desk::Desk;
use crate::known::{Agent, Known, OpenChat};
use crate::place::{Dialog, Page as SettingsPage, Place};
use crate::story::Key;

const USED: usize = 3;

#[derive(Clone, PartialEq)]
pub struct AgentMenuProps {
  pub chat: OpenChat,
}

pub struct AgentMenu;

impl Component for AgentMenu {
  type Props = AgentMenuProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<AgentMenuProps>().clone();
    let key = props.chat.identity.to_string();
    ctx.mount_keyed::<Picker>(&key, props)
  }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Page {
  #[default]
  All,
  WithoutAccount(String),
  Account(String),
}

#[derive(Default)]
struct TheMenu(Option<Handle>);

fn page(chat: &OpenChat) -> Signal<Page> {
  chat.own(Key::Entry(0))
}

fn the_menu(chat: &OpenChat) -> Signal<TheMenu> {
  chat.own(Key::Entry(0))
}

pub fn open(chat: &OpenChat) {
  let menu = the_menu(chat).with_untracked(|menu| menu.0.clone());
  if let Some(menu) = menu {
    set(&page(chat), Page::All);
    menu.open();
  }
}

pub fn open_at(known: &Known, chat: &OpenChat, account: &str) {
  let menu = the_menu(chat).with_untracked(|menu| menu.0.clone());
  if let Some(menu) = menu {
    looks_again(known, account);
    set(&page(chat), Page::Account(account.to_owned()));
    menu.open();
  }
}

struct Picker {
  desk: Desk,
  chat: OpenChat,
  handle: Handle,
  _closes: Effect,
}

impl Component for Picker {
  type Props = AgentMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<AgentMenuProps>().chat.clone());
    let handle = Handle::new(ctx);
    the_menu(&chat).set(TheMenu(Some(handle.clone())));
    let closes = {
      let (known, handle) = (desk.known.clone(), handle.clone());
      Effect::new(move || {
        if known.is_away() {
          handle.close();
        }
      })
    };
    Self {
      desk,
      chat,
      handle,
      _closes: closes,
    }
  }

  fn on_unmounted(&self) {
    let menu = the_menu(&self.chat);
    if menu.with_untracked(|menu| menu.0.as_ref() == Some(&self.handle)) {
      menu.set(TheMenu(None));
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let known = &self.desk.known;
    let settings = known.settings().get();
    let with = self.chat.goes_with().map(|with| filled(known, with));
    let account = with.as_ref().and_then(|with| settings.account(&with.account));
    let (Some(with), Some(account)) = (&with, account) else {
      return Column::new();
    };
    let model = known.model_name(&account.id, with.model.as_deref());
    let words = Words::of(ctx);
    let says = match (model, &with.effort) {
      (Some(model), Some(effort)) => words
        .t_args(
          "agent_menu.chosen",
          [("model", &*model), ("effort", &*words.effort(effort))],
        )
        .to_string(),
      (model, _) => model.unwrap_or_default(),
    };
    let button = agent_picker(account.agent.name(), &says, self.handle.is_open())
      .id("agent")
      .disabled(known.is_away());
    let offers = OffersProps {
      chat: self.chat.clone(),
      handle: self.handle.clone(),
    };
    Column::new()
      .child(self.handle.on(button).mount(ctx))
      .child(ctx.mount_keyed::<Offers>("offers", offers))
  }
}

#[derive(Clone, PartialEq)]
struct OffersProps {
  chat: OpenChat,
  handle: Handle,
}

/// By itself, so that what one types renders no more than the menu.
struct Offers {
  desk: Desk,
  chat: OpenChat,
  handle: Handle,
  page: Signal<Page>,
  takes: Takes,
  text: Signal<String>,
  keys: MenuKeys,
  has_all_of: Signal<Option<String>>,
  models: Arc<Models>,
  accounts: Handle,
  _after_choice: AfterChoice,
  _asks: [Effect; 2],
}

impl Component for Offers {
  type Props = OffersProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let OffersProps { chat, handle } = ctx.props::<OffersProps>().clone();
    let after_choice = AfterChoice::new(&desk, &chat, &handle);
    let takes: Takes = {
      let (chosen, begins) = (chat.chosen.clone(), Begins::new(&desk, &chat));
      let then = after_choice.chosen();
      Arc::new(move |with: With| {
        chosen.set(Some(with.clone()));
        begins.with(with);
        then();
      })
    };
    let models = Arc::new(Models::new(ctx, &desk, &handle, takes.clone()));
    let (page, accounts) = (page(&chat), Handle::new(ctx));
    let looks_for_new = desk.known.keeps_new({
      let (known, handle, page) = (desk.known.clone(), handle.clone(), page.clone());
      move || match page.get() {
        _ if !handle.is_open() => Vec::new(),
        Page::Account(id) => vec![id],
        Page::All | Page::WithoutAccount(_) => {
          let settings = known.settings().get();
          let accounts = settings.accounts.iter();
          accounts.map(|account| account.id.clone()).collect()
        }
      }
    });
    let asks = desk.known.asks_for_usage({
      let (known, handle, accounts, page) = (desk.known.clone(), handle.clone(), accounts.clone(), page.clone());
      let models = models.clone();
      move || match page.get() {
        _ if !handle.is_open() => Vec::new(),
        Page::All => {
          let used = used_last(&known, models.in_place(), USED).into_iter();
          used.map(|(account, ..)| account.id).collect()
        }
        Page::Account(id) if accounts.is_open() => known.accounts_of_the_same_agent(&id),
        Page::Account(id) => vec![id],
        Page::WithoutAccount(_) => Vec::new(),
      }
    });
    Self {
      page,
      takes,
      text: Signal::new(String::new()),
      keys: MenuKeys::new(ElementRef::new()),
      has_all_of: Signal::new(None),
      models,
      accounts,
      _after_choice: after_choice,
      _asks: [asks, looks_for_new],
      desk,
      chat,
      handle,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = agent_menu::agents(&self.handle).id("agent-menu");
    if !self.handle.is_open() {
      self.models.in_place().forget();
      return menu;
    }
    let agents = self.desk.known.agents();
    match self.page.get() {
      Page::All => self.all(ctx, menu, &agents),
      Page::WithoutAccount(name) => match agents.iter().find(|agent| agent.kind.name() == name) {
        Some(agent) if agent.accounts.is_empty() => self.without_account(ctx, menu, agent),
        _ => self.all(ctx, menu, &agents),
      },
      Page::Account(id) => {
        let own = agents.iter().find_map(|agent| {
          let account = agent.accounts.iter().find(|account| account.id == id)?;
          Some((agent, account))
        });
        match own {
          Some((agent, account)) => self.of_account(ctx, menu, agent, account),
          None => self.all(ctx, menu, &agents),
        }
      }
    }
  }
}

impl Offers {
  fn all(&self, ctx: &mut Ctx, menu: Menu, agents: &[Agent]) -> Menu {
    let (known, words) = (&self.desk.known, Words::of(ctx));
    for account in agents.iter().flat_map(|agent| &agent.accounts) {
      known.models(&account.id);
    }
    let menu = menu
      .keeps_focus(&self.keys)
      .child(search(&words.t("agent_menu.search_models"), &self.text, &self.keys).id("search-models"))
      .separator();
    let text = self.text.get();
    if !text.trim().is_empty() {
      return self.found(ctx, menu, text.trim());
    }
    let in_place = self.models.in_place();
    in_place.forget_found();
    let now = self.chat.goes_with().map(|with| in_place.filled(with));
    let mut lines: Vec<MenuEntry> = Vec::new();
    let mut used = used_last(known, in_place, USED);
    // The keys of a menu with a search begin at its first line, wherever the ticked one is.
    used.sort_by_key(|(_, _, with)| now.as_ref() != Some(with));
    for (account, name, with) in used {
      let model = with.model.clone().unwrap_or_default();
      let limit = known.used_up(&account.id, Some(&model));
      let limit = limit.map(|limit| back(&words, &self.desk.clock, &limit));
      let effort = with.effort.as_deref().map(|effort| words.effort(effort));
      let shown = agent_menu::Model {
        agent: account.agent.name(),
        name: &name,
        effort: effort.as_deref(),
        account: &account.name,
        back: limit.as_deref(),
      };
      let id = format!("used-{}-{model}", account.id);
      let line = agent_menu::model(ctx, shown)
        .id(&*id)
        .key(&*id)
        .checked(now.as_ref() == Some(&with));
      lines.push(self.taking(line, &account, &with, &model).into());
    }
    if !lines.is_empty() {
      lines.push(MenuEntry::Separator);
    }
    lines.extend(agents.iter().map(|agent| {
      let name = agent.kind.name();
      let id = format!("agent-{name}");
      let goes = self.goes(self.first_page(agent));
      item(&in_one_line(name))
        .id(&*id)
        .key(&*id)
        .icon(agent_symbol(name))
        .opens()
        .keeps_open(true)
        .on_select(goes)
        .into()
    }));
    menu.lines(lines)
  }

  fn found(&self, ctx: &mut Ctx, menu: Menu, query: &str) -> Menu {
    let (words, in_place) = (Words::of(ctx), self.models.in_place());
    let now = self.chat.goes_with().map(|with| in_place.filled(with));
    let groups = self.desk.known.agents().into_iter().map(|agent| agent.accounts);
    let search = in_place.search(groups, now.as_ref(), query, |account| {
      format!("{} {}", account.agent.name(), account.name)
    });
    if search.found.is_empty() {
      return menu.child(match search.is_asking {
        true => waiting(&words.t("agent_menu.asking"), []),
        false => note(&words.t("agent_menu.no_model")),
      });
    }
    let has_all = self.has_all_of.with(|of| of.as_deref() == Some(query));
    let shown = if has_all { search.found.len() } else { FOUND };
    let mut lines: Vec<MenuItem> = Vec::new();
    for own in search.found.iter().take(shown) {
      let Found {
        account, model, name, ..
      } = own;
      let limit = own.limit.as_ref().map(|limit| back(&words, &self.desk.clock, limit));
      let line = agent_menu::Model {
        agent: account.agent.name(),
        name,
        effort: None,
        account: &account.name,
        back: limit.as_deref(),
      };
      let id = format!("found-{}-{model}", account.id);
      let before = in_place.ticked(now.as_ref(), account);
      let is_now = now.as_ref() == Some(&before) && before.model.as_ref() == Some(model);
      // By this key the keys stay on their line when another account has told its models, and begin anew with each letter.
      let line = agent_menu::model(ctx, line)
        .key(format!("{id} {query}"))
        .id(id)
        .checked(is_now);
      lines.push(self.taking(line, account, &before, model));
    }
    let hidden = search.found.len().saturating_sub(shown);
    if hidden > 0 {
      let (has_all_of, query) = (self.has_all_of.clone(), query.to_owned());
      let more = more(&words, Some(hidden)).id("more-found").key(format!("more {query}"));
      lines.push(more.on_select(move || set(&has_all_of, Some(query.clone()))));
    }
    menu.lines(lines)
  }

  fn taking(&self, line: MenuItem, account: &Account, before: &With, model: &str) -> MenuItem {
    let (takes, with) = (self.takes.clone(), with_model(&self.desk.known, account, before, model));
    line.on_select(move || takes(with.clone()))
  }

  fn goes(&self, to: Page) -> impl Fn() + Send + Sync + 'static {
    let (known, page, models) = (self.desk.known.clone(), self.page.clone(), self.models.clone());
    move || {
      if let Page::Account(account) = &to {
        looks_again(&known, account);
      }
      models.forget();
      models.in_place().forget();
      set(&page, to.clone());
    }
  }

  fn first_page(&self, agent: &Agent) -> Page {
    let has = |id: &str| agent.accounts.iter().any(|account| account.id == id);
    let now = self
      .chat
      .goes_with()
      .map(|with| with.account)
      .filter(|account| has(account));
    let used = || {
      let used = self.desk.known.remembered().used.get();
      used
        .iter()
        .map(|with| with.account.clone())
        .find(|account| has(account))
    };
    let first = || agent.accounts.first().map(|account| account.id.clone());
    match now.or_else(used).or_else(first) {
      Some(account) => Page::Account(account),
      None => Page::WithoutAccount(agent.kind.name().to_owned()),
    }
  }

  fn without_account(&self, ctx: &mut Ctx, menu: Menu, agent: &Agent) -> Menu {
    let words = Words::of(ctx);
    let name = agent.kind.name();
    let shown = in_one_line(name);
    let (why, id, label, dialog) = match name == deepseek().name() {
      true => (
        "agent_menu.no_key_yet",
        "add-key",
        words.t("common.add_key"),
        Dialog::DeepSeekKey,
      ),
      false => (
        "agent_menu.no_account_yet",
        "add-account",
        words.t("common.add_account"),
        Dialog::AddAccount {
          agent: Some(name.to_owned()),
        },
      ),
    };
    let (dialogs, handle) = (self.desk.dialogs.clone(), self.handle.clone());
    let helps = quiet(&label)
      .id(id)
      .disabled(self.desk.known.is_away())
      .on_click(self.desk.keys.presses().once(id, move || {
        handle.close();
        dialogs.open(dialog.clone());
      }));
    menu
      .back(ctx, "back-to-agents", &shown, [], self.goes(Page::All))
      .child(trouble(&words.t_args(why, [("agent", shown.clone())]), [helps]))
  }

  fn of_account(&self, ctx: &mut Ctx, menu: Menu, agent: &Agent, account: &Account) -> Menu {
    let keys = self.models.keys();
    let button = agent_menu::account_on_top(ctx, "account-of-agent", &account.name, &self.accounts, keys);
    let accounts = self.other_accounts(ctx, agent, account);
    let name = in_one_line(agent.kind.name());
    let menu = menu.back(
      ctx,
      "back-to-agents",
      &name,
      [button, accounts.into()],
      self.goes(Page::All),
    );
    let chosen = self.chat.goes_with();
    self
      .models
      .put(ctx, menu, account, chosen.as_ref(), Some(&self.accounts))
  }

  fn other_accounts(&self, ctx: &mut Ctx, agent: &Agent, shown: &Account) -> Menu {
    let menu = agent_menu::accounts_on_top(&self.accounts).id("accounts-of-agent");
    if !self.accounts.is_open() {
      return menu;
    }
    let lines = agent.accounts.iter().map(|account| {
      account_line(ctx, &self.desk, account, None)
        .line
        .id(format!("show-account-{}", account.id))
        .checked(account.id == shown.id)
        .on_select(self.goes(Page::Account(account.id.clone())))
    });
    let (desk, handle) = (self.desk.clone(), self.handle.clone());
    let manage = manage_accounts(ctx).on_select(move || {
      handle.close();
      desk.places.go(Place::Settings(SettingsPage::Agents));
    });
    menu.lines(lines).separator().item(manage)
  }
}

pub fn manage_accounts(ctx: &Ctx) -> MenuItem {
  item(&Words::of(ctx).t("agent_menu.manage_accounts"))
    .id("manage-accounts")
    .opens()
}
