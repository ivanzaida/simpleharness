use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::{ImeEvent, MouseButton};
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::ui::{Button, ButtonSize, MenuKeys};
use simpleharness_ui::agent_menu::{
  self, AfterEnter, Typing, account_on_top, accounts, accounts_on_top, agents, efforts, models, name_field, trouble,
  typed_effort, waiting,
};
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::menu::{Handle, Menu, item, menu, note, search};
use simpleharness_ui::screen::Screen as Seen;
use simpleharness_ui::theme::{Radius, Shade};
use simpleharness_ui::under_box::Opens;

use crate::drawn::{Ground, THEMES, ground, symbols};
use crate::support::Screen;

const WINDOW: (u32, u32) = (900, 600);
const SMALLEST: (u32, u32) = (720, 480);
const PANEL: f32 = 292.0;
const SIGNED_OUT: &str = "This account is signed out.";
const KEY_REFUSED: &str = "DeepSeek doesn’t accept the key of this account.";
const NOT_REACHED: &str =
  "Ollama in the studio cannot be reached at http://192.168.1.20:11434/v1: nobody answers there.";
const NOT_LISTED: &str = "This API doesn’t list its models. Type a name as its provider writes it.";
const BROWSER: &str = "Waiting for your browser";
const MODELS: [&str; 3] = ["mistral-large-3", "mistral-medium-3.5", "qwen3-coder:480b"];

type Heard = Arc<Mutex<Vec<Option<String>>>>;

fn take(heard: &Heard) -> Vec<Option<String>> {
  std::mem::take(&mut heard.lock().unwrap())
}

fn alone(id: &str, part: impl Into<Element>) -> Element {
  Row::new().child(Column::new().id(id).width(PANEL).child(part)).into()
}

fn helps(label: &str) -> [Button; 1] {
  [quiet(label).id("helps").on_click(|_| {})]
}

#[test]
fn agent_menu_says_why_an_account_has_no_models() {
  for (theme, (why, help, height, wide)) in THEMES.into_iter().flat_map(|theme| {
    let drawn = [
      (SIGNED_OUT, "Sign in", 72.0, 59.0),
      (KEY_REFUSED, "Replace key", 92.0, 92.0),
      (NOT_REACHED, "Try again", 112.0, 74.0),
    ];
    drawn.map(|drawn| (theme, drawn))
  }) {
    let mut screen = Screen::in_theme(theme, WINDOW, move |_| {
      let part = trouble(why, helps(help));
      Column::new()
        .background(Shade::Raised)
        .child(alone("trouble", part))
        .into()
    });
    let all = screen.bounds("trouble");
    assert_eq!(all.height, height, "{why}");
    let button = screen.bounds("helps");
    assert_eq!(
      (button.x - all.x, all.y + all.height - button.y, button.height),
      (8.0, 36.0, 28.0)
    );
    assert!((button.width - wide).abs() <= 1.0, "{help} is {} wide", button.width);
    let of_a_button = Ground {
      color: Shade::Raised2.value(theme),
      corner: Radius::Lg.px(),
    };
    assert_eq!(ground(&mut screen, "helps"), Some(of_a_button), "{help}");
    assert!(screen.shows(why) && screen.shows(help));
  }
}

#[derive(Clone, PartialEq)]
struct Broken {
  agent: &'static str,
  account: &'static str,
  why: String,
  helps: &'static str,
}

fn signed_out(why: &str) -> Broken {
  Broken {
    agent: "Codex",
    account: "Northwind client",
    why: why.to_owned(),
    helps: "Sign in",
  }
}

struct Account {
  handle: Handle,
  is_waiting: Signal<bool>,
}

impl Component for Account {
  type Props = Broken;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      is_waiting: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let broken = ctx.props::<Broken>().clone();
    let is_waiting = self.is_waiting.get();
    let turns = {
      let is_waiting = self.is_waiting.clone();
      move |_: lurq::app::events::MouseEvent| is_waiting.update(|is_waiting| *is_waiting = !*is_waiting)
    };
    let stands = match is_waiting {
      true => waiting(BROWSER, [quiet("Cancel").id("cancel").on_click(turns)]),
      false => trouble(&broken.why, [quiet(broken.helps).id("helps").on_click(turns)]),
    };
    let account = menu_button(broken.account).size(ButtonSize::Xs).id("account");
    let menu = menu(&self.handle)
      .id("menu")
      .width(300.0)
      .placement(Placement::TopEnd)
      .back(ctx, "back", broken.agent, [account.into()], || {})
      .child(stands);
    above_the_box(ctx, &self.handle, menu)
  }
}

