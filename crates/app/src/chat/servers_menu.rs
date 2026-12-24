use std::collections::{BTreeMap, BTreeSet};
use std::iter::once;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::MenuEntry;
use simpleharness_link::messages::Ask;
use simpleharness_link::server::{Server, ServerState, ServerStatus};
use simpleharness_link::settings::{Change, Settings};
use simpleharness_link::tools::BUILT_IN;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::tipped;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, item, trouble};
use simpleharness_ui::rows::{badge, row};
use simpleharness_ui::signals::until;
use simpleharness_ui::under_box::{Opens, ring, servers_menu};

use crate::chat::after_choice::AfterChoice;
use crate::desk::Desk;
use crate::known::{Choosing, Known, OpenChat, SignInTo};
use crate::place::{Page, Place};

const UNTIL_TOLD: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq)]
pub struct ServersMenuProps {
  pub chat: OpenChat,
  pub handle: Handle,
  pub opens: Opens,
}

type Turned = Signal<BTreeMap<String, bool>>;
type Reconnecting = Signal<BTreeSet<String>>;

pub struct ServersMenu {
  desk: Desk,
  turned: Turned,
  reconnecting: Reconnecting,
  after_choice: AfterChoice,
}

impl Component for ServersMenu {
  type Props = ServersMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ServersMenuProps { chat, handle, .. } = ctx.props::<ServersMenuProps>();
    Self {
      after_choice: AfterChoice::new(&desk, chat, handle),
      desk,
      turned: Signal::new(BTreeMap::new()),
      reconnecting: Signal::new(BTreeSet::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ServersMenuProps { chat, handle, opens } = ctx.props::<ServersMenuProps>().clone();
    let menu = servers_menu(&handle, opens).id("servers-menu");
    if !handle.is_open() {
      return menu;
    }
    let words = Words::of(ctx);
    let built_in = row(&words.t("under_box.built_in_tools"))
      .id("built-in-tools")
      .symbol("wrench")
      .detail(words.number(BUILT_IN.len()))
      .note(&*words.t("under_box.always_on"));
    let settings = self.desk.known.settings().get();
    let lines: Vec<MenuEntry> = settings
      .servers
      .iter()
      .flat_map(|server| self.lines(ctx, &chat, server))
      .collect();
    let places = self.desk.places.clone();
    let control = self.desk.keys.presses().control("manage-servers");
    let manage = item(&words.t("under_box.manage_servers"))
      .id("manage-servers")
      .icon("settings-2")
      .opens()
      .on_select(move || {
        if control.hears() {
          places.go(Place::Settings(Page::Servers));
        }
      });
    let menu = menu.child(built_in);
    let menu = match lines.is_empty() {
      true => menu,
      false => menu.lines(lines),
    };
    menu.separator().item(manage)
  }
}

impl ServersMenu {
  fn lines(&self, ctx: &mut Ctx, chat: &OpenChat, server: &Server) -> Vec<MenuEntry> {
    let is_on = self.turned.with(|turned| turned.get(&server.name).copied());
    let is_on = is_on.unwrap_or(server.on);
    let name = written_out(&server.name);
    let id = format!("switch-server-{}", server.name);
    let turns = {
      let (desk, turned, chat, server) = (
        self.desk.clone(),
        self.turned.clone(),
        chat.clone(),
        server.name.clone(),
      );
      let control = desk.keys.presses().control(&id);
      let then = self.after_choice.chosen();
      move || {
        if control.hears() {
          turn(&desk, &turned, &chat, &server, !is_on);
          then();
        }
      }
    };
    let line = item(&name)
      .id(&*id)
      .key(server.name.as_str())
      .leading(badge(&name))
      .switch(is_on)
      .on_select(turns);
    if !is_on {
      return vec![line.into()];
    }
    let (words, known) = (Words::of(ctx), self.desk.known.clone());
    let helps = |what: &str, does: fn(&Known, SignInTo)| {
      let (desk, to) = (self.desk.clone(), SignInTo::Server(server.name.clone()));
      let control = desk.keys.presses().control(&format!("{what}-{id}"));
      move || {
        if control.hears() {
          does(&desk.known, to.clone());
        }
      }
    };
    let to = SignInTo::Server(server.name.clone());
    let signing_in = known.sign_in_of(&to);
    if signing_in
      .as_ref()
      .is_some_and(|signing_in| signing_in.refused.is_none())
    {
      let ring = tipped(&words.t("common.waiting_for_browser"), ring());
      let cancel = words.t("common.cancel");
      let cancels = helps("cancel", |known, to| known.cancel(&to));
      let line = line.leading(ring).helps(&cancel, cancels).quiet();
      return vec![line.into()];
    }
    if self.reconnecting.with(|now| now.contains(&server.name)) {
      return vec![line.leading(ring()).turned_only_at_its_switch().into()];
    }
    let servers = known.servers().get();
    let status = servers.iter().find(|status| status.name == server.name);
    match status.map(|status| &status.state) {
      Some(ServerState::Ready { tools, .. }) => {
        vec![line.beside(&format!("· {}", words.number(tools.len()))).into()]
      }
      Some(ServerState::Failed { why, .. }) => {
        let (desk, reconnecting) = (self.desk.clone(), self.reconnecting.clone());
        let (chat, server) = (chat.clone(), server.name.clone());
        let control = desk.keys.presses().control(&format!("reconnect-{id}"));
        let reconnects = move || {
          if control.hears() {
            reconnect(&desk, &reconnecting, &chat, &server);
          }
        };
        let line = line.helps(&words.t("common.reconnect"), reconnects);
        vec![line.why(&words.told(why)).into()]
      }
      Some(ServerState::NeedsSignIn) => {
        let sign_in = words.t("common.sign_in");
        let line = line.helps(&sign_in, helps("sign-in", |known, to| known.sign_in(to)));
        let refused = signing_in.and_then(|signing_in| signing_in.refused);
        let refused = refused.map(|refusal| MenuEntry::Element(trouble(&words.told(&refusal.told))));
        once(line.into()).chain(refused).collect()
      }
      Some(ServerState::Off | ServerState::Connecting) | None => vec![line.leading(ring()).into()],
    }
  }
}

fn reconnect(desk: &Desk, reconnecting: &Reconnecting, chat: &OpenChat, server: &str) {
  if reconnecting.with_untracked(|now| now.contains(server)) {
    return;
  }
  reconnecting.update(|now| {
    now.insert(server.to_owned());
  });
  let (known, clock, runtime) = (desk.known.clone(), desk.clock.clone(), desk.runtime().clone());
  let (reconnecting, chat, server) = (reconnecting.clone(), chat.clone(), server.to_owned());
  let before = known.servers().with_untracked(|all| status(all, &server));
  desk.spawn(async move {
    let taken = known.ask(Ask::Reconnect(server.clone())).await.map(|_| ());
    let is_taken = taken.is_ok();
    chat.chose(Choosing::Server, taken);
    // A server may take long, and a window that is closed would wait for what the desk was given.
    runtime.spawn(async move {
      if is_taken {
        let own = server.clone();
        tokio::select! {
          () = until(known.servers(), move |now| status(now, &own) != before) => {}
          () = clock.after(UNTIL_TOLD) => {}
        }
        let own = server.clone();
        until(known.servers(), move |now| !connects(now, &own)).await;
      }
      reconnecting.update(|now| {
        now.remove(&server);
      });
    });
  });
}

fn connects(all: &[ServerStatus], server: &str) -> bool {
  status(all, server).is_some_and(|status| status.state == ServerState::Connecting)
}

fn status(all: &[ServerStatus], server: &str) -> Option<ServerStatus> {
  all.iter().find(|status| status.name == server).cloned()
}

fn turn(desk: &Desk, turned: &Turned, chat: &OpenChat, server: &str, on: bool) {
  if turned.with_untracked(|turned| turned.contains_key(server)) {
    return;
  }
  turned.update(|turned| {
    turned.insert(server.to_owned(), on);
  });
  let (known, clock) = (desk.known.clone(), desk.clock.clone());
  let (turned, chat, server) = (turned.clone(), chat.clone(), server.to_owned());
  desk.spawn(async move {
    let change = Change::SwitchServer {
      server: server.clone(),
      on,
    };
    let taken = known.ask(Ask::Change(change)).await.map(|_| ());
    chat.chose(Choosing::Server, taken.clone());
    if taken.is_ok() {
      // The news of it can come after the answer.
      let own = server.clone();
      let is_so = move |settings: &Arc<Settings>| settings.server(&own).is_none_or(|own| own.on == on);
      tokio::select! {
        () = until(known.settings(), is_so) => {}
        () = clock.after(UNTIL_TOLD) => {}
      }
    }
    turned.update(|turned| {
      turned.remove(&server);
    });
  });
}
