use std::mem;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::quad::QuadContent;
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::accounts::{
  AccountRow, AgentHeading, Help, Keyed, Said, card, first_start_card, first_start_heading,
};
use simpleharness_ui::controls::{Rename, main};
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::theme::{Shade, Type};

use crate::controls::{Paper, both, rgb};
use crate::support::Screen;

const SETTINGS: (u32, u32) = (800, 600);
const REST: Duration = Duration::from_secs(1);
const AROUND_THE_SYMBOL: f32 = 6.0;
const TAKEN: &str = "Codex has an account Work already, which you added in March. Take another name, so \
                     that you can tell them apart.";

#[derive(Clone, Default)]
struct Heard(Arc<Mutex<Vec<String>>>);

impl Heard {
  fn add(&self, what: String) {
    self.0.lock().unwrap().push(what);
  }

  fn take(&self) -> Vec<String> {
    mem::take(&mut self.0.lock().unwrap())
  }
}

#[derive(Clone)]
struct Given {
  id: &'static str,
  name: String,
  said: Option<Said>,
  helps: Option<Help>,
  is_busy: bool,
  model: Option<String>,
  naming: Option<Option<&'static str>>,
  refused: Option<String>,
}

fn given(id: &'static str, name: &str, said: Said) -> Given {
  Given {
    id,
    name: name.to_owned(),
    said: Some(said),
    helps: None,
    is_busy: false,
    model: None,
    naming: None,
    refused: None,
  }
}

fn heading(id: &str, agent: &str, said: Said, helps: Option<Help>, heard: &Heard) -> AgentHeading {
  let (heard, of) = (heard.clone(), id.to_owned());
  AgentHeading {
    id: id.into(),
    agent: agent.to_owned(),
    said: Some(said),
    helps,
    is_busy: false,
    refused: None,
    on_press: Arc::new(move |help| heard.add(format!("{help:?} of {of}"))),
  }
}

#[derive(Clone)]
struct All {
  heading: AgentHeading,
  accounts: Arc<[Signal<Given>]>,
  heard: Heard,
}

impl PartialEq for All {
  fn eq(&self, other: &Self) -> bool {
    self.heading == other.heading
  }
}

