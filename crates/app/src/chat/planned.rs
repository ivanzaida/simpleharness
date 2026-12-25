use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::proposed_plan::opened;
use simpleharness_ui::step::{Opens, State, step};

use crate::chat::plan::Folding;
use crate::chat::transcript::OnPress;
use crate::known::OpenChat;
use crate::story::{Became, Did, Key, ProposedPlan};

#[derive(Clone)]
pub struct PlannedLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub plan: ProposedPlan,
  pub on_link: OnPress,
}

impl PartialEq for PlannedLineProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.chat, self.key, &self.plan) == (&other.chat, other.key, &other.plan)
      && Arc::ptr_eq(&self.on_link, &other.on_link)
  }
}

pub struct PlannedLine {
  clock: Clock,
  folding: Folding,
}

impl Component for PlannedLine {
  type Props = PlannedLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      clock: Clock::of(ctx),
      folding: Folding::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PlannedLineProps {
      chat,
      key,
      plan,
      on_link,
    } = ctx.props::<PlannedLineProps>().clone();
    let is_open = self.folding.is_open(&chat, key, plan.begins_open());
    let words = Words::of(ctx);
    let (did, about) = Did::planned(&plan.title).says(&words, &self.clock);
    let done = State::Done { after: None };
    let (state, became, different) = match &plan.became {
      Became::Approved => (done, words.t("transcript.approved"), None),
      Became::SentBack { different } => (done, words.t("transcript.sent_back"), Some(&**different)),
      Became::Dropped => (done, words.t("transcript.dropped"), None),
      Became::Withdrawn(how) => (State::Stopped { after: None }, how.says(&words), None),
    };
    let line = step(format!("planned-{key}"), state, &did)
      .about(about)
      .result(Some(became.to_string()))
      .opens(Opens::Below { is_open }, self.folding.on_press());
    match is_open {
      true => {
        let id = format!("planned-{key}-text");
        line.below(opened(&words, &id, plan.plan.clone(), different, on_link))
      }
      false => line,
    }
  }
}
