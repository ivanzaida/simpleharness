use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Memo};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::agent::{AccountUsage, Unsaid};
use simpleharness_link::settings::{Account, AgentKind, deepseek};
use simpleharness_link::turn::Failure;
use simpleharness_ui::accounts::{Help, Keyed, Said, card};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{heading, note, setting, settings};
use simpleharness_ui::theme::Space;
use simpleharness_ui::usage::{self, Allowance, NotAnswered, Says};
use url::Url;

use crate::desk::Desk;
use crate::known::{Agent, Known, Mend, SignInTo, SigningIn, allowances};
use crate::place::{Page, Place};
use crate::settings::agents::stands::press;

const ALL: Dimension = Dimension::Pct(100.0);
const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

const ADD_MONEY_TO_DEEPSEEK: &str = "https://platform.deepseek.com/top_up";
const ADD_MONEY_TO_OPENROUTER: &str = "https://openrouter.ai/settings/credits";

pub struct UsagePage {
  desk: Desk,
  accounts: Memo<Accounts>,
  _asks: Effect,
}

#[derive(Clone, PartialEq)]
struct Accounts {
  has_any: bool,
  shown: Vec<Agent>,
  silent: Vec<String>,
}

impl Accounts {
  fn of(known: &Known) -> Self {
    // Without an account the first run would not read it, and a memo follows only what that has read.
    known.usage().with(|_| ());
    let agents = known.agents().into_iter().filter(|agent| !agent.accounts.is_empty());
    let (silent, others): (Vec<_>, Vec<_>) = agents.partition(|agent| {
      let mut accounts = agent.accounts.iter();
      accounts.all(|account| is_silent(known, account))
    });
    Self {
      has_any: !silent.is_empty() || !others.is_empty(),
      // Until the runner has told whether an API says anything at all, its lines would come and go again.
      shown: others.into_iter().filter(|agent| is_told_of(known, agent)).collect(),
      silent: silent.into_iter().map(|agent| agent.kind.name().to_owned()).collect(),
    }
  }
}

fn is_silent(known: &Known, account: &Account) -> bool {
  let usage = known.usage_of(&account.id);
  usage.is_some_and(|own| own.unsaid == Some(Unsaid::Never))
}

fn is_told_of(known: &Known, agent: &Agent) -> bool {
  let mut accounts = agent.accounts.iter();
  !matches!(agent.kind, AgentKind::Api { .. }) || accounts.any(|account| known.usage_of(&account.id).is_some())
}

impl Component for UsagePage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    let asks = desk.known.asks_for_usage(move || {
      let accounts = settings.get().accounts.clone();
      accounts.into_iter().map(|account| account.id).collect()
    });
    let known = desk.known.clone();
    Self {
      accounts: ctx.memo(move || Accounts::of(&known)),
      _asks: asks,
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let Accounts { has_any, shown, silent } = self.accounts.get();
    let page = Column::new().width(ALL).spacing(Space::Xl);
    let title = words.t("common.usage");
    if !has_any {
      let places = self.desk.places.clone();
      let presses = self.desk.keys.presses();
      let adds = quiet(&words.t("common.add_account"))
        .id("add-account")
        .on_click(presses.once("add-account", move || places.go(Place::Settings(Page::Agents))));
      let none = setting(&words.t("usage.no_account"), &words.t("usage.no_account_note"), adds);
      return page
        .child(heading(&title, &words.t("usage.note"), None))
        .child(settings([none]));
    }
    let refresh = ctx.mount_keyed::<Refresh>("refresh", ());
    let accounts = shown.iter().flat_map(|agent| &agent.accounts);
    let below = BelowProps {
      accounts: accounts.map(|account| account.id.clone()).collect(),
      silent,
    };
    let agents = shown.into_iter().map(|agent| {
      let name: Arc<str> = agent.kind.name().into();
      let accounts = agent.accounts.into_iter().map(|account| {
        let key = account.id.clone();
        Element::component_keyed::<UsageOfAccount>(key, AccountProps { account })
      });
      Keyed {
        agent: Column::new()
          .width(ALL)
          .child(usage::heading(&format!("usage-of-{name}"), &name))
          .with_children(accounts),
        key: name,
      }
    });
    let agents: Vec<_> = agents.collect();
    let below = Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .with_children((!agents.is_empty()).then(|| card(agents)))
      .child(ctx.mount_keyed::<Below>("below", below));
    page
      .child(heading(&title, &words.t("usage.note"), Some(refresh)))
      .child(below)
  }
}

