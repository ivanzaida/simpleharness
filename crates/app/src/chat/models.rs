pub mod choice;
pub mod instead;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::{MenuItem, MenuKeys};
use simpleharness_link::agent::Model;
use simpleharness_link::messages::With;
use simpleharness_link::settings::Account;
use simpleharness_link::visible::written_out;
use simpleharness_ui::agent_menu::{self, Typing, name_field, typed_effort};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, item, more, note, trouble};
use simpleharness_ui::signals::set;
use simpleharness_ui::words;

use crate::chat::models::choice::{Limits, back, default_model, efforts, has_typed_efforts, ticked, with_model};
use crate::chat::models::instead::models_or;
use crate::desk::Desk;
use crate::known::{Known, OpenChat};

const FIRST: usize = 5;
const MOST_TYPED: usize = 20;

#[derive(Clone)]
pub struct ModelMenuProps {
  pub handle: Handle,
  pub chosen: With,
  /// Made once, in `create`: a new one in each `render` would render the menu each time.
  pub on_choose: Arc<dyn Fn(With) + Send + Sync>,
}

impl PartialEq for ModelMenuProps {
  fn eq(&self, other: &Self) -> bool {
    self.handle == other.handle && self.chosen == other.chosen && Arc::ptr_eq(&self.on_choose, &other.on_choose)
  }
}

pub struct ModelMenu {
  desk: Desk,
  models: Arc<Models>,
  given: Arc<Mutex<With>>,
  picked: Signal<Option<Picked>>,
}

/// An effort is typed while the menu stays open, and a model can be pressed before the runner has told of the effort.
#[derive(Clone, PartialEq)]
struct Picked {
  instead_of: With,
  with: With,
}

impl Component for ModelMenu {
  type Props = ModelMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ModelMenuProps {
      handle,
      chosen,
      on_choose,
    } = ctx.props::<ModelMenuProps>().clone();
    let (given, picked) = (Arc::new(Mutex::new(chosen)), Signal::new(None));
    let takes = {
      let (given, picked) = (given.clone(), picked.clone());
      Arc::new(move |with: With| {
        let instead_of = given.lock().unwrap_or_else(PoisonError::into_inner).clone();
        picked.set(Some(Picked {
          instead_of,
          with: with.clone(),
        }));
        on_choose(with);
      })
    };
    Self {
      models: Arc::new(Models::new(ctx, &desk, &handle, None, takes)),
      desk,
      given,
      picked,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ModelMenuProps { handle, chosen, .. } = ctx.props::<ModelMenuProps>().clone();
    self
      .given
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .clone_from(&chosen);
    let menu = agent_menu::models(&handle).id("model-menu");
    if !handle.is_open() {
      return menu;
    }
    let chosen = match self.picked.get() {
      Some(picked) if picked.instead_of == chosen => picked.with,
      _ => chosen,
    };
    let settings = self.desk.known.settings().get();
    let Some(account) = settings.account(&chosen.account) else {
      return menu;
    };
    let (models, picked) = (self.models.clone(), self.picked.clone());
    let menu = menu.page(&account.id, move || {
      models.forget();
      set(&picked, None);
    });
    self.models.put(ctx, menu, account, Some(&chosen), None)
  }
}

pub type Takes = Arc<dyn Fn(With) + Send + Sync>;

/// The models of one account in a menu, with their efforts. Made once for each menu, in `create`.
pub struct Models {
  desk: Desk,
  menu: Handle,
  chat: Option<OpenChat>,
  takes: Takes,
  all_of: Signal<Option<String>>,
  name: Signal<String>,
  keys: MenuKeys,
  in_list: Typing,
  below_name: Typing,
  effort_of_name: Signal<Option<Option<String>>>,
  visit: Arc<AtomicU64>,
  efforts: Handle,
}

struct Shown<'a> {
  account: &'a Account,
  models: &'a [Model],
  ticked: With,
  default: Option<String>,
  limits: Limits<'a>,
  is_used_up: bool,
}

impl Models {
  pub fn new(ctx: &mut Ctx, desk: &Desk, menu: &Handle, chat: Option<OpenChat>, takes: Takes) -> Self {
    Self {
      desk: desk.clone(),
      menu: menu.clone(),
      chat,
      takes,
      all_of: Signal::new(None),
      name: Signal::new(String::new()),
      keys: MenuKeys::new(ElementRef::new()),
      in_list: Typing::new("effort", menu),
      below_name: Typing::new("effort", menu),
      effort_of_name: Signal::new(None),
      visit: Arc::default(),
      efforts: Handle::new(ctx),
    }
  }