fn above_the_box(ctx: &mut Ctx, handle: &Handle, menu: Menu) -> Element {
  let height = ctx.window().logical_height();
  Column::new()
    .padding_left(400.0)
    .padding_top(height - 80.0)
    .child(handle.on(menu_button("Claude Code")).id("opens").mount(ctx))
    .child(menu)
    .into()
}

fn account(size: (u32, u32), broken: Broken) -> Screen {
  let mut screen = Screen::of(size, move |ctx| ctx.mount::<Account>(broken.clone()));
  // A menu that still comes in is painted beside its place.
  screen.reduce_motion();
  screen.click("opens");
  screen.settle();
  screen
}

#[test]
fn agent_menu_looks_like_that_of_an_account_that_does_not_work() {
  let refused = Broken {
    agent: "DeepSeek",
    account: "Team",
    why: KEY_REFUSED.to_owned(),
    helps: "Replace key",
  };
  for (name, broken, height) in [
    ("agent-menu-signed-out", signed_out(SIGNED_OUT), 121.0),
    ("agent-menu-key-refused", refused, 141.0),
  ] {
    let mut screen = account(WINDOW, broken);
    assert_eq!(screen.bounds("menu").height, height, "{name}");
    assert_eq!(screen.sticks_out_of("menu"), [""; 0]);
    screen.picture(&format!("{name}-part"));
  }
}

#[test]
fn agent_menu_waits_for_the_browser_where_one_has_pressed() {
  let mut screen = account(WINDOW, signed_out(SIGNED_OUT));
  let (menu, button) = (screen.bounds("menu"), screen.bounds("helps"));
  screen.click("helps");
  screen.settle();
  assert!(screen.shows(BROWSER) && !screen.shows(SIGNED_OUT));
  screen.picture("agent-menu-waiting");
  let (waits, cancel) = (screen.bounds("menu"), screen.bounds("cancel"));
  assert_eq!((waits.y, waits.height), (menu.y, menu.height), "nothing jumps");
  assert_eq!((cancel.x, cancel.y, cancel.height), (button.x, button.y, button.height));
  let words = screen.painted().into_iter().find(|quad| said_by(quad) == Some(BROWSER));
  assert_eq!(words.unwrap().x - waits.x, 34.0);
  screen.click("cancel");
  assert!(screen.shows(SIGNED_OUT) && screen.is_there("menu"));
}

#[test]
fn agent_menu_goes_on_with_the_keys_after_it_was_pressed() {
  let mut screen = account(WINDOW, signed_out(SIGNED_OUT));
  assert_eq!(screen.focus().as_deref(), Some("back"));
  screen.key("Down");
  screen.key("Down");
  for _ in 0..2 {
    assert_eq!(screen.focus().as_deref(), Some("helps"));
    screen.hold("Enter", 5);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("cancel"));
    screen.key("Enter");
    screen.settle();
  }
  screen.key("Esc");
  assert!(!screen.is_there("menu"));
}

#[test]
fn agent_menu_keeps_what_helps_in_view_below_a_sentence_of_any_length() {
  let long = format!("{} The end.", NOT_REACHED.repeat(30));
  let mut screen = account(SMALLEST, signed_out(&long));
  let menu = screen.bounds("menu");
  assert!(menu.y >= 8.0 && menu.y + menu.height < 480.0, "{menu:?}");
  assert!(screen.in_view("back") && screen.in_view("helps"));
  assert_eq!(screen.sticks_out_of("menu"), [""; 0]);
  screen.picture("agent-menu-long-trouble");
  let begins = sentence(&screen);
  screen.key("Down");
  screen.key("Down");
  assert_eq!(sentence(&screen), begins);
  screen.key("Down");
  assert_eq!(sentence(&screen), begins - 40.0, "the keys scroll before they lead on");
  screen.picture("agent-menu-long-trouble-scrolled");
  let mut pressed = 1;
  while screen.focus().as_deref() == Some("agent-menu-why") {
    screen.key("Down");
    pressed += 1;
  }
  assert_eq!(screen.focus().as_deref(), Some("helps"));
  assert!(pressed > 30, "all of it was seen");
  screen.key("Up");
  screen.key("Up");
  let ends = sentence(&screen);
  screen.key("PageUp");
  assert!(sentence(&screen) > ends);
}

