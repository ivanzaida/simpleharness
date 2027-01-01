use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::TextInputEvent;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::{self, Field};
use simpleharness_link::agent::LoginMethod;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::settings::{AgentKind, NewAccount, Typed, deepseek};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{CODE, chooser, field, input, main, secret, segments, symbol, working};
use simpleharness_ui::dialog::{WIDTH, buttons, dialog, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{self, item, menu};
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::agent_symbol;

use super::attempt::{At, Attempt, Stand, Wrong, add_with_key, add_with_sign_in};
use super::{address, cancel, key, on_enter, sees_pictures};
use crate::chat::models::instead::all_look_again;
use crate::computers::names;
use crate::desk::Desk;
use crate::known::Agent;
use crate::place::Opened;
use crate::settings::agents::stands::lacks_its_program;

const NO_AGENT: &str = "globe";

#[derive(Clone, PartialEq)]
pub struct AddAccountProps {
  pub opened: Opened,
  pub agent: Option<String>,
}

pub struct AddAccount(Adding);

impl Component for AddAccount {
  type Props = AddAccountProps;

  fn create(ctx: &mut Ctx) -> Self {
    let AddAccountProps { opened, agent } = ctx.props::<AddAccountProps>().clone();
    let choice = Choice::Agent(agent.unwrap_or_default());
    Self(Adding::new(ctx, opened, choice))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    self.0.draw(ctx).id("add-account")
  }

  fn on_mounted(&self) {
    self.0.looks_for_programs();
  }
}

#[derive(Clone, PartialEq)]
pub struct AddApiProps {
  pub opened: Opened,
}

pub struct AddApi(Adding);

impl Component for AddApi {
  type Props = AddApiProps;

  fn create(ctx: &mut Ctx) -> Self {
    let opened = ctx.props::<AddApiProps>().opened.clone();
    Self(Adding::new(ctx, opened, Choice::AnotherApi))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    self.0.draw(ctx).id("add-api")
  }

  fn on_mounted(&self) {
    self.0.looks_for_programs();
  }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Choice {
  /// One that is not there, or not any more, is the first one that is installed.
  Agent(String),
  AnotherApi,
}

/// Each agent has its own, for a key is only sent to the site it was typed in for.
#[derive(Clone)]
struct Own {
  key: Signal<String>,
  model: Signal<String>,
}

struct Adding(Arc<Inner>);

struct Inner {
  desk: Desk,
  opened: Opened,
  menu: menu::Handle,
  choice: Signal<Choice>,
  selection: Signal<u64>,
  method: Signal<Option<LoginMethod>>,
  name: Signal<String>,
  address: Signal<String>,
  sees: Signal<bool>,
  own: Mutex<HashMap<Choice, Own>>,
  attempt: Attempt,
}

/// The runner knows a model only for ours, and only ours is known to need a key.
fn is_ours(kind: &AgentKind) -> bool {
  kind.name() == deepseek().name()
}

fn has_sign_in(agent: Option<&Agent>) -> bool {
  let kind = agent.map(|agent| &agent.kind);
  matches!(kind, Some(AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. }))
}

fn typed(text: &Signal<String>) -> String {
  text.with_untracked(|text| text.trim().to_owned())
}

impl Adding {
  fn new(ctx: &mut Ctx, opened: Opened, choice: Choice) -> Self {
    Self(Arc::new(Inner {
      desk: Desk::of(ctx),
      opened,
      menu: menu::Handle::new(ctx),
      choice: Signal::new(choice),
      selection: Signal::new(0),
      method: Signal::new(None),
      name: Signal::new(String::new()),
      address: Signal::new(String::new()),
      sees: Signal::new(false),
      own: Mutex::default(),
      attempt: Attempt::default(),
    }))
  }

  fn looks_for_programs(&self) {
    all_look_again(&self.0.desk.known);
  }

  fn draw(&self, ctx: &mut Ctx) -> ui::Dialog {
    let Self(inner) = self;
    let words = Words::of(ctx);
    let agents = inner.desk.known.agents();
    let agent = inner.agent(&agents);
    let stand = inner.attempt.stand();
    inner.attempt.leads(ctx);
    let form = Form {
      inner,
      words: &words,
      agents: &agents,
      agent,
      methods: inner.login_methods(ctx, agent),
      wrong: stand.wrong(),
      is_going: stand == Stand::Going,
    };
    on_enter(&inner.opened, inner, form.submit());
    let title = names::title(
      &words,
      &inner.desk,
      "common.add_account",
      "computers.dialogs.add_account",
    );
    dialog(ctx, &inner.opened, &title)
      .child(
        come_and_go("fields")
          .gap(Space::Lg)
          .row("agent", form.agent())
          .rows(form.fields(ctx))
          .rows(form.says()),
      )
      .footer(buttons([
        cancel("account-cancel", &words, &inner.desk, &inner.opened),
        form.button(),
      ]))
  }
}

impl Inner {
  fn agent<'a>(&self, agents: &'a [Agent]) -> Option<&'a Agent> {
    match self.choice.get() {
      Choice::AnotherApi => None,
      Choice::Agent(name) => {
        let chosen = agents.iter().find(|agent| agent.kind.name() == name);
        chosen.or_else(|| agents.iter().find(|agent| !self.lacks_its_program(agent)))
      }
    }
  }

  fn lacks_its_program(&self, agent: &Agent) -> bool {
    lacks_its_program(&self.desk.known, agent)
  }

  fn own(&self, agent: Option<&Agent>) -> Own {
    let of = agent.map_or(Choice::AnotherApi, |agent| Choice::Agent(agent.kind.name().to_owned()));
    let mut own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
    let first = || agent?.accounts.first()?.model.clone();
    let new = || Own {
      key: Signal::new(String::new()),
      model: Signal::new(first().unwrap_or_default()),
    };
    own.entry(of).or_insert_with(new).clone()
  }

  fn chooses(&self, choice: Choice) {
    set(&self.choice, choice);
    self.selection.update(|number| *number += 1);
    self.attempt.forget();
  }

  fn login_methods(&self, ctx: &mut Ctx, agent: Option<&Agent>) -> Option<Vec<LoginMethod>> {
    let agent = agent.filter(|agent| matches!(agent.kind, AgentKind::ClaudeCode { .. }))?;
    let known = self.desk.known.clone();
    if !known.is_there() || self.lacks_its_program(agent) {
      return None;
    }
    // Reselecting Claude can mean it has just been installed. A replaced future drops its late reply.
    let lookup = ctx.future(self.selection.get(), move |_| {
      let known = known.clone();
      async move {
        match known.ask(Ask::ClaudeLogins).await? {
          Reply::LoginMethods(found) => Ok::<_, Refusal>(found),
          _ => unreachable!("the runner returns the login methods"),
        }
      }
    });
    lookup.state().get().fulfilled_data().cloned()
  }

  fn selected(&self, methods: &[LoginMethod]) -> Option<LoginMethod> {
    self
      .method
      .get()
      .filter(|method| methods.contains(method))
      .or_else(|| methods.first().copied())
  }

  fn adds(&self, words: &Words, methods: Option<&[LoginMethod]>) {
    let known = &self.desk.known;
    if self.attempt.is_going() || known.is_away() {
      return;
    }
    if let Some(agent) = self.agent(&known.agents()) {
      if matches!(agent.kind, AgentKind::ClaudeCode { .. }) && methods.is_none() {
        return;
      }
      // From here on it stays, also when it turns out that its program is gone.
      set(&self.choice, Choice::Agent(agent.kind.name().to_owned()));
    }
    let account = match self.account(words) {
      Ok(account) => account,
      Err(wrong) => return self.attempt.is_wrong(wrong),
    };
    let known = known.clone();
    let method = match account.agent {
      AgentKind::ClaudeCode { .. } => methods.and_then(|methods| self.selected(methods)),
      _ => None,
    };
    let adds = async move {
      match account.agent {
        AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => add_with_sign_in(known, account, method).await,
        AgentKind::Api { .. } => add_with_key(known, account).await,
      }
    };
    self
      .attempt
      .begin(&self.desk, &self.opened, adds, |trying| trying.keep());
  }

  fn account(&self, words: &Words) -> Result<NewAccount, Vec<Wrong>> {
    let agents = self.desk.known.agents();
    let agent = self.agent(&agents);
    let name = typed(&self.name);
    let mut wrong = Vec::from_iter(wrong_name(&agents, agent, &name));
    let kind = self.kind(agent, &name).map_err(|fault| wrong.push(fault)).ok();
    let (key, model) = match has_sign_in(agent) {
      true => Default::default(),
      false => {
        let own = self.own(agent);
        let (key, model) = (typed(&own.key), typed(&own.model));
        wrong.extend(match agent.is_some_and(|agent| is_ours(&agent.kind)) {
          true => key.is_empty().then_some(Wrong::KeyMissing),
          false => model.is_empty().then_some(Wrong::ModelMissing),
        });
        (key, model)
      }
    };
    let Some(kind) = kind.filter(|_| wrong.is_empty()) else {
      return Err(wrong);
    };
    let first = agent.and_then(|agent| agent.accounts.first());
    // An effort is for a model.
    let first = first.filter(|first| first.model.as_ref() == Some(&model));
    Ok(NewAccount {
      name: match agent {
        Some(_) => name,
        None => words.t("accounts.main").to_string(),
      },
      agent: kind,
      key: (!key.is_empty()).then(|| Typed::new(key)),
      effort: first.and_then(|first| first.effort.clone()),
      model: (!model.is_empty()).then_some(model),
    })
  }

  fn kind(&self, agent: Option<&Agent>, name: &str) -> Result<AgentKind, Wrong> {
    Ok(match agent.map(|agent| &agent.kind) {
      // The kind that is there already is that of the sign-in on this computer, which only one account can use.
      Some(AgentKind::ClaudeCode { .. }) => AgentKind::ClaudeCode { own_folder: true },
      Some(AgentKind::Codex { .. }) => AgentKind::Codex { own_folder: true },
      Some(kind @ AgentKind::Api { .. }) => kind.clone(),
      None => {
        let address = address::read(&self.address.get_untracked()).map_err(Wrong::Address)?;
        set(&self.address, address::written(&address));
        AgentKind::Api {
          name: name.to_owned(),
          address,
          images: self.sees.get_untracked(),
        }
      }
    })
  }
}

