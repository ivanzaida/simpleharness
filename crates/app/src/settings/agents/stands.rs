use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use simpleharness_link::agent::Standing;
use simpleharness_link::messages::Refusal;
use simpleharness_link::settings::{Account, AgentKind};
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::accounts::{Help, Said};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::words::back;

use crate::desk::Desk;
use crate::known::{self, AtLimit, Known, Mend, SignInTo};

/// The last answer of every account. While one is asked again it still counts, or a button would go and come back each time
/// that the window comes to the front.
#[derive(Clone)]
pub struct Answers(Arc<Mutex<HashMap<String, Answer>>>);

type Answer = Result<Standing, Refusal>;

pub struct Answered {
  last: Option<Answer>,
  pub is_asked: bool,
}

impl Answers {
  pub fn provide(ctx: &mut Ctx) {
    ctx.provide(Self(Arc::default()));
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
    let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    match answer {
      Some(answer) => {
        last.insert(account.to_owned(), answer.clone());
        Answered {
          last: Some(answer),
          is_asked: false,
        }
      }
      None => Answered {
        last: last.get(account).cloned(),
        is_asked: true,
      },
    }
  }

  pub fn what_helps(&self, known: &Known, account: &str) -> Option<Help> {
    let signing_in = known.sign_in_of(&SignInTo::Account(account.to_owned()));
    let answer = self.about(known, account);
    if signing_in.is_some_and(|own| own.refused.is_none()) {
      return Some(Help::Cancel);
    }
    let refusal = answer.last?.err()?;
    known.mend(account, &refusal.kind).map(|mend| match mend {
      Mend::SignIn => Help::SignIn,
      Mend::ReplaceKey => Help::ReplaceKey,
      Mend::AddKey => Help::AddKey,
      Mend::Install => Help::HowToInstall,
    })
  }
}

impl Answered {
  pub fn is_missing(&self) -> bool {
    matches!(&self.last, Some(Err(refusal)) if refusal.kind == FailureKind::NotInstalled)
  }

  pub fn version(&self) -> Option<&str> {
    self.last.as_ref()?.as_ref().ok()?.version.as_deref()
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
    let known = desk.known.clone();
    // An effect would follow all that is read while it asks, and ask again with every answer.
    ctx.watch(desk.places.in_front(), move |is_in_front| {
      if *is_in_front {
        Self::now(&known).ask_again();
      }
    });
    Self::now(&desk.known)
  }

  fn now(known: &Known) -> Self {
    let settings = known.settings().get_untracked();
    let is_broken = |id: &String| matches!(known.standing(id).get_untracked(), known::Said::Refused(_));
    let accounts = settings.accounts.iter().map(|account| account.id.clone());
    Self {
      known: known.clone(),
      accounts: accounts.filter(is_broken).collect(),
    }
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
  /// Why the last sign-in came to nothing.
  pub refused: Option<String>,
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
    let limit = known.limit(account, None);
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
      refused: refused
        .filter(|_| helps == Some(Help::SignIn))
        .map(|refusal| refusal.told.sentence),
    }
  }

  pub fn said(&self, account: &Account, clock: &Clock, words: &Words) -> Said {
    match &self.now {
      Now::SignsIn => Said::waits(&*words.t("common.waiting_for_browser")),
      Now::IsAsked => Said::waits(&*words.t("agents.checking")),
      Now::Works(standing) => self.works(standing, account, clock, words),
      Now::Fails(refusal) => match self.helps {
        Some(Help::HowToInstall) => Said::quiet(&*words.t("agents.not_installed")),
        Some(Help::SignIn) => Said::trouble(&*words.t("agents.signed_out")),
        Some(Help::ReplaceKey) => {
          Said::trouble(&*words.t_args("agents.key_refused", [("agent", account.agent.name())]))
        }
        Some(Help::AddKey) => Said::trouble(&*words.t("agents.no_key")),
        _ => Said::trouble(&*refusal.told.sentence),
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
    .map(|until| back(until, clock.by_the_minute(), &clock.zone()));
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
    Help::Cancel => return desk.known.cancel(&SignInTo::Account(account.to_owned())),
    Help::AddAccount | Help::Edit => unreachable!("these are for an agent and not for one of its accounts"),
  };
  desk.help(account, mend);
}