#[test]
fn agent_menu_scrolls_a_long_sentence_with_the_wheel_held_down() {
  let mut screen = account(SMALLEST, signed_out(&NOT_REACHED.repeat(30)));
  // In a menu the focus goes with the pointer.
  screen.hover("agent-menu-why");
  let (begins, focused) = (sentence(&screen), screen.focus());
  screen.drag_wheel("agent-menu-why", (0.0, 60.0));
  assert!(sentence(&screen) < begins - 20.0);
  screen.drag_wheel("agent-menu-why", (0.0, -200.0));
  assert_eq!(sentence(&screen), begins);
  assert!(screen.is_there("menu") && !screen.is_pulled());
  assert_eq!(screen.focus(), focused);
}

fn said_by(quad: &Quad) -> Option<&str> {
  match &quad.content {
    QuadContent::Text { text, .. } => Some(text),
    _ => None,
  }
}

fn sentence(screen: &Seen) -> f32 {
  let quads = screen.painted();
  let why = quads
    .iter()
    .find(|quad| said_by(quad).is_some_and(|said| said.starts_with("Ollama")));
  why.unwrap().y
}

struct Model {
  handle: Handle,
  typing: Typing,
  effort: Signal<Option<String>>,
  heard: Heard,
  name: Signal<String>,
  keys: Option<MenuKeys>,
}

#[derive(Clone)]
struct Begins {
  models: Vec<String>,
  effort: Option<&'static str>,
  is_searched: bool,
  after_enter: AfterEnter,
  heard: Heard,
}

impl PartialEq for Begins {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.heard, &other.heard)
  }
}

impl Component for Model {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Begins>().clone();
    let effort = Signal::new(begins.effort.map(str::to_owned));
    let keys = begins.is_searched.then(|| MenuKeys::new(ElementRef::new()));
    let handle = Handle::new(ctx);
    Self {
      typing: Typing::new("effort", &handle),
      handle,
      effort,
      heard: begins.heard,
      name: Signal::new(String::new()),
      keys,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let account = menu_button("Main").size(ButtonSize::Xs).id("account");
    let mut menu = menu(&self.handle)
      .id("menu")
      .width(300.0)
      .placement(Placement::TopEnd)
      .back(ctx, "back", "Northwind gateway", [account.into()], || {});
    if let Some(keys) = &self.keys {
      menu = menu.keeps_focus(keys).child(
        self
          .typing
          .beside(search("Search models", &self.name, keys).id("search")),
      );
    }
    let query = self.name.get();
    let mut models = ctx.props::<Begins>().models.clone();
    models.retain(|name| name.contains(&query));
    let models = models.into_iter().map(|name| {
      let (heard, id) = (self.heard.clone(), name.clone());
      let chosen = move || heard.lock().unwrap().push(Some(name.clone()));
      item(&id).id(&*id).on_select(chosen)
    });
    let save = {
      let (heard, effort) = (self.heard.clone(), self.effort.clone());
      move |typed: Option<String>| {
        heard.lock().unwrap().push(typed.clone());
        effort.set(typed);
      }
    };
    let (effort, after_enter) = (self.effort.get(), ctx.props::<Begins>().after_enter);
    let effort = typed_effort(ctx, &self.typing, effort.as_deref(), after_enter, save);
    let menu = menu.lines(models).child(note(NOT_LISTED)).separator().item(effort);
    above_the_box(ctx, &self.handle, menu)
  }
}

fn model(effort: Option<&'static str>, is_searched: bool) -> (Screen, Heard) {
  model_of(MODELS.map(str::to_owned).to_vec(), effort, is_searched)
}

fn model_of(models: Vec<String>, effort: Option<&'static str>, is_searched: bool) -> (Screen, Heard) {
  opened(Begins {
    models,
    effort,
    is_searched,
    after_enter: AfterEnter::MenuStays,
    heard: Heard::default(),
  })
}

fn opened(begins: Begins) -> (Screen, Heard) {
  let heard = begins.heard.clone();
  let mut screen = Screen::of(WINDOW, move |ctx| ctx.mount::<Model>(begins.clone()));
  screen.click("opens");
  screen.settle();
  (screen, heard)
}

