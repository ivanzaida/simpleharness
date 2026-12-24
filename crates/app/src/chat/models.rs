pub mod choice;
pub mod instead;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Effect, ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::{MenuItem, MenuKeys};
use simpleharness_link::agent::Model;
use simpleharness_link::messages::With;
use simpleharness_link::settings::Account;
use simpleharness_ui::agent_menu::{self, AfterEnter, Typing, name_field, typed_effort};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, item, more, note, search, trouble};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::in_one_line;

use crate::chat::models::choice::{
  back, default_model, efforts, has_typed_efforts, is_meant, listed, names_not_listed, ticked, with_model,
};
use crate::chat::models::instead::models_or;
use crate::desk::Desk;
use crate::known::{AtLimit, Known};

const FIRST: usize = 5;
/// More of them take longer to draw than one takes to type the next letter.
pub const FOUND: usize = 50;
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
  _looks_for_new: Effect,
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
    let looks_for_new = desk.known.keeps_models_new({
      let (handle, given) = (handle.clone(), given.clone());
      move || match handle.is_open() {
        true => vec![given.lock().unwrap_or_else(PoisonError::into_inner).account.clone()],
        false => Vec::new(),
      }
    });
    Self {
      models: Arc::new(Models::new(ctx, &desk, &handle, takes).with_search()),
      desk,
      given,
      picked,
      _looks_for_new: looks_for_new,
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
    // As another page, or the focus would stay where it was when the field for a search comes with the models.
    let page = match self.models.can_be_searched(&account.id) {
      true => format!("search-{}", account.id),
      false => account.id.clone(),
    };
    let menu = menu.page(&page, move || {
      models.forget();
      set(&picked, None);
    });
    self.models.put(ctx, menu, account, Some(&chosen), None)
  }
}

pub type Takes = Arc<dyn Fn(With) + Send + Sync>;

pub struct Models {
  desk: Desk,
  menu: Handle,
  takes: Takes,
  has_search: bool,
  begins: Mutex<Option<Begins>>,
  all_of: Signal<Option<AllOf>>,
  query: Signal<String>,
  name: Signal<String>,
  keys: MenuKeys,
  in_list: Typing,
  below_search: Typing,
  below_name: Typing,
  effort_of_name: Signal<Option<Option<String>>>,
  visit: Arc<AtomicU64>,
  efforts: Handle,
}

/// What the menu has shown first since it was opened. A newer list can come while somebody is about to press a line.
struct Begins {
  account: String,
  models: Arc<[Model]>,
}

#[derive(Clone, PartialEq)]
struct AllOf {
  account: String,
  query: String,
}

struct Shown<'a> {
  account: &'a Account,
  models: &'a [Model],
  ticked: With,
  default: Option<String>,
  used_up: Option<AtLimit>,
}

impl Models {
  pub fn new(ctx: &mut Ctx, desk: &Desk, menu: &Handle, takes: Takes) -> Self {
    Self {
      desk: desk.clone(),
      menu: menu.clone(),
      takes,
      has_search: false,
      begins: Mutex::default(),
      all_of: Signal::new(None),
      query: Signal::new(String::new()),
      name: Signal::new(String::new()),
      keys: MenuKeys::new(ElementRef::new()),
      in_list: Typing::new("effort", menu),
      below_search: Typing::new("effort", menu),
      below_name: Typing::new("effort", menu),
      effort_of_name: Signal::new(None),
      visit: Arc::default(),
      efforts: Handle::new(ctx),
    }
  }

  pub fn forget(&self) {
    self.visit.fetch_add(1, Ordering::Relaxed);
    *self.begins.lock().unwrap_or_else(PoisonError::into_inner) = None;
    set(&self.all_of, None);
    set(&self.effort_of_name, None);
  }

  pub fn keys(&self) -> &MenuKeys {
    &self.keys
  }

  pub fn with_search(mut self) -> Self {
    self.has_search = true;
    self
  }