struct Page {
  models: Vec<Handle>,
  options: Vec<Handle>,
  presses: Vec<Arc<dyn Fn(Help) + Send + Sync>>,
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Page {
  type Props = All;

  fn create(ctx: &mut Ctx) -> Self {
    let All { accounts, heard, .. } = ctx.props::<All>().clone();
    let (saves, cancels) = (heard.clone(), heard.clone());
    let presses = accounts.iter().map(|account| {
      let (heard, id) = (heard.clone(), account.with_untracked(|account| account.id));
      let on_press: Arc<dyn Fn(Help) + Send + Sync> = Arc::new(move |help| heard.add(format!("{help:?} of {id}")));
      on_press
    });
    Self {
      presses: presses.collect(),
      models: accounts.iter().map(|_| Handle::new(ctx)).collect(),
      options: accounts.iter().map(|_| Handle::new(ctx)).collect(),
      save: Arc::new(move |name| saves.add(format!("saves {name}"))),
      cancel: Arc::new(move || cancels.add("cancels".to_owned())),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let All { heading, accounts, .. } = ctx.props::<All>().clone();
    let rows = accounts.iter().enumerate().map(|(at, account)| {
      let given = account.get();
      let renames = given.naming.map(|refused| Rename {
        id: format!("name-{}", given.id).into(),
        label: "Name of the account".into(),
        name: given.name.as_str().into(),
        width: 0.0,
        refused: refused.map(Into::into),
        beside: false,
        save: self.save.clone(),
        cancel: self.cancel.clone(),
      });
      AccountRow {
        id: given.id.into(),
        agent: heading.agent.clone(),
        name: given.name,
        said: given.said,
        helps: given.helps,
        is_busy: given.is_busy,
        model: given.model.map(|model| (model, self.models[at].clone())),
        options: self.options[at].clone(),
        renames,
        refused: given.refused,
        on_press: self.presses[at].clone(),
      }
    });
    let rows: Vec<AccountRow> = rows.collect();
    let models = self
      .models
      .iter()
      .map(|handle| menu(handle).item(item("Sonnet 5.6").id("sonnet")));
    let options = self
      .options
      .iter()
      .map(|handle| menu(handle).item(item("Rename").id("rename")));
    Column::new()
      .id("all")
      .child(card([Keyed {
        key: heading.id.clone(),
        agent: Column::new().child(heading).with_children(rows),
      }]))
      .with_children(models)
      .with_children(options)
  }
}

struct Shown {
  screen: Screen,
  accounts: Arc<[Signal<Given>]>,
  heard: Heard,
}

fn shown(size: (u32, u32), accounts: impl IntoIterator<Item = Given>) -> Shown {
  let heard = Heard::default();
  let claude = heading("claude", "Claude Code", Said::quiet("version 2.1.312"), None, &heard);
  with_heading(size, claude, heard, accounts)
}

fn with_heading(
  size: (u32, u32),
  heading: AgentHeading,
  heard: Heard,
  accounts: impl IntoIterator<Item = Given>,
) -> Shown {
  let accounts: Arc<[Signal<Given>]> = accounts.into_iter().map(Signal::new).collect();
  let all = All {
    heading,
    accounts: accounts.clone(),
    heard: heard.clone(),
  };
  let mut screen = Screen::of(size, move |_| Element::component::<Page>(all.clone()));
  screen.settle();
  Shown {
    screen,
    accounts,
    heard,
  }
}

fn right(screen: &mut Screen, id: &str) -> f32 {
  let bounds = screen.bounds(id);
  bounds.x + bounds.width
}

pub fn times_shown_after_resting_at(screen: &mut Screen, (x, y): (f32, f32), text: &str) -> usize {
  screen.click_at(x, y, MouseButton::Left, 0);
  screen.wait(REST);
  screen.texts().matches(text).count()
}

#[track_caller]
pub fn ink_before(paper: &mut Paper, id: &str) -> [u8; 3] {
  let button = paper.bounds(id);
  let beside = button.y..button.y + button.height;
  let inks = paper.read().inks.into_iter();
  let before = inks.filter(|(x, y, _)| *x < button.x && beside.contains(y));
  let last = before.max_by(|one, other| one.0.total_cmp(&other.0));
  last.map(|(_, _, ink)| ink).unwrap()
}

#[track_caller]
pub fn ink_below(paper: &mut Paper, id: &str) -> [u8; 3] {
  let above = paper.bounds(id);
  let inks = paper.read().inks.into_iter();
  let below = inks.filter(|(_, y, _)| *y >= above.y + above.height);
  let first = below.min_by(|one, other| one.1.total_cmp(&other.1));
  first.map(|(_, _, ink)| ink).unwrap()
}

fn limited() -> Said {
  Said::trouble("Max plan. Reached its limit, back at 16:00")
}

#[test]
fn accounts_have_the_measures_of_the_drawing() {
  let model = Given {
    model: Some("Opus 5.6 High".to_owned()),
    ..given("personal", "Personal", limited())
  };
  let out = Given {
    helps: Some(Help::SignIn),
    ..given("client", "Northwind client", Said::trouble("Signed out"))
  };
  let refused = Given {
    naming: Some(Some(TAKEN)),
    ..out.clone()
  };
  let heard = Heard::default();
  let heading = heading(
    "codex",
    "Codex",
    Said::quiet("Not installed"),
    Some(Help::HowToInstall),
    &heard,
  );
  let mut shown = with_heading(SETTINGS, heading, heard, [model, out]);
  let screen = &mut shown.screen;
  for (id, top) in [("codex", 8.0), ("personal", 44.0), ("client", 80.0)] {
    let line = screen.bounds(id);
    assert_eq!(
      (line.x, line.y, line.width, line.height),
      (0.0, top, 800.0, 36.0),
      "{id}"
    );
  }
  for (id, end) in [
    ("how-to-install-codex", 784.0),
    ("model-personal", 760.0),
    ("sign-in-client", 760.0),
    ("options-personal", 784.0 + AROUND_THE_SYMBOL),
  ] {
    let button = screen.bounds(id);
    assert_eq!((button.x + button.width, button.height), (end, 28.0), "{id}");
  }
  shown.accounts[1].update(|account| account.naming = Some(None));
  screen.settle();
  let field = screen.bounds("name-client");
  assert_eq!((field.x, field.y, field.width, field.height), (36.0, 86.0, 240.0, 24.0));
  assert!(screen.is_there("sign-in-client") && !screen.shows("Signed out"));
  shown.accounts[1].set(refused);
  screen.settle();
  let field = screen.bounds("name-client");
  assert_eq!((field.x, field.width), (36.0, 240.0));
  assert!(screen.shows(TAKEN));
  assert!(!screen.is_there("sign-in-client") && screen.is_there("options-client"));
}

#[test]
fn accounts_give_up_the_empty_room_beside_a_name_before_anything_is_cut() {
  let model = "Opus 5.6 High";
  let account = |id, name| Given {
    model: Some(model.to_owned()),
    ..given(id, name, limited())
  };
  let accounts = || [account("personal", "Personal"), account("client", "Northwind client")];
  let wide = shown(SETTINGS, accounts()).screen.bounds("model-personal").width;
  let mut shown = shown((576, 400), accounts());
  let screen = &mut shown.screen;
  assert_eq!(screen.bounds("model-personal").width, wide);
  let line = screen.bounds("personal");
  let at = (180.0, line.y + line.height / 2.0);
  let limit = "Max plan. Reached its limit, back at 16:00";
  assert_eq!(
    times_shown_after_resting_at(screen, at, limit),
    2,
    "no tooltip says it again"
  );
  let line = screen.bounds("client");
  let at = (60.0, line.y + line.height / 2.0);
  assert_eq!(times_shown_after_resting_at(screen, at, "Northwind client"), 1);
}

#[test]
fn accounts_of_the_first_start_are_a_line_each() {
  let heard = Heard::default();
  let mut screen = {
    let heard = heard.clone();
    Screen::of((560, 300), move |_| {
      let plan = Said::quiet("Max plan");
      let lines = [
        heading("claude", "Claude Code", plan, None, &heard),
        heading(
          "codex",
          "Codex",
          Said::trouble("Signed out"),
          Some(Help::SignIn),
          &heard,
        ),
        heading(
          "deepseek",
          "DeepSeek",
          Said::quiet("No key yet"),
          Some(Help::AddKey),
          &heard,
        ),
      ];
      let lines = lines.map(|agent| Keyed {
        key: agent.id.clone(),
        agent,
      });
      Column::new().id("all").child(first_start_card(lines)).into()
    })
  };
  assert_eq!(screen.bounds("all").height, 132.0);
  for (id, top) in [("claude", 4.0), ("codex", 48.0), ("deepseek", 92.0)] {
    assert_eq!(screen.bounds(id).y, top, "{id}");
  }
  screen.click("sign-in-codex");
  screen.click("add-key-deepseek");
  assert_eq!(heard.take(), ["SignIn of codex", "AddKey of deepseek"]);
}

#[test]
fn accounts_begin_with_a_project_in_the_middle_and_why_it_was_refused() {
  let why = format!("E:\\{} cannot be opened: Access is denied.", "a-long-folder".repeat(12));
  let mut screen = {
    let why = why.clone();
    Screen::of((300, 400), move |_| {
      let button = main("Add project").id("add");
      let heading = first_start_heading("Add a project to begin", "A project is a folder.", button, Some(&why));
      heading.id("heading").into()
    })
  };
  let button = screen.bounds("add");
  assert_eq!(button.x + button.width / 2.0, 150.0);
  let heading = screen.bounds("heading");
  assert!(
    heading.height > button.y + button.height,
    "the reason is below the button"
  );
  assert!(screen.text("heading").contains(&why));
  assert_eq!(screen.sticks_out_of("heading"), [""; 0]);
  let title = screen.painted().into_iter().find_map(|quad| match quad.content {
    QuadContent::Text { text, style, .. } if text.starts_with("Add a project") => Some(style),
    _ => None,
  });
  let (title, drawn) = (title.expect("the title is on the screen"), Type::Large.style());
  assert_eq!((title.font_size, title.weight), (drawn.font_size, drawn.weight));
}

#[test]
fn accounts_say_what_is_pressed_and_nothing_while_they_are_busy() {
  let helps = [
    ("sign-in", Help::SignIn),
    ("cancel", Help::Cancel),
    ("add-account", Help::AddAccount),
    ("add-key", Help::AddKey),
    ("replace-key", Help::ReplaceKey),
    ("how-to-install", Help::HowToInstall),
    ("install", Help::Install),
    ("update", Help::Update),
    ("edit", Help::Edit),
  ];
  let mut shown = shown(SETTINGS, [given("work", "Work", Said::trouble("Signed out"))]);
  let screen = &mut shown.screen;
  for (id, help) in helps {
    shown.accounts[0].update(|account| (account.helps, account.is_busy) = (Some(help), false));
    screen.settle();
    let id = format!("{id}-work");
    screen.wait(DOUBLE);
    screen.click(&id);
    assert_eq!(shown.heard.take(), [format!("{help:?} of work")]);
    shown.accounts[0].update(|account| account.is_busy = true);
    screen.settle();
    screen.click(&id);
    assert_eq!(screen.said(&id, "a11y_busy").as_deref(), Some("true"));
    assert_eq!(shown.heard.take(), [""; 0], "{id}");
  }
}

#[test]
fn accounts_a_long_state_is_cut_and_whole_under_the_pointer() {
  let why = "Ollama in the studio cannot be reached at 192.168.1.20:11434. Is it running, and does it listen for \
             other computers too?";
  let long = Given {
    model: Some("qwen3-coder:30b".to_owned()),
    ..given("studio", "Main", Said::trouble(why))
  };
  let plan = Said::quiet("Max plan").under_the_pointer("ada@ferry-times.example");
  let cut = Said::trouble(why).under_the_pointer("ada@ferry-times.example");
  let accounts = [
    long,
    given("personal", "Personal", plan),
    given("both", "Both", cut),
    given("short", "Work", Said::quiet("Team plan")),
  ];
  let mut shown = shown((560, 400), accounts);
  let screen = &mut shown.screen;
  assert_eq!(screen.sticks_out_of("all"), [""; 0]);
  let mut at = |id: &str| {
    let line = screen.bounds(id);
    (180.0, line.y + line.height / 2.0)
  };
  let (long, plan, both, short) = (at("studio"), at("personal"), at("both"), at("short"));
  assert_eq!(screen.texts().matches(why).count(), 2);
  assert!(!screen.shows("ada@"));
  assert_eq!(times_shown_after_resting_at(screen, long, why), 3);
  assert_eq!(times_shown_after_resting_at(screen, short, "Team plan"), 1);
  assert_eq!(times_shown_after_resting_at(screen, plan, "ada@ferry-times.example"), 1);
  assert_eq!(screen.texts().matches("Max plan").count(), 1);
  assert_eq!(times_shown_after_resting_at(screen, both, "ada@ferry-times.example"), 1);
  assert_eq!(screen.texts().matches(why).count(), 3);
}

#[test]
fn accounts_are_renamed_in_their_row() {
  let mut shown = shown(
    SETTINGS,
    [
      given("personal", "Personal", Said::quiet("Max plan")),
      given("client", "Client", limited()),
    ],
  );
  let screen = &mut shown.screen;
  screen.click("options-client");
  screen.settle();
  assert!(screen.is_there("rename"));
  screen.key("Escape");
  screen.settle();
  shown.accounts[1].update(|account| account.naming = Some(None));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("name-client"));
  screen.write("Work");
  screen.key("Enter");
  assert_eq!(shown.heard.take(), ["saves Work"]);
  shown.accounts[1].update(|account| account.naming = Some(Some(TAKEN)));
  screen.settle();
  assert_eq!(screen.value("name-client"), "Work");
  assert_eq!(screen.said("name-client", "a11y_description").as_deref(), Some(TAKEN));
  let (field, line) = (screen.bounds("name-client"), screen.bounds("client"));
  assert!(line.height >= 46.0 && field.y > line.y + 8.0, "{line:?}");
  screen.key("Escape");
  assert_eq!(shown.heard.take(), ["cancels"]);
  shown.accounts[1].update(|account| account.naming = None);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("options-client"));
  screen.key("Enter");
  screen.settle();
  assert!(
    screen.is_there("rename"),
    "the button has the focus and no key opens its menu"
  );
}