/// Without its symbol, which is a letter of a font of its own.
fn effort(screen: &Seen) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  screen.text("effort").replace(is_symbol, "").trim_end().to_owned()
}

#[test]
fn agent_menu_shows_the_effort_and_a_field_for_it() {
  let (mut screen, heard) = model(None, false);
  screen.picture("agent-menu-part-typed-model");
  let (menu, line) = (screen.bounds("menu"), screen.bounds("effort"));
  assert_eq!((line.width, line.height), (PANEL, 28.0));
  assert_eq!(effort(&screen), "Effort Default");
  assert_eq!(said(&mut screen), ("Effort".into(), Some("Default".into())));
  let pencil = symbols(&mut screen, "effort")[0];
  assert!((pencil.left - 272.0).abs() < 1.0 && pencil.size == 12.0, "{pencil:?}");

  screen.click("effort");
  screen.settle();
  screen.write("hig");
  screen.picture("agent-menu-part-effort");
  assert_eq!(screen.bounds("menu"), menu, "nothing moves");
  let field = screen.bounds("effort-field");
  assert_eq!((field.x - line.x, field.y - line.y), (164.0, 2.0));
  assert_eq!((field.width, field.height), (120.0, 24.0));
  let drawn = Ground {
    color: Shade::Frame.value(THEMES[0]),
    corner: Radius::Md.px(),
  };
  assert_eq!(ground(&mut screen, "effort-field"), Some(drawn));
  let of_the_line = ground(&mut screen, "effort").map(|ground| ground.color);
  assert!(
    of_the_line.is_none_or(|color| color == Shade::Raised.value(THEMES[0])),
    "{of_the_line:?}"
  );
  screen.write("h");
  screen.key("Enter");
  screen.settle();
  assert_eq!(take(&heard), [Some("high".to_owned())]);
  assert_eq!(effort(&screen), "Effort high");
  assert_eq!(said(&mut screen), ("Effort".into(), Some("high".into())));
  assert_eq!(screen.bounds("menu"), menu);
}

fn said(screen: &mut Seen) -> (String, Option<String>) {
  (screen.label("effort"), screen.said("effort", "a11y_description"))
}

#[test]
fn agent_menu_saves_the_effort_with_enter_and_on_leaving_the_field() {
  let (mut screen, heard) = model(Some("high"), false);
  screen.click("effort");
  assert_eq!(
    (screen.value("effort-field"), screen.focus()),
    ("high".into(), Some("effort-field".into()))
  );
  screen.write("  max ");
  assert_eq!(take(&heard), [], "nothing is saved while one types");
  screen.key("Enter");
  screen.settle();
  assert_eq!(take(&heard), [Some("max".to_owned())]);
  assert_eq!(screen.focus().as_deref(), Some("effort"));

  screen.key("Enter");
  screen.key("Delete");
  screen.click("account");
  screen.settle();
  assert_eq!(take(&heard), [None], "an emptied field is the default");
  assert_eq!(effort(&screen), "Effort Default");

  screen.click("effort");
  screen.write("low");
  screen.click_at(20.0, 20.0, MouseButton::Left, 1);
  screen.settle();
  assert!(!screen.is_there("menu"));
  assert_eq!(take(&heard), [Some("low".to_owned())]);
  screen.click("opens");
  screen.settle();
  assert_eq!(effort(&screen), "Effort low");

  screen.click("effort");
  screen.write("medium");
  screen.key("Tab");
  screen.settle();
  assert_eq!(take(&heard), [Some("medium".to_owned())]);
  assert!(!screen.is_there("menu"), "Tab leaves every menu");
}

#[test]
fn agent_menu_saves_the_effort_with_a_press_beside_the_field() {
  for is_searched in [false, true] {
    let (mut screen, heard) = model(None, is_searched);
    let line = screen.bounds("effort");
    let beside = [("account", Some("account")), ("note", is_searched.then_some("search"))];
    for (typed, (pressed, focused)) in ["low", "high"].into_iter().zip(beside) {
      screen.click("effort");
      screen.write(typed);
      match pressed {
        "note" => screen.click_at(line.x + 100.0, line.y - 20.0, MouseButton::Left, 1),
        pressed => screen.click(pressed),
      }
      screen.settle();
      assert_eq!(take(&heard), [Some(typed.to_owned())], "{pressed}");
      assert!(screen.is_there("menu") && !screen.is_there("effort-field"));
      assert_eq!(screen.focus().as_deref(), focused, "{pressed}");
    }
  }
}

