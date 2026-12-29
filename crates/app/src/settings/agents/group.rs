use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::{AgentKind, deepseek};
use simpleharness_ui::accounts::{AgentHeading, Help, Said};
use simpleharness_ui::i18n::Words;
use url::Position;

use super::line::{AccountLine, AccountLineProps};
use super::stands::{Answers, newest, press, version};
use crate::desk::Desk;
use crate::known::{self, Agent, is_too_old};
use crate::place::Dialog;

const ALL: Dimension = Dimension::Pct(100.0);

pub type OnPress = Arc<dyn Fn(Help) + Send + Sync>;

/// Not the bare name: the first accounts have ids such as `codex`.
pub fn id_of(agent: &str) -> Arc<str> {
  format!("agent-{agent}").into()
}

pub struct AgentGroup {
  desk: Desk,
  answers: Answers,
  on_press: OnPress,
}

impl Component for AgentGroup {
  type Props = Agent;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let on_press = {
      let (desk, name) = (desk.clone(), ctx.props::<Agent>().kind.name().to_owned());
      Arc::new(move |help| match help {
        Help::Edit => desk.dialogs.open(Dialog::EditApi { name: name.clone() }),
        _ => {
          let settings = desk.known.settings().get_untracked();
          let mut own = settings.accounts.iter().filter(|account| account.agent.name() == name);
          if let Some(first) = own.next() {
            press(&desk, &first.id, help);
          }
        }
      })
    };
    Self {
      desk,
      answers: Answers::of(ctx),
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Agent { kind, accounts } = ctx.props::<Agent>().clone();
    let words = Words::of(ctx);
    let known = &self.desk.known;
    let answers: Vec<_> = accounts
      .iter()
      .map(|account| self.answers.about(known, &account.id))
      .collect();
    let latest = newest(&answers);
    let has_program = matches!(kind, AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. });
    let first = accounts.first().filter(|_| has_program);
    let installed = first.and_then(|first| match known.installed(&first.id).get() {
      known::Said::Is(installed) => installed,
      _ => None,
    });
    let update = match &installed {
      Some(installed) => is_too_old(installed).then(|| version(installed, &words)),
      None => latest.and_then(|answer| answer.update(&words)),
    };
    let needs_update = update.is_some();
    let missing = latest.filter(|newest| newest.is_missing() && !needs_update);
    let is_missing = missing.is_some();
    let said = match &kind {
      _ if missing.is_some_and(|newest| newest.is_asked) => Some(Said::waits(&*words.t("agents.checking"))),
      _ if needs_update => update,
      _ if is_missing => Some(Said::quiet(&*words.t("agents.not_installed"))),
      AgentKind::Api { address, .. } => Some(Said::quiet(&address[Position::BeforeHost..Position::AfterPort])),
      AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => {
        installed.as_ref().map(|installed| version(installed, &words))
      }
    };
    let is_added = matches!(kind, AgentKind::Api { .. }) && kind.name() != deepseek().name();
    let heading = AgentHeading {
      id: id_of(kind.name()),
      agent: kind.name().to_owned(),
      said,
      helps: match is_missing {
        true => Some(Help::HowToInstall),
        false if needs_update => Some(Help::HowToUpdate),
        false => is_added.then_some(Help::Edit),
      },
      is_busy: false,
      refused: None,
      on_press: self.on_press.clone(),
    };
    let shown = accounts
      .into_iter()
      .filter(|_| !is_missing && !needs_update)
      .enumerate();
    let lines = shown.map(|(at, account)| {
      let key = account.id.clone();
      let props = AccountLineProps {
        account,
        is_first: at == 0,
      };
      Element::component_keyed::<AccountLine>(key, props)
    });
    Column::new().width(ALL).child(heading).with_children(lines)
  }
}

#[derive(Clone, PartialEq)]
pub struct NoAccountProps {
  pub agent: AgentKind,
}

pub struct NoAccount {
  on_press: OnPress,
}

impl Component for NoAccount {
  type Props = NoAccountProps;

  fn create(ctx: &mut Ctx) -> Self {
    let dialogs = Desk::of(ctx).dialogs.clone();
    let agent = ctx.props::<NoAccountProps>().agent.name().to_owned();
    Self {
      on_press: Arc::new(move |help| {
        dialogs.open(match help {
          Help::AddKey => Dialog::DeepSeekKey,
          _ => Dialog::AddAccount {
            agent: Some(agent.clone()),
          },
        });
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let agent = &ctx.props::<NoAccountProps>().agent;
    let words = Words::of(ctx);
    let (said, helps) = match agent {
      AgentKind::Api { .. } => (words.t("agents.no_key_yet"), Help::AddKey),
      AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => (words.t("agents.no_account"), Help::AddAccount),
    };
    AgentHeading {
      id: id_of(agent.name()),
      agent: agent.name().to_owned(),
      said: Some(Said::quiet(&*said)),
      helps: Some(helps),
      is_busy: false,
      refused: None,
      on_press: self.on_press.clone(),
    }
  }
}
