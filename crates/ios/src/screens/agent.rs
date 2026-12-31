use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, ReturnKey, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use crate::look::{GROUP, MARGIN, NOT_NOW, ROW, Size, TOUCH, symbol};
use crate::made_up::{Account, Agent, Choice};
use crate::parts::buttons::small;
use crate::parts::card::Card;
use crate::parts::menu::{Choosing, ChoosingRow, Offer};
use crate::parts::rows::{INSET, ListRow, divided, small_head};
use crate::parts::sheet::{Inside, most, sheet_with};
use crate::parts::{ALL, field};
use crate::phone::Phone;
use crate::stubs::Stub;

const AT_FIRST: usize = 5;
const NARROW: f32 = 220.0;
const MODES_WIDE: f32 = 300.0;
const AROUND: f32 = 180.0;
const MODES: [Mode; 3] = [Mode::Read, Mode::Write, Mode::Autopilot];

/// `mode` is asked for as well if there is one.
#[derive(Clone)]
pub struct Chosen {
  pub phone: Phone,
  pub open: Signal<bool>,
  pub choice: Signal<Choice>,
  pub mode: Option<Signal<Mode>>,
}

impl PartialEq for Chosen {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && self.open.id() == other.open.id() && self.choice.id() == other.choice.id()
  }
}

/// What is chosen on the page of an agent and only counts with a touch on a model.
#[derive(Clone, PartialEq)]
struct Page {
  agent: String,
  account: String,
  effort: Option<String>,
}

pub struct AgentSheet {
  query: Signal<String>,
  typed: Signal<String>,
  page: Signal<Option<Page>>,
  shows_all: Signal<bool>,
}

impl Component for AgentSheet {
  type Props = Chosen;

  fn create(ctx: &mut Ctx) -> Self {
    let own = Self {
      query: Signal::new(String::new()),
      typed: Signal::new(String::new()),
      page: Signal::new(None),
      shows_all: Signal::new(false),
    };
    let open = ctx.props::<Chosen>().open.clone();
    let (query, typed, page, shows_all) = own.signals();
    ctx.on_effect(move || {
      if open.get() {
        query.set(String::new());
        typed.set(String::new());
        page.set(None);
        shows_all.set(false);
      }
    });
    own
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chosen = ctx.props::<Chosen>().clone();
    let (query, typed, page, shows_all) = self.signals();
    let inside = Sheet {
      chosen: chosen.clone(),
      query,
      typed,
      page,
      shows_all,
    };
    sheet_with(
      ctx,
      chosen.open,
      false,
      || {},
      move |ctx| {
        let words = Words::of(ctx);
        match inside.page.get() {
          Some(page) => inside.page_of(ctx, &words, &page),
          None => inside.first(ctx, &words),
        }
      },
    )
  }
}

impl AgentSheet {
  fn signals(&self) -> (Signal<String>, Signal<String>, Signal<Option<Page>>, Signal<bool>) {
    (
      self.query.clone(),
      self.typed.clone(),
      self.page.clone(),
      self.shows_all.clone(),
    )
  }
}

struct Sheet {
  chosen: Chosen,
  query: Signal<String>,
  typed: Signal<String>,
  page: Signal<Option<Page>>,
  shows_all: Signal<bool>,
}

fn scrolls(ctx: &Ctx, parts: Vec<Element>) -> Element {
  let parts = Column::new().width(ALL).spacing(12.0).with_children(parts);
  ScrollVertical::new(parts)
    .id("agent-middle")
    .width(ALL)
    .max_height(most(ctx, AROUND))
    .into()
}

