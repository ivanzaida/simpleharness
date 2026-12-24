use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::{ButtonSize, MenuKeys};
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{field, input, main, menu_button, plain, quiet};
use simpleharness_ui::dialog::{buttons, dialog, question, says};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, choice, item, menu, more, search};
use simpleharness_ui::rows::{Mark, badge, card, folding, row};
use simpleharness_ui::theme::{Radius, Shade};
use simpleharness_ui::words::agent_symbol;

use super::opens_at;
use crate::drawn::{Ground, ground, symbols};
use crate::support::Screen;

const WINDOW: (u32, u32) = (900, 600);
const BELOW: (f32, f32) = (300.0, 540.0);

fn drawn(name: &str, at: (f32, f32), fills: impl Fn(&mut Ctx, Menu) -> Menu + Send + Sync + 'static) -> Screen {
  let (mut screen, _) = opens_at(at, WINDOW, fills);
  screen.click("opens");
  screen.settle();
  screen.picture(&format!("{name}-part"));
  assert_eq!(screen.sticks_out_of("menu"), [""; 0], "{name}");
  screen
}

#[test]
fn menus_look_like_the_agent_menu() {
  let keys = MenuKeys::new(ElementRef::new());
  let text = Signal::new(String::new());
  drawn("agent-menu", BELOW, move |_, menu| {
    let agents = ["Claude Code", "Codex", "DeepSeek", "OpenRouter", "Ollama in the studio"];
    let agents = agents.map(|agent| item(agent).icon(agent_symbol(agent)).opens());
    menu
      .width(300.0)
      .keeps_focus(&keys)
      .child(search("Search models", &text, &keys))
      .separator()
      .item(
        item("Opus 5.6")
          .icon(agent_symbol("Claude Code"))
          .beside("High")
          .named("Work")
          .checked(true),
      )
      .item(
        item("GPT-6.3-Astra")
          .icon(agent_symbol("Codex"))
          .beside("Medium")
          .named("Work"),
      )
      .item(item("deepseek-flash").icon(agent_symbol("DeepSeek")).named("Main"))
      .separator()
      .items(agents)
  });
}

#[test]
fn menus_look_alike_with_accounts_of_any_name() {
  const NORTHWIND: &str = "Northwind client of the harbour office";
  drawn("agent-menu-long-accounts", BELOW, |_, menu| {
    let model = |agent: &str, model: &str| item(model).icon(agent_symbol(agent)).named(NORTHWIND);
    menu
      .width(300.0)
      .item(model("Claude Code", "Opus 5.6").beside("High").checked(true))
      .item(model("DeepSeek", "deepseek-flash"))
      .item(model("OpenRouter", "qwen/qwen3-coder-480b-instruct").beside("Medium"))
      .item(model("OpenRouter", "qwen/qwen3-coder-480b-instruct"))
  });
}

