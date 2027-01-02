use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, ReturnKey, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::phone::{Account, Model, With};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Shade};

use super::step::loads;
use crate::computer::{Computer, Models};
use crate::live::model_name;
use crate::look::{GROUP, MARGIN, NOT_NOW, ROW, Size, TOUCH, symbol};
use crate::parts::buttons::small;
use crate::parts::card::Card;
use crate::parts::menu::{Choosing, ChoosingRow, Offer};
use crate::parts::rows::{INSET, ListRow, divided, small_head};
use crate::parts::sheet::{Inside, most, sheet};
use crate::parts::{ALL, field};
use crate::says;

const AT_FIRST: usize = 5;
const NARROW: f32 = 220.0;
const MODES_WIDE: f32 = 300.0;
const AROUND: f32 = 180.0;
const MODES: [Mode; 3] = [Mode::Read, Mode::Write, Mode::Autopilot];

/// Of a chat, or of one that is about to begin.
#[derive(Clone)]
pub struct Chosen {
  pub open: Signal<bool>,
  pub computer: Arc<dyn Fn() -> Option<Computer> + Send + Sync>,
  pub now: Arc<dyn Fn() -> Option<With> + Send + Sync>,
  pub takes: Arc<dyn Fn(With) + Send + Sync>,
  pub mode: Option<Moded>,
}

#[derive(Clone)]
pub struct Moded {
  pub now: Arc<dyn Fn() -> Mode + Send + Sync>,
  pub takes: Arc<dyn Fn(Mode) + Send + Sync>,
}

impl PartialEq for Chosen {
  fn eq(&self, other: &Self) -> bool {
    self.open.id() == other.open.id()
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
    let chosen = ctx.props::<Chosen>().clone();
    let (query, typed, page, shows_all) = own.signals();
    let open = chosen.open.clone();
    ctx.on_effect(move || {
      if open.get() {
        set(&query, String::new());
        set(&typed, String::new());
        set(&page, None);
        set(&shows_all, false);
      }
    });
    let (query, _, page, _) = own.signals();
    ctx.on_effect(move || {
      let (is_open, page) = (chosen.open.get(), page.get());
      let searches = query.with(|query| !query.trim().is_empty());
      let Some(computer) = (chosen.computer)().filter(|_| is_open) else {
        return;
      };
      let accounts = computer.accounts.get();
      let wanted = accounts.iter().filter(|account| match &page {
        Some(page) => page.account == account.id && !account.signed_out,
        None => searches && goes(account),
      });
      for account in wanted {
        computer.wants_models(&account.id);
      }
    });
    own
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chosen = ctx.props::<Chosen>().clone();
    let (query, typed, page, shows_all) = self.signals();
    let open = chosen.open.clone();
    sheet(ctx, open, false, move |ctx| {
      let words = Words::of(ctx);
      let Some(computer) = (chosen.computer)() else {
        return Inside {
          title: words.t("sheets.agent"),
          back: None,
          parts: Vec::new(),
          last: Element::new(),
        };
      };
      let inside = Sheet {
        chosen: chosen.clone(),
        computer,
        query: query.clone(),
        typed: typed.clone(),
        page: page.clone(),
        shows_all: shows_all.clone(),
      };
      match inside.page.get() {
        Some(page) => inside.page_of(ctx, &words, &page),
        None => inside.first(ctx, &words),
      }
    })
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
  computer: Computer,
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
  fn takes(&self, with: With) -> impl Fn() + Send + Sync + 'static {
    let (takes, open) = (self.chosen.takes.clone(), self.chosen.open.clone());
    move || {
      takes(with.clone());
      open.set(false);
    }
  }

