use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness::chat::agent_menu::{AgentMenu, AgentMenuProps};
use simpleharness::chat::models::{ModelMenu, ModelMenuProps};
use simpleharness::chat::under_box::{UnderBox, UnderBoxProps};
use simpleharness::desk::Desk;
use simpleharness::known::{Said, SignInTo};
use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::agent::{Limit, Model};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, With};
use simpleharness_link::settings::{Account, AgentKind, Change};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{FailureKind, Step};
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::message_box::{MessageBox, State};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen;
use simpleharness_ui::theme::Space;

use crate::support::scene::{
  self, CLAUDE, CODEX, CSV, DEEPSEEK, FERRY_TIMES, NORTHWIND, OLLAMA, OPENROUTER, PARSER, PERSONAL, TEAM, time,
};
use crate::support::screen::Screen;
use crate::support::stage::{Held, Reach, Stage};
use crate::support::world::World;

const ALL: Dimension = Dimension::Pct(100.0);
const BEGUN: (u32, u32) = (792, 900);
const SMALLEST: (u32, u32) = (352, 480);

pub const OPUS: &str = "claude-opus-5-6";
pub const GATEWAY: &str = "gateway-main";

fn page(stage: &Stage, size: (u32, u32)) -> Screen<'_> {
  let text = Signal::new(String::new());
  let agent = Arc::new(|ctx: &mut Ctx| {
    let chat = Desk::of(ctx).known.shown().get();
    ctx.mount::<AgentMenu>(AgentMenuProps { chat })
  });
  let on_press = Arc::new(|_| {});
  let mut screen = Screen::of(stage, size, move |ctx| {
    let desk = Desk::of(ctx);
    let chat = desk.known.shown().get();
    let message = MessageBox {
      id: "message".into(),
      text: text.clone(),
      hint: "Ask for a follow-up".to_owned(),
      suggestion: None,
      edits: None,
      pictures: Arc::default(),
      sees_no_pictures: false,
      state: State::Ready,
      delivery: Default::default(),
      agent_works: false,
      focus: desk.places.message_box().clone(),
      caret: Signal::new(None),
      names_files: true,
      names: Signal::new(None),
      agent: agent.clone(),
      on_press: on_press.clone(),
    };
    Column::new()
      .size(ALL, ALL)
      .padding(Space::Lg)
      .spacing(Space::Sm)
      .child(Row::new().flex(1.0))
      .child(Element::from(message))
      .child(ctx.mount::<UnderBox>(UnderBoxProps { chat }))
      .into()
  });
  screen.reduce_motion();
  screen.settle();
  screen
}

fn begun(stage: &Stage) -> Screen<'_> {
  let mut screen = page(stage, BEGUN);
  screen.open(CSV);
  goes_on(&mut screen, with(CLAUDE, OPUS, Some("high")));
  screen
}

fn goes_on(screen: &mut Screen<'_>, with: With) {
  let chat = screen.desk.known.shown().get_untracked();
  chat.chosen.set(Some(with));
  screen.settle();
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = begun(stage);
  press(&mut screen, "agent");
  screen
}

fn press(screen: &mut Screen<'_>, id: &str) {
  // The lines of two pages can lie in the same place.
  screen.wait(DOUBLE);
  screen.click(id);
  screen.settle();
}

fn key(screen: &mut Screen<'_>, key: &str) {
  screen.key(key);
  screen.settle();
}

fn write(screen: &mut Screen<'_>, text: &str) {
  screen.write(text);
  screen.settle();
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Of the lines alone: lurq names the parts of a line after it.
fn ids(screen: &mut Screen<'_>, begin: &str) -> Vec<String> {
  let mut ids = screen.ids(begin);
  ids.retain(|id| {
    let role = screen.said(id, "a11y_role");
    role.is_some_and(|role| role.starts_with("menuitem"))
  });
  ids
}

fn lines(screen: &mut Screen<'_>, begin: &str) -> Vec<String> {
  let ids = ids(screen, begin);
  ids.iter().map(|id| says(screen, id)).collect()
}

fn models(screen: &mut Screen<'_>) -> Vec<String> {
  lines(screen, "model-")
}

fn is_checked(screen: &mut Screen<'_>, id: &str) -> bool {
  screen.said(id, "a11y_checked").as_deref() == Some("true")
}

fn checked(screen: &mut Screen<'_>, begin: &str) -> Vec<String> {
  let ids = ids(screen, begin);
  ids.into_iter().filter(|id| is_checked(screen, id)).collect()
}

pub fn with(account: &str, model: &str, effort: Option<&str>) -> With {
  With {
    account: account.to_owned(),
    model: Some(model.to_owned()),
    effort: effort.map(str::to_owned),
  }
}

fn goes_with(screen: &Screen<'_>) -> Option<With> {
  screen.desk.known.shown().get_untracked().goes_with()
}

fn uses(screen: &Screen<'_>, used: &[With]) {
  screen.desk.known.remembered().used.set(used.into());
}

pub fn used_last() -> [With; 5] {
  [
    with(CLAUDE, OPUS, Some("high")),
    with("claude-gone", OPUS, Some("high")),
    with(CODEX, "gpt-6.3-astra", Some("medium")),
    with(DEEPSEEK, "deepseek-flash", None),
    with(OPENROUTER, "x-ai/grok-5", None),
  ]
}

fn begins_with(stage: &Stage) -> Vec<With> {
  stage.asked(|ask| match ask {
    Ask::Change(Change::AccountModel { account, model, effort }) => Some(With {
      account: account.clone(),
      model: model.clone(),
      effort: effort.clone(),
    }),
    _ => None,
  })
}

fn dialog(screen: &Screen<'_>) -> Option<Dialog> {
  let open = screen.desk.dialogs.all().get_untracked();
  open.first().map(|open| open.dialog().clone())
}

fn model(id: &str, name: &str, efforts: &[&str]) -> Model {
  Model {
    id: id.to_owned(),
    name: name.to_owned(),
    efforts: efforts.iter().map(|effort| (*effort).to_owned()).collect(),
    sees_pictures: None,
    context_window: None,
    limited_as: None,
  }
}

pub fn limit(account: &str, model: Option<&str>, until: Option<&str>) -> Limit {
  Limit {
    account: account.to_owned(),
    model: model.map(str::to_owned),
    ran_as: Vec::new(),
    until: until.map(time),
  }
}

fn refusal(kind: FailureKind, sentence: &str) -> Refusal {
  Refusal {
    kind,
    told: Told::said(sentence),
  }
}

pub fn gateway(world: &mut World) {
  let api = AgentKind::Api {
    name: "Northwind gateway".to_owned(),
    address: "https://models.northwind.example/v1".parse().unwrap(),
    images: false,
  };
  world.settings.accounts.push(Account {
    id: GATEWAY.to_owned(),
    name: "Main".to_owned(),
    agent: api,
    key: Some("gateway-main/key".to_owned()),
    model: Some("mistral-medium-3.5".to_owned()),
    effort: None,
  });
  // So the runner says that an API lists none.
  world.models.insert(GATEWAY.to_owned(), Ok(Vec::new()));
}

fn at_the_gateway(stage: &Stage) -> Screen<'_> {
  stage.change(gateway);
  let mut screen = opened(stage);
  press(&mut screen, "agent-Northwind gateway");
  screen
}

#[test]
fn agent_menu_begins_with_what_was_used_last_and_the_agents() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  assert_eq!(says(&screen, "agent"), "Claude Code Opus 5.6 High");
  uses(&screen, &used_last());
  press(&mut screen, "agent");
  assert_eq!(
    lines(&mut screen, "used-"),
    ["Opus 5.6 High Work", "GPT-6.3-Astra Medium Work", "deepseek-flash Main"]
  );
  assert_eq!(checked(&mut screen, "used-"), [format!("used-{CLAUDE}-{OPUS}")]);
  let agents = ["Claude Code", "Codex", "DeepSeek", "OpenRouter", "Ollama in the studio"];
  assert_eq!(ids(&mut screen, "agent-").len(), agents.len());
  for agent in agents {
    assert_eq!(says(&screen, &format!("agent-{agent}")), agent);
  }
  let (menu, button) = (screen.bounds("agent-menu"), screen.bounds("agent"));
  assert_eq!(menu.width, 300.0);
  assert!(menu.y + menu.height <= button.y, "it stands above the message box");
  assert_eq!(screen.sticks_out_of("agent-menu"), [""; 0]);

  press(&mut screen, &format!("used-{CODEX}-gpt-6.3-astra"));
  assert!(!screen.is_there("agent-menu"));
  assert_eq!(says(&screen, "agent"), "Codex GPT-6.3-Astra Medium");
  assert_eq!(goes_with(&screen), Some(with(CODEX, "gpt-6.3-astra", Some("medium"))));
}

#[test]
fn agent_menu_shows_a_model_once_among_those_used_last() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let used = [
    by_itself(CLAUDE),
    with(CLAUDE, OPUS, Some("low")),
    with(CLAUDE, "claude-fable-5-2", None),
  ];
  uses(&screen, &used);
  press(&mut screen, "agent");
  assert_eq!(lines(&mut screen, "used-"), ["Opus 5.6 High Work", "Fable 5.2 Work"]);
}

#[test]
fn agent_menu_leads_to_the_models_of_an_agent_in_the_same_space() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let below = |screen: &mut Screen<'_>| {
    let menu = screen.bounds("agent-menu");
    (menu.x, menu.y + menu.height)
  };
  let place = below(&mut screen);
  press(&mut screen, "agent-Claude Code");
  assert_eq!(below(&mut screen), place);
  assert_eq!(says(&screen, "account-of-agent"), "Work");
  let first = ["Opus 5.6 default", "Opus 5.5", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5"];
  assert_eq!(models(&mut screen), first);
  assert_eq!(checked(&mut screen, "model-"), [format!("model-{OPUS}")]);
  assert_eq!(says(&screen, "more-models"), "Show more · 4");
  assert_eq!(says(&screen, "effort"), "Effort High");

  press(&mut screen, "more-models");
  assert_eq!(models(&mut screen).len(), 9);
  assert_eq!(says(&screen, "more-models"), "Show less");
  press(&mut screen, "back-to-agents");
  press(&mut screen, "agent-Claude Code");
  assert_eq!(models(&mut screen).len(), 5, "it begins anew");
  key(&mut screen, "Esc");
  press(&mut screen, "agent");
  assert!(screen.is_there("search-models"), "and so does the menu");
}

