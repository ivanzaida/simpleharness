use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{self, Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_ui::controls::{
  CODE, ON, Rename, field, focus, growing, icon_button, input, main, menu_button, plain, quiet, scroll, secret,
  segments, spinner, switch, symbol, tip, working,
};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Space, Type};

use crate::pages::Page;
use crate::show::{Shown, all, component, keeps};

pub const PAGE: Page = Page::of("controls", "Controls", draw);

const NARROW: f32 = 120.0;
const FIELD: f32 = 240.0;
const WIDE: f32 = 520.0;
/// What hangs below a field takes no room, and would lie over the states that follow.
const ROOM_BELOW: f32 = 88.0;

const LONG: &str = "Read the winter timetable before the ferries change";

fn draw(ctx: &mut Ctx) -> Element {
  all([
    icon_buttons(ctx),
    quiets(),
    mains(),
    plains(),
    workings(),
    menu_buttons(),
    switches(),
    segmented(),
    inputs(),
    secrets(),
    growings(),
    renames(),
    fields(),
    tips(ctx),
    component("controls::symbol").state("At rest", symbol("folder")),
    component("controls::spinner").state("At work", spinner()),
    focused(),
    scrolled(),
  ])
}

fn icon_buttons(ctx: &mut Ctx) -> Shown {
  let details = || icon_button("panel-right", "Details");
  let pin = icon_button("pin", "Keep open").size(ButtonSize::Xs);
  component("controls::icon_button")
    .state("At rest", details().mount(ctx))
    .state("With what it opens on the screen", details().state(ON, true).mount(ctx))
    .state("In the heading of a pane", pin.mount(ctx))
    .state("Busy", details().loading(true).mount(ctx))
    .state("Not possible now", details().disabled(true).mount(ctx))
}

fn quiets() -> Shown {
  component("controls::quiet")
    .state("At rest", quiet("Reconnect"))
    .state("Small", quiet("Reconnect").size(ButtonSize::Sm))
    .state("With a symbol", quiet("Add folder").icon("plus"))
    .state(
      "Small, with a symbol",
      quiet("Add folder").icon("plus").size(ButtonSize::Sm),
    )
    .state("Busy", quiet("Reconnect").loading(true))
    .state("Busy, with a symbol", quiet("Add folder").icon("plus").loading(true))
    .state("Not possible now", quiet("Reconnect").disabled(true))
    .within(NARROW, "Too long for its place", quiet(LONG))
}

fn mains() -> Shown {
  component("controls::main")
    .state("At rest", main("Add server"))
    .state("Small", main("Add server").size(ButtonSize::Sm))
    .state("With a symbol", main("Add server").icon("plus"))
    .state("Busy", main("Add server").loading(true))
    .state("Not possible now", main("Add server").disabled(true))
}

fn plains() -> Shown {
  component("controls::plain")
    .state("At rest", plain("Deny"))
    .state("Small", plain("Deny").size(ButtonSize::Sm))
    .state("Busy", plain("Deny").loading(true))
    .state("Not possible now", plain("Deny").disabled(true))
}

fn workings() -> Shown {
  component("controls::working")
    .state("Quiet", working(quiet("Connecting")))
    .state("Quiet, small", working(quiet("Connecting").size(ButtonSize::Sm)))
    .state("Main", working(main("Waiting for your browser")))
}

fn menu_buttons() -> Shown {
  component("controls::menu_button")
    .state("At rest", menu_button("Opus 5.6 High"))
    .state("Small", menu_button("Opus 5.6 High").size(ButtonSize::Sm))
    .state("Busy", menu_button("Opus 5.6 High").loading(true))
    .state("Not possible now", menu_button("Opus 5.6 High").disabled(true))
    .within(NARROW, "Too long for its place", menu_button(LONG))
}

fn switches() -> Shown {
  let web = |_: &mut Ctx, on: &Signal<bool>| switch("Web search").bind(on.clone()).into();
  component("controls::switch")
    .state("On", keeps(true, web))
    .state("Off", keeps(false, web))
    .state("On, and not possible now", switch("Web search").on(true).disabled(true))
    .state("Off, and not possible now", switch("Web search").disabled(true))
}

fn segmented() -> Shown {
  let place = |_: &mut Ctx, chosen: &Signal<&'static str>| {
    let chooses = chosen.clone();
    let places = [("web", "On the web"), ("computer", "On this computer")];
    segments("Where it runs", chosen.get(), places, move |place| {
      set(&chooses, *place)
    })
    .into()
  };
  let fixed = segments("Where it runs", "web", [("web", "On the web")], |_| {}).disabled(true);
  component("controls::segments")
    .within(WIDE, "At rest", keeps("web", place))
    .within(FIELD, "Not possible now", fixed)
}

