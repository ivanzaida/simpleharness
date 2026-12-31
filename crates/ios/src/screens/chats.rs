use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::connect::{SIDE, Says, goes};
use super::new_chat::{NewChat, NewChatSheet};
use crate::look::{BAR, MARGIN, NOT_NOW, PRESSED, Size, TOUCH, line, symbol};
use crate::made_up::{Chat, Entry, Project};
use crate::parts::bar::{over, screen};
use crate::parts::buttons::{round_glass, round_strong};
use crate::parts::rows::{divided, head};
use crate::parts::{ALL, agent_mark, on_glass};
use crate::phone::{Now, Phone};
use crate::stubs::Stub;

const BOTTOM: f32 = 48.0;
const UNDER: f32 = 10.0;
const MARK: f32 = 26.0;
/// From the title to what stands alone in the list.
const ALONE: f32 = 122.0;
const A_MOMENT: Duration = Duration::from_millis(1200);

pub struct Chats {
  writes_new: Signal<bool>,
}

impl Component for Chats {
  type Props = Phone;

  fn create(ctx: &mut Ctx) -> Self {
    let phone = ctx.props::<Phone>().clone();
    let is_loaded = phone.is_loaded.get_untracked();
    let loads = ctx.create_timeout(A_MOMENT, move || {
      Stub::LoadChats.stands_in();
      phone.is_loaded.set(true);
    });
    if !is_loaded {
      loads.restart();
    }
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
    let top = top(ctx, &phone, &words);
    let bottom = (!phone.world.projects.is_empty()).then(|| self.bottom(ctx, &phone, &words));
    let new = NewChat {
      phone: phone.clone(),
      open: self.writes_new.clone(),
    };
    let sheet = (!phone.world.projects.is_empty()).then(|| ctx.mount_keyed::<NewChatSheet>("new", new));
    Column::new()
      .size(ALL, ALL)
      .child(screen(Shade::Frame, list, top, bottom))
      .with_children(sheet)
  }
}

