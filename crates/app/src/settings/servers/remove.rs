use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::server::{Server, ServerPlace, ServerState, Value};
use simpleharness_link::settings::Change;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::rows::{Entry, badge, card, row};
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::in_one_line;
use url::{Position, Url};

use crate::command_line;
use crate::computers::names;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Known, SignInTo};
use crate::place::Opened;
use crate::settings::choice::{ask_and_wait, refused};

#[derive(Clone, PartialEq)]
struct Going {
  place: String,
  tools: Option<usize>,
  has_sign_in: bool,
  locked: usize,
}

impl Going {
  fn of(known: &Known, name: &str) -> Option<Self> {
    // All are read before anything is decided: a memo follows only what its first run has read.
    let (settings, servers) = (known.settings().get(), known.servers().get());
    let server = settings.server(name)?;
    let status = servers.iter().find(|status| status.name == name);
    let tools = match status.map(|status| &status.state) {
      Some(ServerState::Ready { tools, .. }) if server.on => Some(tools.len()),
      _ => None,
    };
    let sign_in = sign_in_of(server);
    let mut others = settings.servers.iter().filter(|other| other.name != name);
    Some(Self {
      place: match &server.place.covered() {
        ServerPlace::Web { url, .. } => url[Position::BeforeHost..Position::AfterPort].to_owned(),
        ServerPlace::Program { command, arguments, .. } => command_line::written(command, arguments),
      },
      tools,
      has_sign_in: status.is_some_and(|status| status.signed_in) && !others.any(|other| sign_in_of(other) == sign_in),
      locked: locked(server),
    })
  }

  fn row(&self, name: &str, words: &Words) -> Entry {
    let name = in_one_line(name);
    let row = row(&name).leading(badge(&name)).detail(in_one_line(&self.place));
    match self.tools {
      Some(tools) => row.note(&*words.t_count("servers.tools", tools)),
      None => row,
    }
  }

  fn what_goes(&self, words: &Words) -> Arc<str> {
    match (self.has_sign_in, self.locked) {
      (false, 0) => words.t("servers.remove.tools_go"),
      (true, 0) => words.t("servers.remove.sign_in_goes"),
      (false, locked) => words.t_count("servers.remove.values_go", locked),
      (true, locked) => words.t_count("servers.remove.all_goes", locked),
    }
  }
}

/// The runner keeps a sign-in as long as another server with the same address and client is left.
fn sign_in_of(server: &Server) -> Option<(&Url, Option<&str>)> {
  match &server.place {
    ServerPlace::Web { url, client, .. } => Some((url, client.as_ref().map(|client| &*client.id))),
    ServerPlace::Program { .. } => None,
  }
}

fn locked(server: &Server) -> usize {
  let (fields, client) = match &server.place {
    ServerPlace::Web { headers, client, .. } => (headers, client.as_ref()),
    ServerPlace::Program { environment, .. } => (environment, None),
  };
  let is_locked = |value: &Value| matches!(value, Value::Locked(_));
  let fields = fields.iter().filter(|field| is_locked(&field.value)).count();
  fields + server.place.marked().len() + usize::from(client.is_some_and(|client| client.secret.is_some()))
}

#[derive(Clone, PartialEq)]
pub struct RemoveServerProps {
  pub opened: Opened,
  pub server: String,
}

pub struct RemoveServer {
  desk: Desk,
  going: Memo<Option<Going>>,
  removes: Errand,
}

impl Component for RemoveServer {
  type Props = RemoveServerProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let RemoveServerProps { opened, server } = ctx.props::<RemoveServerProps>().clone();
    let known = desk.known.clone();
    let going = ctx.memo(move || Going::of(&known, &server));
    let (left, dialogs) = (going.clone(), desk.dialogs.clone());
    ctx.on_effect(move || {
      // Another window can remove it too.
      if left.with(Option::is_none) {
        dialogs.close(&opened);
      }
    });
    Self {
      desk,
      going,
      removes: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RemoveServerProps { opened, server } = ctx.props::<RemoveServerProps>().clone();
    let words = Words::of(ctx);
    let title = names::title(
      &words,
      &self.desk,
      "servers.remove.title",
      "computers.dialogs.remove_server",
    );
    let (is_busy, refusal) = (self.removes.is_busy(), self.removes.refused());
    let going = self.going.get();
    let shown = going.as_ref().map(|going| card().child(going.row(&server, &words)));
    let what_goes = going.as_ref().map(|going| says(&going.what_goes(&words)));
    let presses = self.desk.keys.presses();
    let remove = quiet(&words.t("common.remove"))
      .id("remove")
      .loading(is_busy)
      .on_click(presses.once("remove", self.removes(&server, &opened)));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      main(&words.t("common.cancel"))
        .id("cancel")
        .disabled(is_busy)
        .on_click(presses.once("cancel", move || dialogs.close(&opened)))
    };
    question(ctx, &opened, &title)
      .id("remove-server")
      .child(
        come_and_go("body")
          .gap(Space::Lg)
          .row_if("shown", shown)
          .row_if("what-goes", what_goes)
          .row_if("refused", refused(&words, refusal)),
      )
      .footer(buttons([remove, cancel]))
  }
}

impl RemoveServer {
  fn removes(&self, server: &str, opened: &Opened) -> impl Fn() + Send + Sync + use<> {
    let (desk, removes) = (self.desk.clone(), self.removes.clone());
    let (server, opened) = (server.to_owned(), opened.clone());
    move || {
      let (own, to) = (desk.clone(), SignInTo::Server(server.clone()));
      let (opened, server) = (opened.clone(), server.clone());
      let (known, clock) = (desk.known.clone(), desk.clock.clone());
      let removed = async move {
        let change = Change::RemoveServer(server.clone());
        ask_and_wait(&known, &clock, change, move |settings| {
          settings.server(&server).is_none()
        })
        .await
      };
      removes.run(&desk, removed, move |()| {
        // Else the next server of this name would begin with what went wrong with this one's sign-in.
        own.known.cancel(&to);
        own.dialogs.close(&opened);
      });
    }
  }
}