#[test]
fn agent_menu_takes_no_model_with_a_double_click_on_show_more() {
  let stage = Stage::drawn();
  stage.change(hundreds);
  let mut screen = page(&stage, (792, 400));
  screen.open(CSV);
  let before = with(CLAUDE, OPUS, Some("high"));
  goes_on(&mut screen, before.clone());
  for (more, lines, all) in [("more-models", "model-", 9), ("more-found", "found-", 300)] {
    press(&mut screen, "agent");
    match more {
      "more-found" => write(&mut screen, "maker"),
      _ => press(&mut screen, "agent-Claude Code"),
    }
    screen.wait(DOUBLE);
    screen.hover(more);
    let line = screen.bounds(more);
    let (x, y) = (line.x + line.width / 2.0, line.y + line.height / 2.0);
    let press = |screen: &mut Screen<'_>| {
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
    };
    press(&mut screen);
    press(&mut screen);
    assert_eq!(ids(&mut screen, lines).len(), all);
    assert_eq!(goes_with(&screen).as_ref(), Some(&before));
    screen.wait(DOUBLE);
    press(&mut screen);
    assert!(!screen.is_there("agent-menu"));
    assert_ne!(
      goes_with(&screen).as_ref(),
      Some(&before),
      "a model lies under the pointer"
    );
    goes_on(&mut screen, before.clone());
  }
}

#[test]
fn agent_menu_takes_no_model_with_a_press_made_while_the_list_was_drawn() {
  let stage = Stage::drawn();
  stage.change(hundreds);
  let mut screen = page(&stage, (792, 400));
  screen.open(CSV);
  let before = with(CLAUDE, OPUS, Some("high"));
  for (since_the_first, query, is_drawn) in [
    (DOUBLE / 2, "maker", true),
    (DOUBLE * 3 / 2, "model", true),
    (DOUBLE * 3 / 2, "maker", false),
  ] {
    goes_on(&mut screen, before.clone());
    press(&mut screen, "agent");
    write(&mut screen, query);
    screen.wait(DOUBLE);
    screen.hover("more-found");
    let (x, y) = screen.bounds("more-found").center();
    let press = |screen: &mut screen::Screen| screen.click_at(x, y, MouseButton::Left, 1);
    let press_again = |screen: &mut screen::Screen| screen.pressed_before(DOUBLE * 2 - since_the_first, press);
    if is_drawn {
      screen.frames_take(DOUBLE * 2);
      press(&mut screen);
      screen.frames_take(Duration::ZERO);
      press_again(&mut screen);
    } else {
      screen.before_the_next_frame(|screen| {
        press(screen);
        screen.wait(DOUBLE * 2);
        press_again(screen);
      });
    }
    screen.settle();
    assert_eq!(
      goes_with(&screen).as_ref(),
      Some(&before),
      "{since_the_first:?}, {is_drawn}"
    );
    assert!(screen.is_there("agent-menu"));
    assert_eq!(ids(&mut screen, "found-").len(), 300);
    press(&mut screen);
    screen.settle();
    assert!(!screen.is_there("agent-menu"), "it is on the screen now");
    assert_ne!(goes_with(&screen).as_ref(), Some(&before));
  }
}

#[test]
fn agent_menu_shows_the_chosen_model_also_where_the_list_hides_it() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  goes_on(&mut screen, with(CLAUDE, "claude-sonnet-5", Some("dreaming")));
  assert_eq!(says(&screen, "agent"), "Claude Code Sonnet 5 dreaming");
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  assert_eq!(models(&mut screen).last().unwrap(), "Sonnet 5");
  assert_eq!(checked(&mut screen, "model-"), ["model-claude-sonnet-5"]);
  assert_eq!(says(&screen, "more-models"), "Show more · 3");
  key(&mut screen, "Esc");
  goes_on(&mut screen, with(CLAUDE, "claude-next", None));
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  assert_eq!(models(&mut screen).last().unwrap(), "claude-next", "no list has it");
  assert_eq!(says(&screen, "more-models"), "Show more · 4");
}

#[test]
fn agent_menu_takes_a_model_for_the_next_message_and_the_next_chat() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "model-claude-fable-5-2");
  assert!(!screen.is_there("agent-menu"));
  assert_eq!(says(&screen, "agent"), "Claude Code Fable 5.2 High");
  let fable = with(CLAUDE, "claude-fable-5-2", Some("high"));
  assert_eq!(goes_with(&screen).as_ref(), Some(&fable));
  assert_eq!(begins_with(&stage), [fable]);
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  assert_eq!(models(&mut screen)[..3], ["Opus 5.6", "Opus 5.5", "Fable 5.2 default"]);
  key(&mut screen, "Esc");

  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  assert_eq!(says(&screen, "agent"), "Claude Code Fable 5.2 High");
}

#[test]
fn agent_menu_takes_an_effort_and_what_the_agent_takes_by_itself() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "effort");
  let efforts = ["default", "low", "medium", "high", "xhigh", "max"].map(|effort| format!("effort-{effort}"));
  assert_eq!(ids(&mut screen, "effort-"), efforts);
  assert_eq!(
    lines(&mut screen, "effort-"),
    ["Default", "Low", "Medium", "High", "Extra high", "Max"]
  );
  assert_eq!(checked(&mut screen, "effort-"), ["effort-high"]);
  press(&mut screen, "effort-xhigh");
  assert!(!screen.is_there("agent-menu"), "it closes all of the menu");
  assert_eq!(says(&screen, "agent"), "Claude Code Opus 5.6 Extra high");
  assert_eq!(goes_with(&screen), Some(with(CLAUDE, OPUS, Some("xhigh"))));

  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "effort");
  press(&mut screen, "effort-default");
  assert_eq!(goes_with(&screen), Some(with(CLAUDE, OPUS, None)));
  assert_eq!(says(&screen, "agent"), "Claude Code Opus 5.6");
  assert_eq!(
    begins_with(&stage),
    [with(CLAUDE, OPUS, Some("xhigh")), with(CLAUDE, OPUS, None)]
  );
}

#[test]
fn agent_menu_lets_one_write_at_once_after_a_choice() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  uses(&screen, &used_last());
  let elsewhere = |screen: &mut Screen<'_>| {
    press(screen, "under-box-tools");
    key(screen, "Esc");
    assert_eq!(screen.focus().as_deref(), Some("under-box-tools"));
    press(screen, "agent");
  };
  for steps in [
    &["used-codex-work-gpt-6.3-astra"][..],
    &["agent-Claude Code", "model-claude-fable-5-2"],
    &["agent-Claude Code", "effort", "effort-low"],
  ] {
    elsewhere(&mut screen);
    for step in steps {
      press(&mut screen, step);
    }
    assert!(!screen.is_there("agent-menu"));
    assert_eq!(screen.focus().as_deref(), Some("message-text"), "{steps:?}");
  }
  elsewhere(&mut screen);
  key(&mut screen, "Esc");
  assert!(!screen.is_there("agent-menu"));
  assert_eq!(screen.focus().as_deref(), Some("agent"));
}

#[test]
fn agent_menu_begins_on_the_line_that_is_ticked() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  uses(&screen, &used_last());
  let third = used_last()[2].clone();
  goes_on(&mut screen, third.clone());
  press(&mut screen, "agent");
  assert_eq!(checked(&mut screen, "used-"), ids(&mut screen, "used-")[..1]);
  key(&mut screen, "Enter");
  assert_eq!(goes_with(&screen), Some(third));
}

#[test]
fn agent_menu_leaves_an_effort_that_the_new_model_does_not_know() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let own = world.models.get_mut(CLAUDE).unwrap().as_mut().unwrap();
    own[1].efforts.retain(|effort| effort != "high");
    own[2].efforts.clear();
  });
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "model-claude-opus-5-5");
  assert_eq!(goes_with(&screen), Some(with(CLAUDE, "claude-opus-5-5", None)));
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  assert_eq!(says(&screen, "effort"), "Effort Default");
  press(&mut screen, "model-claude-fable-5-2");
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  assert!(!screen.is_there("effort"), "it has none to choose");
  assert_eq!(
    screen.bounds("more-models").width,
    292.0,
    "and nothing stands in its place"
  );
}

#[test]
fn agent_menu_takes_it_while_an_agent_works() {
  let stage = Stage::drawn();
  let mut screen = page(&stage, BEGUN);
  screen.open(PARSER);
  screen.settle();
  let before = stage.chat(PARSER, |chat| {
    chat.begins(&scene::claude());
    chat.listed.clone()
  });
  screen.settle();
  press(&mut screen, "agent");
  press(&mut screen, "agent-Codex");
  press(&mut screen, "more-models");
  press(&mut screen, "model-gpt-6-sol");
  assert_eq!(goes_with(&screen), Some(with(CODEX, "gpt-6-sol", Some("medium"))));
  assert_eq!(before.id, PARSER);
  let says_of = |ask: &Ask| matches!(ask, Ask::Say { .. } | Ask::Stop(_)).then_some(());
  assert_eq!(stage.asked(says_of), [], "the turn goes on");
}

#[test]
fn agent_menu_shows_another_account_without_choosing_it() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Codex");
  assert_eq!(says(&screen, "account-of-agent"), "Work");
  press(&mut screen, "account-of-agent");
  assert_eq!(
    lines(&mut screen, "show-account-"),
    ["Work", "Northwind client Signed out"]
  );
  assert_eq!(checked(&mut screen, "show-account-"), [format!("show-account-{CODEX}")]);
  assert!(screen.is_there("manage-accounts"));
  key(&mut screen, "Esc");
  press(&mut screen, "back-to-agents");
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "account-of-agent");
  assert_eq!(lines(&mut screen, "show-account-"), ["Personal back at 16:00", "Work"]);
  press(&mut screen, &format!("show-account-{PERSONAL}"));
  assert!(screen.is_there("agent-menu"), "only its models are shown");
  assert_eq!(says(&screen, "account-of-agent"), "Personal");
  assert_eq!(goes_with(&screen).unwrap().account, CLAUDE);
  assert_eq!(
    checked(&mut screen, "model-"),
    [format!("model-{OPUS}")],
    "its chats begin with it"
  );
  assert!(begins_with(&stage).is_empty());
  press(&mut screen, "model-claude-opus-5-5");
  assert_eq!(
    goes_with(&screen),
    Some(with(PERSONAL, "claude-opus-5-5", Some("high")))
  );
}

#[test]
fn agent_menu_leads_from_the_accounts_to_the_settings() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Codex");
  press(&mut screen, "account-of-agent");
  press(&mut screen, "manage-accounts");
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Settings(Page::Agents));
  assert!(!screen.is_there("agent-menu"));
}

