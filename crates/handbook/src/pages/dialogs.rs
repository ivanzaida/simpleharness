use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::controls::{field, input, main, quiet};
use simpleharness_ui::dialog::{WIDTH, buttons, choice, dialog, refused, says};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::rows::{card, row};
use simpleharness_ui::signals::set;

use crate::pages::Page;
use crate::show::{all, component, keeps};

pub const PAGE: Page = Page::of("dialogs", "Dialogs", draw);

const GONE: &str = "All that was said in it is gone for good. The files it changed stay as they are.";
const MODES: [(&str, &str, &str); 2] = [
  (
    "eye",
    "Workspace read",
    "Reads in the workspace. Asks before anything else.",
  ),
  (
    "pencil",
    "Workspace write",
    "Edits there too. Asks before anything else.",
  ),
];

fn draw(ctx: &mut Ctx) -> Element {
  let modes = |_: &mut Ctx, chosen: &Signal<&'static str>| {
    let modes = MODES.map(|(symbol, name, says)| {
      let chooses = chosen.clone();
      choice(name, symbol, name, says, chosen.get() == name, move || {
        set(&chooses, name);
      })
    });
    Column::new().with_children(modes).into()
  };
  all([
    component("dialog::dialog")
      .state("With a field", opens(ctx, "add-server", "Add server", ADD_SERVER))
      .state(
        "Asks before something is gone",
        opens(ctx, "delete-chat", "Delete chat", DELETE_CHAT),
      ),
    component("dialog::buttons").within(
      WIDTH,
      "The main one comes last",
      buttons([quiet("Cancel"), main("Add server")]),
    ),
    component("dialog::says").within(WIDTH, "At rest", says(GONE)),
    component("dialog::refused").within(
      WIDTH,
      "At rest",
      refused("Codex has an account Work already. Take another name, to tell them apart."),
    ),
    component("dialog::choice").within(WIDTH, "Not chosen, chosen", keeps("Workspace write", modes)),
  ])
}

fn opens(ctx: &mut Ctx, id: &'static str, label: &'static str, dialog: Own) -> Element {
  ctx.mount_keyed::<Opens>(id, Opening { id, label, dialog })
}

#[derive(Clone, PartialEq)]
struct Opening {
  id: &'static str,
  label: &'static str,
  dialog: Own,
}

struct Opens {
  dialogs: Dialogs<Own>,
}

impl Component for Opens {
  type Props = Opening;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opening { id, label, dialog } = ctx.props::<Opening>().clone();
    let dialogs = self.dialogs.clone();
    quiet(label).id(id).on_click(move |_| dialogs.open(dialog))
  }
}

const ADD_SERVER: Own = Own {
  name: "add server",
  draws: |ctx, opened| ctx.mount_keyed::<AddServer>(&opened.number().to_string(), opened),
};

struct AddServer {
  dialogs: Dialogs<Own>,
  name: Signal<String>,
}

impl Component for AddServer {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      name: Signal::new("Sentry".to_owned()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let close = {
      let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    opened.on_enter(close.clone());
    let cancel = close.clone();
    dialog(ctx, &opened, "Add server")
      .child(field("Name", input("Name", &self.name).id("server-name")))
      .footer(buttons([
        quiet("Cancel").id("cancel").on_click(move |_| cancel()),
        main("Add server").id("confirm").on_click(move |_| close()),
      ]))
  }
}

const DELETE_CHAT: Own = Own {
  name: "delete chat",
  draws: |ctx, opened| ctx.mount_keyed::<DeleteChat>(&opened.number().to_string(), opened),
};

struct DeleteChat {
  dialogs: Dialogs<Own>,
}

impl Component for DeleteChat {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let close = {
      let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    opened.on_enter(close.clone());
    let delete = close.clone();
    let chat = row("Speed up route search").detail("ferry-times").note("2h");
    dialog(ctx, &opened, "Delete this chat?")
      .child(card().child(chat))
      .child(says(GONE))
      .footer(buttons([
        quiet("Delete").id("delete").on_click(move |_| delete()),
        main("Cancel").id("cancel").on_click(move |_| close()),
      ]))
  }
}
