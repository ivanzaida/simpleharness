mod line;
mod remove;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::server::Server;
use simpleharness_ui::controls::main;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::heading;
use simpleharness_ui::servers::{built_in_tools, card};
use simpleharness_ui::theme::Space;

use self::line::{ServerLine, ServerLineProps};
pub use self::remove::{RemoveServer, RemoveServerProps};
use crate::desk::Desk;
use crate::place::Dialog;

const ALL: Dimension = Dimension::Pct(100.0);

pub struct ServersPage {
  desk: Desk,
}

impl Component for ServersPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let add = {
      let (dialogs, presses) = (self.desk.dialogs.clone(), self.desk.keys.presses());
      main(&words.t("servers.add"))
        .icon("plus")
        .id("add-server")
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
      .child(built_in_tools(&words))
  }
}

struct ServersCard {
  names: Memo<Vec<Arc<str>>>,
}

impl Component for ServersCard {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let settings = Desk::of(ctx).known.settings().clone();
    let names = ctx.memo(move || {
      let names = |server: &Server| server.name.as_str().into();
      settings.with(|settings| settings.servers.iter().map(names).collect())
    });
    Self { names }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let servers = self.names.get().into_iter().map(|server| {
      let line = Element::component_keyed::<ServerLine>(server.clone(), ServerLineProps { server: server.clone() });
      (server, line)
    });
    card(&Words::of(ctx), servers)
  }
}
