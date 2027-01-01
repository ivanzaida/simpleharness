pub mod import;
mod line;
mod remove;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::import::Importable;
use simpleharness_link::server::Server;
use simpleharness_link::tools::{self, BuiltIn};
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::imports::{IMPORT, left};
use simpleharness_ui::page::heading;
use simpleharness_ui::servers::{On, built_in_tools, card};
use simpleharness_ui::theme::Space;

use self::line::{ServerLine, ServerLineProps};
pub use self::remove::{RemoveServer, RemoveServerProps};
use crate::computers::{Computers, key_on, mount_on, names};
use crate::desk::Desk;
use crate::place::Dialog;
use crate::settings::lines::Lines;
use crate::settings::parts::Part;

const ALL: Dimension = Dimension::Pct(100.0);

pub struct ServersPage {
  computers: Computers,
}

impl Component for ServersPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      computers: Computers::of_window(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, desks) = (Words::of(ctx), self.computers.all());
    let is_alone = desks.len() == 1;
    let title = (!is_alone).then(|| heading(&words.t("servers.title"), &words.t("servers.note"), None));
    let parts: Vec<_> = desks
      .iter()
      .map(|desk| mount_on::<OfComputer>(ctx, "servers", desk, OfComputerProps { is_alone }))
      .collect();
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .with_children(title)
      .with_children(parts)
      .child(ctx.mount::<BuiltInTools>(()))
  }
}

#[derive(Clone, PartialEq)]
struct OfComputerProps {
  is_alone: bool,
}

struct OfComputer {
  desk: Desk,
  lines: Lines,
  part: Part,
}

impl Component for OfComputer {
  type Props = OfComputerProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Self {
      lines: Lines::provide(ctx),
      part: Part::of(ctx, &desk),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OfComputerProps { is_alone } = *ctx.props::<OfComputerProps>();
    let (words, id) = (Words::of(ctx), key_on(&self.desk, "add-server"));
    let (label, dialogs) = (words.t("servers.add"), self.desk.dialogs.clone());
    let adds = move || dialogs.open(Dialog::Server { server: None });
    let adds = self.desk.keys.presses().once(&id, adds);
    let add = if is_alone { main(&label) } else { quiet(&label) };
    let add = add
      .icon("plus")
      .id(id)
      .ref_element(self.lines.adds().clone())
      .on_click(adds);
    let servers = |ctx: &mut Ctx| ctx.mount_keyed::<ServersCard>("servers", ());
    if !is_alone {
      let waits = words.t("servers.shown_once_back");
      return self.part.section(ctx, &waits, Some(add), servers);
    }
    let title = heading(&words.t("servers.title"), &words.t("servers.note"), Some(add.into()));
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .child(title)
      .child(servers(ctx))
  }
}

struct BuiltInTools {
  computers: Computers,
}

impl Component for BuiltInTools {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      computers: Computers::of_window(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, desks) = (Words::of(ctx), self.computers.all());
    let on = |desk: &Desk| -> Vec<BuiltIn> {
      let settings = desk.known.settings();
      settings.with(|settings| tools::on(&settings.general).collect())
    };
    let here = on(&desks[0]);
    // All are read, whatever the first of them says, or the others would change unseen.
    let known = desks.iter().filter(|desk| desk.known.has_begun().get());
    let others: Vec<_> = known.filter(|desk| **desk != desks[0]).map(on).collect();
    let reach = match &*desks {
      [_] => On::TheOnlyOne,
      _ if others.iter().all(|other| *other == here) => On::Every,
      [first, ..] => On::One(names::name(&words, first)),
      [] => unreachable!("this computer is always there"),
    };
    built_in_tools(&words, &reach, &here)
  }
}

struct ServersCard {
  desk: Desk,
  names: Memo<Vec<Arc<str>>>,
  left: Signal<Arc<Importable>>,
  _leads_on: Effect,
}

impl Component for ServersCard {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    let as_listed = move || {
      let name = |server: &Server| server.name.clone();
      settings.with(|settings| settings.servers.iter().map(name).collect())
    };
    let leads_on = Lines::of(ctx).leads_on_after_removal(&desk, as_listed, |dialog| match dialog {
      Dialog::RemoveServer { server } => Some(server.clone()),
      _ => None,
    });
    let settings = desk.known.settings().clone();
    let names = ctx.memo(move || {
      let names = |server: &Server| server.name.as_str().into();
      settings.with(|settings| settings.servers.iter().map(names).collect())
    });
    let left = import::looks_what_is_left(ctx, &desk, names.clone());
    Self {
      desk,
      names,
      left,
      _leads_on: leads_on,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let servers = self.names.get().into_iter().map(|server| {
      let line = Element::component_keyed::<ServerLine>(server.clone(), ServerLineProps { server: server.clone() });
      (server, line)
    });
    let (found, id) = (self.left.get(), key_on(&self.desk, IMPORT));
    let imports = {
      let (dialogs, found) = (self.desk.dialogs.clone(), found.clone());
      let opens = move || dialogs.open(Dialog::ImportServers { found: found.clone() });
      self.desk.keys.presses().once(&id, opens)
    };
    let words = Words::of(ctx);
    card(&words, servers, left(&words, &id, &found, imports))
  }
}
