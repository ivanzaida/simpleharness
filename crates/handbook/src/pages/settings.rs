mod usage;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::{icon_button_in_list, main, menu_button, quiet, switch};
use simpleharness_ui::page::{heading, note, section, setting, settings};
use simpleharness_ui::rows::{card, row};
use simpleharness_ui::theme::Shade;

use crate::pages::Page;
use crate::show::{Shown, all, component, keeps};

pub const PAGE: Page = Page::of("settings", "Settings", draw);

const HANDS_WORK: &str = "Let agents hand work to each other";
const WORKSPACE: &str = "The workspace is the project folder and its trusted folders. You can change the mode in any chat, under the message box.";

fn draw(ctx: &mut Ctx) -> Element {
  let servers = "Every agent can use the servers you switch on. What they do is asked before they run.";
  let headings = component("page::heading")
    .wide(
      "With its main button",
      heading("MCP servers", servers, Some(main("Add server").icon("plus").into())),
    )
    .wide("Without one", heading("ferry-times", r"E:\code\ferry-times", None));
  let now = Clock::of(ctx).now();
  all([
    headings,
    sections(ctx),
    notes(),
    cards(),
    rows(),
    usage::of_an_account(now),
    usage::of_all_accounts(now),
  ])
}

fn sections(ctx: &mut Ctx) -> Shown {
  let folders = [
    r"E:\code\ferry-data",
    r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand",
  ];
  let folders = folders.map(|path| {
    let remove = icon_button_in_list("x", "Remove");
    row(path).symbol("folder").tall().cross(ctx, remove)
  });
  let add = quiet("Add folder").icon("plus").size(ButtonSize::Sm);
  let folders = card().with_children(folders);
  component("page::section")
    .wide("With a button", section("Trusted folders", Some(add.into()), folders))
    .wide("Without one", section("New chats in this project", None, of_chats()))
}

fn notes() -> Shown {
  let chats = section("New chats in this project", None, of_chats());
  component("page::note").wide("Below the card of a section", chats.child(note(WORKSPACE)))
}

fn of_chats() -> Column {
  let same = || menu_button("Same as General");
  settings([
    setting("Start with", "Now Claude Code, Work", same()),
    setting("Mode", "Now Workspace write", same()),
  ])
}

fn cards() -> Shown {
  let looks = settings([setting("Theme", "", menu_button("Dark"))]);
  component("page::settings")
    .wide("One alone", looks)
    .wide("Several", of_chats())
}

fn rows() -> Shown {
  let hands_work = |_: &mut Ctx, on: &Signal<bool>| switch(HANDS_WORK).bind(on.clone()).into();
  component("page::setting")
    .on(Shade::Raised)
    .wide(
      "With a menu",
      setting("Start with", "", menu_button("Claude Code, Work")),
    )
    .wide(
      "With a switch",
      setting(
        HANDS_WORK,
        "A helper works in the mode of the chat that started it.",
        keeps(true, hands_work),
      ),
    )
    .wide(
      "With a button",
      setting(
        "Remove from the list",
        "The folder and its files stay. Its chats are back when you add it again.",
        quiet("Remove"),
      ),
    )
}
