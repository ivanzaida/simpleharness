use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::new_chat::{NewChat, NewChatSheet};
use crate::look::{BAR, MARGIN, PRESSED, Size, TOUCH, line, symbol};
use crate::made_up::Chat;
use crate::parts::bar::{over, screen};
use crate::parts::buttons::{round_glass, round_strong};
use crate::parts::rows::{group, head};
use crate::parts::{ALL, agent_mark, divider, field, on_glass};
use crate::phone::{Now, Phone};

const BOTTOM: f32 = 48.0;
const UNDER: f32 = 10.0;
const MARK: f32 = 26.0;

pub struct Chats {
  query: Signal<String>,
  writes_new: Signal<bool>,
}

impl Component for Chats {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      query: Signal::new(String::new()),
      writes_new: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    let safe = ctx.safe_area();
    let groups = ctx.mount::<Groups>(Listed {
      phone: phone.clone(),
      query: self.query.clone(),
    });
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
      .child(groups);
    let list = ScrollVertical::new(list).id("chats").size(ALL, ALL);

    let [chip, gear] = std::array::from_fn(|_| {
      let navigator = ctx.navigator();
      move || {
        if let Some(navigator) = &navigator {
          navigator.push("/settings");
        }
      }
    });
    let computer = Button::empty()
      .id("computer")
      .height(TOUCH)
      .padding_horizontal(14.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .active(|style| style.opacity(PRESSED))
      .child(Row::new().size(8.0, 8.0).rounded(Radius::Full).background(Shade::Added))
      .child(line(&phone.world.computer, Size::SubheadMedium, Shade::Text))
      .on_click(move |_| chip());
    let top = Row::new()
      .width(ALL)
      .justify(Justify::SpaceBetween)
      .overflow_visible()
      .child(on_glass(ctx, computer))
      .child(round_glass(
        ctx,
        "settings",
        words.t("chats.settings"),
        "settings",
        gear,
      ));
    let top = over(ctx, Shade::Frame, top);

    let opens = self.writes_new.clone();
    let search = ctx.mount::<Search>(Query(self.query.clone()));
    let new = round_strong("new-chat", words.t("chats.new"), "square-pen", BOTTOM, move || {
      opens.set(true);
    });
    let bottom = Row::new()
      .width(ALL)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom + UNDER)
      .spacing(12.0)
      .overflow_visible()
      .child(Row::new().flex(1.0).overflow_visible().child(search))
      .child(new);
    let sheet = ctx.mount::<NewChatSheet>(NewChat {
      phone,
      open: self.writes_new.clone(),
    });
    Column::new()
      .size(ALL, ALL)
      .child(screen(Shade::Frame, list, top, Some(bottom.into())))
      .child(sheet)
  }
}

#[derive(Clone)]
struct Query(Signal<String>);

impl PartialEq for Query {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct Search;

impl Component for Search {
  type Props = Query;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let query = ctx.props::<Query>().0.clone();
    let hint = Words::of(ctx).t("chats.search");
    let field = field(ctx, "search", query, &hint, Size::Body)
      .single_line()
      .flex(1.0)
      .min_width(0.0);
    let pill = Row::new()
      .width(ALL)
      .height(BOTTOM)
      .padding_horizontal(14.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .child(symbol("search").size(18.0).color(Shade::Soft))
      .child(field);
    on_glass(ctx, pill)
  }
}

#[derive(Clone)]
struct Listed {
  phone: Phone,
  query: Signal<String>,
}

impl PartialEq for Listed {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && self.query.id() == other.query.id()
  }
}

struct Groups;

impl Component for Groups {
  type Props = Listed;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Listed { phone, query } = ctx.props::<Listed>().clone();
    let words = Words::of(ctx);
    let query = query.get().trim().to_lowercase();
    let is_shown = |chat: &&Chat| {
      let live = phone.live(&chat.id);
      let is_hidden = live.is_archived.get() && query.is_empty();
      let has_the_name = live.title.with(|title| title.to_lowercase().contains(&query));
      live.is_listed.get() && !is_hidden && has_the_name
    };
    let needs = |chat: &Chat| phone.now(chat).needs_the_person();
    let all = phone.world.projects.iter().flat_map(|project| &project.chats);
    let mut groups = vec![(
      words.t("chats.needs_you"),
      all.filter(is_shown).filter(|chat| needs(chat)).collect::<Vec<_>>(),
    )];
    groups.extend(phone.world.projects.iter().map(|project| {
      let chats = project.chats.iter().filter(is_shown).filter(|chat| !needs(chat));
      (Arc::from(&*project.name), chats.collect())
    }));
    groups.retain(|(_, chats)| !chats.is_empty());