#[test]
fn accounts_a_name_that_is_being_changed_has_the_ink_of_the_theme() {
  for refused in [None, Some(TAKEN)] {
    let named = Given {
      naming: Some(refused),
      ..given("client", "Client", limited())
    };
    let mut paper = Paper(shown(SETTINGS, [named]).screen);
    paper.hold_still();
    for theme in [Theme::Light, Theme::Dark, Theme::Light] {
      paper.theme.set(theme);
      paper.rest();
      assert_eq!(
        paper.ink("name-client"),
        rgb(Shade::Text, theme),
        "{theme:?} {refused:?}"
      );
      let edge = refused.map_or(Shade::Focus, |_| Shade::Attention);
      assert_eq!(paper.edge("name-client"), Some(edge.value(theme)));
    }
  }
}

#[test]
fn accounts_are_orange_only_where_something_is_wrong() {
  for (said, shade) in [
    (Said::quiet("Max plan"), Shade::Soft),
    (Said::waits("Checking"), Shade::Soft),
    (Said::trouble("Signed out"), Shade::Attention),
  ] {
    let heard = Heard::default();
    let heading = AgentHeading {
      refused: Some("The runner has stopped.".to_owned()),
      ..heading("codex", "Codex", said.clone(), Some(Help::SignIn), &heard)
    };
    let account = Given {
      helps: Some(Help::SignIn),
      refused: Some("The runner has stopped.".to_owned()),
      ..given("client", "Client", said)
    };
    let mut paper = Paper(with_heading(SETTINGS, heading, heard, [account]).screen);
    paper.hold_still();
    for theme in both() {
      paper.theme.set(theme);
      paper.rest();
      for button in ["sign-in-codex", "sign-in-client"] {
        assert_eq!(ink_before(&mut paper, button), rgb(shade, theme), "{button} {theme:?}");
        assert_eq!(
          ink_below(&mut paper, button),
          rgb(Shade::Attention, theme),
          "{button} {theme:?}"
        );
      }
    }
  }
}

