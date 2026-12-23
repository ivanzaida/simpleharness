use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::{Menu, MenuItem, MenuKeys};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::menu::{Handle, WIDTH, choice, item, menu, note, search, trouble};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("menus", "Menus", draw);

const MODES: [(&str, &str, &str); 3] = [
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
  (
    "chevrons-right",
    "Autopilot",
    "Never asks, not even outside the workspace. Commands aren’t sandboxed.",
  ),
];

fn draw(ctx: &mut Ctx) -> Element {
  let models = "This API doesn’t list its models. Type a name as its provider writes it.";
  all([
    component("menu::menu").state(
      "Opens at its button",
      opens(ctx, "chat-menu", "More", |menu, _| {
        menu.item(item("Rename")).separator().item(item("Delete"))
      }),
    ),
    component("menu::item")
      .state(
        "With a key",
        opens(ctx, "allow-menu", "Allow", |menu, _| {
          menu
            .item(item("Allow once").shortcut("Ctrl+Enter"))
            .item(item("Allow this command in this chat"))
        }),
      )
      .state(
        "One that cannot be chosen now says why",
        opens(ctx, "working-menu", "Of a chat at work", |menu, _| {
          menu
            .item(item("Rename"))
            .item(item("Archive").unavailable("still working").detail("still working"))
            .separator()
            .item(item("Delete"))
        }),
      )
      .state(
        "With symbols",
        opens(ctx, "project-menu", "ferry-times", |menu, project| {
          menu
            .item(chooses("ferry-times", project, item("ferry-times").icon("folder")))
            .item(chooses("photo-sorter", project, item("photo-sorter").icon("folder")))
            .item(chooses("notes-site", project, item("notes-site").icon("folder")))
            .separator()
            .item(item("Add project").icon("plus"))
        }),
      )
      .state(
        "With a tick and a detail",
        opens(ctx, "account-menu", "Personal", |menu, account| {
          menu
            .item(chooses("Personal", account, item("Personal").detail("back at 16:00")))
            .item(chooses("Work", account, item("Work")))
            .separator()
            .item(item("Manage accounts"))
        }),
      ),
    component("menu::choice").state(
      "Says what it means",
      opens(ctx, "mode-menu", "Workspace write", |menu, mode| {
        MODES.into_iter().fold(menu, |menu, (symbol, name, says)| {
          menu.item(chooses(name, mode, choice(symbol, name, says)))
        })
      }),
    ),
    component("menu::search").state("Keeps the focus while it is open", ctx.mount::<Models>(())),
    component("menu::note")
      .on(Shade::Raised)
      .within(WIDTH, "Something to know", note(models)),
    component("menu::trouble").on(Shade::Raised).within(
      WIDTH,
      "Something that needs you",
      trouble("Reached its limit, back at 16:00"),
    ),
  ])
}

type Fills = fn(Menu, &Signal<&'static str>) -> Menu;

/// `fills` is also given what the button says, for a menu in which one of several things is chosen.
fn opens(ctx: &mut Ctx, id: &'static str, label: &'static str, fills: Fills) -> Element {
  ctx.mount_keyed::<Opens>(id, Filled { id, label, fills })
}

fn chooses(name: &'static str, chosen: &Signal<&'static str>, item: MenuItem) -> MenuItem {
  let chooses = chosen.clone();
  item
    .checked(chosen.get() == name)
    .on_select(move || set(&chooses, name))
}

#[derive(Clone, Copy)]
struct Filled {
  id: &'static str,
  label: &'static str,
  fills: Fills,
}

impl PartialEq for Filled {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id
  }
}

struct Opens {
  handle: Handle,
  says: Signal<&'static str>,
}

impl Component for Opens {
  type Props = Filled;

  fn create(ctx: &mut Ctx) -> Self {
    let label = ctx.props::<Filled>().label;
    Self {
      handle: Handle::new(ctx),
      says: ctx.signal(label),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Filled { id, fills, .. } = *ctx.props::<Filled>();
    let button = quiet(self.says.get()).trailing_icon("chevron-down");
    let button = self.handle.on(button).id(id);
    let menu = fills(menu(&self.handle), &self.says);
    Column::new().child(button.mount(ctx)).child(menu)
  }
}

struct Models {
  handle: Handle,
  keys: MenuKeys,
  text: Signal<String>,
  chosen: Signal<&'static str>,
}

impl Component for Models {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      keys: MenuKeys::new(ElementRef::new()),
      text: ctx.signal(String::new()),
      chosen: ctx.signal("Opus 5.6"),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (text, chosen) = (self.text.get().to_lowercase(), self.chosen.get());
    let models = ["Opus 5.6", "Sonnet 5.6", "Haiku 5.6", "Fable 5.2"];
    let found = models.into_iter().filter(|name| name.to_lowercase().contains(&text));
    let models = found.map(|name| chooses(name, &self.chosen, item(name)));
    let models = menu(&self.handle)
      .keeps_focus(&self.keys)
      .child(search("Search models", &self.text, &self.keys))
      .separator()
      .items(models);
    let button = self
      .handle
      .on(quiet(chosen).trailing_icon("chevron-down"))
      .id("model-menu");
    Column::new().child(button.mount(ctx)).child(models)
  }
}