  fn first(&self, ctx: &mut Ctx, words: &Words) -> Inside {
    let query = self.query.get().trim().to_lowercase();
    let mut parts = vec![ctx.mount_keyed::<SearchModels>("search", Query(self.query.clone()))];
    if query.is_empty() {
      let used = self.used_last(ctx, words);
      if !used.is_empty() {
        parts.push(small_head(&words.t("sheets.used_last")));
        parts.push(divided(Shade::Raised2, INSET, used));
      }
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

  fn used_last(&self, ctx: &Ctx, words: &Words) -> Vec<Element> {
    let now = (self.chosen.now)();
    let used = self.computer.last.get();
    let used = used
      .iter()
      .filter_map(|with| Some((with, self.computer.account(&with.account)?)));
    let rows = used.enumerate().map(|(number, (with, account))| {
      let model = model_name(&self.computer, with);
      let row = ListRow {
        id: &format!("used-{number}"),
        symbol: None,
        says: &says::model_and_effort(words, model.as_deref(), with),
        value: Some(&account.name),
        ends_with: (now.as_ref() == Some(with)).then_some("check"),
        shade: Shade::Text,
      };
      row.of_an_agent(ctx, (account.agent, &account.agent_name), self.takes(with.clone()))
    });
    rows.collect()
  }

  fn all_agents(&self, ctx: &Ctx) -> Element {
    let accounts = self.computer.accounts.get();
    let firsts = accounts.iter().enumerate().filter(|(at, account)| {
      let is_same = |of: &Account| of.agent_name == account.agent_name;
      !accounts[..*at].iter().any(is_same)
    });
    let rows = firsts.map(|(_, account)| {
      let row = ListRow {
        id: &format!("agent-{}", account.agent_name),
        symbol: None,
        says: &account.agent_name,
        value: None,
        ends_with: Some("chevron-right"),
        shade: Shade::Text,
      };
      let (page, now) = (self.page.clone(), self.chosen.now.clone());
      let (computer, name) = (self.computer.clone(), account.agent_name.clone());
      row.of_an_agent(ctx, (account.agent, &account.agent_name), move || {
        computer.forgets_what_was_refused();
        let with = now().and_then(|now| of_agent(&computer, &name, now));
        if let Some(with) = with.or_else(|| first_of(&computer, &name)) {
          page.set(Some(Page {
            agent: name.clone(),
            account: with.account,
            effort: with.effort,
          }));
        }
      })
    });
    divided(Shade::Raised2, INSET, rows.collect::<Vec<_>>())
  }

  fn found(&self, ctx: &Ctx, words: &Words, query: &str) -> Vec<Element> {
    let typed = self.query.get().trim().to_owned();
    let (accounts, models) = (self.computer.accounts.get(), self.computer.models.get());
    let mut rows: Vec<Element> = Vec::new();
    let mut as_typed: Vec<Element> = Vec::new();
    let mut loading = false;
    for account in accounts.iter().filter(|account| goes(account)) {
      let row = |says: &str, model: &str| {
        let row = ListRow {
          id: &format!("found-{}-{model}", account.id),
          symbol: None,
          says,
          value: Some(&account.name),
          ends_with: None,
          shade: Shade::Text,
        };
        let with = With {
          account: account.id.clone(),
          model: Some(model.to_owned()),
          effort: None,
        };
        row.of_an_agent(ctx, (account.agent, &account.agent_name), self.takes(with))
      };
      match models.get(&account.id) {
        Some(Models::There(all)) if all.is_empty() => {
          as_typed.push(row(&words.t_args("sheets.as_typed", [("name", &*typed)]), &typed));
        }
        Some(Models::There(all)) => {
          let fits = |text: &str| text.to_lowercase().contains(query);
          let fit = all.iter().filter(|model| fits(&model.name) || fits(&model.id));
          rows.extend(fit.map(|model| row(&model.name, &model.id)));
        }
        Some(Models::Refused(_)) => {}
        Some(Models::Loading) | None => loading = true,
      }
    }
    let is_empty = rows.is_empty() && as_typed.is_empty();
    let groups = [rows, as_typed].into_iter().filter(|rows| !rows.is_empty());
    let mut drawn: Vec<Element> = groups.map(|rows| divided(Shade::Raised2, INSET, rows)).collect();
    if loading {
      drawn.push(loads());
    } else if is_empty {
      drawn.push(small_head(&words.t("sheets.no_model")));
    }
    drawn
  }

  fn page_of(&self, ctx: &mut Ctx, words: &Words, page: &Page) -> Inside {
    let mut parts = Vec::new();
    if let Some(account) = self.computer.account(&page.account) {
      parts = self.of_account(ctx, words, page, &account);
    }
    let back = self.page.clone();
    let middle = scrolls(ctx, parts);
    Inside {
      title: page.agent.as_str().into(),
      back: Some(Box::new(move || back.set(None))),
      parts: vec![middle],
      last: Row::new().into(),
    }
  }

  fn of_account(&self, ctx: &mut Ctx, words: &Words, page: &Page, account: &Account) -> Vec<Element> {
    let models = self.computer.models.with(|models| models.get(&account.id).cloned());
    let models = models.unwrap_or(Models::Loading);
    let mut choices = vec![self.account_row(ctx, words, page)];
    if let Models::There(all) = &models {
      let mut efforts: Vec<String> = Vec::new();
      for effort in all.iter().flat_map(|model| &model.efforts) {
        if !efforts.contains(effort) {
          efforts.push(effort.clone());
        }
      }
      if !efforts.is_empty() && !account.signed_out {
        choices.push(self.effort_row(ctx, words, efforts, page));
      }
    }
    let mut parts = vec![divided(Shade::Raised2, INSET, choices)];
    let card = |says: &str| {
      Card {
        id: "account-says",
        says,
        shade: Shade::Attention,
        is_in_a_sheet: true,
      }
      .only_says()
    };
    if account.signed_out {
      parts.push(card(&words.t("sheets.signed_out")));
      return parts;
    }
    if account.at_limit {
      let clock = &self.computer.around.clock;
      parts.push(card(&match account.back_at {
        Some(back) => {
          let back = words.back(back, clock.by_the_minute(), &clock.zone());
          words.t_args("sheets.at_its_limit", [("back", &*back)])
        }
        None => words.t("sheets.at_its_limit_for_now"),
      }));
    }
    parts.push(small_head(&words.t("sheets.model")));
    parts.push(match models {
      Models::Loading => loads(),
      Models::Refused(why) => {
        let card = Card {
          id: "models-refused",
          says: &words.told(&why),
          shade: Shade::Attention,
          is_in_a_sheet: true,
        };
        let (computer, account) = (self.computer.clone(), account.id.clone());
        card.offers("models-again", &words.t("talk.again"), move || {
          computer.forgets_what_was_refused();
          computer.wants_models(&account);
        })
      }
      Models::There(all) if all.is_empty() => {
        let typed = Typed {
          text: self.typed.clone(),
          chosen: self.chosen.clone(),
          page: page.clone(),
        };
        ctx.mount_keyed::<NameOfModel>("name", typed)
      }
      Models::There(all) => self.models(words, &all, page, goes(account)),
    });
    parts
  }

  fn account_row(&self, ctx: &mut Ctx, words: &Words, page: &Page) -> Element {
    let accounts = self.computer.accounts.get();
    let accounts: Vec<Account> = accounts
      .iter()
      .filter(|account| account.agent_name == page.agent)
      .cloned()
      .collect();
    let chosen = accounts.iter().position(|account| account.id == page.account);
    let value = chosen.map(|at| accounts[at].name.as_str().into()).unwrap_or_default();
    let offers = accounts.iter().map(|account| Offer::plain(account.name.as_str()));
    let offers = offers.collect();
    let (own, of) = (self.page.clone(), page.clone());
    let row = Choosing {
      id: "account",
      symbol: "circle-user",
      says: words.t("sheets.account"),
      value,
      is_wrong: false,
      width: NARROW,
      chosen,
      offers,
      picks: Arc::new(move |number| {
        own.set(Some(Page {
          account: accounts[number].id.clone(),
          ..of.clone()
        }));
      }),
    };
    ctx.mount_keyed::<ChoosingRow>("account", row)
  }

  fn effort_row(&self, ctx: &mut Ctx, words: &Words, efforts: Vec<String>, page: &Page) -> Element {
    let all: Vec<Option<String>> = std::iter::once(None).chain(efforts.into_iter().map(Some)).collect();
    let offers = all
      .iter()
      .map(|effort| Offer::plain(says::effort(words, effort.as_deref())));
    let offers = offers.collect();
    let chosen = all.iter().position(|effort| *effort == page.effort);
    let (own, of) = (self.page.clone(), page.clone());
    let (now, takes, computer) = (
      self.chosen.now.clone(),
      self.chosen.takes.clone(),
      self.computer.clone(),
    );
    let row = Choosing {
      id: "effort",
      symbol: "gauge",
      says: words.t("sheets.effort"),
      value: says::effort(words, page.effort.as_deref()),
      is_wrong: false,
      width: NARROW,
      offers,
      chosen,
      picks: Arc::new(move |number| {
        let effort = all[number].clone();
        own.set(Some(Page {
          effort: effort.clone(),
          ..of.clone()
        }));
        if let Some(now) = now().filter(|now| now.account == of.account) {
          let with = With { effort, ..now };
          if knows_its_effort(&computer, &with) {
            takes(with);
          }
        }
      }),
    };
    ctx.mount_keyed::<ChoosingRow>("effort", row)
  }

  fn models(&self, words: &Words, all: &[Model], page: &Page, goes: bool) -> Element {
    let now = (self.chosen.now)().filter(|now| now.account == page.account);
    let shows_all = self.shows_all.get() || all.len() <= AT_FIRST + 1;
    let shown = if shows_all { all.len() } else { AT_FIRST };
    let shade = if goes { Shade::Text } else { Shade::Soft };
    let row = |id: &str, says: &str, model: Option<&Model>| {
      let id_of_model = model.map(|model| model.id.clone());
      let row = ListRow {
        id,
        symbol: None,
        says,
        value: None,
        ends_with: now
          .as_ref()
          .is_some_and(|now| now.model == id_of_model)
          .then_some("check"),
        shade,
      };
      if !goes {
        return row.row(|| {});
      }
      let knows = |effort: &String| model.is_none_or(|model| model.efforts.contains(effort));
      row.row(self.takes(With {
        account: page.account.clone(),
        model: id_of_model,
        effort: page.effort.clone().filter(knows),
      }))
    };
    let usual = row("model-default", &words.t("sheets.usual"), None);
    let rows = all[..shown].iter().enumerate();
    let rows = rows.map(|(number, model)| row(&format!("model-{number}"), &model.name, Some(model)));
    let more = (!shows_all).then(|| {
      let more = self.shows_all.clone();
      let row = ListRow {
        id: "more-models",
        symbol: None,
        says: &words.t_count("sheets.more_models", all.len() - shown),
        value: None,
        ends_with: Some("chevron-down"),
        shade,
      };
      row.row(move || more.set(true))
    });
    let rows = std::iter::once(usual).chain(rows).chain(more);
    divided(Shade::Raised2, MARGIN, rows.collect::<Vec<_>>())
  }
}

/// A model that is not listed may know any.
fn knows_its_effort(computer: &Computer, with: &With) -> bool {
  let (Some(model), Some(effort)) = (&with.model, &with.effort) else {
    return true;
  };
  computer
    .models
    .with_untracked(|models| match models.get(&with.account) {
      Some(Models::There(all)) => {
        let model = all.iter().find(|of| of.id == *model);
        model.is_none_or(|model| model.efforts.contains(effort))
      }
      _ => true,
    })
}

fn of_agent(computer: &Computer, agent: &str, with: With) -> Option<With> {
  let account = computer.account(&with.account)?;
  (account.agent_name == agent).then_some(with)
}

/// What was used last of this agent, or its first account that can answer.
fn first_of(computer: &Computer, agent: &str) -> Option<With> {
  let last = computer.last.get_untracked();
  let mut last = last.iter().filter_map(|with| of_agent(computer, agent, with.clone()));
  last.next().or_else(|| {
    computer.accounts.with_untracked(|all| {
      let own = || all.iter().filter(|account| account.agent_name == agent);
      let account = own().find(|account| goes(account)).or_else(|| own().next())?;
      Some(usual(account))
    })
  })
}

pub fn usual(account: &Account) -> With {
  With {
    account: account.id.clone(),
    model: None,
    effort: None,
  }
}

pub fn goes(account: &Account) -> bool {
  !account.signed_out && !account.at_limit
}

pub fn mode_row(ctx: &mut Ctx, words: &Words, id: &'static str, mode: &Moded) -> Element {
  let now = (mode.now)();
  let takes = mode.takes.clone();
  let row = Choosing {
    id,
    symbol: "shield",
    says: words.t("sheets.mode"),
    value: words.mode(now),
    is_wrong: false,
    width: MODES_WIDE,
    offers: MODES
      .map(|mode| Offer::with(words.mode(mode), words.mode_says(mode)))
      .to_vec(),
    chosen: MODES.iter().position(|mode| *mode == now),
    picks: Arc::new(move |number| takes(MODES[number])),
  };
  ctx.mount_keyed::<ChoosingRow>(id, row)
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
      (chosen.takes)(With {
        account: page.account.clone(),
        model: Some(model),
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