#[test]
fn accounts_leave_the_focus_to_what_was_pressed_instead_of_the_field() {
  let mut shown = shown(
    SETTINGS,
    [
      given("personal", "Personal", Said::quiet("Max plan")),
      Given {
        naming: Some(None),
        ..given("client", "Client", limited())
      },
    ],
  );
  let screen = &mut shown.screen;
  screen.write("Work");
  screen.click("options-personal");
  screen.settle();
  assert_eq!(shown.heard.take(), ["saves Work"]);
  shown.accounts[1].update(|account| account.naming = None);
  screen.settle();
  assert_ne!(screen.focus().as_deref(), Some("options-client"));
}

#[test]
fn accounts_are_gone_through_with_the_keyboard() {
  let model = Given {
    model: Some("Opus 5.6 High".to_owned()),
    ..given("personal", "Personal", limited())
  };
  let out = Given {
    helps: Some(Help::SignIn),
    ..given("client", "Northwind client", Said::trouble("Signed out"))
  };
  let heard = Heard::default();
  let edited = heading(
    "router",
    "OpenRouter",
    Said::quiet("openrouter.ai"),
    Some(Help::Edit),
    &heard,
  );
  let mut shown = with_heading(SETTINGS, edited, heard, [model, out]);
  let screen = &mut shown.screen;
  let order = [
    "edit-router",
    "model-personal",
    "options-personal",
    "sign-in-client",
    "options-client",
  ];
  for id in order {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.key("Shift+Tab");
  screen.key("Enter");
  assert_eq!(shown.heard.take(), ["SignIn of client"]);
  shown.accounts[1].update(|account| account.is_busy = true);
  screen.settle();
  shown.accounts[1].update(|account| (account.helps, account.is_busy) = (Some(Help::Cancel), false));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("cancel-client"));
  shown.accounts[1].update(|account| account.helps = None);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("options-client"));
}