#[test]
fn agent_menu_goes_on_with_the_effort_while_the_pointer_moves() {
  for is_searched in [false, true] {
    let (mut screen, heard) = model(None, is_searched);
    screen.click("effort");
    screen.write("hi");
    let line = screen.bounds("effort");
    for id in ["mistral-large-3", "back", "account", "qwen3-coder:480b", "effort-field"] {
      screen.hover(id);
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some("effort-field"), "over {id}");
    }
    for from_the_edge in [2.0, 20.0] {
      screen.hover("mistral-large-3");
      let (x, y) = (line.x + from_the_edge, line.y + 14.0);
      screen.hover_at(x, y);
      assert_eq!(screen.focus().as_deref(), Some("effort-field"));
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some("effort-field"), "it is its own line");
    }
    screen.write("gh");
    assert_eq!(screen.value("effort-field"), "high");
    assert_eq!(take(&heard), []);
    screen.hover("mistral-medium-3.5");
    screen.key("Enter");
    screen.settle();
    assert_eq!(take(&heard), [Some("high".to_owned())]);
    assert_eq!(
      screen.focus().as_deref(),
      Some(if is_searched { "search" } else { "effort" })
    );
    if !is_searched {
      screen.hover("mistral-large-3");
      assert_eq!(screen.focus().as_deref(), Some("mistral-large-3"));
    }
  }
}

#[test]
fn agent_menu_saves_the_effort_before_a_model_is_chosen() {
  for is_searched in [false, true] {
    let (mut screen, heard) = model(None, is_searched);
    screen.click("effort");
    screen.write("high");
    screen.click("mistral-medium-3.5");
    screen.settle();
    assert_eq!(
      take(&heard),
      ["high", "mistral-medium-3.5"].map(|said| Some(said.to_owned()))
    );
    assert!(!screen.is_there("menu"));
    assert_eq!(screen.focus().as_deref(), Some("opens"));
  }
}

fn scrolled(is_searched: bool) -> (Screen, Heard) {
  let (mut screen, heard) = model_of(many(), None, is_searched);
  screen.scroll("devstral-1", 310.0);
  (screen, heard)
}

fn many() -> Vec<String> {
  (1..=30).map(|number| format!("devstral-{number}")).collect()
}

fn in_view(screen: &mut Screen) -> Vec<(String, (f32, f32))> {
  let seen = many().into_iter().filter(|id| screen.in_view(id)).collect::<Vec<_>>();
  seen
    .into_iter()
    .map(|id| (id.clone(), screen.bounds(&id).center()))
    .collect()
}

#[test]
fn agent_menu_chooses_the_model_that_was_pressed_in_a_long_list() {
  for is_searched in [false, true] {
    let (mut screen, heard) = scrolled(is_searched);
    let seen = in_view(&mut screen);
    screen.click("effort");
    screen.write("high");
    let (model, (x, y)) = seen[3].clone();
    assert_ne!(model, "devstral-4", "it is scrolled");
    screen.click_at(x, y, MouseButton::Left, 1);
    screen.settle();
    assert_eq!(take(&heard), [Some("high".to_owned()), Some(model)]);
    assert!(!screen.is_there("menu"));
  }
}

#[test]
fn agent_menu_leaves_a_long_list_where_it_is_as_the_effort_is_saved() {
  for is_searched in [false, true] {
    let (mut screen, heard) = scrolled(is_searched);
    let seen = in_view(&mut screen);
    screen.click("effort");
    screen.write("low");
    screen.click("account");
    screen.settle();
    assert_eq!(take(&heard), [Some("low".to_owned())]);
    assert_eq!(in_view(&mut screen), seen, "after a press beside it");

    screen.click("effort");
    screen.write("high");
    let (model, (x, y)) = seen[3].clone();
    screen.hover_at(x, y);
    screen.key("Enter");
    screen.settle();
    assert_eq!(take(&heard), [Some("high".to_owned())]);
    assert_eq!(in_view(&mut screen), seen, "after Enter");
    if is_searched {
      screen.key("Enter");
      screen.settle();
      assert_eq!(take(&heard), [Some(model)], "it is the line that stands out");
    }
  }
}

