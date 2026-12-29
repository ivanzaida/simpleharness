use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use simpleharness_link::agent::{Standing, Trial};
use simpleharness_link::messages::Refusal;
use simpleharness_link::settings::{Account, AgentKind};
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::accounts::{Help, Said};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;

use crate::desk::Desk;
use crate::known::{self, Agent, AtLimit, Known, Mend, SignInTo};

#[derive(Clone, Default)]
pub struct Answers(Arc<Mutex<Heard>>);

#[derive(Default)]
struct Heard {
  accounts: HashMap<String, Answered>,
  answers: u64,
}

type Answer = Result<Standing, Refusal>;

#[derive(Clone, Default)]
pub struct Answered {
  /// While it is asked again this one still counts, or a button would go and come back each time that the window comes to the
  /// front.
  last: Option<Answer>,
  /// 0 for what was known before the page was there: nobody can say which of those came first.
  number: u64,
  pub is_asked: bool,
}

impl Answers {
  pub fn provide(ctx: &mut Ctx) {
    ctx.provide(Self::default());
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the page of the accounts provides them")
  }

  pub fn about(&self, known: &Known, account: &str) -> Answered {
    let answer = match known.standing(account).get() {
      known::Said::Asking => None,
      known::Said::Is(standing) => Some(Ok(standing)),
      known::Said::Refused(refusal) => Some(Err(refusal)),
    };
    let mut heard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    let Heard { accounts, answers } = &mut *heard;
    let own = accounts.entry(account.to_owned()).or_default();
    match answer {
      Some(answer) => {
        if own.is_asked || own.last.as_ref().is_some_and(|last| *last != answer) {
          *answers += 1;
          own.number = *answers;
        }
        own.last = Some(answer);
        own.is_asked = false;
      }
      None => own.is_asked = true,
    }
    own.clone()
  }

  pub fn lacks_its_program(&self, known: &Known, agent: &Agent) -> bool {
    let accounts = agent.accounts.iter();
    let answers: Vec<_> = accounts.map(|account| self.about(known, &account.id)).collect();
    newest(&answers).is_some_and(Answered::is_missing)
  }

  pub fn what_helps(&self, known: &Known, account: &str) -> Option<Help> {
    let signing_in = known.sign_in_of(&SignInTo::Account(account.to_owned()));
    let answer = self.about(known, account);
    if signing_in.is_some_and(|own| own.refused.is_none()) {
      return Some(Help::Cancel);
    }
    let refusal = answer.last?.err()?;
    if too_old(&refusal).is_some() {
      return Some(Help::HowToUpdate);
    }
    known.mend(account, &refusal.kind).map(|mend| match mend {
      Mend::SignIn => Help::SignIn,
      Mend::ReplaceKey => Help::ReplaceKey,
      Mend::AddKey => Help::AddKey,
      Mend::Install => Help::HowToInstall,
    })
  }
}

/// Accounts are asked at different times, so an older answer says nothing about a program that came or went since.
pub fn newest(of_an_agent: &[Answered]) -> Option<&Answered> {
  let answered = of_an_agent.iter().filter(|account| account.last.is_some());
  answered.max_by_key(|account| (account.number, account.is_missing()))
}

pub fn version(of_an_agent: &[Answered], words: &Words) -> Option<Said> {
  let named = of_an_agent.iter().filter(|account| account.version().is_some());
  let newest = named.max_by_key(|account| account.number)?;
  let (version, trial) = (newest.version()?, &newest.standing()?.trial);
  Some(match trial {
    None => Said::quiet(&*words.t_args("agents.version", [("version", version)])),
    Some(Trial::NotTried) => Said::quiet(&*words.t_args("agents.version_not_tried", [("version", version)])),
    Some(Trial::Breaks(what)) => {
      let values = [("version", version), ("what", &**what)];
      Said::trouble(&*words.t_args("agents.version_breaks", values))
    }
  })
}

fn too_old(refusal: &Refusal) -> Option<(&str, &str)> {
  use simpleharness_link::told::Value;
  let told = &refusal.told;
  if told.key != "codex.too_old" {
    return None;
  }
  match (told.values.get("version")?, told.values.get("oldest")?) {
    (Value::Text(version), Value::Text(oldest)) => Some((version, oldest)),
    _ => None,
  }
}