#[test]
fn accounts_keep_the_focus_of_the_pointer_as_well() {
  let out = Given {
    helps: Some(Help::SignIn),
    ..given("client", "Northwind client", Said::trouble("Signed out"))
  };
  let mut shown = shown(SETTINGS, [out]);
  let screen = &mut shown.screen;
  screen.click("sign-in-client");
  for (helps, focus) in [
    (Some(Help::Cancel), "cancel-client"),
    (Some(Help::SignIn), "sign-in-client"),
    (None, "options-client"),
  ] {
    shown.accounts[0].update(|account| account.helps = helps);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(focus));
  }
}

#[test]
fn accounts_render_alone_when_they_change() {
  let mut shown = shown(
    SETTINGS,
    [
      given("personal", "Personal", Said::quiet("Max plan")),
      given("work", "Work", Said::waits("Checking")),
      given("client", "Client", Said::quiet("Max plan")),
    ],
  );
  let work = shown.accounts[1].clone();
  let renders = shown.screen.renders(|screen| {
    work.update(|account| account.said = Some(Said::quiet("Team plan")));
    screen.settle();
  });
  assert!(shown.screen.shows("Team plan"));
  assert_eq!(renders.get("Account"), Some(&1), "{renders:?}");
  assert_eq!(renders.get("Heading"), None, "{renders:?}");
}