  fn can_be_searched(&self, account: &str) -> bool {
    let models = listed(&self.desk.known, account);
    self.has_search && models.is_some_and(|models| self.begins_with(account, &models).len() > FIRST)
  }

  fn begins_with(&self, account: &str, models: &Arc<[Model]>) -> Arc<[Model]> {
    let mut begins = self.begins.lock().unwrap_or_else(PoisonError::into_inner);
    let own = begins.take().filter(|own| own.account == account);
    let own = begins.insert(own.unwrap_or_else(|| Begins {
      account: account.to_owned(),
      models: models.clone(),
    }));
    own.models.clone()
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
    let ticked = ticked(known, chosen, account);
    let before = self.begins_with(&account.id, &models);
    let models = in_their_places(before, models, ticked.model.as_deref());
    let shown = Shown {
      account,
      models: &models,
      ticked,
      default: default_model(known, account),
      used_up: known.used_up(&account.id, None),
    };
    let menu = match &shown.used_up {
      Some(limit) => {
        let words = Words::of(ctx);
        let says = match limit.until {
          Some(_) => {
            let back = back(&words, &self.desk.clock, limit);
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
    let has_search = self.can_be_searched(&account.id);
    let (menu, typing) = match has_search {
      true => {
        let search = search(&words.t("agent_menu.search_models"), &self.query, &self.keys).id("search-models");
        let menu = menu.keeps_focus(&self.keys).child(self.below_search.beside(search));
        (menu.separator(), &self.below_search)
      }
      false => (menu, &self.in_list),
    };
    let query = self.query.with(|query| query.trim().to_owned());
    if has_search && !query.is_empty() {
      return self.found(&words, menu, shown, query);
    }
    let whole = AllOf {
      account: account.id.clone(),
      query,
    };
    let has_all = self.all_of.with(|all_of| all_of.as_ref() == Some(&whole));
    let begins = if has_all { models.len() } else { FIRST.min(models.len()) };
    let mut lines: Vec<MenuItem> = models[..begins]
      .iter()
      .map(|model| self.line(&words, shown, &model.id, &model.name).key(&*model.id))
      .collect();
    let mut hidden = models.len() - begins;
    if let Some(ticked) = shown.ticked.model.as_deref()
      && !models[..begins].iter().any(|model| model.id == ticked)
    {
      let own = models.iter().find(|model| model.id == ticked);
      hidden -= usize::from(own.is_some());
      let line = self.line(&words, shown, ticked, own.map_or(ticked, |own| &own.name));
      lines.push(line.key(ticked));
    }
    if hidden > 0 || (has_all && models.len() > FIRST) {
      let all_of = self.all_of.clone();
      let more = more(&words, (!has_all).then_some(hidden)).id("more-models");
      // By one key for both the keys would go down with it, past all that it has brought.
      let more = if has_search && has_all { more.key("less") } else { more };
      lines.push(more.on_select(move || set(&all_of, (!has_all).then(|| whole.clone()))));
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
    let effort = shown.ticked.effort.as_deref();
    let effort = typed_effort(ctx, typing, effort, AfterEnter::MenuCloses, move |effort| {
      takes(With {
        effort,
        ..ticked.clone()
      });
    });
    menu.separator().item(effort)
  }

  fn found(&self, words: &Words, menu: Menu, shown: &Shown, query: String) -> Menu {
    let (models, account) = (shown.models, &shown.account.id);
    let ticked = shown.ticked.model.as_deref();
    let beside = names_not_listed(&self.desk.known, shown.account, models, ticked);
    let own = models.iter().map(|model| (&model.id, &model.name));
    let mut found: Vec<(&String, &String)> = own
      .chain(beside.iter().map(|name| (name, name)))
      .filter(|(id, name)| is_meant(&query, &format!("{name} {id}")))
      .collect();
    if found.is_empty() {
      return menu.child(note(&words.t("agent_menu.no_model")));
    }
    found.sort_by_key(|(id, _)| self.desk.known.used_up(account, Some(id)).is_some());
    let whole = AllOf {
      account: account.clone(),
      query,
    };
    let has_all = self.all_of.with(|all_of| all_of.as_ref() == Some(&whole));
    let most = if has_all { found.len() } else { FOUND };
    let hidden = found.len().saturating_sub(most);
    let query = &whole.query;
    // By a key without what is searched for the keys would stay on their line instead of going to the first that fits.
    let lines = found.iter().take(most);
    let lines = lines.map(|(id, name)| self.line(words, shown, id, name).key(format!("{id} {query}")));
    let mut lines: Vec<MenuItem> = lines.collect();
    if hidden > 0 {
      let more = more(words, Some(hidden)).id("more-found").key(format!("more {query}"));
      let all_of = self.all_of.clone();
      lines.push(more.on_select(move || set(&all_of, Some(whole.clone()))));
    }
    menu.lines(lines)
  }

  fn line(&self, words: &Words, shown: &Shown, id: &str, name: &str) -> MenuItem {
    let (takes, with) = (
      self.takes.clone(),
      with_model(&self.desk.known, shown.account, &shown.ticked, id),
    );
    let line = item(&in_one_line(name))
      .id(format!("model-{id}"))
      .checked(shown.ticked.model.as_deref() == Some(id))
      .on_select(move || takes(with.clone()));
    let limit = self.desk.known.used_up(&shown.account.id, Some(id));
    let line = if limit.is_some() { line.quiet() } else { line };
    // When the whole account is back stands above the list.
    let is_later = |own: &AtLimit| shown.used_up.as_ref().is_none_or(|all| own.until > all.until);
    match limit.filter(is_later) {
      Some(limit) => line.detail(&back(words, &self.desk.clock, &limit)),
      None if shown.default.as_deref() == Some(id) => line.detail(&words.t("agent_menu.default_model")),
      None => line,
    }
  }

  fn choice_of_efforts(&self, words: &Words, menu: Menu, ticked: &With, efforts: &[String]) -> Menu {
    let says = |effort: Option<&String>| match effort {
      Some(effort) => in_one_line(&words.effort(effort)),
      None => words.t("agent_menu.default").to_string(),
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
    let ticked = shown.ticked.model.as_deref();
    let mut names = names_not_listed(&self.desk.known, shown.account, shown.models, ticked);
    names.retain(|name| Some(name) != typed.as_ref());
    // The keys begin at the first line, wherever the ticked one is.
    names.sort_by_key(|name| Some(name.as_str()) != ticked);
    let as_typed = typed.as_ref().map(|name| {
      let (known, takes) = (self.desk.known.clone(), self.takes.clone());
      let with = With {
        account: shown.account.id.clone(),
        model: Some(name.clone()),
        effort: effort.clone(),
      };
      item(&in_one_line(name))
        .id("model-as-typed")
        .detail(&words.t("agent_menu.as_typed"))
        .checked(true)
        .on_select(move || {
          remember(&known, &with);
          takes(with.clone());
        })
    });
    let has_typed = as_typed.is_some();
    let others = names.iter().map(|name| {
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
    let after_enter = match has_typed {
      // The next Enter takes the name with it.
      true => AfterEnter::MenuStays,
      false => AfterEnter::MenuCloses,
    };
    let effort = typed_effort(ctx, &self.below_name, effort.as_deref(), after_enter, saves);
    menu.separator().item(effort)
  }
}

/// New ones come last until the menu is opened again. The ticked one stays also when it is no longer listed.
fn in_their_places(before: Arc<[Model]>, now: Arc<[Model]>, ticked: Option<&str>) -> Arc<[Model]> {
  if Arc::ptr_eq(&before, &now) {
    return now;
  }
  let of = |models: &[Model], id: &str| models.iter().find(|own| own.id == id).cloned();
  let stays = |own: &Model| of(&now, &own.id).or_else(|| (ticked == Some(&*own.id)).then(|| own.clone()));
  let is_new = |own: &&Model| of(&before, &own.id).is_none();
  let staying = before.iter().filter_map(stays);
  staying.chain(now.iter().filter(is_new).cloned()).collect()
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