#[test]
fn agent_menu_keeps_the_effort_that_was_not_changed() {
  let (mut screen, heard) = model(Some("high"), false);
  for typed in ["high", " high "] {
    screen.click("effort");
    screen.write(typed);
    screen.key("Enter");
    screen.settle();
  }
  screen.click("effort");
  screen.click("account");
  screen.settle();
  assert_eq!(take(&heard), []);
}

#[test]
fn agent_menu_stays_open_when_esc_leaves_the_effort() {
  for is_searched in [false, true] {
    let (mut screen, heard) = model(Some("high"), is_searched);
    let menu = screen.bounds("menu");
    screen.click("effort");
    screen.write("max");
    screen.key("Esc");
    screen.settle();
    assert_eq!(screen.bounds("menu"), menu);
    assert_eq!(effort(&screen), "Effort high");
    assert_eq!(
      screen.focus().as_deref(),
      Some(if is_searched { "search" } else { "effort" })
    );
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("menu"));
    assert_eq!(take(&heard), []);
  }
}

#[test]
fn agent_menu_leads_to_the_effort_with_the_keys_alone() {
  for is_searched in [false, true] {
    let (mut screen, heard) = model(None, is_searched);
    if is_searched {
      screen.click("search");
      screen.key("Up");
    } else {
      screen.key("End");
      screen.key("Up");
      screen.key("Down");
    }
    screen.hold("Enter", 5);
    screen.settle();
    assert_eq!(
      screen.focus().as_deref(),
      Some("effort-field"),
      "a held Enter does not save at once"
    );
    screen.write("high");
    screen.key("Left");
    screen.key("Home");
    screen.write("x");
    assert_eq!(screen.value("effort-field"), "xhigh");
    screen.key("Enter");
    screen.settle();
    assert_eq!(take(&heard), [Some("xhigh".to_owned())]);
    assert!(screen.is_there("menu") && !screen.is_there("effort-field"));
    screen.key("Enter");
    screen.settle();
    assert_eq!(
      screen.value("effort-field"),
      "xhigh",
      "Enter is for the same line again"
    );
  }
}

#[test]
fn agent_menu_closes_with_an_effort_that_is_taken_with_enter() {
  for is_searched in [false, true] {
    let (mut screen, heard) = opened(Begins {
      models: MODELS.map(str::to_owned).to_vec(),
      effort: Some("low"),
      is_searched,
      after_enter: AfterEnter::MenuCloses,
      heard: Heard::default(),
    });
    for (typed, saved) in [("high", Some("high")), ("high", None)] {
      screen.click("effort");
      screen.write(typed);
      screen.key("Enter");
      screen.settle();
      assert!(!screen.is_there("menu"), "{typed} is taken");
      assert_eq!(screen.focus().as_deref(), Some("opens"));
      assert_eq!(take(&heard), Vec::from_iter(saved.map(|saved| Some(saved.to_owned()))));
      screen.click("opens");
      screen.settle();
      assert_eq!(effort(&screen), "Effort high");
      assert!(!screen.is_there("effort-field"));
    }
  }
}

#[test]
fn agent_menu_leaves_the_keys_of_a_word_being_composed_alone() {
  let (mut screen, heard) = model(None, false);
  screen.click("effort");
  let cursor = Some((2, 2));
  screen.compose(ImeEvent::Preedit {
    text: "高".into(),
    cursor,
  });
  screen.key("Enter");
  assert!(screen.is_there("effort-field") && take(&heard).is_empty());
  screen.compose(ImeEvent::Commit("高".into()));
  screen.key("Enter");
  assert_eq!(take(&heard), [Some("高".to_owned())]);
}

#[test]
fn agent_menu_cuts_an_effort_of_any_length() {
  let long = "xhigh-".repeat(40);
  for effort in [&*long.leak(), "مرتفع جدا\u{202e}hgih\nsecond"] {
    let (mut screen, _) = model(Some(effort), false);
    let line = screen.bounds("effort");
    assert_eq!((line.width, line.height), (PANEL, 28.0), "{effort}");
    assert!(!screen.text("effort").contains('\n'), "it stands in one line");
    assert_eq!(screen.sticks_out_of("menu"), [""; 0]);
    assert!((symbols(&mut screen, "effort")[0].left - 272.0).abs() < 1.0);
    screen.picture(&format!("agent-menu-long-effort-{}", effort.is_ascii()));
  }
}