#[test]
fn agent_menu_finds_every_model_of_every_account() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  write(&mut screen, "sonnet");
  let own = [
    format!("found-{CLAUDE}-claude-sonnet-5-6"),
    format!("found-{CLAUDE}-claude-sonnet-5-5"),
    format!("found-{CLAUDE}-claude-sonnet-5"),
    format!("found-{PERSONAL}-claude-sonnet-5-6"),
    format!("found-{PERSONAL}-claude-sonnet-5-5"),
    format!("found-{PERSONAL}-claude-sonnet-5"),
    format!("found-{OPENROUTER}-anthropic/claude-sonnet-5.6"),
    format!("found-{OPENROUTER}-anthropic/claude-sonnet-5.5"),
  ];
  assert_eq!(ids(&mut screen, "found-"), own);
  assert_eq!(says(&screen, &own[0]), "Sonnet 5.6 Work");
  assert_eq!(says(&screen, &own[3]), "Sonnet 5.6 Personal , back at 16:00");
  for (query, first) in [
    ("OPUS personal", format!("found-{PERSONAL}-{OPUS}")),
    ("codex sol", format!("found-{CODEX}-gpt-6.2-sol")),
    ("  studio ", format!("found-{OLLAMA}-qwen3-coder:30b")),
  ] {
    write(&mut screen, "");
    screen.key("Home");
    screen.key("Shift+End");
    write(&mut screen, query);
    assert_eq!(ids(&mut screen, "found-").first(), Some(&first), "{query}");
  }
  screen.key("Shift+Home");
  write(&mut screen, "opus");
  assert_eq!(
    checked(&mut screen, "found-"),
    [format!("found-{CLAUDE}-{OPUS}")],
    "the one that goes with the next message"
  );
  screen.key("Shift+Home");
  write(&mut screen, "gpt-9");
  assert!(screen.shows("No model found") && ids(&mut screen, "found-").is_empty());
  key(&mut screen, "Enter");
  assert_eq!(
    screen.focus().as_deref(),
    Some("search-models"),
    "it has nothing to take"
  );
  screen.key("Shift+Home");
  write(&mut screen, "opus 5.5");
  key(&mut screen, "Enter");
  assert_eq!(goes_with(&screen), Some(with(CLAUDE, "claude-opus-5-5", Some("high"))));
  assert!(!screen.is_there("agent-menu"));
}

#[test]
fn agent_menu_finds_a_model_of_claude_code_by_its_version() {
  let stage = Stage::drawn();
  stage.change(|world| scene::takes_default(world, Some("Opus"), Vec::new()));
  let mut screen = begun(&stage);
  goes_on(&mut screen, with(CLAUDE, "opus", None));
  press(&mut screen, "agent");
  let of = |models: &[&str]| -> Vec<String> {
    let accounts = [PERSONAL, CLAUDE].into_iter();
    accounts
      .flat_map(|account| models.iter().map(move |model| format!("found-{account}-{model}")))
      .collect()
  };
  for (query, expected) in [
    ("opus 5.6", of(&["default", "opus"])),
    ("opus", of(&["default", "opus"])),
    ("5.6 claude", of(&["default", "opus", "sonnet"])),
    ("sonnet 5.6 work", vec![format!("found-{CLAUDE}-sonnet")]),
  ] {
    screen.key("Home");
    screen.key("Shift+End");
    write(&mut screen, query);
    let mut found = ids(&mut screen, "found-");
    // OpenRouter has names with a version, too.
    found.retain(|id| !id.contains(OPENROUTER));
    assert_eq!(found, expected, "{query}");
  }
  assert_eq!(says(&screen, &format!("found-{CLAUDE}-sonnet")), "Sonnet 5.6 Work");
}

const FEW_MINUTES: Duration = Duration::from_secs(5 * 60);

fn holds_models(stage: &Stage) -> Held {
  stage.holds_replies(|ask| matches!(ask, Ask::Models(_)))
}

fn lists(stage: &Stage, account: &str, change: impl FnOnce(&mut Vec<Model>)) {
  stage.change(|world| change(world.models.get_mut(account).unwrap().as_mut().unwrap()));
}

fn newer(name: &str, like: &Model) -> Model {
  Model {
    id: name.to_lowercase(),
    name: name.to_owned(),
    ..like.clone()
  }
}

fn has_a_newer_model(stage: &Stage) {
  lists(stage, CODEX, |own| own.insert(0, newer("GPT-6.4-Astra", &own[0])));
}

fn has_a_newer_model_and_lost_another(stage: &Stage) {
  has_a_newer_model(stage);
  lists(stage, CODEX, |own| own.retain(|model| model.id != "gpt-6.2-astra"));
}

fn comes(screen: &mut Screen<'_>, held: Held, account: &str) {
  let list = screen.desk.known.models(account);
  let before = list.get_untracked();
  held.go();
  screen.until("the newer list is there", |_| list.get_untracked() != before);
  screen.settle();
}

fn places(screen: &mut Screen<'_>) -> Vec<String> {
  let ids = [ids(screen, ""), vec!["agent-menu".to_owned(), "model-menu".to_owned()]].concat();
  let there = ids.into_iter().filter(|id| screen.is_there(id)).collect::<Vec<_>>();
  let place = |id: &String| format!("{id} {} {:?}", is_checked(screen, id), screen.bounds(id));
  there.iter().map(place).collect()
}

fn by_itself(account: &str) -> With {
  With {
    account: account.to_owned(),
    model: None,
    effort: None,
  }
}

fn takes_the_first(world: &mut World, account: &str) {
  let mut accounts = world.settings.accounts.iter_mut();
  let own = accounts.find(|own| own.id == account).unwrap();
  (own.model, own.effort) = (None, None);
}

#[test]
fn agent_menu_keeps_the_sent_default_after_an_unsent_model_pick() {
  let stage = Stage::drawn();
  stage.change(|world| takes_the_first(world, CLAUDE));
  let mut screen = Screen::on(&stage);
  screen.awaits_id("message-text");
  screen.settle();
  assert_eq!(goes_with(&screen), Some(by_itself(CLAUDE)));
  screen.write("Find the ferry.");
  key(&mut screen, "Enter");
  screen.awaits_id("message-stop");
  let sent = stage.asked(|ask| match ask {
    Ask::Say { with, .. } => Some(with.clone()),
    _ => None,
  });
  let opus = with(CLAUDE, OPUS, None);
  assert_eq!(sent, std::slice::from_ref(&opus));
  stage.change(|world| {
    let general = &mut world.settings.general;
    general.start_with_last = true;
    general.last = Some(sent[0].clone());
  });
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "model-claude-sonnet-5-6");
  screen.until("the account now starts with Sonnet", |screen| {
    let settings = screen.desk.known.settings().get();
    settings.account(CLAUDE).unwrap().model.as_deref() == Some("claude-sonnet-5-6")
  });
  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  assert_eq!(goes_with(&screen), Some(opus.clone()));
  // A send before the list arrived left the agent's default implicit.
  stage.change(|world| world.settings.general.last = Some(by_itself(CLAUDE)));
  screen.until("the default was implicit", |screen| {
    screen.desk.known.settings().get().general.last == Some(by_itself(CLAUDE))
  });
  assert_eq!(goes_with(&screen), Some(opus));
  let settings = screen.desk.known.settings().get();
  let default = by_itself(CLAUDE).fixed().begun(&settings).unwrap();
  assert_eq!((default.model, default.effort), (None, None));
}

#[test]
fn agent_menu_gets_new_models_while_nothing_in_it_moves() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  goes_on(&mut screen, with(CODEX, "gpt-6.2-sol", None));
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  has_a_newer_model(&stage);

  press(&mut screen, "agent");
  press(&mut screen, "agent-Codex");
  let old = models(&mut screen);
  assert_eq!((old.len(), old[0].as_str()), (5, "GPT-6.3-Astra default"));
  assert!(says(&screen, "more-models").ends_with("4"));
  while screen.focus().as_deref() != Some("model-gpt-6.2-astra") {
    key(&mut screen, "Down");
  }
  let before = places(&mut screen);
  comes(&mut screen, held, CODEX);
  assert!(says(&screen, "more-models").ends_with("5"));
  assert_eq!((models(&mut screen), places(&mut screen)), (old, before));
  assert_eq!(screen.focus().as_deref(), Some("model-gpt-6.2-astra"));
  assert_eq!(checked(&mut screen, "model-"), ["model-gpt-6.2-sol"]);
  press(&mut screen, "more-models");
  assert_eq!(models(&mut screen).last().unwrap(), "GPT-6.4-Astra");

  press(&mut screen, "model-gpt-6.2-astra");
  assert_eq!(goes_with(&screen).unwrap().model.as_deref(), Some("gpt-6.2-astra"));
  press(&mut screen, "agent");
  press(&mut screen, "agent-Codex");
  assert_eq!(models(&mut screen)[..2], ["GPT-6.4-Astra", "GPT-6.3-Astra"]);
}

#[test]
fn agent_menu_keeps_every_line_in_its_place_when_a_newer_list_comes() {
  let gone = with(CODEX, "gpt-6.2-astra", None);
  let below = with(CODEX, "gpt-6.2-sol", None);
  let hidden = with(CODEX, "gpt-6-luna", None);
  for (chosen, line) in [
    (gone, "model-gpt-6.2-astra"),
    (below, "model-gpt-6.2-sol"),
    (hidden, "model-gpt-6-luna"),
    (by_itself(CODEX), "model-gpt-6.3-astra"),
  ] {
    for shows_all in [false, true] {
      let stage = Stage::drawn();
      stage.change(|world| takes_the_first(world, CODEX));
      let mut screen = begun(&stage);
      goes_on(&mut screen, chosen.clone());
      screen.wait(FEW_MINUTES);
      let held = holds_models(&stage);
      has_a_newer_model_and_lost_another(&stage);
      press(&mut screen, "agent");
      press(&mut screen, "agent-Codex");
      if shows_all {
        press(&mut screen, "more-models");
      }
      let before = (models(&mut screen), places(&mut screen));
      assert_eq!(checked(&mut screen, "model-"), [line]);
      comes(&mut screen, held, CODEX);
      assert_eq!(
        (models(&mut screen), places(&mut screen)),
        before,
        "{line}, {shows_all}"
      );

      key(&mut screen, "Esc");
      press(&mut screen, "agent");
      press(&mut screen, "agent-Codex");
      assert_eq!(
        models(&mut screen)[..2],
        ["GPT-6.4-Astra default", "GPT-6.3-Astra"],
        "{line}"
      );
      assert_eq!(goes_with(&screen), Some(chosen.clone()));
    }
  }
}