struct Refresh {
  desk: Desk,
  is_busy: Memo<bool>,
}

impl Component for Refresh {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let known = desk.known.clone();
    Self {
      desk,
      is_busy: ctx.memo(move || {
        let is_there = known.is_there();
        known.usage().with(|all| all.iter().any(|own| own.is_asked)) && is_there
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let known = self.desk.known.clone();
    let presses = self.desk.keys.presses();
    quiet(&Words::of(ctx).t("usage.refresh"))
      .icon("refresh-cw")
      .id("refresh-usage")
      .loading(self.is_busy.get())
      .on_click(presses.once("refresh-usage", move || known.refresh_usage()))
  }
}

#[derive(Clone, PartialEq)]
struct AccountProps {
  account: Account,
}

struct UsageOfAccount {
  stands: Memo<Stands>,
  on_press: Arc<dyn Fn(Help) + Send + Sync>,
}

#[derive(Clone, PartialEq)]
struct Stands {
  usage: AccountUsage,
  signing_in: Option<SigningIn>,
  mend: Option<Mend>,
}

impl Stands {
  fn of(known: &Known, account: &str) -> Self {
    // All are read before anything is decided: a memo follows only what its first run has read.
    known.settings().with(|_| ());
    let signing_in = known.sign_in_of(&SignInTo::Account(account.to_owned()));
    let usage = known.usage_of(account).unwrap_or_default();
    let mend = match &usage.unsaid {
      Some(Unsaid::Failed(failure)) => known.mend(account, &failure.kind),
      Some(Unsaid::Never) | None => None,
    };
    Self {
      usage,
      signing_in,
      mend,
    }
  }
}

impl Component for UsageOfAccount {
  type Props = AccountProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let id = ctx.props::<AccountProps>().account.id.clone();
    let (known, own) = (desk.known.clone(), id.clone());
    Self {
      stands: ctx.memo(move || Stands::of(&known, &own)),
      on_press: Arc::new(move |help| match help {
        Help::AddMoney => add_money(&desk, &id),
        help => press(&desk, &id, help),
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let account = ctx.props::<AccountProps>().account.clone();
    let (says, helps) = says(&Words::of(ctx), &account, self.stands.get());
    usage::AccountUsage {
      id: format!("usage-{}", account.id).into(),
      agent: account.agent.name().to_owned(),
      name: account.name,
      says,
      helps,
      is_busy: false,
      on_press: self.on_press.clone(),
    }
  }
}

fn says(words: &Words, account: &Account, stands: Stands) -> (Says, Option<Help>) {
  let Stands {
    usage,
    signing_in,
    mend,
  } = stands;
  if signing_in.as_ref().is_some_and(|own| own.refused.is_none()) {
    let waits = Said::waits(&*words.t("common.waiting_for_browser"));
    return (Says::Nothing(waits), Some(Help::Cancel));
  }
  let refused = signing_in
    .and_then(|own| own.refused)
    .filter(|_| mend == Some(Mend::SignIn));
  let failed = match &usage.unsaid {
    Some(Unsaid::Failed(failure)) => Some(match refused {
      Some(refusal) => words.told(&refusal.told),
      None => why(words, account, failure, mend),
    }),
    Some(Unsaid::Never) | None => None,
  };
  let helps = mend.map(|mend| match mend {
    Mend::SignIn => Help::SignIn,
    Mend::ReplaceKey => Help::ReplaceKey,
    Mend::AddKey => Help::AddKey,
    Mend::Install => Help::HowToInstall,
  });
  match (usage.said, failed) {
    (Some(said), failed) => {
      let allowances = allowances(&said.quota);
      let has_money = allowances.iter().any(|own| matches!(own, Allowance::Balance(_)));
      let adds_money = has_money && sells_more(&account.agent).is_some();
      let says = Says::Numbers {
        allowances,
        not_answered: failed.map(|why| NotAnswered {
          why: why.to_string(),
          numbers_from: said.at,
        }),
      };
      (says, helps.or(adds_money.then_some(Help::AddMoney)))
    }
    (None, Some(why)) if mend == Some(Mend::Install) => (Says::Nothing(Said::quiet(&*why)), helps),
    (None, Some(why)) => (Says::Nothing(Said::trouble(&*why)), helps),
    (None, None) if usage.unsaid.is_none() => (Says::Asks, None),
    // Another account of its agent says something, or it would not be in the list.
    (None, None) => {
      let says = Says::Numbers {
        allowances: Arc::default(),
        not_answered: None,
      };
      (says, None)
    }
  }
}

fn why(words: &Words, account: &Account, failure: &Failure, mend: Option<Mend>) -> Arc<str> {
  match mend {
    Some(Mend::SignIn) => words.t("agents.signed_out"),
    Some(Mend::ReplaceKey) => words.t_args("agents.key_refused", [("agent", account.agent.name())]),
    Some(Mend::AddKey) => words.t("agents.no_key"),
    Some(Mend::Install) => words.t("agents.not_installed"),
    None => words.told(&failure.told),
  }
}

fn sells_more(agent: &AgentKind) -> Option<Url> {
  let host = |agent: &AgentKind| match agent {
    AgentKind::Api { address, .. } => address.host_str().map(str::to_owned),
    AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => None,
  };
  let own = host(agent)?;
  let page = match () {
    () if Some(&own) == host(&deepseek()).as_ref() => ADD_MONEY_TO_DEEPSEEK,
    () if own == "openrouter.ai" => ADD_MONEY_TO_OPENROUTER,
    () => return None,
  };
  Some(Url::parse(page).expect("it is an address"))
}

fn add_money(desk: &Desk, account: &str) {
  let settings = desk.known.settings().get_untracked();
  let page = settings.account(account).and_then(|own| sells_more(&own.agent));
  if let Some(page) = page {
    desk.show(&page);
  }
}

#[derive(Clone, PartialEq)]
struct BelowProps {
  accounts: Vec<String>,
  silent: Vec<String>,
}

struct Below {
  desk: Desk,
}

impl Component for Below {
  type Props = BelowProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let BelowProps { accounts, silent } = ctx.props::<BelowProps>().clone();
    let words = Words::of(ctx);
    let said = accounts
      .iter()
      .filter_map(|account| self.desk.known.usage_of(account)?.said);
    let oldest = said.map(|said| said.at).min();
    let updated = oldest.map(|at| updated(&words, at, self.desk.clock.by_the_minute()));
    let silent = silent
      .iter()
      .map(|agent| words.t_args("usage.silent", [("agent", agent)]));
    let sentences: Vec<Arc<str>> = updated.into_iter().chain(silent).collect();
    note(&sentences.join(" "))
  }
}

fn updated(words: &Words, at: u64, now: u64) -> Arc<str> {
  let past = now.saturating_sub(at);
  let count = |key: &str, many: u64| words.t_count(key, usize::try_from(many).unwrap_or(usize::MAX));
  match past {
    ..MINUTE => words.t("usage.updated.now"),
    MINUTE..HOUR => count("usage.updated.minutes", past / MINUTE),
    HOUR..DAY => count("usage.updated.hours", past / HOUR),
    DAY.. => count("usage.updated.days", past / DAY),
  }
}