#[test]
fn agent_menu_renders_nothing_while_one_types() {
  let (mut screen, _) = model(None, false);
  screen.click("effort");
  screen.settle();
  let renders = screen.renders(|screen| screen.write("max"));
  assert!(renders.is_empty(), "{renders:?}");
}

#[test]
fn agent_menu_takes_the_first_match_after_an_effort_was_saved() {
  for leaves in ["Enter", "Esc"] {
    let (mut screen, heard) = model(Some("low"), true);
    screen.click("effort");
    screen.write("high");
    screen.key(leaves);
    screen.settle();
    take(&heard);
    screen.write("medium");
    screen.settle();
    screen.key("Enter");
    screen.settle();
    assert_eq!(take(&heard), [Some("mistral-medium-3.5".to_owned())], "after {leaves}");
    assert!(!screen.is_there("menu"));
  }
}

const NORTHWIND: &str = "Northwind client of the harbour office";

fn among_others(name: &'static str, effort: &'static str, account: &'static str, back: Option<&'static str>) -> Screen {
  let mut screen = Screen::of(WINDOW, move |ctx| {
    let shown = agent_menu::Model {
      agent: "Claude Code",
      name,
      effort: Some(effort),
      account,
      back,
    };
    let line = agent_menu::model(ctx, shown).id("line").checked(true);
    Column::new().width(PANEL).child(line).into()
  });
  screen.settle();
  screen
}

fn at(screen: &Screen, said: &str) -> Quad {
  let quad = screen.painted().into_iter().find(|quad| said_by(quad) == Some(said));
  quad.unwrap_or_else(|| panic!("nothing says {said:?}"))
}

#[test]
fn agent_menu_shows_a_model_among_others_alike_whether_it_is_used_up() {
  let mut free = among_others("Opus 5.6", "High", "Work", None);
  let mut used_up = among_others("Opus 5.6", "High", "Work", Some("back at 16:00"));
  for screen in [&mut free, &mut used_up] {
    let line = screen.bounds("line");
    assert_eq!((line.width, line.height), (PANEL, 28.0));
    let tick = symbols(screen, "line")[0];
    assert_eq!((tick.left, tick.top, tick.size), (270.0, 7.0, 14.0));
    let name = at(screen, "Opus 5.6");
    assert_eq!((name.x, name.y + name.height / 2.0), (32.0, 14.0));
    assert_eq!(screen.label("line"), "Opus 5.6");
    assert_eq!(screen.said("line", "a11y_checked").as_deref(), Some("true"));
  }
  assert!(used_up.shows(", back at 16:00"));
  assert!(!free.shows("back"));
}

#[test]
fn agent_menu_cuts_the_names_of_a_model_among_others_and_never_its_time() {
  let long: &str = "very-long-name-of-a-model-".repeat(8).leak();
  for (name, account) in [
    ("Opus 5.6", "Work"),
    (long, "Work"),
    ("Opus 5.6", NORTHWIND),
    (long, long),
    ("نموذج طويل", "حساب العمل"),
  ] {
    let mut screen = among_others(name, "Extra high", account, Some("back on Monday at 09:00"));
    let line = screen.bounds("line");
    assert_eq!((line.width, line.height), (PANEL, 50.0), "{name}");
    assert_eq!(screen.sticks_out_of("line"), [""; 0], "{name}");
    let (effort, time) = (at(&screen, "Extra high"), at(&screen, ", back on Monday at 09:00"));
    assert!(time.y > effort.y, "it stands below, where it has room");
    assert!((time.x + time.width - 262.0).abs() < 1.0, "{}", time.x + time.width);
    screen.picture(&format!("agent-menu-model-{}-{}", name.len(), account.len()));
  }
}

