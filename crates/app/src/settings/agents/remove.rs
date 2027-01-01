use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::settings::{AgentKind, Change, deepseek};
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::rows::{Entry, card, row};
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::{agent_symbol, in_one_line};

use crate::computers::names;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Known;
use crate::place::Opened;
use crate::settings::choice::{ask_and_wait, refused};

#[derive(Clone, PartialEq)]
struct Going {
  name: String,
  agent: String,
  plan: Option<String>,
  with: With,
  takes_the_api: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum With {
  Nothing,
  ItsKey,
  ItsSignIn,
  NothingOfTheAgent,
}

impl Going {
  fn of(known: &Known, id: &str) -> Option<Self> {
    // All are read before anything is decided: a memo follows only what its first run has read.
    let (settings, standing) = (known.settings().get(), known.standing(id).get());
    let account = settings.account(id)?;
    let agent = account.agent.name();
    let is_signed_out = matches!(standing.refusal(), Some(refusal) if refusal.kind == FailureKind::SignedOut);
    let mut others = settings.accounts.iter().filter(|other| other.id != id);
    let is_only = !others.any(|other| other.agent.name() == agent);
    Some(Self {
      name: account.name.clone(),
      agent: agent.to_owned(),
      with: match &account.agent {
        AgentKind::Api { .. } if account.key.is_some() => With::ItsKey,
        AgentKind::Api { .. } => With::Nothing,
        AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } if is_signed_out => With::Nothing,
        AgentKind::ClaudeCode { own_folder } | AgentKind::Codex { own_folder } => match own_folder {
          true => With::ItsSignIn,
          false => With::NothingOfTheAgent,
        },
      },
      takes_the_api: is_only && matches!(account.agent, AgentKind::Api { .. }) && agent != deepseek().name(),
      plan: standing.works().and_then(|standing| standing.plan.clone()),
    })
  }

  fn row(&self, words: &Words) -> Entry {
    let row = row(&in_one_line(&self.name))
      .symbol(agent_symbol(&self.agent))
      .detail(in_one_line(&self.agent));
    match &self.plan {
      Some(plan) => row.note(&*words.t_args("agents.plan", [("plan", in_one_line(plan))])),
      None => row,
    }
  }

  fn what_goes(&self, words: &Words) -> Arc<str> {
    match self.with {
      With::Nothing => words.t("agents.remove.nothing_goes"),
      With::ItsKey => words.t("agents.remove.key_goes"),
      With::ItsSignIn => words.t("agents.remove.sign_in_goes"),
      With::NothingOfTheAgent => words.t_args("agents.remove.own_sign_in_stays", [("agent", &self.agent)]),
    }
  }
}

#[derive(Clone, PartialEq)]
pub struct RemoveAccountProps {
  pub opened: Opened,
  pub account: String,
}

pub struct RemoveAccount {
  desk: Desk,
  going: Memo<Option<Going>>,
  removes: Errand,
}

impl Component for RemoveAccount {
  type Props = RemoveAccountProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let RemoveAccountProps { opened, account } = ctx.props::<RemoveAccountProps>().clone();
    let known = desk.known.clone();
    let going = ctx.memo(move || Going::of(&known, &account));
    let (left, dialogs) = (going.clone(), desk.dialogs.clone());
    ctx.on_effect(move || {
      // Another window can remove it too.
      if left.with(Option::is_none) {
        dialogs.close(&opened);
      }
    });
    Self {
      desk,
      going,
      removes: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RemoveAccountProps { opened, account } = ctx.props::<RemoveAccountProps>().clone();
    let words = Words::of(ctx);
    let (is_busy, refusal) = (self.removes.is_busy(), self.removes.refused());
    let going = self.going.get();
    let shown = going.as_ref().map(|going| card().child(going.row(&words)));
    let what_goes = going.as_ref().map(|going| says(&going.what_goes(&words)));
    let api = going.as_ref().filter(|going| going.takes_the_api).map(|going| {
      let agent = in_one_line(&going.agent);
      says(&words.t_args("agents.remove.api_goes", [("agent", agent)]))
    });
    let presses = self.desk.keys.presses();
    let remove = quiet(&words.t("common.remove"))
      .id("remove")
      .loading(is_busy)
      .disabled(self.desk.known.is_away())
      .on_click(presses.once("remove", self.removes(&account, &opened)));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      main(&words.t("common.cancel"))
        .id("cancel")
        .on_click(presses.once("cancel", move || dialogs.close(&opened)))
    };
    let title = names::title(
      &words,
      &self.desk,
      "agents.remove.title",
      "computers.dialogs.remove_account",
    );
    question(ctx, &opened, &title)
      .id("remove-account")
      .child(
        come_and_go("body")
          .gap(Space::Lg)
          .row_if("shown", shown)
          .row_if("what-goes", what_goes)
          .row_if("api", api)
          .row_if("refused", refused(&words, refusal)),
      )
      .footer(buttons([remove, cancel]))
  }
}

impl RemoveAccount {
  fn removes(&self, account: &str, opened: &Opened) -> impl Fn() + Send + Sync + use<> {
    let (desk, removes) = (self.desk.clone(), self.removes.clone());
    let (account, opened) = (account.to_owned(), opened.clone());
    move || {
      let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
      let (known, clock, account) = (desk.known.clone(), desk.clock.clone(), account.clone());
      let removed = async move {
        let change = Change::RemoveAccount(account.clone());
        ask_and_wait(&known, &clock, change, move |settings| {
          settings.account(&account).is_none()
        })
        .await
      };
      removes.run(&desk, removed, move |()| dialogs.close(&opened));
    }
  }
}
