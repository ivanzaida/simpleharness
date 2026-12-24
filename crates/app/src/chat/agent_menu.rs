mod begins;
mod found;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Row};
use lurq::core::{Effect, ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::{ButtonSize, MenuEntry, MenuItem, MenuKeys};
use simpleharness_link::messages::With;
use simpleharness_link::settings::{Account, deepseek};
use simpleharness_link::visible::written_out;
use simpleharness_ui::agent_menu::{self, trouble, waiting};
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, item, more, note, search};
use simpleharness_ui::message_box::agent_picker;
use simpleharness_ui::signals::set;
use simpleharness_ui::words::{self, agent_symbol};

use crate::chat::agent_menu::begins::Begins;
use crate::chat::agent_menu::found::{Found, used_last};
use crate::chat::models::choice::{Limits, back, filled, ticked, with_model};
use crate::chat::models::instead::{account_line, looks_again};
use crate::chat::models::{Models, Takes};
use crate::desk::Desk;
use crate::known::{Agent, Known, OpenChat};
use crate::place::{Dialog, Page as SettingsPage, Place};
use crate::story::Key;

const USED: usize = 3;
/// More of them take longer to draw than one takes to type the next letter.
const FOUND: usize = 50;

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
  /// By its name, for it has no account.
  Agent(String),
  /// By its id.
  Account(String),
}

/// For whoever else opens the menu.
#[derive(Default)]
struct TheMenu(Option<Handle>);

fn page(chat: &OpenChat) -> Signal<Page> {
  chat.own(Key::Entry(0))
}

fn the_menu(chat: &OpenChat) -> Signal<TheMenu> {
  chat.own(Key::Entry(0))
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
    let says = match (model, &with.effort) {
      (Some(model), Some(effort)) => {
        let effort = words::effort(effort).to_owned();
        Words::of(ctx)
          .t_args("agent_menu.chosen", [("model", model), ("effort", effort)])
          .to_string()
      }
      (model, _) => model.unwrap_or_default(),
    };
    let button = agent_picker(account.agent.name(), &says)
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
}

impl Component for Offers {
  type Props = OffersProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let OffersProps { chat, handle } = ctx.props::<OffersProps>().clone();
    let takes: Takes = {
      let (chosen, begins) = (chat.chosen.clone(), Begins::new(&desk, &chat.refused));
      Arc::new(move |with: With| {
        chosen.set(Some(with.clone()));
        begins.with(with);
      })
    };
    let models = Models::new(ctx, &desk, &handle, Some(chat.clone()), takes.clone());
    Self {
      page: page(&chat),
      takes,
      text: Signal::new(String::new()),
      keys: MenuKeys::new(ElementRef::new()),
      has_all_of: Signal::new(None),
      models: Arc::new(models),
      accounts: Handle::new(ctx),
      desk,
      chat,
      handle,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = agent_menu::agents(&self.handle).id("agent-menu");
    if !self.handle.is_open() {
      return menu;
    }
    let agents = self.desk.known.agents();
    match self.page.get() {
      Page::All => self.all(ctx, menu, &agents),
      Page::Agent(name) => match agents.iter().find(|agent| agent.kind.name() == name) {
        Some(agent) => self.without_account(ctx, menu, agent),
        None => self.all(ctx, menu, &agents),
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
    let limits = Limits::new(known, Some(&self.chat));
    if !text.trim().is_empty() {
      return self.found(ctx, menu, &limits, text.trim());
    }
    let now = self.chat.goes_with().map(|with| filled(known, with));
    let mut lines: Vec<MenuEntry> = Vec::new();
    for (account, name, with) in used_last(known, USED) {
      let model = with.model.clone().unwrap_or_default();
      let limit = limits.of(&account.id, Some(&model));
      let limit = limit.map(|limit| back(&words, &self.desk.clock, &limit));
      let shown = agent_menu::Model {
        agent: account.agent.name(),
        name: &name,
        effort: with.effort.as_deref().map(words::effort),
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
      item(&written_out(name))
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

  fn found(&self, ctx: &mut Ctx, menu: Menu, limits: &Limits, query: &str) -> Menu {
    let words = Words::of(ctx);
    let search = found::search(&self.desk.known, limits, query);
    if search.found.is_empty() {
      return menu.child(match search.is_asking {
        true => waiting(&words.t("agent_menu.asking"), []),
        false => note(&words.t("agent_menu.no_model")),
      });
    }
    let has_all = self.has_all_of.with(|of| of.as_deref() == Some(query));
    let shown = if has_all { search.found.len() } else { FOUND };
    let now = self.chat.goes_with();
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
      // By this key the keys stay on their line when another account has told its models, and begin anew with each letter.
      let line = agent_menu::model(ctx, line).key(format!("{id} {query}")).id(id);
      let before = ticked(&self.desk.known, now.as_ref(), account);
      lines.push(self.taking(line, account, &before, model));
    }
    let hidden = search.found.len().saturating_sub(shown);
    if hidden > 0 {
      let (has_all_of, query) = (self.has_all_of.clone(), query.to_owned());
      let more = more(Some(hidden)).id("more-found").key(format!("more {query}"));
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
      None => Page::Agent(agent.kind.name().to_owned()),
    }
  }

  fn without_account(&self, ctx: &mut Ctx, menu: Menu, agent: &Agent) -> Menu {
    let words = Words::of(ctx);
    let name = agent.kind.name();
    let shown = written_out(name).into_owned();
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
      .on_click(move |_| {
        handle.close();
        dialogs.open(dialog.clone());
      });
    menu
      .back(ctx, "back-to-agents", &shown, [], self.goes(Page::All))
      .child(trouble(&words.t_args(why, [("agent", shown.clone())]), [helps]))
  }

  fn of_account(&self, ctx: &mut Ctx, menu: Menu, agent: &Agent, account: &Account) -> Menu {
    let button = self.account_button(ctx, account);
    let accounts = self.other_accounts(ctx, agent, account);
    let name = written_out(agent.kind.name()).into_owned();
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

  fn account_button(&self, ctx: &mut Ctx, account: &Account) -> Element {
    let (field, moves) = (self.models.name_field().clone(), ctx.focus_handle());
    let button = menu_button(&written_out(&account.name))
      .size(ButtonSize::Xs)
      .id("account-of-agent");
    Row::new()
      .child(self.accounts.on(button).mount(ctx))
      // The menu of an API without a list keeps the focus in its field and moves it nowhere by itself.
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && event.key == "ArrowDown" && field.is_attached() {
          event.stop_propagation();
          event.prevent_default();
          moves.focus(&field);
        }
      })
      .into()
  }

  fn other_accounts(&self, ctx: &mut Ctx, agent: &Agent, shown: &Account) -> Menu {
    let menu = agent_menu::accounts_on_top(&self.accounts).id("accounts-of-agent");
    if !self.accounts.is_open() {
      return menu;
    }
    let limits = Limits::new(&self.desk.known, Some(&self.chat));
    let lines = agent.accounts.iter().map(|account| {
      let (line, _) = account_line(ctx, &self.desk, &limits, account);
      line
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