impl Sheet {
  fn takes(&self, choice: Choice) -> impl Fn() + Send + Sync + 'static {
    let (now, open) = (self.chosen.choice.clone(), self.chosen.open.clone());
    move || {
      Stub::AgentChoice.stands_in();
      now.set(choice.clone());
      open.set(false);
    }
  }

  fn agents(&self) -> &[Agent] {
    &self.chosen.phone.world.agents
  }

  fn first(&self, ctx: &mut Ctx, words: &Words) -> Inside {
    let query = self.query.get().trim().to_lowercase();
    let mut parts = vec![ctx.mount_keyed::<SearchModels>("search", Query(self.query.clone()))];
    if query.is_empty() {
      parts.push(small_head(&words.t("sheets.used_last")));
      parts.push(self.used_last(ctx));
      parts.push(small_head(&words.t("sheets.all_agents")));
      parts.push(self.all_agents(ctx));
      if let Some(mode) = &self.chosen.mode {
        let row = mode_row(ctx, words, "agent-mode", mode);
        parts.push(divided(Shade::Raised2, INSET, [row]));
      }
    } else {
      parts.extend(self.found(ctx, words, &query));
    }
    let middle = scrolls(ctx, parts);
    Inside {
      title: words.t("sheets.agent"),
      back: None,
      parts: vec![middle],
      last: Row::new().into(),
    }
  }

  fn used_last(&self, ctx: &Ctx) -> Element {
    let now = self.chosen.choice.get();
    let used = &self.chosen.phone.world.used_last;
    let rows = used.iter().enumerate().map(|(number, choice)| {
      let says = match &choice.effort {
        Some(effort) => format!("{} {effort}", choice.model),
        None => choice.model.clone(),
      };
      let row = ListRow {
        id: &format!("used-{number}"),
        symbol: None,
        says: &says,
        value: Some(&choice.account),
        ends_with: (*choice == now).then_some("check"),
        shade: Shade::Text,
      };
      row.of_an_agent(ctx, &choice.agent, self.takes(choice.clone()))
    });
    divided(Shade::Raised2, INSET, rows.collect::<Vec<_>>())
  }

  fn all_agents(&self, ctx: &Ctx) -> Element {
    let rows = self.agents().iter().map(|agent| {
      let row = ListRow {
        id: &format!("agent-{}", agent.id),
        symbol: None,
        says: &agent.name,
        value: None,
        ends_with: Some("chevron-right"),
        shade: Shade::Text,
      };
      let (page, now, first) = (self.page.clone(), self.chosen.choice.clone(), Choice::first_of(agent));
      row.of_an_agent(ctx, &agent.id, move || {
        let now = now.get_untracked();
        let of = if now.agent == first.agent { now } else { first.clone() };
        page.set(Some(Page {
          agent: of.agent,
          account: of.account,
          effort: of.effort,
        }));
      })
    });
    divided(Shade::Raised2, INSET, rows.collect::<Vec<_>>())
  }

  fn found(&self, ctx: &Ctx, words: &Words, query: &str) -> Vec<Element> {
    let mut rows: Vec<Element> = Vec::new();
    let mut as_typed: Vec<Element> = Vec::new();
    let typed = self.query.get().trim().to_owned();
    for agent in self.agents() {
      let accounts = agent.accounts.iter().filter(|account| goes(account));
      let row = |rows: &mut Vec<Element>, says: &str, model: &str, account: &str| {
        let id = format!("found-{}-{account}-{model}", agent.id);
        let choice = Choice {
          account: account.to_owned(),
          model: model.to_owned(),
          ..Choice::first_of(agent)
        };
        let row = ListRow {
          id: &id,
          symbol: None,
          says,
          value: Some(account),
          ends_with: None,
          shade: Shade::Text,
        };
        rows.push(row.of_an_agent(ctx, &agent.id, self.takes(choice)));
      };
      let models = agent.models.iter().filter(|model| model.to_lowercase().contains(query));
      for model in models {
        for account in accounts.clone() {
          row(&mut rows, model, model, &account.name);
        }
      }
      if agent.takes_any_name {
        let says = words.t_args("sheets.as_typed", [("name", &*typed)]);
        row(&mut as_typed, &says, &typed, &agent.accounts[0].name);
      }
    }
    let groups = [rows, as_typed].into_iter().filter(|rows| !rows.is_empty());
    groups.map(|rows| divided(Shade::Raised2, INSET, rows)).collect()
  }

  fn page_of(&self, ctx: &mut Ctx, words: &Words, page: &Page) -> Inside {
    let agent = self.chosen.phone.world.agent(&page.agent);
    let account = agent.accounts.iter().find(|account| account.name == page.account);
    let account = account.unwrap_or(&agent.accounts[0]);
    let mut choices = vec![self.account_row(ctx, words, agent, page)];
    if !agent.efforts.is_empty() && !account.is_signed_out {
      choices.push(self.effort_row(ctx, words, agent, page));
    }
    let mut parts = vec![divided(Shade::Raised2, INSET, choices)];
    let card = |says: &str| {
      let card = Card {
        id: "account-says",
        says,
        shade: Shade::Attention,
        is_in_a_sheet: true,
      };
      card.only_says()
    };
    if account.is_signed_out {
      parts.push(card(&words.t("sheets.signed_out")));
    } else {
      if let Some(back) = &account.back_at {
        parts.push(card(&words.t_args("sheets.at_its_limit", [("time", &**back)])));
      }
      parts.push(small_head(&words.t("sheets.model")));
      parts.push(match agent.models.is_empty() {
        true => ctx.mount_keyed::<NameOfModel>(
          "name",
          Typed {
            text: self.typed.clone(),
            chosen: self.chosen.clone(),
            page: page.clone(),
          },
        ),
        false => self.models(words, agent, page, goes(account)),
      });
    }
    let back = self.page.clone();
    let middle = scrolls(ctx, parts);
    Inside {
      title: Arc::from(&*agent.name),
      back: Some(Box::new(move || back.set(None))),
      parts: vec![middle],
      last: Row::new().into(),
    }
  }

  fn account_row(&self, ctx: &mut Ctx, words: &Words, agent: &Agent, page: &Page) -> Element {
    let names: Vec<String> = agent.accounts.iter().map(|account| account.name.clone()).collect();
    let (own, of, all) = (self.page.clone(), page.clone(), names.clone());
    ctx.mount_keyed::<ChoosingRow>(
      "account",
      Choosing {
        id: "account",
        symbol: "circle-user",
        says: words.t("sheets.account"),
        value: Arc::from(&*page.account),
        is_wrong: false,
        width: NARROW,
        chosen: names.iter().position(|name| *name == page.account),
        offers: names.into_iter().map(Offer::plain).collect(),
        picks: Arc::new(move |number| {
          own.set(Some(Page {
            account: all[number].clone(),
            ..of.clone()
          }));
        }),
      },
    )
  }

  fn effort_row(&self, ctx: &mut Ctx, words: &Words, agent: &Agent, page: &Page) -> Element {
    let now = page.effort.clone().unwrap_or_else(|| agent.efforts[0].clone());
    let (own, of, all) = (self.page.clone(), page.clone(), agent.efforts.clone());
    let choice = self.chosen.choice.clone();
    ctx.mount_keyed::<ChoosingRow>(
      "effort",
      Choosing {
        id: "effort",
        symbol: "gauge",
        says: words.t("sheets.effort"),
        chosen: all.iter().position(|effort| *effort == now),
        value: Arc::from(now),
        is_wrong: false,
        width: NARROW,
        offers: all.iter().cloned().map(Offer::plain).collect(),
        picks: Arc::new(move |number| {
          let effort = Some(all[number].clone());
          own.set(Some(Page {
            effort: effort.clone(),
            ..of.clone()
          }));
          let is_this = |now: &Choice| now.agent == of.agent && now.account == of.account;
          if choice.with_untracked(is_this) {
            choice.update(|choice| choice.effort = effort);
          }
        }),
      },
    )
  }

  fn models(&self, words: &Words, agent: &Agent, page: &Page, goes: bool) -> Element {
    let now = self.chosen.choice.get();
    let is_this = now.agent == page.agent && now.account == page.account;
    let shows_all = self.shows_all.get() || agent.models.len() <= AT_FIRST + 1;
    let shown = if shows_all { agent.models.len() } else { AT_FIRST };
    let usual = words.t("sheets.usual_model");
    let shade = if goes { Shade::Text } else { Shade::Soft };
    let rows = agent.models[..shown].iter().enumerate().map(|(number, model)| {
      let row = ListRow {
        id: &format!("model-{number}"),
        symbol: None,
        says: model,
        value: (number == 0).then_some(&*usual),
        ends_with: (is_this && now.model == *model).then_some("check"),
        shade,
      };
      if !goes {
        return row.row(|| {});
      }
      row.row(self.takes(Choice {
        agent: page.agent.clone(),
        account: page.account.clone(),
        model: model.clone(),
        effort: page.effort.clone(),
      }))
    });
    let more = (!shows_all).then(|| {
      let more = self.shows_all.clone();
      let row = ListRow {
        id: "more-models",
        symbol: None,
        says: &words.t_count("sheets.more_models", agent.models.len() - shown),
        value: None,
        ends_with: Some("chevron-down"),
        shade,
      };
      row.row(move || more.set(true))
    });
    divided(Shade::Raised2, MARGIN, rows.chain(more).collect::<Vec<_>>())
  }
}

