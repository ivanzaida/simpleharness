use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo};
use lurq::node::Element;
use simpleharness_link::messages::Ask;
use simpleharness_link::server::{ServerPlace, ServerState};
use simpleharness_link::settings::Change;
use simpleharness_link::told::Told;
use simpleharness_ui::accounts::Said;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::servers::{Press, ServerDetails, ServerRow};

use crate::command_line;
use crate::computers::key_on;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Known, SignInTo, SigningIn};
use crate::place::Dialog;
use crate::settings::lines::Lines;

#[derive(Clone, PartialEq)]
struct Stands {
  place: String,
  is_on: bool,
  is_signed_in: bool,
  now: Now,
}

#[derive(Clone, PartialEq)]
enum Now {
  Off,
  Connecting { after: Option<Failure> },
  Ready { tools: Arc<[String]>, left_out: Vec<Told> },
  SignedOut { why: Option<Told> },
  SignsIn,
  Failed { failure: Failure, again: bool },
}

#[derive(Clone, PartialEq)]
struct Failure {
  why: Told,
  printed: Arc<str>,
}

impl Stands {
  fn of(known: &Known, name: &str) -> Option<Self> {
    // All are read before anything is decided: a memo follows only what its first run has read.
    let (settings, servers) = (known.settings().get(), known.servers().get());
    let signing_in = known.sign_in_of(&SignInTo::Server(name.to_owned()));
    let server = settings.server(name)?;
    let status = servers.iter().find(|status| status.name == name);
    Some(Self {
      place: match &server.place.covered() {
        ServerPlace::Web { url, .. } => url.to_string(),
        ServerPlace::Program { command, arguments, .. } => command_line::written(command, arguments),
      },
      is_on: server.on,
      is_signed_in: status.is_some_and(|status| status.signed_in),
      now: Now::of(server.on, status.map(|status| &status.state), signing_in),
    })
  }

  fn keeps_why_it_failed(mut self, before: &Self) -> Self {
    if let Now::Connecting { after } = &mut self.now {
      *after = before.now.failure().cloned();
    }
    self
  }
}

impl Now {
  /// The settings and the state come one after the other, so a server that was just switched on can still be off here.
  fn of(is_on: bool, state: Option<&ServerState>, signing_in: Option<SigningIn>) -> Self {
    if signing_in.as_ref().is_some_and(|own| own.refused.is_none()) {
      return Self::SignsIn;
    }
    if !is_on {
      return Self::Off;
    }
    match state {
      None | Some(ServerState::Off | ServerState::Connecting) => Self::Connecting { after: None },
      Some(ServerState::Ready { tools, left_out }) => Self::Ready {
        tools: tools.iter().map(|tool| tool.name.clone()).collect(),
        left_out: left_out.clone(),
      },
      Some(ServerState::NeedsSignIn) => Self::SignedOut {
        why: signing_in.and_then(|own| own.refused).map(|refusal| refusal.told),
      },
      Some(ServerState::Failed { why, output, again }) => Self::Failed {
        failure: Failure {
          why: why.clone(),
          printed: output.as_str().into(),
        },
        again: *again,
      },
    }
  }

  fn failure(&self) -> Option<&Failure> {
    match self {
      Self::Failed { failure, .. } => Some(failure),
      Self::Connecting { after } => after.as_ref(),
      Self::Off | Self::Ready { .. } | Self::SignedOut { .. } | Self::SignsIn => None,
    }
  }

  fn said(&self, words: &Words) -> Option<Said> {
    match self {
      Self::Off => None,
      Self::Connecting { .. } => Some(Said::waits(&*words.t("servers.connecting"))),
      Self::Ready { tools, .. } => Some(Said::quiet(&*words.t_count("servers.tools", tools.len()))),
      Self::SignedOut { .. } => Some(Said::trouble(&*words.t("servers.not_signed_in"))),
      Self::SignsIn => Some(Said::waits(&*words.t("common.waiting_for_browser"))),
      Self::Failed { .. } => Some(Said::trouble(&*words.t("servers.not_connected"))),
    }
  }

  fn helps(&self) -> Option<Press> {
    match self {
      Self::Off | Self::Connecting { .. } | Self::Ready { .. } => None,
      Self::SignedOut { .. } => Some(Press::SignIn),
      Self::SignsIn => Some(Press::Cancel),
      Self::Failed { .. } => Some(Press::Reconnect),
    }
  }

