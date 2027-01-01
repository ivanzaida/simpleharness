mod usage;

use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::{icon_button_in_list, main, menu_button, quiet, switch};
use simpleharness_ui::page::{heading, note, section, section_of, setting, settings, settings_by_name};
use simpleharness_ui::rows::{card, row};
use simpleharness_ui::secrets::SecretRow;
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
    sections_of(),
    notes(),
    cards(),
    by_name(),
    rows(),
    secrets(now),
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

fn sections_of() -> Shown {
  let add = || quiet("Add account").icon("plus").size(ButtonSize::Sm);
  let long = "The computer under the stairs that keeps the timetables of all harbours and the chats about them";
  component("page::section_of")
    .wide(
      "Of one computer",
      section_of("This PC", None, Some(add().into()), of_chats()),
    )
    .wide(
      "Of one that is offline",
      section_of(
        "Mini PC",
        Some("Offline since 14:20"),
        Some(add().disabled(true).into()),
        of_chats(),
      ),
    )
    .wide(
      "A long name",
      section_of(long, Some("Offline since 14:20"), Some(add().into()), of_chats()),
    )
}

fn secrets(now: u64) -> Shown {
  let row = |id: &str, name: &str, purpose: &str, says_everywhere, used: Option<u64>| {
    card().child(SecretRow {
      id: id.into(),
      name: name.to_owned(),
      purpose: purpose.to_owned(),
      says_everywhere,
      used: used.map(|minutes| now - minutes * 60_000),
      options: ElementRef::new(),
      on_press: Arc::new(|_| {}),
    })
  };
  let long = "signs in to the server on which the timetables of all harbours are kept, and to the one that sells the tickets for them";
  component("secrets::SecretRow")
    .wide(
      "Used, of the project",
      row("secret-used", "GITHUB_TOKEN", "publishes releases", false, Some(5)),
    )
    .wide(
      "Never used, for every project",
      row(
        "secret-never",
        "FERRY_API_KEY",
        "timetables of the harbours",
        true,
        None,
      ),
    )
    .wide(
      "With nothing said of it",
      row("secret-bare", "NPM_TOKEN", "", false, Some(0)),
    )
    .wide(
      "Long",
      row(
        "secret-long",
        "FERRY_HARBOUR_SERVER_PASSWORD",
        long,
        true,
        Some(3 * 24 * 60),
      ),
    )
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

fn by_name() -> Shown {
  let command = |name: &'static str| {
    (
      name.into(),
      setting(name, "It reads the files of the project.", quiet("Take back")),
    )
  };
  component("page::settings_by_name").wide(
    "One that comes opens",
    settings_by_name(["/tidy", "/release"].map(command)),
  )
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