  /// Another page begins as if nobody had been there.
  pub fn forget(&self) {
    self.visit.fetch_add(1, Ordering::Relaxed);
    set(&self.all_of, None);
    set(&self.effort_of_name, None);
  }

  /// It is there only on the page of an API that does not list its models.
  pub fn name_field(&self) -> &ElementRef {
    self.keys.field()
  }

  pub fn put(
    &self,
    ctx: &mut Ctx,
    menu: Menu,
    account: &Account,
    chosen: Option<&With>,
    account_menu: Option<&Handle>,
  ) -> Menu {
    let known = &self.desk.known;
    let models = match models_or(ctx, &self.desk, &self.menu, account) {
      Ok(models) => models,
      Err(instead) => return menu.child(instead),
    };
    let limits = Limits::new(known, self.chat.as_ref());
    let limit = limits.of(&account.id, None);
    let shown = Shown {
      account,
      models: &models,
      ticked: ticked(known, chosen, account),
      default: default_model(known, account),
      limits,
      is_used_up: limit.is_some(),
    };
    let menu = match limit {
      Some(limit) => {
        let words = Words::of(ctx);
        let says = match limit.until {
          Some(_) => {
            let back = back(&words, &self.desk.clock, &limit);
            words.t_args("agent_menu.used_up_until", [("back", back)])
          }
          None => words.t("agent_menu.used_up"),
        };
        menu.child(trouble(&says))
      }
      None => menu,
    };
    match models.is_empty() {
      true => self.typed(ctx, menu, &shown, account_menu),
      false => self.listed(ctx, menu, &shown),
    }
  }

  fn listed(&self, ctx: &mut Ctx, menu: Menu, shown: &Shown) -> Menu {
    let words = Words::of(ctx);
    let (models, account) = (shown.models, shown.account);
    let has_all = self.all_of.with(|all_of| all_of.as_ref() == Some(&account.id));
    let begins = if has_all { models.len() } else { FIRST.min(models.len()) };
    let mut lines: Vec<MenuItem> = models[..begins]
      .iter()
      .map(|model| self.line(&words, shown, &model.id, &model.name))
      .collect();
    let mut hidden = models.len() - begins;
    if let Some(ticked) = shown.ticked.model.as_deref()
      && !models[..begins].iter().any(|model| model.id == ticked)
    {
      let own = models.iter().find(|model| model.id == ticked);
      hidden -= usize::from(own.is_some());
      lines.push(self.line(&words, shown, ticked, own.map_or(ticked, |own| &own.name)));
    }
    if hidden > 0 || (has_all && models.len() > FIRST) {
      let (all_of, account) = (self.all_of.clone(), account.id.clone());
      let more = more((!has_all).then_some(hidden)).id("more-models");
      lines.push(more.on_select(move || set(&all_of, (!has_all).then(|| account.clone()))));
    }
    let menu = menu.lines(lines);
    let efforts = efforts(models, shown.ticked.model.as_deref());
    if !efforts.is_empty() {
      return self.choice_of_efforts(&words, menu.separator(), &shown.ticked, &efforts);
    }
    if !has_typed_efforts(account) {
      return menu;
    }
    let (takes, ticked) = (self.takes.clone(), shown.ticked.clone());
    let effort = typed_effort(ctx, &self.in_list, shown.ticked.effort.as_deref(), move |effort| {
      takes(With {
        effort,
        ..ticked.clone()
      });
    });
    menu.separator().item(effort)
  }

  fn line(&self, words: &Words, shown: &Shown, id: &str, name: &str) -> MenuItem {
    let (takes, with) = (
      self.takes.clone(),
      with_model(&self.desk.known, shown.account, &shown.ticked, id),
    );
    let line = item(&written_out(name))
      .id(format!("model-{id}"))
      .checked(shown.ticked.model.as_deref() == Some(id))
      .on_select(move || takes(with.clone()));
    let limit = shown.limits.of(&shown.account.id, Some(id));
    let line = if limit.is_some() { line.quiet() } else { line };
    match limit.filter(|_| !shown.is_used_up) {
      Some(limit) => line.detail(&back(words, &self.desk.clock, &limit)),
      None if shown.default.as_deref() == Some(id) => line.detail(&words.t("agent_menu.default")),
      None => line,
    }
  }

