use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::devices::Line;
use simpleharness_link::phone::{Chat, Now};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::connect::{SIDE, Says, goes};
use super::new_chat::{NewChat, NewChatSheet};
use crate::computer::Computer;
use crate::frame::path_of;
use crate::live::needs_the_person;
use crate::look::{BAR, MARGIN, NOT_NOW, PRESSED, Size, TOUCH, line, symbol};
use crate::parts::bar::{over, screen};
use crate::parts::buttons::{round_glass, round_strong};
use crate::parts::card::Card;
use crate::parts::rows::{divided, foot, head};
use crate::parts::{ALL, agent_mark, on_glass};
use crate::phone::Phone;
use crate::says;

const BOTTOM: f32 = 48.0;
const UNDER: f32 = 10.0;
const MARK: f32 = 26.0;
/// From the title to what stands alone in the list.
const ALONE: f32 = 122.0;

pub struct Chats {
  writes_new: Signal<bool>,
}

impl Component for Chats {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      writes_new: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    let safe = ctx.safe_area();
    let title = Row::new()
      .width(ALL)
      .height(50.0)
      .align_items(Alignment::Center)
      .child(line(&words.t("chats.title"), Size::LargeTitle, Shade::Text));
    let list = Column::new()
      .width(ALL)
      .padding_top(safe.top + BAR + 4.0)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom + UNDER + BOTTOM + MARGIN)
      .spacing(8.0)
      .child(title)
      .child(ctx.mount_keyed::<Groups>("groups", phone.clone()));
    let list = ScrollVertical::new(list).id("chats").size(ALL, ALL);
    let top = ctx.mount_keyed::<Top>("top", phone.clone());
    let new = NewChat {
      phone,
      open: self.writes_new.clone(),
    };
    let bottom = ctx.mount_keyed::<Bottom>("bottom", new.clone());
    Column::new()
      .size(ALL, ALL)
      .child(screen(Shade::Frame, list, top, Some(bottom)))
      .child(ctx.mount_keyed::<NewChatSheet>("new", new))
  }
}

fn is_loaded(phone: &Phone) -> bool {
  phone
    .computers
    .with(|all| all.iter().any(|computer| computer.is_loaded.get()))
}

struct Bottom;

impl Component for Bottom {
  type Props = NewChat;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let NewChat { phone, open } = ctx.props::<NewChat>().clone();
    let words = Words::of(ctx);
    let is_loaded = is_loaded(&phone);
    if is_loaded && phone.projects().is_empty() {
      return Element::new();
    }
    let searches = goes(ctx, "/search");
    let search = Button::empty()
      .id("search")
      .width(ALL)
      .height(BOTTOM)
      .padding_horizontal(14.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .active(|style| style.opacity(PRESSED))
      .child(symbol("search").size(18.0).color(Shade::Soft))
      .child(line(&words.t("chats.search"), Size::Body, Shade::Soft))
      .on_click(move |_| {
        if is_loaded {
          searches();
        }
      });
    // Half seen through, glass loses its left edge.
    let search = match is_loaded {
      true => on_glass(ctx, search),
      false => search.background(Shade::Raised2).into(),
    };
    let new = round_strong("new-chat", words.t("chats.new"), "square-pen", BOTTOM, move || {
      if is_loaded {
        open.set(true);
      }
    });
    Row::new()
      .width(ALL)
      .padding_horizontal(MARGIN)
      .padding_bottom(ctx.safe_area().bottom + UNDER)
      .spacing(12.0)
      .opacity(if is_loaded { 1.0 } else { NOT_NOW })
      .overflow_visible()
      .child(Row::new().flex(1.0).overflow_visible().child(search))
      .child(new)
      .into()
  }
}

struct Top;

impl Component for Top {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let computers = ctx.props::<Phone>().computers.get();
    let words = Words::of(ctx);
    let mark = match computers.iter().any(Computer::is_there) {
      true => Shade::Added,
      false => Shade::Soft,
    };
    let says = match &computers[..] {
      [only] => only.name.get().into(),
      all => words.t_count("chats.computers", all.len()),
    };
    let settings = goes(ctx, "/settings");
    let chip = Button::empty()
      .id("computer")
      .height(TOUCH)
      .padding_horizontal(14.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .active(|style| style.opacity(PRESSED))
      .child(Row::new().size(8.0, 8.0).rounded(Radius::Full).background(mark))
      .child(line(&says, Size::SubheadMedium, Shade::Text))
      .on_click(move |_| settings());
    let opens = goes(ctx, "/settings");
    let gear = round_glass(ctx, "settings", words.t("chats.settings"), "settings", opens);
    let top = Row::new()
      .width(ALL)
      .justify(Justify::SpaceBetween)
      .overflow_visible()
      .child(on_glass(ctx, chip))
      .child(gear);
    over(ctx, Shade::Frame, top)
  }
}

/// A chat, and what is said of where it is.
#[derive(Clone)]
pub struct Known {
  pub computer: Computer,
  pub chat: Arc<Chat>,
  pub project: Arc<str>,
}