  fn details(self, words: &Words) -> ServerDetails {
    let nothing = ServerDetails::default();
    match self {
      Self::Off | Self::Connecting { after: None } | Self::SignsIn => nothing,
      Self::Connecting {
        after: Some(Failure { why, printed }),
      } => ServerDetails {
        trouble: Some(words.told(&why).to_string()),
        printed,
        ..nothing
      },
      Self::Ready { tools, left_out } => ServerDetails {
        tools,
        left_out: (!left_out.is_empty()).then(|| {
          let sentences: Vec<_> = left_out.iter().map(|told| words.told(told)).collect();
          sentences.join(" ")
        }),
        ..nothing
      },
      Self::SignedOut { why } => ServerDetails {
        trouble: why.map(|told| words.told(&told).to_string()),
        ..nothing
      },
      Self::Failed {
        failure: Failure { why, printed },
        again,
      } => {
        let why = words.told(&why);
        let why = match again {
          true => words.t_args("servers.tried_again", [("why", why)]),
          false => words.t_args("servers.waits", [("why", why)]),
        };
        ServerDetails {
          trouble: Some(why.to_string()),
          printed,
          ..nothing
        }
      }
    }
  }
}

/// Not one for all: while a server takes its time to forget a sign-in it can still be switched off.
#[derive(Clone, Default)]
struct Errands {
  turns: Errand,
  reconnects: Errand,
  signs_out: Errand,
}

impl Errands {
  fn busy(&self) -> Option<Press> {
    let busy = [(&self.reconnects, Press::Reconnect), (&self.signs_out, Press::SignOut)];
    busy
      .into_iter()
      .find_map(|(errand, press)| errand.is_busy().then_some(press))
  }

  fn all(&self) -> [&Errand; 3] {
    [&self.turns, &self.reconnects, &self.signs_out]
  }

  fn refused(&self) -> Option<Told> {
    let mut refused = self.all().into_iter().filter_map(Errand::refused);
    refused.next().map(|refusal| refusal.told)
  }

  fn press(&self, desk: &Desk, server: &str, press: Press) {
    self.all().into_iter().for_each(Errand::forget);
    let server = server.to_owned();
    match press {
      Press::Switch(on) => {
        let turn = Change::SwitchServer { server, on };
        self.turns.ask(desk, Ask::Change(turn), drop);
      }
      Press::Reconnect => self.reconnects.ask(desk, Ask::Reconnect(server), drop),
      Press::SignOut => {
        // Else the row says that a sign-in under way was cancelled, or still asks to sign out as the last one did.
        desk.known.cancel(&SignInTo::Server(server.clone()));
        self.signs_out.ask(desk, Ask::SignOutOfServer(server), drop);
      }
      Press::SignIn => desk.known.sign_in(SignInTo::Server(server)),
      Press::Cancel => desk.known.cancel(&SignInTo::Server(server)),
      Press::Edit => desk.dialogs.open(Dialog::Server { server: Some(server) }),
      Press::Remove => desk.dialogs.open(Dialog::RemoveServer { server }),
    }
  }
}

/// The name is its key as well, so one that is renamed is another line.
#[derive(Clone, PartialEq)]
pub struct ServerLineProps {
  pub server: Arc<str>,
}

pub struct ServerLine {
  id: Arc<str>,
  stands: Memo<Option<Stands>>,
  errands: Errands,
  row: ElementRef,
  removes: ElementRef,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for ServerLine {
  type Props = ServerLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, server) = (Desk::of(ctx), ctx.props::<ServerLineProps>().server.clone());
    let errands = Errands::default();
    let stands = {
      let (known, server) = (desk.known.clone(), server.clone());
      let last: Mutex<Option<Stands>> = Mutex::default();
      ctx.memo(move || {
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        let stands = Stands::of(&known, &server);
        *last = match (stands, &*last) {
          (Some(stands), Some(before)) => Some(stands.keeps_why_it_failed(before)),
          (stands, _) => stands,
        };
        last.clone()
      })
    };
    let (row, removes) = (ElementRef::new(), ElementRef::new());
    Lines::of(ctx).are_led_to(&server, [removes.clone(), row.clone()]);
    Self {
      // The runner takes no two names that differ in capitals alone.
      id: key_on(&desk, &format!("server-{}", server.to_lowercase())).into(),
      stands,
      errands: errands.clone(),
      row,
      removes,
      on_press: Arc::new(move |press| errands.press(&desk, &server, press)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let server = &ctx.props::<ServerLineProps>().server;
    let (name, words) = (server.to_string(), Words::of(ctx));
    let Some(stands) = self.stands.get() else {
      return Element::from(Column::new());
    };
    let Stands {
      place,
      is_on,
      is_signed_in,
      now,
    } = stands;
    let (said, helps) = (now.said(&words), now.helps());
    let row = ServerRow {
      id: self.id.clone(),
      name,
      place,
      said,
      helps,
      is_on,
      begins_open: false,
      details: ServerDetails {
        can_reconnect: is_on && helps != Some(Press::Reconnect),
        can_sign_out: is_signed_in,
        ..now.details(&words)
      },
      busy: self.errands.busy(),
      refused: self.errands.refused().map(|told| words.told(&told).to_string()),
      row: self.row.clone(),
      removes: self.removes.clone(),
      on_press: self.on_press.clone(),
    };
    row.into()
  }
}