#[test]
fn accounts_fit_into_the_smallest_window_with_all_that_is_long() {
  let name = "Harbour office ".repeat(14);
  let address = format!("{}.example.com", "models-of-the-harbour-office.".repeat(8));
  let long = Given {
    model: Some(name.clone()),
    ..given("model", &name, Said::trouble(&*name))
  };
  let helps = Given {
    helps: Some(Help::ReplaceKey),
    refused: Some(name.clone()),
    ..given("helps", &name, Said::waits(&*name))
  };
  let named = Given {
    naming: Some(None),
    ..helps.clone()
  };
  let refused = Given {
    id: "refused",
    refused: None,
    naming: Some(Some(TAKEN)),
    ..named.clone()
  };
  for width in [396, 440, 800] {
    let heard = Heard::default();
    let heading = AgentHeading {
      refused: Some(name.clone()),
      ..heading("api", &name, Said::quiet(&*address), Some(Help::Edit), &heard)
    };
    let accounts = [
      long.clone(),
      helps.clone(),
      Given {
        id: "named",
        ..named.clone()
      },
      refused.clone(),
    ];
    let mut shown = with_heading((width, 480), heading, heard, accounts);
    let screen = &mut shown.screen;
    assert_eq!(screen.sticks_out_of("all"), [""; 0], "{width}");
    for id in ["model-model", "replace-key-helps"] {
      assert_eq!(right(screen, id), width as f32 - 40.0, "{width}: {id}");
    }
    assert!(screen.bounds("name-refused").width >= 100.0, "{width}");
    let high = screen.bounds("refused").height;
    assert!(high < 140.0, "the reason has no room in {width}: it is {high} high");
  }
}