fn wrong_name(agents: &[Agent], agent: Option<&Agent>, name: &str) -> Option<Wrong> {
  let is_same = |other: &str| other.to_lowercase() == name.to_lowercase();
  if name.is_empty() {
    return Some(Wrong::NameMissing);
  }
  match agent {
    Some(Agent { kind, accounts }) => {
      let is_there = accounts.iter().any(|own| is_same(&own.name));
      is_there.then(|| Wrong::AccountThere {
        agent: kind.name().to_owned(),
        name: name.to_owned(),
      })
    }
    None => {
      let is_there = agents.iter().any(|agent| is_same(agent.kind.name()));
      is_there.then(|| Wrong::AgentThere { name: name.to_owned() })
    }
  }
}

struct Form<'f> {
  inner: &'f Arc<Inner>,
  words: &'f Words,
  agents: &'f [Agent],
  agent: Option<&'f Agent>,
  methods: Option<Vec<LoginMethod>>,
  wrong: &'f [Wrong],
  is_going: bool,
}

impl Form<'_> {
  fn hears(&self, at: At) -> impl Fn(&TextInputEvent) + Send + Sync + 'static {
    let inner = self.inner.clone();
    move |typed| inner.attempt.hears(at, typed)
  }

  fn with_note(&self, field: Field, at: At, note: Option<Arc<str>>) -> Element {
    let wrong = self.wrong.iter().find(|wrong| wrong.at() == Some(at));
    let field = match (wrong, note) {
      (Some(wrong), _) => field.error(&wrong.says(self.words)),
      (None, Some(note)) => field.description(&note),
      (None, None) => field,
    };
    self.inner.attempt.placed(at, field).into()
  }

  fn agent(&self) -> Column {
    let (words, handle) = (self.words, &self.inner.menu);
    let another = words.t("accounts.another_api");
    let (logo, name) = match self.agent {
      Some(agent) => (agent_symbol(agent.kind.name()), agent.kind.name()),
      None => (NO_AGENT, &*another),
    };
    let chosen = chooser(logo, &written_out(name)).id("account-agent");
    let chosen = match self.is_going {
      true => chosen,
      false => handle.on(chosen),
    };
    let field = field(&words.t("accounts.agent"), chosen);
    let field = match self.agent {
      Some(_) => field,
      None => field.description(&words.t("accounts.another_api_note")),
    };
    let chooses = |choice: Choice| {
      let inner = self.inner.clone();
      move || inner.chooses(choice.clone())
    };
    let agents = self.agents.iter().map(|agent| {
      let name = agent.kind.name();
      let line = match self.inner.lacks_its_program(agent) {
        true => item(&written_out(name)).unavailable(&words.t("agents.not_installed")),
        false => item(&written_out(name)),
      };
      line
        .id(format!("add-to-{name}"))
        .leading(symbol(agent_symbol(name)))
        .checked(self.agent == Some(agent))
        .on_select(chooses(Choice::Agent(name.to_owned())))
    });
    let menu = menu(handle)
      .id("account-agents")
      .width(WIDTH - 2.0 * Space::Xl.px())
      .offset(0.0, Space::Sm.px())
      .items(agents)
      .separator()
      .item(
        item(&another)
          .id("add-another-api")
          .leading(symbol("plus"))
          .checked(self.agent.is_none())
          .on_select(chooses(Choice::AnotherApi)),
      );
    Column::new().child(field).child(menu)
  }

  fn fields(&self, ctx: &mut Ctx) -> Vec<(&'static str, Element)> {
    let mut fields = vec![("name", self.name())];
    match self.agent.map(|agent| &agent.kind) {
      Some(AgentKind::ClaudeCode { .. }) => {
        let methods = self.methods.as_deref().unwrap_or_default();
        if let Some(selected) = self.inner.selected(methods) {
          let label = self.words.t("accounts.sign_in_with");
          let choice = self.inner.method.clone();
          let choices = methods.iter().map(|&method| {
            let name = match method {
              LoginMethod::Subscription => self.words.t("accounts.subscription"),
              LoginMethod::Console => self.words.t("accounts.console"),
              LoginMethod::Sso => self.words.t("accounts.sso"),
            };
            (method, name)
          });
          let control = segments(
            ctx,
            &label,
            selected,
            choices,
            move |value| set(&choice, Some(*value)),
            |control| control.id("account-login-method").disabled(self.is_going),
          );
          fields.push(("method", field(&label, control).into()));
        }
      }
      Some(AgentKind::Codex { .. }) => {}
      Some(kind @ AgentKind::Api { .. }) => {
        fields.push(("key", self.key(!is_ours(kind))));
        fields.extend((!is_ours(kind)).then(|| ("model", self.model())));
      }
      None => {
        let sees = sees_pictures(
          self.words,
          "account-sees",
          &self.inner.desk,
          &self.inner.sees,
          self.is_going,
        );
        fields.push(("address", self.address()));
        fields.push(("key", self.key(true)));
        fields.push(("model", self.model()));
        fields.push(("sees", sees.into()));
      }
    }
    fields
  }

  fn name(&self) -> Element {
    let words = self.words;
    let label = words.t("common.name");
    let name = input(&label, &self.inner.name).on_input(self.hears(At::Name));
    let note = match self.agent {
      Some(_) => words.t("accounts.name_note"),
      None => words.t("accounts.api_name_note"),
    };
    self.with_note(field(&label, name.id("account-name")), At::Name, Some(note))
  }

  fn address(&self) -> Element {
    let label = self.words.t("accounts.address");
    let address = input(&label, &self.inner.address)
      .state(CODE, true)
      .on_input(self.hears(At::Address))
      .id("account-address");
    self.with_note(field(&label, address), At::Address, None)
  }

  /// lurq's field remembers what was typed into it, so that of another agent is another field.
  fn of_agent(&self, what: &str) -> String {
    let agent = self.agent.map_or("", |agent| agent.kind.name());
    format!("{what}-{agent}")
  }

  fn key(&self, is_optional: bool) -> Element {
    let words = self.words;
    let label = words.t("accounts.key");
    let key = secret(&label, &self.inner.own(self.agent).key).on_input(self.hears(At::Key));
    let mut field = field(&label, key.id("account-key")).key(self.of_agent("key"));
    if is_optional {
      field = field.optional_text(&words.t("accounts.optional"));
    }
    self.with_note(field, At::Key, Some(words.t(key::NOTE)))
  }

  fn model(&self) -> Element {
    let words = self.words;
    let label = words.t("accounts.model");
    let model = input(&label, &self.inner.own(self.agent).model).on_input(self.hears(At::Model));
    let field = field(&label, model.id("account-model")).key(self.of_agent("model"));
    self.with_note(field, At::Model, Some(words.t("accounts.model_note")))
  }

  fn says(&self) -> Option<(&'static str, Element)> {
    let words = self.words;
    let has_place = |wrong: &Wrong| match wrong.at() {
      None => false,
      Some(At::Address) => self.agent.is_none(),
      Some(At::Name | At::Key | At::Model) => true,
    };
    if let Some(wrong) = self.wrong.iter().find(|wrong| !has_place(wrong)) {
      let says = refused(&wrong.says(words)).id("account-refused");
      return Some(("refused", says.into()));
    }
    let agent = self.agent.filter(|_| has_sign_in(self.agent))?;
    let text = match self.is_going {
      true => words.t("accounts.waits"),
      false => words.t_args("accounts.signs_in", [("agent", agent.kind.name())]),
    };
    Some(("says", says(&text).into()))
  }

  fn submit(&self) -> impl Fn(&Arc<Inner>) + Send + Sync + 'static + use<> {
    let (words, methods) = (self.words.clone(), self.methods.clone());
    move |inner| inner.adds(&words, methods.as_deref())
  }

  fn button(&self) -> ui::Button {
    let words = self.words;
    let was_asked = self.wrong.iter().any(Wrong::was_asked_of_the_runner);
    let button = match (self.is_going, was_asked, has_sign_in(self.agent)) {
      (true, _, true) => working(main(&words.t("common.waiting_for_browser"))),
      (true, _, false) => working(main(&words.t("accounts.checking"))),
      (false, true, _) => main(&words.t("common.try_again")),
      (false, _, true) => main(&words.t("common.sign_in")),
      (false, _, false) => main(&words.t("common.add_account")),
    };
    let (inner, submit) = (self.inner.clone(), self.submit());
    let adds = self
      .inner
      .desk
      .keys
      .presses()
      .once("account-add", move || submit(&inner));
    let waiting = self.methods.is_none()
      && self
        .agent
        .is_some_and(|agent| matches!(agent.kind, AgentKind::ClaudeCode { .. }));
    button
      .id("account-add")
      .disabled(!self.is_going && (waiting || self.inner.desk.known.is_away()))
      .on_click(adds)
  }
}