#[test]
fn menus_look_like_the_mode_menu() {
  let modes = [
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
  let mut screen = drawn("mode-menu", BELOW, move |_, menu| {
    let modes = modes.map(|(symbol, name, says)| {
      let mode = choice(symbol, name, says).id(symbol);
      mode.checked(symbol == "pencil")
    });
    menu.width(372.0).items(modes)
  });
  for (id, height) in [("menu", 198.0), ("eye", 56.0), ("pencil", 56.0)] {
    assert_eq!(screen.bounds(id).height, height, "{id}");
  }
}

#[test]
fn menus_look_like_the_servers_menu() {
  let mut screen = drawn("servers-menu", (480.0, 540.0), |_, menu| {
    let server = |name: &str, is_on| item(name).leading(badge(name)).switch(is_on);
    menu
      .width(284.0)
      .placement(Placement::TopEnd)
      .item(
        item("Built-in tools")
          .icon("wrench")
          .beside("· 21")
          .detail("always on")
          .keeps_open(true),
      )
      .item(server("GitHub", true).beside("· 18"))
      .item(server("Postgres", true).beside("· 6"))
      .item(server("Playwright", false))
      .item(server("Figma", true).helps("Sign in", || {}))
      .separator()
      .item(item("Manage servers").icon("settings-2").opens())
  });
  let (menu, button) = (screen.bounds("menu"), screen.bounds("opens"));
  assert_eq!(menu.x + menu.width, button.x + button.width);
}

#[test]
fn menus_look_like_those_of_a_project_and_of_an_account() {
  drawn("project-menu", (300.0, 60.0), |_, menu| {
    menu
      .width(200.0)
      .items([item("New chat"), item("Project settings")])
      .separator()
      .item(item("Remove from the list"))
  });
  drawn("agents-account-menu", (480.0, 60.0), |_, menu| {
    menu
      .width(200.0)
      .placement(Placement::BottomEnd)
      .items([item("Rename"), item("Put first"), item("Replace key")])
      .separator()
      .item(item("Remove account"))
  });
}

struct Accounts {
  handle: Handle,
  accounts: Handle,
  effort: Handle,
}

impl Component for Accounts {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      accounts: Handle::new(ctx),
      effort: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let accounts = menu(&self.accounts)
      .id("accounts")
      .width(220.0)
      .grows()
      .placement(Placement::BottomEnd)
      .item(item("Work").id("work").checked(true))
      .item(item("Northwind client").id("northwind").trouble("Signed out"))
      .separator()
      .item(item("Manage accounts").opens());
    let account = menu_button("Work").size(ButtonSize::Xs);
    let account = self.accounts.on(account).id("account").mount(ctx);
    let models = [
      "GPT-6.3-Astra",
      "GPT-6.2-Astra",
      "GPT-6.2-Sol",
      "GPT-6.1 Terra",
      "GPT-6.1-Sol",
    ];
    let efforts = ["Default", "Low", "Medium", "High"].map(item);
    let menu = menu(&self.handle)
      .id("menu")
      .width(300.0)
      .back(ctx, "back", "Codex", [account, accounts.into()], || {})
      .lines(
        models
          .map(|model| item(model).id(model))
          .into_iter()
          .chain([more(&Words::of(ctx), Some(4))]),
      )
      .separator()
      .opens(
        item("Effort").id("effort").detail("Medium"),
        menu(&self.effort).id("efforts").width(160.0).items(efforts),
      );
    Column::new()
      .padding_start(300.0)
      .padding_top(540.0)
      .child(self.handle.on(menu_button("Opens")).id("opens").mount(ctx))
      .child(menu)
  }
}

#[test]
fn menus_open_from_a_button_that_stands_in_a_menu() {
  let mut screen = Screen::of(WINDOW, |ctx| ctx.mount::<Accounts>(()));
  screen.click("opens");
  screen.settle();
  let of_account = Ground {
    color: Shade::Raised2.value(Theme::Dark),
    corner: Radius::Lg.px(),
  };
  assert_eq!(ground(&mut screen, "account"), Some(of_account));
  screen.click("effort");
  screen.settle();
  screen.leave();
  screen.settle();
  screen.picture("agent-menu-effort-part");
  assert_eq!(ground(&mut screen, "effort"), None, "only what is pointed at is lit");
  screen.key("Esc");
  screen.settle();
  screen.click("account");
  screen.settle();
  screen.picture("agent-menu-account-part");
  let (menu, back, account) = (screen.bounds("menu"), screen.bounds("back"), screen.bounds("account"));
  assert_eq!((back.x - menu.x, back.y - menu.y), (4.0, 4.0));
  assert_eq!((back.width, back.height), (28.0, 28.0));
  assert_eq!((account.y - menu.y, account.height), (6.0, 24.0));
  assert_eq!(account.x + account.width, menu.x + menu.width - 4.0);
  let chevron = symbols(&mut screen, "back")[0];
  assert_eq!((chevron.left, chevron.top, chevron.size), (6.0, 6.0, 16.0));
  assert_eq!(chevron.color, Shade::Soft.value(Theme::Dark));
  assert_eq!(screen.label("back"), "Back from Codex");
  let (outer, button, inner) = (
    screen.bounds("menu"),
    screen.bounds("account"),
    screen.bounds("accounts"),
  );
  assert_eq!(inner.x + inner.width, outer.x + outer.width);
  assert_eq!(inner.y, button.y + button.height + 4.0);
  assert_eq!(screen.focus().as_deref(), Some("work"));
  screen.key("Esc");
  screen.settle();
  assert!(screen.is_there("menu") && !screen.is_there("accounts"));
  assert_eq!(screen.focus().as_deref(), Some("account"));
  for way in ["choice", "beside"] {
    screen.click("account");
    screen.settle();
    match way {
      "choice" => screen.click("northwind"),
      _ => screen.click("GPT-6.1-Sol"),
    }
    screen.settle();
    assert!(!screen.is_there("accounts"), "{way}");
    assert!(screen.is_there("menu"), "{way} is only for the one on top");
    // In a menu it also goes with the pointer, which now rests on one of the models.
    let focus = screen.focus().unwrap();
    assert!(focus == "account" || focus.starts_with("GPT"), "{way}: {focus}");
  }
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("menu"));
  assert_eq!(screen.focus().as_deref(), Some("opens"));
}