  fn choice_of_efforts(&self, words: &Words, menu: Menu, ticked: &With, efforts: &[String]) -> Menu {
    let says = |effort: Option<&String>| match effort {
      Some(effort) => written_out(words::effort(effort)).into_owned(),
      None => words.t("agent_menu.default_effort").to_string(),
    };
    let choice = |effort: Option<&String>| {
      let (takes, with) = (
        self.takes.clone(),
        With {
          effort: effort.cloned(),
          ..ticked.clone()
        },
      );
      item(&says(effort))
        .id(format!("effort-{}", effort.map_or("default", String::as_str)))
        .checked(ticked.effort.as_ref() == effort)
        .on_select(move || takes(with.clone()))
    };
    let choices = agent_menu::efforts(&self.efforts)
      .item(choice(None))
      .items(efforts.iter().map(|effort| choice(Some(effort))));
    let line = item(&words.t("agent_menu.effort"))
      .id("effort")
      .detail(&says(ticked.effort.as_ref()));
    menu.opens(line, choices)
  }

  fn typed(&self, ctx: &mut Ctx, menu: Menu, shown: &Shown, account_menu: Option<&Handle>) -> Menu {
    let words = Words::of(ctx);
    let mut field = name_field(&words.t("agent_menu.model_name"), &self.name, &self.keys).id("model-name");
    if let Some(account_menu) = account_menu {
      field = field.below(account_menu);
    }
    let menu = menu
      .keeps_focus(&self.keys)
      .child(self.below_name.beside(field))
      .separator();

    let name = self.name.with(|name| name.trim().to_owned());
    let typed = (!name.is_empty()).then_some(name);
    let given = self.effort_of_name.get().filter(|_| typed.is_some());
    let effort = given.unwrap_or_else(|| shown.ticked.effort.clone());
    let before = self.desk.known.remembered().typed.get();
    let before = before.get(&shown.account.id).into_iter().flatten();
    let mut names: Vec<&String> = Vec::new();
    for name in shown.default.iter().chain(&shown.ticked.model).chain(before) {
      if !names.contains(&name) && Some(name) != typed.as_ref() {
        names.push(name);
      }
    }
    let as_typed = typed.as_ref().map(|name| {
      let (known, takes) = (self.desk.known.clone(), self.takes.clone());
      let with = With {
        account: shown.account.id.clone(),
        model: Some(name.clone()),
        effort: effort.clone(),
      };
      item(&written_out(name))
        .id("model-as-typed")
        .detail(&words.t("agent_menu.as_typed"))
        .checked(true)
        .on_select(move || {
          remember(&known, &with);
          takes(with.clone());
        })
    });
    let has_typed = as_typed.is_some();
    let others = names.into_iter().map(|name| {
      let line = self.line(&words, shown, name, name);
      if has_typed { line.checked(false) } else { line }
    });
    let menu = menu
      .lines(as_typed.into_iter().chain(others))
      .child(note(&words.t("agent_menu.not_listed")));
    if !has_typed_efforts(shown.account) {
      return menu;
    }
    let saves = {
      let (takes, ticked, of_name) = (self.takes.clone(), shown.ticked.clone(), self.effort_of_name.clone());
      let (visit, now) = (self.visit.clone(), self.visit.load(Ordering::Relaxed));
      move |effort| match has_typed {
        // The field is also left as the menu closes, and then the name was not taken.
        true if visit.load(Ordering::Relaxed) == now => of_name.set(Some(effort)),
        true => {}
        false => takes(With {
          effort,
          ..ticked.clone()
        }),
      }
    };
    let effort = typed_effort(ctx, &self.below_name, effort.as_deref(), saves);
    menu.separator().item(effort)
  }
}

fn remember(known: &Known, with: &With) {
  let Some(name) = &with.model else {
    return;
  };
  let settings = known.settings().get_untracked();
  known.remembered().typed.update(|typed| {
    let typed = Arc::make_mut(typed);
    typed.retain(|account, _| settings.account(account).is_some());
    let own = typed.entry(with.account.clone()).or_default();
    own.retain(|other| other != name);
    own.insert(0, name.clone());
    own.truncate(MOST_TYPED);
  });
}
