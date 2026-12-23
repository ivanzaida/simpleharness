use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{self, Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_ui::controls::{
  ON, Rename, field, focus, growing, icon_button, input, main, menu_button, plain, quiet, scroll, secret, segments,
  spinner, switch, symbol, tip,
};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Space, Type};

use crate::pages::Page;
use crate::show::{Shown, all, component, keeps};

pub const PAGE: Page = Page::of("controls", "Controls", draw);

const FIELD: f32 = 240.0;
const WIDE: f32 = 520.0;

fn draw(ctx: &mut Ctx) -> Element {
  all([
    icon_buttons(ctx),
    quiets(),
    mains(),
    plains(),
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
  component("controls::icon_button")
    .state("At rest", details().mount(ctx))
    .state("With what it opens on the screen", details().state(ON, true).mount(ctx))
    .state("Not possible now", details().disabled(true).mount(ctx))
}

fn quiets() -> Shown {
  component("controls::quiet")
    .state("At rest", quiet("Reconnect"))
    .state("Small", quiet("Reconnect").size(ButtonSize::Sm))
    .state("With a symbol", quiet("Add folder").icon("plus"))
    .state("Busy", quiet("Connecting").loading(true))
    .state("Not possible now", quiet("Reconnect").disabled(true))
}

fn mains() -> Shown {
  component("controls::main")
    .state("At rest", main("Add server"))
    .state("Small", main("Add server").size(ButtonSize::Sm))
    .state("With a symbol", main("Add server").icon("plus"))
    .state("Busy", main("Connecting").loading(true))
    .state("Not possible now", main("Add server").disabled(true))
}

fn plains() -> Shown {
  component("controls::plain")
    .state("At rest", plain("Deny"))
    .state("Small", plain("Deny").size(ButtonSize::Sm))
    .state("Not possible now", plain("Deny").disabled(true))
}

fn menu_buttons() -> Shown {
  component("controls::menu_button")
    .state("At rest", menu_button("Opus 5.6 High"))
    .state("Small", menu_button("Opus 5.6 High").size(ButtonSize::Sm))
    .state("Not possible now", menu_button("Opus 5.6 High").disabled(true))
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
  component("controls::segments").within(WIDE, "At rest", keeps("web", place))
}

fn inputs() -> Shown {
  let named = |_: &mut Ctx, text: &Signal<String>| input("Name", text).placeholder("Name").into();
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
}

fn growings() -> Shown {
  let growing = |_: &mut Ctx, text: &Signal<String>| growing("Instructions", text, 4).into();
  let lines = "Say what has to be done.\nThe tests are run with cargo test.";
  component("controls::growing")
    .within(WIDE, "One line", keeps("Run the tests.".to_owned(), growing))
    .within(WIDE, "Two lines, up to four", keeps(lines.to_owned(), growing))
}

fn renames() -> Shown {
  let rename = |id: &str, refused: Option<&str>| Rename {
    id: id.into(),
    label: "Name of the chat".into(),
    name: "Last CSV row missing".into(),
    width: 320.0,
    refused: refused.map(Arc::from),
    save: Arc::new(|_| {}),
    cancel: Arc::new(|| {}),
  };
  component("controls::Rename")
    .state("Being changed", rename("rename", None))
    .state(
      "Refused",
      rename(
        "rename-refused",
        Some("The chat cannot be saved: database or disk is full."),
      ),
    )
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
      "Wrong",
      keeps("mcp.sentry.dev".to_owned(), |_, text| {
        field("Address", input("Address", text))
          .error("It begins with https:// or http://.")
          .into()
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
