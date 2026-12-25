use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::KeyboardEvent;
use lurq::components::{self, Column, Text};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::node::{CursorIcon, Element};
use lurq::ui::{ButtonShape, ButtonSize};
use simpleharness_ui::controls::{
  CODE, ON, Rename, chooser, field, focus, growing, icon_button, icon_button_in_list, input, keyed, main, menu_button,
  plain, quiet, scroll, secret, segments, spinner, split_button, switch, symbol, tip, tipped, working,
};
use simpleharness_ui::menu::{self, Handle, item, menu};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Space, Type};

use crate::pages::Page;
use crate::show::{Shown, all, component, from_the_start, keeps};

pub const PAGE: Page = Page::of("controls", "Controls", draw);

const NARROW: f32 = 120.0;
const FIELD: f32 = 240.0;
const WIDE: f32 = 520.0;
/// What hangs below a field takes no room, and would lie over the states that follow.
const ROOM_BELOW: f32 = 88.0;

const CSV: &str = "Last CSV row missing";
const LONG: &str = "Read the winter timetable before the ferries change";

fn draw(ctx: &mut Ctx) -> Element {
  all([
    icon_buttons(ctx),
    icon_buttons_in_lists(ctx),
    quiets(),
    mains(),
    splits(),
    plains(),
    with_keys(),
    workings(),
    menu_buttons(),
    choosers(),
    switches(),
    segmented(ctx),
    inputs(),
    secrets(),
    growings(),
    renames(ctx),
    fields(),
    tips(ctx),
    tipped_things(),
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

fn icon_buttons_in_lists(ctx: &mut Ctx) -> Shown {
  let remove = icon_button_in_list("x", "Remove").size(ButtonSize::Xs).mount(ctx);
  component("controls::icon_button_in_list").state("At rest", remove)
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

fn splits() -> Shown {
  let of = |id: &'static str, label: &'static str, has_arrow, is_off, is_busy| {
    Element::component_keyed::<Splits>(
      id,
      Split {
        id,
        label,
        has_arrow,
        is_off,
        is_busy,
      },
    )
  };
  component("controls::split_button")
    .state("At rest", of("split", "Start and allow edits", true, false, false))
    .state("Without an arrow", of("split-alone", "Start", false, false, false))
    .state("Busy", of("split-busy", "Start and allow edits", true, true, true))
    .state(
      "Not possible now",
      of("split-off", "Start and allow edits", true, true, false),
    )
}

#[derive(Clone, PartialEq)]
struct Split {
  id: &'static str,
  label: &'static str,
  has_arrow: bool,
  is_off: bool,
  is_busy: bool,
}

struct Splits {
  menu: Handle,
}

impl Component for Splits {
  type Props = Split;

  fn create(ctx: &mut Ctx) -> Self {
    Self { menu: Handle::new(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let split = ctx.props::<Split>().clone();
    let mut button =
      split_button(split.label, |button| button.id(split.id).loading(split.is_busy)).dimmed(split.is_off);
    if split.has_arrow {
      button = button.arrow(
        &self.menu,
        "Other ways to start",
        move || !split.is_off,
        |arrow| arrow.id(format!("{}-arrow", split.id)),
      );
    }
    let ways = menu(&self.menu)
      .placement(Placement::TopEnd)
      .item(item(split.label))
      .item(item("Start and ask before each edit"))
      .child(menu::note("Allowing edits sets Workspace write."));
    Column::new().child(button.mount(ctx)).child(ways)
  }
}

fn plains() -> Shown {
  component("controls::plain")
    .state("At rest", plain("Deny"))
    .state("Small", plain("Deny").size(ButtonSize::Sm))
    .state("Busy", plain("Deny").loading(true))
    .state("Not possible now", plain("Deny").disabled(true))
}

fn with_keys() -> Shown {
  let stop = || keyed(quiet("Stop").size(ButtonSize::Sm), "Esc");
  component("controls::keyed")
    .state("Quiet", stop())
    .state("Round", stop().shape(ButtonShape::Pill))
    .state("Main", keyed(main("Start"), "Enter"))
    .state("Busy", stop().loading(true))
    .state("Not possible now", stop().disabled(true))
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
    .state("In the heading of a menu", menu_button("Work").size(ButtonSize::Xs))
    .state("Busy", menu_button("Opus 5.6 High").loading(true))
    .state("Not possible now", menu_button("Opus 5.6 High").disabled(true))
    .within(NARROW, "Too long for its place", menu_button(LONG))
}

fn choosers() -> Shown {
  let agent = || chooser("deepseek", "DeepSeek");
  component("controls::chooser")
    .within(FIELD, "At rest", agent())
    .within(WIDE, "In a field", field("Agent", agent()))
    .within(FIELD, "Not possible now", agent().disabled(true))
    .within(NARROW, "Too long for its place", chooser("globe", LONG))
}

fn switches() -> Shown {
  let web = |_: &mut Ctx, on: &Signal<bool>| switch("Web search").bind(on.clone()).into();
  component("controls::switch")
    .state("On", keeps(true, web))
    .state("Off", keeps(false, web))
    .state("On, and not possible now", switch("Web search").on(true).disabled(true))
    .state("Off, and not possible now", switch("Web search").disabled(true))
}

fn segmented(ctx: &mut Ctx) -> Shown {
  let place = |ctx: &mut Ctx, chosen: &Signal<&'static str>| {
    let chooses = chosen.clone();
    let places = [("web", "On the web"), ("computer", "On this computer")];
    segments(
      ctx,
      "Where it runs",
      chosen.get(),
      places,
      move |place| set(&chooses, *place),
      |places| places.id("places"),
    )
  };
  let fixed = segments(
    ctx,
    "Where it runs",
    "web",
    [("web", "On the web")],
    |_| {},
    |places| places.disabled(true),
  );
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

fn rename(id: &str, name: &str, refused: Option<&str>) -> Rename {
  Rename {
    id: id.into(),
    label: "Name of the chat".into(),
    name: name.into(),
    width: 320.0,
    refused: refused.map(Arc::from),
    beside: false,
    save: Arc::new(|_| {}),
    cancel: Arc::new(|| {}),
  }
}

struct Renaming {
  name: Signal<String>,
  is_open: Signal<bool>,
  button: ElementRef,
  ends_with_a_key: Ref<bool>,
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Renaming {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let (name, is_open) = (ctx.signal(CSV.to_owned()), ctx.signal(false));
    let (button, ends_with_a_key) = (ElementRef::new(), ctx.create_ref(false));
    let close = {
      let (is_open, button, ends_with_a_key) = (is_open.clone(), button.clone(), ends_with_a_key.clone());
      let focus = ctx.focus_handle();
      move || {
        set(&is_open, false);
        // Whoever has pressed something else has the focus there.
        if ends_with_a_key.get() {
          focus.focus(&button);
        }
      }
    };
    let save = {
      let (name, close) = (name.clone(), close.clone());
      move |new| {
        set(&name, new);
        close();
      }
    };
    Self {
      name,
      is_open,
      button,
      ends_with_a_key,
      save: Arc::new(save),
      cancel: Arc::new(close),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let name = self.name.get();
    let ends_with_a_key = self.ends_with_a_key.clone();
    if !self.is_open.get() {
      let opens = self.is_open.clone();
      let open = quiet("Rename").id("rename-open").ref_element(self.button.clone());
      return Element::from(open.on_click(move |_| {
        ends_with_a_key.set(false);
        set(&opens, true);
      }));
    }
    let field = Rename {
      save: self.save.clone(),
      cancel: self.cancel.clone(),
      ..rename("rename-opened", &name, None)
    };
    let hears = move |event: KeyboardEvent| ends_with_a_key.set(matches!(event.key.as_str(), "Enter" | "Escape"));
    Column::new().on_key_down(hears).child(field).into()
  }
}

fn renames(ctx: &mut Ctx) -> Shown {
  let full = "The chat cannot be saved: database or disk is full.";
  let account = Rename {
    beside: true,
    width: FIELD,
    ..rename("rename-beside", "Work", Some("There is one with this name."))
  };
  component("controls::Rename")
    .state("Being changed", from_the_start(rename("rename", CSV, None)))
    .state(
      "Refused",
      Column::new()
        .height(ROOM_BELOW)
        .child(from_the_start(rename("rename-refused", CSV, Some(full)))),
    )
    .state("Refused, which is said beside it", from_the_start(account))
    .state("Once it is asked for", ctx.mount::<Renaming>(()))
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

fn tipped_things() -> Shown {
  component("controls::tipped").state("Under the pointer", tipped("Waiting for your browser", spinner()))
}

fn focused() -> Shown {
  let stop = components::Button::empty()
    .padding(Space::Sm)
    .rounded(Radius::Md)
    .tab_index(0)
    .focus_visible(|style| style.outline(focus()))
    .cursor(CursorIcon::Pointer)
    .child(Text::new("csv.rs").variant(Type::Label));
  component("controls::focus").state("Once Tab has come to it", stop)
}

fn scrolled() -> Shown {
  let lines = (1..=20).map(|number| Text::new(&format!("Line {number}")).variant(Type::Code));
  let lines = Column::new().spacing(Space::Xs).with_children(lines);
  let scrolls = scroll(lines).id("lines").label("Twenty lines").height(120.0);
  component("controls::scroll").within(FIELD, "More than there is room for", scrolls)
}
