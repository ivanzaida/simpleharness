use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Memo, Signal};
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::Now;
use simpleharness_link::commands::Command;
use simpleharness_link::project::name_of;
use simpleharness_link::server::ServerState;
use simpleharness_link::settings::Account;
use simpleharness_link::tools;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::NOT_NOW;
use simpleharness_ui::under_box::{Opens, SettingsRow, Works};

use crate::chat::account_menu::{AccountMenu, AccountMenuProps};
use crate::chat::computers_menu::{ComputersMenu, ComputersMenuProps, places};
use crate::chat::mode_menu::{ModeMenu, ModeMenuProps};
use crate::chat::models::instead::{how_much, trouble_of};
use crate::chat::places_menu::{PlacesMenu, PlacesMenuProps};
use crate::chat::project_menu::{ProjectMenu, ProjectMenuProps};
use crate::chat::servers_menu::{ServersMenu, ServersMenuProps};
use crate::chat::slash;
use crate::computers::{Computers, names};
use crate::desk::Desk;
use crate::known::{Choice, Known, OpenChat, Opening, Room};
use crate::side::worktree::name;
use crate::story::{Became, Key, Line, Says};
use crate::way::Computer;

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

#[derive(Clone, Default)]
struct Menus {
  accounts: Option<Handle>,
  modes: Option<Handle>,
}

fn menus(chat: &OpenChat) -> Signal<Menus> {
  chat.own(Key::Entry(0))
}

pub fn open_modes(chat: &OpenChat) {
  let modes = menus(chat).with_untracked(|menus| menus.modes.clone());
  modes.iter().for_each(Handle::open);
}

pub fn open_accounts(chat: &OpenChat) {
  let accounts = menus(chat).with_untracked(|menus| menus.accounts.clone());
  accounts.iter().for_each(Handle::open);
}

struct OfChat {
  desk: Desk,
  computers: Computers,
  computers_menu: Handle,
  chat: OpenChat,
  project_menu: Handle,
  places_menu: Handle,
  account_menu: Handle,
  mode_menu: Handle,
  servers_menu: Handle,
  project: Memo<Option<String>>,
  works: Signal<Option<Works>>,
  account: Memo<Option<Account>>,
  mode: Memo<Mode>,
  tools_on: Memo<usize>,
  short: Signal<Option<Room>>,
  plans_first: Signal<bool>,
  _closes: Effect,
  _asks: Effect,
}