#[test]
fn agent_menu_waits_with_a_first_line_for_more_and_with_first_efforts() {
  for (chosen, line, listed) in [
    (by_itself(CLAUDE), "model-claude-opus-5-6", 5),
    (with(CLAUDE, "claude-haiku-5-5", None), "model-claude-haiku-5-5", 5),
    // The sixth has its line below the first five, so none is hidden.
    (with(CLAUDE, "claude-fable-5-1", None), "model-claude-fable-5-1", 6),
  ] {
    let stage = Stage::drawn();
    stage.change(|world| takes_the_first(world, CLAUDE));
    lists(&stage, CLAUDE, |own| {
      own.truncate(listed);
      own[4].efforts.clear();
    });
    let mut screen = begun(&stage);
    goes_on(&mut screen, chosen);
    screen.wait(FEW_MINUTES);
    let held = holds_models(&stage);
    lists(&stage, CLAUDE, |own| {
      own[4].efforts = own[0].efforts.clone();
      own[3].name = "Sonnet 5.7".to_owned();
      own.insert(0, newer("Opus-6", &own[0]));
    });
    press(&mut screen, "agent");
    press(&mut screen, "agent-Claude Code");
    let before = places(&mut screen);
    assert_eq!(checked(&mut screen, "model-"), [line]);
    assert!(!screen.is_there("more-models"));
    comes(&mut screen, held, CLAUDE);
    assert_eq!(places(&mut screen), before, "{line}");
    assert_eq!(models(&mut screen)[3], "Sonnet 5.7");

    key(&mut screen, "Esc");
    press(&mut screen, "agent");
    press(&mut screen, "agent-Claude Code");
    assert_eq!(models(&mut screen)[0], "Opus-6 default");
    assert!(screen.is_there("effort"));
  }
}

#[test]
fn agent_menu_keeps_the_efforts_while_somebody_chooses_one() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  goes_on(&mut screen, with(CODEX, "gpt-6.3-astra", Some("high")));
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  lists(&stage, CODEX, |own| {
    own[0].efforts = ["high", "persistent"].map(str::to_owned).into()
  });
  press(&mut screen, "agent");
  press(&mut screen, "agent-Codex");
  press(&mut screen, "effort");
  let before = places(&mut screen);
  comes(&mut screen, held, CODEX);
  assert_eq!(places(&mut screen), before);
  key(&mut screen, "Esc");
  press(&mut screen, "effort");
  assert_eq!(lines(&mut screen, "effort-"), ["Default", "High", "Persistent"]);
}

#[test]
fn agent_menu_keeps_a_chosen_model_that_a_newer_list_no_longer_has() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let chosen = with(CODEX, "gpt-6.2-astra", Some("high"));
  goes_on(&mut screen, chosen.clone());
  screen.wait(FEW_MINUTES);
  has_a_newer_model_and_lost_another(&stage);
  let held = holds_models(&stage);
  press(&mut screen, "agent");
  comes(&mut screen, held, CODEX);
  key(&mut screen, "Esc");
  press(&mut screen, "agent");
  press(&mut screen, "agent-Codex");
  assert_eq!(checked(&mut screen, "model-"), ["model-gpt-6.2-astra"]);
  assert_eq!(
    says(&screen, "model-gpt-6.2-astra"),
    "gpt-6.2-astra",
    "nobody says its name any more"
  );
  assert_eq!(goes_with(&screen), Some(chosen));
}

#[test]
fn agent_menu_keeps_what_it_has_found_until_the_next_letter() {
  let stage = Stage::drawn();
  stage.change(|world| takes_the_first(world, CODEX));
  let mut screen = begun(&stage);
  goes_on(&mut screen, by_itself(CODEX));
  press(&mut screen, "agent");
  key(&mut screen, "Esc");
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  has_a_newer_model_and_lost_another(&stage);
  press(&mut screen, "agent");
  write(&mut screen, "gpt");
  let before = (lines(&mut screen, "found-"), places(&mut screen));
  let first = format!("found-{CODEX}-gpt-6.3-astra");
  assert_eq!(checked(&mut screen, "found-"), [first.as_str()]);
  comes(&mut screen, held, CODEX);
  assert_eq!((lines(&mut screen, "found-"), places(&mut screen)), before);

  let new = format!("found-{CODEX}-gpt-6.4-astra");
  screen.key("Shift+Home");
  key(&mut screen, "Backspace");
  for more in ["gpt", "-"] {
    write(&mut screen, more);
    let found = ids(&mut screen, "found-");
    assert_eq!(found[0], first, "{more}");
    assert!(found.contains(&new), "{more}");
  }
  screen.key("Shift+Home");
  write(&mut screen, "gpt-6.4");
  press(&mut screen, &new);
  assert_eq!(goes_with(&screen).unwrap().model.as_deref(), Some("gpt-6.4-astra"));
  press(&mut screen, "agent");
  write(&mut screen, "gpt");
  assert_eq!(ids(&mut screen, "found-")[..2], [new, first]);
}

#[test]
fn agent_menu_finds_a_new_model_that_one_already_waits_for() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  press(&mut screen, "agent");
  key(&mut screen, "Esc");
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  has_a_newer_model(&stage);
  press(&mut screen, "agent");
  write(&mut screen, "gpt-6.4");
  assert!(screen.shows("No model found"));
  comes(&mut screen, held, CODEX);
  assert_eq!(lines(&mut screen, "found-"), ["GPT-6.4-Astra Work"]);
}

#[test]
fn agent_menu_keeps_what_was_used_last_in_its_place_when_a_newer_list_comes() {
  let stage = Stage::drawn();
  stage.change(|world| takes_the_first(world, CODEX));
  let mut screen = begun(&stage);
  goes_on(&mut screen, by_itself(CODEX));
  let by_name = |model| with(CODEX, model, None);
  uses(
    &screen,
    &[by_itself(CODEX), by_name("gpt-6.3-astra"), by_name("gpt-6.2-astra")],
  );
  press(&mut screen, "agent");
  key(&mut screen, "Esc");
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  has_a_newer_model_and_lost_another(&stage);
  press(&mut screen, "agent");
  let before = (lines(&mut screen, "used-"), places(&mut screen));
  assert_eq!(before.0, ["GPT-6.3-Astra Work", "GPT-6.2-Astra Work"]);
  comes(&mut screen, held, CODEX);
  assert_eq!((lines(&mut screen, "used-"), places(&mut screen)), before);
}

type Which = fn(&Ask) -> bool;

fn is_signed_out(stage: &Stage, which: Which) {
  stage.answers(move |ask| which(ask).then(|| Err(refusal(FailureKind::SignedOut, "It is signed out."))));
}

#[test]
fn agent_menu_says_that_an_account_is_signed_out_when_it_asks_for_new_models() {
  let of_codex: Which = |ask| matches!(ask, Ask::Models(account) | Ask::Standing(account) if account == CODEX);
  let of_claude_code: Which = |ask| matches!(ask, Ask::Standing(account) if account == CLAUDE);
  for (agent, model, which) in [
    ("agent-Codex", "model-gpt-6.3-astra", of_codex),
    ("agent-Claude Code", "model-claude-opus-5-6", of_claude_code),
  ] {
    let stage = Stage::drawn();
    let mut screen = begun(&stage);
    let opens = |screen: &mut Screen<'_>| {
      press(screen, "agent");
      press(screen, agent);
    };
    opens(&mut screen);
    assert!(screen.is_there(model));
    key(&mut screen, "Esc");
    screen.wait(FEW_MINUTES);
    is_signed_out(&stage, which);
    opens(&mut screen);
    screen.until("it says so", |screen| screen.shows("This account is signed out."));
    assert!(screen.is_there("sign-in") && !screen.is_there(model));

    key(&mut screen, "Esc");
    screen.wait(FEW_MINUTES);
    let held = stage.holds_replies(|ask| matches!(ask, Ask::Standing(_)));
    opens(&mut screen);
    let place = screen.bounds("sign-in");
    held.go();
    screen.settle();
    assert_eq!(screen.bounds("sign-in"), place);

    key(&mut screen, "Esc");
    screen.wait(FEW_MINUTES);
    stage.obeys();
    opens(&mut screen);
    screen.until("somebody has signed in elsewhere", |screen| screen.is_there(model));
  }
}

#[test]
fn agent_menu_has_no_open_efforts_of_an_account_that_is_found_signed_out() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let opens = |screen: &mut Screen<'_>| {
    press(screen, "agent");
    press(screen, "agent-Claude Code");
  };
  opens(&mut screen);
  key(&mut screen, "Esc");
  screen.wait(FEW_MINUTES);
  is_signed_out(&stage, |ask| matches!(ask, Ask::Standing(account) if account == CLAUDE));
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Standing(_)));
  opens(&mut screen);
  press(&mut screen, "effort");
  assert!(screen.is_there("effort-high"));
  held.go();
  screen.awaits_id("sign-in");
  screen.settle();
  assert!(!screen.is_there("effort-high"));
  key(&mut screen, "Esc");
  assert!(!screen.is_there("agent-menu") && screen.hears_a_key_on_the_page());

  screen.wait(FEW_MINUTES);
  stage.obeys();
  opens(&mut screen);
  screen.awaits_id("effort");
  screen.settle();
  assert!(!screen.is_there("effort-high"), "nobody has opened them");
}

#[test]
fn agent_menu_finds_the_names_that_stand_in_no_list() {
  let stage = Stage::drawn();
  stage.change(gateway);
  let mut screen = begun(&stage);
  goes_on(&mut screen, with(CLAUDE, "claude-next", None));
  let typed = [(GATEWAY.to_owned(), vec!["qwen3-coder:480b".to_owned()])];
  screen.desk.known.remembered().typed.set(Arc::new(typed.into()));
  press(&mut screen, "agent");
  let own = [
    format!("found-{GATEWAY}-mistral-medium-3.5"),
    format!("found-{GATEWAY}-qwen3-coder:480b"),
  ];
  write(&mut screen, "gateway");
  assert_eq!(ids(&mut screen, "found-"), own);
  screen.key("Shift+Home");
  write(&mut screen, "claude-next");
  assert_eq!(
    checked(&mut screen, "found-"),
    [format!("found-{CLAUDE}-claude-next")],
    "the list has lost it since it was chosen"
  );
  screen.key("Shift+Home");
  write(&mut screen, "mistral medium");
  assert_eq!(ids(&mut screen, "found-"), own[..1]);
  assert_eq!(says(&screen, &own[0]), "mistral-medium-3.5 Main");
  key(&mut screen, "Enter");
  assert_eq!(goes_with(&screen), Some(with(GATEWAY, "mistral-medium-3.5", None)));
}

#[test]
fn agent_menu_finds_models_as_soon_as_their_account_has_told_them() {
  let stage = Stage::drawn();
  let held = stage.holds(|ask| matches!(ask, Ask::Models(account) if account == OPENROUTER));
  let mut screen = opened(&stage);
  write(&mut screen, "grok");
  assert!(screen.shows("Asking for the models") && !screen.shows("No model found"));
  drop(held);
  let grok = format!("found-{OPENROUTER}-x-ai/grok-5");
  screen.awaits_id(&grok);
  assert_eq!(ids(&mut screen, "found-"), [grok]);
}

fn hundreds(world: &mut World) {
  let models = (1..=300).map(|number| model(&format!("maker/model-{number}"), &format!("maker/model-{number}"), &[]));
  world.models.insert(OPENROUTER.to_owned(), Ok(models.collect()));
}

