use std::sync::Arc;

use simpleharness_link::install::{Install, Installed, Program};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_ui::signals::set;

use crate::known::connection::asking;
use crate::known::{Known, accounts};

/// On the computer of its runner.
#[derive(Clone, Debug, PartialEq)]
pub struct Installing {
  pub install: Install,
  /// `None` while it is at work. One that has worked is not kept.
  pub ended: Option<Ended>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
  Failed(Arc<Installed>),
  Refused(Refusal),
}

pub fn of(known: &Known, program: Program) -> Option<Installing> {
  let all = known.0.installs.get();
  all.iter().find(|own| own.install.program == program).cloned()
}

pub fn begin(known: &Known, install: Install) {
  let is_at_work = |own: &Installing| own.install.program == install.program && own.ended.is_none();
  if known.0.installs.with_untracked(|all| all.iter().any(is_at_work)) {
    return;
  }
  stands(known, install, Some(None));
  let (window, asked) = (Arc::downgrade(&known.0), asking(known, Ask::Install(install)));
  // A closing window does not wait for it, and there it goes on.
  known.0.runtime.spawn(async move {
    let ended = match asked.await {
      Ok(Reply::Installed(installed)) if !installed.has_worked => Some(Ended::Failed(installed.into())),
      Ok(_) => None,
      Err(no) => Some(Ended::Refused(no.refusal())),
    };
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    stands(&known, install, ended.map(Some));
    let settings = known.0.settings.get_untracked();
    let own = settings
      .accounts
      .iter()
      .filter(|own| own.agent.program() == Some(install.program));
    own.for_each(|account| accounts::ask_again(&known, &account.id));
  });
}

fn stands(known: &Known, install: Install, ended: Option<Option<Ended>>) {
  let mut all = known.0.installs.get_untracked().to_vec();
  all.retain(|own| own.install.program != install.program);
  all.extend(ended.map(|ended| Installing { install, ended }));
  set(&known.0.installs, all.into());
}
