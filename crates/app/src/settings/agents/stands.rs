use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use simpleharness_link::agent::{Checked, Installed, Standing, Trial};
use simpleharness_link::messages::Refusal;
use simpleharness_link::settings::{Account, AgentKind};
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::accounts::{Help, Said};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;

use crate::desk::Desk;
use crate::known::{self, Agent, AtLimit, Known, Mend, SignInTo, too_old};

/// The last answer of an account. While it is asked again it still counts, or a button would go and come back each time that the
/// window comes to the front.
#[derive(Clone, PartialEq)]
pub struct Answered {
  last: Option<known::Said<Checked>>,
  pub is_asked: bool,
}

pub fn about(known: &Known, account: &str) -> Answered {
  let is_asked = known.standing(account).get() == known::Said::Asking;
  let last = known.last_standing(account).get();
  Answered {
    last: last.map(|last| last.said),
    is_asked,
  }
}

/// All accounts of an agent have the same program, and what is known of it is what the newest answer says.
pub fn newest(known: &Known, agent: &Agent) -> Option<Answered> {
  let answers = agent.accounts.iter().filter_map(|account| {
    let (answer, last) = (about(known, &account.id), known.last_standing(&account.id).get());
    last
      .filter(|last| matches!(last.said, known::Said::Is(_)))
      .map(|last| (last.number, answer))
  });
  answers.max_by_key(|(number, _)| *number).map(|(_, answer)| answer)
}

pub fn lacks_its_program(known: &Known, agent: &Agent) -> bool {
  newest(known, agent).is_some_and(|newest| newest.is_missing())
}

pub fn what_helps(known: &Known, account: &str) -> Option<Help> {
  let signing_in = known.sign_in_of(&SignInTo::Account(account.to_owned()));
  let answer = about(known, account);
  if signing_in.is_some_and(|own| own.refused.is_none()) {
    return Some(Help::Cancel);
  }
  let refusal = answer.last.as_ref()?.refusal()?;
  if too_old(refusal).is_some() {
    return Some(to_install(known, true));
  }
  known.mend(account, &refusal.kind).map(|mend| match mend {
    Mend::SignIn => Help::SignIn,
    Mend::ReplaceKey => Help::ReplaceKey,
    Mend::AddKey => Help::AddKey,
    Mend::Install => to_install(known, false),
  })
}

/// On this computer the person runs the command, and on another one its runner does.
pub fn to_install(known: &Known, is_update: bool) -> Help {
  match (known.elsewhere(), is_update) {
    (None, false) => Help::HowToInstall,
    (None, true) => Help::HowToUpdate,
    (Some(_), false) => Help::Install,
    (Some(_), true) => Help::Update,
  }
}

fn version(Installed { version, trial }: &Installed, words: &Words) -> Said {
  let version = ("version", &**version);
  match trial {
    None => Said::quiet(&*words.t_args("agents.version", [version])),
    Some(Trial::NotTried) => Said::quiet(&*words.t_args("agents.version_not_tried", [version])),
    Some(Trial::Breaks(what)) => Said::trouble(&*words.t_args("agents.version_breaks", [version, ("what", &**what)])),
  }
}

fn update(words: &Words, (version, oldest): (&str, &str)) -> Said {
  Said::trouble(&*words.t_args("agents.too_old", [("version", version), ("oldest", oldest)]))
}

impl Answered {
  pub fn program(&self, words: &Words) -> Option<Said> {
    let last = self.last.as_ref()?;
    if let Some(versions) = last.refusal().and_then(too_old) {
      return Some(update(words, versions));
    }
    match last {
      known::Said::Is(checked) => checked.installed.as_ref().map(|installed| version(installed, words)),
      known::Said::Asking | known::Said::Refused(_) => None,
    }
  }

  pub fn is_too_old(&self) -> bool {
    let refusal = self.last.as_ref().and_then(known::Said::refusal);
    refusal.and_then(too_old).is_some()
  }

  pub fn is_missing(&self) -> bool {
    let refusal = self.last.as_ref().and_then(known::Said::refusal);
    refusal.is_some_and(|refusal| refusal.kind == FailureKind::NotInstalled)
  }
}

/// Found as a page is made and asked again once it is there, for that changes what others have drawn. By then a quick runner
/// can have refused some that were never asked about before, and those need no second question.
pub struct Broken {
  known: Known,
  accounts: Vec<String>,
}

impl Broken {
  pub fn found(ctx: &mut Ctx, desk: &Desk) -> Self {
    Self::looks(ctx, desk, |_| {})
  }

  /// Those that work are asked again as well, but nobody sees it before their answer.
  pub fn found_among_all(ctx: &mut Ctx, desk: &Desk) -> Self {
    let broken = Self::looks(ctx, desk, Self::renew_the_others);
    broken.renew_the_others();
    broken
  }

  fn looks(ctx: &mut Ctx, desk: &Desk, first: fn(&Self)) -> Self {
    let known = desk.known.clone();
    // An effect would follow all that is read while it asks, and ask again with every answer.
    ctx.watch(desk.places.is_seen(), move |is_in_front| {
      if *is_in_front {
        let broken = Self::now(&known);
        first(&broken);
        broken.ask_again();
      }
    });
    Self::now(&desk.known)
  }

  fn now(known: &Known) -> Self {
    let settings = known.settings().get_untracked();
    let is_broken = |id: &String| {
      let last = known.last_standing(id).get_untracked();
      last.is_some_and(|last| last.said.refusal().is_some())
    };
    let accounts = settings.accounts.iter().map(|account| account.id.clone());
    Self {
      known: known.clone(),
      accounts: accounts.filter(is_broken).collect(),
    }
  }