fn inputs() -> Shown {
  let named = |_: &mut Ctx, text: &Signal<String>| input("Name", text).placeholder("Name").into();
  let address = |_: &mut Ctx, text: &Signal<String>| input("Address", text).state(CODE, true).into();
  component("controls::input")
    .within(FIELD, "Filled", keeps("Sentry".to_owned(), named))
    .within(FIELD, "Empty", keeps(String::new(), named))
    .within(
      FIELD,
      "Wrong",
      keeps("Sentry".to_owned(), |_, text| input("Name", text).invalid(true).into()),
    )
    .within(
      FIELD,
      "For code",
      keeps("https://mcp.sentry.dev/mcp".to_owned(), address),
    )
    .within(
      FIELD,
      "With a symbol",
      keeps(String::new(), |_, text| {
        input("Search", text).placeholder("Search").icon("search").into()
      }),
    )
    .within(
      FIELD,
      "Only for reading",
      keeps("Sentry".to_owned(), |_, text| {
        input("Name", text).read_only(true).into()
      }),
    )
    .within(
      FIELD,
      "Not possible now",
      keeps("Sentry".to_owned(), |_, text| input("Name", text).disabled(true).into()),
    )
}

fn secrets() -> Shown {
  let key = |_: &mut Ctx, text: &Signal<String>| secret("Key", text).placeholder("sk-…").into();
  component("controls::secret")
    .within(FIELD, "Filled", keeps("example of a key".to_owned(), key))
    .within(FIELD, "Empty", keeps(String::new(), key))
    .within(
      FIELD,
      "Wrong",
      keeps("example of a key".to_owned(), |_, text| {
        secret("Key", text).invalid(true).into()
      }),
    )
}

fn growings() -> Shown {
  let growing = |_: &mut Ctx, text: &Signal<String>| {
    growing("Instructions", text, 4)
      .placeholder("Or in your own words")
      .into()
  };
  let lines = "Say what has to be done.\nThe tests are run with cargo test.";
  let many = "One\nTwo\nThree\nFour\nFive\nSix";
  component("controls::growing")
    .within(FIELD, "Empty", keeps(String::new(), growing))
    .within(FIELD, "One line", keeps("Run the tests.".to_owned(), growing))
    .within(FIELD, "Two lines", keeps(lines.to_owned(), growing))
    .within(FIELD, "More than the four it grows to", keeps(many.to_owned(), growing))
}

fn renames() -> Shown {
  let rename = |id: &str, name: &str, refused: Option<&str>| Rename {
    id: id.into(),
    label: "Name of the chat".into(),
    name: name.into(),
    width: 320.0,
    refused: refused.map(Arc::from),
    beside: false,
    save: Arc::new(|_| {}),
    cancel: Arc::new(|| {}),
  };
  let csv = "Last CSV row missing";
  let full = "The chat cannot be saved: database or disk is full.";
  let account = Rename {
    beside: true,
    width: FIELD,
    ..rename("rename-beside", "Work", Some("There is one with this name."))
  };
  component("controls::Rename")
    .state("Being changed", rename("rename", csv, None))
    .state(
      "Refused",
      Column::new()
        .height(ROOM_BELOW)
        .child(rename("rename-refused", csv, Some(full))),
    )
    .state("Refused, which is said beside it", account)
}

fn fields() -> Shown {
  let address = "https://mcp.sentry.dev/mcp";
  component("controls::field")
    .within(
      WIDE,
      "At rest",
      keeps(address.to_owned(), |_, text| {
        field("Address", input("Address", text)).into()
      }),
    )
    .within(
      WIDE,
      "What may stay empty",
      keeps(String::new(), |_, text| {
        field("Name", input("Name", text).placeholder("As the server calls itself"))
          .optional_text("optional")
          .into()
      }),
    )
    .within(
      WIDE,
      "With a note",
      keeps("example of a key".to_owned(), |_, text| {
        field("Key", secret("Key", text))
          .description("Goes to Windows Credential Manager and is never shown again. You can only replace it.")
          .into()
      }),
    )
    .within(
      WIDE,
      "Wrong",
      keeps("mcp.sentry.dev".to_owned(), |_, text| {
        field("Address", input("Address", text))
          .error("It begins with https:// or http://.")
          .into()
      }),
    )
    .within(
      WIDE,
      "Not possible now",
      keeps(address.to_owned(), |_, text| {
        field("Address", input("Address", text)).disabled(true).into()
      }),
    )
}

fn tips(ctx: &mut Ctx) -> Shown {
  let path = Text::new("…/import/csv.rs").variant(Type::Code);
  component("controls::tip").state(
    "Under the pointer",
    tip(r"E:\code\ferry-times\src\import\csv.rs").mount(ctx, path),
  )
}

fn focused() -> Shown {
  let stop = components::Button::empty()
    .padding(Space::Sm)
    .rounded(Radius::Md)
    .tab_index(0)
    .focus_visible(|style| style.outline(focus()))
    .child(Text::new("csv.rs").variant(Type::Label));
  component("controls::focus").state("Once Tab has come to it", stop)
}

fn scrolled() -> Shown {
  let lines = (1..=20).map(|number| Text::new(&format!("Line {number}")).variant(Type::Code));
  let lines = Column::new().spacing(Space::Xs).with_children(lines);
  let scrolls = scroll(lines).id("lines").label("Twenty lines").height(120.0);
  component("controls::scroll").within(FIELD, "More than there is room for", scrolls)
}
