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
use simpleharness_ui::controls::main;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::imports::{IMPORT, left};
use simpleharness_ui::page::heading;
use simpleharness_ui::servers::{built_in_tools, card};
use simpleharness_ui::theme::Space;

use self::line::{ServerLine, ServerLineProps};
pub use self::remove::{RemoveServer, RemoveServerProps};
use crate::desk::Desk;
use crate::place::Dialog;
use crate::settings::lines::Lines;

const ALL: Dimension = Dimension::Pct(100.0);

pub struct ServersPage {
  desk: Desk,
  lines: Lines,
}

impl Component for ServersPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      lines: Lines::provide(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let add = {
      let (dialogs, presses) = (self.desk.dialogs.clone(), self.desk.keys.presses());
      main(&words.t("servers.add"))
        .icon("plus")
        .id("add-server")
        .ref_element(self.lines.adds().clone())
        .on_click(presses.once("add-server", move || dialogs.open(Dialog::Server { server: None })))
    };
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .child(heading(
        &words.t("servers.title"),
        &words.t("servers.note"),
        Some(add.into()),
      ))
      .child(ctx.mount::<ServersCard>(()))
      .child(ctx.mount::<BuiltInTools>(()))
  }
}

struct BuiltInTools {
  tools: Memo<Vec<BuiltIn>>,
}

impl Component for BuiltInTools {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let settings = Desk::of(ctx).known.settings().clone();
    Self {
      tools: ctx.memo(move || settings.with(|settings| tools::on(&settings.general).collect())),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    built_in_tools(&Words::of(ctx), &self.tools.get())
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
    let found = self.left.get();
    let imports = {
      let (dialogs, found) = (self.desk.dialogs.clone(), found.clone());
      let opens = move || dialogs.open(Dialog::ImportServers { found: found.clone() });
      self.desk.keys.presses().once(IMPORT, opens)
    };
    let words = Words::of(ctx);
    card(&words, servers, left(&words, &found, imports))
  }
}
