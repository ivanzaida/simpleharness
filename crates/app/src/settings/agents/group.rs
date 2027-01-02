use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::{AgentKind, deepseek};
use simpleharness_ui::accounts::{AgentHeading, Help, Said};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use url::Position;

use super::line::{AccountLine, AccountLineProps};
use super::stands::{Answered, newest, press, to_install};
use crate::computers::key_on;
use crate::desk::Desk;
use crate::known::Agent;
use crate::place::Dialog;

const ALL: Dimension = Dimension::Pct(100.0);

pub type OnPress = Arc<dyn Fn(Help) + Send + Sync>;

/// Not the bare name: the first accounts have ids such as `codex`.
pub fn id_of(agent: &str) -> Arc<str> {
  format!("agent-{agent}").into()
}

pub struct AgentGroup {
  desk: Desk,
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
    Self { desk, on_press }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let agent = ctx.props::<Agent>().clone();
    if agent.accounts.is_empty() {
      let none = Element::component_keyed::<NoAccount>("none", NoAccountProps { agent: agent.kind });
      return Column::new().width(ALL).child(none).child(come_and_go("accounts"));
    }
    let words = Words::of(ctx);
    let has_program = matches!(agent.kind, AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. });
    // No memo: accounts come and go while the page is open, and a memo follows only those that its first run has read.
    let latest = has_program.then(|| newest(&self.desk.known, &agent)).flatten();
    let (Agent { kind, accounts }, latest) = (agent, latest.as_ref());
    let needs_update = latest.is_some_and(Answered::is_too_old);
    let missing = latest.filter(|newest| newest.is_missing());
    let is_missing = missing.is_some();
    let installing = kind.program().and_then(|program| self.desk.known.installing(program));
    let installing = installing.filter(|own| own.ended.is_none());
    let said = match &kind {
      _ if installing.as_ref().is_some_and(|own| own.install.is_update) => {
        Some(Said::waits(&*words.t("agents.updating")))
      }
      _ if installing.is_some() => Some(Said::waits(&*words.t("agents.installing"))),
      _ if missing.is_some_and(|newest| newest.is_asked) => Some(Said::waits(&*words.t("agents.checking"))),
      _ if is_missing => Some(Said::quiet(&*words.t("agents.not_installed"))),
      AgentKind::Api { address, .. } => Some(Said::quiet(&address[Position::BeforeHost..Position::AfterPort])),
      AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => latest.and_then(|newest| newest.program(&words)),
    };
    let is_added = matches!(kind, AgentKind::Api { .. }) && kind.name() != deepseek().name();
    let heading = AgentHeading {
      id: key_on(&self.desk, &id_of(kind.name())).into(),
      agent: kind.name().to_owned(),
      said,
      helps: match is_missing {
        _ if installing.is_some() => None,
        true => Some(to_install(&self.desk.known, false)),
        false if needs_update => Some(to_install(&self.desk.known, true)),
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
      (key.clone(), Element::component_keyed::<AccountLine>(key, props))
    });
    Column::new()
      .width(ALL)
      .child(heading)
      .child(come_and_go("accounts").rows(lines))
  }
}

#[derive(Clone, PartialEq)]
pub struct NoAccountProps {
  pub agent: AgentKind,
}

pub struct NoAccount {
  desk: Desk,
  on_press: OnPress,
}

impl Component for NoAccount {
  type Props = NoAccountProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let dialogs = desk.dialogs.clone();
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
      desk,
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
      id: key_on(&self.desk, &id_of(agent.name())).into(),
      agent: agent.name().to_owned(),
      said: Some(Said::quiet(&*said)),
      helps: Some(helps),
      is_busy: false,
      refused: None,
      on_press: self.on_press.clone(),
    }
  }
}