#[test]
fn agent_menu_shows_the_result_of_every_letter_with_hundreds_of_models() {
  let stage = Stage::drawn();
  stage.change(hundreds);
  let mut screen = opened(&stage);
  let mut typed = String::new();
  for letter in ["model", "-", "2", "9", "7"] {
    typed += letter;
    let renders = screen.renders(|screen| write(screen, letter));
    let own = renders
      .iter()
      .filter(|(name, _)| name.contains("agent_menu") || name.contains("under_box"));
    assert!(own.clone().count() <= 1, "only the menu renders: {renders:?}");
    let found = (1..=300).filter(|number| format!("maker/model-{number}").contains(&typed));
    let found = found.count();
    assert_eq!(ids(&mut screen, "found-").len(), found.min(50), "{typed}");
    assert_eq!(screen.is_there("more-found"), found > 50, "{typed}");
  }
  assert_eq!(
    ids(&mut screen, "found-"),
    [format!("found-{OPENROUTER}-maker/model-297")]
  );
  key(&mut screen, "Enter");
  assert_eq!(says(&screen, "agent"), "OpenRouter maker/model-297");

  press(&mut screen, "agent");
  write(&mut screen, "maker");
  press(&mut screen, "more-found");
  assert_eq!(ids(&mut screen, "found-").len(), 300);
  key(&mut screen, "Esc");
  press(&mut screen, "agent");
  press(&mut screen, "agent-OpenRouter");
  press(&mut screen, "more-models");
  let menu = screen.bounds("agent-menu");
  assert!(menu.y >= 0.0 && screen.in_view("back-to-agents") && screen.in_view("effort"));
}

#[test]
fn agent_menu_has_a_typed_effort_for_every_api_that_was_added() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-DeepSeek");
  assert!(
    !screen.is_there("effort"),
    "the one that is always there knows its efforts"
  );
  press(&mut screen, "back-to-agents");
  press(&mut screen, "agent-OpenRouter");
  assert_eq!(says(&screen, "effort"), "Effort Default");
  press(&mut screen, "effort");
  write(&mut screen, "low");
  key(&mut screen, "Enter");
  let sonnet = "anthropic/claude-sonnet-5.6";
  assert!(!screen.is_there("agent-menu"));
  press(&mut screen, "agent");
  press(&mut screen, "agent-OpenRouter");
  press(&mut screen, "more-models");
  assert_eq!(goes_with(&screen), Some(with(OPENROUTER, sonnet, Some("low"))));
  assert_eq!(says(&screen, "effort"), "Effort low");
  press(&mut screen, "model-x-ai/grok-5");
  assert_eq!(
    goes_with(&screen),
    Some(with(OPENROUTER, "x-ai/grok-5", Some("low"))),
    "nobody knows which efforts it has"
  );
  assert_eq!(
    begins_with(&stage),
    [
      with(OPENROUTER, sonnet, Some("low")),
      with(OPENROUTER, "x-ai/grok-5", Some("low"))
    ]
  );
}

#[test]
fn agent_menu_takes_the_name_that_one_types_where_an_api_lists_none() {
  let stage = Stage::drawn();
  let mut screen = at_the_gateway(&stage);
  assert_eq!(screen.focus().as_deref(), Some("model-name"));
  assert_eq!(models(&mut screen), ["mistral-medium-3.5 default"]);
  assert_eq!(
    checked(&mut screen, "model-"),
    ["model-mistral-medium-3.5"],
    "what its chats begin with"
  );
  write(&mut screen, " mistral-large-3 ");
  assert_eq!(
    models(&mut screen),
    ["mistral-large-3 as typed", "mistral-medium-3.5 default"]
  );
  assert_eq!(checked(&mut screen, "model-"), ["model-as-typed"]);
  assert!(goes_with(&screen).unwrap().account == CLAUDE, "nothing is chosen yet");
  key(&mut screen, "Enter");
  assert!(!screen.is_there("agent-menu"));
  let large = with(GATEWAY, "mistral-large-3", None);
  assert_eq!(goes_with(&screen).as_ref(), Some(&large));
  assert_eq!(begins_with(&stage), [large]);
  assert_eq!(says(&screen, "agent"), "Northwind gateway mistral-large-3");

  press(&mut screen, "agent");
  press(&mut screen, "agent-Northwind gateway");
  write(&mut screen, "qwen3-coder:480b");
  press(&mut screen, "model-as-typed");
  press(&mut screen, "agent");
  press(&mut screen, "agent-Northwind gateway");
  assert_eq!(models(&mut screen), ["qwen3-coder:480b default", "mistral-large-3"]);
  press(&mut screen, "model-mistral-large-3");
  assert_eq!(goes_with(&screen).unwrap().model.as_deref(), Some("mistral-large-3"));

  stage.wait(Duration::from_secs(2));
  let kept = |world: &World| world.remembered.as_ref().map(|kept| kept["typed"][GATEWAY].to_string());
  let all = r#"["qwen3-coder:480b","mistral-large-3"]"#;
  screen.until("the names are kept", |screen| {
    screen.stage.world(kept).as_deref() == Some(all)
  });
}

#[test]
fn agent_menu_looks_like_that_of_an_api_without_a_list() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  stage.change(gateway);
  let typed = [(GATEWAY.to_owned(), vec!["qwen3-coder:480b".to_owned()])];
  screen.desk.known.remembered().typed.set(Arc::new(typed.into()));
  press(&mut screen, "agent");
  press(&mut screen, "agent-Northwind gateway");
  write(&mut screen, "mistral-large-3");
  assert_eq!(
    models(&mut screen),
    [
      "mistral-large-3 as typed",
      "mistral-medium-3.5 default",
      "qwen3-coder:480b"
    ]
  );
  assert!(screen.shows("This API doesn’t list its models. Type a name as its provider writes it."));
  assert_eq!(screen.bounds("agent-menu").height, 269.0);
}

#[test]
fn agent_menu_gives_a_typed_name_its_effort_before_it_is_taken() {
  let stage = Stage::drawn();
  let mut screen = at_the_gateway(&stage);
  write(&mut screen, "mistral-large-3");
  press(&mut screen, "effort");
  write(&mut screen, "high");
  key(&mut screen, "Enter");
  assert_eq!(screen.focus().as_deref(), Some("model-name"));
  assert_eq!(says(&screen, "effort"), "Effort high");
  assert_eq!(goes_with(&screen).unwrap().account, CLAUDE, "the name is not taken yet");
  key(&mut screen, "Enter");
  assert_eq!(goes_with(&screen), Some(with(GATEWAY, "mistral-large-3", Some("high"))));

  press(&mut screen, "agent");
  press(&mut screen, "agent-Northwind gateway");
  write(&mut screen, "devstral");
  press(&mut screen, "effort");
  write(&mut screen, "max");
  key(&mut screen, "Esc");
  key(&mut screen, "Esc");
  press(&mut screen, "agent");
  press(&mut screen, "agent-Northwind gateway");
  assert_eq!(
    says(&screen, "effort"),
    "Effort high",
    "what was not taken is forgotten"
  );
  assert_eq!(screen.value("model-name"), "");
}

#[test]
fn agent_menu_reaches_everything_of_an_api_without_a_list_with_the_keys() {
  let stage = Stage::drawn();
  stage.change(gateway);
  let mut screen = begun(&stage);
  screen.desk.places.message_box();
  press(&mut screen, "agent");
  key(&mut screen, "Up");
  key(&mut screen, "Enter");
  assert_eq!(screen.focus().as_deref(), Some("model-name"), "the last of the agents");
  key(&mut screen, "Left");
  assert_eq!(screen.focus().as_deref(), Some("account-of-agent"));
  key(&mut screen, "Down");
  assert_eq!(screen.focus().as_deref(), Some("model-name"));
  key(&mut screen, "Left");
  key(&mut screen, "Enter");
  assert!(screen.is_there(&format!("show-account-{GATEWAY}")));
  key(&mut screen, "Esc");
  key(&mut screen, "Left");
  assert!(screen.is_there("search-models"), "back to all agents");
}

fn without_key(world: &mut World, account: &str) {
  let mut accounts = world.settings.accounts.iter_mut();
  accounts.find(|own| own.id == account).unwrap().key = None;
}

struct Trouble {
  account: &'static str,
  agent: &'static str,
  refusal: Refusal,
  says: &'static str,
  helps: (&'static str, &'static str),
  dialog: Option<Dialog>,
}

fn troubles() -> Vec<Trouble> {
  let key = |account: &str| {
    Some(Dialog::Key {
      account: account.to_owned(),
    })
  };
  vec![
    Trouble {
      account: CLAUDE,
      agent: "Claude Code",
      refusal: refusal(FailureKind::SignedOut, "Sign in with `claude auth login`."),
      says: "This account is signed out.",
      helps: ("sign-in", "Sign in"),
      dialog: None,
    },
    Trouble {
      account: OPENROUTER,
      agent: "OpenRouter",
      refusal: refusal(FailureKind::KeyRefused, "It says 401."),
      says: "OpenRouter doesn’t accept the key of this account.",
      helps: ("replace-key", "Replace key"),
      dialog: key(OPENROUTER),
    },
    Trouble {
      account: DEEPSEEK,
      agent: "DeepSeek",
      refusal: refusal(FailureKind::KeyRefused, "There is no key."),
      says: "This account has no key.",
      helps: ("add-key", "Add key"),
      dialog: key(DEEPSEEK),
    },
    Trouble {
      account: CODEX,
      agent: "Codex",
      refusal: refusal(FailureKind::NotInstalled, "There is no `codex`."),
      says: "Codex is not installed.",
      helps: ("how-to-install", "How to install"),
      dialog: Some(Dialog::Install {
        agent: AgentKind::Codex { own_folder: false },
        update: false,
      }),
    },
  ]
}

#[test]
fn agent_menu_says_why_an_account_does_not_work_though_it_lists_its_models() {
  for trouble in troubles() {
    let stage = Stage::drawn();
    stage.change(|world| {
      if trouble.helps.0 == "add-key" {
        without_key(world, trouble.account);
      }
      let standing = Err(trouble.refusal.clone());
      world.standings.insert(trouble.account.to_owned(), standing);
    });
    let mut screen = opened(&stage);
    press(&mut screen, &format!("agent-{}", trouble.agent));
    assert!(screen.shows(trouble.says), "{}", screen.texts());
    assert!(ids(&mut screen, "model-").is_empty() && !screen.is_there("effort"));
    let (id, label) = trouble.helps;
    assert_eq!(says(&screen, id), label);
    press(&mut screen, id);
    assert_eq!(dialog(&screen), trouble.dialog, "{}", trouble.agent);
    assert_eq!(screen.is_there("agent-menu"), trouble.dialog.is_none());
    let shown = stage.shown();
    assert_eq!(
      shown.len(),
      usize::from(trouble.dialog.is_none()),
      "the browser has {shown:?}"
    );
  }
}