/// Those of all computers, the last ones first.
pub fn all_chats(phone: &Phone) -> Vec<Known> {
  let mut all: Vec<Known> = Vec::new();
  for computer in &*phone.computers.get() {
    let projects = computer.projects.get();
    for chat in computer.chats.get().values() {
      let project = projects.iter().find(|project| project.id == chat.project);
      // One that was taken out of the list there still has its folder.
      let name = project.map_or_else(|| folder_name(&chat.project), |project| &project.name);
      all.push(Known {
        computer: computer.clone(),
        chat: chat.clone(),
        project: name.into(),
      });
    }
  }
  all.sort_by_key(|known| std::cmp::Reverse(known.chat.changed));
  all
}

fn folder_name(path: &str) -> &str {
  path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path)
}

struct Groups;

impl Component for Groups {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    let relay = relay(ctx, &phone, &words);
    let is_reached = relay.is_none();
    let all = Column::new().width(ALL).spacing(8.0).with_children(relay);
    let mut known = all_chats(&phone);
    known.retain(|of| !of.chat.put_away);
    if known.is_empty() {
      let says = alone(&phone, &words, is_reached).map(|says| {
        Column::new()
          .width(ALL)
          .padding_top(ALONE)
          .padding_horizontal(SIDE - MARGIN)
          .child(says.draw())
      });
      return all.with_children(says);
    }
    let (urgent, others): (Vec<_>, Vec<_>) = known.into_iter().partition(|of| needs_the_person(of.chat.now));
    let mut groups = vec![(words.t("chats.needs_you"), Names::ProjectAndComputer, urgent)];
    for of in others {
      // Not the first one, which can have the name of a project.
      match groups[1..].iter_mut().find(|(name, ..)| *name == of.project) {
        Some((.., chats)) => chats.push(of),
        None => groups.push((of.project.clone(), Names::Computer, vec![of])),
      }
    }
    groups.retain(|(_, _, chats)| !chats.is_empty());
    let mut drawn: Vec<Element> = Vec::new();
    for (name, names, chats) in groups {
      let chats = chats.into_iter().map(|of| row(ctx, &phone, of, names));
      let chats = chats.collect();
      drawn.push(head(&name));
      drawn.push(rows(chats));
    }
    all
      .with_children(drawn)
      .with_children(is_reached.then(|| missing(&phone, &words)).into_iter().flatten())
  }
}

fn relay(ctx: &mut Ctx, phone: &Phone, words: &Words) -> Option<Element> {
  let relay = [("relay", &*phone.relay)];
  let (key, offers) = match phone.line.get() {
    Line::Connected | Line::Connecting => return None,
    Line::NotReached => ("chats.relay_is_silent", ("relay-again", "talk.again")),
    Line::NotIn => ("chats.not_in_the_relay", ("relay-settings", "chats.settings")),
  };
  let says = words.t_args(key, relay);
  let card = Card {
    id: "relay-says",
    says: &says,
    shade: Shade::Attention,
    is_in_a_sheet: false,
  };
  let (id, label) = offers;
  let label = words.t(label);
  if id == "relay-settings" {
    return Some(card.offers(id, &label, goes(ctx, "/settings")));
  }
  let phone = phone.clone();
  Some(card.offers(id, &label, move || phone.tries_again()))
}

/// Why chats of a computer may not be there, or not be as they are now.
fn missing(phone: &Phone, words: &Words) -> Vec<Element> {
  let computers = phone.computers.get();
  let says = computers.iter().filter_map(|computer| {
    let away = says::away(words, computer);
    let loads = || {
      let name = computer.name.get();
      (!computer.is_loaded.get()).then(|| words.t_args("chats.loads", [("computer", &*name)]))
    };
    away.or_else(loads).map(|says| foot(&says))
  });
  says.collect()
}

fn alone(phone: &Phone, words: &Words, is_reached: bool) -> Option<Says> {
  let computers = phone.computers.get();
  let says = |symbol, title, text| {
    Some(Says {
      symbol,
      title: words.t(title),
      text,
    })
  };
  if is_loaded(phone) {
    return match phone.projects().is_empty() {
      true => says("folder", "chats.no_projects", words.t("chats.no_projects_text")),
      false => says("message-square", "chats.no_chats", words.t("chats.no_chats_text")),
    };
  }
  if !is_reached {
    return None;
  }
  let names: Vec<String> = computers.iter().map(|computer| computer.name.get()).collect();
  if !computers.is_empty() && computers.iter().all(Computer::is_away) {
    let text = match &computers[..] {
      [only] => says::away(words, only).unwrap_or_default(),
      _ => words.t("chats.all_offline_text"),
    };
    return says("monitor", "chats.all_offline", text);
  }
  let text = match &names[..] {
    [] => words.t("chats.from_yours"),
    [only] => words.t_args("chats.from_one", [("computer", &**only)]),
    [first, second] => words.t_args("chats.from_two", [("first", &**first), ("second", &**second)]),
    all => words.t_count("chats.from_many", all.len()),
  };
  says("loader", "chats.loading", text)
}

pub fn rows(rows: Vec<Element>) -> Element {
  divided(Shade::Panel, MARGIN + MARK + 12.0, rows)
}