impl Component for OfChat {
  type Props = UnderBoxProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, computers) = (Desk::of(ctx), Computers::of_window(ctx));
    let chat = ctx.props::<UnderBoxProps>().chat.clone();
    let menus = [(); 6].map(|()| Handle::new(ctx));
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
    // No memo either: what stands in the box is another draft while a message is edited.
    let plans_first = ctx.signal(false);
    ctx.on_effect({
      let (chat, plans_first) = (chat.clone(), plans_first.clone());
      move || set(&plans_first, slash::plans_first(&chat) || waits_for_a_plan(&chat))
    });
    let project = {
      let (projects, project, on) = (computers.projects().clone(), chat.project.clone(), desk.computer);
      ctx.memo(move || {
        let (projects, project) = (projects.get(), project.get());
        project.map(|folder| match projects.iter().find(|own| own.is_at(on, &folder)) {
          Some(project) => project.says(),
          None => name_of(&folder).to_owned(),
        })
      })
    };
    // No memo as well: until the runner has said more, a branch is reason enough for the choice.
    let works = ctx.signal(None);
    ctx.on_effect({
      let (known, chat, works) = (desk.known.clone(), chat.clone(), works.clone());
      move || set(&works, works_in(&known, &chat))
    });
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
      let (known, chat) = (desk.known.clone(), chat.clone());
      ctx.memo(move || {
        follow(&known, &chat);
        chat.mode()
      })
    };
    let tools_on = {
      let (known, chat) = (desk.known.clone(), chat.clone());
      ctx.memo(move || tools_on(&known, &chat))
    };
    let [
      project_menu,
      computers_menu,
      places_menu,
      account_menu,
      mode_menu,
      servers_menu,
    ] = menus;
    self::menus(&chat).set(Menus {
      accounts: Some(account_menu.clone()),
      modes: Some(mode_menu.clone()),
    });
    Self {
      desk,
      computers,
      computers_menu,
      chat,
      project_menu,
      places_menu,
      account_menu,
      mode_menu,
      servers_menu,
      project,
      works,
      account,
      mode,
      tools_on,
      short,
      plans_first,
      _closes: closes,
      _asks: asks,
    }
  }

  fn on_unmounted(&self) {
    let menus = menus(&self.chat);
    if menus.with_untracked(|menus| menus.modes.as_ref() == Some(&self.mode_menu)) {
      menus.set(Menus::default());
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = self.chat.clone();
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
    let has_choice = is_new && places(&self.computers, &self.desk, chat.project.get().as_deref()).len() > 1;
    let is_named = has_choice || self.desk.computer != Computer::THIS;
    let can_be_on_another = has_choice && can_be_elsewhere;
    let row = SettingsRow {
      computer: is_named.then(|| names::name(&Words::of(ctx), &self.desk).to_string()),
      computers_menu: can_be_on_another.then(|| self.computers_menu.clone()),
      id: "under-box".into(),
      project,
      project_menu: can_be_elsewhere.then(|| self.project_menu.clone()),
      works: self.works.get(),
      places_menu: can_be_elsewhere.then(|| self.places_menu.clone()),
      account_menu: account.is_some().then(|| self.account_menu.clone()),
      account_trouble: account.as_ref().and_then(|account| {
        let words = Words::of(ctx);
        let trouble = trouble_of(&words, &self.desk.known, &account.id);
        let trouble = trouble.or_else(|| Some(how_much(&words, &self.desk.clock, short.as_ref()?)));
        trouble.map(|trouble| trouble.to_string())
      }),
      account: account.map(|account| account.name),
      mode: self.mode.get(),
      plans_first: self.plans_first.get(),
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
    let places_menu = can_be_elsewhere.then(|| {
      let props = PlacesMenuProps {
        chat: chat.clone(),
        handle: self.places_menu.clone(),
      };
      ctx.mount_keyed::<PlacesMenu>("places-menu", props)
    });
    let project_menu = can_be_elsewhere.then(|| {
      let handle = self.project_menu.clone();
      ctx.mount_keyed::<ProjectMenu>("project-menu", ProjectMenuProps { chat, handle })
    });
    let computers_menu = can_be_on_another.then(|| {
      let handle = self.computers_menu.clone();
      let chat = self.chat.clone();
      ctx.mount_keyed::<ComputersMenu>("computers-menu", ComputersMenuProps { chat, handle })
    });
    Column::new()
      .inert(is_away)
      .opacity(if is_away { NOT_NOW } else { 1.0 })
      .child(row)
      .with_children(project_menu)
      .with_children(computers_menu)
      .with_children(places_menu)
      .child(ctx.mount_keyed::<AccountMenu>("account-menu", account_menu))
      .child(ctx.mount_keyed::<ModeMenu>("mode-menu", mode_menu))
      .child(ctx.mount_keyed::<ServersMenu>("servers-menu", servers_menu))
  }
}

fn works_in(known: &Known, chat: &OpenChat) -> Option<Works> {
  if chat.number.get().is_some() {
    let worktree = chat.worktree()?;
    return Some(match worktree.branch.is_empty() {
      true => Works::InNewWorktree,
      false => {
        let look = known.worktree(worktree.id).get();
        let branch = name(&worktree, look.as_deref());
        Works::InWorktree { branch }
      }
    });
  }
  match (chat.choice_of_place(known), chat.begins_in_worktree(known)) {
    (Choice::None, _) => None,
    (_, true) => Some(Works::InNewWorktree),
    (_, false) => Some(Works::InProject),
  }
}

fn waits_for_a_plan(chat: &OpenChat) -> bool {
  let works = chat.listed.with(|listed| {
    let now = listed.as_ref().map(|listed| listed.chat.now);
    now.is_some_and(|now| now != Now::Idle)
  });
  works && chat.lines.with(|lines| wants_a_plan(lines))
}

/// As the runner decides it. A turn can also begin without a message of yours, when one is tried again or an agent is woken.
fn wants_a_plan(lines: &[Arc<Line>]) -> bool {
  let mut is_an_earlier_turn = false;
  for line in lines.iter().rev() {
    match (&line.says, line.key) {
      (Says::Agent { .. }, Key::Entry(_)) => is_an_earlier_turn = true,
      (Says::ProposedPlan(plan), _) => match plan.became {
        Became::Approved => return false,
        // For the rest of that turn it still holds.
        Became::Dropped if is_an_earlier_turn => return false,
        _ => {}
      },
      // That is no turn, and no tool runs in it.
      (Says::Compacts(compacts), _) if compacts.end.is_none() && !compacts.in_turn => return false,
      (
        Says::You {
          command: Some(Command::Script { .. }),
          ..
        },
        _,
      ) => {}
      (
        Says::You {
          is_meanwhile: false,
          command,
          ..
        },
        _,
      ) => return *command == Some(Command::Plan),
      _ => {}
    }
  }
  false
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

fn tools_on(known: &Known, chat: &OpenChat) -> usize {
  let (settings, servers) = (known.settings().get(), known.servers().get());
  let switches = chat.switches();
  let is_on = |name: &str| settings.server(name).is_some_and(|server| server.is_on_in(&switches));
  let own = servers.iter().filter(|status| is_on(&status.name));
  let own = own.map(|status| match &status.state {
    ServerState::Ready { tools, .. } => tools.len(),
    _ => 0,
  });
  tools::on(&settings.general).count() + own.sum::<usize>()
}
