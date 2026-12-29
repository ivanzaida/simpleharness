use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::visible::written_out;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{State, step};
use simpleharness_ui::theme::Space;

use super::ALL;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::Pane;
use crate::story::{Did, Helper, Says, Step};

#[derive(Clone, PartialEq)]
pub struct HelperIsAtProps {
  pub chat: OpenChat,
  pub helper: u32,
  pub id: Arc<str>,
}

pub struct HelperIsAt {
  clock: Clock,
  is_at: Memo<Option<(String, Did)>>,
}

impl Component for HelperIsAt {
  type Props = HelperIsAtProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let clock = desk.clock.clone();
    let HelperIsAtProps { chat, helper, .. } = ctx.props::<HelperIsAtProps>().clone();
    let is_at = ctx.memo(move || {
      let is_shown = desk.side.is_open(&Pane::Helpers { helper: None });
      let helpers = chat.helpers.get();
      let own = helpers.iter().find(|own| own.number == helper)?;
      let at = last_running(own)?;
      (!is_shown).then(|| (written_out(&own.by.agent).into_owned(), at.did.clone()))
    });
    Self { clock, is_at }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let id = ctx.props::<HelperIsAtProps>().id.clone();
    let Some((helper, did)) = self.is_at.get() else {
      return Column::new();
    };
    let says = did.says_of_helper(&helper, &Words::of(ctx), &self.clock);
    Column::new()
      .width(ALL)
      .padding_top(Space::Sm)
      .child(step(id, State::Done { after: None }, "").about(says))
  }
}

fn last_running(helper: &Helper) -> Option<&Step> {
  let at_work = helper.work.iter().flat_map(|work| work.running.iter());
  let all = helper.lines.iter().chain(at_work);
  let running = all.filter_map(|line| match &line.says {
    Says::Step(step) => match step.state {
      State::Running { since } => Some((since, step)),
      _ => None,
    },
    _ => None,
  });
  running.max_by_key(|(since, _)| *since).map(|(_, step)| step)
}