#[test]
fn agent_menu_keeps_the_account_of_a_model_on_its_line() {
  let long: &str = "very-long-name-of-a-model-".repeat(8).leak();
  let whole = at(
    &among_others("Opus 5.6", "High", "Northwind client", None),
    "Northwind client",
  )
  .width;
  for (name, account) in [
    ("claude-opus-5-6-20260915", "Northwind client"),
    (long, "Northwind client"),
    (long, long),
    ("Opus 5.6", long),
    ("نموذج طويل", "حساب العمل"),
  ] {
    let mut screen = among_others(name, "Extra high", account, None);
    let line = screen.bounds("line");
    assert_eq!((line.width, line.height), (PANEL, 28.0), "{name}");
    assert_eq!(screen.sticks_out_of("line"), [""; 0], "{name}");
    if account == "Northwind client" {
      let own = at(&screen, account);
      assert!((own.width - whole).abs() < 0.5, "the name of the model gives way");
      assert!((own.x + own.width - 262.0).abs() < 1.0, "{}", own.x + own.width);
    }
    let named = screen.painted().into_iter().find(|quad| (quad.x - 32.0).abs() < 0.5);
    assert!(named.unwrap().width > 30.0, "one sees which model it is");
    screen.picture(&format!(
      "agent-menu-model-on-one-line-{}-{}",
      name.len(),
      account.len()
    ));
  }
}

struct Named {
  handle: Handle,
  account: Handle,
  typing: Typing,
  name: Signal<String>,
  keys: MenuKeys,
}

impl Component for Named {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let handle = Handle::new(ctx);
    Self {
      typing: Typing::new("effort", &handle),
      handle,
      account: Handle::new(ctx),
      name: Signal::new(String::new()),
      keys: MenuKeys::new(ElementRef::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let account = account_on_top(ctx, "account", "Main", &self.account, &self.keys);
    let accounts = accounts_on_top(&self.account).id("accounts").item(item("Main"));
    let field = name_field("Name of the model", &self.name, &self.keys)
      .id("name")
      .below(&self.account);
    let menu = agents(&self.handle)
      .id("menu")
      .back(ctx, "back", "Northwind gateway", [account, accounts.into()], || {})
      .keeps_focus(&self.keys)
      .child(self.typing.beside(field))
      .separator()
      .lines(MODELS.map(|name| item(name).id(name)))
      .separator()
      .item(typed_effort(ctx, &self.typing, None, AfterEnter::MenuStays, |_| {}));
    above_the_box(ctx, &self.handle, menu)
  }
}

#[test]
fn agent_menu_begins_in_the_field_for_the_name_of_a_model() {
  let mut screen = Screen::of(WINDOW, |ctx| ctx.mount::<Named>(()));
  screen.click("opens");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("name"));
  assert_eq!(screen.label("name"), "Name of the model");
  screen.picture("agent-menu-name-field");

  screen.key("Left");
  assert_eq!(screen.focus().as_deref(), Some("account"), "Tab would close the menu");
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("accounts"));
  screen.key("Esc");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("account"));
  screen.key("Down");
  assert_eq!(screen.focus().as_deref(), Some("name"));

  screen.write("devstra");
  screen.key("Left");
  assert_eq!(
    screen.focus().as_deref(),
    Some("name"),
    "in a name it is for the letters"
  );
  screen.key("End");
  screen.write("l");
  assert_eq!(screen.value("name"), "devstral");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("menu"));
  screen.click("opens");
  screen.settle();
  assert_eq!(screen.value("name"), "");
}

struct Hangs {
  handle: Handle,
}

type Fills = fn(&Handle) -> Menu;

#[derive(Clone)]
struct Kind(Fills);

impl PartialEq for Kind {
  fn eq(&self, other: &Self) -> bool {
    std::ptr::fn_addr_eq(self.0, other.0)
  }
}

impl Component for Hangs {
  type Props = Kind;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Kind(fills) = ctx.props::<Kind>().clone();
    let button = self.handle.on(menu_button("Opus 5.6 High")).id("opens");
    Column::new()
      .padding(250.0)
      .child(button.mount(ctx))
      .child(fills(&self.handle).id("menu").item(item("Opus 5.6")))
  }
}

#[test]
fn agent_menu_has_menus_as_wide_as_they_are_drawn() {
  let under: Fills = |handle| accounts(handle, Opens::Below);
  let kinds: [(Fills, f32); 5] = [
    (agents, 300.0),
    (models, 300.0),
    (under, 240.0),
    (accounts_on_top, 220.0),
    (efforts, 160.0),
  ];
  for (fills, width) in kinds {
    let mut screen = Screen::of(WINDOW, move |ctx| ctx.mount::<Hangs>(Kind(fills)));
    screen.reduce_motion();
    screen.click("opens");
    screen.settle();
    assert_eq!(screen.bounds("menu").width, width);
  }
}