fn goes(account: &Account) -> bool {
  !account.is_signed_out && account.back_at.is_none()
}

pub fn mode_name(words: &Words, mode: Mode) -> Arc<str> {
  match mode {
    Mode::Read => words.t("words.mode.read"),
    Mode::Write => words.t("words.mode.write"),
    Mode::Autopilot => words.t("words.mode.autopilot"),
  }
}

pub fn mode_row(ctx: &mut Ctx, words: &Words, id: &'static str, mode: &Signal<Mode>) -> Element {
  let now = mode.get();
  let says = |mode| match mode {
    Mode::Read => words.t("words.mode_says.read"),
    Mode::Write => words.t("words.mode_says.write"),
    Mode::Autopilot => words.t("words.mode_says.autopilot"),
  };
  let picks = mode.clone();
  ctx.mount_keyed::<ChoosingRow>(
    id,
    Choosing {
      id,
      symbol: "shield",
      says: words.t("sheets.mode"),
      value: mode_name(words, now),
      is_wrong: false,
      width: MODES_WIDE,
      offers: MODES
        .map(|mode| Offer::with(mode_name(words, mode), says(mode)))
        .to_vec(),
      chosen: MODES.iter().position(|mode| *mode == now),
      picks: Arc::new(move |number| {
        Stub::ChatMode.stands_in();
        picks.set(MODES[number]);
      }),
    },
  )
}

