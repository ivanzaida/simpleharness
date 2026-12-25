use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Memo, Signal};
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::server::ServerState;
use simpleharness_link::settings::Account;
use simpleharness_link::tools::BUILT_IN;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::NOT_NOW;
use simpleharness_ui::under_box::{Opens, SettingsRow};

use crate::apart::Apart;
use crate::chat::account_menu::{AccountMenu, AccountMenuProps};
use crate::chat::mode_menu::{ModeMenu, ModeMenuProps};
use crate::chat::models::instead::{how_much, trouble_of};
use crate::chat::project_menu::{ProjectMenu, ProjectMenuProps};
use crate::chat::servers_menu::{ServersMenu, ServersMenuProps};
use crate::desk::Desk;
use crate::known::{Known, OpenChat, Opening, Room};

#[derive(Clone, PartialEq)]
pub struct UnderBoxProps {
  pub chat: OpenChat,
}

pub struct UnderBox;

impl Component for UnderBox {
  type Props = UnderBoxProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<UnderBoxProps>().clone();
    let key = props.chat.identity.to_string();
    ctx.mount_keyed::<OfChat>(&key, props)
  }
}

struct OfChat {
  desk: Desk,
  project_menu: Handle,
  account_menu: Handle,
  mode_menu: Handle,
  servers_menu: Handle,
  project: Memo<Option<String>>,
  account: Memo<Option<Account>>,
  mode: Memo<Mode>,
  tools_on: Memo<usize>,
  short: Signal<Option<Room>>,
  _closes: Effect,
  _asks: Effect,
}

impl Component for OfChat {
  type Props = UnderBoxProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let chat = ctx.props::<UnderBoxProps>().chat.clone();
    let menus = [(); 4].map(|()| Handle::new(ctx));
    let closes = {
      let (known, menus) = (desk.known.clone(), menus.clone());
      Effect::new(move || {
        if known.is_away() {
          menus.iter().for_each(Handle::close);
        }
      })
    };
    let asks = desk.known.asks_for_usage({
      let chat = chat.clone();
      // Until it is read, nobody knows which account it goes on with.
      move || match chat.opening.get() {
        Opening::There => chat.goes_with().map(|with| with.account).into_iter().collect(),
        Opening::Reading | Opening::Lost { .. } => Vec::new(),
      }
    });
    // No memo: which limits count changes with the account, and a memo follows only what its first run has read.
    let short = ctx.signal(None);
    ctx.on_effect({
      let (desk, chat, short) = (desk.clone(), chat.clone(), short.clone());
      move || set(&short, gets_short(&desk, &chat))
    });
    let project = {
      let (settings, project) = (desk.known.settings().clone(), chat.project.clone());
      ctx.memo(move || {
        let (settings, project) = (settings.get(), project.get());
        project.map(|folder| Apart::of(&settings.projects).name(&folder))
      })
    };
    let account = {
      let (known, chat) = (desk.known.clone(), chat.clone());
      ctx.memo(move || {
        follow(&known, &chat);
        let with = chat.goes_with()?;
        known
          .settings()
          .with(|settings| settings.account(&with.account).cloned())
      })
    };
    let mode = {
      let known = desk.known.clone();
      ctx.memo(move || {
        follow(&known, &chat);
        chat.mode()
      })
    };
    let tools_on = {
      let known = desk.known.clone();
      ctx.memo(move || tools_on(&known))
    };
    let [project_menu, account_menu, mode_menu, servers_menu] = menus;
    Self {
      desk,
      project_menu,
      account_menu,
      mode_menu,
      servers_menu,
      project,
      account,
      mode,
      tools_on,
      short,
      _closes: closes,
      _asks: asks,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<UnderBoxProps>().chat.clone();
    let is_new = chat.number.get().is_none();
    let project = match self.project.get() {
      Some(name) => name,
      None if is_new => Words::of(ctx).t("under_box.add_project").to_string(),
      None => return Column::new(),
    };
    let opens = if is_new { Opens::Below } else { Opens::Above };
    // The first message is begun in the project that the chat had when it was sent.
    let can_be_elsewhere = is_new && !chat.sending.get();
    let account = self.account.get();
    let (is_away, short) = (self.desk.known.is_away(), self.short.get());
    let row = SettingsRow {
      id: "under-box".into(),
      project,
      project_menu: can_be_elsewhere.then(|| self.project_menu.clone()),
      account_menu: account.is_some().then(|| self.account_menu.clone()),
      account_trouble: account.as_ref().and_then(|account| {
        let words = Words::of(ctx);
        let trouble = trouble_of(&words, &self.desk.known, &account.id);
        let trouble = trouble.or_else(|| Some(how_much(&words, &self.desk.clock, short.as_ref()?)));
        trouble.map(|trouble| trouble.to_string())
      }),
      account: account.map(|account| account.name),
      mode: self.mode.get(),
      plans_first: false,
      mode_menu: Some(self.mode_menu.clone()),
      tools_on: self.tools_on.get(),
      tools_menu: Some(self.servers_menu.clone()),
    };
    let account_menu = AccountMenuProps {
      chat: chat.clone(),
      handle: self.account_menu.clone(),
    };
    let mode_menu = ModeMenuProps {
      chat: chat.clone(),
      handle: self.mode_menu.clone(),
      opens,
    };
    let servers_menu = ServersMenuProps {
      chat: chat.clone(),
      handle: self.servers_menu.clone(),
      opens,
    };
    let project_menu = can_be_elsewhere.then(|| {
      let handle = self.project_menu.clone();
      ctx.mount_keyed::<ProjectMenu>("project-menu", ProjectMenuProps { chat, handle })
    });
    Column::new()
      .inert(is_away)
      .opacity(if is_away { NOT_NOW } else { 1.0 })
      .child(row)
      .with_children(project_menu)
      .child(ctx.mount_keyed::<AccountMenu>("account-menu", account_menu))
      .child(ctx.mount_keyed::<ModeMenu>("mode-menu", mode_menu))
      .child(ctx.mount_keyed::<ServersMenu>("servers-menu", servers_menu))
  }
}

/// A memo follows only what its first run has read, and `goes_with` and `mode` stop reading at the first that decides.
fn follow(known: &Known, chat: &OpenChat) {
  known.settings().with(|_| ());
  chat.project.with(|_| ());
  chat.answers.with(|_| ());
  chat.chosen.with(|_| ());
  chat.listed.with(|_| ());
  chat.chosen_mode.with(|_| ());
}

fn gets_short(desk: &Desk, chat: &OpenChat) -> Option<Room> {
  let with = chat.goes_with()?;
  let model = desk.known.model_of(&with);
  let room = desk.known.room(&with.account, model.as_deref())?;
  let is_short = match &room {
    Room::UsedUp { .. } | Room::BeyondThePlan(_) => true,
    Room::Within(allowance) => allowance.is_short(desk.clock.by_the_minute()),
  };
  is_short.then_some(room)
}

fn tools_on(known: &Known) -> usize {
  let (settings, servers) = (known.settings().get(), known.servers().get());
  let is_on = |name: &str| settings.server(name).is_some_and(|server| server.on);
  let own = servers.iter().filter(|status| is_on(&status.name));
  let own = own.map(|status| match &status.state {
    ServerState::Ready { tools, .. } => tools.len(),
    _ => 0,
  });
  BUILT_IN.len() + own.sum::<usize>()
}