/// What a row says of where its chat is. A computer has a name in it only if there are several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
  Computer,
  ProjectAndComputer,
  ProjectAsWords,
}

pub fn row(ctx: &mut Ctx, phone: &Phone, known: Known, names: Names) -> Element {
  let Known {
    computer,
    chat,
    project,
  } = known;
  let looked_at = |seen: &crate::kept::Seen| !seen.is_new(chat.id, chat.changed);
  let kept = &phone.around().kept;
  let is_new = chat.now == Now::Done
    && kept
      .seen
      .with(|all| all.get(&computer.id).is_some_and(|seen| !looked_at(seen)));
  let key = path_of(&computer.id, chat.id);
  let has_many = phone.computers.with(|all| all.len()) > 1;
  let of = Of {
    phone: phone.clone(),
    computer: has_many.then(|| computer.name.get()),
    is_there: computer.is_there(),
    path: key.clone(),
    chat,
    project,
    is_new,
    names,
  };
  ctx.mount_keyed::<ChatRow>(&key, of)
}

#[derive(Clone, PartialEq)]
struct Of {
  phone: Phone,
  computer: Option<String>,
  is_there: bool,
  path: String,
  chat: Arc<Chat>,
  project: Arc<str>,
  is_new: bool,
  names: Names,
}

struct ChatRow;

impl Component for ChatRow {
  type Props = Of;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<Of>().clone();
    let words = Words::of(ctx);
    let chat = &of.chat;
    let is_search = of.names == Names::ProjectAsWords;
    let (sign, says, shade) = match is_search {
      true if chat.put_away => {
        let says = words.t_args("chats.archived", [("project", &*of.project)]);
        (None, says, Shade::Soft)
      }
      true => (None, of.project.clone(), Shade::Soft),
      false => state(&of, &words),
    };
    let is_strong = !is_search && matches!(shade, Shade::Attention | Shade::Link);
    let title = if is_strong { Size::BodyStrong } else { Size::Body };
    let title = line(&says::title(&words, chat), title, Shade::Text).max_lines(1);
    let when = says::ago(&words, of.phone.around(), chat.changed);
    let title_and_time = Row::new()
      .width(ALL)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .child(title.flex(1.0).min_width(0.0))
      .child(line(&when, Size::Subhead, Shade::Soft));
    let says = Row::new()
      .width(ALL)
      .spacing(6.0)
      .align_items(Alignment::Center)
      .with_children(sign)
      .child(line(&says, Size::Subhead, shade).max_lines(1).flex(1.0).min_width(0.0));
    let place = of.computer.as_deref().map(|computer| {
      let place = match of.names {
        Names::ProjectAndComputer => {
          let of = [("project", &*of.project), ("computer", computer)];
          words.t_args("chats.place", of)
        }
        Names::Computer | Names::ProjectAsWords => computer.into(),
      };
      line(&place, Size::Footnote, Shade::Soft).max_lines(1)
    });
    let all = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(3.0)
      .child(title_and_time)
      .child(says)
      .with_children(place);
    let (navigator, path) = (ctx.navigator(), of.path.clone());
    Button::empty()
      .id(format!("chat-{}", chat.id))
      .width(ALL)
      .padding_horizontal(MARGIN)
      .padding_vertical(12.0)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .active(|style| style.background(Shade::Raised2))
      .child(agent_mark(ctx, chat.agent, &chat.agent_name, MARK))
      .child(all)
      .on_click(move |_| {
        if let Some(navigator) = &navigator {
          navigator.push(&*path);
        }
      })
  }
}

fn state(of: &Of, words: &Words) -> (Option<Element>, Arc<str>, Shade) {
  let chat = &of.chat;
  let asks = |name, says| {
    let sign = symbol(name).size(14.0).color(Shade::Attention);
    (Some(sign.into()), words.t(says), Shade::Attention)
  };
  let quiet = |says| (None, says, Shade::Soft);
  match chat.now {
    Now::WantsCommand => asks("shield-question", "chats.wants_command"),
    Now::WantsChange => asks("shield-question", "chats.wants_change"),
    Now::Wants => asks("shield-question", "chats.wants"),
    Now::HasQuestion => asks("circle-help", "chats.has_question"),
    Now::HasPlan => asks("circle-help", "chats.has_plan"),
    Now::AtWork => {
      let turns = symbol("loader-circle").size(14.0).color(Shade::Soft).spin(true);
      let says = match (&chat.plans, &chat.does) {
        (Some(plans), _) => plans.as_str().into(),
        (None, Some(does)) => says::step(words, does),
        (None, None) => words.t("steps.works"),
      };
      (of.is_there.then(|| turns.into()), says, Shade::Soft)
    }
    Now::Done if of.is_new => {
      let dot = Row::new().size(9.0, 9.0).rounded(Radius::Full).background(Shade::Link);
      (Some(dot.into()), words.t("chats.new_answer"), Shade::Link)
    }
    Now::Stopped => quiet(words.t("chats.stopped")),
    Now::Failed => quiet(words.t("chats.failed")),
    Now::Done | Now::New | Now::Unknown => quiet(chat.agent_name.as_str().into()),
  }
}
