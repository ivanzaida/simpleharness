use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use lurq::ui::MenuItem;
use simpleharness_link::devices::Line;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, item, menu};

use crate::computers::{Computers, names};
use crate::desk::Desk;
use crate::place::Dialog;
use crate::way::Computer;

const WIDTH: f32 = 188.0;

/// With one computer alone the button itself asks for the folder.
#[derive(Clone)]
pub struct WhereToAdd {
  pub id: &'static str,
  pub handle: Handle,
  /// Made once, in `create`.
  pub adds: Arc<dyn Fn(&Desk) + Send + Sync>,
}

impl PartialEq for WhereToAdd {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id && self.handle == other.handle && Arc::ptr_eq(&self.adds, &other.adds)
  }
}

impl From<WhereToAdd> for Element {
  fn from(place: WhereToAdd) -> Self {
    Self::component_keyed::<WhereMenu>(place.id, place)
  }
}

struct WhereMenu(Computers);

impl Component for WhereMenu {
  type Props = WhereToAdd;

  fn create(ctx: &mut Ctx) -> Self {
    Self(Computers::of_window(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let WhereToAdd { id, handle, adds } = ctx.props::<WhereToAdd>().clone();
    let menu = menu(&handle).id(id).width(WIDTH).grows();
    if !handle.is_open() {
      return menu;
    }
    let words = Words::of(ctx);
    let here = self.0.here();
    let stands = here.devices.as_ref().and_then(|devices| devices.stands().get());
    let relay = stands.as_ref().and_then(|stands| stands.relay.as_ref());
    let is_connected = relay.is_some_and(|relay| relay.line == Line::Connected);
    let dialogs = here.dialogs.clone();
    menu.lines(folders_on(&words, &self.0, &adds)).separator().item(
      item(&words.t("devices.add.button"))
        .id("folder-on-new-device")
        .icon("plus")
        .disabled(!is_connected)
        .on_select(move || dialogs.open(Dialog::AddDevice)),
    )
  }
}

pub(crate) fn folders_on(
  words: &Words,
  computers: &Computers,
  adds: &Arc<dyn Fn(&Desk) + Send + Sync>,
) -> Vec<MenuItem> {
  let lines = computers.all().into_iter().map(|desk| {
    let says = match desk.computer {
      Computer::THIS if names::IS_A_MAC => words.t("computers.folder_on_this_mac"),
      Computer::THIS => words.t("computers.folder_on_this_pc"),
      _ => words.t_args("computers.folder_on", [("computer", names::name(words, &desk))]),
    };
    let (is_away, adds) = (desk.known.is_away(), adds.clone());
    item(&says)
      .id(format!("folder-on-{}", desk.computer.0))
      .icon(if is_away { "monitor-off" } else { "monitor" })
      .disabled(is_away)
      .on_select(move || adds(&desk))
  });
  lines.collect()
}