#[test]
fn menus_that_stand_in_a_menu_close_alone_for_a_right_press_in_that_one() {
  let mut screen = Screen::of(WINDOW, |ctx| ctx.mount::<Accounts>(()));
  screen.click("opens");
  for (button, inner) in [("account", "accounts"), ("effort", "efforts")] {
    screen.click(button);
    screen.settle();
    let (x, y) = screen.bounds(inner).center();
    screen.click_at(x, y, MouseButton::Right, 1);
    screen.settle();
    assert!(screen.is_there("menu") && screen.is_there(inner), "a press in {inner}");
    let (x, y) = (screen.bounds("menu").x + 20.0, screen.bounds("GPT-6.2-Sol").center().1);
    screen.click_at(x, y, MouseButton::Right, 1);
    screen.settle();
    assert!(screen.is_there("menu"), "{}", screen.outline());
    assert!(!screen.is_there(inner), "a press beside {inner}");
  }
  screen.click("account");
  screen.settle();
  screen.click_at(20.0, 20.0, MouseButton::Right, 1);
  screen.settle();
  assert!(!screen.is_there("menu") && !screen.is_there("accounts"));
}

struct Sheet {
  text: Signal<String>,
  is_open: Signal<bool>,
}

impl Component for Sheet {
  type Props = Opened<Own>;

  fn create(_: &mut Ctx) -> Self {
    Self {
      text: Signal::new("X-Region".to_owned()),
      is_open: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let dialog = match opened.dialog().name {
      "closing" => self.closing(ctx, &opened),
      _ => self.more_options(ctx, &opened),
    };
    dialog.id("dialog")
  }
}

impl Sheet {
  fn more_options(&self, ctx: &mut Ctx, opened: &Opened<Own>) -> lurq::ui::Dialog {
    let fields = [
      "Name",
      "URL",
      "X-Team",
      "X-Region",
      "X-Gateway-Key",
      "Client ID",
      "Scopes",
      "Time limit per call",
    ];
    let fields = fields.map(|name| field(name, input(name, &self.text).id(name)));
    dialog(ctx, opened, "Add server")
      .children(fields)
      .child(says(
        "Only for servers whose sign-in asks for a client you registered yourself.",
      ))
      .footer(buttons([quiet("Cancel").id("cancel"), main("Add server").id("add")]))
  }

  fn closing(&self, ctx: &mut Ctx, opened: &Opened<Own>) -> lurq::ui::Dialog {
    let chat = |name: &str, project: &str| row(name).detail(project);
    let chats = [
      chat("Winter timetable parser", "ferry-times")
        .leading(Mark::Needs)
        .trouble("waits for you"),
      chat("Last CSV row missing", "ferry-times")
        .leading(Mark::Works)
        .note("working"),
      chat("Skip duplicate imports from two cameras", "photo-sorter")
        .symbol("square-terminal")
        .note("1 command"),
      chat("Read HEIC photo dates", "photo-sorter")
        .leading(Mark::Works)
        .note("working"),
      chat("Broken links on mobile", "notes-site")
        .leading(Mark::Works)
        .note("working"),
    ];
    let chats = folding(
      &Words::of(ctx),
      "more",
      &self.is_open,
      3,
      chats.map(Element::from).into(),
    );
    question(ctx, opened, "Keep working without the window?")
      .child(card().child(chats))
      .child(says("A question waits until you open simpleharness again."))
      .footer(buttons([
        quiet("Stop everything and close").id("stop"),
        main("Close and keep working").id("keep"),
      ]))
  }
}

struct Asks(Dialogs<Own>);

impl Component for Asks {
  type Props = &'static str;

  fn create(ctx: &mut Ctx) -> Self {
    Self(Dialogs::of(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (dialogs, name) = (self.0.clone(), *ctx.props::<&'static str>());
    let draws = |ctx: &mut Ctx, opened: Opened<Own>| ctx.mount_keyed::<Sheet>(&opened.number().to_string(), opened);
    Column::new().child(
      plain("Asks")
        .id("asks")
        .on_click(move |_| dialogs.open(Own { name, draws })),
    )
  }
}

#[test]
fn menus_look_like_the_dialogs_that_are_drawn() {
  for (name, frame) in [
    ("closing", "closing-while-working"),
    ("more options", "add-server-more-options"),
  ] {
    let mut screen = Screen::of((1000, 700), move |ctx| ctx.mount::<Asks>(name));
    screen.click("asks");
    screen.settle();
    screen.picture(&format!("{frame}-part"));
    assert_eq!(screen.sticks_out_of("dialog"), [""; 0], "{frame}");
  }
}