#[test]
fn agent_menu_looks_for_an_agent_again_that_was_not_installed() {
  let stage = Stage::drawn();
  let missing = refusal(FailureKind::NotInstalled, "There is no `codex`.");
  stage.change(|world| {
    world.models.insert(CODEX.to_owned(), Err(missing.clone()));
    world.standings.insert(CODEX.to_owned(), Err(missing));
  });
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Codex");
  assert!(screen.shows("Codex is not installed."));
  let there = Stage::drawn();
  let (models, standing) = there.world(|world| (world.models[CODEX].clone(), world.standings[CODEX].clone()));
  stage.change(|world| {
    world.models.insert(CODEX.to_owned(), models);
    world.standings.insert(CODEX.to_owned(), standing);
  });
  press(&mut screen, "back-to-agents");
  press(&mut screen, "agent-Codex");
  screen.awaits("GPT-6.3-Astra");
}

#[test]
fn agent_menu_signs_in_where_one_has_pressed() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Codex");
  press(&mut screen, "account-of-agent");
  press(&mut screen, &format!("show-account-{NORTHWIND}"));
  assert_eq!(screen.bounds("agent-menu").height, 121.0);
  assert!(screen.shows("This account is signed out."));
  press(&mut screen, "sign-in");
  screen.awaits("Waiting for your browser");
  press(&mut screen, "cancel-sign-in");
  screen.awaits("This account is signed out.");

  let to = SignInTo::Account(NORTHWIND.to_owned());
  press(&mut screen, "sign-in");
  screen.awaits("Waiting for your browser");
  stage.sign_in_fails(&to, "The browser was closed too early.");
  screen.awaits("The browser was closed too early.");
  press(&mut screen, "sign-in");
  screen.awaits("Waiting for your browser");
  stage.signs_in(&to);
  screen.awaits("GPT-6.3-Astra");
  press(&mut screen, "more-models");
  press(&mut screen, "model-gpt-6-sol");
  assert_eq!(goes_with(&screen), Some(with(NORTHWIND, "gpt-6-sol", Some("medium"))));
}

#[test]
fn agent_menu_looks_like_that_of_a_key_that_is_refused() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-DeepSeek");
  press(&mut screen, "account-of-agent");
  press(&mut screen, &format!("show-account-{TEAM}"));
  assert!(screen.shows("DeepSeek doesn’t accept the key of this account."));
  assert_eq!(screen.bounds("agent-menu").height, 141.0);
}

#[test]
fn agent_menu_asks_again_where_no_button_mends_it() {
  let stage = Stage::drawn();
  let why = "Ollama in the studio cannot be reached at http://192.168.1.20:11434/v1.";
  let there = stage.world(|world| world.models[OLLAMA].clone());
  stage.change(|world| {
    let refusal = refusal(FailureKind::Other, why);
    world.models.insert(OLLAMA.to_owned(), Err(refusal));
  });
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Ollama in the studio");
  assert!(screen.shows(why), "it is the runner's sentence: {}", screen.texts());
  stage.change(|world| world.models.insert(OLLAMA.to_owned(), there));
  press(&mut screen, "ask-again");
  screen.awaits("qwen3-coder:30b");
  assert!(!screen.is_there("ask-again"));
}

#[test]
fn agent_menu_offers_an_account_where_an_agent_has_none() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let is_left = |account: &Account| [OPENROUTER, OLLAMA].contains(&&*account.id);
    world.settings.accounts.retain(is_left);
  });
  for (agent, says_so, helps, opens) in [
    (
      "Claude Code",
      "Claude Code has no account yet.",
      "Add account",
      "add-account",
    ),
    ("Codex", "Codex has no account yet.", "Add account", "add-account"),
    ("DeepSeek", "DeepSeek has no key yet.", "Add key", "add-key"),
  ] {
    let mut screen = opened(&stage);
    press(&mut screen, &format!("agent-{agent}"));
    assert!(screen.shows(says_so));
    assert_eq!(says(&screen, opens), helps);
    press(&mut screen, opens);
    let expected = match agent {
      "DeepSeek" => Dialog::DeepSeekKey,
      agent => Dialog::AddAccount {
        agent: Some(agent.to_owned()),
      },
    };
    assert_eq!(dialog(&screen), Some(expected));
    assert!(!screen.is_there("agent-menu"));
  }
}

#[test]
fn agent_menu_is_not_there_without_any_account() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.accounts.clear());
  let screen = page(&stage, BEGUN);
  assert!(!screen.is_there("agent") && !screen.is_there("agent-menu"));
}

#[test]
fn agent_menu_can_change_the_account_while_the_models_are_asked_for() {
  let stage = Stage::drawn();
  let _held = stage.holds(|ask| matches!(ask, Ask::Models(account) if account == CODEX));
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Codex");
  assert!(screen.shows("Asking for the models"));
  screen.picture("agent-menu-asking");
  press(&mut screen, "account-of-agent");
  press(&mut screen, &format!("show-account-{NORTHWIND}"));
  assert!(screen.shows("This account is signed out."));
}

#[test]
fn agent_menu_says_when_an_account_at_its_limit_is_back() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "account-of-agent");
  press(&mut screen, &format!("show-account-{PERSONAL}"));
  assert!(screen.shows("Reached its limit, back at 16:00"));
  assert_eq!(models(&mut screen)[0], "Opus 5.6 default", "the time stands only once");
  stage.change(|world| world.limits = vec![limit(PERSONAL, None, None)]);
  screen.settle();
  assert!(screen.shows("Reached its limit") && !screen.shows("back at"));
  press(&mut screen, "account-of-agent");
  assert_eq!(lines(&mut screen, "show-account-"), ["Personal at its limit", "Work"]);
  key(&mut screen, "Esc");
  press(&mut screen, "model-claude-fable-5-2");
  assert_eq!(goes_with(&screen).unwrap().account, PERSONAL, "it can still be chosen");
}

#[test]
fn agent_menu_says_when_a_model_at_its_limit_is_back() {
  let stage = Stage::drawn();
  stage.change(|world| world.limits = vec![limit(CLAUDE, Some("Opus"), Some("2026-03-16 09:00"))]);
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Claude Code");
  let shown = models(&mut screen);
  let expected = [
    "Opus 5.6 back on Monday at 09:00",
    "Opus 5.5 back on Monday at 09:00",
    "Fable 5.2",
  ];
  assert_eq!(shown[..3], expected);
  assert!(!screen.shows("Reached its limit"));
  press(&mut screen, "account-of-agent");
  assert_eq!(lines(&mut screen, "show-account-"), ["Personal", "Work"]);
  key(&mut screen, "Esc");
  press(&mut screen, &format!("model-{OPUS}"));
  assert_eq!(goes_with(&screen).unwrap().model.as_deref(), Some(OPUS));
}

#[test]
fn agent_menu_says_when_the_model_that_the_agent_takes_by_itself_is_back() {
  let back = "back on Monday at 09:00";
  for (listed_as, ran_as, is_used_up) in [
    (Some("Opus"), "opus", true),
    (Some("Sonnet"), "opus", false),
    (None, "opus", false),
    (None, "default", true),
  ] {
    let stage = Stage::drawn();
    stage.change(|world| scene::takes_default(world, listed_as, vec![scene::opus_is_used_up(ran_as)]));
    let default = if is_used_up { back } else { "default" };
    let expected = [
      match listed_as {
        Some(kind) => format!("Default ({kind} 5.6) {default}"),
        None => format!("Default (recommended) {default}"),
      },
      format!("Opus 5.6 {back}"),
      "Sonnet 5.6".to_owned(),
    ];
    let mut screen = page(&stage, BEGUN);
    let chat = screen.desk.known.shown().get_untracked();
    assert_eq!(chat.number.get_untracked(), None);
    press(&mut screen, "agent");
    press(&mut screen, "agent-Claude Code");
    press(&mut screen, "account-of-agent");
    press(&mut screen, &format!("show-account-{CLAUDE}"));
    assert_eq!(
      models(&mut screen),
      expected,
      "listed as {listed_as:?}, met by {ran_as}"
    );
  }
}

fn accounts(screen: &mut Screen<'_>) -> Vec<String> {
  lines(screen, "account-")
}

#[test]
fn agent_menu_has_all_accounts_of_the_agent_under_the_message_box() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  goes_on(&mut screen, with(PERSONAL, OPUS, Some("high")));
  press(&mut screen, "under-box-account");
  assert_eq!(accounts(&mut screen), ["Personal back at 16:00", "Work"]);
  assert_eq!(checked(&mut screen, "account-"), [format!("account-{PERSONAL}")]);
  assert_eq!(screen.bounds("account-menu").width, 240.0);
  let asked = stage.asked(|ask| match ask {
    Ask::Models(account) if account == CLAUDE => Some(()),
    _ => None,
  });
  assert_eq!(asked, [()], "to know which of them has the model");
  press(&mut screen, "manage-accounts");
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Settings(Page::Agents));
}

#[test]
fn agent_menu_keeps_the_model_with_another_account_that_has_it() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let own = world.settings.accounts.iter_mut();
    let personal = own.into_iter().find(|account| account.id == PERSONAL).unwrap();
    (personal.model, personal.effort) = (Some("claude-haiku-5-5".to_owned()), None);
    let models = world.models.get_mut(PERSONAL).unwrap().as_mut().unwrap();
    models.retain(|model| model.id != "claude-fable-5-2");
  });
  for (before, after) in [
    (
      with(CLAUDE, "claude-sonnet-5", Some("max")),
      with(PERSONAL, "claude-sonnet-5", Some("max")),
    ),
    (
      with(CLAUDE, "claude-fable-5-2", Some("max")),
      with(PERSONAL, "claude-haiku-5-5", None),
    ),
  ] {
    let mut screen = begun(&stage);
    goes_on(&mut screen, before);
    press(&mut screen, "under-box-account");
    press(&mut screen, &format!("account-{PERSONAL}"));
    assert_eq!(goes_with(&screen), Some(after));
    assert!(!screen.is_there("account-menu"));
    assert!(begins_with(&stage).is_empty(), "only this chat goes on with it");
  }
}