    let mut drawn: Vec<Element> = Vec::new();
    for (name, chats) in &groups {
      drawn.push(head(name));
      let mut rows: Vec<Element> = Vec::new();
      for chat in chats {
        if !rows.is_empty() {
          rows.push(divider(Shade::Line, MARGIN + MARK + 12.0, MARGIN));
        }
        rows.push(ctx.mount_keyed::<ChatRow>(
          &chat.id,
          Of {
            phone: phone.clone(),
            chat: Arc::from(&*chat.id),
          },
        ));
      }
      drawn.push(group(Shade::Panel, rows));
    }
    if drawn.is_empty() {
      drawn.push(line(&words.t("chats.nothing"), Size::Body, Shade::Soft).into());
    }
    Column::new().width(ALL).spacing(8.0).with_children(drawn)
  }
}

#[derive(Clone, PartialEq)]
struct Of {
  phone: Phone,
  chat: Arc<str>,
}

struct ChatRow;

impl Component for ChatRow {
  type Props = Of;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Of { phone, chat } = ctx.props::<Of>().clone();
    let words = Words::of(ctx);
    let (_, chat) = phone.world.chat(&chat).expect("the list has it from there");
    let now = phone.now(chat);
    let is_strong = now.needs_the_person() || now == Now::Answered;
    let title = if is_strong { Size::BodyStrong } else { Size::Body };
    let title_and_time = Row::new()
      .width(ALL)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .child(
        line(&phone.live(&chat.id).title.get(), title, Shade::Text)
          .max_lines(1)
          .flex(1.0)
          .min_width(0.0),
      )
      .child(line(&chat.when, Size::Subhead, Shade::Soft));
    let last_sent = phone.live(&chat.id).sent.with(|sent| sent.last().cloned());
    let said = match (&*chat.says, last_sent) {
      ("", Some(sent)) => Arc::from(sent.text),
      (says, _) => Arc::from(says),
    };
    let sign = |name| Element::from(symbol(name).size(14.0).color(Shade::Attention));
    let (sign, says, shade) = match now {
      Now::WantsCommand => (
        Some(sign("shield-question")),
        words.t("chats.wants_command"),
        Shade::Attention,
      ),
      Now::WantsChange => (
        Some(sign("shield-question")),
        words.t("chats.wants_change"),
        Shade::Attention,
      ),
      Now::HasQuestion => (
        Some(sign("circle-help")),
        words.t("chats.has_question"),
        Shade::Attention,
      ),
      Now::HasPlan => (Some(sign("circle-help")), words.t("chats.has_plan"), Shade::Attention),
      Now::AtWork => {
        let turns = symbol("loader-circle").size(14.0).color(Shade::Soft).spin(true);
        (Some(turns.into()), said, Shade::Soft)
      }
      Now::Answered => {
        let dot = Row::new().size(9.0, 9.0).rounded(Radius::Full).background(Shade::Link);
        (Some(dot.into()), words.t("chats.new_answer"), Shade::Link)
      }
      Now::Stopped => (None, words.t("chats.stopped"), Shade::Soft),
      Now::Quiet => (None, said, Shade::Soft),
    };
    let foot = Row::new()
      .width(ALL)
      .spacing(6.0)
      .align_items(Alignment::Center)
      .with_children(sign)
      .child(line(&says, Size::Subhead, shade).max_lines(1).flex(1.0).min_width(0.0));
    let both = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(3.0)
      .child(title_and_time)
      .child(foot);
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
      .child(agent_mark(ctx, &chat.agent.id, MARK))
      .child(both)
      .on_click(move |_| {
        if let Some(navigator) = &navigator {
          navigator.push(&*path);
        }
      })
  }
}
