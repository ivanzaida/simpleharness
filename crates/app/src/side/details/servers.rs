use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::server::{self, ServerStatus};
use simpleharness_ui::details::{Server, ServerState, Servers};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::until;

use super::{CardProps, Kept, card_if_any};
use crate::desk::Desk;
use crate::known::{SignInTo, SigningIn};

pub struct ServersOfChat {
  desk: Desk,
  kept: Kept,
}

impl Component for ServersOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let kept = Kept::with(&ctx.props::<CardProps>().chat);
    Self { desk, kept }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (known, words) = (&self.desk.known, Words::of(ctx));
    let (all, signing_in) = (known.servers().get(), known.signing_in().get());
    let mut servers: Vec<(u8, Server)> = self.kept.helped.0.with(|helped| {
      let shown = all.iter().filter_map(|status| {
        let to = SignInTo::Server(status.name.clone());
        let signing_in = signing_in.iter().find(|signing_in| signing_in.to == to);
        let help = helped.get(&*status.name);
        let state = match help {
          Some(help) => help.state(&words, status, signing_in)?,
          None => state(&words, status, signing_in)?,
        };
        let name = status.name.as_str().into();
        Some((place(&state, help.is_some()), Server { name, state }))
      });
      shown.collect()
    });
    servers.sort_by_key(|(place, _)| *place);
    let servers: Arc<[Server]> = servers.into_iter().map(|(_, server)| server).collect();
    let card = (!servers.is_empty()).then(|| Servers {
      servers,
      is_open: self.kept.shows_all_servers.clone(),
      on_press: ctx.props::<CardProps>().on_press.clone(),
    });
    card_if_any(card)
  }
}

fn place(state: &ServerState, is_helped: bool) -> u8 {
  match state {
    ServerState::NeedsSignIn { .. } | ServerState::WaitsForBrowser => 0,
    ServerState::Failed { .. } => 1,
    // It stays where "Reconnect" was pressed until it works.
    ServerState::Connects if is_helped => 1,
    ServerState::Connects => 2,
    ServerState::Works => 3,
  }
}

fn state(words: &Words, status: &ServerStatus, signing_in: Option<&SigningIn>) -> Option<ServerState> {
  let refused = signing_in.map(|signing_in| signing_in.refused.as_ref());
  Some(match (&status.state, refused) {
    (server::ServerState::Off, _) => return None,
    (server::ServerState::Connecting, _) => ServerState::Connects,
    (server::ServerState::Ready { .. }, _) => ServerState::Works,
    (_, Some(None)) => ServerState::WaitsForBrowser,
    (server::ServerState::NeedsSignIn, refused) => ServerState::NeedsSignIn {
      why: refused.flatten().map(|refusal| words.told(&refusal.told)),
    },
    (server::ServerState::Failed { .. }, _) => ServerState::Failed { why: None },
  })
}

/// The answer can be here before the news of what it did, and that news can say what was there before.
const UNTIL_TOLD: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub struct HelpedServers(Signal<BTreeMap<Arc<str>, Help>>);

impl Default for HelpedServers {
  fn default() -> Self {
    Self(Signal::new(BTreeMap::new()))
  }
}

enum Help {
  Reconnects,
  Refused {
    refusal: Box<Refusal>,
    before: Option<ServerStatus>,
  },
  Given,
}

impl Help {
  /// Only after it was helped from here does a server that has failed say why. Else its page in the settings does.
  fn state(&self, words: &Words, status: &ServerStatus, signing_in: Option<&SigningIn>) -> Option<ServerState> {
    let state = state(words, status, signing_in)?;
    let server::ServerState::Failed { why, .. } = &status.state else {
      return Some(state);
    };
    if state == ServerState::WaitsForBrowser {
      return Some(state);
    }
    let why = match self {
      Self::Reconnects => return Some(ServerState::Connects),
      Self::Refused { refusal, before } if before.as_ref() == Some(status) => &refusal.told,
      Self::Refused { .. } | Self::Given => why,
    };
    Some(ServerState::Failed {
      why: Some(words.told(why)),
    })
  }
}

impl HelpedServers {
  fn is(&self, server: &Arc<str>, help: Help) {
    self.0.update(|helped| {
      helped.insert(server.clone(), help);
    });
  }

  pub fn signs_in(&self, desk: &Desk, server: &Arc<str>) {
    self.is(server, Help::Given);
    desk.known.sign_in(SignInTo::Server(server.to_string()));
  }

  pub fn reconnects(&self, desk: &Desk, server: Arc<str>) {
    self.is(&server, Help::Reconnects);
    let (known, clock, helped) = (desk.known.clone(), desk.clock.clone(), self.clone());
    let before = status(&known.servers().get_untracked(), &server);
    desk.spawn(async move {
      let help = match known.ask(Ask::Reconnect(server.to_string())).await {
        Ok(_) => {
          let of = server.clone();
          tokio::select! {
            () = until(known.servers(), move |now| status(now, &of) != before) => {}
            () = clock.after(UNTIL_TOLD) => {}
          }
          Help::Given
        }
        Err(refusal) => Help::Refused {
          refusal: Box::new(refusal),
          before,
        },
      };
      helped.is(&server, help);
    });
  }
}

fn status(all: &[ServerStatus], server: &str) -> Option<ServerStatus> {
  all.iter().find(|status| status.name == server).cloned()
}