#[derive(Clone)]
struct Query(Signal<String>);

impl PartialEq for Query {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct SearchModels {
  is_focused: Signal<bool>,
}

impl Component for SearchModels {
  type Props = Query;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_focused: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let query = ctx.props::<Query>().0.clone();
    let hint = Words::of(ctx).t("sheets.search_models");
    let (focused, left) = (self.is_focused.clone(), self.is_focused.clone());
    let field = field(ctx, "search-models", query, &hint, Size::Body)
      .single_line()
      .return_key(ReturnKey::Search)
      .flex(1.0)
      .min_width(0.0)
      .on_focus(move || focused.set(true))
      .on_blur(move || left.set(false));
    let row = Row::new()
      .width(ALL)
      .height(TOUCH)
      .padding_horizontal(14.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .child(symbol("search").size(18.0).color(Shade::Soft))
      .child(field);
    match self.is_focused.get() {
      true => row.background(Shade::Panel).border_inside(1.0, Shade::Focus),
      false => row.background(Shade::Raised2),
    }
  }
}

#[derive(Clone)]
struct Typed {
  text: Signal<String>,
  chosen: Chosen,
  page: Page,
}

impl PartialEq for Typed {
  fn eq(&self, other: &Self) -> bool {
    self.text.id() == other.text.id() && self.page == other.page
  }
}

/// For an agent that lists no models.
struct NameOfModel;

impl Component for NameOfModel {
  type Props = Typed;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Typed { text, chosen, page } = ctx.props::<Typed>().clone();
    let words = Words::of(ctx);
    let can = text.with(|text| !text.trim().is_empty());
    let hint = words.t("sheets.model_name");
    let name = field(ctx, "model-name", text.clone(), &hint, Size::Body)
      .single_line()
      .return_key(ReturnKey::Done)
      .flex(1.0)
      .min_width(0.0);
    let takes = small("take-model", &words.t("sheets.take_model"), Shade::Raised, move || {
      let model = text.get_untracked().trim().to_owned();
      if model.is_empty() {
        return;
      }
      Stub::AgentChoice.stands_in();
      chosen.choice.set(Choice {
        agent: page.agent.clone(),
        account: page.account.clone(),
        model,
        effort: page.effort.clone(),
      });
      chosen.open.set(false);
    });
    Row::new()
      .width(ALL)
      .height(ROW)
      .padding_left(MARGIN)
      .padding_right(4.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .rounded(GROUP)
      .background(Shade::Raised2)
      .child(name)
      .child(Row::new().opacity(if can { 1.0 } else { NOT_NOW }).child(takes))
  }
}