impl Chats {
  fn bottom(&self, ctx: &mut Ctx, phone: &Phone, words: &Words) -> Element {
    let is_loaded = phone.is_loaded.get();
    let (searches, opens) = (goes(ctx, "/search"), self.writes_new.clone());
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
        opens.set(true);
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

fn top(ctx: &mut Ctx, phone: &Phone, words: &Words) -> Element {
  let computers = &phone.world.computers;
  let is_there = computers
    .iter()
    .any(|computer| phone.offline_since(&computer.name).is_none());
  let mark = match is_there && phone.is_loaded.get() {
    true => Shade::Added,
    false => Shade::Soft,
  };
  let says = match &computers[..] {
    [only] => Arc::from(&*only.name),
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

struct Groups;

impl Component for Groups {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    if let Some(says) = alone(&phone, &words) {
      let says = Column::new()
        .width(ALL)
        .padding_top(ALONE)
        .padding_horizontal(SIDE - MARGIN)
        .child(says.draw());
      return Element::from(says);
    }
    let needs = |chat: &Chat| phone.now(chat).needs_the_person();
    let mut groups = vec![(words.t("chats.needs_you"), Names::ProjectAndComputer, Vec::new())];
    for project in &phone.world.projects {
      let shown = project.chats.iter().filter(|chat| is_shown(&phone, chat));
      let (urgent, others): (Vec<&Chat>, _) = shown.partition(|chat| needs(chat));
      groups[0].2.extend(urgent);
      groups.push((Arc::from(&*project.name), Names::Computer, others));
    }
    groups.retain(|(_, _, chats)| !chats.is_empty());

    let mut drawn: Vec<Element> = Vec::new();
    for (name, names, chats) in groups {
      let chats = chats.into_iter().map(|chat| {
        let of = Of {
          phone: phone.clone(),
          chat: chat.id.clone(),
          names,
        };
        ctx.mount_keyed::<ChatRow>(&chat.id, of)
      });
      drawn.push(head(&name));
      drawn.push(rows(chats.collect()));
    }
    Column::new().width(ALL).spacing(8.0).with_children(drawn).into()
  }
}

fn is_shown(phone: &Phone, chat: &Chat) -> bool {
  let live = phone.live(&chat.id);
  live.is_listed.get() && !live.is_archived.get()
}

fn alone(phone: &Phone, words: &Words) -> Option<Says> {
  let (symbol, title, text) = if !phone.is_loaded.get() {
    let names: Vec<&str> = phone.world.computers.iter().map(|computer| &*computer.name).collect();
    let text = match &names[..] {
      [only] => words.t_args("chats.from_one", [("computer", *only)]),
      [first, second] => words.t_args("chats.from_two", [("first", *first), ("second", *second)]),
      all => words.t_count("chats.from_many", all.len()),
    };
    ("loader", words.t("chats.loading"), text)
  } else if phone.world.projects.is_empty() {
    let text = words.t("chats.no_projects_text");
    ("folder", words.t("chats.no_projects"), text)
  } else {
    let mut all = phone.world.projects.iter().flat_map(|project: &Project| &project.chats);
    if all.any(|chat| is_shown(phone, chat)) {
      return None;
    }
    let text = words.t("chats.no_chats_text");
    ("message-square", words.t("chats.no_chats"), text)
  };
  Some(Says { symbol, title, text })
}

pub fn rows(rows: Vec<Element>) -> Element {
  divided(Shade::Panel, MARGIN + MARK + 12.0, rows)
}

pub fn by_last_used(chats: &mut [&Chat]) {
  chats.sort_by_key(|chat| {
    let unit = chat.when.trim_start_matches(|part: char| part.is_ascii_digit());
    let number: u32 = chat.when[..chat.when.len() - unit.len()].parse().unwrap_or_default();
    number
      * match unit {
        "m" => 1,
        "h" => 60,
        "d" => 60 * 24,
        "w" => 60 * 24 * 7,
        _ => 0,
      }
  });
}

/// What a row says of where its chat is. A computer has a name in it only if there are several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
  Computer,
  ProjectAndComputer,
  ProjectAsWords,
}

#[derive(Clone, PartialEq)]
pub struct Of {
  pub phone: Phone,
  pub chat: String,
  pub names: Names,
}

pub struct ChatRow;

impl Component for ChatRow {
  type Props = Of;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Of { phone, chat, names } = ctx.props::<Of>().clone();
    let words = Words::of(ctx);
    let (project, chat) = phone.world.chat(&chat).expect("the list has it from there");
    let live = phone.live(&chat.id);
    let is_search = names == Names::ProjectAsWords;
    let (sign, says, shade) = match is_search {
      true if live.is_archived.get() => {
        let says = words.t_args("chats.archived", [("project", &*project.name)]);
        (None, says, Shade::Soft)
      }
      true => (None, Arc::from(&*project.name), Shade::Soft),
      false => state(&phone, chat, &words),
    };
    let is_strong = !is_search && matches!(shade, Shade::Attention | Shade::Link);
    let title = if is_strong { Size::BodyStrong } else { Size::Body };
    let title = line(&live.title.get(), title, Shade::Text).max_lines(1);
    let title_and_time = Row::new()
      .width(ALL)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .child(title.flex(1.0).min_width(0.0))
      .child(line(&chat.when, Size::Subhead, Shade::Soft));
    let says = Row::new()
      .width(ALL)
      .spacing(6.0)
      .align_items(Alignment::Center)
      .with_children(sign)
      .child(line(&says, Size::Subhead, shade).max_lines(1).flex(1.0).min_width(0.0));
    let place = (phone.world.computers.len() > 1).then(|| {
      let place = match names {
        Names::ProjectAndComputer => {
          let of = [("project", &*project.name), ("computer", &*chat.computer)];
          words.t_args("chats.place", of)
        }
        Names::Computer | Names::ProjectAsWords => Arc::from(&*chat.computer),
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
    let navigator = ctx.navigator();
    let path = format!("/chat/{}", chat.id);
    Button::empty()
      .id(format!("chat-{}", chat.id))
      .width(ALL)
      .padding_horizontal(MARGIN)
      .padding_vertical(12.0)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .active(|style| style.background(Shade::Raised2))
      .child(agent_mark(ctx, &chat.agent, MARK))
      .child(all)
      .on_click(move |_| {
        if let Some(navigator) = &navigator {
          navigator.push(&*path);
        }
      })
  }
}

fn state(phone: &Phone, chat: &Chat, words: &Words) -> (Option<Element>, Arc<str>, Shade) {
  let sign = |name| Some(symbol(name).size(14.0).color(Shade::Attention).into());
  let is_there = phone.offline_since(&chat.computer).is_none();
  match phone.now(chat) {
    Now::WantsCommand => (
      sign("shield-question"),
      words.t("chats.wants_command"),
      Shade::Attention,
    ),
    Now::WantsChange => (sign("shield-question"), words.t("chats.wants_change"), Shade::Attention),
    Now::HasQuestion => (sign("circle-help"), words.t("chats.has_question"), Shade::Attention),
    Now::HasPlan => (sign("circle-help"), words.t("chats.has_plan"), Shade::Attention),
    Now::AtWork => {
      let turns = symbol("loader-circle").size(14.0).color(Shade::Soft).spin(true);
      (is_there.then(|| turns.into()), said(phone, chat), Shade::Soft)
    }
    Now::Answered => {
      let dot = Row::new().size(9.0, 9.0).rounded(Radius::Full).background(Shade::Link);
      (Some(dot.into()), words.t("chats.new_answer"), Shade::Link)
    }
    Now::Stopped => (None, words.t("chats.stopped"), Shade::Soft),
    Now::Broke | Now::Quiet => (None, said(phone, chat), Shade::Soft),
  }
}

fn said(phone: &Phone, chat: &Chat) -> Arc<str> {
  if !chat.says.is_empty() {
    return Arc::from(&*chat.says);
  }
  let last_sent = phone.live(&chat.id).talk.with(|talk| {
    let mut sent = talk.iter().rev();
    sent.find_map(|entry| match entry {
      Entry::Yours { yours, .. } => Some(Arc::from(&**yours)),
      _ => None,
    })
  });
  last_sent.unwrap_or_default()
}