#[test]
fn agent_menu_opens_at_an_account_that_cannot_work() {
  let kinds = [
    (FailureKind::SignedOut, "Signed out", "sign-in"),
    (FailureKind::KeyRefused, "Key refused", "replace-key"),
    (FailureKind::KeyRefused, "No key", "add-key"),
    (FailureKind::NotInstalled, "Not installed", "how-to-install"),
  ];
  for (kind, word, helps) in kinds {
    let stage = Stage::drawn();
    stage.change(|world| {
      if word == "No key" {
        without_key(world, TEAM);
      }
      let refusal = refusal(kind, "It does not work.");
      world.standings.insert(TEAM.to_owned(), Err(refusal.clone()));
      world.models.insert(TEAM.to_owned(), Err(refusal));
    });
    let mut screen = begun(&stage);
    goes_on(&mut screen, with(DEEPSEEK, "deepseek-flash", None));
    press(&mut screen, "under-box-account");
    assert_eq!(accounts(&mut screen), ["Main".to_owned(), format!("Team {word}")]);
    press(&mut screen, &format!("account-{TEAM}"));
    screen.until("what helps is there", |screen| screen.is_there(helps));
    assert!(screen.is_there("agent-menu") && !screen.is_there("account-menu"));
    assert_eq!(says(&screen, "account-of-agent"), "Team");
    assert_eq!(goes_with(&screen).unwrap().account, DEEPSEEK, "it is not chosen");
    assert_eq!(screen.focus().as_deref(), Some("back-to-agents"), "{word}");
    screen.hover("back-to-agents");
    screen.wait(Duration::from_secs(2));
    assert!(screen.shows("Back from DeepSeek"), "a tooltip is there");
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("agent-menu"), "{word}");
    press(&mut screen, "agent");
    assert!(screen.is_there("search-models"), "it was for that once");
  }
}

#[test]
fn agent_menu_rings_the_way_back_only_after_a_key() {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.models.insert(
      TEAM.to_owned(),
      Err(refusal(FailureKind::SignedOut, "It does not work.")),
    );
  });
  for has_keys in [false, true] {
    let mut screen = begun(&stage);
    goes_on(&mut screen, with(DEEPSEEK, "deepseek-flash", None));
    if has_keys {
      while screen.focus().as_deref() != Some("under-box-account") {
        screen.key("Tab");
      }
      for key in ["Enter", "Down", "Enter"] {
        screen.key(key);
        screen.settle();
      }
    } else {
      press(&mut screen, "under-box-account");
      press(&mut screen, &format!("account-{TEAM}"));
    }
    screen.until("the way back is there", |screen| screen.is_there("back-to-agents"));
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("back-to-agents"), "{has_keys}");
    assert_eq!(screen.has_ring(), has_keys);
    screen.picture(&format!("agent-menu-signed-out-{has_keys}"));
    screen.key("Tab");
    assert!(screen.has_ring() && screen.focus().as_deref() != Some("back-to-agents"));
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("agent-menu"));
  }
}

#[test]
fn agent_menu_says_where_the_runner_refuses_it() {
  let stage = Stage::drawn();
  let why = "The settings cannot be written: access is denied.";
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), why);
  let mut screen = opened(&stage);
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "model-claude-opus-5-5");
  let refused = |screen: &Screen| screen.desk.known.shown().get_untracked().refused.get_untracked();
  assert_eq!(refused(&screen).unwrap().refusal.told.sentence, why);
  assert_eq!(
    goes_with(&screen).unwrap().model.as_deref(),
    Some("claude-opus-5-5"),
    "it counts for this chat"
  );
  press(&mut screen, "under-box-account");
  press(&mut screen, &format!("account-{PERSONAL}"));
  assert_eq!(refused(&screen), None, "another account is chosen");

  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "model-claude-opus-5-5");
  assert!(refused(&screen).is_some());
  stage.obeys();
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "model-claude-haiku-5-5");
  assert_eq!(refused(&screen), None, "another model is taken");
}

#[test]
fn agent_menu_tells_the_runner_one_choice_after_the_other() {
  let stage = Stage::drawn();
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  let mut screen = opened(&stage);
  for model in ["claude-opus-5-5", "claude-fable-5-2", "claude-haiku-5-5"] {
    if !screen.is_there("agent-menu") {
      press(&mut screen, "agent");
    }
    press(&mut screen, "agent-Claude Code");
    press(&mut screen, &format!("model-{model}"));
  }
  drop(held);
  let own = |world: &World| world.settings.account(CLAUDE).unwrap().model.clone();
  screen.until("the last one counts", |screen| {
    screen.stage.world(own).as_deref() == Some("claude-haiku-5-5")
  });
  let told: Vec<_> = begins_with(&stage).into_iter().filter_map(|with| with.model).collect();
  assert_eq!(told, ["claude-opus-5-5", "claude-fable-5-2", "claude-haiku-5-5"]);
}

#[test]
fn agent_menu_closes_and_rests_while_the_runner_is_away() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  screen.until("the runner is gone", |screen| screen.desk.known.is_away());
  screen.settle();
  assert!(!screen.is_there("agent-menu"));
  press(&mut screen, "agent");
  assert!(!screen.is_there("agent-menu"));
  assert_eq!(says(&screen, "agent"), "Claude Code Opus 5.6 High");
}

#[test]
fn agent_menu_is_used_with_the_keys_alone() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  uses(&screen, &used_last());
  press(&mut screen, "agent");
  assert_eq!(screen.focus().as_deref(), Some("search-models"));
  for _ in 0..3 {
    key(&mut screen, "Down");
  }
  screen.hold("Enter", 4);
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("back-to-agents"),
    "a held Enter goes no further"
  );
  assert_eq!(says(&screen, "account-of-agent"), "Work");
  key(&mut screen, "End");
  assert_eq!(screen.focus().as_deref(), Some("effort"));
  key(&mut screen, "Right");
  key(&mut screen, "Down");
  key(&mut screen, "Enter");
  assert!(!screen.is_there("agent-menu"));
  assert_eq!(goes_with(&screen).unwrap().account, CLAUDE);
  assert_ne!(goes_with(&screen).unwrap().effort.as_deref(), Some("high"));

  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  press(&mut screen, "agent");
  key(&mut screen, "Esc");
  assert!(!screen.is_there("agent-menu"));
  key(&mut screen, "Enter");
  assert!(screen.is_there("agent-menu"), "the button has the focus again");
}

#[test]
fn agent_menu_keeps_long_and_strange_names_in_their_place() {
  let long = "Northwind ferries and freight of the northern harbours ".repeat(4);
  let strange = "نموذج\u{202e}ledom\nsecond line";
  let stage = Stage::drawn();
  stage.change(|world| {
    for account in &mut world.settings.accounts {
      if [CLAUDE, PERSONAL].contains(&&*account.id) {
        account.name = format!("{long}{}", account.id);
      }
      if account.id == OLLAMA {
        account.agent = AgentKind::Api {
          name: long.clone(),
          address: "http://192.168.1.20:11434/v1".parse().unwrap(),
          images: false,
        };
      }
    }
    let own = world.models.get_mut(CLAUDE).unwrap().as_mut().unwrap();
    own[0].name.clone_from(&long);
    own[1].name = strange.to_owned();
    own[1].efforts = vec![strange.to_owned()];
  });
  for size in [BEGUN, SMALLEST] {
    let mut screen = page(&stage, size);
    screen.open(CSV);
    screen.settle();
    uses(
      &screen,
      &[with(CLAUDE, OPUS, Some("high")), with(PERSONAL, OPUS, Some("high"))],
    );
    let picture = |screen: &mut Screen<'_>, name: &str| {
      let (width, height) = size;
      let menu = screen.bounds("agent-menu");
      assert!(menu.x >= 0.0 && menu.y >= 0.0, "{name}: {menu:?}");
      assert!(menu.x + menu.width <= width as f32 && menu.y + menu.height <= height as f32);
      assert_eq!(screen.sticks_out_of("agent-menu"), [""; 0], "{name}");
      screen.picture(&format!("agent-menu-long-{name}-{width}"));
    };
    press(&mut screen, "agent");
    picture(&mut screen, "all");
    assert!(screen.shows("back at 16:00"));
    write(&mut screen, "northwind");
    picture(&mut screen, "found");
    screen.key("Home");
    screen.key("Shift+End");
    screen.key("Delete");
    screen.settle();
    press(&mut screen, "agent-Claude Code");
    picture(&mut screen, "models");
    assert!(!screen.text("agent-menu").contains('\n'), "each name is one line");
    press(&mut screen, "account-of-agent");
    screen.picture(&format!("agent-menu-long-accounts-{}", size.0));
    assert!(screen.shows("back at 16:00"));
    let accounts = screen.bounds("accounts-of-agent");
    assert!(accounts.width <= 320.0 && accounts.x >= 0.0);
  }
}

struct Own {
  desk: Desk,
  handle: Handle,
  chosen: Signal<With>,
  on_choose: Arc<dyn Fn(With) + Send + Sync>,
}

#[derive(Clone)]
struct Chooses {
  chosen: With,
  heard: Arc<Mutex<Vec<With>>>,
}

impl PartialEq for Chooses {
  fn eq(&self, other: &Self) -> bool {
    self.chosen == other.chosen
  }
}

impl Component for Own {
  type Props = Chooses;