fn update(words: &Words, (version, oldest): (&str, &str)) -> Said {
  Said::trouble(&*words.t_args("agents.too_old", [("version", version), ("oldest", oldest)]))
}

impl Answered {
  pub fn update(&self, words: &Words) -> Option<Said> {
    too_old(self.last.as_ref()?.as_ref().err()?).map(|versions| update(words, versions))
  }

  pub fn is_missing(&self) -> bool {
    matches!(&self.last, Some(Err(refusal)) if refusal.kind == FailureKind::NotInstalled)
  }

  fn standing(&self) -> Option<&Standing> {
    self.last.as_ref()?.as_ref().ok()
  }

  fn version(&self) -> Option<&str> {
    self.standing()?.version.as_deref()
  }
}

/// Found as a page is made and asked again once it is there, for that changes what others have drawn. By then a quick runner
/// can have answered for some that the page has asked about first, and those need no second question.
pub struct Stale {
  known: Known,
  broken: Vec<String>,
  installed: Vec<String>,
}

impl Stale {
  pub fn broken(ctx: &mut Ctx, desk: &Desk) -> Self {
    Self::found(ctx, desk, |_| false)
  }

  /// Claude Code and Codex can be replaced at any time, and then have another version.
  pub fn broken_or_installed(ctx: &mut Ctx, desk: &Desk) -> Self {
    Self::found(ctx, desk, |agent| {
      matches!(agent, AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. })
    })
  }

  fn found(ctx: &mut Ctx, desk: &Desk, is_installed: fn(&AgentKind) -> bool) -> Self {
    let known = desk.known.clone();
    // An effect would follow all that is read while it asks, and ask again with every answer.
    ctx.watch(desk.places.in_front(), move |is_in_front| {
      if *is_in_front {
        Self::now(&known, is_installed).ask_again();
      }
    });
    Self::now(&desk.known, is_installed)
  }

  fn now(known: &Known, is_installed: fn(&AgentKind) -> bool) -> Self {
    let (mut broken, mut installed) = (Vec::new(), Vec::new());
    for account in &known.settings().get_untracked().accounts {
      // Asked for here, a quick answer would already pass for an old one.
      match known.standing_without_asking(&account.id).get_untracked() {
        known::Said::Refused(_) => broken.push(account.id.clone()),
        known::Said::Is(_) if is_installed(&account.agent) => installed.push(account.id.clone()),
        _ => {}
      }
    }
    Self {
      known: known.clone(),
      broken,
      installed,
    }
  }

  pub fn ask_again(&self) {
    for account in &self.broken {
      self.known.ask_again(account);
    }
    for account in &self.installed {
      self.known.renew_standing(account);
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
    let (desk, answers, account) = (desk.clone(), Answers::of(ctx), account.to_owned());
    ctx.memo(move || Self::of(&desk, &answers, &account))
  }

  fn of(desk: &Desk, answers: &Answers, account: &str) -> Self {
    let known = &desk.known;
    // All are read before anything is decided, the time as well: a memo follows only what its first run has read.
    desk.clock.by_the_minute();
    let limit = known.used_up(account, None);
    let helps = answers.what_helps(known, account);
    let signing_in = known.sign_in_of(&SignInTo::Account(account.to_owned()));
    let refused = signing_in.and_then(|own| own.refused);
    let answer = answers.about(known, account);
    Self {
      now: match answer.last {
        _ if helps == Some(Help::Cancel) => Now::SignsIn,
        Some(Ok(standing)) if !answer.is_asked => Now::Works(standing),
        Some(Err(refusal)) if !answer.is_asked => Now::Fails(refusal),
        _ => Now::IsAsked,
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
        Some(Help::HowToUpdate) => update(words, too_old(refusal).expect("the program needs updating")),
        Some(Help::HowToInstall) => Said::quiet(&*words.t("agents.not_installed")),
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
    let Standing { name, plan, .. } = standing;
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
    Help::HowToInstall => Mend::Install,
    Help::HowToUpdate => return desk.instructions(account, true),
    Help::Cancel => return desk.known.cancel(&SignInTo::Account(account.to_owned())),
    Help::AddAccount | Help::Edit => unreachable!("these are for an agent and not for one of its accounts"),
    Help::AddMoney => unreachable!("only an account whose usage is shown has it"),
  };
  desk.help(account, mend);
}