#[test]
fn accounts_cut_a_long_text_before_a_short_one() {
  let model = |said| Given {
    model: Some("Opus 5.6 High".to_owned()),
    ..given("personal", "Personal", said)
  };
  let address = format!("{}.example.com", "models-of-the-harbour-office.".repeat(8));
  let mut widths = Vec::new();
  for (width, said) in [
    (800, Said::quiet("Max plan")),
    (440, Said::quiet("Max plan")),
    (800, Said::trouble(TAKEN.repeat(3))),
  ] {
    let heard = Heard::default();
    let heading = heading("api", "OpenRouter", Said::quiet(&*address), Some(Help::Edit), &heard);
    let mut shown = with_heading((width, 480), heading, heard, [model(said)]);
    let screen = &mut shown.screen;
    assert_eq!(screen.sticks_out_of("all"), [""; 0]);
    widths.push(screen.bounds("model-personal").width);
    let name = screen.bounds("api");
    screen.click_at(60.0, name.y + 18.0, MouseButton::Left, 0);
    screen.wait(REST);
    assert_eq!(
      screen.texts().matches("OpenRouter").count(),
      1,
      "the name is whole in {width}"
    );
  }
  assert!(widths.iter().all(|width| *width == widths[0]), "{widths:?}");
}

#[test]
fn accounts_write_out_what_a_stranger_hides_in_a_name() {
  let hidden = "Main\u{202e}yek\nof ada";
  let mut shown = shown(SETTINGS, [given("main", hidden, Said::quiet(hidden))]);
  let screen = &mut shown.screen;
  assert_eq!(screen.texts().matches("Main\\u{202E}yek of ada").count(), 2);
  assert_eq!(screen.bounds("main").height, 36.0);
}

#[test]
fn accounts_buttons_name_whose_they_are_and_look_as_before() {
  for (help, id, spoken, seen) in [
    (Help::SignIn, "sign-in", "Sign in to Claude Code, Work", "Sign in"),
    (
      Help::Cancel,
      "cancel",
      "Cancel the sign-in to Claude Code, Work",
      "Cancel",
    ),
    (
      Help::ReplaceKey,
      "replace-key",
      "Replace key of Claude Code, Work",
      "Replace key",
    ),
  ] {
    let work = Given {
      helps: Some(help),
      ..given("work", "Work", Said::trouble("Signed out"))
    };
    let mut shown = shown(SETTINGS, [work]);
    let (screen, id) = (&mut shown.screen, format!("{id}-work"));
    assert_eq!((&*screen.label(&id), &*screen.text(&id)), (spoken, seen));
    shown.accounts[0].update(|account| account.is_busy = true);
    shown.screen.settle();
    assert_eq!(shown.screen.label(&id), spoken);
  }
  let heard = Heard::default();
  let heading = heading(
    "api",
    "OpenRouter",
    Said::quiet("openrouter.ai"),
    Some(Help::Edit),
    &heard,
  );
  let work = given("work", "Work", Said::quiet("Team plan"));
  let mut shown = with_heading(SETTINGS, heading, heard, [work]);
  let screen = &mut shown.screen;
  assert_eq!(
    (&*screen.label("edit-api"), &*screen.text("edit-api")),
    ("Edit OpenRouter", "Edit")
  );
  assert_eq!(screen.label("options-work"), "More for OpenRouter, Work");
  let more = screen.bounds("options-work");
  let middle = (more.x + more.width / 2.0, more.y + more.height / 2.0);
  assert_eq!(times_shown_after_resting_at(screen, middle, "More"), 1);
  assert!(!screen.shows("More for"));
}