  fn renew_the_others(&self) {
    self.known.renew_all_but(&self.accounts);
  }

  pub fn ask_again(&self) {
    for account in &self.accounts {
      self.known.ask_again(account);
    }
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stands {
  now: Now,
  limit: Option<AtLimit>,
  pub helps: Option<Help>,
  pub sign_in_refused: Option<Refusal>,
}

#[derive(Clone, Debug, PartialEq)]
enum Now {
  SignsIn,
  IsAsked,
  Works(Standing),
  Fails(Refusal),
}

impl Stands {
  pub fn watched(ctx: &mut Ctx, desk: &Desk, account: &str) -> Memo<Self> {
    let (desk, account) = (desk.clone(), account.to_owned());
    ctx.memo(move || Self::of(&desk, &account))
  }

  fn of(desk: &Desk, account: &str) -> Self {
    let known = &desk.known;
    // All are read before anything is decided, the time as well: a memo follows only what its first run has read.
    desk.clock.by_the_minute();
    let limit = known.used_up(account, None);
    let helps = what_helps(known, account);
    let signing_in = known.sign_in_of(&SignInTo::Account(account.to_owned()));
    let refused = signing_in.and_then(|own| own.refused);
    let standing = known.standing(account).get();
    Self {
      now: match (standing.works(), standing.refusal()) {
        _ if helps == Some(Help::Cancel) => Now::SignsIn,
        (Some(standing), _) => Now::Works(standing.clone()),
        (None, Some(refusal)) => Now::Fails(refusal.clone()),
        (None, None) => Now::IsAsked,
      },
      limit,
      helps,
      sign_in_refused: refused.filter(|_| helps == Some(Help::SignIn)),
    }
  }

  pub fn is_asked(&self) -> bool {
    self.now == Now::IsAsked
  }

  pub fn said(&self, account: &Account, clock: &Clock, words: &Words) -> Said {
    match &self.now {
      Now::SignsIn => Said::waits(&*words.t("common.waiting_for_browser")),
      Now::IsAsked => Said::waits(&*words.t("agents.checking")),
      Now::Works(standing) => self.works(standing, account, clock, words),
      Now::Fails(refusal) => match self.helps {
        Some(Help::HowToUpdate | Help::Update) => update(words, too_old(refusal).expect("the program needs updating")),
        Some(Help::HowToInstall | Help::Install) => Said::quiet(&*words.t("agents.not_installed")),
        Some(Help::SignIn) => Said::trouble(&*words.t("agents.signed_out")),
        Some(Help::ReplaceKey) => {
          Said::trouble(&*words.t_args("agents.key_refused", [("agent", account.agent.name())]))
        }
        Some(Help::AddKey) => Said::trouble(&*words.t("agents.no_key")),
        _ => Said::trouble(&*words.told(&refusal.told)),
      },
    }
  }

  fn works(&self, standing: &Standing, account: &Account, clock: &Clock, words: &Words) -> Said {
    let Standing { name, plan } = standing;
    let said = match (&self.limit, plan) {
      (Some(limit), _) => Said::trouble(&*at_limit(limit, plan.as_deref(), clock, words)),
      (None, Some(plan)) => Said::quiet(&*words.t_args("agents.plan", [("plan", plan)])),
      (None, None) => {
        return match name {
          Some(name) => Said::quiet(name),
          None => Said::quiet(&*nameless(account, words)),
        };
      }
    };
    match name {
      Some(name) => said.under_the_pointer(name),
      None => said,
    }
  }
}

fn at_limit(limit: &AtLimit, plan: Option<&str>, clock: &Clock, words: &Words) -> Arc<str> {
  let back = limit
    .until
    .map(|until| words.back(until, clock.by_the_minute(), &clock.zone()));
  match (plan, back.as_deref()) {
    (Some(plan), Some(back)) => words.t_args("agents.plan_at_limit_until", [("plan", plan), ("back", back)]),
    (Some(plan), None) => words.t_args("agents.plan_at_limit", [("plan", plan)]),
    (None, Some(back)) => words.t_args("agents.at_limit_until", [("back", back)]),
    (None, None) => words.t("agents.at_limit"),
  }
}

fn nameless(account: &Account, words: &Words) -> Arc<str> {
  match (&account.agent, &account.key) {
    (AgentKind::ClaudeCode { .. }, _) => words.t("agents.signed_in"),
    (AgentKind::Codex { .. }, _) => words.t("agents.signed_in_with_chatgpt"),
    (AgentKind::Api { .. }, Some(_)) => words.t("agents.key_saved"),
    (AgentKind::Api { .. }, None) => words.t("agents.no_key"),
  }
}

pub fn press(desk: &Desk, account: &str, help: Help) {
  let mend = match help {
    Help::SignIn => Mend::SignIn,
    Help::ReplaceKey => Mend::ReplaceKey,
    Help::AddKey => Mend::AddKey,
    Help::HowToInstall | Help::Install => Mend::Install,
    Help::HowToUpdate | Help::Update => return desk.instructions(account, true),
    Help::Cancel => return desk.known.cancel(&SignInTo::Account(account.to_owned())),
    Help::AddAccount | Help::Edit => unreachable!("these are for an agent and not for one of its accounts"),
    Help::AddMoney => unreachable!("only an account whose usage is shown has it"),
  };
  desk.help(account, mend);
}