  fn create(ctx: &mut Ctx) -> Self {
    let Chooses { chosen, heard } = ctx.props::<Chooses>().clone();
    let chosen = Signal::new(chosen);
    let takes = {
      let chosen = chosen.clone();
      move |with: With| {
        heard.lock().unwrap().push(with.clone());
        chosen.set(with);
      }
    };
    Self {
      desk: Desk::of(ctx),
      handle: Handle::new(ctx),
      chosen,
      on_choose: Arc::new(takes),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chosen = self.chosen.get();
    let model = self.desk.known.model_name(&chosen.account, chosen.model.as_deref());
    let button = menu_button(&model.unwrap_or_default());
    let menu = ModelMenuProps {
      handle: self.handle.clone(),
      chosen,
      on_choose: self.on_choose.clone(),
    };
    Column::new()
      .padding(360.0)
      .child(self.handle.on(button).id("opens").mount(ctx))
      .child(ctx.mount::<ModelMenu>(menu))
  }
}

fn of_its_own(stage: &Stage, chosen: With) -> (Screen<'_>, Arc<Mutex<Vec<With>>>) {
  let heard = Arc::<Mutex<Vec<With>>>::default();
  let props = Chooses {
    chosen,
    heard: heard.clone(),
  };
  let mut screen = Screen::of(stage, BEGUN, move |ctx| ctx.mount::<Own>(props.clone()));
  screen.reduce_motion();
  press(&mut screen, "opens");
  (screen, heard)
}

#[test]
fn agent_menu_of_the_settings_has_the_models_of_one_account() {
  let stage = Stage::drawn();
  let (mut screen, heard) = of_its_own(&stage, with(PERSONAL, OPUS, Some("high")));
  screen.picture("agent-menu-of-the-settings");
  assert!(!screen.is_there("back-to-agents") && !screen.is_there("account-of-agent"));
  assert!(screen.shows("Reached its limit, back at 16:00"));
  assert_eq!(models(&mut screen).len(), 5);
  assert_eq!(says(&screen, "effort"), "Effort High");
  press(&mut screen, "model-claude-fable-5-2");
  assert!(!screen.is_there("model-menu"));
  press(&mut screen, "opens");
  assert_eq!(checked(&mut screen, "model-"), ["model-claude-fable-5-2"]);
  press(&mut screen, "effort");
  press(&mut screen, "effort-max");
  let fable = |effort| with(PERSONAL, "claude-fable-5-2", Some(effort));
  assert_eq!(*heard.lock().unwrap(), [fable("high"), fable("max")]);
  assert!(
    begins_with(&stage).is_empty(),
    "what comes of it is for whoever opened it"
  );
}

#[test]
fn agent_menu_of_the_settings_finds_a_model_by_what_one_types() {
  let stage = Stage::drawn();
  stage.change(hundreds);
  let (mut screen, heard) = of_its_own(&stage, with(OPENROUTER, "maker/model-7", None));
  assert_eq!(screen.focus().as_deref(), Some("search-models"));
  assert_eq!(models(&mut screen).len(), 6, "the first five and the chosen one");
  screen.picture("agent-menu-of-the-settings-search");
  key(&mut screen, "Down");
  key(&mut screen, "Down");
  write(&mut screen, "29 Model");
  assert_eq!(screen.value("search-models"), "29 Model");
  let found =
    ["29", "129", "229", "290", "291", "292", "293", "294", "295", "296"].map(|number| format!("maker/model-{number}"));
  assert_eq!(models(&mut screen)[..10], found);
  screen.picture("agent-menu-of-the-settings-found");
  key(&mut screen, "Enter");
  assert!(!screen.is_there("model-menu"));
  assert_eq!(*heard.lock().unwrap(), [with(OPENROUTER, "maker/model-29", None)]);

  press(&mut screen, "opens");
  assert_eq!(screen.value("search-models"), "");
  write(&mut screen, "maker");
  assert_eq!(models(&mut screen).len(), 50);
  press(&mut screen, "more-found");
  assert_eq!(models(&mut screen).len(), 300);
  write(&mut screen, "s");
  assert!(models(&mut screen).is_empty() && screen.shows("No model found"));
  key(&mut screen, "Enter");
  key(&mut screen, "Backspace");
  assert!(!models(&mut screen).is_empty());
  write(&mut screen, "zzz");
  key(&mut screen, "Enter");
  key(&mut screen, "Esc");
  assert!(!screen.is_there("model-menu"));
  assert_eq!(screen.focus().as_deref(), Some("opens"));
}

#[test]
fn agent_menu_of_the_settings_keeps_its_line_when_the_name_of_a_model_changes() {
  let stage = Stage::drawn();
  stage.change(|world| scene::takes_default(world, Some("Opus"), Vec::new()));
  let number = |number| model(&format!("model-{number}"), &format!("Model {number}"), &[]);
  stage.change(|world| {
    let own = world.models.get_mut(CLAUDE).unwrap().as_mut().unwrap();
    own.extend((1..=3).map(number));
  });
  let (mut screen, heard) = of_its_own(&stage, with(CLAUDE, "sonnet", None));
  key(&mut screen, "Esc");
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  lists(&stage, CLAUDE, |own| {
    (own[0].name, own[1].name) = ("Default (Opus 5.7)".to_owned(), "Opus 5.7".to_owned());
  });
  press(&mut screen, "opens");
  key(&mut screen, "Down");
  assert_eq!(models(&mut screen)[1], "Opus 5.6");
  held.go();
  screen.until("the new one is there", |screen| models(screen)[1] == "Opus 5.7");
  screen.settle();
  assert_eq!(checked(&mut screen, "model-"), ["model-sonnet"]);
  key(&mut screen, "Enter");
  assert_eq!(*heard.lock().unwrap(), [with(CLAUDE, "opus", None)]);
}

#[test]
fn agent_menu_of_the_settings_gets_no_search_while_it_is_open() {
  let stage = Stage::drawn();
  let number = |number| model(&format!("model-{number}"), &format!("Model {number}"), &[]);
  let lists = |numbers: &'static [i32]| {
    let models = numbers.iter().copied().map(number).collect();
    stage.change(|world| world.models.insert(OPENROUTER.to_owned(), Ok(models)));
  };
  lists(&[1, 2, 3, 4, 5]);
  let (mut screen, heard) = of_its_own(&stage, with(OPENROUTER, "model-1", None));
  key(&mut screen, "Esc");
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  lists(&[9, 1, 2, 3, 4, 5]);
  press(&mut screen, "opens");
  while screen.focus().as_deref() != Some("model-model-2") {
    key(&mut screen, "Down");
  }
  let before = places(&mut screen);
  comes(&mut screen, held, OPENROUTER);
  assert_eq!(places(&mut screen), before);
  assert!(!screen.is_there("search-models") && !screen.is_there("more-models"));
  assert_eq!(screen.focus().as_deref(), Some("model-model-2"));
  assert_eq!(checked(&mut screen, "model-"), ["model-model-1"]);
  key(&mut screen, "Enter");
  assert_eq!(*heard.lock().unwrap(), [with(OPENROUTER, "model-2", None)]);
  press(&mut screen, "opens");
  assert_eq!(screen.focus().as_deref(), Some("search-models"));
  assert_eq!(models(&mut screen)[0], "Model 9");
}

#[test]
fn agent_menu_of_the_settings_keeps_what_it_has_found_until_the_next_letter() {
  let stage = Stage::drawn();
  let (mut screen, _) = of_its_own(&stage, with(CODEX, "gpt-6.2-sol", None));
  key(&mut screen, "Esc");
  screen.wait(FEW_MINUTES);
  let held = holds_models(&stage);
  has_a_newer_model_and_lost_another(&stage);
  press(&mut screen, "opens");
  write(&mut screen, "6.2");
  let before = (models(&mut screen), places(&mut screen));
  assert_eq!(before.0, ["GPT-6.2-Astra", "GPT-6.2-Sol"]);
  comes(&mut screen, held, CODEX);
  assert_eq!((models(&mut screen), places(&mut screen)), before);
  screen.key("Shift+Home");
  write(&mut screen, "astra");
  assert_eq!(models(&mut screen).last().unwrap(), "GPT-6.4-Astra");
}

#[test]
fn agent_menu_of_the_settings_has_a_search_only_where_it_hides_models() {
  let stage = Stage::drawn();
  let number = |number| model(&format!("model-{number}"), &format!("Model {number}"), &[]);
  let lists = |stage: &Stage, many| {
    stage.change(|world| {
      let models = (1..=many).map(number);
      world.models.insert(OPENROUTER.to_owned(), Ok(models.collect()));
    });
  };
  for (many, has_search) in [(5, false), (6, true)] {
    lists(&stage, many);
    let (screen, _) = of_its_own(&stage, with(OPENROUTER, "model-1", None));
    assert_eq!(screen.is_there("search-models"), has_search, "{many}");
  }

  let held = stage.holds(|ask| matches!(ask, Ask::Models(_)));
  let (mut screen, _) = of_its_own(&stage, with(OPENROUTER, "model-1", None));
  assert!(!screen.is_there("search-models"));
  held.go();
  screen.awaits_id("search-models");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("search-models"));
}

#[test]
fn agent_menu_of_the_settings_counts_a_typed_effort_at_once() {
  let stage = Stage::drawn();
  let sonnet = "anthropic/claude-sonnet-5.6";
  let heard = Arc::<Mutex<Vec<With>>>::default();
  let on_choose: Arc<dyn Fn(With) + Send + Sync> = {
    let heard = heard.clone();
    Arc::new(move |with| heard.lock().unwrap().push(with))
  };
  let handle = Arc::new(Mutex::new(None::<Handle>));
  let mut screen = Screen::of(&stage, BEGUN, move |ctx| {
    let mut handle = handle.lock().unwrap();
    let handle = handle.get_or_insert_with(|| Handle::new(ctx)).clone();
    let menu = ModelMenuProps {
      handle: handle.clone(),
      chosen: with(OPENROUTER, sonnet, None),
      on_choose: on_choose.clone(),
    };
    Column::new()
      .padding(360.0)
      .child(handle.on(menu_button(sonnet)).id("opens").mount(ctx))
      .child(ctx.mount::<ModelMenu>(menu))
      .into()
  });
  screen.reduce_motion();
  press(&mut screen, "opens");
  press(&mut screen, "effort");
  write(&mut screen, "low");
  press(&mut screen, "more-models");
  assert_eq!(
    says(&screen, "effort"),
    "Effort low",
    "though the runner has not told it yet"
  );
  press(&mut screen, "model-x-ai/grok-5");
  assert_eq!(
    *heard.lock().unwrap(),
    [
      with(OPENROUTER, sonnet, Some("low")),
      with(OPENROUTER, "x-ai/grok-5", Some("low"))
    ]
  );

  press(&mut screen, "opens");
  press(&mut screen, "effort");
  write(&mut screen, "max");
  key(&mut screen, "Enter");
  assert!(!screen.is_there("model-menu"), "as after a click on one");
  assert_eq!(
    heard.lock().unwrap().last(),
    Some(&with(OPENROUTER, sonnet, Some("max"))),
    "whoever opened it has taken nothing over"
  );
}

#[test]
fn agent_menu_renders_only_what_shows_it() {
  let stage = Stage::drawn();
  let mut screen = begun(&stage);
  let of_the_chat: ChatId = CSV;
  let renders = screen.renders(|screen| {
    stage.change(|world| world.limits = vec![limit(CLAUDE, None, None)]);
    stage.chat(of_the_chat, |chat| chat.step(Step::Text("One word more.".to_owned())));
    screen.settle();
  });
  let own: Vec<_> = renders.keys().filter(|name| name.contains("agent_menu")).collect();
  assert!(own.is_empty(), "nothing of it is shown: {renders:?}");
  assert!(matches!(screen.desk.known.models(CLAUDE).get_untracked(), Said::Is(_)));
}

#[test]
fn agent_menu_opens_where_a_low_window_has_more_room() {
  for (width, height) in [(720, 480), (640, 480), (1280, 520), (720, 620)] {
    let stage = Stage::drawn();
    let mut screen = Screen::on(&stage);
    screen.resize(width, height);
    screen.settle();
    uses(&screen, &used_last());
    press(&mut screen, "agent");
    for page in ["", "agent-Claude Code", "agent-OpenRouter"] {
      if !page.is_empty() {
        press(&mut screen, page);
      }
      let (menu, button) = (screen.bounds("agent-menu"), screen.bounds("agent"));
      let bar = screen.bounds("title-bar");
      let of = format!("{page} at {width} x {height}: {menu:?}, {button:?}");
      let is_above = menu.y + menu.height <= button.y;
      assert!(is_above || menu.y >= button.y + button.height, "{of}");
      assert!(
        menu.y >= bar.y + bar.height && menu.y + menu.height <= height as f32 - 8.0,
        "{of}"
      );
      assert_eq!(screen.sticks_out_of("agent-menu"), [""; 0], "{of}");
      if !page.is_empty() {
        press(&mut screen, "back-to-agents");
      }
    }
    screen.hover("agent-Claude Code");
    screen.settle();
    screen.picture(&format!("agent-menu-low-{width}-{height}"));
    press(&mut screen, "agent-DeepSeek");
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("agent-menu"));
  }
}
